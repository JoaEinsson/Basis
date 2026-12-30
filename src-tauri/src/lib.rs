#![forbid(unsafe_code)]
#![allow(linker_messages)] // MSVC localizes normal import-library output as a rustc warning.

use std::sync::Arc;

mod app_state;
mod commands;
mod desktop;
mod domain;
mod index;
mod integrations;
mod library;
mod local_settings;
mod lyrics;
mod player;
mod portable;
mod theme_engine;

#[cfg(debug_assertions)]
use specta_typescript::Typescript;
use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let bindings = api_builder();

    #[cfg(debug_assertions)]
    export_builder_bindings(&bindings, typescript_bindings_path())
        .expect("Could not generate Basis TypeScript bindings");

    let mut builder = tauri::Builder::default();
    if !local_settings::PACKAGE_MANAGED {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .manage(app_state::AppState::default())
        .manage(player::gain::Jobs::default())
        .manage(desktop::remote::Remote::default())
        .manage(commands::library::BackupSelection::default())
        .manage(commands::playlists::transfers::Transfers::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if args.get(1).is_some_and(|a| a == "--login") {
                return;
            }
            let paths =
                desktop::files::launch_paths(args.into_iter().skip(1), std::path::Path::new(&cwd));
            if !paths.is_empty() {
                if let Some(desktop) = app.try_state::<Arc<desktop::service::DesktopService>>() {
                    desktop.receive_files(app, paths);
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(service) = window
                    .app_handle()
                    .try_state::<Arc<lyrics::LyricsService>>()
                {
                    service.close_display(window.label());
                }
            }
            if window.label() == "file-drop" {
                if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) =
                    event
                {
                    let app = window.app_handle();
                    if let Some(desktop) = app.try_state::<Arc<desktop::service::DesktopService>>()
                    {
                        desktop.receive_files(
                            app,
                            paths
                                .iter()
                                .take(domain::desktop::MAX_OPEN_TRACKS + 1)
                                .cloned()
                                .collect(),
                        );
                    }
                    let _ = window.close();
                }
                return;
            }
            if window.label() != "main" {
                return;
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(player) = window
                    .app_handle()
                    .try_state::<Arc<player::service::PlayerService>>()
                {
                    player.save_progress(window.app_handle());
                }
                for label in ["floating", "presentation", "file-drop"] {
                    if let Some(display) = window.app_handle().get_webview_window(label) {
                        let _ = display.destroy();
                    }
                }
            }
            if matches!(
                event,
                tauri::WindowEvent::Moved(_)
                    | tauri::WindowEvent::Resized(_)
                    | tauri::WindowEvent::CloseRequested { .. }
            ) {
                if let (Some(service), Some(webview)) = (
                    window
                        .app_handle()
                        .try_state::<Arc<desktop::service::DesktopService>>(),
                    window.app_handle().get_webview_window("main"),
                ) {
                    service.capture(&webview);
                    if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                        let _ = service.flush();
                    }
                }
            }
        })
        .invoke_handler(bindings.invoke_handler())
        .setup(move |app| {
            bindings.mount_events(app);
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| format!("Could not resolve Basis application data: {error}"))?;
            app.manage(integrations::Hub::new(&app_data_dir));
            let desktop = desktop::service::DesktopService::load(&app_data_dir);
            app.manage(Arc::clone(&desktop));
            let player = player::service::PlayerService::load(&app_data_dir)?;
            player.configure_resume_position(desktop.restore_position());
            app.manage(Arc::clone(&player));
            desktop::shell::install(app.handle(), &player, &desktop);
            desktop::global::install(app.handle(), &app_data_dir);
            if let Err(error) = player::media_controls::start(app.handle(), &player) {
                desktop.media_controls_status(
                    app.handle(),
                    false,
                    Some(format!("System media controls are unavailable: {error}")),
                );
                eprintln!("Basis system media controls are unavailable: {error}");
            } else {
                desktop.media_controls_status(app.handle(), true, None);
            }
            app.manage(Arc::new(lyrics::LyricsService::new(&app_data_dir)?));
            if let Err(error) = library::service::restore_recent_library(app.handle()) {
                eprintln!("Basis could not restore the recent library: {error}");
            }
            if let Some(active) = app.state::<app_state::AppState>().active_library()? {
                player.attach_library(
                    active.root,
                    active.summary.library_id,
                    active.summary.root_instance_hash,
                    Some(active.database),
                )?;
            }
            if let Some(window) = app.get_webview_window("main") {
                if let Err(e) = desktop.apply_window(&window) {
                    eprintln!("Could not restore the Basis window: {e}");
                }
            }
            let cwd = std::env::current_dir().unwrap_or_default();
            let paths = desktop::files::launch_paths(std::env::args().skip(1), &cwd);
            if !paths.is_empty() {
                desktop.receive_files(app.handle(), paths);
            }
            player.emit_state(app.handle());
            desktop.start(app.handle(), &player);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Basis");
}

fn api_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::app::app_health,
            integrations::integrations_action,
            commands::enrichment::metadata_lookup,
            commands::enrichment::metadata_editions,
            commands::enrichment::metadata_edition,
            commands::enrichment::metadata_artwork,
            commands::enrichment::metadata_picture,
            commands::enrichment::metadata_lookup_cover,
            commands::enrichment::metadata_credits,
            commands::enrichment::artist_profile,
            commands::enrichment::artist_profile_save,
            commands::enrichment::artist_biographies,
            commands::enrichment::artist_photo,
            commands::enrichment::artist_source,
            commands::enrichment::acoust_settings,
            commands::enrichment::identify_track,
            commands::enrichment::cancel_identification,
            commands::metadata::credits_read,
            commands::metadata::credits_apply,
            commands::metadata::fields_list,
            commands::metadata::fields_read,
            commands::metadata::fields_apply,
            commands::metadata::metadata_read,
            commands::metadata::metadata_apply,
            commands::metadata::metadata_cover,
            commands::listening::listening_notes,
            commands::listening::listening_lrc,
            commands::listening::listening_parse,
            commands::listening::listening_loop,
            commands::listening::listening_levels,
            commands::listening::listening_waveform,
            commands::listening::listening_display,
            commands::desktop::desktop_state,
            desktop::global::desktop_global_shortcuts,
            desktop::remote::phone_remote,
            commands::desktop::desktop_minimize,
            commands::desktop::desktop_startup,
            commands::desktop::desktop_set_preferences,
            commands::desktop::desktop_set_mini,
            commands::desktop::desktop_sleep_timer,
            commands::desktop::desktop_open_files,
            commands::desktop::desktop_drop_target,
            commands::desktop::desktop_dismiss_files,
            commands::desktop::desktop_file_registration,
            commands::desktop::desktop_reveal_track,
            commands::desktop::desktop_track_destinations,
            commands::app::updater_policy,
            commands::app::updater_begin_check,
            commands::app::updater_set_automatic_checks,
            commands::app::linux_desktop_integration_status,
            commands::app::linux_desktop_integration_install,
            commands::app::linux_desktop_integration_remove,
            commands::library::library_choose_root,
            commands::library::library_recent_roots,
            commands::library::library_status,
            commands::library::library_rebuild,
            commands::library::library_integrity,
            commands::library::library_backup,
            commands::library::library_select_backup,
            commands::library::library_restore_backup,
            commands::library::library_missing_tracks,
            commands::library::library_reconnect,
            commands::library::artwork_thumbnail,
            commands::lyrics::lyrics_resolve,
            commands::lyrics::lyrics_cancel,
            commands::lyrics::lyrics_sources,
            commands::lyrics::lyrics_preview,
            commands::lyrics::lyrics_find_local,
            commands::lyrics::lyrics_search,
            commands::lyrics::lyrics_choose_candidate,
            commands::lyrics::lyrics_set_offset,
            commands::lyrics::lyrics_clear_selection,
            commands::lyrics::lyrics_prefetch_policy,
            commands::lyrics::lyrics_set_prefetch,
            commands::lyrics::lyrics_prefetch,
            commands::query::library_insights,
            commands::query::library_discovery,
            commands::query::query_parse,
            commands::query::query_execute,
            commands::query::search_global,
            commands::query::views_list,
            commands::query::views_save,
            commands::query::views_duplicate,
            commands::query::views_delete,
            commands::query::views_set_pinned,
            commands::query::album_detail,
            commands::query::artist_detail,
            commands::player::player_play_collection,
            commands::player::player_get_state,
            commands::player::player_sound,
            commands::player::player_audio_details,
            commands::player::player_analyze_gain,
            commands::player::player_pause,
            commands::player::player_resume,
            commands::player::player_seek,
            commands::player::player_next,
            commands::player::player_previous,
            commands::player::player_set_volume,
            commands::player::player_set_muted,
            commands::player::player_clear_upcoming,
            commands::player::player_set_shuffle,
            commands::player::player_set_repeat,
            commands::player::player_reorder_queue,
            commands::player::player_queue_action,
            commands::playlists::playlists_list,
            commands::playlists::playlist_exchange,
            commands::playlists::transfers::preview_import,
            commands::playlists::transfers::finish_import,
            commands::playlists::transfers::playlist_copy,
            commands::playlists::playlist_relink,
            commands::playlists::playlists_create,
            commands::playlists::playlists_update,
            commands::playlists::playlists_delete,
            commands::playlists::playlists_resolve,
            commands::playlists::smart_playlist_ids,
            commands::playlists::favorite_set,
            commands::theme::themes_list,
            commands::theme::theme_get_editable,
            commands::theme::theme_resolve,
            commands::theme::theme_duplicate,
            commands::theme::theme_save_edits,
            commands::theme::theme_import,
            commands::theme::theme_export,
            commands::theme::theme_delete,
            commands::theme::theme_selection,
            commands::theme::theme_set_selection,
            commands::theme::theme_token_registry,
        ])
        .events(collect_events![
            commands::library::LibraryScanEvent,
            library::watcher::LibraryChangedEvent,
            domain::player::PlayerStateEvent,
            domain::player::PlayerTrackChangedEvent,
            domain::player::PlayerQueueChangedEvent,
            domain::player::PlayerErrorEvent,
            domain::player::OutputChangedEvent,
            domain::desktop::DesktopState,
        ])
}

#[cfg(debug_assertions)]
pub fn export_typescript_bindings() -> Result<(), String> {
    export_builder_bindings(&api_builder(), typescript_bindings_path())
}

#[cfg(debug_assertions)]
fn typescript_bindings_path() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/lib/bindings.ts")
}

#[cfg(debug_assertions)]
fn export_builder_bindings(
    builder: &Builder<tauri::Wry>,
    destination: impl AsRef<std::path::Path>,
) -> Result<(), String> {
    let destination = destination.as_ref();
    builder
        .export(Typescript::default(), destination)
        .map_err(|error| format!("Could not generate Basis TypeScript bindings: {error}"))?;
    let generated = std::fs::read_to_string(destination)
        .map_err(|error| format!("Could not read generated TypeScript bindings: {error}"))?;
    std::fs::write(destination, format!("{}\n", generated.trim_end()))
        .map_err(|error| format!("Could not normalize TypeScript bindings: {error}"))
}
