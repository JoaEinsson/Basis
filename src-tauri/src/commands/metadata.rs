use crate::portable::credits::{self, CreditAction, CreditSheet};
use crate::portable::fields::{self, FieldAction, FieldDefinition, FieldSheet};
use crate::{
    app_state::AppState,
    domain::track::LibraryStatus,
    library::watcher::{LibraryChangeKind, LibraryChangedEvent},
    player::service::PlayerService,
    portable::overrides::{self, Catalog, EditedTrack, Sheet, LIMIT, WRITER},
};
use std::{io::Read, path::PathBuf, sync::Arc};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::Event;
use uuid::Uuid;

#[tauri::command]
#[specta::specta]
pub async fn credits_read(
    state: State<'_, AppState>,
    library_id: Uuid,
    root_hash: String,
    id: Uuid,
) -> Result<CreditSheet, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lib = super::library::current(&state, library_id, &root_hash)?;
        credits::read(&lib, id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn credits_apply(
    state: State<'_, AppState>,
    library_id: Uuid,
    root_hash: String,
    id: Uuid,
    path: String,
    revision: Option<Uuid>,
    action: CreditAction,
) -> Result<CreditSheet, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.lock_switch()?;
        let lib = super::library::current(&state, library_id, &root_hash)?;
        credits::apply(&lib, id, &path, revision, action)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn fields_list(
    state: State<'_, AppState>,
) -> Result<std::collections::BTreeMap<Uuid, FieldDefinition>, String> {
    let Some(lib) = state.active_library()? else {
        return Ok(Default::default());
    };
    tauri::async_runtime::spawn_blocking(move || Ok(fields::Fields::load(&lib.root)?.definitions))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn fields_read(state: State<'_, AppState>, ids: Vec<Uuid>) -> Result<FieldSheet, String> {
    let lib = state.active_library()?.ok_or("Choose a library")?;
    tauri::async_runtime::spawn_blocking(move || fields::read(&lib, &ids))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn fields_apply(
    app: AppHandle,
    state: State<'_, AppState>,
    library_id: Uuid,
    root_hash: String,
    ids: Vec<Uuid>,
    revision: Option<Uuid>,
    action: FieldAction,
) -> Result<FieldSheet, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.lock_switch()?;
        let lib = super::library::current(&state, library_id, &root_hash)?;
        let sheet = fields::edit(&lib, &ids, revision, action)?;
        LibraryChangedEvent {
            summary: lib.summary,
            kinds: vec![
                LibraryChangeKind::Audio,
                LibraryChangeKind::Views,
                LibraryChangeKind::Playlists,
            ],
            changed_paths: vec![fields::FILE.into()],
            error: None,
        }
        .emit(&app)
        .map_err(|e| e.to_string())?;
        Ok(sheet)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn metadata_read(state: State<'_, AppState>, ids: Vec<Uuid>) -> Result<Sheet, String> {
    let library = state.active_library()?.ok_or("Choose a library")?;
    if ids.is_empty() || ids.len() > LIMIT {
        return Err("Select up to 500 tracks".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let catalog = Catalog::load(&library.root)?;
        let tracks = library.database.tracks_by_ids(&ids)?;
        catalog.sheet(&library.root, &tracks)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn metadata_apply(
    app: AppHandle,
    state: State<'_, AppState>,
    player: State<'_, Arc<PlayerService>>,
    edits: Vec<EditedTrack>,
    revision: Option<Uuid>,
    undo: bool,
) -> Result<Sheet, String> {
    let library = state.active_library()?.ok_or("Choose a library")?;
    if library.summary.status == LibraryStatus::Scanning {
        return Err("Wait for indexing to finish".into());
    }
    if edits.is_empty() || edits.len() > LIMIT {
        return Err("Select up to 500 tracks".into());
    }
    let state = state.inner().clone();
    let player = player.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _switch = state.lock_switch()?;
        let _guard = WRITER.lock().map_err(|_| "Metadata unavailable")?;
        let library = super::library::current(
            &state,
            library.summary.library_id,
            &library.summary.root_instance_hash,
        )?;
        let mut catalog = Catalog::load(&library.root)?;
        let ids = edits.iter().map(|e| e.id).collect::<Vec<_>>();
        let tracks = library.database.tracks_by_ids(&ids)?;
        catalog.save(&library, &tracks, edits, revision, undo)?;
        let tracks = library.database.tracks_by_ids(&ids)?;
        if state
            .active_library()?
            .is_some_and(|active| active.root == library.root)
        {
            LibraryChangedEvent {
                summary: library.summary.clone(),
                kinds: vec![LibraryChangeKind::Audio],
                changed_paths: tracks.iter().map(|t| t.rel_path.clone()).collect(),
                error: None,
            }
            .emit(&app)
            .map_err(|e| e.to_string())?;
            player.refresh_metadata(&app, tracks.clone())?;
        }
        catalog.sheet(&library.root, &tracks)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn metadata_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    portuguese: bool,
) -> Result<Option<overrides::CoverPreview>, String> {
    let library = state.active_library()?.ok_or("Choose a library")?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    app.dialog()
        .file()
        .set_title(if portuguese {
            "Escolher capa"
        } else {
            "Choose cover"
        })
        .add_filter(
            if portuguese { "Capa" } else { "Cover" },
            &["jpg", "jpeg", "png", "webp"],
        )
        .pick_file(move |file| {
            let _ = tx.send(file);
        });
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = rx.recv().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let path = PathBuf::try_from(file).map_err(|e| e.to_string())?;
        if !path.is_file() {
            return Err("Select an image".into());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(12 * 1024 * 1024 + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        overrides::stage_cover(library.summary.library_id, &bytes).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}
