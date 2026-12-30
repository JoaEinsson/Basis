use crate::{
    domain::{desktop::*, player::PlaybackStatus},
    player::service::PlayerService,
    portable::workspace::write_atomic_json,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_notification::NotificationExt;
use tauri_specta::Event;

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Bounds {
    x: i32,
    y: i32,
    width: f64,
    height: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct SavedDesktop {
    schema_version: u32,
    preferences: DesktopPreferences,
    mini: bool,
    normal_bounds: Option<Bounds>,
    mini_bounds: Option<Bounds>,
    maximized: bool,
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}
impl Default for SavedDesktop {
    fn default() -> Self {
        Self {
            schema_version: 1,
            preferences: DesktopPreferences::default(),
            mini: false,
            normal_bounds: None,
            mini_bounds: None,
            maximized: false,
            extra: Default::default(),
        }
    }
}
struct Core {
    system_controls_available: bool,
    saved: SavedDesktop,
    writable: bool,
    dirty: bool,
    transitioning: bool,
    suppress_capture_until: Option<Instant>,
    sleep_deadline_ms: Option<f64>,
    pending_files: Vec<PathBuf>,
    external_open: bool,
    open_request_version: u32,
    error: Option<String>,
}
pub struct DesktopService {
    core: Mutex<Core>,
    path: PathBuf,
}

impl DesktopService {
    pub fn load(app_data: &Path) -> Arc<Self> {
        let path = app_data.join("basis/desktop.json");
        let loaded = read_saved(&path);
        let (saved, writable, error) = match loaded {
            Ok(saved) => (saved, true, None),
            Err(error) => (SavedDesktop::default(), false, Some(error)),
        };
        Arc::new(Self {
            path,
            core: Mutex::new(Core {
                system_controls_available: false,
                saved,
                writable,
                dirty: false,
                transitioning: false,
                suppress_capture_until: None,
                sleep_deadline_ms: None,
                pending_files: vec![],
                external_open: false,
                open_request_version: 0,
                error,
            }),
        })
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Core>, String> {
        self.core
            .lock()
            .map_err(|_| "Desktop state is unavailable".into())
    }
    pub fn state(&self) -> Result<DesktopState, String> {
        let c = self.lock()?;
        Ok(DesktopState {
            system_controls_available: c.system_controls_available,
            preferences: c.saved.preferences.clone(),
            mini: c.saved.mini,
            sleep_deadline_ms: c.sleep_deadline_ms,
            pending_open: c.external_open && !c.pending_files.is_empty(),
            open_request_version: c.open_request_version,
            error: c.error.clone(),
        })
    }
    pub fn emit(&self, app: &AppHandle) {
        if let Ok(state) = self.state() {
            let _ = state.emit(app);
        }
    }
    pub fn media_controls_status(&self, app: &AppHandle, available: bool, error: Option<String>) {
        if let Ok(mut c) = self.lock() {
            c.system_controls_available = available;
            if let Some(e) = error {
                c.error = Some(e);
            }
        }
        self.emit(app);
    }
    pub fn restore_position(&self) -> bool {
        self.lock()
            .map(|c| c.saved.preferences.restore_position)
            .unwrap_or(true)
    }
    pub fn preferences(
        &self,
        app: &AppHandle,
        next: DesktopPreferences,
    ) -> Result<DesktopState, String> {
        validate_shortcuts(&next.shortcuts)?;
        #[cfg(windows)]
        super::global::validate_local(app, &next.shortcuts)?;
        if next.track_notifications && !self.state()?.preferences.track_notifications {
            app.notification()
                .request_permission()
                .map_err(|e| e.to_string())?;
        }
        let before = self.state()?.preferences.minimize_to_tray;
        let tray = next.minimize_to_tray;
        if tray && !before {
            super::shell::set_tray(app, true)?;
        }
        let result = (|| {
            let mut c = self.lock()?;
            if !c.writable {
                return Err(
                    "Desktop settings are invalid or newer; the original file has been preserved"
                        .into(),
                );
            }
            // Persist before exposing the new preferences.
            let mut saved = c.saved.clone();
            saved.preferences = next;
            write_atomic_json(&self.path, &saved)?;
            c.saved = saved;
            Ok::<_, String>(())
        })();
        if let Err(error) = result {
            if tray && !before {
                super::shell::set_tray(app, false)?;
            }
            return Err(error);
        }
        if before && !tray {
            super::shell::set_tray(app, false)?;
        }
        if let Some(w) = app.get_webview_window("main") {
            let s = self.state()?;
            w.set_always_on_top(s.mini && s.preferences.mini_always_on_top)
                .map_err(|e| e.to_string())?;
        }
        self.emit(app);
        self.state()
    }
    pub fn set_mini(&self, app: &AppHandle, mini: bool) -> Result<DesktopState, String> {
        let window = app
            .get_webview_window("main")
            .ok_or("Main window unavailable")?;
        if window.is_fullscreen().unwrap_or(false) {
            window.set_fullscreen(false).map_err(|e| e.to_string())?;
        }
        self.capture(&window);
        let old = {
            let mut c = self.lock()?;
            let old = c.saved.mini;
            c.transitioning = true;
            c.saved.mini = mini;
            old
        };
        let result = self.apply_window(&window);
        {
            let mut c = self.lock()?;
            c.transitioning = false;
            if result.is_err() {
                c.saved.mini = old;
            } else {
                c.dirty = true;
            }
        }
        result?;
        let persisted = self.flush();
        self.emit(app);
        persisted?;
        self.state()
    }
    pub fn apply_window(&self, window: &WebviewWindow) -> Result<(), String> {
        self.lock()?.transitioning = true;
        let result = self.apply_geometry(window);
        {
            let mut c = self.lock()?;
            c.transitioning = false;
            c.suppress_capture_until = Some(Instant::now() + Duration::from_millis(300));
        }
        result
    }
    fn apply_geometry(&self, window: &WebviewWindow) -> Result<(), String> {
        let saved = self.lock()?.saved.clone();
        let mini = saved.mini;
        window.unmaximize().map_err(|e| e.to_string())?;
        let proposed = if mini {
            saved.mini_bounds
        } else {
            saved.normal_bounds
        }
        .unwrap_or(Bounds {
            x: 80,
            y: 80,
            width: if mini { 440.0 } else { 1200.0 },
            height: if mini { 220.0 } else { 800.0 },
        });
        let monitors = window.available_monitors().map_err(|e| e.to_string())?;
        let monitor = monitors
            .iter()
            .find(|m| {
                let a = m.work_area();
                proposed.x >= a.position.x
                    && proposed.y >= a.position.y
                    && i64::from(proposed.x) < i64::from(a.position.x) + i64::from(a.size.width)
                    && i64::from(proposed.y) < i64::from(a.position.y) + i64::from(a.size.height)
            })
            .or(monitors.first());
        let bounds = monitor
            .map(|m| {
                let a = m.work_area();
                clamp_bounds(
                    proposed.clone(),
                    a.position.x,
                    a.position.y,
                    a.size.width,
                    a.size.height,
                    m.scale_factor(),
                    mini,
                )
            })
            .unwrap_or(proposed);
        window
            .set_min_size(Some(tauri::LogicalSize::new(
                bounds.width.min(if mini { 340.0 } else { 640.0 }),
                bounds.height.min(if mini { 190.0 } else { 560.0 }),
            )))
            .map_err(|e| e.to_string())?;
        window
            .set_size(tauri::LogicalSize::new(bounds.width, bounds.height))
            .map_err(|e| e.to_string())?;
        window
            .set_position(tauri::PhysicalPosition::new(bounds.x, bounds.y))
            .map_err(|e| e.to_string())?;
        window
            .set_always_on_top(mini && saved.preferences.mini_always_on_top)
            .map_err(|e| e.to_string())?;
        if !mini && saved.maximized {
            window.maximize().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    pub fn capture(&self, window: &WebviewWindow) {
        let Ok(mut c) = self.lock() else {
            return;
        };
        if window.is_fullscreen().unwrap_or(false)
            || c.transitioning
            || c.suppress_capture_until
                .is_some_and(|until| Instant::now() < until)
            || window.is_minimized().unwrap_or(false)
        {
            return;
        }
        let maximized = window.is_maximized().unwrap_or(false);
        if !c.saved.mini {
            c.saved.maximized = maximized;
        }
        if !maximized {
            if let (Ok(p), Ok(s), Ok(scale)) = (
                window.outer_position(),
                window.inner_size(),
                window.scale_factor(),
            ) {
                let s = s.to_logical::<f64>(scale);
                let b = Bounds {
                    x: p.x,
                    y: p.y,
                    width: s.width,
                    height: s.height,
                };
                if c.saved.mini {
                    c.saved.mini_bounds = Some(b);
                } else {
                    c.saved.normal_bounds = Some(b);
                }
            }
        }
        c.dirty = true;
    }
    pub fn flush(&self) -> Result<(), String> {
        let mut c = self.lock()?;
        if c.dirty && c.writable {
            write_atomic_json(&self.path, &c.saved)?;
            c.dirty = false;
        }
        Ok(())
    }
    pub fn timer(&self, app: &AppHandle, minutes: Option<u32>) -> Result<DesktopState, String> {
        if minutes.is_some_and(|n| !(1..=1440).contains(&n)) {
            return Err("Choose a timer from 1 to 1440 minutes".into());
        }
        self.lock()?.sleep_deadline_ms = minutes.map(|n| now_ms() + f64::from(n) * 60_000.0);
        self.emit(app);
        self.state()
    }
    fn timer_due(&self, now: f64) -> bool {
        let Ok(mut c) = self.lock() else {
            return false;
        };
        if c.sleep_deadline_ms.is_some_and(|deadline| now >= deadline) {
            c.sleep_deadline_ms = None;
            true
        } else {
            false
        }
    }
    pub fn receive_files(&self, app: &AppHandle, paths: Vec<PathBuf>) {
        if self.store_files(paths, true).is_ok() {
            self.emit(app);
        }
    }
    // The picker already returns its review to the caller. Only OS requests
    // need the webview to start a review in response to a state event.
    pub fn store_files(&self, mut paths: Vec<PathBuf>, external: bool) -> Result<(), String> {
        paths.truncate(MAX_OPEN_TRACKS + 1);
        let mut c = self.lock()?;
        c.open_request_version = c.open_request_version.wrapping_add(1);
        c.pending_files = paths;
        c.external_open = external;
        Ok(())
    }
    pub fn pending_files(&self) -> Result<Vec<PathBuf>, String> {
        Ok(self.lock()?.pending_files.clone())
    }
    pub fn dismiss_files(&self, app: &AppHandle) -> Result<(), String> {
        self.lock()?.pending_files.clear();
        self.emit(app);
        Ok(())
    }
    pub fn start(self: &Arc<Self>, app: &AppHandle, player: &Arc<PlayerService>) {
        let service = Arc::downgrade(self);
        let player = Arc::downgrade(player);
        let app = app.clone();
        std::thread::spawn(move || {
            let mut last_track = None;

            loop {
                std::thread::sleep(Duration::from_millis(500));
                let (Some(s), Some(p)) = (service.upgrade(), player.upgrade()) else {
                    break;
                };
                if s.timer_due(now_ms()) {
                    if let Err(e) = p.pause(&app) {
                        if let Ok(mut c) = s.lock() {
                            c.error = Some(e);
                        }
                    }
                    s.emit(&app);
                }
                if let Err(e) = s.flush() {
                    if let Ok(mut c) = s.lock() {
                        c.error = Some(e);
                        c.dirty = false;
                    }
                    s.emit(&app);
                }
                if !s
                    .lock()
                    .is_ok_and(|c| c.saved.preferences.track_notifications)
                {
                    continue;
                }
                if let Ok(snapshot) = p.media_state() {
                    let current = snapshot.track.as_ref().map(|t| t.id);
                    if current != last_track && snapshot.status == PlaybackStatus::Playing {
                        if let Some(track) = snapshot.track.as_ref() {
                            let unfocused = app
                                .get_webview_window("main")
                                .is_some_and(|w| !w.is_focused().unwrap_or(true));
                            if unfocused {
                                let title = track.title.as_deref().unwrap_or("Now playing");
                                let body = track.artist.as_deref().unwrap_or("Unknown artist");
                                if let Err(e) =
                                    app.notification().builder().title(title).body(body).show()
                                {
                                    if let Ok(mut c) = s.lock() {
                                        c.error = Some(format!("Could not show notification: {e}"));
                                    }
                                    s.emit(&app);
                                }
                            }
                        }
                        last_track = current;
                    }
                }
            }
        });
    }
}
fn now_ms() -> f64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as f64
}
fn read_saved(path: &Path) -> Result<SavedDesktop, String> {
    if !path.exists() {
        return Ok(SavedDesktop::default());
    }
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 {
        return Err("Desktop settings exceed the size limit; original preserved".into());
    }
    let saved: SavedDesktop =
        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| format!("Desktop settings are invalid; original preserved: {e}"))?;
    if saved.schema_version != 1 {
        return Err("Desktop settings use an unsupported schema; original preserved".into());
    }
    validate_shortcuts(&saved.preferences.shortcuts)?;
    for b in [&saved.normal_bounds, &saved.mini_bounds]
        .into_iter()
        .flatten()
    {
        if !b.width.is_finite()
            || !b.height.is_finite()
            || !(100.0..=16384.0).contains(&b.width)
            || !(100.0..=16384.0).contains(&b.height)
        {
            return Err("Saved window bounds are invalid".into());
        }
    }
    Ok(saved)
}
fn clamp_bounds(
    mut b: Bounds,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
    mini: bool,
) -> Bounds {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    b.width = b
        .width
        .max(if mini { 340.0 } else { 640.0 })
        .min(f64::from(width) / scale);
    b.height = b
        .height
        .max(if mini { 190.0 } else { 560.0 })
        .min(f64::from(height) / scale);
    b.x = (i64::from(b.x)).clamp(
        i64::from(x),
        i64::from(x) + (f64::from(width) - b.width * scale).max(0.0) as i64,
    ) as i32;
    b.y = (i64::from(b.y)).clamp(
        i64::from(y),
        i64::from(y) + (f64::from(height) - b.height * scale).max(0.0) as i64,
    ) as i32;
    b
}
pub fn validate_shortcuts(bindings: &[ShortcutBinding]) -> Result<(), String> {
    let defaults = DesktopPreferences::default().shortcuts;
    if bindings.len() != defaults.len() {
        return Err("Shortcut actions are incomplete".into());
    }
    let mut actions = HashSet::new();
    let mut chords = HashSet::new();
    for b in bindings {
        if b.chord.len() > 64 {
            return Err("Shortcut exceeds the size limit".into());
        }
        if !actions.insert(b.action) {
            return Err("A shortcut action appears twice".into());
        }
        if b.chord.is_empty() {
            continue;
        }
        let parts: Vec<_> = b.chord.split('+').collect();
        let code = parts.last().copied().unwrap_or("");
        let mods = &parts[..parts.len() - 1];
        let order = ["Ctrl", "Alt", "Shift", "Meta"];
        let canonical: Vec<_> = order.into_iter().filter(|m| mods.contains(m)).collect();
        let valid_code = matches!(
            code,
            "Space" | "Comma" | "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown"
        ) || (code.len() == 4
            && code.starts_with("Key")
            && code.as_bytes()[3].is_ascii_uppercase())
            || (code.len() == 6
                && code.starts_with("Digit")
                && code.as_bytes()[5].is_ascii_digit())
            || code
                .strip_prefix('F')
                .and_then(|s| s.parse::<u8>().ok())
                .is_some_and(|n| (1..=12).contains(&n));
        if mods != canonical
            || !valid_code
            || (mods.is_empty() && code != "Space" && !code.starts_with('F'))
            || matches!(
                b.chord.as_str(),
                "Ctrl+KeyK"
                    | "Ctrl+KeyF"
                    | "Ctrl+KeyR"
                    | "Ctrl+KeyW"
                    | "Ctrl+KeyQ"
                    | "Alt+F4"
                    | "F5"
                    | "F12"
            )
            || mods.contains(&"Meta")
        {
            return Err(format!("Shortcut {} is reserved or unsupported", b.chord));
        }
        if !chords.insert(&b.chord) {
            return Err(format!("Shortcut {} is already assigned", b.chord));
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_keeps_refresh_paths_without_triggering_an_os_review() {
        let d = tempfile::tempdir().unwrap();
        let service = DesktopService::load(d.path());
        service.store_files(vec!["one.wav".into()], true).unwrap();
        assert!(service.state().unwrap().pending_open);
        service.store_files(vec!["two.wav".into()], false).unwrap();
        assert!(!service.state().unwrap().pending_open);
        assert_eq!(service.pending_files().unwrap(), [PathBuf::from("two.wav")]);
        service
            .store_files(vec!["large.wav".into(); MAX_OPEN_TRACKS + 5], true)
            .unwrap();
        assert!(service.state().unwrap().pending_open);
        assert_eq!(service.pending_files().unwrap().len(), MAX_OPEN_TRACKS + 1);
    }
    #[test]
    fn shortcuts_reject_conflicts_and_reserved_keys() {
        let mut p = DesktopPreferences::default();
        assert!(validate_shortcuts(&p.shortcuts).is_ok());
        p.shortcuts[1].chord = "Space".into();
        assert!(validate_shortcuts(&p.shortcuts).is_err());
        p.shortcuts[1].chord = "Alt+F4".into();
        assert!(validate_shortcuts(&p.shortcuts).is_err());
    }
    #[test]
    fn disconnected_monitor_bounds_are_clamped() {
        let b = clamp_bounds(
            Bounds {
                x: 9000,
                y: -9000,
                width: 1200.0,
                height: 800.0,
            },
            -1280,
            0,
            1280,
            720,
            1.0,
            false,
        );
        assert_eq!(b.x, -1200);
        assert_eq!(b.y, 0);
        assert_eq!(b.height, 720.0);
    }
    #[test]
    fn timer_expires_once_and_cancellation_wins() {
        let d = tempfile::tempdir().unwrap();
        let s = DesktopService::load(d.path());
        s.lock().unwrap().sleep_deadline_ms = Some(10.0);
        assert!(!s.timer_due(9.0));
        assert!(s.timer_due(10.0));
        assert!(!s.timer_due(11.0));
        s.lock().unwrap().sleep_deadline_ms = None;
        assert!(!s.timer_due(1000.0));
    }
    #[test]
    fn preferences_survive_restart_and_future_input_is_preserved() {
        let d = tempfile::tempdir().unwrap();
        let s = DesktopService::load(d.path());
        {
            let mut c = s.lock().unwrap();
            c.saved.preferences.restore_position = false;
            c.saved.preferences.minimize_to_tray = true;
            c.dirty = true;
        }
        s.flush().unwrap();
        assert!(!DesktopService::load(d.path()).restore_position());
        let bytes = std::fs::read(&s.path).unwrap();
        let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            DesktopService::load(d.path())
                .state()
                .unwrap()
                .preferences
                .minimize_to_tray
        );
        v["preferences"]
            .as_object_mut()
            .unwrap()
            .remove("minimizeToTray");
        write_atomic_json(&s.path, &v).unwrap();
        let migrated = DesktopService::load(d.path()).state().unwrap();
        assert!(!migrated.preferences.minimize_to_tray);
        assert!(!migrated.preferences.restore_position);
        v["schema_version"] = 99.into();
        write_atomic_json(&s.path, &v).unwrap();
        let before = std::fs::read(&s.path).unwrap();
        let future = DesktopService::load(d.path());
        future.lock().unwrap().dirty = true;
        future.flush().unwrap();
        assert_eq!(before, std::fs::read(&s.path).unwrap());
        assert!(future.state().unwrap().error.is_some());
    }
}
