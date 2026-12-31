use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    domain::{
        history::{HistoryEvent, RECENT_SECONDS},
        player::{
            PlaybackStatus, PlayerErrorEvent, PlayerQueueChangedEvent, PlayerQueueItem,
            PlayerSnapshot, PlayerStateEvent, PlayerTrackChangedEvent, QueueInsertMode, RepeatMode,
        },
        query::TrackDto,
    },
    index::db::IndexDatabase,
    library::watcher::{LibraryChangeKind, LibraryChangedEvent},
    local_settings::device_id,
    portable::{
        events::{append_and_project, append_event},
        paths::resolve_inside_root,
        workspace::{read_json, write_bounded_json},
    },
};

use super::audio_engine::{
    AudioEngine, AudioEngineEvent, AudioEngineState, EngineEndReason, EngineStartReason,
    VoxioEngine,
};
use super::sound::{Sound, SoundState};

const MAX_SESSION_BYTES: u64 = 64 * 1024 * 1024;
const SESSION_SCHEMA_VERSION: u32 = 1;
pub(crate) const MAX_QUEUE_ITEMS: usize = 10_000;
const PROGRESS_EVENT_INTERVAL: Duration = Duration::from_millis(250);
const SESSION_WRITE_INTERVAL: Duration = Duration::from_secs(5);
const CONTINUATION_WAIT: Duration = Duration::from_secs(2);

type Ticket = (Uuid, Uuid);

struct PendingMix {
    ticket: Ticket,
    tracks: std::sync::mpsc::Receiver<Vec<TrackDto>>,
}

pub struct PlayerService {
    sound: Mutex<Sound>,
    sound_path: PathBuf,
    core: Mutex<PlayerCore>,
    engine: Mutex<Option<Arc<dyn AudioEngine>>>,
    engine_generation: AtomicU64,
    library_root: Mutex<Option<PathBuf>>,
    library_database: Mutex<Option<IndexDatabase>>,
    device_id: Result<Uuid, String>,
    sessions_dir: PathBuf,
    volume_write: Mutex<Option<Instant>>,
    saved: Mutex<Option<Checkpoint>>,
    restore_position: AtomicBool,
}

#[derive(Debug)]
struct PlayerCore {
    autoplay: bool,
    suggested: HashSet<Uuid>,
    requested: Option<Ticket>,
    stop_after: Option<Uuid>,
    undo: Option<RemovedQueue>,
    play_id: Uuid,
    queue_revision: Uuid,
    library_id: Option<Uuid>,
    root_instance_hash: Option<String>,
    queue: Vec<PlayerQueueItem>,
    play_order: Vec<Uuid>,
    cursor: Option<usize>,
    status: PlaybackStatus,
    position_ms: f64,
    duration_ms: f64,
    volume: u8,
    muted: bool,
    shuffle: bool,
    repeat: RepeatMode,
    shuffle_seed: Uuid,
    primed_queue_id: Option<Uuid>,
    error: Option<String>,
    output_device: Option<String>,
    listened_ms: f64,
    history_closed: bool,
    manual_play_required: bool,
    loop_range: Option<[u32; 2]>,
}

#[derive(Debug, Deserialize, Serialize)]
struct PersistedPlayerSession {
    #[serde(default)]
    autoplay: bool,
    #[serde(default)]
    suggested: HashSet<Uuid>,
    #[serde(default)]
    queue_revision: Uuid,
    schema_version: u32,
    library_id: Option<Uuid>,
    root_instance_hash: Option<String>,
    queue: Vec<PlayerQueueItem>,
    play_order: Vec<Uuid>,
    cursor: Option<u32>,
    position_ms: f64,
    #[serde(default)]
    duration_ms: f64,
    volume: u8,
    #[serde(default)]
    muted: bool,
    shuffle: bool,
    repeat: RepeatMode,
    shuffle_seed: Uuid,
    #[serde(default)]
    listened_ms: f64,
    #[serde(default)]
    history_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Checkpoint {
    queue_revision: Uuid,
    cursor: Option<u32>,
    position_ms: f64,
    duration_ms: f64,
    volume: u8,
    muted: bool,
    repeat: RepeatMode,
    listened_ms: f64,
    history_closed: bool,
}

impl PlayerService {
    pub fn load(app_data_dir: &Path) -> Result<Arc<Self>, String> {
        let sound_path = app_data_dir.join("basis/sound-v2.json");
        Ok(Arc::new(Self {
            sound: Mutex::new(Sound::read(&sound_path).unwrap_or_default()),
            sound_path,
            core: Mutex::new(PlayerCore::default()),
            engine: Mutex::new(None),
            engine_generation: AtomicU64::new(0),
            library_root: Mutex::new(None),
            library_database: Mutex::new(None),
            device_id: device_id(app_data_dir),
            volume_write: Mutex::new(None),
            saved: Mutex::new(None),
            sessions_dir: app_data_dir.join("basis").join("sessions"),
            restore_position: AtomicBool::new(true),
        }))
    }

    pub fn attach_library(
        &self,
        root: PathBuf,
        library_id: Uuid,
        root_instance_hash: String,
        database: Option<IndexDatabase>,
    ) -> Result<(), String> {
        let engine_active = self
            .engine()?
            .as_ref()
            .and_then(|engine| engine.state().ok())
            .is_some_and(|state| state.active);
        let core = self.core()?;
        let same_library = core.library_id == Some(library_id)
            && core.root_instance_hash.as_deref() == Some(&root_instance_hash);
        let fallback_volume = core.volume;
        let fallback_muted = core.muted;
        drop(core);
        if !same_library {
            self.persist()?;
            self.engine_generation.fetch_add(1, Ordering::SeqCst);
            if let Some(engine) = self.engine()?.take() {
                engine.stop()?;
            }
        }
        *self.root()? = Some(root);
        *self.database()? = database;
        let mut restored_checkpoint = None;
        let mut core = self.core()?;
        if !same_library {
            let path = self.session_path(library_id, &root_instance_hash);
            let mut restored = match load_session(&path) {
                Ok(session) => session,
                Err(reason) => {
                    // Keep an unreadable or newer session intact before starting a fresh queue.
                    let backup = path.with_extension(format!("{}.preserved", Uuid::new_v4()));
                    fs::rename(&path, &backup)
                        .map_err(|e| format!("{reason}. Could not preserve player session: {e}"))?;
                    PlayerCore::default()
                }
            };
            let belongs_to_library = restored.library_id == Some(library_id)
                && restored.root_instance_hash.as_deref() == Some(&root_instance_hash);
            if !belongs_to_library {
                restored = PlayerCore::default();
                restored.volume = fallback_volume;
                restored.muted = fallback_muted;
            }
            if belongs_to_library && !restored.queue_revision.is_nil() {
                restored_checkpoint = Some(restored.checkpoint());
            }
            restored.library_id = Some(library_id);
            restored.root_instance_hash = Some(root_instance_hash);
            if !self.restore_position.load(Ordering::Relaxed) {
                restored.position_ms = 0.0;
                restored.listened_ms = 0.0;
                restored.history_closed = false;
            }
            if restored.current_item().is_some() {
                restored.status = PlaybackStatus::Paused;
            }
            if restored.queue_revision.is_nil() {
                restored.queue_revision = Uuid::new_v4();
            }
            *core = restored;
        } else if core.current_item().is_some() && !engine_active {
            core.status = PlaybackStatus::Paused;
        }
        drop(core);
        if !same_library {
            *self
                .saved
                .lock()
                .map_err(|_| "Session storage is unavailable".to_owned())? = restored_checkpoint;
        }
        self.persist()
    }

    pub fn snapshot(&self) -> Result<PlayerSnapshot, String> {
        // Voxio dispatches commands asynchronously. Polling here can undo a
        // just-accepted pause or seek before its event reaches the service.
        Ok(self.core()?.snapshot())
    }

    pub fn display_snapshot(&self) -> Result<PlayerSnapshot, String> {
        Ok(self.core()?.snapshot_with_queue(false))
    }
    pub fn current_id(&self) -> Result<Option<Uuid>, String> {
        Ok(self.core()?.current_item().map(|i| i.track.id))
    }
    pub fn levels(&self) -> Result<super::analysis::AudioFrame, String> {
        let engine = self.engine()?.clone();
        match engine {
            Some(e) => e.levels(),
            None => Ok(Default::default()),
        }
    }
    pub fn set_loop(
        &self,
        app: &AppHandle,
        queue_id: Uuid,
        range: Option<[u32; 2]>,
    ) -> Result<(), String> {
        let seek = {
            let mut core = self.core()?;
            if core.current_item().map(|i| i.queue_id) != Some(queue_id) {
                return Err("Track changed".into());
            }
            core.change_loop(range)?
        };
        self.reprime(app);
        if let Some(ms) = seek {
            self.seek(app, ms)?;
        }
        self.emit_state(app);
        Ok(())
    }

    pub fn configure_resume_position(&self, restore: bool) {
        self.restore_position.store(restore, Ordering::Relaxed);
    }

    pub fn lyrics_prefetch_track_id(&self) -> Result<Option<Uuid>, String> {
        Ok(self.core()?.lyrics_prefetch_track_id())
    }

    pub(crate) fn audio_levels(&self) -> Result<(u8, bool), String> {
        let c = self.core()?;
        Ok((c.volume, c.muted))
    }
    pub(crate) fn media_state(&self) -> Result<super::media_controls::MediaState, String> {
        let core = self.core()?;
        Ok(super::media_controls::MediaState {
            track: core.current_item().map(|item| item.track.clone()),
            status: core.status,
            position_ms: core.position_ms,
            duration_ms: core.duration_ms,
            volume: if core.muted {
                0.0
            } else {
                f64::from(core.volume) / 100.0
            },
        })
    }

    pub(super) fn stop(&self, app: &AppHandle) -> Result<PlayerSnapshot, String> {
        if let Some(engine) = self.engine()?.as_ref() {
            engine.stop()?;
        }
        self.engine_generation.fetch_add(1, Ordering::SeqCst);
        self.engine()?.take();
        let mut core = self.core()?;
        core.loop_range = None;
        core.stop_after = None;
        core.status = PlaybackStatus::Idle;
        core.position_ms = 0.0;
        core.primed_queue_id = None;
        drop(core);
        self.persist()?;
        self.emit_state(app);
        self.snapshot()
    }

    pub fn play_collection(
        self: &Arc<Self>,
        app: &AppHandle,
        tracks: Vec<TrackDto>,
        start: usize,
        mode: QueueInsertMode,
        chapters: Option<Vec<Option<crate::domain::player::Chapter>>>,
    ) -> Result<PlayerSnapshot, String> {
        if tracks.is_empty() {
            return Err("Cannot play an empty track collection".to_owned());
        }
        if tracks.len() > MAX_QUEUE_ITEMS {
            return Err("The requested queue exceeds the safety limit".to_owned());
        }
        let should_start = mode == QueueInsertMode::Replace;
        let position_ms = 0.;
        if let Some(chapters) = &chapters {
            if chapters.len() != tracks.len() {
                return Err("Missing chapter data".into());
            }
            for (chapter, track) in chapters.iter().zip(&tracks) {
                if let Some(c) = chapter {
                    c.validate(track.duration_ms)?;
                }
            }
        }
        if should_start {
            self.record_skipped(app);
        }
        {
            let mut core = self.core()?;
            core.insert_chapters(tracks, start, mode, chapters)?;
            core.error = None;
            if should_start {
                core.status = PlaybackStatus::Loading;
                core.position_ms = position_ms;
            }
        }
        self.persist()?;
        self.emit_queue(app);
        if should_start {
            self.start_current(app, position_ms, false)?;
        } else {
            self.reprime(app);
        }
        self.emit_state(app);
        self.snapshot()
    }

    pub fn pause(&self, app: &AppHandle) -> Result<PlayerSnapshot, String> {
        let engine = self
            .engine()?
            .clone()
            .ok_or_else(|| "No track is loaded".to_owned())?;
        {
            let mut core = self.core()?;
            engine.pause()?;
            if let Ok(state) = engine.state() {
                core.apply_engine_state(state);
            }
            core.status = PlaybackStatus::Paused;
        }
        self.persist()?;
        self.emit_state(app);
        self.snapshot()
    }

    pub fn resume(self: &Arc<Self>, app: &AppHandle) -> Result<PlayerSnapshot, String> {
        let engine = self.ensure_engine(app)?;
        let state = engine.state()?;
        let (recovering, position) = {
            let core = self.core()?;
            (core.manual_play_required, core.position_ms)
        };
        if state.active {
            if recovering {
                engine.seek(position / 1000.0)?;
            }
            engine.play()?;
            let mut core = self.core()?;
            core.manual_play_required = false;
            core.status = PlaybackStatus::Playing;
            core.error = None;
        } else {
            self.start_current(app, position, true)?;
        }
        self.emit_state(app);
        self.snapshot()
    }

    pub fn seek(&self, app: &AppHandle, position_ms: f64) -> Result<PlayerSnapshot, String> {
        if !position_ms.is_finite() {
            return Err("Playback position must be finite".to_owned());
        }
        let engine = self.engine()?.clone();
        if self.core()?.current_item().is_none() {
            return Err("No track is loaded".to_owned());
        }
        let duration = self.core()?.duration_ms;
        let position_ms =
            position_ms
                .max(0.0)
                .min(if duration > 0.0 { duration } else { f64::MAX });
        let cleared = {
            let mut core = self.core()?;
            let outside = core
                .loop_range
                .is_some_and(|[a, b]| position_ms < a as f64 || position_ms >= b as f64);
            if outside {
                core.loop_range = None;
            }
            outside
        };
        if cleared {
            self.reprime(app);
        }
        if let Some(engine) = engine {
            engine.seek(position_ms / 1000.0)?;
        }
        self.core()?.position_ms = position_ms;
        self.persist()?;
        self.emit_state(app);
        self.snapshot()
    }

    pub fn next(self: &Arc<Self>, app: &AppHandle) -> Result<PlayerSnapshot, String> {
        self.record_skipped(app);
        let moved = self.core()?.move_next(false);
        if moved {
            self.start_current(app, 0.0, false)?;
            self.emit_track_changed(app);
        } else {
            self.stop_at_queue_end(app)?;
        }
        self.persist()?;
        self.emit_state(app);
        self.snapshot()
    }

    pub fn previous(self: &Arc<Self>, app: &AppHandle) -> Result<PlayerSnapshot, String> {
        let position = self.core()?.position_ms;
        if position > 5_000.0 {
            self.record_skipped(app);
            self.restart_listening(app)?;
            return self.seek(app, 0.0);
        }
        self.record_skipped(app);
        let moved = self.core()?.move_previous();
        if moved {
            self.start_current(app, 0.0, false)?;
            self.emit_track_changed(app);
            self.persist()?;
        } else {
            let engine_active = self
                .engine()?
                .as_ref()
                .and_then(|engine| engine.state().ok())
                .is_some_and(|state| state.active);
            if engine_active {
                self.restart_listening(app)?;
                self.seek(app, 0.0)?;
            } else {
                self.start_current(app, 0.0, false)?;
                self.persist()?;
            }
        }
        self.emit_state(app);
        self.snapshot()
    }

    pub fn set_volume(self: &Arc<Self>, app: &AppHandle, volume: u8) -> Result<(), String> {
        let volume = volume.min(100);
        {
            let mut core = self.core()?;
            if core.volume == volume {
                return Ok(());
            }
            core.volume = volume;
        }
        if let Some(engine) = self.engine()?.as_ref() {
            engine.set_volume(self.core()?.effective_gain())?;
        }
        self.emit_state(app);
        self.schedule_volume_save(app.clone())
    }

    // At most one pending writer, including during sustained slider drags.
    fn schedule_volume_save(self: &Arc<Self>, app: AppHandle) -> Result<(), String> {
        let mut pending = self
            .volume_write
            .lock()
            .map_err(|_| "Volume storage unavailable")?;
        let delay = Duration::from_millis(180);
        if pending.replace(Instant::now() + delay).is_some() {
            return Ok(());
        }
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || {
            let mut wait = delay;
            loop {
                std::thread::sleep(wait);
                let Some(player) = weak.upgrade() else { return };
                let Ok(mut pending) = player.volume_write.lock() else {
                    return;
                };
                let Some(end) = *pending else { return };
                wait = end.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    *pending = None;
                    drop(pending);
                    player.save_progress(&app);
                    return;
                }
            }
        });
        Ok(())
    }

    pub fn set_muted(&self, app: &AppHandle, muted: bool) -> Result<PlayerSnapshot, String> {
        self.core()?.muted = muted;
        if let Some(engine) = self.engine()?.as_ref() {
            engine.set_volume(self.core()?.effective_gain())?;
        }
        self.persist()?;
        self.emit_state(app);
        self.snapshot()
    }

    pub fn clear_upcoming(&self, app: &AppHandle) -> Result<PlayerSnapshot, String> {
        {
            let mut core = self.core()?;
            core.remember();
            core.clear_upcoming();
        }
        self.reprime(app);
        self.persist()?;
        self.emit_queue(app);
        self.snapshot()
    }

    pub fn set_shuffle(&self, app: &AppHandle, enabled: bool) -> Result<PlayerSnapshot, String> {
        {
            let mut core = self.core()?;
            core.set_shuffle(enabled);
        }
        self.reprime(app);
        self.persist()?;
        self.emit_queue(app);
        self.emit_state(app);
        self.snapshot()
    }

    pub fn set_repeat(
        &self,
        app: &AppHandle,
        repeat: RepeatMode,
    ) -> Result<PlayerSnapshot, String> {
        self.core()?.repeat = repeat;
        self.reprime(app);
        self.persist()?;
        self.emit_state(app);
        self.snapshot()
    }

    pub fn reorder_queue(
        &self,
        app: &AppHandle,
        queue_id: Uuid,
        target_index: u32,
    ) -> Result<PlayerSnapshot, String> {
        self.core()?
            .reorder_queue_item(queue_id, target_index as usize)?;
        self.reprime(app);
        self.persist()?;
        self.emit_queue(app);
        self.snapshot()
    }

    fn start_current(
        self: &Arc<Self>,
        app: &AppHandle,
        position_ms: f64,
        preserve_listening: bool,
    ) -> Result<(), String> {
        let engine = self.ensure_engine(app)?;
        let (relative, volume, library_id, bounds) = {
            let core = self.core()?;
            let item = core
                .current_item()
                .ok_or_else(|| "The queue has no current track".to_owned())?;
            (
                item.track.rel_path.clone(),
                core.effective_gain(),
                core.library_id,
                item.bounds(),
            )
        };
        let path = self.resolve_track_path(&relative, library_id)?;
        engine.set_volume(volume)?;
        if let Err(error) = engine.load_range(&path, position_ms / 1000.0, bounds) {
            self.fail(app, error.clone(), true);
            return Err(error);
        }
        {
            let mut core = self.core()?;
            if !preserve_listening {
                core.reset_listening();
            }
            core.manual_play_required = false;
            core.status = PlaybackStatus::Playing;
            core.position_ms = position_ms;
            core.error = None;
        }
        self.reprime(app);
        self.emit_track_changed(app);
        Ok(())
    }

    fn restart_listening(&self, app: &AppHandle) -> Result<(), String> {
        let mut core = self.core()?;
        let was_looping = core.loop_range.is_some();
        core.reset_listening();
        drop(core);
        if was_looping {
            self.reprime(app);
        }
        Ok(())
    }

    fn reprime(&self, app: &AppHandle) {
        let engine = match self.engine().ok().and_then(|engine| engine.clone()) {
            Some(engine) => engine,
            None => return,
        };
        let target = self.core().ok().and_then(|core| {
            core.automatic_next_item()
                .map(|item| (item.clone(), core.library_id))
        });
        let path = target
            .as_ref()
            .and_then(|(item, id)| self.resolve_track_path(&item.track.rel_path, *id).ok());
        match engine.prime_range(
            path.as_deref(),
            target.as_ref().and_then(|(item, _)| item.bounds()),
        ) {
            Ok(()) => {
                if let Ok(mut core) = self.core() {
                    core.primed_queue_id = path.and_then(|_| target.map(|(item, _)| item.queue_id));
                }
            }
            Err(error) => {
                if let Ok(mut core) = self.core() {
                    core.primed_queue_id = None;
                }
                self.fail(app, error, true);
            }
        }
    }

    // Only the engine event thread applies results. The worker can finish
    // after a library switch without retaining the player or touching its queue.
    fn request_continuation(&self) -> Option<PendingMix> {
        let (ticket, excluded) = self.core().ok()?.request_more()?;
        let db = self.database().ok()?.clone()?;
        let (tx, tracks) = std::sync::mpsc::channel();
        tauri::async_runtime::spawn_blocking(move || {
            let Ok(mix) = db.discover_except(
                crate::index::query::Mix::Daily,
                time::OffsetDateTime::now_utc().unix_timestamp(),
                &excluded,
            ) else {
                return;
            };
            let mut tracks = mix.tracks;
            tracks.truncate(12);
            let _ = tx.send(tracks);
        });
        Some(PendingMix { ticket, tracks })
    }

    fn continue_stopped(&self, engine: &dyn AudioEngine, ticket: Ticket) -> Result<bool, String> {
        let (relative, library) = {
            let core = self.core()?;
            let Some(item) = core.late_suggestion(ticket) else {
                return Ok(false);
            };
            (item.track.rel_path.clone(), core.library_id)
        };
        let path = self.resolve_track_path(&relative, library)?;
        // Recheck after filesystem access. Serialize the final dispatch with Pause.
        self.core()?.continue_stopped(engine, ticket, &path)
    }

    fn settle_end(&self, app: &AppHandle, engine: &dyn AudioEngine, ticket: Ticket) {
        match self.continue_stopped(engine, ticket) {
            Ok(true) => {
                self.emit_track_changed(app);
                self.save_progress(app);
                return;
            }
            Err(error) => self.fail(app, error, true),
            Ok(false) => {}
        }
        if let Ok(mut core) = self.core() {
            if core.play_id != ticket.0 || core.status != PlaybackStatus::Playing {
                return;
            }
            core.status = PlaybackStatus::Idle;
            core.stop_after = None;
            core.position_ms = core.duration_ms;
            core.primed_queue_id = None;
        }
        self.emit_track_changed(app);
        self.emit_state(app);
        self.save_progress(app);
    }

    fn stop_at_queue_end(&self, app: &AppHandle) -> Result<(), String> {
        if let Some(engine) = self.engine()?.as_ref() {
            engine.stop()?;
        }
        let mut core = self.core()?;
        core.loop_range = None;
        core.stop_after = None;
        core.status = PlaybackStatus::Idle;
        core.position_ms = core.duration_ms;
        core.primed_queue_id = None;
        drop(core);
        self.emit_track_changed(app);
        Ok(())
    }

    pub fn playback_details(
        &self,
        id: Uuid,
    ) -> Result<Option<super::sound::PlaybackDetails>, String> {
        let slot = self.engine()?;
        let Some(engine) = slot.as_ref() else {
            return Ok(None);
        };
        if self.current_id()? != Some(id) {
            return Ok(None);
        }
        let sound = self
            .sound
            .lock()
            .map_err(|_| "Audio settings unavailable")?;
        engine.details(&sound)
    }

    pub fn sound(&self, app: &AppHandle, request: Option<Sound>) -> Result<SoundState, String> {
        let outputs = VoxioEngine::outputs()?;
        let mut slot = self.engine()?;
        let mut current = self
            .sound
            .lock()
            .map_err(|_| "Audio settings unavailable")?;
        if let Some(next) = request {
            next.validate()?;
            if next
                .output
                .as_ref()
                .is_some_and(|id| !outputs.iter().any(|(k, _)| k == id))
            {
                return Err("Select an available output".into());
            }
            let switch = current.output != next.output;
            next.write(&self.sound_path)?;
            if switch {
                self.engine_generation.fetch_add(1, Ordering::SeqCst);
                if let Some(old) = slot.take() {
                    let mut core = self.core()?;
                    if let Ok(state) = old.state() {
                        core.apply_engine_state(state)
                    }
                    if core.current_item().is_some() {
                        core.status = PlaybackStatus::Paused;
                        core.manual_play_required = true;
                    }
                    core.primed_queue_id = None;
                    drop(core);
                    let _ = old.stop();
                }
                self.core()?.output_device = outputs
                    .iter()
                    .find(|(id, _)| Some(id) == next.output.as_ref())
                    .map(|(_, name)| name.clone());
            } else if let Some(e) = slot.as_ref() {
                if let Err(err) = e.configure(&next) {
                    current.write(&self.sound_path)?;
                    return Err(err);
                }
            }
            *current = next;
            let settings = current.clone();
            drop(current);
            drop(slot);
            if switch {
                self.save_progress(app);
                self.emit_state(app)
            }
            return Ok(SoundState { settings, outputs });
        }
        Ok(SoundState {
            settings: current.clone(),
            outputs,
        })
    }

    fn ensure_engine(self: &Arc<Self>, app: &AppHandle) -> Result<Arc<dyn AudioEngine>, String> {
        let mut engine_slot = self.engine()?;
        if let Some(engine) = engine_slot.as_ref() {
            return Ok(Arc::clone(engine));
        }
        let mut options = self
            .sound
            .lock()
            .map_err(|_| "Audio settings unavailable")?;
        let root = self.root()?.clone();
        let database = self.database()?.clone();
        let lookup = root
            .zip(database)
            .map(|(root, db)| super::gain::lookup(root, db));
        let engine: Arc<dyn AudioEngine> = match VoxioEngine::with_sound(&options, lookup) {
            Ok(engine) => Arc::new(engine),
            Err(error) => {
                if options.output.take().is_some() {
                    let _ = options.write(&self.sound_path);
                    drop(options);
                    drop(engine_slot);
                    self.pause_for_device_change(app);
                    let _ =
                        crate::domain::player::OutputChangedEvent { available: false }.emit(app);
                    return Err("Output unavailable. Press Play to use the default device.".into());
                }
                drop(options);
                drop(engine_slot);
                self.fail(app, error.clone(), true);
                return Err(error);
            }
        };
        drop(options);
        let volume = self.core()?.effective_gain();
        engine.set_volume(volume)?;
        *engine_slot = Some(Arc::clone(&engine));
        drop(engine_slot);
        let generation = self.engine_generation.fetch_add(1, Ordering::SeqCst) + 1;
        spawn_engine_events(
            Arc::downgrade(self),
            Arc::clone(&engine),
            app.clone(),
            generation,
        );
        Ok(engine)
    }

    fn handle_engine_event(self: &Arc<Self>, app: &AppHandle, event: AudioEngineEvent) {
        if self
            .core()
            .map(|core| core.manual_play_required)
            .unwrap_or(false)
            && matches!(
                event,
                AudioEngineEvent::TrackStarted { .. }
                    | AudioEngineEvent::TrackEnded { .. }
                    | AudioEngineEvent::Stopped
                    | AudioEngineEvent::StateChanged { paused: false }
            )
        {
            return;
        }
        match event {
            AudioEngineEvent::TrackStarted {
                duration_ms,
                reason,
            } => {
                let started_at = if reason == EngineStartReason::Gapless {
                    self.engine()
                        .ok()
                        .and_then(|engine| engine.as_ref()?.state().ok())
                        .map_or(0., |s| s.position_ms)
                } else {
                    0.
                };
                let changed = if let Ok(mut core) = self.core() {
                    let changed = if reason == EngineStartReason::Gapless {
                        let changed = core.accept_primed();
                        core.reset_listening();
                        changed
                    } else {
                        true
                    };
                    core.status = PlaybackStatus::Playing;
                    if reason == EngineStartReason::Gapless || core.position_ms <= 0.0 {
                        core.position_ms = started_at;
                    }
                    core.duration_ms = duration_ms;
                    core.error = None;
                    changed
                } else {
                    false
                };
                self.reprime(app);
                if changed {
                    self.emit_track_changed(app);
                }
                self.save_progress(app);
            }
            AudioEngineEvent::TrackEnded { reason } => match reason {
                EngineEndReason::EndOfStream => {
                    let restart = self.core().ok().and_then(|c| c.loop_range);
                    if let Some([a, _]) = restart {
                        if let Err(error) = self.start_current(app, a as f64, true) {
                            self.fail(app, error, true);
                        }
                        return;
                    }
                    self.record_played(app, true);
                    // Voxio follows a natural end with either a gapless start
                    // or Stopped. A submitted prime alone doesn't tell us which.
                }
                EngineEndReason::Failed => {
                    // A broken file must not loop forever when repeat-track is enabled.
                    let moved = self
                        .core()
                        .map(|mut core| core.move_next(false))
                        .unwrap_or(false);
                    if moved {
                        let _ = self.start_current(app, 0.0, false);
                    } else {
                        let _ = self.stop_at_queue_end(app);
                    }
                }
                EngineEndReason::Interrupted => {}
            },
            AudioEngineEvent::Stopped => {
                if let Ok(mut core) = self.core() {
                    if core.status != PlaybackStatus::Loading {
                        core.status = PlaybackStatus::Idle;
                    }
                }
            }
            AudioEngineEvent::DurationResolved { duration_ms } => {
                if let Ok(mut core) = self.core() {
                    core.duration_ms = duration_ms;
                }
            }
            AudioEngineEvent::Error {
                message,
                recoverable,
            } => self.fail(app, message, recoverable),
            AudioEngineEvent::DeviceChanged { name } => {
                // Voxio emits this only after a rebind, never for initial open.
                // Pause even when names match (two endpoints can share a name).
                self.pause_for_device_change(app);
                let result = self.refresh_output_curve();
                let _ = crate::domain::player::OutputChangedEvent { available: true }.emit(app);
                if let Ok(mut core) = self.core() {
                    core.output_device = Some(name);
                    core.error = None;
                }
                if let Err(error) = result {
                    self.fail(app, error, true);
                }
            }
            AudioEngineEvent::DeviceLost { name, error } => {
                eprintln!("Audio output lost ({name}): {error}");
                let lost = self
                    .engine()
                    .ok()
                    .and_then(|e| e.as_ref().and_then(|e| e.endpoint()))
                    .is_none();
                if lost {
                    if let Ok(mut options) = self.sound.lock() {
                        if options.output.take().is_some() {
                            let _ = options.write(&self.sound_path);
                        }
                    }
                }
                self.pause_for_device_change(app);
                if let Ok(mut core) = self.core() {
                    core.output_device = None;
                }
                let _ = crate::domain::player::OutputChangedEvent { available: false }.emit(app);
                self.fail(
                    app,
                    "Audio output disconnected. Press Play to retry.".into(),
                    true,
                );
            }
            AudioEngineEvent::StateChanged { paused } => {
                if let Ok(mut core) = self.core() {
                    core.status = if paused || core.manual_play_required {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Playing
                    };
                }
            }
        }
        self.emit_state(app);
    }

    // A rebind keeps the adapter alive. Reapply the shared curve when
    // the selected device vanished, before the user explicitly resumes.
    fn refresh_output_curve(&self) -> Result<(), String> {
        let slot = self.engine()?;
        if let Some(engine) = slot.as_ref() {
            let mut config = self
                .sound
                .lock()
                .map_err(|_| "Audio settings unavailable")?;
            let fallback = engine.endpoint().is_none() && config.output.take().is_some();
            engine.configure(&config)?;
            if fallback {
                config.write(&self.sound_path)?
            }
        }
        Ok(())
    }

    fn pause_for_device_change(&self, app: &AppHandle) {
        // Pause the existing adapter on reported output loss or rebind.
        // The latch prevents delayed state/events from restoring Playing.
        if let Ok(mut core) = self.core() {
            core.manual_play_required = true;
            if core.current_item().is_some() {
                core.status = PlaybackStatus::Paused;
            }
        }
        if let Some(engine) = self.engine().ok().and_then(|slot| slot.clone()) {
            if let Err(error) = engine.pause() {
                self.fail(app, error, true);
            }
        }
        self.save_progress(app);
    }

    fn check_loop(&self, engine: &dyn AudioEngine, app: &AppHandle) {
        let Ok(state) = engine.state() else { return };
        let Ok(mut core) = self.core() else { return };
        if let Some([a, b]) = core.loop_range {
            if state.active
                && !state.paused
                && state.position_ms >= b as f64
                && core.status == PlaybackStatus::Playing
            {
                match engine.seek(a as f64 / 1000.) {
                    Ok(()) => core.position_ms = a as f64,
                    Err(e) => {
                        core.loop_range = None;
                        drop(core);
                        self.reprime(app);
                        self.fail(app, e, true);
                    }
                }
            }
        }
    }

    fn update_progress(&self) {
        let state = self
            .engine()
            .ok()
            .and_then(|engine| engine.as_ref().and_then(|engine| engine.state().ok()));
        if let (Some(state), Ok(mut core)) = (state, self.core()) {
            core.apply_engine_state(state);
        }
    }

    fn account_listened(&self, app: &AppHandle, elapsed: Duration) {
        let event = self.core().ok().and_then(|mut core| {
            if core.status == PlaybackStatus::Playing {
                if let Some(item) = core.current_item() {
                    app.state::<crate::integrations::Hub>().tick(
                        core.play_id,
                        &item.track,
                        core.duration_ms,
                        elapsed,
                        core.position_ms,
                        self.sound
                            .try_lock()
                            .ok()
                            .filter(|s| !s.bypass)
                            .map_or(100, |s| s.speed),
                    );
                }
            }
            if core.status != PlaybackStatus::Playing || core.history_closed {
                return None;
            }
            core.account_elapsed(elapsed)
        });
        if let Some(event) = event {
            if let Err(error) = self.write_history(app, event) {
                self.fail(app, error, true);
            }
        }
    }

    fn record_played(&self, app: &AppHandle, natural_completion: bool) {
        let event = self
            .core()
            .ok()
            .and_then(|mut core| core.take_played_event(natural_completion));
        if let Some((track, seconds)) = event {
            if let Err(error) = self.write_history(app, HistoryEvent::played(&track, seconds)) {
                self.fail(app, error, true);
            }
        }
    }

    fn record_skipped(&self, app: &AppHandle) {
        let event = self
            .core()
            .ok()
            .and_then(|mut core| core.take_skipped_event());
        if let Some((track, seconds)) = event {
            if let Err(error) = self.write_history(app, HistoryEvent::skipped(&track, seconds)) {
                self.fail(app, error, true);
            }
        }
    }

    fn write_history(
        &self,
        app: &AppHandle,
        event: Result<HistoryEvent, String>,
    ) -> Result<(), String> {
        let root = self
            .root()?
            .clone()
            .ok_or_else(|| "No library is attached to the player".to_owned())?;
        let database = self.database()?.clone();
        if let Some(database) = database {
            let id = self
                .core()?
                .library_id
                .ok_or("No library is attached to the player")?;
            crate::portable::manifest::existing_manifest(&root, Some(id))?;
            let saved = append_and_project(&root, &database, self.device_id.clone()?, event?)?;
            // A scan can still be running before the filesystem watcher starts.
            if saved.marks_recent() {
                if let Some(active) = app
                    .state::<AppState>()
                    .active_library()?
                    .filter(|l| l.root == root)
                {
                    let _ = LibraryChangedEvent {
                        summary: active.summary,
                        kinds: vec![LibraryChangeKind::Events],
                        changed_paths: vec![],
                        error: None,
                    }
                    .emit(app);
                }
            }
        } else {
            append_event(&root, self.device_id.clone()?, event?)?;
        }
        Ok(())
    }

    fn fail(&self, app: &AppHandle, message: String, recoverable: bool) {
        if let Ok(mut core) = self.core() {
            core.error = Some(message.clone());
            if !recoverable {
                core.status = PlaybackStatus::Error;
            }
        }
        let _ = PlayerErrorEvent {
            message,
            recoverable,
        }
        .emit(app);
        self.emit_state(app);
    }

    pub(crate) fn emit_state(&self, app: &AppHandle) {
        if let Ok(core) = self.core() {
            let event = core.state_event();
            if event.status != PlaybackStatus::Playing {
                app.state::<crate::integrations::Hub>().pause();
            }
            let available = core.current_item().is_some();
            drop(core);
            crate::desktop::shell::update(app, available, event.status == PlaybackStatus::Playing);
            let _ = event.emit(app);
        }
    }

    fn emit_track_changed(&self, app: &AppHandle) {
        let current_track = self
            .core()
            .ok()
            .and_then(|core| core.current_item().cloned());
        let _ = PlayerTrackChangedEvent { current_track }.emit(app);
    }

    pub fn refresh_metadata(&self, app: &AppHandle, tracks: Vec<TrackDto>) -> Result<(), String> {
        let tracks: HashMap<_, _> = tracks.into_iter().map(|t| (t.id, t)).collect();
        let mut core = self.core()?;
        let mut changed = false;
        for item in &mut core.queue {
            if let Some(track) = tracks.get(&item.track.id) {
                item.update_track(track.clone())?;
                changed = true;
            }
        }
        if changed {
            core.queue_revision = Uuid::new_v4();
            drop(core);
            self.emit_track_changed(app);
            self.emit_queue(app);
            self.persist()?;
        }
        Ok(())
    }

    fn emit_queue(&self, app: &AppHandle) {
        if let Ok(snapshot) = self.snapshot() {
            let _ = PlayerQueueChangedEvent {
                queue: snapshot.queue,
                play_order: snapshot.play_order,
                current_index: snapshot.current_index,
            }
            .emit_to(app, "main");
        }
    }

    fn resolve_track_path(
        &self,
        relative_path: &str,
        library_id: Option<Uuid>,
    ) -> Result<PathBuf, String> {
        let root = self
            .root()?
            .clone()
            .ok_or_else(|| "No library is attached to the player".to_owned())?;
        crate::portable::manifest::existing_manifest(&root, library_id)?;
        resolve_inside_root(&root, relative_path)
    }

    pub(crate) fn save_progress(&self, app: &AppHandle) {
        if self.persist().is_err() {
            let message =
                "Could not save playback progress. Check free space and folder permissions.";
            if self
                .core()
                .is_ok_and(|c| c.error.as_deref() != Some(message))
            {
                self.fail(app, message.into(), true);
            }
        }
    }

    fn persist(&self) -> Result<(), String> {
        let mut saved = self
            .saved
            .lock()
            .map_err(|_| "Session storage is unavailable".to_owned())?;
        let core = self.core()?;
        let (Some(library_id), Some(root_instance_hash)) =
            (core.library_id, core.root_instance_hash.as_deref())
        else {
            return Ok(());
        };
        let path = self.session_path(library_id, root_instance_hash);
        let next = core.checkpoint();
        if saved.as_ref() == Some(&next) {
            return Ok(());
        }
        if saved
            .as_ref()
            .is_some_and(|old| old.queue_revision == next.queue_revision)
        {
            drop(core);
            write_bounded_json(&path.with_extension("progress.json"), &next, 4096)?;
        } else {
            let session = core.persisted();
            drop(core);
            write_bounded_json(&path, &session, MAX_SESSION_BYTES)?;
        }
        *saved = Some(next);
        Ok(())
    }

    fn session_path(&self, library_id: Uuid, root_instance_hash: &str) -> PathBuf {
        self.sessions_dir
            .join(library_id.to_string())
            .join(format!("{root_instance_hash}.json"))
    }

    fn core(&self) -> Result<std::sync::MutexGuard<'_, PlayerCore>, String> {
        self.core
            .lock()
            .map_err(|_| "Player state is unavailable after an internal failure".to_owned())
    }

    fn engine(&self) -> Result<std::sync::MutexGuard<'_, Option<Arc<dyn AudioEngine>>>, String> {
        self.engine
            .lock()
            .map_err(|_| "Audio engine state is unavailable after an internal failure".to_owned())
    }

    fn root(&self) -> Result<std::sync::MutexGuard<'_, Option<PathBuf>>, String> {
        self.library_root
            .lock()
            .map_err(|_| "Player library state is unavailable after an internal failure".to_owned())
    }

    fn database(&self) -> Result<std::sync::MutexGuard<'_, Option<IndexDatabase>>, String> {
        self.library_database
            .lock()
            .map_err(|_| "Player library index is unavailable after an internal failure".to_owned())
    }
}

impl PlayerCore {
    fn account_elapsed(&mut self, elapsed: Duration) -> Option<Result<HistoryEvent, String>> {
        let threshold = RECENT_SECONDS * 1000.0;
        let before = self.listened_ms;
        self.listened_ms += (elapsed.as_secs_f64() * 1000.0).min(1000.0);
        if let Some((track, seconds)) = self.take_played_event(false) {
            return Some(HistoryEvent::played(&track, seconds));
        }
        // A restored checkpoint already includes the time listened before restart.
        if before < threshold && self.listened_ms >= threshold {
            return Some(HistoryEvent::recent(
                &self.current_item()?.track,
                self.listened_ms / 1000.0,
            ));
        }
        None
    }

    fn change_loop(&mut self, range: Option<[u32; 2]>) -> Result<Option<f64>, String> {
        if let Some([a, b]) = range {
            if b.saturating_sub(a) < 500 || b as f64 > self.duration_ms {
                return Err("Choose a section of at least half a second within this track".into());
            }
        }
        if range.is_some() {
            self.stop_after = None;
        }
        self.loop_range = range;
        Ok(range.map(|[a, _]| a as f64))
    }
    fn reset_listening(&mut self) {
        if !self.stopping() {
            self.stop_after = None;
        }
        self.play_id = Uuid::new_v4();
        self.loop_range = None;
        self.listened_ms = 0.0;
        self.history_closed = false;
    }

    fn take_played_event(&mut self, natural_completion: bool) -> Option<(TrackDto, f64)> {
        if self.history_closed {
            return None;
        }
        let duration_ms = if self.duration_ms > 0.0 {
            self.duration_ms
        } else {
            self.current_item()?.track.duration_ms.unwrap_or(0.0)
        };
        let reached_threshold =
            duration_ms >= 30_000.0 && self.listened_ms >= (duration_ms * 0.5).min(240_000.0);
        if !natural_completion && !reached_threshold {
            return None;
        }
        let track = self.current_item()?.track.clone();
        self.history_closed = true;
        Some((track, self.listened_ms / 1_000.0))
    }

    fn take_skipped_event(&mut self) -> Option<(TrackDto, f64)> {
        if self.history_closed {
            return None;
        }
        let track = self.current_item()?.track.clone();
        self.history_closed = true;
        Some((track, self.listened_ms / 1_000.0))
    }

    #[cfg(test)]
    fn insert_tracks(
        &mut self,
        tracks: Vec<TrackDto>,
        id: Uuid,
        mode: QueueInsertMode,
    ) -> Result<(), String> {
        let start = tracks.iter().position(|t| t.id == id).unwrap();
        self.insert_at(tracks, start, mode)
    }

    #[cfg(test)]
    fn insert_at(
        &mut self,
        tracks: Vec<TrackDto>,
        start: usize,
        mode: QueueInsertMode,
    ) -> Result<(), String> {
        self.insert_chapters(tracks, start, mode, None)
    }

    fn insert_chapters(
        &mut self,
        tracks: Vec<TrackDto>,
        start: usize,
        mode: QueueInsertMode,
        chapters: Option<Vec<Option<crate::domain::player::Chapter>>>,
    ) -> Result<(), String> {
        let resulting_len = if mode == QueueInsertMode::Replace {
            tracks.len()
        } else {
            self.queue.len().saturating_add(tracks.len())
        };
        if resulting_len > MAX_QUEUE_ITEMS {
            return Err("The queue exceeds the safety limit".to_owned());
        }
        self.queue_revision = Uuid::new_v4();
        self.undo = None;
        if mode == QueueInsertMode::Replace {
            self.suggested.clear();
        }
        let mut items = tracks
            .into_iter()
            .enumerate()
            .map(|(index, mut track)| {
                let chapter = chapters
                    .as_ref()
                    .and_then(|list| list.get(index))
                    .cloned()
                    .flatten();
                if let Some(c) = &chapter {
                    c.apply(&mut track);
                }
                PlayerQueueItem {
                    queue_id: Uuid::new_v4(),
                    track,
                    chapter,
                }
            })
            .collect::<Vec<_>>();
        match mode {
            QueueInsertMode::Replace => {
                let start_queue_id = items
                    .get(start)
                    .ok_or("Selected queue position is unavailable")?
                    .queue_id;
                self.stop_after = None;
                self.undo = None;
                self.queue = items;
                self.play_order = self.queue.iter().map(|item| item.queue_id).collect();
                self.cursor = self.play_order.iter().position(|id| *id == start_queue_id);
                self.shuffle_seed = Uuid::new_v4();
                if self.shuffle {
                    self.rebuild_shuffled_order(Vec::new(), start_queue_id);
                }
            }
            QueueInsertMode::Next => {
                let was_empty = self.queue.is_empty();
                let insertion = self
                    .current_item()
                    .and_then(|current| {
                        self.queue
                            .iter()
                            .position(|item| item.queue_id == current.queue_id)
                    })
                    .map_or(0, |index| index + 1);
                let ids = items.iter().map(|item| item.queue_id).collect::<Vec<_>>();
                self.queue.splice(insertion..insertion, items);
                let play_insertion = self.cursor.map_or(0, |index| index + 1);
                self.play_order.splice(play_insertion..play_insertion, ids);
                if was_empty && !self.play_order.is_empty() {
                    self.cursor = Some(0);
                    self.status = PlaybackStatus::Paused;
                }
            }
            QueueInsertMode::Append => {
                let was_empty = self.queue.is_empty();
                let mut ids = items.iter().map(|item| item.queue_id).collect::<Vec<_>>();
                if self.shuffle {
                    ids.sort_by_key(|id| shuffle_rank(self.shuffle_seed, *id));
                    spread_credits(
                        &mut ids,
                        &items,
                        self.play_order.last().and_then(|id| self.item(*id)),
                    );
                }
                self.queue.append(&mut items);
                self.play_order.extend(ids);
                if was_empty && !self.play_order.is_empty() {
                    self.cursor = Some(0);
                    self.status = PlaybackStatus::Paused;
                }
            }
        }
        Ok(())
    }

    fn reorder_queue_item(&mut self, queue_id: Uuid, target_index: usize) -> Result<(), String> {
        if target_index >= self.play_order.len() {
            return Err("Queue destination is outside the current order".to_owned());
        }
        let source_index = self
            .play_order
            .iter()
            .position(|id| *id == queue_id)
            .ok_or_else(|| "The requested queue item no longer exists".to_owned())?;
        if source_index == target_index {
            return Ok(());
        }
        let current = self.current_item().map(|item| item.queue_id);
        self.queue_revision = Uuid::new_v4();
        self.undo = None;
        let moved = self.play_order.remove(source_index);
        self.play_order.insert(target_index, moved);
        self.cursor = current.and_then(|id| self.play_order.iter().position(|item| *item == id));

        let positions = self
            .play_order
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index))
            .collect::<HashMap<_, _>>();
        self.queue
            .sort_by_key(|item| positions.get(&item.queue_id).copied().unwrap_or(usize::MAX));
        Ok(())
    }

    fn set_shuffle(&mut self, enabled: bool) {
        if self.shuffle == enabled {
            return;
        }
        self.queue_revision = Uuid::new_v4();
        self.undo = None;
        let Some(current) = self.current_item().map(|item| item.queue_id) else {
            self.shuffle = enabled;
            return;
        };
        if enabled {
            let history = self
                .cursor
                .map(|cursor| self.play_order[..cursor].to_vec())
                .unwrap_or_default();
            self.shuffle_seed = Uuid::new_v4();
            self.shuffle = true;
            self.rebuild_shuffled_order(history, current);
        } else {
            self.shuffle = false;
            self.play_order = self.queue.iter().map(|item| item.queue_id).collect();
            self.cursor = self.play_order.iter().position(|id| *id == current);
        }
    }

    fn rebuild_shuffled_order(&mut self, history: Vec<Uuid>, current: Uuid) {
        let excluded = history
            .iter()
            .copied()
            .chain([current])
            .collect::<HashSet<_>>();
        let recent = self
            .queue
            .iter()
            .filter_map(|item| item.track.last_recent.map(|t| (t as i64, item.queue_id)))
            .collect::<Vec<_>>();
        let mut recent = recent;
        recent.sort_unstable_by(|a, b| b.cmp(a));
        let recent = recent
            .into_iter()
            .take((self.queue.len() / 3).min(20))
            .map(|(_, id)| id)
            .collect::<HashSet<_>>();
        let mut remaining = self
            .queue
            .iter()
            .map(|item| item.queue_id)
            .filter(|id| !excluded.contains(id))
            .collect::<Vec<_>>();
        remaining
            .sort_by_cached_key(|id| (recent.contains(id), shuffle_rank(self.shuffle_seed, *id)));
        spread_credits(&mut remaining, &self.queue, self.item(current));
        self.play_order = history;
        self.play_order.push(current);
        self.cursor = Some(self.play_order.len() - 1);
        self.play_order.extend(remaining);
    }

    fn allows_continuation(&self) -> bool {
        self.autoplay
            && self.status == PlaybackStatus::Playing
            && !self.manual_play_required
            && self.repeat == RepeatMode::Off
            && self.loop_range.is_none()
            && !self.stopping()
    }
    fn wants_more(&self) -> bool {
        self.allows_continuation()
            && self.queue.len() < MAX_QUEUE_ITEMS
            && self.cursor.is_some_and(|i| i + 1 == self.play_order.len())
    }
    fn ticket(&self) -> Ticket {
        (self.play_id, self.queue_revision)
    }
    fn late_suggestion(&self, ticket: Ticket) -> Option<&PlayerQueueItem> {
        if self.ticket() != ticket || !self.allows_continuation() {
            return None;
        }
        self.automatic_next_item()
            .filter(|item| self.suggested.contains(&item.queue_id))
    }
    fn continue_stopped(
        &mut self,
        engine: &dyn AudioEngine,
        ticket: Ticket,
        path: &Path,
    ) -> Result<bool, String> {
        if self.late_suggestion(ticket).is_none() {
            return Ok(false);
        }
        engine.continue_after_end(path)?;
        self.primed_queue_id = None;
        self.move_next(true);
        self.reset_listening();
        self.duration_ms = self
            .current_item()
            .and_then(|item| item.track.duration_ms)
            .unwrap_or_default();
        self.status = PlaybackStatus::Loading;
        Ok(true)
    }
    fn request_more(&mut self) -> Option<(Ticket, HashSet<Uuid>)> {
        let ticket = (self.play_id, self.queue_revision);
        if !self.wants_more() || self.requested == Some(ticket) {
            return None;
        }
        self.requested = Some(ticket);
        Some((
            ticket,
            self.queue.iter().map(|entry| entry.track.id).collect(),
        ))
    }
    fn accept_more(&mut self, ticket: Ticket, mut tracks: Vec<TrackDto>) -> bool {
        if self.requested != Some(ticket) || ticket != (self.play_id, self.queue_revision) {
            return false;
        }
        if !self.wants_more() {
            self.requested = None;
            return false;
        }
        let len = self.queue.len();
        tracks.truncate(MAX_QUEUE_ITEMS - len);
        if tracks.is_empty()
            || self
                .insert_chapters(tracks, 0, QueueInsertMode::Append, None)
                .is_err()
        {
            return false;
        }
        self.suggested
            .extend(self.queue[len..].iter().map(|item| item.queue_id));
        true
    }
    fn set_autoplay(&mut self, enabled: bool) {
        self.autoplay = enabled;
        self.undo = None;
        self.queue_revision = Uuid::new_v4();
        self.requested = None;
        if !enabled && !self.suggested.is_empty() {
            for id in self
                .play_order
                .iter()
                .take(self.cursor.map_or(0, |i| i + 1))
            {
                self.suggested.remove(id);
            }
            self.play_order.retain(|id| !self.suggested.contains(id));
            self.queue
                .retain(|item| !self.suggested.contains(&item.queue_id));
            self.suggested.clear();
            self.undo = None;
        }
    }

    fn move_next(&mut self, automatic: bool) -> bool {
        let Some(cursor) = self.cursor else {
            return false;
        };
        if automatic && self.repeat == RepeatMode::Track {
            self.position_ms = 0.0;
            return true;
        }
        if cursor + 1 < self.play_order.len() {
            self.cursor = Some(cursor + 1);
            self.position_ms = 0.0;
            return true;
        }
        if self.repeat == RepeatMode::Queue && !self.play_order.is_empty() {
            self.cursor = Some(0);
            self.position_ms = 0.0;
            return true;
        }
        false
    }

    fn move_previous(&mut self) -> bool {
        let Some(cursor) = self.cursor else {
            return false;
        };
        if cursor > 0 {
            self.cursor = Some(cursor - 1);
            self.position_ms = 0.0;
            true
        } else {
            false
        }
    }

    fn accept_primed(&mut self) -> bool {
        let Some(primed) = self.primed_queue_id.take() else {
            return false;
        };
        if let Some(index) = self.play_order.iter().position(|id| *id == primed) {
            let changed = self.cursor != Some(index);
            self.cursor = Some(index);
            return changed;
        }
        false
    }

    fn automatic_next_item(&self) -> Option<&PlayerQueueItem> {
        if self.stopping() {
            return None;
        }
        if self.loop_range.is_some() {
            return None;
        }
        let cursor = self.cursor?;
        let queue_id = if self.repeat == RepeatMode::Track {
            *self.play_order.get(cursor)?
        } else if let Some(next) = self.play_order.get(cursor + 1) {
            *next
        } else if self.repeat == RepeatMode::Queue {
            *self.play_order.first()?
        } else {
            return None;
        };
        self.item(queue_id)
    }

    fn lyrics_prefetch_track_id(&self) -> Option<Uuid> {
        if self.status != PlaybackStatus::Playing
            || self.repeat == RepeatMode::Track
            || self.loop_range.is_some()
        {
            return None;
        }
        let cursor = self.cursor?;
        let next_queue_id = self.play_order.get(cursor + 1).copied().or_else(|| {
            (self.repeat == RepeatMode::Queue && self.play_order.len() > 1)
                .then(|| self.play_order.first().copied())
                .flatten()
        })?;
        self.item(next_queue_id).map(|item| item.track.id)
    }

    fn current_item(&self) -> Option<&PlayerQueueItem> {
        self.cursor
            .and_then(|index| self.play_order.get(index))
            .and_then(|id| self.item(*id))
    }

    fn item(&self, queue_id: Uuid) -> Option<&PlayerQueueItem> {
        self.queue.iter().find(|item| item.queue_id == queue_id)
    }

    fn effective_gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            volume_to_linear(self.volume)
        }
    }

    fn clear_upcoming(&mut self) {
        self.autoplay = false;
        self.suggested.clear();
        self.queue_revision = Uuid::new_v4();
        let keep = self.cursor.map_or(0, |cursor| cursor + 1);
        self.play_order.truncate(keep);
        let retained: HashSet<_> = self.play_order.iter().copied().collect();
        self.queue.retain(|item| retained.contains(&item.queue_id));
        self.primed_queue_id = None;
    }

    fn apply_engine_state(&mut self, state: AudioEngineState) {
        // A progress poll can finish after pause or seek. Transport status
        // belongs to commands and StateChanged, never to a sampled clock.
        if self.manual_play_required
            || self.status != PlaybackStatus::Playing
            || !state.active
            || state.paused
        {
            return;
        }
        self.position_ms = finite_nonnegative(state.position_ms);
        if state.duration_ms > 0.0 {
            self.duration_ms = finite_nonnegative(state.duration_ms);
        }
    }

    fn state_event(&self) -> PlayerStateEvent {
        PlayerStateEvent {
            autoplay: self.autoplay,
            stop_after: self.stop_after,
            can_undo: Some(self.undo.is_some()),
            status: self.status,
            position_ms: finite_nonnegative(self.position_ms),
            duration_ms: finite_nonnegative(self.duration_ms),
            volume: self.volume,
            muted: self.muted,
            shuffle: self.shuffle,
            repeat: self.repeat,
            error: self.error.clone(),
            output_device: self.output_device.clone(),
            loop_range: self.loop_range,
        }
    }

    fn snapshot(&self) -> PlayerSnapshot {
        self.snapshot_with_queue(true)
    }
    fn snapshot_with_queue(&self, include_queue: bool) -> PlayerSnapshot {
        PlayerSnapshot {
            autoplay: self.autoplay,
            stop_after: self.stop_after,
            can_undo: Some(self.undo.is_some()),
            status: self.status,
            queue: if include_queue {
                self.queue.clone()
            } else {
                Vec::new()
            },
            play_order: if include_queue {
                self.play_order.clone()
            } else {
                Vec::new()
            },
            current_index: self
                .cursor
                .filter(|_| include_queue)
                .and_then(|index| u32::try_from(index).ok()),
            current_track: self.current_item().cloned(),
            position_ms: finite_nonnegative(self.position_ms),
            duration_ms: finite_nonnegative(self.duration_ms),
            volume: self.volume,
            muted: self.muted,
            shuffle: self.shuffle,
            repeat: self.repeat,
            error: self.error.clone(),
            output_device: self.output_device.clone(),
            loop_range: self.loop_range,
        }
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            queue_revision: self.queue_revision,
            cursor: self.cursor.map(|index| index as u32),
            position_ms: finite_nonnegative(self.position_ms),
            duration_ms: finite_nonnegative(self.duration_ms),
            volume: self.volume,
            muted: self.muted,
            repeat: self.repeat,
            listened_ms: finite_nonnegative(self.listened_ms),
            history_closed: self.history_closed,
        }
    }

    fn persisted(&self) -> PersistedPlayerSession {
        PersistedPlayerSession {
            autoplay: self.autoplay,
            suggested: self.suggested.clone(),
            schema_version: SESSION_SCHEMA_VERSION,
            queue_revision: self.queue_revision,
            library_id: self.library_id,
            root_instance_hash: self.root_instance_hash.clone(),
            queue: self.queue.clone(),
            play_order: self.play_order.clone(),
            cursor: self.cursor.and_then(|index| u32::try_from(index).ok()),
            position_ms: finite_nonnegative(self.position_ms),
            duration_ms: finite_nonnegative(self.duration_ms),
            volume: self.volume,
            muted: self.muted,
            shuffle: self.shuffle,
            repeat: self.repeat,
            shuffle_seed: self.shuffle_seed,
            listened_ms: finite_nonnegative(self.listened_ms),
            history_closed: self.history_closed,
        }
    }
}

impl Default for PlayerCore {
    fn default() -> Self {
        Self {
            autoplay: false,
            suggested: HashSet::new(),
            requested: None,
            play_id: Uuid::new_v4(),
            queue_revision: Uuid::new_v4(),
            library_id: None,
            root_instance_hash: None,
            queue: Vec::new(),
            play_order: Vec::new(),
            cursor: None,
            status: PlaybackStatus::Idle,
            position_ms: 0.0,
            duration_ms: 0.0,
            volume: 80,
            muted: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            shuffle_seed: Uuid::new_v4(),
            primed_queue_id: None,
            error: None,
            output_device: None,
            listened_ms: 0.0,
            history_closed: false,
            manual_play_required: false,
            loop_range: None,
            stop_after: None,
            undo: None,
        }
    }
}

impl TryFrom<PersistedPlayerSession> for PlayerCore {
    type Error = String;

    fn try_from(session: PersistedPlayerSession) -> Result<Self, Self::Error> {
        if session.schema_version != SESSION_SCHEMA_VERSION
            || session.queue.len() > MAX_QUEUE_ITEMS
            || session.queue.iter().any(|item| {
                item.chapter
                    .as_ref()
                    .is_some_and(|c| c.validate(None).is_err())
            })
            || session.volume > 100
            || !session.position_ms.is_finite()
            || session.position_ms < 0.0
            || !session.duration_ms.is_finite()
            || session.duration_ms < 0.0
            || !session.listened_ms.is_finite()
            || session.listened_ms < 0.0
        {
            return Err("Player session is invalid or unsupported".to_owned());
        }
        let queue_ids = session
            .queue
            .iter()
            .map(|item| item.queue_id)
            .collect::<HashSet<_>>();
        let ordered_ids = session.play_order.iter().copied().collect::<HashSet<_>>();
        if queue_ids.len() != session.queue.len()
            || !session.suggested.is_subset(&queue_ids)
            || (!session.autoplay && !session.suggested.is_empty())
            || session.play_order.len() != session.queue.len()
            || ordered_ids.len() != session.play_order.len()
            || session.play_order.iter().any(|id| !queue_ids.contains(id))
        {
            return Err("Player session queue order is invalid".to_owned());
        }
        let cursor = session.cursor.and_then(|index| usize::try_from(index).ok());
        if cursor.is_some_and(|index| index >= session.play_order.len()) {
            return Err("Player session cursor is invalid".to_owned());
        }
        let duration_ms = if session.duration_ms > 0.0 {
            session.duration_ms
        } else {
            cursor
                .and_then(|index| session.play_order.get(index))
                .and_then(|queue_id| session.queue.iter().find(|item| item.queue_id == *queue_id))
                .and_then(|item| item.track.duration_ms)
                .map(finite_nonnegative)
                .unwrap_or(0.0)
        };
        Ok(Self {
            autoplay: session.autoplay,
            suggested: session.suggested,
            requested: None,
            play_id: Uuid::new_v4(),
            queue_revision: session.queue_revision,
            library_id: session.library_id,
            root_instance_hash: session.root_instance_hash,
            queue: session.queue,
            play_order: session.play_order,
            cursor,
            status: if cursor.is_some() {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Idle
            },
            position_ms: session.position_ms,
            duration_ms,
            volume: session.volume,
            muted: session.muted,
            shuffle: session.shuffle,
            repeat: session.repeat,
            shuffle_seed: session.shuffle_seed,
            primed_queue_id: None,
            error: None,
            output_device: None,
            listened_ms: session.listened_ms,
            history_closed: session.history_closed,
            manual_play_required: false,
            loop_range: None,
            stop_after: None,
            undo: None,
        })
    }
}

fn load_session(path: &Path) -> Result<PlayerCore, String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(PlayerCore::default());
    }
    let mut session: PersistedPlayerSession = read_json(path, "Player session", MAX_SESSION_BYTES)?;
    let checkpoint = path.with_extension("progress.json");
    if !session.queue_revision.is_nil() {
        if let Some(p) = read_json::<Checkpoint>(&checkpoint, "Playback progress", 4096)
            .ok()
            .filter(|p| {
                p.queue_revision == session.queue_revision
                    && p.cursor.is_none_or(|i| (i as usize) < session.queue.len())
                    && p.volume <= 100
                    && p.position_ms >= 0.
                    && p.duration_ms >= 0.
                    && p.listened_ms >= 0.
            })
        {
            session.cursor = p.cursor;
            session.position_ms = p.position_ms;
            session.duration_ms = p.duration_ms;
            session.volume = p.volume;
            session.muted = p.muted;
            session.repeat = p.repeat;
            session.listened_ms = p.listened_ms;
            session.history_closed = p.history_closed;
        }
    }
    session.try_into()
}

#[derive(Default)]
struct Continuation {
    pending: Option<PendingMix>,
    ended: Option<Ticket>,
    stopped_at: Option<Instant>,
}

impl Continuation {
    fn observe(&mut self, event: &AudioEngineEvent, core: &PlayerCore) -> bool {
        match event {
            AudioEngineEvent::TrackEnded {
                reason: EngineEndReason::EndOfStream,
            } if core.status == PlaybackStatus::Playing
                && core.loop_range.is_none()
                && !core.manual_play_required =>
            {
                self.ended = Some(core.ticket());
            }
            AudioEngineEvent::Stopped if self.ended.is_some() => {
                self.stopped_at = Some(Instant::now());
                return true;
            }
            AudioEngineEvent::TrackStarted { .. }
            | AudioEngineEvent::DeviceChanged { .. }
            | AudioEngineEvent::DeviceLost { .. }
            | AudioEngineEvent::StateChanged { paused: true } => {
                self.ended = None;
                self.stopped_at = None;
            }
            _ => {}
        }
        false
    }

    fn poll(&mut self, core: &mut PlayerCore) -> bool {
        let Some(job) = &self.pending else {
            return false;
        };
        let ticket = job.ticket;
        if ticket != core.ticket()
            || !core.wants_more()
            || self
                .stopped_at
                .is_some_and(|at| at.elapsed() >= CONTINUATION_WAIT)
        {
            self.pending = None;
            if core.requested == Some(ticket) {
                core.requested = None;
            }
            return false;
        }
        let result = job.tracks.try_recv();
        if matches!(&result, Err(std::sync::mpsc::TryRecvError::Empty)) {
            return false;
        }
        self.pending = None;
        let accepted = result.is_ok_and(|tracks| core.accept_more(ticket, tracks));
        if accepted && self.ended == Some(ticket) {
            self.ended = Some(core.ticket());
        }
        accepted
    }
}

fn spawn_engine_events(
    service: Weak<PlayerService>,
    engine: Arc<dyn AudioEngine>,
    app: AppHandle,
    generation: u64,
) {
    std::thread::spawn(move || {
        let mut last_write = Instant::now();
        let mut last_account = Instant::now();
        let mut last_publish = Instant::now();
        let mut continuation = Continuation::default();
        loop {
            let Some(service) = service.upgrade() else {
                break;
            };
            if service.engine_generation.load(Ordering::SeqCst) != generation {
                break;
            }
            let playing = service
                .core()
                .is_ok_and(|c| c.status == PlaybackStatus::Playing);
            let looping = playing && service.core().is_ok_and(|c| c.loop_range.is_some());
            let event = engine.receive_event(if looping || continuation.pending.is_some() {
                Duration::from_millis(25)
            } else if playing {
                PROGRESS_EVENT_INTERVAL
            } else {
                Duration::from_secs(1)
            });
            let elapsed = last_account.elapsed();
            last_account = Instant::now();
            if service.engine_generation.load(Ordering::SeqCst) != generation {
                break;
            }
            if playing && continuation.ended.is_none() {
                service.account_listened(&app, elapsed);
            }
            if let Some(event) = event {
                let defer_stop = service
                    .core()
                    .is_ok_and(|core| continuation.observe(&event, &core));
                if !defer_stop {
                    service.handle_engine_event(&app, event);
                }
            } else if playing && continuation.ended.is_none() {
                if looping {
                    service.check_loop(engine.as_ref(), &app);
                }
                if last_publish.elapsed() >= PROGRESS_EVENT_INTERVAL {
                    service.update_progress();
                    service.emit_state(&app);
                    last_publish = Instant::now();
                }
            }
            if continuation.pending.is_none() && continuation.ended.is_none() {
                continuation.pending = service.request_continuation();
            }
            if continuation.pending.is_some()
                && service.core().is_ok_and(|mut c| continuation.poll(&mut c))
            {
                if continuation.ended.is_none() && engine.state().is_ok_and(|s| s.active) {
                    service.reprime(&app);
                }
                service.emit_queue(&app);
                service.save_progress(&app);
            }
            if continuation.stopped_at.is_some() && continuation.pending.is_none() {
                if let Some(ticket) = continuation.ended.take() {
                    service.settle_end(&app, engine.as_ref(), ticket);
                }
                continuation.stopped_at = None;
            }
            if playing && last_write.elapsed() >= SESSION_WRITE_INTERVAL {
                service.save_progress(&app);
                last_write = Instant::now();
            }
        }
    });
}

fn spread_credits(order: &mut [Uuid], items: &[PlayerQueueItem], before: Option<&PlayerQueueItem>) {
    use crate::domain::metadata::comparison_key;
    let credit = |item: &PlayerQueueItem| {
        let track = &item.track;
        let artist = track
            .artists
            .first()
            .or(track.artist.as_ref())
            .map(|s| comparison_key(s))
            .unwrap_or_default();
        let album = track
            .album
            .as_ref()
            .map(|s| comparison_key(s))
            .unwrap_or_default();
        (artist, album)
    };
    let credits = items
        .iter()
        .map(|i| (i.queue_id, credit(i)))
        .collect::<HashMap<_, _>>();
    let mut previous = before.map(credit).unwrap_or_default();
    let mut older = String::new();
    for i in 0..order.len() {
        // Bound lookahead so a one-artist queue stays linear in size.
        let mut best = (u8::MAX, i);
        for (n, id) in order.iter().enumerate().skip(i).take(24) {
            let (artist, album) = &credits[id];
            let penalty = 4 * u8::from(!artist.is_empty() && *artist == previous.0)
                + 2 * u8::from(!album.is_empty() && *album == previous.1)
                + u8::from(!artist.is_empty() && *artist == older);
            if penalty < best.0 {
                best = (penalty, n);
            }
            if penalty == 0 {
                break;
            }
        }
        order[i..=best.1].rotate_right(1);
        older = previous.0;
        previous = credits[&order[i]].clone();
    }
}

fn shuffle_rank(seed: Uuid, queue_id: Uuid) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(seed.as_bytes());
    hasher.update(queue_id.as_bytes());
    *hasher.finalize().as_bytes()
}

fn volume_to_linear(volume: u8) -> f32 {
    let perceptual = f32::from(volume.min(100)) / 100.0;
    perceptual * perceptual
}

fn finite_nonnegative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[derive(Debug)]
struct RemovedQueue {
    autoplay: bool,
    suggested: HashSet<Uuid>,
    items: Vec<PlayerQueueItem>,
    order: Vec<Uuid>,
    shuffle: bool,
}

#[derive(Deserialize, Serialize, specta::Type)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum QueueAction {
    Remove { id: Uuid },
    Undo,
    StopAfter,
    Autoplay { enabled: bool },
    Save { slot: u8 },
    Restore { slot: u8 },
}

impl PlayerCore {
    fn stopping(&self) -> bool {
        self.stop_after
            .is_some_and(|id| self.current_item().is_some_and(|i| i.queue_id == id))
    }
    fn remember(&mut self) {
        self.undo = Some(RemovedQueue {
            autoplay: self.autoplay,
            suggested: self.suggested.clone(),
            items: self.queue.clone(),
            order: self.play_order.clone(),
            shuffle: self.shuffle,
        });
    }
    fn remove_upcoming(&mut self, id: Uuid) -> Result<(), String> {
        if !self
            .play_order
            .iter()
            .skip(self.cursor.map_or(0, |n| n + 1))
            .any(|v| *v == id)
        {
            return Err("Select an upcoming track".into());
        }
        self.remember();
        self.suggested.remove(&id);
        self.queue.retain(|item| item.queue_id != id);
        self.play_order.retain(|v| *v != id);
        self.queue_revision = Uuid::new_v4();
        Ok(())
    }
    fn undo_remove(&mut self) -> Result<(), String> {
        let current = self.current_item().map(|i| i.queue_id);
        let removed = self.undo.take().ok_or("Nothing to restore")?;
        self.autoplay = removed.autoplay;
        self.suggested = removed.suggested;
        self.queue = removed.items;
        self.play_order = removed.order;
        self.shuffle = removed.shuffle;
        self.cursor = current.and_then(|id| self.play_order.iter().position(|v| *v == id));
        self.queue_revision = Uuid::new_v4();
        Ok(())
    }
}

impl PlayerService {
    pub fn queue_action(
        &self,
        app: &AppHandle,
        action: QueueAction,
    ) -> Result<PlayerSnapshot, String> {
        match action {
            QueueAction::Remove { id } => self.core()?.remove_upcoming(id)?,
            QueueAction::Undo => self.core()?.undo_remove()?,
            QueueAction::Autoplay { enabled } => self.core()?.set_autoplay(enabled),
            QueueAction::StopAfter => {
                let mut core = self.core()?;
                core.stop_after = if core.stopping() {
                    None
                } else {
                    core.loop_range = None;
                    Some(core.current_item().ok_or("No current track")?.queue_id)
                };
            }
            QueueAction::Save { slot } | QueueAction::Restore { slot } => {
                if !(1..=3).contains(&slot) {
                    return Err("Invalid session slot".into());
                }
                let core = self.core()?;
                let id = core.library_id.ok_or("No library")?;
                let hash = core.root_instance_hash.clone().ok_or("No library")?;
                let path = self
                    .session_path(id, &hash)
                    .with_extension(format!("slot-{slot}.json"));
                if matches!(action, QueueAction::Save { .. }) {
                    if core.current_item().is_none() {
                        return Err("Empty queue".into());
                    }
                    let saved = core.persisted();
                    drop(core);
                    if path.exists() {
                        let _: PlayerCore = load_session(&path)?;
                    }
                    write_bounded_json(&path, &saved, MAX_SESSION_BYTES)?;
                    return self.snapshot();
                }
                drop(core);
                if !path.exists() {
                    return Err("This session is empty".into());
                }
                let mut restored = load_session(&path)?;
                if restored.library_id != Some(id)
                    || restored.root_instance_hash.as_ref() != Some(&hash)
                    || restored.current_item().is_none()
                {
                    return Err("Invalid saved session".into());
                }
                let paths = restored
                    .queue
                    .iter()
                    .map(|q| q.track.rel_path.clone())
                    .collect::<Vec<_>>();
                let tracks = self
                    .database()?
                    .as_ref()
                    .ok_or("Library unavailable")?
                    .tracks_by_paths(&paths)?;
                for (item, track) in restored.queue.iter_mut().zip(tracks) {
                    item.update_track(track.ok_or("Session contains unavailable tracks")?)?;
                }
                let mut engine = self.engine()?;
                let mut core = self.core()?;
                if core.library_id != Some(id) || core.root_instance_hash.as_ref() != Some(&hash) {
                    return Err("Music folder changed".into());
                }
                if let Some(output) = engine.take() {
                    self.engine_generation.fetch_add(1, Ordering::SeqCst);
                    output.stop()?;
                }
                restored.volume = core.volume;
                restored.muted = core.muted;
                restored.status = PlaybackStatus::Paused;
                restored.queue_revision = Uuid::new_v4();
                *core = restored;
                drop(core);
                drop(engine);
                self.emit_track_changed(app);
            }
        }
        self.reprime(app);
        self.persist()?;
        self.emit_queue(app);
        self.emit_state(app);
        self.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use uuid::Uuid;

    use crate::domain::{
        player::{PlaybackStatus, QueueInsertMode, RepeatMode},
        query::TrackDto,
    };

    use super::{volume_to_linear, PersistedPlayerSession, PlayerCore, PlayerService};

    #[test]
    fn mute_roundtrips_without_changing_selected_volume_and_legacy_defaults_off() {
        let mut core = PlayerCore {
            volume: 37,
            muted: true,
            ..PlayerCore::default()
        };
        assert_eq!(core.effective_gain(), 0.0);
        let restored = PlayerCore::try_from(core.persisted()).unwrap();
        assert!(restored.muted);
        assert_eq!(restored.volume, 37);
        core.muted = false;
        assert_eq!(core.effective_gain(), volume_to_linear(37));
        let mut legacy = serde_json::to_value(core.persisted()).unwrap();
        legacy.as_object_mut().unwrap().remove("muted");
        let restored =
            PlayerCore::try_from(serde_json::from_value::<PersistedPlayerSession>(legacy).unwrap())
                .unwrap();
        assert!(!restored.muted);
        assert_eq!(restored.volume, 37);
    }

    #[test]
    fn clearing_upcoming_preserves_current_history_position_and_shuffle_restore() {
        let tracks = (0..5).map(track).collect::<Vec<_>>();
        let mut core = PlayerCore::default();
        core.insert_tracks(tracks.clone(), tracks[1].id, QueueInsertMode::Replace)
            .unwrap();
        core.set_shuffle(true);
        core.position_ms = 420.0;
        core.status = PlaybackStatus::Playing;
        let cursor = core.cursor.unwrap();
        let retained = core.play_order[..=cursor].to_vec();
        let current = core.current_item().unwrap().queue_id;
        core.clear_upcoming();
        assert_eq!(core.play_order, retained);
        assert_eq!(core.current_item().unwrap().queue_id, current);
        assert_eq!(core.position_ms, 420.0);
        assert_eq!(core.status, PlaybackStatus::Playing);
        let mut restored = PlayerCore::try_from(core.persisted()).unwrap();
        restored.set_shuffle(false);
        assert_eq!(restored.queue.len(), retained.len());
        assert_eq!(restored.current_item().unwrap().queue_id, current);
        let mut empty = PlayerCore::default();
        empty.clear_upcoming();
        assert!(empty.queue.is_empty());
    }

    #[test]
    fn lyric_prefetch_target_is_exactly_the_next_playing_queue_item() {
        let tracks = (0..3).map(track).collect::<Vec<_>>();
        let mut core = PlayerCore::default();
        core.insert_tracks(tracks.clone(), tracks[0].id, QueueInsertMode::Replace)
            .unwrap();
        core.status = PlaybackStatus::Playing;
        assert_eq!(core.lyrics_prefetch_track_id(), Some(tracks[1].id));

        core.repeat = RepeatMode::Track;
        assert_eq!(core.lyrics_prefetch_track_id(), None);
        core.repeat = RepeatMode::Queue;
        core.cursor = Some(2);
        assert_eq!(core.lyrics_prefetch_track_id(), Some(tracks[0].id));
        core.status = PlaybackStatus::Paused;
        assert_eq!(core.lyrics_prefetch_track_id(), None);
    }

    #[test]
    fn output_recovery_cannot_overwrite_paused_position_until_explicit_play() {
        let mut core = PlayerCore {
            manual_play_required: true,
            status: PlaybackStatus::Paused,
            position_ms: 4200.0,
            ..PlayerCore::default()
        };
        let recovering = super::AudioEngineState {
            active: true,
            paused: false,
            position_ms: 0.0,
            duration_ms: 10000.0,
        };
        core.apply_engine_state(recovering);
        assert_eq!(core.status, PlaybackStatus::Paused);
        assert_eq!(core.position_ms, 4200.0);
        core.manual_play_required = false;
        core.apply_engine_state(recovering);
        assert_eq!(core.status, PlaybackStatus::Paused);
        assert_eq!(core.position_ms, 4200.0);
        core.status = PlaybackStatus::Playing;
        core.apply_engine_state(recovering);
        assert_eq!(core.position_ms, 0.0);
        assert_eq!(core.status, PlaybackStatus::Playing);
    }

    #[test]
    #[ignore = "opens the default audio device at zero player volume"]
    fn real_daily_continuation_at_end_of_queue() {
        exercise_daily_continuation(false);
    }

    #[test]
    #[ignore = "opens the default audio device at zero player volume"]
    fn real_daily_continuation_after_decoder_stops() {
        exercise_daily_continuation(true);
    }

    fn exercise_daily_continuation(delayed: bool) {
        use super::{AudioEngine, AudioEngineEvent, EngineStartReason, VoxioEngine};
        use std::{
            fs,
            time::{Duration, Instant},
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        fs::create_dir(&root).unwrap();
        for name in ["one.wav", "two.wav"] {
            fs::write(
                root.join(name),
                include_bytes!("../../../fixtures/library-a/Café/four.wav"),
            )
            .unwrap();
        }
        let library =
            crate::library::service::open_library(root.clone(), dir.path(), dir.path()).unwrap();
        crate::library::scanner::scan_library(
            &library.root,
            library.summary.library_id,
            &library.database,
            &library.artwork_cache_dir,
            |_| {},
        )
        .unwrap();
        let first = library
            .database
            .tracks_by_paths(&["one.wav".into()])
            .unwrap()
            .remove(0)
            .unwrap();
        let mut core = PlayerCore::default();
        core.insert_at(vec![first], 0, QueueInsertMode::Replace)
            .unwrap();
        core.set_autoplay(true);
        let engine = VoxioEngine::open().unwrap();
        engine.set_volume(0.).unwrap();
        engine.load_and_play(&root.join("one.wav"), 0.).unwrap();
        let mut continuation = super::Continuation::default();
        let mut withheld = None;
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            let Some(event) = engine.receive_event(Duration::from_millis(100)) else {
                continue;
            };
            let stopped = continuation.observe(&event, &core);
            match event {
                AudioEngineEvent::TrackStarted {
                    reason: EngineStartReason::Gapless,
                    ..
                } => {
                    assert!(!delayed);
                    assert!(core.accept_primed());
                    assert_eq!(core.current_item().unwrap().track.rel_path, "two.wav");
                    engine.stop().unwrap();
                    return;
                }
                AudioEngineEvent::TrackStarted { .. } => {
                    if core.status == PlaybackStatus::Loading {
                        assert_eq!(core.current_item().unwrap().track.rel_path, "two.wav");
                        assert_eq!(core.queue.len(), 2);
                        engine.stop().unwrap();
                        return;
                    }
                    core.status = PlaybackStatus::Playing;
                    let (ticket, excluded) = core.request_more().unwrap();
                    let mix = library
                        .database
                        .discover_except(
                            crate::index::query::Mix::Daily,
                            time::OffsetDateTime::now_utc().unix_timestamp(),
                            &excluded,
                        )
                        .unwrap();
                    let (tx, tracks) = std::sync::mpsc::channel();
                    continuation.pending = Some(super::PendingMix { ticket, tracks });
                    if delayed {
                        withheld = Some((tx, mix.tracks));
                        continue;
                    }
                    tx.send(mix.tracks).unwrap();
                    assert!(continuation.poll(&mut core));
                    let next = core.automatic_next_item().unwrap();
                    engine
                        .prime_next(Some(&root.join(&next.track.rel_path)))
                        .unwrap();
                    core.primed_queue_id = Some(next.queue_id);
                }
                AudioEngineEvent::Stopped if stopped => {
                    if let Some((tx, tracks)) = withheld.take() {
                        assert!(!continuation.poll(&mut core));
                        tx.send(tracks).unwrap();
                        assert!(continuation.poll(&mut core));
                    }
                    let ticket = continuation.ended.unwrap();
                    assert!(core
                        .continue_stopped(&engine, ticket, &root.join("two.wav"))
                        .unwrap());
                }
                AudioEngineEvent::Error { message, .. } => panic!("{message}"),
                _ => (),
            }
        }
        panic!("no handoff to the recommended track");
    }

    #[test]
    fn late_mix_never_restarts_after_cancel_timeout_or_a_new_queue() {
        use super::{AudioEngineEvent, Continuation, EngineEndReason, PendingMix};
        for case in [
            "pause", "loss", "repeat", "stop", "loop", "clear", "replace", "timeout", "empty",
            "error", "ok",
        ] {
            let mut core = PlayerCore::default();
            core.insert_at(vec![track(0)], 0, QueueInsertMode::Replace)
                .unwrap();
            core.status = PlaybackStatus::Playing;
            core.set_autoplay(true);
            let (ticket, _) = core.request_more().unwrap();
            let (tx, tracks) = std::sync::mpsc::channel();
            let mut c = Continuation {
                pending: Some(PendingMix { ticket, tracks }),
                ..Default::default()
            };
            c.observe(
                &AudioEngineEvent::TrackEnded {
                    reason: EngineEndReason::EndOfStream,
                },
                &core,
            );
            assert!(c.observe(&AudioEngineEvent::Stopped, &core));
            assert!(!c.poll(&mut core));
            match case {
                "pause" => core.status = PlaybackStatus::Paused,
                "loss" => core.manual_play_required = true,
                "repeat" => core.repeat = RepeatMode::Queue,
                "stop" => core.stop_after = Some(core.play_order[0]),
                "loop" => core.loop_range = Some([0, 500]),
                "clear" => core.clear_upcoming(),
                "replace" => core
                    .insert_at(vec![track(2)], 0, QueueInsertMode::Replace)
                    .unwrap(),
                "timeout" => {
                    c.stopped_at = Some(std::time::Instant::now() - super::CONTINUATION_WAIT)
                }
                _ => {}
            }
            if case == "error" {
                drop(tx);
            } else {
                tx.send(if case == "empty" {
                    vec![]
                } else {
                    vec![track(1)]
                })
                .unwrap();
            }
            assert_eq!(c.poll(&mut core), case == "ok", "{case}");
            assert!(c.pending.is_none());
            assert_eq!(core.queue.len(), if case == "ok" { 2 } else { 1 });
            let ended = c.ended.unwrap();
            assert_eq!(core.late_suggestion(ended).is_some(), case == "ok");
            core.status = PlaybackStatus::Paused;
            assert!(core.late_suggestion(ended).is_none());
        }
    }

    #[test]
    fn continuation_is_opt_in_pauses_safely_and_preserves_manual_queue_entries() {
        let mut c = PlayerCore::default();
        c.insert_at(vec![track(0)], 0, QueueInsertMode::Replace)
            .unwrap();
        c.status = PlaybackStatus::Playing;
        assert!(c.request_more().is_none());
        c.set_autoplay(true);
        c.stop_after = Some(c.play_order[0]);
        assert!(c.request_more().is_none());
        c.stop_after = None;
        c.manual_play_required = true;
        assert!(c.request_more().is_none());
        c.manual_play_required = false;
        c.repeat = RepeatMode::Queue;
        assert!(c.request_more().is_none());
        c.repeat = RepeatMode::Off;
        c.loop_range = Some([0, 600]);
        assert!(c.request_more().is_none());
        c.loop_range = None;
        let (old, exclude) = c.request_more().unwrap();
        assert!(exclude.contains(&c.queue[0].track.id));
        assert!(c.request_more().is_none());
        c.status = PlaybackStatus::Paused;
        assert!(!c.accept_more(old, vec![track(1)]));
        c.status = PlaybackStatus::Playing;
        assert!(c.request_more().is_some());
        c.insert_at(vec![track(2)], 0, QueueInsertMode::Append)
            .unwrap();
        assert!(!c.accept_more(old, vec![track(3)]));
        assert!(c.move_next(false));
        let (ticket, _) = c.request_more().unwrap();
        assert!(c.accept_more(ticket, vec![track(3), track(4)]));
        assert_eq!(c.queue.len(), 4);
        c.insert_at(vec![track(5)], 0, QueueInsertMode::Append)
            .unwrap();
        c.primed_queue_id = c.automatic_next_item().map(|item| item.queue_id);
        assert!(c.accept_primed());
        let mut restored = PlayerCore::try_from(c.persisted()).unwrap();
        assert!(restored.autoplay);
        assert_eq!(restored.status, PlaybackStatus::Paused);
        restored.set_autoplay(false);
        assert_eq!(restored.queue.len(), 4);
        assert_eq!(
            restored.queue.last().unwrap().track.title.as_deref(),
            Some("Track 5")
        );
        assert_eq!(
            restored.current_item().unwrap().track.title.as_deref(),
            Some("Track 3")
        );
    }

    #[test]
    fn shuffled_credits_keep_occurrences_and_avoid_runs_when_possible() {
        let mut c = PlayerCore::default();
        let mut a = track(0);
        let mut b = track(1);
        a.artists = vec!["A".into()];
        b.artists = vec!["B".into()];
        b.album = Some("Other".into());
        c.insert_at(
            vec![a.clone(), a.clone(), a, b.clone(), b.clone(), b],
            0,
            QueueInsertMode::Replace,
        )
        .unwrap();
        let order = c.play_order.clone();
        c.set_shuffle(true);
        assert_eq!(c.play_order[0], order[0]);
        assert_eq!(
            c.play_order
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            6
        );
        for pair in c.play_order.windows(2) {
            assert_ne!(
                c.item(pair[0]).unwrap().track.artists,
                c.item(pair[1]).unwrap().track.artists
            );
        }
        c.set_shuffle(false);
        assert_eq!(c.play_order, order);
    }

    #[test]
    fn queue_replace_next_append_shuffle_and_repeat_are_deterministic() {
        let tracks = (0..5).map(track).collect::<Vec<_>>();
        let start = tracks[1].id;
        let mut core = PlayerCore::default();
        core.insert_tracks(tracks.clone(), start, QueueInsertMode::Replace)
            .unwrap();
        assert_eq!(core.current_item().unwrap().track.id, start);

        core.set_shuffle(true);
        let stable = core.play_order.clone();
        assert_eq!(core.current_item().unwrap().track.id, start);
        assert!(core.move_next(false));
        core.set_shuffle(true);
        assert_eq!(core.play_order, stable);

        core.repeat = RepeatMode::Track;
        let current = core.current_item().unwrap().queue_id;
        assert!(core.move_next(true));
        assert_eq!(core.current_item().unwrap().queue_id, current);

        core.set_shuffle(false);
        assert_eq!(core.current_item().unwrap().queue_id, current);
        assert_eq!(
            core.play_order,
            core.queue
                .iter()
                .map(|item| item.queue_id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn previous_threshold_session_restore_and_volume_curve_follow_locked_rules() {
        let tracks = (0..3).map(track).collect::<Vec<_>>();
        let mut core = PlayerCore::default();
        core.insert_tracks(tracks.clone(), tracks[1].id, QueueInsertMode::Replace)
            .unwrap();
        assert!(core.move_previous());
        assert_eq!(core.current_item().unwrap().track.id, tracks[0].id);
        core.position_ms = 4_250.0;
        core.duration_ms = 180_000.0;
        let session = core.persisted();
        let restored = PlayerCore::try_from(session).unwrap();
        assert_eq!(restored.status, PlaybackStatus::Paused);
        assert_eq!(restored.position_ms, 4_250.0);
        assert_eq!(restored.duration_ms, 180_000.0);
        assert_eq!(volume_to_linear(50), 0.25);
    }

    #[test]
    fn queue_reorder_preserves_the_current_track_and_durable_base_order() {
        let tracks = (0..4).map(track).collect::<Vec<_>>();
        let mut core = PlayerCore::default();
        core.insert_tracks(tracks.clone(), tracks[1].id, QueueInsertMode::Replace)
            .unwrap();
        let moved_id = core.play_order[3];
        let current_id = core.current_item().unwrap().queue_id;

        core.reorder_queue_item(moved_id, 1).unwrap();

        assert_eq!(core.play_order[1], moved_id);
        assert_eq!(core.current_item().unwrap().queue_id, current_id);
        assert_eq!(core.cursor, Some(2));
        assert_eq!(
            core.play_order,
            core.queue
                .iter()
                .map(|item| item.queue_id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn legacy_session_without_duration_uses_current_track_metadata() {
        let source = track(1);
        let mut core = PlayerCore::default();
        core.insert_tracks(vec![source.clone()], source.id, QueueInsertMode::Replace)
            .unwrap();
        core.position_ms = 750.0;
        let mut value = serde_json::to_value(core.persisted()).unwrap();
        value.as_object_mut().unwrap().remove("duration_ms");
        let session = serde_json::from_value::<PersistedPlayerSession>(value).unwrap();
        let restored = PlayerCore::try_from(session).unwrap();

        assert_eq!(restored.position_ms, 750.0);
        assert_eq!(restored.duration_ms, 1_000.0);
    }

    #[test]
    fn corrupt_session_order_is_rejected() {
        let core = PlayerCore::default();
        let mut session: PersistedPlayerSession = core.persisted();
        session.play_order.push(Uuid::new_v4());
        assert!(PlayerCore::try_from(session).is_err());
    }

    #[test]
    fn loop_range_is_transient_and_inhibits_gapless_advance() {
        let mut core = PlayerCore::default();
        let t = track(1);
        core.insert_tracks(vec![t.clone(), track(2)], t.id, QueueInsertMode::Replace)
            .unwrap();
        core.duration_ms = 12000.;
        core.status = PlaybackStatus::Playing;
        assert!(core.lyrics_prefetch_track_id().is_some());
        assert!(core.change_loop(Some([3000, 3200])).is_err());
        assert!(core.change_loop(Some([3000, 13000])).is_err());
        assert_eq!(core.change_loop(Some([3000, 8100])).unwrap(), Some(3000.));
        assert!(core.automatic_next_item().is_none());
        assert_eq!(core.snapshot().loop_range, Some([3000, 8100]));
        assert!(core.lyrics_prefetch_track_id().is_none());
        assert!(PlayerCore::try_from(core.persisted())
            .unwrap()
            .loop_range
            .is_none());
        core.reset_listening();
        assert!(core.automatic_next_item().is_some());
        assert!(core.state_event().loop_range.is_none());
    }
    #[test]
    fn five_seconds_marks_recent_once_without_closing_history() {
        use crate::domain::history::HistoryEventType;
        use std::time::Duration;
        let source = track(1);
        let mut core = PlayerCore::default();
        core.insert_tracks(vec![source.clone()], source.id, QueueInsertMode::Replace)
            .unwrap();
        core.duration_ms = 180_000.;
        core.position_ms = 155_000.;
        core.listened_ms = 4998.;
        assert!(core.account_elapsed(Duration::from_millis(1)).is_none());
        let recent = core
            .account_elapsed(Duration::from_millis(1))
            .unwrap()
            .unwrap();
        assert_eq!(recent.event_type, HistoryEventType::Recent);
        assert!(!core.history_closed);
        assert!(core.account_elapsed(Duration::from_millis(250)).is_none());
        assert!(core.take_skipped_event().is_some());
        core.reset_listening();
        core.listened_ms = 89_900.;
        assert_eq!(
            core.account_elapsed(Duration::from_millis(250))
                .unwrap()
                .unwrap()
                .event_type,
            HistoryEventType::Played
        );
        core.reset_listening();
        core.duration_ms = 3000.;
        core.listened_ms = 3000.;
        let (track, seconds) = core.take_played_event(true).unwrap();
        assert!(super::HistoryEvent::played(&track, seconds)
            .unwrap()
            .marks_recent());
    }

    #[test]
    fn listened_threshold_short_tracks_and_seeks_follow_history_rules() {
        let source = track(1);
        let mut core = PlayerCore::default();
        core.insert_tracks(vec![source.clone()], source.id, QueueInsertMode::Replace)
            .unwrap();
        core.duration_ms = 180_000.0;
        core.position_ms = 179_000.0;
        assert!(core.take_played_event(false).is_none());
        core.listened_ms = 89_999.0;
        assert!(core.take_played_event(false).is_none());
        core.listened_ms = 90_000.0;
        assert_eq!(core.take_played_event(false).unwrap().1, 90.0);
        assert!(core.take_skipped_event().is_none());

        core.reset_listening();
        core.duration_ms = 20_000.0;
        core.listened_ms = 20_000.0;
        assert!(core.take_played_event(false).is_none());
        assert_eq!(core.take_played_event(true).unwrap().1, 20.0);
    }

    #[test]
    fn copied_library_roots_restore_distinct_paused_sessions() {
        let app_data = tempfile::tempdir().unwrap();
        let library_id = Uuid::new_v4();
        let first_hash = "a".repeat(64);
        let second_hash = "b".repeat(64);
        let first_track = track(1);
        let second_track = track(2);
        let service = PlayerService::load(app_data.path()).unwrap();

        service
            .attach_library(
                PathBuf::from("first-root"),
                library_id,
                first_hash.clone(),
                None,
            )
            .unwrap();
        service
            .core()
            .unwrap()
            .insert_tracks(
                vec![first_track.clone()],
                first_track.id,
                QueueInsertMode::Replace,
            )
            .unwrap();
        {
            let mut core = service.core().unwrap();
            core.position_ms = 3_250.0;
            core.duration_ms = 185_000.0;
        }
        service.persist().unwrap();

        service
            .attach_library(
                PathBuf::from("second-root"),
                library_id,
                second_hash.clone(),
                None,
            )
            .unwrap();
        assert!(service.core().unwrap().queue.is_empty());
        service
            .core()
            .unwrap()
            .insert_tracks(
                vec![second_track.clone()],
                second_track.id,
                QueueInsertMode::Replace,
            )
            .unwrap();
        service.persist().unwrap();

        let restored = PlayerService::load(app_data.path()).unwrap();
        restored
            .attach_library(PathBuf::from("first-root"), library_id, first_hash, None)
            .unwrap();
        let snapshot = restored.snapshot().unwrap();
        assert_eq!(snapshot.status, PlaybackStatus::Paused);
        assert_eq!(snapshot.current_track.unwrap().track.id, first_track.id);
        assert_eq!(snapshot.position_ms, 3_250.0);
        assert_eq!(snapshot.duration_ms, 185_000.0);
        let from_start = PlayerService::load(app_data.path()).unwrap();
        from_start.configure_resume_position(false);
        from_start
            .attach_library(
                PathBuf::from("first-root"),
                library_id,
                "a".repeat(64),
                None,
            )
            .unwrap();
        let fresh = from_start.snapshot().unwrap();
        assert_eq!(fresh.status, PlaybackStatus::Paused);
        assert_eq!(fresh.position_ms, 0.0);
        assert_eq!(fresh.current_track.unwrap().track.id, first_track.id);
        assert!(app_data
            .path()
            .join("basis/sessions")
            .join(library_id.to_string())
            .join(format!("{second_hash}.json"))
            .is_file());
    }

    #[test]
    fn long_queue_restores_selected_duplicate_and_position() {
        let d = tempfile::tempdir().unwrap();
        let service = PlayerService::load(d.path()).unwrap();
        let id = Uuid::new_v4();
        service
            .attach_library(d.path().into(), id, "root".into(), None)
            .unwrap();
        let mut item = track(1);
        item.title = Some("long".repeat(130));
        let last = super::MAX_QUEUE_ITEMS - 1;
        let selected = {
            let mut core = service.core().unwrap();
            core.insert_at(vec![item; last + 1], last, QueueInsertMode::Replace)
                .unwrap();
            core.position_ms = 9876.;
            core.queue[last].queue_id
        };
        service.persist().unwrap();
        let path = service.session_path(id, "root");
        assert!(std::fs::metadata(&path).unwrap().len() > 8 * 1024 * 1024);
        let loaded = super::load_session(&path).unwrap();
        assert_eq!(loaded.current_item().unwrap().queue_id, selected);
        let display = service.display_snapshot().unwrap();
        assert_eq!(display.current_track.unwrap().queue_id, selected);
        assert!(
            display.queue.is_empty()
                && display.play_order.is_empty()
                && display.current_index.is_none()
        );
        assert_eq!(loaded.position_ms, 9876.);
    }

    #[test]
    fn checkpoint_does_not_rewrite_queue_or_apply_to_another_order() {
        let temp = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let service = PlayerService::load(temp.path()).unwrap();
        service
            .attach_library(temp.path().into(), id, "root".into(), None)
            .unwrap();
        let path = service.session_path(id, "root");
        let t = track(1);
        service
            .core()
            .unwrap()
            .insert_tracks(vec![t.clone(), track(2)], t.id, QueueInsertMode::Replace)
            .unwrap();
        service.persist().unwrap();
        let base = std::fs::read(&path).unwrap();
        service.core().unwrap().position_ms = 3456.;
        service.persist().unwrap();
        assert_eq!(base, std::fs::read(&path).unwrap());
        assert_eq!(super::load_session(&path).unwrap().position_ms, 3456.);
        assert!(
            std::fs::metadata(path.with_extension("progress.json"))
                .unwrap()
                .len()
                < 512
        );
        let reopened = PlayerService::load(temp.path()).unwrap();
        reopened
            .attach_library(temp.path().into(), id, "root".into(), None)
            .unwrap();
        assert_eq!(reopened.snapshot().unwrap().position_ms, 3456.);
        assert_eq!(base, std::fs::read(&path).unwrap());
        service.core().unwrap().position_ms = 0.;
        service.core().unwrap().set_shuffle(true);
        service.persist().unwrap();
        assert_eq!(super::load_session(&path).unwrap().position_ms, 0.);
    }

    #[test]
    fn removal_undo_and_stop_after_preserve_current() {
        let mut c = PlayerCore::default();
        c.insert_at(
            vec![track(1), track(2), track(2)],
            0,
            QueueInsertMode::Replace,
        )
        .unwrap();
        let order = c.play_order.clone();
        c.position_ms = 2500.;
        assert!(c.remove_upcoming(order[0]).is_err());
        c.remove_upcoming(order[1]).unwrap();
        assert_eq!(c.automatic_next_item().unwrap().queue_id, order[2]);
        c.undo_remove().unwrap();
        assert_eq!(c.play_order, order);
        assert_eq!(c.position_ms, 2500.);
        c.stop_after = Some(order[0]);
        assert!(c.automatic_next_item().is_none());
    }
    #[test]
    fn cue_occurrences_survive_session_and_metadata_refresh() {
        use crate::domain::player::Chapter;
        let mut core = PlayerCore::default();
        let file = track(1);
        let first = Chapter {
            start_ms: 0,
            end_ms: Some(325),
            title: Some("A".into()),
        };
        let second = Chapter {
            start_ms: 325,
            end_ms: None,
            title: Some("B".into()),
        };
        assert!(first.validate(file.duration_ms).is_ok());
        assert!(second.validate(Some(300.)).is_err());
        core.insert_chapters(
            vec![file.clone(), file.clone()],
            1,
            QueueInsertMode::Replace,
            Some(vec![Some(first), Some(second)]),
        )
        .unwrap();
        assert_eq!(core.queue[0].track.duration_ms, Some(325.));
        assert_ne!(core.queue[0].queue_id, core.queue[1].queue_id);
        core.position_ms = 125.;
        let mut restored = PlayerCore::try_from(core.persisted()).unwrap();
        restored.queue[1].update_track(file).unwrap();
        let item = restored.current_item().unwrap();
        assert_eq!(item.bounds(), Some((325, None)));
        assert_eq!(item.track.title.as_deref(), Some("B"));
        assert_eq!(item.track.duration_ms, Some(675.));
        assert_eq!(restored.position_ms, 125.);
    }
    fn track(index: usize) -> TrackDto {
        TrackDto {
            custom_fields: None,
            rating: None,
            labels: None,
            original_credit: None,
            id: Uuid::new_v4(),
            rel_path: format!("Album/{index}.flac"),
            title: Some(format!("Track {index}")),
            artist: Some("Artist".to_owned()),
            artists: vec!["Artist".to_owned()],
            album_artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            year: Some(2026),
            track_no: u32::try_from(index + 1).ok(),
            disc_no: Some(1),
            genres: vec!["Test".to_owned()],
            composer: None,
            duration_ms: Some(1_000.0),
            codec: Some("flac".to_owned()),
            container: Some("flac".to_owned()),
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            bitrate: None,
            artwork_key: None,
            added_at: 0.0,
            last_played: None,
            last_recent: None,
            play_count: 0,
            favorite: false,
        }
    }
}
