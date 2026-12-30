use specta::specta;
use tauri::State;
use uuid::Uuid;

use crate::{
    app_state::{ActiveLibrary, AppState},
    domain::metadata::comparison_key,
    domain::query::{
        built_in_views, parse_query, AlbumDetailDto, ArtistDetailDto, Expr, GlobalSearchResults,
        NamedSearchResult, QueryPage, QueryRequest, SearchRequest, ViewDefinition,
    },
    portable::playlists::load_playlists,
    portable::views::{
        delete_view, duplicate_view, load_navigation, load_views, save_view, set_pinned_views,
        NavigationCatalog,
    },
};

#[tauri::command]
#[specta]
pub async fn library_discovery(
    state: State<'_, AppState>,
    mix: crate::index::query::Mix,
) -> Result<crate::index::query::Discovery, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        library
            .database
            .discovery(mix, time::OffsetDateTime::now_utc().unix_timestamp())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta]
pub async fn library_insights(
    state: State<'_, AppState>,
    kind: crate::index::query::ReportKind,
    from: Option<f64>,
    until: f64,
    page: u32,
    cursor: Option<crate::index::query::HistoryCursor>,
) -> Result<crate::index::query::LibraryReport, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        library
            .database
            .insights(library.summary.library_id, kind, from, until, page, cursor)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta]
pub fn query_parse(input: String) -> Result<Expr, String> {
    parse_query(&input)
}

#[tauri::command]
#[specta]
pub async fn query_execute(
    state: State<'_, AppState>,
    request: QueryRequest,
) -> Result<QueryPage, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        library
            .database
            .execute_query(library.summary.library_id, request)
    })
    .await
    .map_err(|error| format!("Library query worker failed: {error}"))?
}

#[tauri::command]
#[specta]
pub async fn search_global(
    state: State<'_, AppState>,
    request: SearchRequest,
    palette: bool,
) -> Result<GlobalSearchResults, String> {
    let library = active_library(&state)?;
    let current = state.begin_search(palette);
    tauri::async_runtime::spawn_blocking(move || {
        let input = request.input.clone();
        let limit = usize::try_from(request.limit_per_section).unwrap_or(usize::MAX);
        let mut results =
            library
                .database
                .search_while(library.summary.library_id, request, &current)?;
        if !current() {
            return Err("Search superseded".to_owned());
        }
        let normalized_input = comparison_key(&input);
        if !normalized_input.is_empty() {
            results.views = load_views(&library.root)?
                .into_iter()
                .filter(|view| comparison_key(&view.name).contains(&normalized_input))
                .take(limit)
                .map(|view| NamedSearchResult {
                    id: view.id,
                    name: view.name,
                    kind: "view".to_owned(),
                })
                .collect();
            if !current() {
                return Err("Search superseded".to_owned());
            }
            results.playlists = load_playlists(&library.root)?
                .playlists
                .into_iter()
                .filter(|playlist| comparison_key(playlist.name()).contains(&normalized_input))
                .take(limit)
                .map(|playlist| NamedSearchResult {
                    id: playlist.id().to_string(),
                    name: playlist.name().to_owned(),
                    kind: "playlist".to_owned(),
                })
                .collect();
        }
        Ok(results)
    })
    .await
    .map_err(|error| format!("Library search worker failed: {error}"))?
}

#[tauri::command]
#[specta]
pub fn views_list(state: State<'_, AppState>) -> Result<NavigationCatalog, String> {
    let catalog = match state.active_library()? {
        Some(library) => load_navigation(&library.root)?,
        None => {
            let views = built_in_views();
            let pinned = views
                .iter()
                .filter(|v| v.pin_to_sidebar)
                .map(|v| v.id.clone())
                .collect();
            NavigationCatalog {
                views,
                pinned,
                warnings: Vec::new(),
            }
        }
    };
    for view in &catalog.views {
        view.validate()?;
    }
    Ok(catalog)
}

#[tauri::command]
#[specta]
pub fn views_save(
    state: State<'_, AppState>,
    view: ViewDefinition,
) -> Result<ViewDefinition, String> {
    let library = active_library(&state)?;
    library.check_drive()?;
    save_view(&library.root, view)
}

#[tauri::command]
#[specta]
pub fn views_duplicate(
    state: State<'_, AppState>,
    source_id: String,
    name: String,
) -> Result<ViewDefinition, String> {
    let library = active_library(&state)?;
    library.check_drive()?;
    duplicate_view(&library.root, &source_id, &name)
}

#[tauri::command]
#[specta]
pub fn views_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let library = active_library(&state)?;
    library.check_drive()?;
    delete_view(&library.root, &id)
}

#[tauri::command]
#[specta]
pub fn views_set_pinned(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<Vec<String>, String> {
    let library = active_library(&state)?;
    library.check_drive()?;
    set_pinned_views(&library.root, ids)
}

#[tauri::command]
#[specta]
pub async fn album_detail(
    state: State<'_, AppState>,
    album_key: Uuid,
) -> Result<Option<AlbumDetailDto>, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || library.database.album_detail(album_key))
        .await
        .map_err(|error| format!("Album query worker failed: {error}"))?
}

#[tauri::command]
#[specta]
pub async fn artist_detail(
    state: State<'_, AppState>,
    artist_key: Uuid,
) -> Result<Option<ArtistDetailDto>, String> {
    let library = active_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        library
            .database
            .artist_detail(library.summary.library_id, artist_key)
    })
    .await
    .map_err(|error| format!("Artist query worker failed: {error}"))?
}

fn active_library(state: &State<'_, AppState>) -> Result<ActiveLibrary, String> {
    state
        .active_library()?
        .ok_or_else(|| "Choose a music folder before querying the library".to_owned())
}
