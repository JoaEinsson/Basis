use std::{
    path::PathBuf,
    sync::{mpsc, Arc},
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::Event;

use crate::{
    app_state::AppState,
    domain::track::{LibrarySummary, ScanProgress},
    library::{
        scanner::scan_index,
        service::{open_library, reopen_library},
        watcher::{start_library_watcher, LibraryChangeKind, LibraryChangedEvent},
    },
    local_settings::{recent_library_roots, remember_library_root},
    player::service::PlayerService,
    portable::{backup, events::rebuild_projection, relink},
};

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "library://scan-progress")]
pub struct LibraryScanEvent {
    summary: LibrarySummary,
    progress: ScanProgress,
    error: Option<String>,
}

enum RootSelection {
    Picked(PathBuf),
    Recent(String),
}

#[tauri::command]
#[specta::specta]
pub async fn library_choose_root(
    app: AppHandle,
    state: State<'_, AppState>,
    player: State<'_, Arc<PlayerService>>,
    recent: Option<String>,
    portuguese: bool,
) -> Result<Option<LibrarySummary>, String> {
    let state = state.inner().clone();
    let player = Arc::clone(player.inner());
    let title = if portuguese {
        "Escolha a pasta de músicas"
    } else {
        "Choose your music folder"
    };
    let selection = match recent {
        Some(path) => RootSelection::Recent(path),
        None => match choose_folder(&app, title).await? {
            Some(root) => RootSelection::Picked(root),
            None => return Ok(None),
        },
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _switch = state.lock_switch()?;
        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|error| format!("Could not resolve Basis application data: {error}"))?;
        let app_cache_dir = app
            .path()
            .app_cache_dir()
            .map_err(|error| format!("Could not resolve Basis application cache: {error}"))?;
        let active = match selection {
            RootSelection::Picked(root) => open_library(root, &app_data_dir, &app_cache_dir)?,
            RootSelection::Recent(path) => reopen_library(&path, &app_data_dir, &app_cache_dir)?,
        };
        remember_library_root(&app_data_dir, &active.root, active.summary.library_id)?;
        player.attach_library(
            active.root.clone(),
            active.summary.library_id,
            active.summary.root_instance_hash.clone(),
            Some(active.database.clone()),
        )?;
        player.emit_state(&app);
        state.set_active_library(active)?;
        let generation = state.begin_scan()?;
        let scanning_summary = state
            .active_library()?
            .ok_or_else(|| "Basis could not retain the selected library".to_owned())?
            .summary;

        start_scan(app, state.clone(), generation);
        Ok(Some(scanning_summary))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn library_recent_roots(app: AppHandle) -> Result<Vec<String>, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok(recent_library_roots(&data)?
            .into_iter()
            .map(|(root, _)| root)
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn library_integrity(
    state: State<'_, AppState>,
) -> Result<crate::portable::backup::IntegrityReport, String> {
    let active = state.active_library()?.ok_or("Music folder unavailable")?;
    tauri::async_runtime::spawn_blocking(move || {
        active.check_drive()?;
        crate::portable::backup::check(&active)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize, Type)]
pub struct BackupPreview {
    token: uuid::Uuid,
    path: String,
}

struct SelectedBackup {
    token: uuid::Uuid,
    root: PathBuf,
    path: PathBuf,
    snapshot: backup::Snapshot,
}

#[derive(Default)]
pub struct BackupSelection(std::sync::Mutex<Option<SelectedBackup>>);

pub(super) fn current(
    state: &AppState,
    library_id: uuid::Uuid,
    root_hash: &str,
) -> Result<crate::app_state::ActiveLibrary, String> {
    let active = state.active_library()?.ok_or("Music folder unavailable")?;
    if active.summary.library_id != library_id
        || active.summary.root_instance_hash != root_hash
        || active.summary.status == crate::domain::track::LibraryStatus::Scanning
    {
        return Err("The library changed. Try again.".into());
    }
    active.check_drive()?;
    Ok(active)
}

#[tauri::command]
#[specta::specta]
pub async fn library_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    portuguese: bool,
    library_id: uuid::Uuid,
    root_hash: String,
) -> Result<Option<String>, String> {
    let title = if portuguese {
        "Escolha onde salvar o backup"
    } else {
        "Choose where to save the backup"
    };
    let Some(folder) = choose_folder(&app, title).await? else {
        return Ok(None);
    };
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.lock_switch()?;
        let active = current(&state, library_id, &root_hash)?;
        let path = backup::create(&active.root, library_id, &folder)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn library_select_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    selection: State<'_, BackupSelection>,
    portuguese: bool,
    library_id: uuid::Uuid,
    root_hash: String,
) -> Result<Option<BackupPreview>, String> {
    let title = if portuguese {
        "Escolha um backup do Basis"
    } else {
        "Choose a Basis backup"
    };
    let Some(folder) = choose_folder(&app, title).await? else {
        return Ok(None);
    };
    let state = state.inner().clone();
    let selected =
        tauri::async_runtime::spawn_blocking(move || -> Result<SelectedBackup, String> {
            let active = current(&state, library_id, &root_hash)?;
            let (path, snapshot) = backup::selected_backup(&active.root, library_id, &folder)?;
            Ok(SelectedBackup {
                token: uuid::Uuid::new_v4(),
                root: active.root,
                path,
                snapshot,
            })
        })
        .await
        .map_err(|e| e.to_string())??;
    let preview = BackupPreview {
        token: selected.token,
        path: selected.path.to_string_lossy().into_owned(),
    };
    *selection.0.lock().map_err(|_| "Choose a backup again.")? = Some(selected);
    Ok(Some(preview))
}

#[tauri::command]
#[specta::specta]
pub async fn library_restore_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    selection: State<'_, BackupSelection>,
    token: uuid::Uuid,
    confirm: bool,
) -> Result<Option<String>, String> {
    let selected = {
        let mut pending = selection.0.lock().map_err(|_| "Choose a backup again.")?;
        if pending.as_ref().map(|item| item.token) != Some(token) {
            return Err("Choose a backup again.".into());
        }
        pending.take().ok_or("Choose a backup again.")?
    };
    if !confirm {
        return Ok(None);
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.lock_switch()?;
        let active = state.active_library()?.ok_or("Music folder unavailable")?;
        if active.root != selected.root
            || active.summary.status == crate::domain::track::LibraryStatus::Scanning
        {
            return Err("The library changed. Try again.".into());
        }
        active.check_drive()?;
        let saved = backup::restore_selected(&active.root, &selected.path, &selected.snapshot)?;
        refresh_portable(app, &state, active.summary, true)?;
        Ok(Some(saved.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn refresh_portable(
    app: AppHandle,
    state: &AppState,
    mut summary: LibrarySummary,
    rebuild: bool,
) -> Result<(), String> {
    let generation = state.begin_scan()?;
    summary.status = crate::domain::track::LibraryStatus::Scanning;
    use LibraryChangeKind::*;
    let _ = LibraryChangedEvent {
        summary,
        kinds: vec![Workspace, Views, Playlists, Themes, Lyrics],
        changed_paths: vec![],
        error: None,
    }
    .emit(&app);
    launch_scan(app, state.clone(), generation, rebuild);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn library_missing_tracks(
    state: State<'_, AppState>,
    library_id: uuid::Uuid,
    root_hash: String,
    after: Option<String>,
) -> Result<relink::MissingPage, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let active = current(&state, library_id, &root_hash)?;
        relink::review(&active, after)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn library_reconnect(
    app: AppHandle,
    state: State<'_, AppState>,
    library_id: uuid::Uuid,
    root_hash: String,
    pairs: Vec<relink::TrackMatch>,
) -> Result<String, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.lock_switch()?;
        let active = current(&state, library_id, &root_hash)?;
        let saved = relink::reconnect(&active, pairs)?;
        refresh_portable(app, &state, active.summary, false)?;
        Ok(saved.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub fn library_status(state: State<'_, AppState>) -> Result<Option<LibrarySummary>, String> {
    Ok(state.active_library()?.map(|library| library.summary))
}

#[tauri::command]
#[specta::specta]
pub async fn artwork_thumbnail(
    state: State<'_, AppState>,
    artwork_key: String,
    dimension: u32,
) -> Result<Option<String>, String> {
    let library = state
        .active_library()?
        .ok_or_else(|| "Choose a music folder before loading artwork".to_owned())?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::library::scanner::recover_thumbnail(
            &library.root,
            &library.database,
            &library.artwork_cache_dir,
            &artwork_key,
            dimension,
        )
        .map(|thumbnail| {
            thumbnail.map(|bytes| format!("data:image/webp;base64,{}", STANDARD.encode(bytes)))
        })
    })
    .await
    .map_err(|e| format!("Artwork worker failed: {e}"))?
}

pub(crate) async fn choose_folder(app: &AppHandle, title: &str) -> Result<Option<PathBuf>, String> {
    let (sender, receiver) = mpsc::sync_channel(1);
    app.dialog()
        .file()
        .set_title(title)
        .pick_folder(move |selected| {
            let _ = sender.send(selected);
        });
    let selected = tauri::async_runtime::spawn_blocking(move || receiver.recv())
        .await
        .map_err(|error| format!("The native folder picker worker failed: {error}"))?
        .map_err(|_| "The native folder picker closed unexpectedly".to_owned())?;
    selected
        .map(PathBuf::try_from)
        .transpose()
        .map_err(|error| format!("Basis could not access the selected folder: {error}"))
}

pub(crate) fn start_scan(app: AppHandle, state: AppState, generation: u64) {
    launch_scan(app, state, generation, false)
}

#[tauri::command]
#[specta::specta]
pub fn library_rebuild(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let _switch = state.lock_switch()?;
    let generation = state.begin_scan()?;
    launch_scan(app, state.inner().clone(), generation, true);
    Ok(())
}

fn launch_scan(app: AppHandle, state: AppState, generation: u64, rebuild: bool) {
    std::thread::spawn(move || {
        let active = match state.active_library() {
            Ok(Some(active)) => active,
            Ok(None) | Err(_) => return,
        };
        if !state.is_generation_current(generation) {
            return;
        }
        let scan_result = scan_index(
            &active.root,
            active.summary.library_id,
            &active.database,
            &active.artwork_cache_dir,
            |progress| {
                if progress.complete {
                    return;
                }
                if let Ok(Some(summary)) = state.update_progress(generation, progress.clone()) {
                    let _ = LibraryScanEvent {
                        summary,
                        progress: progress.clone(),
                        error: None,
                    }
                    .emit(&app);
                }
            },
            || state.is_generation_current(generation),
            rebuild,
        )
        .and_then(|progress| {
            if !state.is_generation_current(generation) {
                return Ok(());
            }
            active.check_drive()?;
            rebuild_projection(&active.root, &active.database)?;
            if let Some(summary) = state.update_progress(generation, progress.clone())? {
                let _ = LibraryScanEvent {
                    summary,
                    progress,
                    error: None,
                }
                .emit(&app);
            }
            Ok(())
        });
        if let Err(error) = scan_result {
            if let Ok(Some(summary)) = state.mark_failed(generation) {
                let progress = state
                    .active_library()
                    .ok()
                    .flatten()
                    .map(|library| library.progress)
                    .unwrap_or_default();
                let _ = LibraryScanEvent {
                    summary,
                    progress,
                    error: Some(error),
                }
                .emit(&app);
            }
        } else if state.is_generation_current(generation) {
            start_library_watcher(app, state, generation);
        }
    });
}
