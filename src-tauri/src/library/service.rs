use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use blake3::Hash;

use crate::{
    app_state::{ActiveLibrary, AppState},
    commands::library::start_scan,
    domain::track::{LibraryStatus, LibrarySummary, ScanProgress},
    index::db::IndexDatabase,
    local_settings::{recent_library_roots, remember_library_root},
    portable::{
        manifest::{ensure_layout, existing_manifest, DIFFERENT_LIBRARY, UNAVAILABLE},
        paths::resolve_inside_root,
        workspace::ensure_workspace,
    },
};
use tauri::{AppHandle, Manager};

pub fn open_library(
    root: PathBuf,
    app_data_dir: &Path,
    app_cache_dir: &Path,
) -> Result<ActiveLibrary, String> {
    open_root(root, app_data_dir, app_cache_dir, None)
}

pub fn reopen_library(path: &str, data: &Path, cache: &Path) -> Result<ActiveLibrary, String> {
    let (_, expected) = recent_library_roots(data)?
        .into_iter()
        .find(|(saved, _)| saved == path)
        .ok_or("Choose this folder again.")?;
    let root = PathBuf::from(path);
    if !root.is_absolute() || root.canonicalize().map_err(|_| UNAVAILABLE)? != root {
        return Err(UNAVAILABLE.into());
    }
    crate::portable::backup::recover(&root, expected)?;
    let manifest = existing_manifest(&root, expected)?;
    // Pre-0.17 settings only recorded paths. Check the previous index before
    // adopting an ID if a different disk may now occupy the same mount.
    if expected.is_none() {
        let libraries = data.join("basis/libraries");
        let hash = root_instance_hash(&root)?;
        let current = libraries.join(manifest.library_id.to_string()).join(&hash);
        if !current.join("index.sqlite3").is_file() && libraries.is_dir() {
            for entry in fs::read_dir(libraries).map_err(|e| e.to_string())? {
                if entry
                    .map_err(|e| e.to_string())?
                    .path()
                    .join(&hash)
                    .join("index.sqlite3")
                    .is_file()
                {
                    return Err(DIFFERENT_LIBRARY.into());
                }
            }
        }
    }
    open_root(root, data, cache, Some(manifest.library_id))
}

fn open_root(
    root: PathBuf,
    app_data_dir: &Path,
    app_cache_dir: &Path,
    expected: Option<uuid::Uuid>,
) -> Result<ActiveLibrary, String> {
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Could not access selected library folder: {error}"))?;
    if !canonical_root.is_dir() {
        return Err("The selected library root must be a folder".to_owned());
    }
    ensure_utf8_path(&canonical_root)?;
    probe_writable_root(&canonical_root)?;

    let manifest = match expected {
        Some(id) => {
            let manifest = existing_manifest(&canonical_root, Some(id))?;
            crate::portable::manifest::ensure_subdirectories(&canonical_root)?;
            manifest
        }
        None => {
            if !canonical_root
                .join(".musiclib")
                .try_exists()
                .map_err(|e| e.to_string())?
                && canonical_root
                    .join(crate::portable::backup::RECOVERY)
                    .is_dir()
            {
                let expected = recent_library_roots(app_data_dir)?
                    .into_iter()
                    .find(|(path, _)| Path::new(path) == canonical_root)
                    .and_then(|(_, id)| id);
                crate::portable::backup::recover(&canonical_root, expected)?;
            }
            ensure_layout(&canonical_root)?
        }
    };
    // A bad workspace must not disable playback. Mutations still validate it strictly.
    if !canonical_root
        .join(".musiclib/workspace.json")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        ensure_workspace(&canonical_root)?;
    }
    let manifest_path = resolve_inside_root(&canonical_root, ".musiclib/manifest.json")?;
    if !manifest_path.is_file() {
        return Err("Basis could not create the portable library manifest".to_owned());
    }
    let root_instance_hash = root_instance_hash(&canonical_root)?;
    let database_path = app_data_dir
        .join("basis")
        .join("libraries")
        .join(manifest.library_id.to_string())
        .join(&root_instance_hash)
        .join("index.sqlite3");
    let (database, track_count) =
        IndexDatabase::open_for_library(database_path, manifest.library_id)?;
    let artwork_cache_dir = app_cache_dir.join("basis").join("artwork");
    let track_count = u32::try_from(track_count).unwrap_or(u32::MAX);
    let root_path = canonical_root
        .to_str()
        .ok_or_else(|| "Selected library path must be valid UTF-8".to_owned())?
        .to_owned();

    Ok(ActiveLibrary {
        root: canonical_root,
        database,
        artwork_cache_dir,
        summary: LibrarySummary {
            library_id: manifest.library_id,
            root_instance_hash,
            root_path,
            track_count,
            status: LibraryStatus::Ready,
        },
        progress: ScanProgress {
            complete: true,
            ..ScanProgress::default()
        },
    })
}

pub fn restore_recent_library(app: &AppHandle) -> Result<(), String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve Basis application data: {error}"))?;
    let app_cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("Could not resolve Basis application cache: {error}"))?;
    let state = app.state::<AppState>();
    if let Some((root, id)) = recent_library_roots(&app_data_dir)?.into_iter().next() {
        let active = reopen_library(&root, &app_data_dir, &app_cache_dir)?;
        if id.is_none() {
            remember_library_root(&app_data_dir, &active.root, active.summary.library_id)?;
        }
        state.set_active_library(active)?;
        let generation = state.begin_scan()?;
        start_scan(app.clone(), state.inner().clone(), generation);
    }
    Ok(())
}

pub fn root_instance_hash(root: &Path) -> Result<String, String> {
    let root = root
        .to_str()
        .ok_or_else(|| "Library root must be valid UTF-8".to_owned())?;
    Ok(hash(root).to_hex().to_string())
}

pub fn probe_writable_root(root: &Path) -> Result<(), String> {
    let probe_path = root.join(format!(".basis-write-probe-{}", uuid::Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        let mut probe = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe_path)
            .map_err(|error| format!("The selected library folder is not writable: {error}"))?;
        probe
            .write_all(b"Basis writable root probe\n")
            .map_err(|error| format!("Could not write to the selected library folder: {error}"))?;
        probe
            .sync_all()
            .map_err(|error| format!("Could not sync the selected library folder: {error}"))?;
        Ok(())
    })();
    if probe_path.exists() {
        fs::remove_file(&probe_path)
            .map_err(|error| format!("Could not remove Basis write probe: {error}"))?;
    }
    result
}

fn ensure_utf8_path(path: &Path) -> Result<(), String> {
    if path.to_str().is_none() {
        return Err("Selected library path must be valid UTF-8".to_owned());
    }
    Ok(())
}

fn hash(value: &str) -> Hash {
    blake3::hash(value.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use crate::{
        library::scanner::scan_library, portable::manifest::ensure_layout,
        portable::workspace::ensure_workspace,
    };

    use super::open_library;

    #[test]
    fn newer_workspace_keeps_library_readable_and_rejects_workspace_writes() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("music");
        fs::create_dir(&root).unwrap();
        ensure_layout(&root).unwrap();
        let p = root.join(".musiclib/workspace.json");
        let mut workspace = ensure_workspace(&root).unwrap();
        workspace.schema_version = 99;
        let bytes = serde_json::to_vec(&workspace).unwrap();
        fs::write(&p, &bytes).unwrap();
        open_library(
            root.clone(),
            &d.path().join("data"),
            &d.path().join("cache"),
        )
        .unwrap();
        assert!(!crate::portable::views::load_navigation(&root)
            .unwrap()
            .warnings
            .is_empty());
        assert!(crate::portable::views::set_pinned_views(&root, vec![]).is_err());
        assert_eq!(fs::read(p).unwrap(), bytes);
    }

    #[test]
    fn legacy_settings_recover_the_library_id_from_the_index() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("media");
        let data = temp.path().join("data");
        let cache = temp.path().join("cache");
        fs::create_dir(&root).unwrap();
        let original = open_library(root.clone(), &data, &cache).unwrap();
        let path = &original.summary.root_path;
        let settings = data.join("basis/settings.json");
        let legacy = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1, "recent_roots": [path]
        }))
        .unwrap();
        fs::write(&settings, &legacy).unwrap();
        let reopened = super::reopen_library(path, &data, &cache).unwrap();
        assert_eq!(reopened.summary.library_id, original.summary.library_id);
        fs::rename(&root, temp.path().join("original")).unwrap();
        fs::create_dir(&root).unwrap();
        ensure_layout(&root).unwrap();
        assert_eq!(
            super::reopen_library(path, &data, &cache).err().as_deref(),
            Some(super::DIFFERENT_LIBRARY)
        );
        assert_eq!(fs::read(&settings).unwrap(), legacy);
    }

    #[test]
    fn recent_folders_never_initialize_an_empty_mount_or_follow_another_disk() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("drive");
        let offline = temp.path().join("offline");
        let data = temp.path().join("data");
        let cache = temp.path().join("cache");
        fs::create_dir(&root).unwrap();
        let first = open_library(root.clone(), &data, &cache).unwrap();
        let path = &first.summary.root_path;
        assert!(super::reopen_library(path, &data, &cache).is_err());
        super::remember_library_root(&data, &first.root, first.summary.library_id).unwrap();
        fs::rename(&root, &offline).unwrap();
        assert!(super::reopen_library(path, &data, &cache).is_err());
        fs::create_dir(&root).unwrap();
        assert!(super::reopen_library(path, &data, &cache).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        ensure_layout(&root).unwrap();
        assert_eq!(
            super::reopen_library(path, &data, &cache).err().as_deref(),
            Some(super::DIFFERENT_LIBRARY)
        );
        assert!(!root.join(".musiclib/workspace.json").exists());
        fs::rename(&root, temp.path().join("replacement")).unwrap();
        fs::rename(offline, &root).unwrap();
        let restored = super::reopen_library(path, &data, &cache).unwrap();
        assert_eq!(restored.summary.library_id, first.summary.library_id);
        assert_eq!(restored.database.path(), first.database.path());
    }

    #[test]
    fn missing_library_can_be_reopened_after_the_folder_returns() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("absent");
        let data = temp.path().join("appdata");
        let cache = temp.path().join("cache");
        assert!(open_library(root.clone(), &data, &cache).is_err());
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        let library = open_library(root.clone(), &data, &cache).unwrap();
        assert_eq!(library.summary.track_count, 0);
        let restored = open_library(root, &data, &cache).unwrap();
        assert_eq!(library.summary.library_id, restored.summary.library_id);
    }

    #[test]
    fn copied_roots_with_one_library_id_get_distinct_local_indexes() {
        let base = std::env::temp_dir().join(format!("basis-copy-{}", uuid::Uuid::new_v4()));
        let original = base.join("original");
        let copy = base.join("copy");
        let app_data = base.join("app-data");
        fs::create_dir_all(&original).unwrap();
        fs::create_dir_all(&copy).unwrap();
        let manifest = ensure_layout(&original).unwrap();
        ensure_workspace(&original).unwrap();
        fs::create_dir_all(copy.join(".musiclib")).unwrap();
        fs::copy(
            original.join(".musiclib/manifest.json"),
            copy.join(".musiclib/manifest.json"),
        )
        .unwrap();
        ensure_workspace(&copy).unwrap();

        let cache = base.join("cache");
        let original_library = open_library(original, &app_data, &cache).unwrap();
        let copied_library = open_library(copy, &app_data, &cache).unwrap();

        assert_eq!(original_library.summary.library_id, manifest.library_id);
        assert_eq!(
            original_library.summary.library_id,
            copied_library.summary.library_id
        );
        assert_ne!(
            original_library.summary.root_instance_hash,
            copied_library.summary.root_instance_hash
        );
        assert_ne!(
            original_library.database.path(),
            copied_library.database.path()
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn deleting_only_the_local_database_rebuilds_the_fixture_index() {
        let base = std::env::temp_dir().join(format!("basis-rebuild-{}", uuid::Uuid::new_v4()));
        let root = base.join("library");
        let app_data = base.join("app-data");
        let cache = base.join("cache");
        copy_directory(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("fixtures/library-a"),
            &root,
        );

        let first = open_library(root.clone(), &app_data, &cache).unwrap();
        let first_library_id = first.summary.library_id;
        let database_path = first.database.path().to_path_buf();
        scan_library(
            &first.root,
            first_library_id,
            &first.database,
            &first.artwork_cache_dir,
            |_| {},
        )
        .unwrap();
        assert_eq!(first.database.track_count().unwrap(), 7);
        drop(first);
        fs::remove_file(&database_path).unwrap();

        let rebuilt = open_library(root, &app_data, &cache).unwrap();
        assert_eq!(rebuilt.summary.library_id, first_library_id);
        assert_eq!(rebuilt.database.track_count().unwrap(), 0);
        scan_library(
            &rebuilt.root,
            rebuilt.summary.library_id,
            &rebuilt.database,
            &rebuilt.artwork_cache_dir,
            |_| {},
        )
        .unwrap();
        assert_eq!(rebuilt.database.track_count().unwrap(), 7);
        assert!(rebuilt.root.join(".musiclib/manifest.json").is_file());
        fs::remove_dir_all(base).unwrap();
    }

    fn copy_directory(source: &Path, destination: &Path) {
        fs::create_dir_all(destination).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let target = destination.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_directory(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}
