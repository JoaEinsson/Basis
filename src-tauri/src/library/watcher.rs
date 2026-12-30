use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use notify::{
    event::{AccessKind, AccessMode},
    Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as TauriSpectaEvent;

use crate::{
    app_state::{ActiveLibrary, AppState},
    domain::track::LibrarySummary,
    portable::{
        events::{rebuild_projection, reconcile_history},
        paths::normalize_from_absolute,
    },
};

use super::scanner::{
    is_supported_audio_path, reindex_audio_path, reindex_audio_tree, remove_indexed_path_prefix,
    scan_while,
};

const DEBOUNCE: Duration = Duration::from_millis(500);
const STABILITY_SAMPLE: Duration = Duration::from_millis(125);
const MAX_STABILITY_SAMPLES: usize = 40;
const MAX_BATCH_PATHS: usize = 4096;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Type, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum LibraryChangeKind {
    Audio,
    Views,
    Playlists,
    Events,
    Themes,
    Workspace,
    Lyrics,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, TauriSpectaEvent)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "library://changed")]
pub struct LibraryChangedEvent {
    pub summary: LibrarySummary,
    pub kinds: Vec<LibraryChangeKind>,
    pub changed_paths: Vec<String>,
    pub error: Option<String>,
}

pub fn start_library_watcher(app: AppHandle, state: AppState, generation: u64) {
    thread::spawn(move || {
        let active = match state.active_library() {
            Ok(Some(active)) if state.is_generation_current(generation) => active,
            _ => return,
        };
        if let Err(error) = watch_loop(&app, &state, generation, active) {
            if let Ok(Some(summary)) = state.mark_failed(generation) {
                let _ = LibraryChangedEvent {
                    summary,
                    kinds: Vec::new(),
                    changed_paths: Vec::new(),
                    error: Some(error),
                }
                .emit(&app);
            }
        }
    });
}

// inotify reports OPEN for our own reads. Never let those events restart
// the debounce timer or turn a history read into another projection rebuild.
fn relevant(event: &Event) -> bool {
    if event.need_rescan() {
        return true;
    }
    match event.kind {
        EventKind::Access(access) => matches!(access, AccessKind::Close(AccessMode::Write)),
        _ => true,
    }
}

fn watch_loop(
    app: &AppHandle,
    state: &AppState,
    generation: u64,
    active: ActiveLibrary,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel();
    let mut watcher = RecommendedWatcher::new(
        move |event: notify::Result<Event>| {
            if event.as_ref().map_or(true, relevant) {
                let _ = sender.send(event);
            }
        },
        Config::default(),
    )
    .map_err(|error| format!("Could not initialize the library watcher: {error}"))?;
    watcher
        .watch(&active.root, RecursiveMode::Recursive)
        .map_err(|error| format!("Could not watch the selected library: {error}"))?;

    let mut checked = Instant::now();
    while state.is_generation_current(generation) {
        // Removable media can disappear without a filesystem notification.
        if checked.elapsed() >= Duration::from_secs(10) {
            active.check_drive()?;
            checked = Instant::now();
        }
        let first = match receiver.recv_timeout(Duration::from_millis(250)) {
            Ok(Ok(event)) => event,
            Ok(Err(error)) => {
                emit_error(
                    app,
                    state,
                    generation,
                    format!("Library watcher error: {error}"),
                );
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let mut paths = BTreeSet::new();
        let mut overflowed = collect_paths(&active.root, &first, &mut paths);
        let mut deadline = Instant::now() + DEBOUNCE;
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            if !state.is_generation_current(generation) {
                return Ok(());
            }
            if Instant::now() >= limit {
                break;
            }
            let timeout = deadline.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(timeout) {
                Ok(Ok(event)) => {
                    overflowed |= collect_paths(&active.root, &event, &mut paths);
                    deadline = Instant::now() + DEBOUNCE;
                }
                Ok(Err(error)) => {
                    emit_error(
                        app,
                        state,
                        generation,
                        format!("Library watcher error: {error}"),
                    );
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
        if !state.is_generation_current(generation) {
            return Ok(());
        }
        if overflowed {
            rescan_after_overflow(app, state, generation, &active)?;
            continue;
        }
        process_paths(app, state, generation, &active, paths)?;
    }
    Ok(())
}

fn collect_paths(root: &Path, event: &Event, paths: &mut BTreeSet<PathBuf>) -> bool {
    let mut overflowed = event.need_rescan();
    for path in &event.paths {
        if paths.len() >= MAX_BATCH_PATHS {
            overflowed = true;
            continue;
        }
        let absolute = if path.is_absolute() {
            path.clone()
        } else {
            root.join(path)
        };
        if absolute.starts_with(root.join(crate::portable::backup::RECOVERY)) {
            continue;
        }
        if absolute == root.join(".musiclib/overrides/tracks/catalog.json") {
            overflowed = true;
        }
        if absolute.starts_with(root) {
            paths.insert(absolute);
        }
    }
    overflowed
}

fn rescan_after_overflow(
    app: &AppHandle,
    state: &AppState,
    generation: u64,
    active: &ActiveLibrary,
) -> Result<(), String> {
    scan_while(
        &active.root,
        active.summary.library_id,
        &active.database,
        &active.artwork_cache_dir,
        |_| {},
        || state.is_generation_current(generation),
    )?;
    active.check_drive()?;
    rebuild_projection(&active.root, &active.database)?;
    let Some(summary) = state.refresh_summary(generation)? else {
        return Ok(());
    };
    LibraryChangedEvent {
        summary,
        kinds: vec![
            LibraryChangeKind::Audio,
            LibraryChangeKind::Views,
            LibraryChangeKind::Playlists,
            LibraryChangeKind::Events,
            LibraryChangeKind::Themes,
            LibraryChangeKind::Workspace,
            LibraryChangeKind::Lyrics,
        ],
        changed_paths: Vec::new(),
        error: None,
    }
    .emit(app)
    .map_err(|error| format!("Could not publish the library rescan: {error}"))
}

fn process_paths(
    app: &AppHandle,
    state: &AppState,
    generation: u64,
    active: &ActiveLibrary,
    paths: BTreeSet<PathBuf>,
) -> Result<(), String> {
    let mut kinds = BTreeSet::new();
    let mut changed_paths = BTreeSet::new();
    let mut projection_changed = false;
    let mut first_error = None;
    // A single burst can contain a directory and every file under it.
    // Sample the entire batch together, never sleep per song.
    let unstable = wait_until_stable(&paths, state, generation);
    active.check_drive()?;
    let mut artwork = super::artwork::ArtworkBatch::new(&active.artwork_cache_dir);
    let mut indexed_trees: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !state.is_generation_current(generation) {
            return Ok(());
        }
        let Some(kind) = classify_path(&active.root, &path) else {
            continue;
        };
        if kind != LibraryChangeKind::Audio {
            kinds.insert(kind);
        }
        if let Ok(relative) = normalize_from_absolute(&active.root, &path) {
            changed_paths.insert(relative);
        }
        if kind != LibraryChangeKind::Audio {
            if kind == LibraryChangeKind::Events {
                projection_changed = true;
            }
            continue;
        }

        if indexed_trees.iter().any(|tree| path.starts_with(tree)) {
            continue;
        }
        if unstable.contains(&path) {
            first_error.get_or_insert_with(|| {
                "A changed audio file did not become stable in time".to_owned()
            });
            kinds.insert(kind);
            continue;
        }
        let result = if path.is_dir() {
            if unstable.iter().any(|file| file.starts_with(&path)) {
                continue;
            }
            reindex_audio_tree(
                &active.root,
                active.summary.library_id,
                &active.database,
                &mut artwork,
                &path,
            )
            .inspect(|_| {
                indexed_trees.push(path.clone());
            })
        } else if is_supported_audio_path(&path) {
            reindex_audio_path(
                &active.root,
                active.summary.library_id,
                &active.database,
                &mut artwork,
                &path,
            )
            .map(|outcome| outcome != super::scanner::IncrementalIndexOutcome::Unchanged)
        } else {
            remove_indexed_path_prefix(
                &active.root,
                active.summary.library_id,
                &active.database,
                &path,
            )
        };
        if matches!(result, Ok(false)) {
            continue;
        }
        kinds.insert(kind);
        if let Err(error) = result {
            first_error.get_or_insert(error);
        } else {
            projection_changed = true;
        }
    }

    if changed_paths.contains(crate::portable::fields::FILE) {
        active.database.refresh_fields(&active.root)?;
        kinds.insert(LibraryChangeKind::Audio);
        kinds.insert(LibraryChangeKind::Playlists);
    }
    if kinds.is_empty() {
        return Ok(());
    }
    if kinds.contains(&LibraryChangeKind::Audio) {
        if let Err(error) = active
            .database
            .reproject_album_identities(active.summary.library_id)
        {
            first_error.get_or_insert(error);
        }
    }
    if projection_changed {
        active.check_drive()?;
        let result = if kinds.contains(&LibraryChangeKind::Audio) {
            rebuild_projection(&active.root, &active.database).map(|_| true)
        } else {
            reconcile_history(&active.root, &active.database, &changed_paths)
        };
        match result {
            Ok(false) if kinds.len() == 1 && first_error.is_none() => return Ok(()),
            Err(error) => {
                first_error.get_or_insert(error);
            }
            _ => {}
        }
    }
    let Some(summary) = state.refresh_summary(generation)? else {
        return Ok(());
    };
    LibraryChangedEvent {
        summary,
        kinds: kinds.into_iter().collect(),
        changed_paths: changed_paths.into_iter().collect(),
        error: first_error,
    }
    .emit(app)
    .map_err(|error| format!("Could not publish the library change: {error}"))
}

fn classify_path(root: &Path, path: &Path) -> Option<LibraryChangeKind> {
    let relative = normalize_from_absolute(root, path).ok()?;
    let normalized = relative.to_ascii_lowercase();
    if normalized.starts_with(".musiclib/overrides/") {
        return None;
    }
    if normalized == ".musiclib/fields.json" {
        return Some(LibraryChangeKind::Views);
    }
    if normalized == ".musiclib/workspace.json" {
        return Some(LibraryChangeKind::Workspace);
    }
    if normalized == ".musiclib" || normalized == ".musiclib/views" {
        return Some(LibraryChangeKind::Workspace);
    }
    if normalized.starts_with(".musiclib/views/") {
        return Some(LibraryChangeKind::Views);
    }
    if normalized == ".musiclib/playlists" || normalized.starts_with(".musiclib/playlists/") {
        return Some(LibraryChangeKind::Playlists);
    }
    if normalized == ".musiclib/relinks.json"
        || normalized == ".musiclib/events"
        || normalized.starts_with(".musiclib/events/")
    {
        return Some(LibraryChangeKind::Events);
    }
    if normalized == ".musiclib/themes" || normalized.starts_with(".musiclib/themes/") {
        return Some(LibraryChangeKind::Themes);
    }
    if normalized == ".musiclib/lyrics"
        || normalized.starts_with(".musiclib/lyrics/")
        || normalized.ends_with(".lrc")
        || normalized.ends_with(".srt")
        || normalized.ends_with(".vtt")
    {
        return Some(LibraryChangeKind::Lyrics);
    }
    if normalized.starts_with(".musiclib/") {
        return None;
    }
    if is_supported_audio_path(path)
        || path.is_dir()
        || (!path.exists() && path.extension().is_none())
    {
        return Some(LibraryChangeKind::Audio);
    }
    None
}

fn wait_until_stable(
    paths: &BTreeSet<PathBuf>,
    state: &AppState,
    generation: u64,
) -> BTreeSet<PathBuf> {
    let mut pending: Vec<_> = paths
        .iter()
        .filter(|path| is_supported_audio_path(path))
        .map(|p| (p, None, 0u8))
        .collect();
    for _ in 0..MAX_STABILITY_SAMPLES {
        if pending.is_empty() || !state.is_generation_current(generation) {
            break;
        }
        pending.retain_mut(|(path, previous, stable_samples)| {
            let metadata = match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_file() => metadata,
                Ok(_) => return false,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
                Err(_) => return true,
            };
            let fingerprint = (metadata.len(), modified_ns(&metadata));
            if *previous == Some(fingerprint) {
                *stable_samples += 1;
            } else {
                *previous = Some(fingerprint);
                *stable_samples = 0;
            }
            *stable_samples < 2
        });
        if !pending.is_empty() {
            thread::sleep(STABILITY_SAMPLE);
        }
    }
    pending
        .into_iter()
        .map(|(path, _, _)| path.clone())
        .collect()
}

fn modified_ns(metadata: &fs::Metadata) -> u128 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or_default()
}

fn emit_error(app: &AppHandle, state: &AppState, generation: u64, error: String) {
    if let Ok(Some(summary)) = state.refresh_summary(generation) {
        let _ = LibraryChangedEvent {
            summary,
            kinds: Vec::new(),
            changed_paths: Vec::new(),
            error: Some(error),
        }
        .emit(app);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{classify_path, LibraryChangeKind};

    #[test]
    fn ignores_reads_but_keeps_close_write_and_mutations() {
        use super::{relevant, AccessKind, AccessMode, Event, EventKind};
        for kind in [
            AccessKind::Open(AccessMode::Any),
            AccessKind::Read,
            AccessKind::Close(AccessMode::Read),
        ] {
            assert!(!relevant(&Event::new(EventKind::Access(kind))));
        }
        for kind in [
            EventKind::Access(AccessKind::Close(AccessMode::Write)),
            EventKind::Create(notify::event::CreateKind::Any),
            EventKind::Modify(notify::event::ModifyKind::Any),
            EventKind::Remove(notify::event::RemoveKind::Any),
        ] {
            assert!(relevant(&Event::new(kind)));
        }
    }

    #[test]
    fn samples_a_batch_of_audio_changes_together() {
        let temp = tempfile::tempdir().unwrap();
        let paths = (0..25)
            .map(|n| {
                let file = temp.path().join(format!("{n}.wav"));
                fs::write(&file, b"test").unwrap();
                file
            })
            .collect();
        let state = super::AppState::default();
        assert!(super::wait_until_stable(&paths, &state, 0).is_empty());
        assert_eq!(super::wait_until_stable(&paths, &state, 1).len(), 25);
    }

    #[test]
    fn watcher_skips_its_own_reads_and_receives_external_changes() {
        use notify::{RecommendedWatcher, RecursiveMode, Watcher};
        use std::{sync::mpsc, time::Duration};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("example.lrc");
        fs::write(&path, b"first").unwrap();
        let (tx, rx) = mpsc::channel();
        let mut watcher = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                if let Ok(event) = event {
                    if super::relevant(&event) {
                        let _ = tx.send(event);
                    }
                }
            },
            notify::Config::default(),
        )
        .unwrap();
        watcher
            .watch(temp.path(), RecursiveMode::Recursive)
            .unwrap();
        for _ in 0..12 {
            fs::read(&path).unwrap();
        }
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(350)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        fs::write(&path, b"changed").unwrap();
        assert!(rx
            .recv_timeout(Duration::from_secs(4))
            .unwrap()
            .paths
            .iter()
            .any(|p| p.ends_with("example.lrc")));
        let target = temp.path().join("renamed.lrc");
        fs::rename(path, &target).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        loop {
            let event = rx
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap();
            if event.paths.iter().any(|p| p.ends_with("renamed.lrc")) {
                break;
            }
        }
    }

    #[test]
    fn classifies_portable_atomic_replacement_by_final_path() {
        let root = std::env::temp_dir().join(format!("basis-watch-{}", uuid::Uuid::new_v4()));
        let path = root.join(".musiclib/views/custom.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, b"{}").unwrap();
        fs::rename(temporary, &path).unwrap();
        assert_eq!(classify_path(&root, &path), Some(LibraryChangeKind::Views));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn classifies_audio_and_ignores_unrelated_files() {
        let root = std::env::temp_dir().join(format!("basis-watch-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        assert_eq!(
            classify_path(&root, &root.join("album/track.FLAC")),
            Some(LibraryChangeKind::Audio)
        );
        assert_eq!(classify_path(&root, &root.join("cover.jpg")), None);
        assert_eq!(
            classify_path(&root, &root.join("album/track.lrc")),
            Some(LibraryChangeKind::Lyrics)
        );
        fs::remove_dir_all(root).unwrap();
    }
}
