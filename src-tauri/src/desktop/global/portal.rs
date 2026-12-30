use super::*;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut};
use futures_util::StreamExt;
use tokio::sync::{mpsc::Receiver, oneshot};

pub(super) type Command = (bool, bool, oneshot::Sender<Result<(), String>>);
const LABELS: [(&str, &str); 8] = [
    ("play-pause", "Play / pause"),
    ("previous", "Previous track"),
    ("next", "Next track"),
    ("mute", "Mute"),
    ("volume-down", "Volume down"),
    ("volume-up", "Volume up"),
    ("seek-backward", "Seek backward"),
    ("seek-forward", "Seek forward"),
];

fn action(id: &str) -> Option<Action> {
    LABELS
        .iter()
        .position(|(name, _)| *name == id)
        .map(|i| ACTIONS[i])
}
fn update(state: &State, shortcuts: &[Shortcut]) {
    if let Ok(mut s) = state.status.lock() {
        s.keys.enabled = true;
        s.keys.bindings = shortcuts
            .iter()
            .filter_map(|b| {
                Some(ShortcutBinding {
                    action: action(b.id())?,
                    chord: b.trigger_description().to_owned(),
                })
            })
            .collect();
        s.issue = None;
    }
}
fn save(state: &State, enabled: bool) -> Result<(), String> {
    if state.path.exists() {
        validate(&read_json::<Keys>(&state.path, "global shortcuts", LIMIT)?)?;
    }
    write_bounded_json(
        &state.path,
        &Keys {
            enabled,
            bindings: Vec::new(),
        },
        LIMIT,
    )?;
    if !enabled {
        let mut s = state.status.lock().map_err(|_| BUSY)?;
        s.keys = Keys::default();
        s.issue = None;
    }
    Ok(())
}

pub(super) async fn run(app: AppHandle, mut rx: Receiver<Command>) {
    let state = app.state::<State>();
    let mut restore = state.status.lock().is_ok_and(|s| s.keys.enabled);
    loop {
        let mut reply = if restore {
            restore = false;
            None
        } else {
            let Some((enabled, _, tx)) = rx.recv().await else {
                return;
            };
            if !enabled {
                let _ = tx.send(save(&state, false));
                continue;
            }
            Some(tx)
        };
        let result = session(&state, &mut rx, &mut reply).await;
        if let Err(err) = &result {
            if let Ok(mut status) = state.status.lock() {
                status.keys = Keys::default();
                status.issue = Some(err.clone());
            }
        }
        if let Some(tx) = reply {
            let _ = tx.send(result);
        }
    }
}

async fn session(
    state: &State,
    rx: &mut Receiver<Command>,
    reply: &mut Option<oneshot::Sender<Result<(), String>>>,
) -> Result<(), String> {
    let portal = GlobalShortcuts::new().await.map_err(|_| BUSY)?;
    let session = portal
        .create_session(Default::default())
        .await
        .map_err(|_| BUSY)?;
    let result = async {
        let handle = serde_json::to_value(&session).map_err(|_| BUSY)?;
        let mut signals = portal.receive_activated().await.map_err(|_| BUSY)?;
        let mut changed = portal.receive_shortcuts_changed().await.map_err(|_| BUSY)?;
        let mut closed = session.receive_closed().await.map_err(|_| BUSY)?;
        // Never add new actions or request fresh consent during startup.
        let previous = if reply.is_none() {
            Some(
                portal
                    .list_shortcuts(&session, Default::default())
                    .await
                    .map_err(|_| BUSY)?
                    .response()
                    .map_err(|_| BUSY)?,
            )
        } else {
            None
        };
        let entries: Vec<_> = LABELS
            .iter()
            .filter(|(id, _)| {
                previous
                    .as_ref()
                    .is_none_or(|list| list.shortcuts().iter().any(|key| key.id() == *id))
            })
            .map(|(id, name)| NewShortcut::new(*id, *name))
            .collect();
        if entries.is_empty() {
            return Err(BUSY.into());
        }
        let bound = portal
            .bind_shortcuts(&session, &entries, None, Default::default())
            .await
            .map_err(|_| BUSY)?
            .response()
            .map_err(|_| BUSY)?;
        if reply.is_some() {
            save(state, true)?;
        }
        update(state, bound.shortcuts());
        if let Some(tx) = reply.take() {
            let _ = tx.send(Ok(()));
        }
        loop {
            tokio::select! {
                event = signals.next() => {
                    let event = event.ok_or(BUSY)?;
                    if handle.as_str() == Some(event.session_handle().as_str()) {
                        if let Some(key) = action(event.shortcut_id()) {
                            let _ = state.sender.try_send(key);
                        }
                    }
                }
                change = changed.next() => {
                    let change = change.ok_or(BUSY)?;
                    if handle.as_str() == Some(change.session_handle().as_str()) {
                        update(state, change.shortcuts());
                    }
                }
                _ = closed.next() => return Err(BUSY.into()),
                cmd = rx.recv() => {
                    let Some((enable, configure, tx)) = cmd else { return Ok(()) };
                    if !enable {
                        match save(state, false) {
                            Ok(()) => {
                                *reply = Some(tx);
                                return Ok(());
                            }
                            Err(e) => {
                                let _ = tx.send(Err(e));
                            }
                        }
                    } else if configure {
                        let result = portal
                            .configure_shortcuts(&session, None, Default::default())
                            .await
                            .map_err(|_| "Manage shortcuts in system settings".to_owned());
                        let _ = tx.send(result);
                    } else {
                        let _ = tx.send(Ok(()));
                    }
                }
            }
        }
    }
    .await;
    let _ = session.close().await;
    result
}
