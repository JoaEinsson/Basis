use crate::{
    domain::desktop::{ShortcutAction as Action, ShortcutBinding},
    player::{media_controls::dispatch, service::PlayerService},
    portable::workspace::{read_json, write_bounded_json},
};
use serde::{Deserialize, Serialize};
use souvlaki::{MediaControlEvent as Event, SeekDirection};
use specta::Type;
use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Manager};

#[cfg(target_os = "linux")]
mod portal;
#[cfg(windows)]
mod windows;

const BUSY: &str = "Global shortcuts unavailable";
#[cfg(any(windows, test))]
const CONFLICT: &str = "That shortcut is already in use";

#[cfg(any(windows, test))]
fn check_conflicts(keys: &Keys, local: &[ShortcutBinding]) -> Result<(), String> {
    if keys.enabled
        && keys
            .bindings
            .iter()
            .any(|b| local.iter().any(|s| s.chord == b.chord))
    {
        return Err(CONFLICT.into());
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn validate_local(app: &AppHandle, local: &[ShortcutBinding]) -> Result<(), String> {
    let state = app.state::<State>();
    let status = state.status.lock().map_err(|_| BUSY)?;
    check_conflicts(&status.keys, local)
}
const LIMIT: u64 = 8192;
const ACTIONS: [Action; 8] = [
    Action::PlayPause,
    Action::Previous,
    Action::Next,
    Action::Mute,
    Action::VolumeDown,
    Action::VolumeUp,
    Action::SeekBackward,
    Action::SeekForward,
];
#[derive(Default, Clone, Deserialize, Serialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Keys {
    enabled: bool,
    bindings: Vec<ShortcutBinding>,
}
#[derive(Clone, Serialize, Type)]
pub struct GlobalStatus {
    portal: bool,
    keys: Keys,
    issue: Option<String>,
}
struct State {
    path: PathBuf,
    status: Mutex<GlobalStatus>,
    sender: SyncSender<Action>,
    #[cfg(target_os = "linux")]
    commands: tokio::sync::mpsc::Sender<portal::Command>,
}

fn playback(app: &AppHandle, action: Action) -> Result<(), String> {
    let player = app.state::<Arc<PlayerService>>();
    let event = match action {
        Action::PlayPause => Event::Toggle,
        Action::Next => Event::Next,
        Action::Previous => Event::Previous,
        Action::Mute => {
            player.set_muted(app, !player.audio_levels()?.1)?;
            return Ok(());
        }
        Action::VolumeUp | Action::VolumeDown => {
            let volume = player.audio_levels()?.0;
            let next = if action == Action::VolumeUp {
                volume.saturating_add(5).min(100)
            } else {
                volume.saturating_sub(5)
            };
            return player.set_volume(app, next);
        }
        Action::SeekForward => Event::Seek(SeekDirection::Forward),
        Action::SeekBackward => Event::Seek(SeekDirection::Backward),
        _ => return Err(BUSY.into()),
    };
    dispatch(&player, app, event)
}

fn validate(keys: &Keys) -> Result<(), String> {
    use crate::domain::desktop::DesktopPreferences;
    if keys.bindings.len() > ACTIONS.len() {
        return Err(BUSY.into());
    }
    let mut all = DesktopPreferences::default().shortcuts;
    for item in &mut all {
        item.chord.clear()
    }
    for b in &keys.bindings {
        if !ACTIONS.contains(&b.action)
            || !b.chord.contains('+')
            || !b.chord.starts_with("Ctrl+") && !b.chord.starts_with("Alt+")
        {
            return Err("Use Ctrl or Alt with another key".into());
        }
        let slot = all
            .iter_mut()
            .find(|s| s.action == b.action && s.chord.is_empty())
            .ok_or(BUSY)?;
        slot.chord = b.chord.clone();
    }
    super::service::validate_shortcuts(&all)
}

pub fn install(app: &AppHandle, dir: &Path) {
    let path = dir.join("basis/global-shortcuts-v1.json");
    let saved = if path.exists() {
        read_json::<Keys>(&path, "global shortcuts", LIMIT).and_then(|k| {
            validate(&k)?;
            Ok(k)
        })
    } else {
        Ok(Keys::default())
    };
    let (sender, receiver) = sync_channel(12);
    let handle = app.clone();
    std::thread::spawn(move || {
        while let Ok(action) = receiver.recv() {
            let _ = playback(&handle, action);
        }
    });
    let status = GlobalStatus {
        portal: cfg!(target_os = "linux"),
        keys: saved.clone().unwrap_or_default(),
        issue: saved.err(),
    };
    #[cfg(target_os = "linux")]
    let (commands, rx) = tokio::sync::mpsc::channel(2);
    app.manage(State {
        path,
        status: Mutex::new(status),
        sender,
        #[cfg(target_os = "linux")]
        commands,
    });
    #[cfg(windows)]
    windows::restore(app);
    #[cfg(target_os = "linux")]
    tauri::async_runtime::spawn(portal::run(app.clone(), rx));
}

#[tauri::command]
#[specta::specta]
pub async fn desktop_global_shortcuts(
    app: AppHandle,
    keys: Option<Keys>,
    configure: bool,
) -> Result<GlobalStatus, String> {
    let state = app.state::<State>();
    if let Some(keys) = keys {
        validate(&keys)?;
        #[cfg(windows)]
        {
            let _ = configure;
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let handle = app.clone();
            app.run_on_main_thread(move || {
                let _ = tx.send(windows::apply(&handle, keys));
            })
            .map_err(|_| BUSY)?;
            tauri::async_runtime::spawn_blocking(move || rx.recv().map_err(|_| BUSY))
                .await
                .map_err(|_| BUSY)???;
        }
        #[cfg(target_os = "linux")]
        {
            let (tx, rx) = tokio::sync::oneshot::channel();
            state
                .commands
                .try_send((keys.enabled, configure, tx))
                .map_err(|_| BUSY)?;
            rx.await.map_err(|_| BUSY)??;
        }
    }
    let status = state.status.lock().map_err(|_| BUSY)?.clone();
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_bound_chord_cannot_be_assigned_in_either_direction() {
        let local = vec![ShortcutBinding {
            action: Action::Next,
            chord: "Ctrl+Alt+KeyN".into(),
        }];
        let mut keys = Keys {
            enabled: true,
            bindings: local.clone(),
        };
        keys.bindings[0].action = Action::Previous;
        assert_eq!(check_conflicts(&keys, &local).unwrap_err(), CONFLICT);
        keys.enabled = false;
        assert!(check_conflicts(&keys, &local).is_ok());
    }

    #[test]
    fn only_playback_chords_can_be_global() {
        let mut keys = Keys {
            enabled: true,
            bindings: vec![ShortcutBinding {
                action: Action::Next,
                chord: "Space".into(),
            }],
        };
        assert!(validate(&keys).is_err());
        keys.bindings[0].chord = "Ctrl+Alt+KeyN".into();
        assert!(validate(&keys).is_ok());
        keys.bindings[0].action = Action::Settings;
        assert!(validate(&keys).is_err());
    }
}
