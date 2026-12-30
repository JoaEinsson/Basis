use std::sync::Arc;

use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    domain::player::{PlayerSnapshot, QueueInsertMode, RepeatMode},
    player::service::PlayerService,
};

const MAX_MATERIALIZED_TRACKS: usize = 10_000;

#[tauri::command]
#[specta::specta]
pub async fn player_analyze_gain(
    state: State<'_, AppState>,
    jobs: State<'_, crate::player::gain::Jobs>,
    library_id: Uuid,
    root_hash: String,
    action: crate::player::gain::GainAction,
) -> Result<crate::player::gain::GainProgress, String> {
    let jobs = jobs.inner().clone();
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || jobs.request(state, library_id, root_hash, action))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub fn player_set_muted(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    muted: bool,
) -> Result<PlayerSnapshot, String> {
    player.set_muted(&app, muted)
}

#[tauri::command]
#[specta::specta]
pub fn player_clear_upcoming(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
) -> Result<PlayerSnapshot, String> {
    player.clear_upcoming(&app)
}

#[tauri::command]
#[specta::specta]
pub async fn player_play_collection(
    app: AppHandle,
    state: State<'_, AppState>,
    player: State<'_, Arc<PlayerService>>,
    track_ids: Vec<Uuid>,
    selection: crate::domain::player::CollectionStart,
    mode: QueueInsertMode,
) -> Result<PlayerSnapshot, String> {
    if track_ids.is_empty() {
        return Err("Cannot materialize an empty playback collection".to_owned());
    }
    if track_ids.len() > MAX_MATERIALIZED_TRACKS {
        return Err("The requested playback collection exceeds the safety limit".to_owned());
    }
    let start_track_id = selection.track_id;
    let start = match selection.index {
        Some(i) if track_ids.get(i as usize) == Some(&start_track_id) => i as usize,
        Some(_) => return Err("Selected track no longer matches this position".into()),
        None => track_ids
            .iter()
            .position(|id| *id == start_track_id)
            .ok_or("Selected track is unavailable")?,
    };
    let library = state
        .active_library()?
        .ok_or_else(|| "Choose a music folder before starting playback".to_owned())?;
    let root = library.root.clone();
    let tracks =
        tauri::async_runtime::spawn_blocking(move || library.database.tracks_by_ids(&track_ids))
            .await
            .map_err(|error| format!("Playback collection worker failed: {error}"))??;
    if state
        .active_library()?
        .is_none_or(|active| active.root != root)
    {
        return Err("Music folder changed".into());
    }
    player
        .inner()
        .play_collection(&app, tracks, start, mode, selection.chapters)
}

#[tauri::command]
#[specta::specta]
pub fn player_get_state(
    window: tauri::WebviewWindow,
    player: State<'_, Arc<PlayerService>>,
) -> Result<PlayerSnapshot, String> {
    if window.label() == "main" {
        player.snapshot()
    } else {
        player.display_snapshot()
    }
}

#[tauri::command]
#[specta::specta]
pub fn player_pause(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
) -> Result<PlayerSnapshot, String> {
    player.pause(&app)
}

#[tauri::command]
#[specta::specta]
pub fn player_resume(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
) -> Result<PlayerSnapshot, String> {
    player.inner().resume(&app)
}

#[tauri::command]
#[specta::specta]
pub fn player_seek(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    position_ms: f64,
) -> Result<PlayerSnapshot, String> {
    player.seek(&app, position_ms)
}

#[tauri::command]
#[specta::specta]
pub fn player_next(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
) -> Result<PlayerSnapshot, String> {
    player.inner().next(&app)
}

#[tauri::command]
#[specta::specta]
pub fn player_previous(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
) -> Result<PlayerSnapshot, String> {
    player.inner().previous(&app)
}

#[tauri::command]
#[specta::specta]
pub fn player_set_volume(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    volume: u8,
) -> Result<(), String> {
    player.set_volume(&app, volume)
}

#[tauri::command]
#[specta::specta]
pub fn player_set_shuffle(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    enabled: bool,
) -> Result<PlayerSnapshot, String> {
    player.set_shuffle(&app, enabled)
}

#[tauri::command]
#[specta::specta]
pub fn player_set_repeat(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    repeat: RepeatMode,
) -> Result<PlayerSnapshot, String> {
    player.set_repeat(&app, repeat)
}

#[tauri::command]
#[specta::specta]
pub fn player_reorder_queue(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    queue_id: Uuid,
    target_index: u32,
) -> Result<PlayerSnapshot, String> {
    player.reorder_queue(&app, queue_id, target_index)
}

#[tauri::command]
#[specta::specta]
pub async fn player_audio_details(
    player: State<'_, Arc<PlayerService>>,
    id: Uuid,
) -> Result<Option<crate::player::sound::PlaybackDetails>, String> {
    let player = Arc::clone(player.inner());
    tauri::async_runtime::spawn_blocking(move || player.playback_details(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn player_sound(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    settings: Option<crate::player::sound::Sound>,
) -> Result<crate::player::sound::SoundState, String> {
    let player = Arc::clone(player.inner());
    tauri::async_runtime::spawn_blocking(move || player.sound(&app, settings))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn player_queue_action(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    action: crate::player::service::QueueAction,
) -> Result<PlayerSnapshot, String> {
    let player = Arc::clone(player.inner());
    tauri::async_runtime::spawn_blocking(move || player.queue_action(&app, action))
        .await
        .map_err(|e| e.to_string())?
}
