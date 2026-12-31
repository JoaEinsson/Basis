mod api;
pub(crate) mod vault;
use crate::{
    domain::query::TrackDto,
    portable::workspace::{read_json, write_bounded_json},
};
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use uuid::Uuid;
const LIMIT: u64 = 8 * 1024 * 1024;
const BUSY: &str = "Integrations unavailable";
fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "camelCase")]
pub enum Service {
    LastFm,
    ListenBrainz,
    Discord,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Action {
    Now,
    Listen,
    Love,
    Unlove,
}
#[derive(Clone, Serialize, Deserialize)]
struct Song {
    artist: String,
    title: String,
    album: String,
    #[serde(default)]
    folders: Vec<String>,
    started: i64,
    duration: u64,
}
fn folder_key(path: &str) -> String {
    blake3::hash(path.to_lowercase().as_bytes()).to_hex()[..24].to_owned()
}
fn folder_keys(path: &str) -> Vec<String> {
    path.match_indices('/')
        .take(64)
        .map(|(i, _)| folder_key(&path[..i]))
        .collect()
}
impl Song {
    fn from(t: &TrackDto, duration: f64) -> Option<Self> {
        let title = t.title.as_ref()?.trim();
        let artist = t.artist.as_ref()?.trim();
        let album = t.album.as_deref().unwrap_or_default().trim();
        if title.is_empty()
            || artist.is_empty()
            || [artist, title, album]
                .iter()
                .any(|v| v.len() > 512 || v.chars().any(char::is_control))
        {
            return None;
        }
        Some(Self {
            artist: artist.into(),
            title: title.into(),
            album: album.into(),
            duration: duration.max(0.) as u64,
            folders: folder_keys(&t.rel_path),
            started: now(),
        })
    }
    fn eligible(&self, ms: u64) -> bool {
        self.duration > 30000 && ms >= self.duration.div_ceil(2).min(240000)
    }
}
#[derive(Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sharing {
    private: bool,
    now_playing: bool,
    mirror_favorites: bool,
    #[serde(default)]
    #[specta(optional)]
    discord_album: bool,
    #[serde(default)]
    #[specta(optional)]
    discord_progress: bool,
    excluded_artists: Vec<String>,
    excluded_folders: Vec<String>,
}
impl Default for Sharing {
    fn default() -> Self {
        Self {
            private: false,
            now_playing: true,
            mirror_favorites: false,
            discord_album: false,
            discord_progress: false,
            excluded_artists: vec![],
            excluded_folders: vec![],
        }
    }
}
impl Sharing {
    fn excludes_artist(&self, credit: &str) -> bool {
        if self.excluded_artists.is_empty() {
            return false;
        }
        let credit = credit.trim().to_lowercase();
        // Preserve full-credit exclusions saved before M4A pairs were displayed
        // with a semicolon. A slash alone never excludes one of its fragments.
        let previous_pair = credit.split_once(';').filter(|(_, b)| !b.contains(';'));
        self.excluded_artists.iter().any(|name| {
            let name = name.trim().to_lowercase();
            credit == name
                || credit.split(';').any(|part| part.trim() == name)
                || previous_pair.is_some_and(|(a, b)| {
                    name.split_once('/')
                        .is_some_and(|(x, y)| (a.trim(), b.trim()) == (x.trim(), y.trim()))
                })
        })
    }

    fn excludes(&self, artist: &str, path: &str) -> bool {
        self.private
            || self.excludes_artist(artist)
            || self.excluded_folders.iter().any(|s| {
                let name = s.trim().trim_matches('/').to_lowercase() + "/";
                path.to_lowercase().starts_with(&name)
            })
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    id: Uuid,
    service: Service,
    account: String,
    song: Song,
    action: Action,
    attempts: u8,
    next: i64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Store {
    sharing: Sharing,
    last_fm: Option<String>,
    listen_brainz: Option<String>,
    discord: Option<String>,
    #[serde(default)]
    delivered: Vec<(Service, Uuid)>,
    pending: Vec<Pending>,
}
impl Store {
    fn account(&self, s: Service) -> Option<&str> {
        match s {
            Service::LastFm => self.last_fm.as_deref(),
            Service::ListenBrainz => self.listen_brainz.as_deref(),
            Service::Discord => self.discord.as_deref(),
        }
    }
    fn enabled(&self) -> bool {
        !self.sharing.private
            && (self.last_fm.is_some() || self.listen_brainz.is_some() || self.discord.is_some())
    }
    fn permits(&self, song: &Song, action: Action) -> bool {
        !self.sharing.private
            && match action {
                Action::Now => self.sharing.now_playing,
                Action::Love | Action::Unlove => self.sharing.mirror_favorites,
                Action::Listen => true,
            }
            && !self.sharing.excludes_artist(&song.artist)
            && !self
                .sharing
                .excluded_folders
                .iter()
                .any(|f| song.folders.contains(&folder_key(f)))
    }
    fn enqueue(&mut self, song: &Song, action: Action, id: Uuid) {
        if !self.permits(song, action) {
            return;
        }
        for service in [Service::LastFm, Service::ListenBrainz] {
            if service == Service::ListenBrainz && action != Action::Listen {
                continue;
            }
            let Some(name) = self.account(service).map(str::to_owned) else {
                continue;
            };
            if self.delivered.contains(&(service, id))
                || self
                    .pending
                    .iter()
                    .any(|p| p.id == id && p.service == service)
            {
                continue;
            }
            if action != Action::Listen {
                self.pending.retain(|p| {
                    p.service != service
                        || p.action == Action::Listen
                        || p.song.artist != song.artist
                        || p.song.title != song.title
                });
            }
            if self.pending.len() >= 2048 {
                self.pending.remove(0);
            }
            self.pending.push(Pending {
                id,
                service,
                account: name,
                song: song.clone(),
                action,
                attempts: 0,
                next: 0,
            });
        }
    }
}
#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationStatus {
    sharing: Sharing,
    last_fm: Option<String>,
    listen_brainz: Option<String>,
    discord: Option<String>,
    pending: u32,
    authorizing: bool,
    issue: Option<String>,
}
#[derive(Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum IntegrationAction {
    Status,
    Begin { key: String, secret: String },
    CreateKey,
    Reopen,
    Finish,
    Cancel,
    ListenBrainz { token: String },
    Discord { application: String },
    Disconnect { service: Service },
    Profile { service: Service },
    Configure { sharing: Sharing },
    Retry,
    Clear,
}
#[derive(Clone)]
pub struct Hub(Arc<Inner>);
struct Inner {
    data: Mutex<Store>,
    path: PathBuf,
    bad: bool,
    auth: Mutex<Option<(vault::Account, String)>>,
    issue: Mutex<Option<String>>,
    serial: Mutex<()>,
    tracking: Mutex<Option<Playback>>,
    enabled: AtomicBool,
    tx: SyncSender<Signal>,
    revision: std::sync::atomic::AtomicU64,
}
struct Playback {
    id: Uuid,
    song: Option<Song>,
    elapsed: u64,
    sent: bool,
    active: bool,
    discord: bool,
    last_presence: Instant,
    clock: Option<(i64, i64)>,
}
fn playback_clock(now_ms: i64, duration: u64, position: f64, speed: u32) -> Option<(i64, i64)> {
    if duration == 0 || duration > 86_400_000 || !(50..=200).contains(&speed) {
        return None;
    }
    let millis = |ms: u64| (ms * 100 / u64::from(speed)) as i64;
    let start = now_ms - millis((position as u64).min(duration));
    Some((start, start + millis(duration)))
}
enum Signal {
    Present(Song, u64, Option<(i64, i64)>, bool),
    Clear,
    Queue(Song, Action, Uuid, u64),
    Wake,
}
impl Hub {
    pub(crate) fn visible_to_remote(&self, track: &TrackDto) -> bool {
        self.0.data.try_lock().is_ok_and(|data| {
            !data
                .sharing
                .excludes(track.artist.as_deref().unwrap_or_default(), &track.rel_path)
        })
    }
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("basis/integrations-v1.json");
        let mut bad = false;
        let data = if matches!(path.try_exists(), Ok(false)) {
            Store::default()
        } else {
            read_json::<Store>(&path, "Connections", LIMIT).unwrap_or_else(|_| {
                bad = true;
                Store::default()
            })
        };
        let (tx, rx) = mpsc::sync_channel(64);
        let hub = Self(Arc::new(Inner {
            enabled: AtomicBool::new(data.enabled()),
            tracking: Mutex::new(None),
            auth: Mutex::new(None),
            issue: Mutex::new(None),
            path,
            bad,
            data: Mutex::new(data),
            serial: Mutex::new(()),
            tx,
            revision: Default::default(),
        }));
        let weak = Arc::downgrade(&hub.0);
        let _ = std::thread::Builder::new()
            .name("basis-listening".into())
            .spawn(move || worker(weak, rx));
        hub
    }
    fn rev(&self) -> u64 {
        self.0.revision.load(Ordering::Acquire)
    }
    fn notify(&self, s: Signal) {
        if self.0.tx.try_send(s).is_err() {
            self.issue(Some("Listening service queue busy".into()));
        }
    }
    fn issue(&self, v: Option<String>) {
        if let Ok(mut issue) = self.0.issue.lock() {
            *issue = v;
        }
    }
    pub fn tick(
        &self,
        id: Uuid,
        track: &TrackDto,
        duration: f64,
        elapsed: Duration,
        position: f64,
        speed: u32,
    ) {
        if !self.0.enabled.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut slot) = self.0.tracking.try_lock() else {
            return;
        };
        if !slot.as_ref().is_some_and(|p| p.id == id) {
            let Ok(data) = self.0.data.try_lock() else {
                return;
            };
            let song = Song::from(
                track,
                if duration > 0. {
                    duration
                } else {
                    track.duration_ms.unwrap_or_default()
                },
            )
            .filter(|s| !data.sharing.excludes(&s.artist, &track.rel_path));
            if song.is_none() {
                self.notify(Signal::Clear)
            }
            *slot = Some(Playback {
                id,
                song,
                elapsed: 0,
                sent: false,
                active: false,
                discord: data.discord.is_some(),
                last_presence: Instant::now(),
                clock: None,
            });
        }
        let Some(p) = slot.as_mut() else { return };
        let Some(song) = p.song.as_ref() else { return };
        let clock = p
            .discord
            .then(|| {
                playback_clock(
                    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64,
                    song.duration,
                    position,
                    speed,
                )
            })
            .flatten();
        let drift = match (p.clock, clock) {
            (Some((a, b)), Some((c, d))) => a.abs_diff(c) > 1500 || b.abs_diff(d) > 1500,
            _ => p.clock != clock,
        };
        if !p.active
            || (p.discord && p.last_presence.elapsed().as_secs() >= if drift { 3 } else { 45 })
        {
            self.notify(Signal::Present(song.clone(), self.rev(), clock, !p.active));
            p.clock = clock;
            p.last_presence = Instant::now();
            p.active = true
        }
        p.elapsed += elapsed.as_millis().min(1000) as u64;
        if !p.sent && song.eligible(p.elapsed) {
            self.notify(Signal::Queue(song.clone(), Action::Listen, id, self.rev()));
            p.sent = true
        }
    }
    pub fn pause(&self) {
        if !self.0.enabled.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut guard) = self.0.tracking.try_lock() {
            if let Some(p) = guard.as_mut().filter(|p| p.active) {
                p.active = false;
                self.notify(Signal::Clear);
            }
        }
    }
    pub fn favorite(&self, t: &TrackDto, value: bool) {
        let Ok(data) = self.0.data.lock() else { return };
        if data.sharing.mirror_favorites && data.last_fm.is_some() {
            if let Some(song) = Song::from(t, t.duration_ms.unwrap_or_default())
                .filter(|s| !data.sharing.excludes(&s.artist, &t.rel_path))
            {
                self.notify(Signal::Queue(
                    song,
                    if value { Action::Love } else { Action::Unlove },
                    Uuid::new_v4(),
                    self.rev(),
                ));
            }
        }
    }
    fn update(&self, change: impl FnOnce(&mut Store)) -> Result<(), String> {
        if self.0.bad {
            return Err("Check the local connections file".into());
        }
        let mut data = self.0.data.lock().map_err(|_| BUSY)?;
        let mut next = data.clone();
        change(&mut next);
        write_bounded_json(&self.0.path, &next, LIMIT)?;
        self.0.enabled.store(next.enabled(), Ordering::Release);
        *data = next;
        Ok(())
    }
    fn connect(&self, service: Service, a: vault::Account) -> Result<(), String> {
        vault::save(service, &a)?;
        self.update(|d| {
            d.pending.retain(|p| p.service != service);
            if service == Service::LastFm {
                d.last_fm = Some(a.name)
            } else {
                d.listen_brainz = Some(a.name)
            }
        })
    }
    fn handle(&self, request: IntegrationAction) -> Result<IntegrationStatus, String> {
        use IntegrationAction::*;
        if self.0.bad {
            return Err("Check the local connections file".into());
        }
        let _serial = self.0.serial.lock().map_err(|_| BUSY)?;
        let changed = !matches!(
            request,
            Status | Begin { .. } | Cancel | Profile { .. } | Retry | Clear | CreateKey | Reopen
        );
        match request {
            Status => {}
            CreateKey => open::that("https://www.last.fm/api/account/create")
                .map_err(|_| "Could not open your browser")?,
            Reopen => {
                let auth = self.0.auth.lock().map_err(|_| BUSY)?;
                let (a, t) = auth.as_ref().ok_or("Start authorization again")?;
                api::authorize(a, t)?;
            }
            Begin { key, secret } => {
                let pending = api::begin(key, secret)?;
                *self.0.auth.lock().map_err(|_| BUSY)? = Some(pending);
            }
            Cancel => {
                *self.0.auth.lock().map_err(|_| BUSY)? = None;
            }
            Finish => {
                let mut auth = self.0.auth.lock().map_err(|_| BUSY)?;
                let (a, t) = auth.as_ref().ok_or("Start authorization again")?;
                self.connect(Service::LastFm, api::finish(a, t)?)?;
                *auth = None;
            }
            ListenBrainz { token } => {
                self.connect(Service::ListenBrainz, api::listenbrainz(token)?)?
            }
            Discord { application } => {
                if !(15..=21).contains(&application.len()) || application.parse::<u64>().is_err() {
                    return Err("Check the Discord application ID".into());
                }
                self.update(|d| d.discord = Some(application))?;
            }
            Disconnect { service } => {
                if service != Service::Discord {
                    vault::remove(service)?;
                }
                self.update(|d| {
                    d.pending.retain(|p| p.service != service);
                    match service {
                        Service::LastFm => {
                            d.last_fm = None;
                            d.sharing.mirror_favorites = false
                        }
                        Service::ListenBrainz => d.listen_brainz = None,
                        Service::Discord => d.discord = None,
                    }
                })?;
            }
            Profile { service } => {
                let name = self
                    .0
                    .data
                    .lock()
                    .map_err(|_| BUSY)?
                    .account(service)
                    .ok_or("Not connected")?
                    .to_string();
                api::profile(service, &name)?;
            }
            Configure { mut sharing } => {
                if sharing.excluded_folders.len() + sharing.excluded_artists.len() > 128
                    || sharing
                        .excluded_folders
                        .iter()
                        .chain(&sharing.excluded_artists)
                        .any(|s| s.len() > 1024 || s.trim().is_empty())
                {
                    return Err("Check exclusions".into());
                }
                for path in &mut sharing.excluded_folders {
                    *path = crate::portable::paths::normalize_relative_path(
                        path.trim().trim_end_matches(['/', '\\']),
                    )?
                }
                self.update(|d| {
                    let denied = sharing
                        .excluded_folders
                        .iter()
                        .map(|s| folder_key(s))
                        .collect::<Vec<_>>();
                    d.pending.retain(|p| {
                        !denied.iter().any(|key| p.song.folders.contains(key))
                            && (!matches!(p.action, Action::Love | Action::Unlove)
                                || sharing.mirror_favorites)
                            && !sharing.excludes_artist(&p.song.artist)
                    });
                    d.sharing = sharing;
                })?;
            }
            Retry => {
                self.update(|d| {
                    for p in &mut d.pending {
                        p.next = 0
                    }
                })?;
                self.notify(Signal::Wake);
            }
            Clear => self.update(|d| d.pending.clear())?,
        }
        if changed {
            self.0.revision.fetch_add(1, Ordering::AcqRel);
            *self.0.tracking.lock().map_err(|_| BUSY)? = None;
            self.issue(None);
            self.notify(Signal::Clear);
        }
        let data = self.0.data.lock().map_err(|_| BUSY)?;
        Ok(IntegrationStatus {
            sharing: data.sharing.clone(),
            pending: data.pending.len() as u32,
            last_fm: data.last_fm.clone(),
            listen_brainz: data.listen_brainz.clone(),
            discord: data.discord.clone(),
            authorizing: self.0.auth.lock().map_err(|_| BUSY)?.is_some(),
            issue: self.0.issue.lock().map_err(|_| BUSY)?.clone(),
        })
    }
}
#[tauri::command]
#[specta::specta]
pub async fn integrations_action(
    state: tauri::State<'_, Hub>,
    request: IntegrationAction,
) -> Result<IntegrationStatus, String> {
    let hub = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || hub.handle(request))
        .await
        .map_err(|_| BUSY)?
}

fn clear(ipc: &mut Option<DiscordIpcClient>) {
    if let Some(mut client) = ipc.take() {
        let _ = client.clear_activity();
        let _ = client.close();
    }
}
fn present(
    ipc: &mut Option<DiscordIpcClient>,
    app: &str,
    song: &Song,
    album: bool,
    clock: Option<(i64, i64)>,
) -> bool {
    if ipc.is_none() {
        let mut c = DiscordIpcClient::new(app);
        if c.connect().is_err() {
            return false;
        }
        *ipc = Some(c);
    }
    let text = |s: &str| s.chars().take(120).collect::<String>();
    let state = if album && !song.album.is_empty() {
        format!("{} · {}", song.artist, song.album)
    } else {
        song.artist.clone()
    };
    let mut payload = activity::Activity::new()
        .activity_type(activity::ActivityType::Listening)
        .details(text(&song.title))
        .state(text(&state));
    if let Some((start, end)) = clock {
        payload = payload.timestamps(activity::Timestamps::new().start(start).end(end));
    }
    if ipc
        .as_mut()
        .is_some_and(|c| c.set_activity(payload).is_ok())
    {
        true
    } else {
        clear(ipc);
        false
    }
}
fn deliver(hub: &Hub, p: &Pending) -> Result<(), String> {
    if !hub.0.enabled.load(Ordering::Acquire) {
        return Err("Sharing paused".into());
    }
    let account = vault::read(p.service)?;
    if account.name != p.account {
        return Err("Reconnect the listening service".into());
    }
    {
        let data = hub.0.data.lock().map_err(|_| BUSY)?;
        if !data.permits(&p.song, p.action)
            || data.account(p.service) != Some(&p.account)
            || p.action != Action::Now
                && !data
                    .pending
                    .iter()
                    .any(|entry| entry.id == p.id && entry.service == p.service)
        {
            return Err("Sharing paused".into());
        }
    }
    api::send(&account, p.service, &p.song, p.action)
}
fn worker(weak: std::sync::Weak<Inner>, rx: Receiver<Signal>) {
    let mut ipc = None;
    let mut last = Instant::now();
    loop {
        let message = rx.recv_timeout(Duration::from_secs(3));
        let Some(inner) = weak.upgrade() else { break };
        let hub = Hub(inner);
        match message {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Signal::Clear) => clear(&mut ipc),
            Ok(Signal::Queue(song, action, id, v)) if v == hub.rev() => {
                if let Err(err) = hub.update(|d| d.enqueue(&song, action, id)) {
                    hub.issue(Some(err))
                }
            }
            Ok(Signal::Present(song, v, clock, announce)) if v == hub.rev() => {
                let Ok(data) = hub.0.data.lock() else {
                    continue;
                };
                if data.sharing.private {
                    continue;
                }
                let enabled = announce && data.sharing.now_playing;
                let album = data.sharing.discord_album;
                let clock = clock.filter(|_| data.sharing.discord_progress);
                let discord = data.discord.clone();
                let accounts = [data.last_fm.clone(), data.listen_brainz.clone()];
                drop(data);
                if let Some(id) = discord.filter(|_| hub.rev() == v) {
                    let error = "Open Discord to share playback";
                    if !present(&mut ipc, &id, &song, album, clock) {
                        hub.issue(Some(error.into()))
                    } else if let Ok(mut issue) = hub.0.issue.lock() {
                        if issue.as_deref() == Some(error) {
                            *issue = None;
                        }
                    }
                }
                if enabled {
                    for (service, account) in [Service::LastFm, Service::ListenBrainz]
                        .into_iter()
                        .zip(accounts)
                    {
                        if let Some(account) = account.filter(|_| hub.rev() == v) {
                            let p = Pending {
                                service,
                                account,
                                song: song.clone(),
                                action: Action::Now,
                                id: Uuid::new_v4(),
                                attempts: 0,
                                next: 0,
                            };
                            if let Err(err) = deliver(&hub, &p) {
                                hub.issue(Some(err))
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if last.elapsed() < Duration::from_secs(1) || !hub.0.enabled.load(Ordering::Acquire) {
            continue;
        }
        let next = hub
            .0
            .data
            .lock()
            .ok()
            .and_then(|d| d.pending.iter().find(|p| p.next <= now()).cloned());
        let Some(p) = next else { continue };
        last = Instant::now();
        let result = deliver(&hub, &p);
        if result.as_ref().err().is_some_and(|e| e == "Sharing paused") {
            continue;
        }
        let rejected = result
            .as_ref()
            .err()
            .is_some_and(|e| e == "Last.fm ignored this listen");
        let done = result.is_ok() || rejected;
        hub.issue(result.err());
        if let Err(e) = hub.update(|d| {
            if let Some(i) = d
                .pending
                .iter()
                .position(|item| item.service == p.service && item.id == p.id)
            {
                if done {
                    d.pending.remove(i);
                    d.delivered.push((p.service, p.id));
                    if d.delivered.len() > 512 {
                        d.delivered.remove(0);
                    }
                } else {
                    let pending = &mut d.pending[i];
                    pending.attempts = pending.attempts.saturating_add(1);
                    pending.next = now() + (15i64 << pending.attempts.min(8)).min(3600);
                }
            }
        }) {
            hub.issue(Some(e));
        }
    }
    clear(&mut ipc);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discord_clock_accounts_for_seek_and_tempo() {
        assert_eq!(
            playback_clock(300_000, 120_000, 40_000., 200),
            Some((280_000, 340_000))
        );
        assert_eq!(playback_clock(300_000, 0, 0., 100), None);
        let old: Sharing=serde_json::from_str(r#"{"private":false,"nowPlaying":true,"mirrorFavorites":false,"excludedArtists":[],"excludedFolders":[]}"#).unwrap();
        assert!(!old.discord_progress && !old.discord_album);
    }
    #[test]
    fn sharing_exclusions_cover_individual_and_full_credits() {
        let mut sharing = Sharing {
            excluded_artists: vec!["Matt Skiba".into()],
            ..Default::default()
        };
        assert!(sharing.excludes_artist("Andy Black; MATT SKIBA"));
        assert!(!sharing.excludes_artist("Matt Skiba & Guests"));
        sharing.excluded_artists = vec!["Andy Black; Matt Skiba".into()];
        assert!(sharing.excludes_artist("Andy Black; Matt Skiba"));
        sharing.excluded_artists = vec!["Band/Guest".into()];
        assert!(sharing.excludes_artist("Band; Guest"));
        assert!(!sharing.excludes_artist("Band"));
    }

    #[test]
    fn opt_in_threshold_privacy_and_retry_identity() {
        let mut d = Store::default();
        let mut s = Song {
            artist: "Demo".into(),
            title: "Test".into(),
            album: String::new(),
            folders: vec![],
            started: 3,
            duration: 30000,
        };
        assert!(!s.eligible(30000));
        assert_eq!(
            folder_keys("Main/Group/title.mp3"),
            vec![folder_key("main"), folder_key("Main/Group")]
        );
        s.duration = 100000;
        assert!(!s.eligible(5000));
        assert!(s.eligible(50000));
        let id = Uuid::new_v4();
        d.enqueue(&s, Action::Listen, id);
        assert!(d.pending.is_empty());
        d.last_fm = Some("one".into());
        d.listen_brainz = Some("two".into());
        for _ in 0..2 {
            d.enqueue(&s, Action::Listen, id);
        }
        assert_eq!(d.pending.len(), 2);
        d.sharing.excluded_folders = vec!["Books".into()];
        assert!(d.sharing.excludes("Demo", "books/a.mp3"));
        assert!(!d.sharing.excludes("Demo", "Bookshelf/a.mp3"));
        let previous = Uuid::new_v4();
        d.delivered.push((Service::LastFm, previous));
        d.delivered.push((Service::ListenBrainz, previous));
        d.enqueue(&s, Action::Listen, previous);
        assert_eq!(d.pending.len(), 2);
        s.folders = folder_keys("Books/Album/track.mp3");
        assert!(!d.permits(&s, Action::Listen));
        d.enqueue(&s, Action::Listen, Uuid::new_v4());
        assert_eq!(d.pending.len(), 2);
        s.folders.clear();
        d.sharing.now_playing = false;
        assert!(!d.permits(&s, Action::Now));
        assert!(!d.permits(&s, Action::Love));
        assert!(d.permits(&s, Action::Listen));
        d.sharing.private = true;
        d.enqueue(&s, Action::Listen, Uuid::new_v4());
        assert_eq!(d.pending.len(), 2);
        let out = serde_json::to_string(&d).unwrap();
        assert!(!out.contains("secret") && !out.contains("session"));
        assert_eq!(
            serde_json::from_str::<Store>(&out).unwrap().pending.len(),
            2
        );
    }
}
