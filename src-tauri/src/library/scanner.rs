use std::{
    fs,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use ignore::WalkBuilder;
use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::{Accessor, ItemKey},
};
use uuid::Uuid;

use super::artwork::ArtworkBatch;
use crate::{
    domain::metadata::album_key,
    domain::track::{IndexedTrack, ScanProgress},
    index::db::IndexDatabase,
    portable::{manifest::existing_manifest, paths::normalize_from_absolute},
};

pub(crate) const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "aif", "aiff", "wv", "ape",
];
const MAX_EMBEDDED_ARTWORK_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncrementalIndexOutcome {
    Indexed,
    Removed,
    Unchanged,
    Failed,
}

#[cfg(test)]
pub fn scan_library<F>(
    root: &Path,
    library_id: Uuid,
    database: &IndexDatabase,
    artwork_cache_dir: &Path,
    publish: F,
) -> Result<ScanProgress, String>
where
    F: FnMut(&ScanProgress),
{
    scan_while(
        root,
        library_id,
        database,
        artwork_cache_dir,
        publish,
        || true,
    )
}

pub fn scan_while(
    root: &Path,
    library_id: Uuid,
    database: &IndexDatabase,
    artwork_cache_dir: &Path,
    publish: impl FnMut(&ScanProgress),
    current: impl Fn() -> bool,
) -> Result<ScanProgress, String> {
    scan_index(
        root,
        library_id,
        database,
        artwork_cache_dir,
        publish,
        current,
        false,
    )
}

pub fn scan_index(
    root: &Path,
    library_id: Uuid,
    database: &IndexDatabase,
    artwork_cache_dir: &Path,
    mut publish: impl FnMut(&ScanProgress),
    current: impl Fn() -> bool,
    rebuild: bool,
) -> Result<ScanProgress, String> {
    existing_manifest(root, Some(library_id))?;
    let mut artwork = ArtworkBatch::new(artwork_cache_dir);
    let catalog = crate::portable::overrides::Catalog::for_scan(root);
    database.refresh_fields(root)?;
    let marker = epoch_millis(SystemTime::now());
    let session = database.scan_session(marker)?;
    let mut progress = ScanProgress::default();
    publish(&progress);
    let mut last_update = Instant::now();
    let mut report = |progress: &ScanProgress| {
        if last_update.elapsed() >= Duration::from_millis(150) {
            publish(progress);
            last_update = Instant::now();
        }
    };

    let mut walker = WalkBuilder::new(root);
    walker
        .hidden(false)
        .follow_links(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .filter_entry(|entry| {
            entry.file_name() != ".musiclib"
                && entry.file_name() != crate::portable::backup::RECOVERY
        });

    let mut incomplete = false;
    for entry in walker.build() {
        if !current() {
            return Err("Scan superseded".to_owned());
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                progress.failed = progress.failed.saturating_add(1);
                incomplete = true;
                progress.current_path = Some(format!("Scanner entry error: {error}"));
                report(&progress);
                continue;
            }
        };
        if !entry
            .file_type()
            .is_some_and(|file_type| file_type.is_file())
        {
            continue;
        }
        if entry.path_is_symlink() || !is_supported_audio_path(entry.path()) {
            continue;
        }

        let rel_path = match normalize_from_absolute(root, entry.path()) {
            Ok(path) => path,
            Err(error) => {
                progress.failed = progress.failed.saturating_add(1);
                incomplete = true;
                progress.current_path = Some(error);
                report(&progress);
                continue;
            }
        };
        let metadata = match fs::metadata(entry.path()) {
            Ok(metadata) => metadata,
            Err(error) => {
                progress.failed = progress.failed.saturating_add(1);
                progress.current_path = Some(rel_path.clone());
                session.touch_unchanged(&rel_path)?;
                session.record_failure(
                    &rel_path,
                    0,
                    0,
                    &format!("Could not read file metadata: {error}"),
                )?;
                report(&progress);
                continue;
            }
        };
        let file_size = i64::try_from(metadata.len()).unwrap_or(i64::MAX);
        let mtime_ns = modified_ns(&metadata);
        progress.discovered = progress.discovered.saturating_add(1);
        progress.current_path = Some(rel_path.clone());

        if !rebuild
            && session.is_unchanged(&rel_path, file_size, mtime_ns, catalog.stamp(&rel_path))?
        {
            session.touch_unchanged(&rel_path)?;
            progress.skipped_unchanged = progress.skipped_unchanged.saturating_add(1);
        } else {
            match read_track(
                entry.path(),
                library_id,
                rel_path.clone(),
                file_size,
                mtime_ns,
                &mut artwork,
            ) {
                Ok(mut track) => {
                    if catalog
                        .apply(root, library_id, &mut track, &mut artwork)
                        .is_err()
                    {
                        progress.failed = progress.failed.saturating_add(1);
                        session.touch_unchanged(&rel_path)?;
                        continue;
                    }
                    progress.current_title = track.title.clone();
                    session.upsert_track(&track)?;
                    progress.indexed = progress.indexed.saturating_add(1);
                }
                Err(error) => {
                    progress.current_title = None;
                    session.record_failure(&rel_path, file_size, mtime_ns, &error)?;
                    progress.failed = progress.failed.saturating_add(1);
                }
            }
        }
        if progress.discovered > 0 && progress.discovered % 32 == 0 {
            session.flush_batch()?;
        }
        report(&progress);
    }

    if !current() {
        return Err("Scan superseded".to_owned());
    }
    if incomplete || !root.is_dir() {
        return Err("Could not read the entire music folder. Check access and retry.".into());
    }
    // An unmounted Linux drive can leave an accessible but empty directory.
    existing_manifest(root, Some(library_id))?;
    let removed = session.finish()?;
    if rebuild {
        database
            .connect()?
            .execute_batch("INSERT INTO tracks_fts(tracks_fts) VALUES ('rebuild');")
            .map_err(|e| e.to_string())?;
    }
    if rebuild
        || removed
        || progress.indexed > 0
        || database.album_identity_projection_is_stale()?
    {
        database.reproject_album_identities(library_id)?;
    }
    progress.complete = true;
    progress.current_path = None;
    progress.current_title = None;
    publish(&progress);
    Ok(progress)
}

pub(crate) fn read_track(
    path: &Path,
    library_id: Uuid,
    rel_path: String,
    file_size: i64,
    mtime_ns: i64,
    artwork: &mut ArtworkBatch<'_>,
) -> Result<IndexedTrack, String> {
    let tagged_file = lofty::read_from_path(path)
        .map_err(|error| format!("Could not parse metadata: {error}"))?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());
    let properties = tagged_file.properties();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let fallback_artist = tag
        .and_then(|tag| tag.artist())
        .map(|value| value.into_owned());
    let mut artists = tag
        .map(|tag| {
            tag.get_strings(ItemKey::TrackArtists)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if artists.is_empty() {
        artists.extend(fallback_artist.iter().cloned());
    }
    let mut genres = tag
        .map(|tag| {
            tag.get_strings(ItemKey::Genre)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if genres.is_empty() {
        genres.extend(
            tag.and_then(|tag| tag.genre())
                .map(|value| value.into_owned()),
        );
    }
    let date_year = tag
        .and_then(|tag| tag.date())
        .map(|date| i64::from(date.year));
    let album_artist = tag
        .and_then(|tag| tag.get_string(ItemKey::AlbumArtist))
        .map(str::to_owned);
    let album = tag
        .and_then(|tag| tag.album())
        .map(|value| value.into_owned());
    let artist = artists.first().cloned().or(fallback_artist);
    let compilation = tag
        .and_then(|tag| tag.get_string(ItemKey::FlagCompilation))
        .is_some_and(is_true_tag_value);
    let album_key = album_key(
        library_id,
        &rel_path,
        album_artist.as_deref(),
        artist.as_deref(),
        album.as_deref(),
        date_year,
        compilation,
    );
    let artwork_key = cache_artwork(tag, &rel_path, file_size, mtime_ns, artwork);

    Ok(IndexedTrack {
        rating: None,
        labels: None,
        original_credit: None,
        edit_stamp: None,
        id: Uuid::new_v5(&library_id, rel_path.as_bytes()),
        album_key,
        rel_path,
        title: tag
            .and_then(|tag| tag.title())
            .map(|value| value.into_owned()),
        artist,
        artists,
        album_artist,
        album,
        year: date_year,
        track_no: tag.and_then(|tag| tag.track()).map(i64::from),
        disc_no: tag.and_then(|tag| tag.disk()).map(i64::from),
        genres,
        composer: tag
            .and_then(|tag| tag.get_string(ItemKey::Composer))
            .map(str::to_owned),
        duration_ms: i64::try_from(properties.duration().as_millis()).ok(),
        codec: if extension.is_empty() {
            None
        } else {
            Some(extension.clone())
        },
        container: if extension.is_empty() {
            None
        } else {
            Some(extension)
        },
        sample_rate: properties.sample_rate().map(i64::from),
        bit_depth: properties.bit_depth().map(i64::from),
        channels: properties.channels().map(i64::from),
        bitrate: properties.audio_bitrate().map(i64::from),
        file_size,
        mtime_ns,
        artwork_key,
        compilation,
    })
}

fn is_true_tag_value(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

fn cache_artwork(
    tag: Option<&lofty::tag::Tag>,
    relative_path: &str,
    file_size: i64,
    mtime_ns: i64,
    artwork: &mut ArtworkBatch<'_>,
) -> Option<String> {
    let picture = tag.and_then(|tag| tag.pictures().first())?;
    let bytes = picture.data();
    if bytes.is_empty() || bytes.len() > MAX_EMBEDDED_ARTWORK_BYTES {
        return None;
    }
    artwork
        .cache(bytes, relative_path, file_size, mtime_ns)
        .ok()
}

pub(crate) fn recover_thumbnail(
    root: &Path,
    db: &IndexDatabase,
    dir: &Path,
    key: &str,
    dimension: u32,
) -> Result<Option<Vec<u8>>, String> {
    use super::artwork::read_cached_thumbnail;
    use rusqlite::OptionalExtension;
    if let Some(data) = read_cached_thumbnail(dir, key, dimension)? {
        return Ok(Some(data));
    }
    // Bound concurrent image decodes when an entire viewport has been evicted.
    static DECODER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = DECODER.lock().map_err(|_| "Artwork unavailable")?;
    if let Some(data) = read_cached_thumbnail(dir, key, dimension)? {
        return Ok(Some(data));
    }
    let source = db
        .connect()?
        .query_row(
            "SELECT rel_path FROM tracks WHERE artwork_key=?1 LIMIT 1",
            [key],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(relative) = source else {
        return Ok(None);
    };
    let Ok(path) = crate::portable::paths::resolve_inside_root(root, &relative) else {
        return Ok(None);
    };
    if !path.is_file() || !is_supported_audio_path(&path) {
        return Ok(None);
    }
    let metadata = path.metadata().map_err(|e| e.to_string())?;
    let catalog = crate::portable::overrides::Catalog::for_scan(root);
    if let Some(cover) = catalog.cover(&relative) {
        let data = crate::portable::overrides::cover_bytes(root, cover)?;
        let rebuilt = ArtworkBatch::new(dir).cache(
            &data,
            &relative,
            metadata.len() as i64,
            modified_ns(&metadata),
        )?;
        if rebuilt == key {
            return read_cached_thumbnail(dir, key, dimension);
        }
        return Ok(None);
    }
    let Ok(tagged) = lofty::read_from_path(&path) else {
        return Ok(None);
    };
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let rebuilt = cache_artwork(
        tag,
        &relative,
        metadata.len() as i64,
        modified_ns(&metadata),
        &mut ArtworkBatch::new(dir),
    );
    if rebuilt.as_deref() != Some(key) {
        return Ok(None);
    }
    read_cached_thumbnail(dir, key, dimension)
}

pub(crate) fn is_supported_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

pub fn reindex_audio_path(
    root: &Path,
    library_id: Uuid,
    database: &IndexDatabase,
    artwork: &mut ArtworkBatch<'_>,
    path: &Path,
) -> Result<IncrementalIndexOutcome, String> {
    let rel_path = normalize_from_absolute(root, path)?;
    let catalog = crate::portable::overrides::Catalog::for_scan(root);
    let session = database.scan_session(epoch_millis(SystemTime::now()))?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() && !metadata.file_type().is_symlink() => {
            metadata
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("Could not inspect the changed track: {error}"));
        }
        Ok(_) | Err(_) => {
            existing_manifest(root, Some(library_id))?;
            session.remove_path(&rel_path)?;
            session.commit()?;
            return Ok(IncrementalIndexOutcome::Removed);
        }
    };
    let file_size = i64::try_from(metadata.len()).unwrap_or(i64::MAX);
    let mtime_ns = modified_ns(&metadata);
    if session.is_unchanged(&rel_path, file_size, mtime_ns, catalog.stamp(&rel_path))? {
        session.commit()?;
        return Ok(IncrementalIndexOutcome::Unchanged);
    }
    match read_track(
        path,
        library_id,
        rel_path.clone(),
        file_size,
        mtime_ns,
        artwork,
    ) {
        Ok(mut track) => {
            catalog.apply(root, library_id, &mut track, artwork)?;
            session.upsert_track(&track)?;
            session.commit()?;
            Ok(IncrementalIndexOutcome::Indexed)
        }
        Err(error) => {
            existing_manifest(root, Some(library_id))?;
            session.remove_path(&rel_path)?;
            session.record_failure(&rel_path, file_size, mtime_ns, &error)?;
            session.commit()?;
            Ok(IncrementalIndexOutcome::Failed)
        }
    }
}

pub fn remove_indexed_path_prefix(
    root: &Path,
    library_id: Uuid,
    database: &IndexDatabase,
    path: &Path,
) -> Result<bool, String> {
    let rel_path = normalize_from_absolute(root, path)?;
    existing_manifest(root, Some(library_id))?;
    if path.try_exists().map_err(|error| error.to_string())? {
        return Ok(false);
    }
    let session = database.scan_session(epoch_millis(SystemTime::now()))?;
    let removed = session.remove_path_prefix(&rel_path)?;
    session.commit()?;
    Ok(removed)
}

pub fn reindex_audio_tree(
    root: &Path,
    library_id: Uuid,
    database: &IndexDatabase,
    artwork: &mut ArtworkBatch<'_>,
    path: &Path,
) -> Result<bool, String> {
    existing_manifest(root, Some(library_id))?;
    let relative = normalize_from_absolute(root, path)?;
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("Could not read the changed folder.".into());
    }
    // Writing a sidecar can also notify us about the album directory.
    // Reconcile its contents without treating the directory event as new audio.
    let mut changed = false;
    let mut seen = Vec::new();
    let mut walker = WalkBuilder::new(path);
    walker
        .hidden(false)
        .follow_links(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .filter_entry(|entry| {
            entry.file_name() != ".musiclib"
                && entry.file_name() != crate::portable::backup::RECOVERY
        });
    for entry in walker.build() {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.path_is_symlink()
            || !entry
                .file_type()
                .is_some_and(|file_type| file_type.is_file())
            || !is_supported_audio_path(entry.path())
        {
            continue;
        }
        let outcome = reindex_audio_path(root, library_id, database, artwork, entry.path())?;
        changed |= outcome != IncrementalIndexOutcome::Unchanged;
        seen.push(normalize_from_absolute(root, entry.path())?);
    }
    let session = database.scan_session(epoch_millis(SystemTime::now()))?;
    for path in seen {
        session.touch_unchanged(&path)?;
    }
    existing_manifest(root, Some(library_id))?;
    let removed = session.remove_path_prefix(&relative)?;
    session.commit()?;
    Ok(changed || removed)
}

pub(crate) fn modified_ns(metadata: &fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .map(epoch_nanos)
        .unwrap_or_default()
}

fn epoch_nanos(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_nanos()).ok())
        .unwrap_or(i64::MAX)
}

fn epoch_millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use lofty::{
        config::WriteOptions,
        tag::{ItemKey, Tag, TagExt, TagType},
    };
    use uuid::Uuid;

    use crate::{index::db::IndexDatabase, portable::manifest::ensure_layout};

    use super::{
        reindex_audio_path, reindex_audio_tree, scan_library, ArtworkBatch, IncrementalIndexOutcome,
    };

    #[test]
    fn scanner_isolates_invalid_files_and_skips_musiclib_and_symlinks() {
        let root = temporary_root("scanner");
        let id = ensure_layout(&root).unwrap().library_id;
        fs::write(root.join("broken.mp3"), b"not an mp3").unwrap();
        fs::write(root.join(".musiclib/ignored.flac"), b"not audio").unwrap();
        fs::write(root.join("ignored.txt"), b"not audio").unwrap();
        let target = root.join("linked.mp3");
        create_file_symlink(&root.join("broken.mp3"), &target);

        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let progress =
            scan_library(&root, id, &database, &root.join("artwork-cache"), |_| {}).unwrap();

        assert_eq!(progress.discovered, 1);
        assert_eq!(progress.failed, 1);
        assert_eq!(database.track_count().unwrap(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "isolated filesystem and SQLite performance probe"]
    fn measure_scan() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("music");
        fs::create_dir(&root).unwrap();
        write_tagged_wav(&root.join("0.wav"));
        for i in 1..500 {
            fs::copy(root.join("0.wav"), root.join(format!("{i}.wav"))).unwrap();
        }
        let db = IndexDatabase::open(temp.path().join("index.sqlite3")).unwrap();
        let id = ensure_layout(&root).unwrap().library_id;
        for i in 0..3 {
            let mut events = 0;
            let start = std::time::Instant::now();
            let p =
                scan_library(&root, id, &db, &temp.path().join("art"), |_| events += 1).unwrap();
            println!(
                "scan 500 WAV pass {i}: {:?}, {events} progress events",
                start.elapsed()
            );
            assert_eq!(p.indexed + p.skipped_unchanged, 500);
        }
    }

    #[test]
    fn rebuild_rereads_tags_and_failed_walk_keeps_the_previous_index() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("music");
        fs::create_dir(&root).unwrap();
        write_tagged_wav(&root.join("test.wav"));
        let art = d.path().join("cache");
        let db = IndexDatabase::open(d.path().join("test.db")).unwrap();
        let id = ensure_layout(&root).unwrap().library_id;
        scan_library(&root, id, &db, &art, |_| {}).unwrap();
        let rebuilt = super::scan_index(&root, id, &db, &art, |_| {}, || true, true).unwrap();
        assert_eq!(rebuilt.indexed, 1);
        assert!(scan_library(&d.path().join("missing"), id, &db, &art, |_| {}).is_err());
        assert_eq!(db.track_count().unwrap(), 1);
    }

    #[test]
    fn missing_or_replaced_drive_cannot_prune_the_catalog() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("drive");
        let album = root.join("album");
        let track = album.join("test.wav");
        let cache = d.path().join("cache");
        fs::create_dir_all(&album).unwrap();
        write_tagged_wav(&track);
        let db = IndexDatabase::open(d.path().join("test.db")).unwrap();
        let id = ensure_layout(&root).unwrap().library_id;
        scan_library(&root, id, &db, &cache, |_| {}).unwrap();
        let detached = d.path().join("offline");
        let result = scan_library(&root, id, &db, &cache, |progress| {
            if progress.discovered == 0 && !detached.exists() {
                fs::rename(&root, &detached).unwrap();
                fs::create_dir(&root).unwrap();
            }
        });
        assert!(result.is_err());
        assert!(!root.join(".musiclib").exists());
        assert_ne!(ensure_layout(&root).unwrap().library_id, id);
        assert!(scan_library(&root, id, &db, &cache, |_| {}).is_err());
        let mut batch = ArtworkBatch::new(&cache);
        assert!(reindex_audio_path(&root, id, &db, &mut batch, &track).is_err());
        assert!(super::remove_indexed_path_prefix(&root, id, &db, &album).is_err());
        assert_eq!(db.track_count().unwrap(), 1);
        fs::rename(&root, d.path().join("other")).unwrap();
        fs::rename(detached, &root).unwrap();
        assert_eq!(
            scan_library(&root, id, &db, &cache, |_| {})
                .unwrap()
                .skipped_unchanged,
            1
        );
    }

    #[test]
    fn interrupted_batches_are_reprojected_without_removing_unvisited_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("music");
        let art = temp.path().join("art");
        fs::create_dir(&root).unwrap();
        let id = ensure_layout(&root).unwrap().library_id;
        let (db, _) =
            IndexDatabase::open_for_library(temp.path().join("index.sqlite3"), id).unwrap();
        for i in 0..42 {
            write_tagged_wav(&root.join(format!("{i}.wav")));
        }
        let visits = std::cell::Cell::new(0);
        assert!(super::scan_while(
            &root,
            id,
            &db,
            &art,
            |_| {},
            || {
                visits.set(visits.get() + 1);
                visits.get() <= 36
            }
        )
        .is_err());
        assert_eq!(db.track_count().unwrap(), 32);
        assert!(db.album_identity_projection_is_stale().unwrap());
        let p = scan_library(&root, id, &db, &art, |_| {}).unwrap();
        assert_eq!(p.skipped_unchanged, 32);
        assert_eq!(db.track_count().unwrap(), 42);
        assert!(!db.album_identity_projection_is_stale().unwrap());
        assert!(super::scan_while(&root, id, &db, &art, |_| {}, || false).is_err());
        assert_eq!(db.track_count().unwrap(), 42);
    }

    #[test]
    fn unchanged_files_are_not_reparsed_on_the_next_scan() {
        let root = temporary_root("incremental");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("broken.mp3"), b"not an mp3").unwrap();
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let library_id = ensure_layout(&root).unwrap().library_id;

        let cache = root.join("artwork-cache");
        let first = scan_library(&root, library_id, &database, &cache, |_| {}).unwrap();
        let second = scan_library(&root, library_id, &database, &cache, |_| {}).unwrap();

        assert_eq!(first.failed, 1);
        assert_eq!(second.failed, 0);
        assert_eq!(second.skipped_unchanged, 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn metadata_indexing_is_deterministic_without_a_network_provider() {
        let root = temporary_root("offline-metadata");
        let path = root.join("Caf\u{e9}.wav");
        write_tagged_wav(&path);
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();

        let progress = scan_library(
            &root,
            ensure_layout(&root).unwrap().library_id,
            &database,
            &root.join("artwork-cache"),
            |_| {},
        )
        .unwrap();

        assert_eq!(
            progress.indexed,
            1,
            "{progress:?}; {:?}",
            database.scan_failure_message("Caf\u{e9}.wav").unwrap()
        );
        assert_eq!(database.track_count().unwrap(), 1);
        assert_eq!(
            database.track_title("Caf\u{e9}.wav").unwrap(),
            Some("Offline Title".to_owned())
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tracks_with_shared_embedded_art_keep_distinct_readable_covers_after_rescan() {
        use crate::library::artwork::read_cached_thumbnail;
        use lofty::picture::{Picture, PictureType};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("music");
        fs::create_dir(&root).unwrap();
        let cache = temp.path().join("art");
        let index = temp.path().join("index.sqlite3");
        let id = ensure_layout(&root).unwrap().library_id;
        let first = root.join("a.flac");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../fixtures/library-a/Odd Structure/two.flac"),
            &first,
        )
        .unwrap();
        let mut tag = Tag::new(TagType::VorbisComments);
        tag.insert_text(ItemKey::AlbumTitle, "Gallery".to_owned());
        tag.insert_text(ItemKey::TrackArtist, "Artist".to_owned());
        let mut cover = Picture::from_reader(&mut std::io::Cursor::new(include_bytes!(
            "../../icons/128x128.png"
        )))
        .unwrap();
        cover.set_pic_type(PictureType::CoverFront);
        tag.push_picture(cover);
        tag.save_to_path(&first, WriteOptions::default()).unwrap();
        fs::copy(&first, root.join("b.flac")).unwrap();

        let (db, _) = IndexDatabase::open_for_library(index.clone(), id).unwrap();
        let initial = scan_library(&root, id, &db, &cache, |_| {}).unwrap();
        assert_eq!(initial.indexed, 2);
        let (db, count) = IndexDatabase::open_for_library(index, id).unwrap();
        assert_eq!(count, 2);
        let warm = scan_library(&root, id, &db, &cache, |_| {}).unwrap();
        assert_eq!(warm.skipped_unchanged, 2);
        let track = db
            .tracks_by_paths(&["a.flac".to_owned()])
            .unwrap()
            .pop()
            .unwrap()
            .unwrap();
        let key = db
            .track_destinations(track.id, id)
            .unwrap()
            .album_key
            .unwrap();
        let detail = db.album_detail(key).unwrap().unwrap();
        assert_eq!(detail.tracks.len(), 2);
        let keys = detail
            .tracks
            .iter()
            .map(|t| t.artwork_key.as_deref().unwrap())
            .collect::<Vec<_>>();
        assert_ne!(keys[0], keys[1]);
        assert!(keys.contains(&detail.album.artwork_key.as_deref().unwrap()));
        for size in [64, 128, 256, 512] {
            let read = |key| read_cached_thumbnail(&cache, key, size).unwrap().unwrap();
            let bytes = read(keys[0]);
            assert_eq!(bytes, read(keys[1]));
            let image =
                image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP).unwrap();
            assert_eq!((image.width(), image.height()), (size, size));
            if size == 128 {
                fs::remove_file(crate::library::artwork::thumbnail_path(
                    &cache, keys[0], size,
                ))
                .unwrap();
                assert_eq!(
                    super::recover_thumbnail(&root, &db, &cache, keys[0], size)
                        .unwrap()
                        .unwrap(),
                    bytes
                );
            }
        }
    }

    #[test]
    fn generated_target_codec_fixtures_index_without_network() {
        let root = temporary_root("fixture-library");
        copy_directory(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("fixtures/library-a"),
            &root,
        );
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let progress = scan_library(
            &root,
            ensure_layout(&root).unwrap().library_id,
            &database,
            &root.join("artwork-cache"),
            |_| {},
        )
        .unwrap();

        assert_eq!(progress.discovered, 8);
        assert_eq!(progress.indexed, 7, "{progress:?}");
        assert_eq!(progress.failed, 1, "{progress:?}");
        assert_eq!(
            database.track_title("Loose/one.mp3").unwrap(),
            Some("One".to_owned())
        );
        assert_eq!(
            database.track_title("Compilation/three.m4a").unwrap(),
            Some("Three".to_owned())
        );
        assert_eq!(
            database.track_title("Codecs/five-alac.m4a").unwrap(),
            Some("Synthetic ALAC".to_owned())
        );
        assert_eq!(
            database.track_title("Codecs/six-vorbis.ogg").unwrap(),
            Some("Synthetic Vorbis".to_owned())
        );
        assert_eq!(
            database.track_title("Codecs/seven-opus.opus").unwrap(),
            Some("Synthetic Opus".to_owned())
        );
        let rescan = scan_library(
            &root,
            ensure_layout(&root).unwrap().library_id,
            &database,
            &root.join("artwork-cache"),
            |_| {},
        )
        .unwrap();
        assert_eq!(rescan.skipped_unchanged, 8, "{rescan:?}");
        assert_eq!(rescan.indexed, 0, "{rescan:?}");
        assert_eq!(rescan.failed, 0, "{rescan:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn incremental_index_adds_changes_and_removes_one_audio_path() {
        let root = temporary_root("watch-incremental");
        let path = root.join("live.wav");
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let library_id = ensure_layout(&root).unwrap().library_id;
        let cache = root.join("artwork-cache");
        let mut batch = ArtworkBatch::new(&cache);

        write_tagged_wav(&path);
        assert_eq!(
            reindex_audio_path(&root, library_id, &database, &mut batch, &path).unwrap(),
            IncrementalIndexOutcome::Indexed
        );
        assert_eq!(database.track_count().unwrap(), 1);
        assert_eq!(
            reindex_audio_path(&root, library_id, &database, &mut batch, &path).unwrap(),
            IncrementalIndexOutcome::Unchanged
        );

        let mut tag = Tag::new(TagType::RiffInfo);
        assert!(tag.insert_text(ItemKey::TrackTitle, "Changed Live Title".to_owned()));
        assert!(tag.insert_text(ItemKey::TrackArtist, "Offline Artist".to_owned()));
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        assert_eq!(
            reindex_audio_path(&root, library_id, &database, &mut batch, &path).unwrap(),
            IncrementalIndexOutcome::Indexed
        );
        assert_eq!(
            database.track_title("live.wav").unwrap(),
            Some("Changed Live Title".to_owned())
        );

        fs::remove_file(&path).unwrap();
        assert_eq!(
            reindex_audio_path(&root, library_id, &database, &mut batch, &path).unwrap(),
            IncrementalIndexOutcome::Removed
        );
        assert_eq!(database.track_count().unwrap(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lyric_sidecar_keeps_recent_album_order_until_new_audio_arrives() {
        use crate::domain::query::{built_in_views, EntityKind, QueryItems, QueryRequest};

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("music");
        let album = root.join("Older");
        fs::create_dir_all(&album).unwrap();
        let id = ensure_layout(&root).unwrap().library_id;
        let db = IndexDatabase::open(temp.path().join("index.sqlite3")).unwrap();
        let cache = temp.path().join("artwork");
        let add = |file: &str, title: &str| {
            let path = root.join(file);
            write_tagged_wav(&path);
            let mut tag = Tag::new(TagType::RiffInfo);
            assert!(tag.insert_text(ItemKey::AlbumTitle, title.to_owned()));
            assert!(tag.insert_text(ItemKey::TrackArtist, "Artist".into()));
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
        };
        add("Older/one.wav", "Older");
        add("two.wav", "Newer");
        scan_library(&root, id, &db, &cache, |_| {}).unwrap();
        db.connect()
            .unwrap()
            .execute(
                "UPDATE tracks SET added_at = CASE WHEN album='Older' THEN 1 ELSE 2 END",
                [],
            )
            .unwrap();
        let recent = || {
            let view = built_in_views()
                .into_iter()
                .find(|view| view.id == "builtin:recently-added")
                .unwrap();
            let page = db
                .execute_query(
                    id,
                    QueryRequest {
                        entity: EntityKind::Album,
                        query: view.query,
                        sort: view.sort,
                        page: 0,
                        page_size: 6,
                    },
                )
                .unwrap();
            let QueryItems::Albums(items) = page.items else {
                panic!("expected albums")
            };
            items.into_iter().map(|item| item.title).collect::<Vec<_>>()
        };
        let refresh =
            || reindex_audio_tree(&root, id, &db, &mut ArtworkBatch::new(&cache), &album).unwrap();
        assert_eq!(recent(), ["Newer", "Older"]);
        let lyrics = album.join("one.lrc");
        fs::write(&lyrics, "[00:01.00]Test").unwrap();
        assert!(!refresh());
        fs::write(&lyrics, "[00:02.00]Test").unwrap();
        assert!(!refresh());
        assert_eq!(recent(), ["Newer", "Older"]);
        add("Older/three.wav", "Older");
        assert!(refresh());
        assert_eq!(recent(), ["Older", "Newer"]);
        fs::remove_file(album.join("three.wav")).unwrap();
        assert!(refresh());
        assert_eq!(recent(), ["Newer", "Older"]);
    }

    #[test]
    fn incremental_directory_replacement_rebuilds_only_that_subtree() {
        let root = temporary_root("watch-directory");
        let album = root.join("Incoming Album");
        fs::create_dir_all(&album).unwrap();
        write_tagged_wav(&album.join("track.wav"));
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();

        reindex_audio_tree(
            &root,
            ensure_layout(&root).unwrap().library_id,
            &database,
            &mut ArtworkBatch::new(&root.join("artwork-cache")),
            &album,
        )
        .unwrap();

        assert_eq!(database.track_count().unwrap(), 1);
        assert_eq!(
            database.track_title("Incoming Album/track.wav").unwrap(),
            Some("Offline Title".to_owned())
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn temporary_root(label: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("basis-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn portable_edits_survive_rebuild_and_undo_without_touching_audio() {
        use crate::{
            library::service::open_library,
            portable::overrides::{stage_cover, Catalog, EditedTrack},
        };
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("media");
        fs::create_dir(&root).unwrap();
        let paths = ["a.wav".to_string(), "b.wav".to_string()];
        for path in &paths {
            write_tagged_wav(&root.join(path));
        }
        let bytes = fs::read(root.join("a.wav")).unwrap();
        let open = |name: &str| {
            let lib =
                open_library(root.clone(), &d.path().join(name), &d.path().join("cache")).unwrap();
            scan_library(
                &lib.root,
                lib.summary.library_id,
                &lib.database,
                &lib.artwork_cache_dir,
                |_| {},
            )
            .unwrap();
            lib
        };
        let lib = open("data");
        let tracks: Vec<_> = lib
            .database
            .tracks_by_paths(&paths)
            .unwrap()
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(tracks.len(), 2);
        let id = lib.summary.library_id;
        let cover = stage_cover(id, include_bytes!("../../icons/128x128.png")).unwrap();
        let edits = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| EditedTrack {
                id: t.id,
                changes: [
                    ("title".into(), format!("New {i}")),
                    ("cover".into(), cover.digest.clone()),
                    ("track".into(), (i + 1).to_string()),
                    ("guests".into(), "A; B".into()),
                    ("album".into(), "Together".into()),
                ]
                .into_iter()
                .collect(),
            })
            .collect::<Vec<_>>();
        let mut catalog = Catalog::load(&root).unwrap();
        catalog
            .save(&lib, &tracks, edits.clone(), None, false)
            .unwrap();
        assert!(catalog
            .save(&lib, &tracks, edits.clone(), None, false)
            .is_err());
        let rebuilt = open("rebuilt");
        let ids = tracks.iter().map(|t| t.id).collect::<Vec<_>>();
        let after = rebuilt.database.tracks_by_ids(&ids).unwrap();
        assert_eq!(after[0].title.as_deref(), Some("New 0"));
        assert_eq!(after[0].recording_credit(), tracks[0].recording_credit());
        assert!(after[1].artwork_key.is_some());
        let mut catalog = Catalog::load(&root).unwrap();
        let sheet = catalog.sheet(&root, &after).unwrap();
        assert_eq!(sheet.tracks[0].original["title"], "Offline Title");
        assert!(sheet.can_undo);
        catalog
            .save(&rebuilt, &after, edits, sheet.revision, true)
            .unwrap();
        assert_eq!(
            rebuilt.database.tracks_by_ids(&ids).unwrap()[1].title,
            tracks[1].title
        );
        let file = root.join(".musiclib/overrides/tracks/catalog.json");
        fs::write(&file, br#"{"schema":99}"#).unwrap();
        assert!(Catalog::load(&root).is_err());
        assert_eq!(open("fresh").database.track_count().unwrap(), 2);
        assert_eq!(fs::read(&file).unwrap(), br#"{"schema":99}"#);
        for path in paths {
            assert_eq!(fs::read(root.join(path)).unwrap(), bytes);
        }
    }

    #[test]
    fn artist_profile_survives_backup_rebuild_and_undo() {
        use crate::{
            domain::metadata::artist_key,
            library::service::open_library,
            portable::{
                backup,
                overrides::stage_cover,
                profile::{self, ArtistProfile, ProfileEdit},
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        fs::create_dir(&root).unwrap();
        write_tagged_wav(&root.join("test.wav"));
        let original = fs::read(root.join("test.wav")).unwrap();
        let open = |folder: &str| {
            let lib = open_library(
                root.clone(),
                &dir.path().join(folder),
                &dir.path().join("cache"),
            )
            .unwrap();
            scan_library(
                &root,
                lib.summary.library_id,
                &lib.database,
                &lib.artwork_cache_dir,
                |_| {},
            )
            .unwrap();
            lib
        };
        let lib = open("first");
        let artist = "Offline Artist";
        let key = artist_key(lib.summary.library_id, artist);
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(80, 64)
            .write_to(&mut png, image::ImageOutputFormat::Png)
            .unwrap();
        let cover = stage_cover(lib.summary.library_id, png.get_ref()).unwrap();
        let draft = ArtistProfile {
            bio: "Biography".into(),
            photo: Some(cover.digest),
            ..Default::default()
        };
        let saved = profile::save(
            &lib,
            artist,
            None,
            ProfileEdit::Replace {
                profile: draft.clone(),
            },
        )
        .unwrap();
        assert!(saved.image.is_some());
        assert!(profile::save(&lib, artist, None, ProfileEdit::Undo).is_err());
        let copy = backup::create(&root, lib.summary.library_id, dir.path()).unwrap();
        let (source, review) =
            backup::selected_backup(&root, lib.summary.library_id, &copy).unwrap();
        let file = root.join(format!(".musiclib/overrides/artists/{key}.json"));
        let mut future: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        future["schema"] = serde_json::json!(2);
        let bytes = serde_json::to_vec(&future).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(profile::save(&lib, artist, saved.revision, ProfileEdit::Undo).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert!(backup::create(&root, lib.summary.library_id, dir.path()).is_err());
        backup::restore_selected(&root, &source, &review).unwrap();
        let fresh = open("new");
        let after = profile::load(&fresh, key).unwrap();
        assert_eq!(after.current, draft);
        assert_eq!(after.image, saved.image);
        let empty = profile::save(&fresh, artist, after.revision, ProfileEdit::Undo).unwrap();
        assert_eq!(empty.current, ArtistProfile::default());
        assert_eq!(fs::read(root.join("test.wav")).unwrap(), original);
    }
    #[test]
    fn confirmed_move_with_duplicates_survives_reopen_and_disposable_index_rebuild() {
        use crate::{
            domain::{
                history::HistoryEvent,
                playlist::{Playlist, PlaylistDraft, StaticPlaylistItem, TrackHint},
            },
            library::service::open_library,
            lyrics::{
                notes::{notes_at, ListeningNotes},
                LyricsService,
            },
            portable::{
                events::{append_event, rebuild_projection},
                overrides::{Catalog, EditedTrack},
                playlists::{create_playlist, find_playlist},
                relink::{reconnect, review, TrackMatch},
            },
        };
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("music");
        fs::create_dir(&root).unwrap();
        write_tagged_wav(&root.join("old.wav"));
        let bytes = fs::read(root.join("old.wav")).unwrap();
        let open = |data: &str| {
            let lib =
                open_library(root.clone(), &d.path().join(data), &d.path().join("cache")).unwrap();
            scan_library(
                &lib.root,
                lib.summary.library_id,
                &lib.database,
                &lib.artwork_cache_dir,
                |_| {},
            )
            .unwrap();
            rebuild_projection(&lib.root, &lib.database).unwrap();
            lib
        };
        let lib = open("first");
        let track = lib
            .database
            .tracks_by_paths(&["old.wav".into()])
            .unwrap()
            .remove(0)
            .unwrap();
        let id = Uuid::new_v4();
        append_event(&root, id, HistoryEvent::played(&track, 60.).unwrap()).unwrap();
        append_event(&root, id, HistoryEvent::favorite(&track, true).unwrap()).unwrap();
        let log = root.join(format!(".musiclib/events/{id}.jsonl"));
        let original = fs::read(&log).unwrap();
        let entry = StaticPlaylistItem {
            path: "old.wav".into(),
            hint: TrackHint::from_track(&track),
            cue_ms: None,
            cue_end_ms: None,
        };
        let playlist = create_playlist(
            &root,
            PlaylistDraft::Static {
                name: "Repeats".into(),
                items: vec![entry.clone(), entry],
            },
        )
        .unwrap();
        let lyrics = LyricsService::new(d.path()).unwrap();
        lyrics.set_offset(&root, &track, 500).unwrap();
        let line = "[00:00.00]Test";
        notes_at(
            &root,
            &track,
            Some(ListeningNotes {
                edited: Some(line.into()),
                ..Default::default()
            }),
        )
        .unwrap();
        fs::write(root.join(".musiclib/lyrics/old.lrc"), line).unwrap();
        Catalog::load(&root)
            .unwrap()
            .save(
                &lib,
                std::slice::from_ref(&track),
                vec![EditedTrack {
                    id: track.id,
                    changes: [
                        ("rating".into(), "5".into()),
                        ("title".into(), "Personal title".into()),
                    ]
                    .into_iter()
                    .collect(),
                }],
                None,
                false,
            )
            .unwrap();
        use crate::portable::fields::{FieldDefinition, FieldKind, FieldValue, Fields};
        let mut fields = Fields::load(&root).unwrap();
        fields.definitions.insert(
            id,
            FieldDefinition {
                name: "Humor".into(),
                kind: FieldKind::List,
            },
        );
        let values =
            std::collections::BTreeMap::from([(id, FieldValue::List(vec!["Calmo".into()]))]);
        use crate::portable::credits::{self, CreditAction, TrackCredit};
        let participant = TrackCredit {
            name: "Test".into(),
            role: "producer".into(),
            detail: String::new(),
            artist_id: None,
        };
        credits::apply(
            &lib,
            track.id,
            "old.wav",
            None,
            CreditAction::Replace {
                items: vec![participant.clone()],
            },
        )
        .unwrap();
        fields.tracks.insert("old.wav".into(), values.clone());
        fields.save(&root).unwrap();
        fs::write(root.join(".musiclib/.basis-abandoned.tmp"), b"torn").unwrap();
        // Simulate the user's external move in a private test library.
        fs::create_dir(root.join("new")).unwrap();
        fs::rename(root.join("old.wav"), root.join("new/song.wav")).unwrap();
        fs::copy(root.join("new/song.wav"), root.join("other.wav")).unwrap();
        let fresh = open("fresh-before");
        assert_eq!(review(&fresh, None).unwrap().tracks[0].path, "old.wav");
        let lib = open("first");
        let page = review(&lib, None).unwrap();
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.tracks[0].path, "old.wav");
        assert_eq!(page.tracks[0].candidates.len(), 2);
        let pair = || TrackMatch {
            from: "old.wav".into(),
            to: "new/song.wav".into(),
        };
        assert!(reconnect(&lib, vec![pair(), pair()]).is_err());
        let saved = reconnect(&lib, vec![pair()]).unwrap();
        assert!(saved.join(".musiclib/lyrics/old.lrc").is_file());
        assert_eq!(
            fs::read(saved.join(".musiclib/.basis-abandoned.tmp")).unwrap(),
            b"torn"
        );
        assert!(!root.join(".musiclib/.basis-abandoned.tmp").exists());
        let fields = Fields::load(&root).unwrap();
        let new_track = lib
            .database
            .tracks_by_paths(&["new/song.wav".into()])
            .unwrap()
            .remove(0)
            .unwrap();
        let sheet = credits::read(&lib, new_track.id).unwrap();
        assert_eq!(sheet.items, [participant]);
        assert_eq!(sheet.undo, Some(Vec::new()));
        assert_eq!(fields.tracks.get("new/song.wav"), Some(&values));
        assert!(!fields.tracks.contains_key("old.wav"));
        assert_eq!(fs::read(&log).unwrap(), original);
        assert_eq!(fs::read(root.join("new/song.wav")).unwrap(), bytes);
        assert_eq!(
            fs::read_to_string(root.join(".musiclib/lyrics/new/song.lrc")).unwrap(),
            line
        );
        for data in ["first", "fresh"] {
            let restored = open(data);
            assert!(review(&restored, None).unwrap().tracks.is_empty());
            let t = restored
                .database
                .tracks_by_paths(&["new/song.wav".into()])
                .unwrap()
                .remove(0)
                .unwrap();
            assert_eq!(t.rating, Some(5));
            assert_eq!(t.title.as_deref(), Some("Personal title"));
            assert_eq!(t.play_count, 1);
            assert!(t.favorite);
            assert_eq!(
                lyrics
                    .resolve_visible(&restored.root, &t, false, u64::MAX)
                    .unwrap()
                    .offset_ms,
                500
            );
            assert_eq!(
                notes_at(&restored.root, &t, None)
                    .unwrap()
                    .notes
                    .edited
                    .as_deref(),
                Some(line)
            );
            let Playlist::Static { items, .. } = find_playlist(&root, playlist.id()).unwrap()
            else {
                panic!()
            };
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|item| item.path == "new/song.wav"));
        }
        // Reusing the old path later does not steal the confirmed history.
        write_tagged_wav(&root.join("old.wav"));
        let reused = open("first");
        let tracks = reused
            .database
            .tracks_by_paths(&["old.wav".into(), "new/song.wav".into()])
            .unwrap();
        let returned = tracks[0].as_ref().unwrap();
        assert!(!returned.favorite);
        assert_eq!(returned.play_count, 0);
        assert!(tracks[1].as_ref().unwrap().favorite);
        append_event(&root, id, HistoryEvent::played(returned, 70.).unwrap()).unwrap();
        let reopened = open("fresh-after");
        let tracks = reopened
            .database
            .tracks_by_paths(&["old.wav".into(), "new/song.wav".into()])
            .unwrap();
        assert!(tracks.into_iter().flatten().all(|t| t.play_count == 1));
    }

    fn write_tagged_wav(path: &Path) {
        let wav = [
            b'R', b'I', b'F', b'F', 38, 0, 0, 0, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ',
            16, 0, 0, 0, 1, 0, 1, 0, 68, 172, 0, 0, 136, 88, 1, 0, 2, 0, 16, 0, b'd', b'a', b't',
            b'a', 2, 0, 0, 0, 0, 0,
        ];
        fs::write(path, wav).unwrap();
        let mut tag = Tag::new(TagType::RiffInfo);
        assert!(tag.insert_text(ItemKey::TrackTitle, "Offline Title".to_owned()));
        assert!(tag.insert_text(ItemKey::TrackArtist, "Offline Artist".to_owned()));
        tag.save_to_path(path, WriteOptions::default()).unwrap();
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

    #[cfg(windows)]
    fn create_file_symlink(source: &Path, target: &Path) {
        let _ = std::os::windows::fs::symlink_file(source, target);
    }

    #[cfg(unix)]
    fn create_file_symlink(source: &Path, target: &Path) {
        std::os::unix::fs::symlink(source, target).unwrap();
    }
}
