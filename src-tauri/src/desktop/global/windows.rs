use super::*;
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::{cell::RefCell, collections::HashMap};

// The HWND receiving WM_HOTKEY belongs to the application's main thread.
thread_local! {
    static MANAGER:RefCell<Option<GlobalHotKeyManager>>=const{RefCell::new(None)};
}
type Mappings = HashMap<u32, (HotKey, Action)>;
#[derive(Default)]
struct Active(Mutex<Mappings>);

fn mappings(keys: &Keys) -> Result<Mappings, String> {
    let mut map = Mappings::new();
    for b in keys.bindings.iter().filter(|_| keys.enabled) {
        let key = b.chord.parse::<HotKey>().map_err(|_| BUSY)?;
        if map.insert(key.id(), (key, b.action)).is_some() {
            return Err(CONFLICT.into());
        }
    }
    Ok(map)
}

fn swap(app: &AppHandle, keys: &Keys, persist: bool) -> Result<(), String> {
    let state = app.state::<State>();
    let active = app.state::<Arc<Active>>();
    let mut current = active.0.lock().map_err(|_| BUSY)?;
    let next = mappings(keys)?;
    MANAGER.with_borrow_mut(|slot| {
        if slot.is_none() && !next.is_empty() {
            *slot = Some(GlobalHotKeyManager::new().map_err(|_| BUSY)?);
        }
        if let Some(manager) = slot {
            let mut added = Vec::new();
            let mut removed = Vec::new();
            let result = (|| -> Result<(), String> {
                for (id, (key, _)) in &next {
                    if !current.contains_key(id) {
                        manager.register(*key).map_err(|_| CONFLICT)?;
                        added.push(*key);
                    }
                }
                for (id, (key, _)) in current.iter() {
                    if !next.contains_key(id) {
                        manager.unregister(*key).map_err(|_| BUSY)?;
                        removed.push(*key);
                    }
                }
                if persist {
                    write_bounded_json(&state.path, keys, LIMIT)?;
                }
                Ok(())
            })();
            if let Err(e) = result {
                for k in added {
                    let _ = manager.unregister(k);
                }
                for k in removed {
                    let _ = manager.register(k);
                }
                return Err(e);
            }
        } else if persist {
            write_bounded_json(&state.path, keys, LIMIT)?;
        }
        *current = next;
        Ok(())
    })
}

pub(super) fn apply(app: &AppHandle, keys: Keys) -> Result<(), String> {
    let local = app
        .state::<Arc<crate::desktop::service::DesktopService>>()
        .state()?
        .preferences
        .shortcuts;
    check_conflicts(&keys, &local)?;
    let state = app.state::<State>();
    let mut status = state.status.lock().map_err(|_| BUSY)?;
    if status.issue.is_some() && state.path.exists() {
        validate(&read_json::<Keys>(&state.path, "global shortcuts", LIMIT)?)?;
    }
    swap(app, &keys, true)?;
    status.keys = keys;
    status.issue = None;
    Ok(())
}

pub(super) fn restore(app: &AppHandle) {
    let active = Arc::new(Active::default());
    let events = Arc::clone(&active);
    app.manage(Arc::clone(&active));
    let state = app.state::<State>();
    let sender = state.sender.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            if let Ok(map) = events.0.try_lock() {
                if let Some((_, action)) = map.get(&e.id) {
                    let _ = sender.try_send(*action);
                }
            }
        }
    }));
    if let Ok(mut status) = state.status.lock() {
        if status.keys.enabled {
            let result = app
                .state::<Arc<crate::desktop::service::DesktopService>>()
                .state()
                .and_then(|s| check_conflicts(&status.keys, &s.preferences.shortcuts))
                .and_then(|()| swap(app, &status.keys, false));
            if let Err(e) = result {
                status.issue = Some(e);
            }
        }
    };
}

#[test]
#[ignore = "temporarily registers a Windows global shortcut"]
fn registers_and_releases_a_disposable_chord() {
    let keys = Keys {
        enabled: true,
        bindings: vec![ShortcutBinding {
            action: Action::Mute,
            chord: "Ctrl+Alt+Shift+F9".into(),
        }],
    };
    let map = mappings(&keys).unwrap();
    let key = map.values().next().unwrap().0;
    let manager = GlobalHotKeyManager::new().unwrap();
    manager.register(key).unwrap();
    let second = GlobalHotKeyManager::new().unwrap();
    assert!(second.register(key).is_err());
    manager.unregister(key).unwrap();
    second.register(key).unwrap();
    second.unregister(key).unwrap();
}
