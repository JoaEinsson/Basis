use super::service::DesktopService;
use crate::player::{media_controls::dispatch, service::PlayerService};
use souvlaki::MediaControlEvent;
use std::sync::{mpsc, Arc};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

struct Controls {
    transport: std::sync::atomic::AtomicU8,
    sender: mpsc::SyncSender<MediaControlEvent>,
    toggle: MenuItem<tauri::Wry>,
    previous: MenuItem<tauri::Wry>,
    next: MenuItem<tauri::Wry>,
}

pub fn install(app: &AppHandle, player: &Arc<PlayerService>, desktop: &Arc<DesktopService>) {
    let (sender, receiver) = mpsc::sync_channel(32);
    let handle = app.clone();
    let weak = Arc::downgrade(player);
    std::thread::spawn(move || {
        while let Ok(event) = receiver.recv() {
            let Some(player) = weak.upgrade() else { break };
            if let Err(e) = dispatch(&player, &handle, event) {
                eprintln!("Desktop playback: {e}")
            }
        }
    });
    #[cfg(windows)]
    if let Some(hwnd) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) {
        let tx = sender.clone();
        if let Err(e) = basis_taskbar::install(hwnd, move |action| {
            use basis_taskbar::Action;
            let _ = tx.try_send(match action {
                Action::Previous => MediaControlEvent::Previous,
                Action::Toggle => MediaControlEvent::Toggle,
                Action::Next => MediaControlEvent::Next,
            });
        }) {
            eprintln!("Taskbar controls unavailable: {e}")
        }
    }
    if let Err(e) = prepare(app, sender) {
        eprintln!("Tray controls unavailable: {e}");
        return;
    }
    if desktop
        .state()
        .is_ok_and(|s| s.preferences.minimize_to_tray)
    {
        if let Err(e) = set_tray(app, true) {
            eprintln!("{e}")
        }
    }
}

fn prepare(app: &AppHandle, sender: mpsc::SyncSender<MediaControlEvent>) -> tauri::Result<()> {
    let button = |id, label| MenuItem::with_id(app, id, label, false, None::<&str>);
    app.manage(Controls {
        transport: std::sync::atomic::AtomicU8::new(0),
        sender,
        previous: button("basis-prev", "Previous")?,
        toggle: button("basis-toggle", "Play")?,
        next: button("basis-next", "Next")?,
    });
    app.on_menu_event(|app, event| {
        let command = match event.id().as_ref() {
            "basis-open" => {
                show(app);
                return;
            }
            "basis-quit" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.close();
                }
                return;
            }
            "basis-prev" => MediaControlEvent::Previous,
            "basis-toggle" => MediaControlEvent::Toggle,
            "basis-next" => MediaControlEvent::Next,
            _ => return,
        };
        let _ = app.state::<Controls>().sender.try_send(command);
    });
    Ok(())
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn set_tray(app: &AppHandle, enabled: bool) -> Result<(), String> {
    if !enabled {
        if app.remove_tray_by_id("basis").is_some()
            && app
                .get_webview_window("main")
                .is_some_and(|w| !w.is_visible().unwrap_or(true))
        {
            show(app)
        }
        return Ok(());
    }
    if app.tray_by_id("basis").is_some() {
        return Ok(());
    }
    let controls = app
        .try_state::<Controls>()
        .ok_or("Tray controls unavailable")?;
    let icon = app
        .default_window_icon()
        .ok_or("Missing tray icon")?
        .clone();
    let menu = Menu::new(app).map_err(|e| e.to_string())?;
    let make = |id, label| {
        MenuItem::with_id(app, id, label, true, None::<&str>).map_err(|e| e.to_string())
    };
    let sep = || PredefinedMenuItem::separator(app).map_err(|e| e.to_string());
    menu.append_items(&[
        &make("basis-open", "Show Basis")?,
        &sep()?,
        &controls.previous,
        &controls.toggle,
        &controls.next,
        &sep()?,
        &make("basis-quit", "Quit Basis")?,
    ])
    .map_err(|e| e.to_string())?;
    TrayIconBuilder::with_id("basis")
        .icon(icon)
        .tooltip("Basis")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle())
            }
        })
        .build(app)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn tray_host_active() -> bool {
    use dbus::blocking::{stdintf::org_freedesktop_dbus::Properties, Connection};
    let Ok(bus) = Connection::new_session() else {
        return false;
    };
    let watcher = bus.with_proxy(
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        std::time::Duration::from_millis(300),
    );
    const INTERFACE: &str = "org.kde.StatusNotifierWatcher";
    if !watcher
        .get::<bool>(INTERFACE, "IsStatusNotifierHostRegistered")
        .unwrap_or(false)
    {
        return false;
    }
    let Ok(items) = watcher.get::<Vec<String>>(INTERFACE, "RegisteredStatusNotifierItems") else {
        return false;
    };
    // A working host alone does not prove that our indicator registered.
    let daemon = bus.with_proxy(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        std::time::Duration::from_millis(100),
    );
    items
        .iter()
        .filter_map(|item| item.split_once('/'))
        .any(|(name, _)| {
            let owner: Result<(u32,), _> = daemon.method_call(
                "org.freedesktop.DBus",
                "GetConnectionUnixProcessID",
                (name,),
            );
            owner.is_ok_and(|(pid,)| pid == std::process::id())
        })
}

pub fn update(app: &AppHandle, available: bool, playing: bool) {
    let state = 1 + u8::from(available) + 2 * u8::from(playing);
    if app.try_state::<Controls>().is_some_and(|c| {
        c.transport
            .swap(state, std::sync::atomic::Ordering::Relaxed)
            == state
    }) {
        return;
    }
    // Never wait for the GTK/Win32 thread from the audio event worker.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let controls = handle.try_state::<Controls>();
        if controls
            .as_ref()
            .is_some_and(|c| c.transport.load(std::sync::atomic::Ordering::Relaxed) != state)
        {
            return;
        }
        #[cfg(windows)]
        basis_taskbar::update(available, playing);
        if let Some(c) = controls {
            let _ = c.toggle.set_text(if playing { "Pause" } else { "Play" });
            for item in [&c.previous, &c.toggle, &c.next] {
                let _ = item.set_enabled(available);
            }
        }
    });
}
