mod exchange;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::{
    app_state::{ActiveLibrary, AppState},
    domain::{
        history::HistoryEvent,
        playlist::{
            Playlist, PlaylistCatalog, PlaylistDraft, ResolvedPlaylist, ResolvedPlaylistItem,
            StaticPlaylistItem, TrackHint,
        },
        query::{EntityKind, QueryItems, QueryRequest},
    },
    local_settings::device_id,
    portable::{
        events::append_and_project,
        playlists::{
            create_playlist, delete_playlist, find_playlist, load_playlists, save_playlist,
        },
    },
};

use crate::player::service::MAX_QUEUE_ITEMS;
const RESOLVE_PAGE_SIZE: u32 = 250;

#[tauri::command]
#[specta::specta]
pub fn playlists_list(state: State<'_, AppState>) -> Result<PlaylistCatalog, String> {
    let library = active_library(&state)?;
    load_playlists(&library.root)
}

#[tauri::command]
#[specta::specta]
pub fn playlists_create(
    state: State<'_, AppState>,
    draft: PlaylistDraft,
) -> Result<Playlist, String> {
    let library = active_library(&state)?;
    create_playlist(&library.root, draft)
}

#[tauri::command]
#[specta::specta]
pub fn playlists_update(
    state: State<'_, AppState>,
    playlist: Playlist,
) -> Result<Playlist, String> {
    let library = active_library(&state)?;
    save_playlist(&library.root, playlist)
}

#[tauri::command]
#[specta::specta]
pub fn playlists_delete(state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let library = active_library(&state)?;
    delete_playlist(&library.root, id)
}

#[tauri::command]
#[specta::specta]
pub async fn playlists_resolve(
    state: State<'_, AppState>,
    id: Uuid,
    page: u32,
) -> Result<ResolvedPlaylist, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || resolve_playlist(&library, id, page))
        .await
        .map_err(|error| format!("Playlist worker failed: {error}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn favorite_set(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: Uuid,
    value: bool,
) -> Result<HistoryEvent, String> {
    let library = active_library(&state)?;
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve Basis application data: {error}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        let track = library
            .database
            .tracks_by_ids(&[track_id])?
            .into_iter()
            .next()
            .ok_or_else(|| format!("Track {track_id} is no longer in the local index"))?;
        let event = append_and_project(
            &library.root,
            &library.database,
            device_id(&app_data_dir)?,
            HistoryEvent::favorite(&track, value)?,
        )?;
        app.state::<crate::integrations::Hub>()
            .favorite(&track, value);
        Ok(event)
    })
    .await
    .map_err(|error| format!("Favorite worker failed: {error}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn smart_playlist_ids(state: State<'_, AppState>, id: Uuid) -> Result<Vec<Uuid>, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Playlist::Smart { query, sort, .. } = find_playlist(&library.root, id)? else {
            return Err("Expected a smart playlist".into());
        };
        let ids = library.database.playlist_ids(
            &QueryRequest {
                entity: EntityKind::Track,
                query,
                sort,
                page: 0,
                page_size: RESOLVE_PAGE_SIZE,
            },
            MAX_QUEUE_ITEMS + 1,
        )?;
        if ids.len() > MAX_QUEUE_ITEMS {
            return Err("Playlist changed. Refresh before playing.".into());
        }
        Ok(ids)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn resolve_playlist(
    library: &ActiveLibrary,
    id: Uuid,
    page: u32,
) -> Result<ResolvedPlaylist, String> {
    let playlist = find_playlist(&library.root, id)?;
    let mut has_more = false;
    let mut page_only = false;
    let items = match &playlist {
        Playlist::Static { items, .. } => {
            let paths = items
                .iter()
                .map(|item| item.path.clone())
                .collect::<Vec<_>>();
            let tracks = library.database.tracks_by_paths(&paths)?;
            items
                .iter()
                .cloned()
                .zip(tracks)
                .map(|(item, track)| {
                    let suggested_path = if track.is_none() {
                        let candidates = library.database.find_relink_candidates(&item.hint)?;
                        (candidates.len() == 1).then(|| candidates[0].rel_path.clone())
                    } else {
                        None
                    };
                    Ok(ResolvedPlaylistItem {
                        item,
                        track,
                        suggested_path,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?
        }
        Playlist::Smart { query, sort, .. } => {
            let request = QueryRequest {
                entity: EntityKind::Track,
                query: query.clone(),
                sort: sort.clone(),
                page,
                page_size: RESOLVE_PAGE_SIZE,
            };
            let result = library
                .database
                .execute_query(library.summary.library_id, request)?;
            has_more = result.has_more;
            if has_more || page > 0 {
                page_only = library.database.playlist_exceeds(query, MAX_QUEUE_ITEMS)?;
            }
            let QueryItems::Tracks(tracks) = result.items else {
                return Err("Expected tracks".into());
            };
            tracks
                .into_iter()
                .map(|track| ResolvedPlaylistItem {
                    item: StaticPlaylistItem {
                        cue_ms: None,
                        path: track.rel_path.clone(),
                        hint: TrackHint::from_track(&track),
                    },
                    track: Some(track),
                    suggested_path: None,
                })
                .collect()
        }
    };
    Ok(ResolvedPlaylist {
        playlist,
        items,
        has_more,
        page_only,
    })
}

fn active_library(state: &State<'_, AppState>) -> Result<ActiveLibrary, String> {
    state
        .active_library()?
        .ok_or_else(|| "Choose a music folder before using playlists".to_owned())
}

async fn pick_list(
    app: AppHandle,
    export: bool,
    audio: bool,
) -> Result<Option<std::path::PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;
    let dialog = app.dialog().file();
    let (tx, rx) = std::sync::mpsc::channel();
    let done = move |file| {
        let _ = tx.send(file);
    };
    if export {
        dialog
            .add_filter("M3U", &["m3u8", "m3u"])
            .set_file_name("Playlist.m3u8")
            .save_file(done)
    } else if audio {
        dialog.pick_file(done)
    } else {
        dialog
            .add_filter("Playlists", &["m3u", "m3u8", "cue"])
            .pick_file(done)
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = rx.recv().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let path = std::path::PathBuf::try_from(file).map_err(|e| e.to_string())?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if path.is_symlink()
            || (path.exists() && !path.is_file())
            || (!audio && !matches!(ext.as_str(), "m3u" | "m3u8") && (export || ext != "cue"))
        {
            return Err("Choose a valid file".into());
        }
        Ok(Some(path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn playlist_exchange(
    app: AppHandle,
    state: State<'_, AppState>,
    export_id: Option<Uuid>,
) -> Result<Option<(Uuid, u32)>, String> {
    let library = active_library(&state)?;
    let Some(path) = pick_list(app, export_id.is_some(), false).await? else {
        return Ok(None);
    };
    if active_library(&state)?.root != library.root {
        return Err("Music folder changed".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(id) = export_id {
            exchange::export(&library, &path, id)?;
            Ok(Some((id, 0)))
        } else {
            exchange::import(&library, &path).map(|(p, n)| Some((p.id(), n)))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn playlist_relink(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<StaticPlaylistItem>, String> {
    let library = active_library(&state)?;
    let Some(path) = pick_list(app, false, true).await? else {
        return Ok(None);
    };
    if active_library(&state)?.root != library.root {
        return Err("Music folder changed".into());
    }
    let path = path.canonicalize().map_err(|_| "Choose an indexed track")?;
    let relative = path
        .strip_prefix(&library.root)
        .ok()
        .and_then(|p| p.to_str())
        .ok_or("Choose a track in this library")?;
    let key = crate::portable::paths::normalize_relative_path(relative)?;
    let track = library
        .database
        .tracks_by_paths(&[key])?
        .into_iter()
        .flatten()
        .next()
        .ok_or("Choose an indexed track")?;
    Ok(Some(StaticPlaylistItem {
        hint: TrackHint::from_track(&track),
        path: track.rel_path,
        cue_ms: None,
    }))
}
