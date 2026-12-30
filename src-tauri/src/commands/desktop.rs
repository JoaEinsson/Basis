use crate::{
    app_state::AppState,
    desktop::{files, service::DesktopService},
    domain::desktop::*,
    portable::paths::resolve_inside_root,
};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc},
};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

#[tauri::command]
#[specta::specta]
pub async fn desktop_minimize(
    app: AppHandle,
    desktop: State<'_, Arc<DesktopService>>,
) -> Result<(), String> {
    use tauri::Manager;
    let window = app.get_webview_window("main").ok_or("Window unavailable")?;
    let tray = desktop.state()?.preferences.minimize_to_tray && app.tray_by_id("basis").is_some();
    #[cfg(target_os = "linux")]
    let tray = tray
        && tauri::async_runtime::spawn_blocking(crate::desktop::shell::tray_host_active)
            .await
            .unwrap_or(false);
    if tray && app.tray_by_id("basis").is_some() && desktop.state()?.preferences.minimize_to_tray {
        desktop.capture(&window);
        if window.hide().is_ok() {
            return Ok(());
        }
    }
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn desktop_startup(app: AppHandle, enabled: Option<bool>) -> Result<Option<bool>, String> {
    if crate::local_settings::PACKAGE_MANAGED {
        return Ok(None);
    }
    crate::desktop::startup::registration(&app, enabled)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn desktop_state(desktop: State<'_, Arc<DesktopService>>) -> Result<DesktopState, String> {
    desktop.state()
}
#[tauri::command]
#[specta::specta]
pub fn desktop_set_preferences(
    app: AppHandle,
    desktop: State<'_, Arc<DesktopService>>,
    player: State<'_, Arc<crate::player::service::PlayerService>>,
    preferences: DesktopPreferences,
) -> Result<DesktopState, String> {
    let state = desktop.preferences(&app, preferences)?;
    player.configure_resume_position(state.preferences.restore_position);
    Ok(state)
}
#[tauri::command]
#[specta::specta]
pub fn desktop_set_mini(
    app: AppHandle,
    desktop: State<'_, Arc<DesktopService>>,
    mini: bool,
) -> Result<DesktopState, String> {
    desktop.set_mini(&app, mini)
}
#[tauri::command]
#[specta::specta]
pub fn desktop_sleep_timer(
    app: AppHandle,
    desktop: State<'_, Arc<DesktopService>>,
    minutes: Option<u32>,
) -> Result<DesktopState, String> {
    desktop.timer(&app, minutes)
}
#[tauri::command]
#[specta::specta]
pub fn desktop_dismiss_files(
    app: AppHandle,
    desktop: State<'_, Arc<DesktopService>>,
) -> Result<(), String> {
    desktop.dismiss_files(&app)
}
#[tauri::command]
#[specta::specta]
pub async fn desktop_open_files(
    app: AppHandle,
    state: State<'_, AppState>,
    desktop: State<'_, Arc<DesktopService>>,
    choose: bool,
    portuguese: bool,
) -> Result<OpenFilesReview, String> {
    let paths = if choose {
        let (sender, receiver) = mpsc::sync_channel(1);
        app.dialog()
            .file()
            .set_title(if portuguese {
                "Abrir arquivos de áudio"
            } else {
                "Open audio files"
            })
            .add_filter(
                if portuguese { "Áudio" } else { "Audio" },
                crate::library::scanner::AUDIO_EXTENSIONS,
            )
            .pick_files(move |paths| {
                let _ = sender.send(paths);
            });
        let paths = tauri::async_runtime::spawn_blocking(move || receiver.recv())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if let Some(paths) = paths {
            let paths = paths
                .into_iter()
                .take(MAX_OPEN_TRACKS + 1)
                .map(PathBuf::try_from)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            desktop.store_files(paths.clone(), false)?;
            paths
        } else {
            return Ok(OpenFilesReview::default());
        }
    } else {
        desktop.pending_files()?
    };
    let library = state.active_library()?;
    tauri::async_runtime::spawn_blocking(move || files::review(library, paths))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
#[specta::specta]
pub async fn desktop_file_registration(
    app: AppHandle,
    enabled: Option<bool>,
) -> Result<FileRegistration, String> {
    tauri::async_runtime::spawn_blocking(move || files::registration(&app, enabled))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
#[specta::specta]
pub async fn desktop_reveal_track(
    state: State<'_, AppState>,
    track_id: Uuid,
) -> Result<(), String> {
    let library = state
        .active_library()?
        .ok_or("Choose a music folder first")?;
    tauri::async_runtime::spawn_blocking(move || {
        library.check_drive()?;
        let track = library
            .database
            .tracks_by_ids(&[track_id])?
            .into_iter()
            .next()
            .ok_or("Track unavailable")?;
        let path = resolve_inside_root(&library.root, &track.rel_path)?;
        files::reveal(&path)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
#[specta::specta]
pub async fn desktop_track_destinations(
    state: State<'_, AppState>,
    track_id: Uuid,
) -> Result<TrackDestinations, String> {
    let library = state
        .active_library()?
        .ok_or("Choose a music folder first")?;
    tauri::async_runtime::spawn_blocking(move || {
        library
            .database
            .track_destinations(track_id, library.summary.library_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn desktop_drop_target(app: AppHandle) -> Result<(), String> {
    use tauri::Manager;
    if let Some(window) = app.get_webview_window("file-drop") {
        return window.set_focus().map_err(|e| e.to_string());
    }
    tauri::WebviewWindowBuilder::new(
        &app,
        "file-drop",
        tauri::WebviewUrl::App("index.html?display=file-drop".into()),
    )
    .title("Basis")
    .inner_size(360., 160.)
    .center()
    .resizable(false)
    .always_on_top(true)
    .build()
    .map(|_| ())
    .map_err(|e| e.to_string())
}
