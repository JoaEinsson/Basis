use crate::{
    app_state::AppState,
    domain::lyrics::LyricsLine,
    lyrics::notes::{
        notes_for, read_limited, validated_lrc, ListeningNotes, ListeningSheet, Reading, LRC_LIMIT,
    },
    player::service::PlayerService,
    portable::{paths::resolve_inside_root, workspace::write_atomic_bytes},
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, State};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

static DECODER: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Type, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum DisplayAction {
    Open,
    Close,
    Lock,
    Unlock,
    Status,
}

fn presentation_origin(
    origin: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    window: PhysicalSize<u32>,
) -> PhysicalPosition<i32> {
    // All three measurements are physical. A monitor to the left or above
    // the primary display has a signed origin, even when the DPIs differ.
    PhysicalPosition::new(
        origin
            .x
            .saturating_add((size.width.saturating_sub(window.width) / 2) as i32),
        origin
            .y
            .saturating_add((size.height.saturating_sub(window.height) / 2) as i32),
    )
}

fn place_presentation(
    main: &tauri::WebviewWindow,
    display: &tauri::WebviewWindow,
) -> tauri::Result<()> {
    let Some(current) = main.current_monitor()? else {
        return Ok(());
    };
    let Some(target) = main
        .available_monitors()?
        .into_iter()
        .find(|m| m.position() != current.position())
    else {
        return Ok(());
    };
    let work = target.work_area();
    let outer = display.outer_size()?;
    if outer.width > work.size.width || outer.height > work.size.height {
        let inner = display.inner_size()?;
        let available = PhysicalSize::new(
            work.size
                .width
                .saturating_sub(outer.width.saturating_sub(inner.width)),
            work.size
                .height
                .saturating_sub(outer.height.saturating_sub(inner.height)),
        );
        if available.width > 0 && available.height > 0 {
            display.set_size(available)?;
        }
    }
    display.set_position(presentation_origin(
        work.position,
        work.size,
        display.outer_size()?,
    ))?;
    // Wayland compositors can ignore placement requests. Do not cover the
    // controls on the main screen if the presentation didn't move.
    if display
        .current_monitor()?
        .is_some_and(|m| m.position() == target.position())
    {
        display.set_fullscreen(true)?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn listening_display(
    app: AppHandle,
    window: tauri::WebviewWindow,
    floating: bool,
    action: DisplayAction,
    top: bool,
) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("Open displays from the main window".into());
    }
    let label = if floating { "floating" } else { "presentation" };
    if let Some(display) = app.get_webview_window(label) {
        match action {
            DisplayAction::Close => {
                display.destroy().map_err(|e| e.to_string())?;
                return Ok(false);
            }
            DisplayAction::Lock | DisplayAction::Unlock if floating => {
                display
                    .set_ignore_cursor_events(action == DisplayAction::Lock)
                    .map_err(|e| e.to_string())?;
            }
            DisplayAction::Open => {
                display.show().map_err(|e| e.to_string())?;
                display.set_focus().map_err(|e| e.to_string())?;
            }
            _ => {}
        }
        return Ok(true);
    }
    if action != DisplayAction::Open {
        return Ok(false);
    }
    let builder = tauri::WebviewWindowBuilder::new(
        &app,
        label,
        tauri::WebviewUrl::App(format!("index.html?display={label}").into()),
    )
    .title(if floating {
        "Basis Lyrics"
    } else {
        "Basis Now Playing"
    })
    .decorations(!floating)
    .transparent(floating)
    .always_on_top(floating && top)
    .visible(false)
    .disable_drag_drop_handler();
    let display = if floating {
        builder
            .inner_size(660., 142.)
            .min_inner_size(300., 94.)
            .center()
    } else {
        builder.inner_size(1000., 700.).min_inner_size(460., 380.)
    }
    .build()
    .map_err(|e| e.to_string())?;
    if !floating && place_presentation(&window, &display).is_err() {
        // Keep the window usable when a monitor was unplugged during creation.
        let _ = display.center();
    }
    if let Err(error) = display.show() {
        let _ = display.destroy();
        return Err(error.to_string());
    }
    Ok(true)
}

#[tauri::command]
#[specta::specta]
pub async fn listening_notes(
    state: State<'_, AppState>,
    track_id: Uuid,
    changes: Option<ListeningNotes>,
    reading: Option<Reading>,
) -> Result<ListeningSheet, String> {
    let library = state.active_library()?.ok_or("Choose a library")?;
    tauri::async_runtime::spawn_blocking(move || {
        let track = library
            .database
            .tracks_by_ids(&[track_id])?
            .into_iter()
            .next()
            .ok_or("Track unavailable")?;
        library.check_drive()?;
        notes_for(&library.root, &track, changes, reading)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn listening_lrc(
    app: AppHandle,
    contents: Option<String>,
    portuguese: bool,
) -> Result<Option<String>, String> {
    if let Some(text) = &contents {
        validated_lrc(text)?;
    }
    let picker = app.dialog().file();
    let dialog = if contents.is_some() {
        picker
            .set_title(if portuguese {
                "Exportar letra"
            } else {
                "Export lyrics"
            })
            .add_filter("LRC", &["lrc"])
    } else {
        picker
            .set_title(if portuguese {
                "Importar letra"
            } else {
                "Import lyrics"
            })
            .add_filter("LRC, VTT, SRT", &["lrc", "vtt", "srt"])
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let done = move |file| {
        let _ = tx.send(file);
    };
    if contents.is_some() {
        dialog
            .set_file_name(if portuguese {
                "Letra.lrc"
            } else {
                "Lyrics.lrc"
            })
            .save_file(done)
    } else {
        dialog.pick_file(done)
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = rx.recv().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let path = PathBuf::try_from(file).map_err(|e| e.to_string())?;
        transfer_lrc(&path, contents.as_deref()).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn transfer_lrc(path: &Path, contents: Option<&str>) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if contents.is_some() && ext != "lrc" {
        return Err("Save the file as .lrc".into());
    }
    if !matches!(ext.as_str(), "lrc" | "srt" | "vtt") {
        return Err("Choose an LRC, VTT or SRT file".into());
    }
    if path.is_symlink() || (path.exists() && !path.is_file()) {
        return Err("Choose a regular file".into());
    }
    if let Some(text) = contents {
        validated_lrc(text)?;
        write_atomic_bytes(path, text.as_bytes())?;
        Ok(String::new())
    } else {
        let text = read_limited(path, LRC_LIMIT)?;
        let text = if ext == "lrc" {
            text
        } else {
            crate::lyrics::subtitles::to_lrc(&text)?
        };
        validated_lrc(&text)?;
        Ok(text)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn listening_parse(text: String) -> Result<Vec<LyricsLine>, String> {
    validated_lrc(&text)
}

#[tauri::command]
#[specta::specta]
pub fn listening_loop(
    app: AppHandle,
    player: State<'_, Arc<PlayerService>>,
    queue_id: Uuid,
    range: Option<[u32; 2]>,
) -> Result<(), String> {
    player.set_loop(&app, queue_id, range)
}

#[tauri::command]
#[specta::specta]
pub async fn listening_levels(
    player: State<'_, Arc<PlayerService>>,
) -> Result<crate::player::analysis::AudioFrame, String> {
    player.levels()
}

fn waveform(
    path: &Path,
    cache: &Path,
    duration: Option<f64>,
    bounds: Option<(u32, Option<u32>)>,
) -> Result<Vec<u8>, String> {
    const BINS: usize = 512;
    let meta = path.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file()
        || meta.len() > 1024 * 1024 * 1024
        || duration.is_some_and(|d| d > 2. * 3600. * 1000.)
    {
        return Err("Track too long for waveform".into());
    }
    let key = blake3::hash(format!("{:?}:{}:{:?}", path, meta.len(), meta.modified()).as_bytes());
    let target = match bounds {
        None => cache.join(format!("{key}.peaks")),
        Some((start, end)) => {
            cache.join(format!("{key}-{start}-{}.peaks", end.unwrap_or_default()))
        }
    };
    if let Ok(mut file) = fs::File::open(&target) {
        let mut data = vec![0; BINS];
        if file.read_exact(&mut data).is_ok() {
            return Ok(data);
        }
    }
    let wave = voxio::Waveform::generate_range(
        path.to_str().ok_or("Invalid track path")?,
        &voxio::WaveformOptions {
            bins: BINS,
            ..Default::default()
        },
        bounds,
    )
    .map_err(|_| "Waveform unavailable")?;
    if duration.is_some_and(|d| {
        d > 0. && (wave.duration.as_secs_f64() * 1000. - d).abs() > d * 0.03 + 1000.
    }) {
        return Err("Incomplete waveform".into());
    }
    let peak = wave.bins.iter().copied().fold(0.001_f32, f32::max);
    let data: Vec<_> = wave
        .bins
        .iter()
        .map(|amp| ((amp / peak).sqrt() * 255.) as u8)
        .collect();
    if write_atomic_bytes(&target, &data).is_ok() {
        crate::library::cache::Cache::Waveform.maintain(cache);
    }
    Ok(data)
}

#[tauri::command]
#[specta::specta]
pub async fn listening_waveform(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: Uuid,
) -> Result<Vec<u8>, String> {
    let library = state.active_library()?.ok_or("Choose a library")?;
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("waveforms");
    tauri::async_runtime::spawn_blocking(move || {
        let _lock = DECODER.lock().map_err(|_| "Waveform unavailable")?;
        if app.state::<Arc<PlayerService>>().current_id()? != Some(track_id) {
            return Err("Track changed".into());
        }
        let track = library
            .database
            .tracks_by_ids(&[track_id])?
            .into_iter()
            .next()
            .ok_or("Track unavailable")?;
        let path = resolve_inside_root(&library.root, &track.rel_path)?;
        let item = app
            .state::<Arc<PlayerService>>()
            .display_snapshot()?
            .current_track
            .filter(|item| item.track.id == track_id)
            .ok_or("Track changed")?;
        waveform(&path, &cache, item.track.duration_ms, item.bounds())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presentation_uses_signed_physical_work_area_coordinates() {
        let origin = PhysicalPosition::new(-2560, -300);
        let work = PhysicalSize::new(2560, 1400);
        let size = tauri::LogicalSize::new(1000., 700.).to_physical(1.5);
        assert_eq!(
            presentation_origin(origin, work, size),
            PhysicalPosition::new(-2030, -125)
        );
        assert_eq!(
            presentation_origin(origin, work, PhysicalSize::new(3200, 1800)),
            origin
        );
        assert_eq!(
            presentation_origin(
                PhysicalPosition::new(1920, 40),
                PhysicalSize::new(1920, 1040),
                size
            ),
            PhysicalPosition::new(2130, 40)
        );
    }
    #[test]
    fn waveform_is_cached_and_bounded() {
        let cache = tempfile::tempdir().unwrap();
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/library-a/Café/four.wav");
        let bins = waveform(&path, cache.path(), None, None).unwrap();
        assert_eq!(bins.len(), 512);
        assert_eq!(waveform(&path, cache.path(), None, None).unwrap(), bins);
        assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 1);
    }
    #[test]
    fn local_lrc_round_trip_keeps_word_tags_and_rejects_invalid_writes() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("test.LRC");
        let text = "[00:01.000]<00:01.000>First <00:01.250>word";
        transfer_lrc(&target, Some(text)).unwrap();
        assert_eq!(transfer_lrc(&target, None).unwrap(), text);
        let sub = root.path().join("test.SRT");
        let original = "1\n00:00:01,000 --> 00:00:02,000\nTest";
        fs::write(&sub, original).unwrap();
        assert_eq!(transfer_lrc(&sub, None).unwrap(), "[00:01.000] Test\n");
        assert_eq!(
            transfer_lrc(&sub, Some(text)).unwrap_err(),
            "Save the file as .lrc"
        );
        assert_eq!(
            transfer_lrc(&root.path().join("song.txt"), None).unwrap_err(),
            "Choose an LRC, VTT or SRT file"
        );
        assert_eq!(fs::read_to_string(&sub).unwrap(), original);
        assert!(transfer_lrc(&target, Some("plain text")).is_err());
        assert!(transfer_lrc(&root.path().join("song.flac"), Some(text)).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), text);
        fs::write(&target, [0xff, 0xff]).unwrap();
        assert!(transfer_lrc(&target, None).is_err());
    }
}
