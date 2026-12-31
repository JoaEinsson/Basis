use super::*;
use crate::{library::scanner::is_supported_audio_path, portable::paths::resolve_inside_root};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

const BUSY: &str = "Transfer unavailable";
const STALE: &str = "Music folder changed";
const CANCEL: &str = "Copy cancelled";
const COPY_ERROR: &str = "Could not copy the playlist";
#[derive(Serialize, Type)]
pub struct ImportOption {
    name: String,
    matched: u32,
    skipped: u32,
    unavailable: Vec<String>,
    sample: Vec<String>,
}
#[derive(Serialize, Type)]
pub struct ImportPreview {
    token: Uuid,
    lists: Vec<ImportOption>,
}
struct Pending {
    token: Uuid,
    root: PathBuf,
    library: Uuid,
    lists: Vec<exchange::Selection>,
}
#[derive(Default)]
pub struct Transfers {
    pending: Mutex<Option<Pending>>,
    copy: Mutex<Option<Copy>>,
}

#[tauri::command]
#[specta::specta]
pub async fn preview_import(
    app: AppHandle,
    state: State<'_, AppState>,
    transfers: State<'_, Transfers>,
    portuguese: bool,
) -> Result<Option<ImportPreview>, String> {
    let library = active_library(&state)?;
    let Some(path) = pick_list(app, PlaylistDialog::Import, portuguese).await? else {
        return Ok(None);
    };
    let (pending, preview) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let lists = exchange::load(&library, &path)?;
        let token = Uuid::new_v4();
        let preview = ImportPreview {
            token,
            lists: lists
                .iter()
                .map(|s| ImportOption {
                    name: s.name.clone(),
                    matched: s.items.len() as u32,
                    skipped: s.skipped,
                    unavailable: s.unavailable.clone(),
                    sample: s
                        .items
                        .iter()
                        .take(3)
                        .map(|item| item.path.chars().take(256).collect())
                        .collect(),
                })
                .collect(),
        };
        Ok((
            Pending {
                token,
                root: library.root,
                library: library.summary.library_id,
                lists,
            },
            preview,
        ))
    })
    .await
    .map_err(|_| BUSY)??;
    let current = active_library(&state)?;
    if pending.root != current.root || pending.library != current.summary.library_id {
        return Err(STALE.into());
    }
    *transfers.pending.lock().map_err(|_| BUSY)? = Some(pending);
    Ok(Some(preview))
}

#[tauri::command]
#[specta::specta]
pub async fn finish_import(
    state: State<'_, AppState>,
    transfers: State<'_, Transfers>,
    token: Uuid,
    index: Option<u32>,
) -> Result<Option<Uuid>, String> {
    let mut pending = {
        let mut guard = transfers.pending.lock().map_err(|_| BUSY)?;
        if guard.as_ref().is_none_or(|p| p.token != token) {
            return Err("Choose the playlist again".into());
        }
        guard.take().ok_or(BUSY)?
    };
    let Some(i) = index.map(|i| i as usize) else {
        return Ok(None);
    };
    let library = active_library(&state)?;
    if pending.root != library.root || pending.library != library.summary.library_id {
        return Err(STALE.into());
    }
    if i >= pending.lists.len() {
        return Err(BUSY.into());
    }
    let list = pending.lists.swap_remove(i);
    if list.items.is_empty() {
        return Err("No tracks found in this library".into());
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _lock = state.lock_switch()?;
        let active = state.active_library()?.ok_or(STALE)?;
        if active.root != library.root || active.summary.library_id != library.summary.library_id {
            return Err(STALE.into());
        }
        library.check_drive()?;
        create_playlist(
            &library.root,
            PlaylistDraft::Static {
                name: list.name,
                items: list.items,
            },
        )
        .map(|p| Some(p.id()))
    })
    .await
    .map_err(|_| BUSY)?
}

#[derive(Clone, Serialize, Type)]
pub struct CopyStatus {
    id: Uuid,
    total: u32,
    done: u32,
    running: bool,
    destination: String,
    folder: Option<String>,
    error: Option<String>,
}
struct Copy {
    status: CopyStatus,
    stop: Arc<AtomicBool>,
}
#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CopyAction {
    Start,
    Status,
    Cancel,
    Reveal,
}

fn clean_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .take(64)
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_owned()
}
pub(super) fn copy_tracks(
    library: &ActiveLibrary,
    base: &Path,
    paths: &[String],
    name: &str,
    stop: &AtomicBool,
    mut progress: impl FnMut(u32) -> Result<(), String>,
) -> Result<PathBuf, String> {
    if paths.is_empty() {
        return Err("No tracks found in this library".into());
    }
    let base = base.canonicalize().map_err(|_| COPY_ERROR)?;
    if base.starts_with(library.root.canonicalize().map_err(|_| STALE)?) {
        return Err("Choose a folder outside the music library".into());
    }
    let stage = tempfile::Builder::new()
        .prefix(&format!("Basis - {} - ", clean_name(name)))
        .tempdir_in(&base)
        .map_err(|_| COPY_ERROR)?;
    let mut playlist = String::from("#EXTM3U\n");
    let mut copied = HashMap::new();
    let mut buffer = vec![0; 256 * 1024];
    for (index, rel) in paths.iter().enumerate() {
        if stop.load(Ordering::Acquire) {
            return Err(CANCEL.into());
        }
        if !copied.contains_key(rel) {
            let path = resolve_inside_root(&library.root, rel)?;
            if !is_supported_audio_path(&path)
                || !path.is_file()
                || path
                    .components()
                    .any(|c| c.as_os_str().eq_ignore_ascii_case(".musiclib"))
            {
                return Err(COPY_ERROR.into());
            }
            let ext = path
                .extension()
                .and_then(|v| v.to_str())
                .ok_or(COPY_ERROR)?;
            let stem = clean_name(
                path.file_stem()
                    .and_then(|v| v.to_str())
                    .ok_or(COPY_ERROR)?,
            );
            let file = format!("{:05} - {stem}.{ext}", index + 1);
            let mut input = std::fs::File::open(&path).map_err(|_| COPY_ERROR)?;
            let size = input.metadata().map_err(|_| COPY_ERROR)?.len();
            let mut output =
                std::fs::File::create_new(stage.path().join(&file)).map_err(|_| COPY_ERROR)?;
            let mut written = 0;
            loop {
                if stop.load(Ordering::Acquire) {
                    return Err(CANCEL.into());
                }
                let n = input.read(&mut buffer).map_err(|_| COPY_ERROR)?;
                if n == 0 {
                    break;
                }
                written += n as u64;
                if written > size {
                    return Err(COPY_ERROR.into());
                }
                output.write_all(&buffer[..n]).map_err(|_| COPY_ERROR)?;
            }
            if written != size {
                return Err(COPY_ERROR.into());
            }
            output.sync_all().map_err(|_| COPY_ERROR)?;
            copied.insert(rel, file);
        }
        playlist.push_str("./");
        playlist.push_str(&copied[rel]);
        playlist.push('\n');
        progress((index + 1) as u32)?;
    }
    if stop.load(Ordering::Acquire) {
        return Err(CANCEL.into());
    }
    let mut list =
        std::fs::File::create_new(stage.path().join("Playlist.m3u8")).map_err(|_| COPY_ERROR)?;
    list.write_all(playlist.as_bytes())
        .and_then(|_| list.sync_all())
        .map_err(|_| COPY_ERROR)?;
    drop(list);
    Ok(stage.keep())
}

fn start_copy(
    app: AppHandle,
    library: ActiveLibrary,
    id: Uuid,
    folder: PathBuf,
    stop: Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let paths = exchange::playlist_paths(&library, id)?;
    let name = find_playlist(&library.root, id)?.name().to_owned();
    let transfers = app.state::<Transfers>();
    let update = |done| {
        let current = active_library(&app.state::<AppState>())?;
        if current.summary.library_id != library.summary.library_id || current.root != library.root
        {
            return Err(STALE.to_owned());
        }
        let mut guard = transfers.copy.lock().map_err(|_| BUSY)?;
        let job = guard.as_mut().ok_or(BUSY)?;
        job.status.total = paths.len() as u32;
        job.status.done = done;
        Ok(())
    };
    update(0)?;
    copy_tracks(&library, &folder, &paths, &name, &stop, update)
}

#[tauri::command]
#[specta::specta]
pub async fn playlist_copy(
    app: AppHandle,
    state: State<'_, AppState>,
    transfers: State<'_, Transfers>,
    id: Uuid,
    action: CopyAction,
    portuguese: bool,
) -> Result<Option<CopyStatus>, String> {
    if !matches!(action, CopyAction::Start) {
        let guard = transfers.copy.lock().map_err(|_| BUSY)?;
        let Some(job) = guard.as_ref().filter(|j| j.status.id == id) else {
            return Ok(None);
        };
        if matches!(action, CopyAction::Cancel) {
            job.stop.store(true, Ordering::Release)
        }
        if matches!(action, CopyAction::Reveal) {
            let folder = job.status.folder.as_ref().ok_or(BUSY)?;
            open::that(Path::new(folder)).map_err(|_| COPY_ERROR)?;
        }
        return Ok(Some(job.status.clone()));
    }
    let library = active_library(&state)?;
    let title = if portuguese {
        "Copiar playlist"
    } else {
        "Copy playlist"
    };
    let Some(folder) = crate::commands::library::choose_folder(&app, title).await? else {
        return Ok(None);
    };
    let status = CopyStatus {
        id,
        total: 0,
        done: 0,
        running: true,
        error: None,
        destination: folder.to_string_lossy().into_owned(),
        folder: None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut guard = transfers.copy.lock().map_err(|_| BUSY)?;
        if guard.as_ref().is_some_and(|j| j.status.running) {
            return Err("Another copy is running".into());
        }
        *guard = Some(Copy {
            status: status.clone(),
            stop: stop.clone(),
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = start_copy(app.clone(), library, id, folder, stop);
        if let Ok(mut guard) = app.state::<Transfers>().copy.lock() {
            if let Some(job) = guard.as_mut() {
                job.status.running = false;
                match result {
                    Ok(path) => job.status.folder = Some(path.to_string_lossy().into_owned()),
                    Err(e) => job.status.error = Some(e),
                }
            }
        };
    });
    Ok(Some(status))
}
