mod server;
use crate::{
    domain::player::PlaybackStatus,
    integrations::Hub,
    player::{media_controls::dispatch, service::PlayerService},
};
use if_addrs::IfAddr;
use serde::{Deserialize, Serialize};
use souvlaki::MediaControlEvent;
use specta::Type;
use std::{
    net::{Ipv4Addr, TcpListener},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const BUSY: &str = "Phone remote unavailable";
const EXPIRED: &str = "Pairing expired";
const WINDOW: Duration = Duration::from_secs(120);
const SESSION: Duration = Duration::from_secs(12 * 3600);

#[derive(Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum RemoteAction {
    Status,
    Start { address: String },
    Stop,
    Invite,
    Cancel,
    Accept { id: Uuid },
    Revoke { id: Uuid },
}
#[derive(Serialize, Type, Default)]
pub struct RemoteStatus {
    addresses: Vec<String>,
    url: Option<String>,
    fingerprint: Option<String>,
    qr: Option<Vec<String>>,
    pending: Option<Phone>,
    devices: Vec<Phone>,
}
#[derive(Serialize, Type, Clone)]
struct Phone {
    id: Uuid,
    address: String,
    code: Option<String>,
}
struct Client {
    phone: Phone,
    token: Uuid,
    until: Instant,
    last: Option<Instant>,
}
#[derive(Default)]
struct Access {
    invite: Option<(Uuid, Instant, Vec<String>)>,
    pending: Option<Client>,
    clients: Vec<Client>,
    closed: bool,
}

impl Access {
    fn expire(&mut self) {
        let now = Instant::now();
        if self.invite.as_ref().is_some_and(|i| i.1 <= now) {
            self.invite = None
        }
        if self.pending.as_ref().is_some_and(|p| p.until <= now) {
            self.pending = None
        }
        self.clients.retain(|p| p.until > now);
    }
    fn invite(&mut self, url: &str) -> Result<(), String> {
        if self.clients.len() >= 4 {
            return Err("Remove a paired phone first".into());
        }
        let secret = Uuid::new_v4();
        let code = qrcode::QrCode::new(format!("{url}/#{secret}")).map_err(|_| BUSY)?;
        let rows = (0..code.width())
            .map(|y| {
                (0..code.width())
                    .map(|x| {
                        if code[(x, y)] == qrcode::Color::Dark {
                            '1'
                        } else {
                            '0'
                        }
                    })
                    .collect()
            })
            .collect();
        self.invite = Some((secret, Instant::now() + WINDOW, rows));
        self.pending = None;
        Ok(())
    }
    fn pair(&mut self, secret: Uuid, ip: Ipv4Addr) -> Option<(Uuid, String)> {
        self.expire();
        if self.closed || self.invite.as_ref()?.0 != secret {
            return None;
        }
        self.invite = None;
        let token = Uuid::new_v4();
        let code = format!("{:06}", Uuid::new_v4().as_u128() % 1_000_000);
        let phone = Phone {
            id: Uuid::new_v4(),
            address: ip.to_string(),
            code: Some(code.clone()),
        };
        self.pending = Some(Client {
            phone,
            token,
            until: Instant::now() + WINDOW,
            last: None,
        });
        Some((token, code))
    }
    fn accept(&mut self, id: Uuid) -> Result<(), String> {
        self.expire();
        if self.pending.as_ref().is_none_or(|p| p.phone.id != id) {
            return Err(EXPIRED.into());
        }
        let mut client = self.pending.take().ok_or(EXPIRED)?;
        client.until = Instant::now() + SESSION;
        client.phone.code = None;
        self.clients.push(client);
        Ok(())
    }
    fn authorize(&mut self, token: Uuid, ip: Ipv4Addr) -> u16 {
        self.expire();
        let matches = |p: &Client| p.token == token && p.phone.address == ip.to_string();
        if self.closed {
            return 403;
        }
        if self.pending.as_ref().is_some_and(matches) {
            return 202;
        }
        let Some(client) = self.clients.iter_mut().find(|c| matches(c)) else {
            return 403;
        };
        if client
            .last
            .is_some_and(|l| l.elapsed() < Duration::from_millis(120))
        {
            return 429;
        }
        client.last = Some(Instant::now());
        200
    }
}
struct Running {
    #[cfg(test)]
    certificate: Vec<u8>,
    url: String,
    fingerprint: String,
    access: Arc<Mutex<Access>>,
}

#[derive(Default)]
pub struct Remote(Mutex<Option<Running>>);

fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| {
            if !interface.is_oper_up() || interface.is_p2p() {
                return None;
            }
            let IfAddr::V4(v4) = interface.addr else {
                return None;
            };
            (v4.ip.is_private() && v4.prefixlen >= 8 && v4.prefixlen < 32)
                .then_some((v4.ip, v4.netmask))
        })
        .collect()
}

fn control(app: &AppHandle, route: &str) -> Result<serde_json::Value, String> {
    let player = app.state::<Arc<PlayerService>>();
    let command = match route {
        "/status" => None,
        "/play" => Some(MediaControlEvent::Play),
        "/pause" => Some(MediaControlEvent::Pause),
        "/next" => Some(MediaControlEvent::Next),
        "/previous" => Some(MediaControlEvent::Previous),
        "/quieter" | "/louder" => {
            let (volume, _) = player.audio_levels()?;
            let next = if route == "/louder" {
                volume.saturating_add(5).min(100)
            } else {
                volume.saturating_sub(5)
            };
            player.set_volume(app, next)?;
            None
        }
        "/mute" => {
            player.set_muted(app, !player.audio_levels()?.1)?;
            None
        }
        _ => return Err(BUSY.into()),
    };
    if let Some(event) = command {
        dispatch(&player, app, event)?
    }
    let state = player.media_state()?;
    let track = state
        .track
        .as_ref()
        .filter(|t| app.state::<Hub>().visible_to_remote(t));
    let short = |s: &String| s.chars().take(250).collect::<String>();
    let (volume, muted) = player.audio_levels()?;
    Ok(serde_json::json!({
        "playing":state.status==PlaybackStatus::Playing,"available":state.track.is_some(),
        "title":track.and_then(|t|t.title.as_ref()).map(short),
        "artist":track.and_then(|t|t.artist.as_ref()).map(short),
        "volume":volume,"muted":muted,
        "position":state.position_ms,"duration":state.duration_ms
    }))
}

#[tauri::command]
#[specta::specta]
pub async fn phone_remote(app: AppHandle, request: RemoteAction) -> Result<RemoteStatus, String> {
    use RemoteAction::*;
    tauri::async_runtime::spawn_blocking(move || {
        let remote = app.state::<Remote>();
        let mut running = remote.0.lock().map_err(|_| BUSY)?;
        let mut status = RemoteStatus::default();
        if matches!(request, Stop) {
            if let Some(old) = running.take() {
                old.access.lock().map_err(|_| BUSY)?.closed = true;
            }
        }
        if running.is_none() {
            let list = networks();
            status.addresses = list.iter().map(|(ip, _)| ip.to_string()).collect();
            if let Start { address } = &request {
                let (ip, mask) = list
                    .into_iter()
                    .find(|(ip, _)| ip.to_string() == *address)
                    .ok_or(BUSY)?;
                let listener = TcpListener::bind((ip, 0)).map_err(|_| BUSY)?;
                let handle = app.clone();
                *running = Some(server::start(
                    listener,
                    mask,
                    Arc::new(move |route| control(&handle, route)),
                )?);
            }
        }
        if let Some(service) = running.as_ref() {
            let mut access = service.access.lock().map_err(|_| BUSY)?;
            if access.closed {
                return Err(BUSY.into());
            }
            access.expire();
            match request {
                Start { .. } | Invite => access.invite(&service.url)?,
                Accept { id } => access.accept(id)?,
                Cancel => {
                    access.pending = None;
                    access.invite = None;
                }
                Revoke { id } => access.clients.retain(|p| p.phone.id != id),
                _ => (),
            }
            status.url = Some(service.url.clone());
            status.fingerprint = Some(service.fingerprint.clone());
            status.qr = access.invite.as_ref().map(|i| i.2.clone());
            status.pending = access.pending.as_ref().map(|p| p.phone.clone());
            status.devices = access.clients.iter().map(|p| p.phone.clone()).collect();
        }
        Ok(status)
    })
    .await
    .map_err(|_| BUSY)?
}
