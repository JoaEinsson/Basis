use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};

use uuid::Uuid;

use crate::{
    domain::history::{HistoryEvent, HistoryEventType, HistoryPayload},
    index::db::{HistoryProjection, IndexDatabase},
};

use super::manifest::MUSICLIB_DIRECTORY;

const MAX_EVENT_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_EVENT_LINE_BYTES: usize = 256 * 1024;
const MAX_EVENT_FILES: usize = 1_024;
const MAX_EVENTS: usize = 2_000_000;

// Keep every old segment immutable. UUID names remain readable by older Basis versions.
fn writable_segment(root: &Path, device: Uuid, limit: u64) -> Result<Uuid, String> {
    let directory = event_directory(root);
    for index in 0..MAX_EVENT_FILES {
        let id = if index == 0 {
            device
        } else {
            Uuid::new_v5(&device, format!("basis-history-{index}").as_bytes())
        };
        let path = directory.join(format!("{id}.jsonl"));
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if directory.try_exists().map_err(|e| e.to_string())?
                    && fs::read_dir(&directory)
                        .map_err(|e| e.to_string())?
                        .filter(|e| {
                            e.as_ref().map_or(true, |e| {
                                e.path().extension().is_some_and(|x| x == "jsonl")
                            })
                        })
                        .take(MAX_EVENT_FILES)
                        .count()
                        >= MAX_EVENT_FILES
                {
                    return Err("History log limit reached".into());
                }
                return Ok(id);
            }
            Err(e) => return Err(e.to_string()),
        };
        if !meta.is_file() {
            return Err("Invalid history log".into());
        }
        if meta.len() >= limit {
            continue;
        }
        if meta.len() == 0 {
            return Ok(id);
        }
        let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut byte = [0];
        f.seek(SeekFrom::End(-1))
            .and_then(|_| f.read_exact(&mut byte))
            .map_err(|e| e.to_string())?;
        if byte[0] == b'\n' {
            return Ok(id);
        }
    }
    Err("History log limit reached".into())
}

fn next_segment(root: &Path, device: Uuid) -> Result<Uuid, String> {
    writable_segment(
        root,
        device,
        MAX_EVENT_FILE_BYTES - MAX_EVENT_LINE_BYTES as u64,
    )
}

pub fn append_event(
    root: &Path,
    device_id: Uuid,
    event: HistoryEvent,
) -> Result<HistoryEvent, String> {
    append_to(root, next_segment(root, device_id)?, event)
}

fn append_to(
    root: &Path,
    device_id: Uuid,
    mut event: HistoryEvent,
) -> Result<HistoryEvent, String> {
    let _write = super::backup::writer()?;
    event.normalize_and_validate()?;
    let directory = event_directory(root);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
    let path = directory.join(format!("{device_id}.jsonl"));
    let mut serialized = serde_json::to_vec(&event)
        .map_err(|error| format!("Could not serialize portable history event: {error}"))?;
    if serialized.len() > MAX_EVENT_LINE_BYTES {
        return Err("Portable history event exceeds the safety limit".to_owned());
    }
    serialized.push(b'\n');
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("Could not open {} for append: {error}", path.display()))?;
    file.write_all(&serialized)
        .map_err(|error| format!("Could not append portable history: {error}"))?;
    file.sync_data()
        .map_err(|error| format!("Could not sync portable history: {error}"))?;
    Ok(event)
}

pub(super) fn visit_events(
    root: &Path,
    mut visit: impl FnMut(HistoryEvent, time::OffsetDateTime) -> Result<(), String>,
) -> Result<(usize, Vec<String>), String> {
    let directory = event_directory(root);
    if !directory.try_exists().map_err(|e| e.to_string())? {
        return Ok((0, Vec::new()));
    }
    let mut paths = fs::read_dir(&directory)
        .map_err(|error| format!("Could not read {}: {error}", directory.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Could not enumerate history: {e}"))?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .collect::<Vec<_>>();
    paths.sort();
    if paths.len() > MAX_EVENT_FILES {
        return Err(format!(
            "Portable history contains more than {MAX_EVENT_FILES} device logs"
        ));
    }

    let mut count = 0;
    let mut warnings = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("<invalid filename>");
        let relative = format!(".musiclib/events/{name}");
        let valid_filename = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| Uuid::parse_str(stem).ok())
            .is_some();
        if !valid_filename {
            warnings.push(format!("Skipped {relative}: filename is not a device UUID"));
            continue;
        }
        let metadata = fs::symlink_metadata(&path).map_err(|e| format!("{relative}: {e}"))?;
        if !metadata.is_file() {
            warnings.push(format!("Skipped {relative}: invalid file"));
            continue;
        }
        // Recover pre-rotation logs without allocating an entire file or unbounded line.
        if metadata.len() > 2 * MAX_EVENT_FILE_BYTES {
            return Err(format!("{relative} exceeds the recovery limit"));
        }
        let file = fs::File::open(&path).map_err(|e| format!("{relative}: {e}"))?;
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        let mut line_number = 0;
        loop {
            line.clear();
            let n = reader
                .by_ref()
                .take(MAX_EVENT_LINE_BYTES as u64 + 1)
                .read_until(b'\n', &mut line)
                .map_err(|e| format!("{relative}: {e}"))?;
            if n == 0 {
                break;
            }
            line_number += 1;
            if line.last() == Some(&b'\n') {
                line.pop();
            } else if line.len() > MAX_EVENT_LINE_BYTES {
                while !reader.fill_buf().map_err(|e| e.to_string())?.is_empty() {
                    let bytes = reader.fill_buf().map_err(|e| e.to_string())?;
                    let end = bytes.iter().position(|&b| b == b'\n');
                    let size = end.map_or(bytes.len(), |p| p + 1);
                    reader.consume(size);
                    if end.is_some() {
                        break;
                    }
                }
            }
            if warnings.len() >= 1024 {
                return Err("Too many invalid history entries".into());
            }
            if count >= MAX_EVENTS {
                return Err(format!(
                    "Portable history contains more than {MAX_EVENTS} events"
                ));
            }
            if line.is_empty() {
                continue;
            }
            if line.len() > MAX_EVENT_LINE_BYTES {
                warnings.push(format!(
                    "Skipped {relative}:{line_number}: line exceeds the safety limit"
                ));
                continue;
            }
            let parsed = serde_json::from_slice::<HistoryEvent>(&line)
                .map_err(|error| error.to_string())
                .and_then(|mut event| {
                    event
                        .normalize_and_validate()
                        .map(|ts| (event, ts))
                        .map_err(|error| error.to_string())
                });
            match parsed {
                Ok((event, timestamp)) => {
                    visit(event, timestamp)?;
                    count += 1;
                }
                Err(error) => warnings.push(format!(
                    "Skipped {relative}:{line_number}: invalid event: {error}"
                )),
            }
        }
    }
    Ok((count, warnings))
}

type Stamp = (u64, std::time::SystemTime);
#[derive(Default, Debug)]
pub(crate) struct HistorySync {
    // Only acknowledge our own append if the same log still has that stamp.
    own_log: Option<(Uuid, Stamp)>,
    favorites: HashMap<String, (i128, Uuid)>,
    ready: bool,
    events: usize,
}
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}
fn lock_history(
    database: &IndexDatabase,
) -> Result<std::sync::MutexGuard<'_, HistorySync>, String> {
    database
        .history
        .lock()
        .map_err(|_| "History is unavailable".to_owned())
}

// Only called for freshly generated local events, never for synced/replayed IDs.
pub fn append_and_project(
    root: &Path,
    database: &IndexDatabase,
    device: Uuid,
    event: HistoryEvent,
) -> Result<HistoryEvent, String> {
    let mut sync = lock_history(database)?;
    if sync.events >= MAX_EVENTS {
        return Err("History event limit reached".into());
    }
    let device = next_segment(root, device)?;
    let path = event_directory(root).join(format!("{device}.jsonl"));
    let before = stamp(&path);
    let known = sync.own_log.take();
    let event = append_to(root, device, event)?;
    let after = stamp(&path);
    let expected = before
        .map_or(0, |v| v.0)
        .saturating_add(serde_json::to_vec(&event).map_err(|e| e.to_string())?.len() as u64 + 1);
    // Unknown pre-existing logs, external replacements and races must go
    // through validation, relinking, ID deduplication and timestamp ordering.
    if !sync.ready
        || sync.events >= MAX_EVENTS
        || before.is_some() && known != before.map(|s| (device, s))
        || known.is_some() && before.is_none()
        || !after.is_some_and(|s| s.0 == expected && s.0 <= MAX_EVENT_FILE_BYTES)
    {
        rebuild_locked(root, database, &mut sync)?;
    } else {
        let order = (
            event
                .clone()
                .normalize_and_validate()?
                .unix_timestamp_nanos(),
            event.id,
        );
        let relative = &event.track.path;
        let mut connection = database.connect()?;
        let ms = (order.0 / 1_000_000) as i64;
        let updated = match event.payload {
            HistoryPayload::Seconds { seconds } if matches!(event.event_type,HistoryEventType::Played|HistoryEventType::Skipped) => { let skipped=event.event_type==HistoryEventType::Skipped;
                let tx = connection.transaction().map_err(|e| e.to_string())?;
                let added = tx
                    .execute(
                        "INSERT OR IGNORE INTO indexed_plays(event_id,rel_path,played_at,seconds,skipped)
                     VALUES(?1,?2,?3,?4,?5)",
                        rusqlite::params![event.id.to_string(),relative,ms,seconds,skipped],
                    )
                    .map_err(|e| e.to_string())?;
                let n=if added==1 && skipped{ if event.marks_recent(){ tx.execute("UPDATE tracks SET last_recent=MAX(COALESCE(last_recent,?1),?1) WHERE rel_path=?2",rusqlite::params![ms,relative]).map_err(|e|e.to_string())? }else{1} }else if added == 1 {
                    tx.execute("UPDATE tracks SET play_count=MIN(play_count+1,4294967295),
                        last_played=MAX(COALESCE(last_played,?1),?1),
                        last_recent=MAX(COALESCE(last_recent,?1),?1) WHERE rel_path=?2",
                        rusqlite::params![ms,relative]).map_err(|e|e.to_string())?
                } else {
                    0
                };
                if n != 0 {
                    tx.commit().map_err(|e| e.to_string())?;
                }
                n
            }
            HistoryPayload::Seconds { .. } if event.marks_recent() => connection.execute(
                "UPDATE tracks SET last_recent=MAX(COALESCE(last_recent,?1),?1) WHERE rel_path=?2",
                rusqlite::params![ms,relative],
            ).map_err(|e|e.to_string())?,
            HistoryPayload::Favorite { value }
                if sync
                    .favorites
                    .get(relative)
                    .is_none_or(|previous| order > *previous) =>
            {
                let n = connection
                    .execute(
                        "UPDATE tracks SET favorite=?1 WHERE rel_path=?2",
                        rusqlite::params![value, relative],
                    )
                    .map_err(|e| e.to_string())?;
                if n != 0 {
                    sync.favorites.insert(relative.clone(), order);
                }
                n
            }
            _ => 1,
        };
        if updated == 0 {
            rebuild_locked(root, database, &mut sync)?;
        } else {
            sync.events += 1;
        }
    }
    sync.own_log = after.map(|s| (device, s));
    Ok(event)
}

pub fn reconcile_history(
    root: &Path,
    database: &IndexDatabase,
    changes: &std::collections::BTreeSet<String>,
) -> Result<bool, String> {
    let mut sync = lock_history(database)?;
    if let Some((id, expected)) = sync.own_log {
        let file = format!(".musiclib/events/{id}.jsonl");
        if changes.len() == 1
            && changes.contains(&file)
            && stamp(&root.join(file)) == Some(expected)
        {
            // Local writes already notify the UI after the transaction commits.
            return Ok(false);
        }
    }
    rebuild_locked(root, database, &mut sync).map(|_| true)
}

pub fn rebuild_projection(root: &Path, database: &IndexDatabase) -> Result<Vec<String>, String> {
    let mut sync = lock_history(database)?;
    rebuild_locked(root, database, &mut sync)
}

fn rebuild_locked(
    root: &Path,
    database: &IndexDatabase,
    sync: &mut HistorySync,
) -> Result<Vec<String>, String> {
    sync.ready = false;
    sync.own_log = None;
    let connection = database.connect()?;
    let mut exists = connection
        .prepare("SELECT EXISTS(SELECT 1 FROM tracks WHERE rel_path=?1)")
        .map_err(|e| e.to_string())?;
    let mut plays = HashMap::new();
    let mut unique_ids = HashSet::new();
    let mut by_path: HashMap<String, HistoryProjection> = HashMap::new();
    let mut favorite_order: HashMap<String, (i128, Uuid)> = HashMap::new();
    let links = super::relink::Links::load(root);
    let (count, mut warnings) = visit_events(root, |event, timestamp| {
        if !unique_ids.insert(event.id) {
            return Ok(());
        }
        let confirmed = links.as_ref().map_or(event.track.path.as_str(), |l| {
            l.resolve(&event.track.path, timestamp)
        });
        let resolved_path = if exists
            .query_row([confirmed], |row| row.get::<_, bool>(0))
            .map_err(|e| e.to_string())?
        {
            Some(confirmed.to_owned())
        } else {
            IndexDatabase::unique_relink_on(&connection, &event.track.hint)?
        };
        let Some(path) = resolved_path else {
            return Ok(());
        };
        let projection = by_path
            .entry(path.clone())
            .or_insert_with(|| HistoryProjection::new(path.clone()));
        let millis = (timestamp.unix_timestamp_nanos() / 1_000_000) as i64;
        if event.marks_recent() {
            projection.last_recent = Some(projection.last_recent.unwrap_or(millis).max(millis));
        }
        match (event.event_type, event.payload) {
            (HistoryEventType::Played, HistoryPayload::Seconds { seconds }) => {
                projection.play_count = projection.play_count.saturating_add(1);
                plays.insert(event.id, (path, millis, seconds, false));
                projection.last_played = Some(
                    projection
                        .last_played
                        .map_or(millis, |current| current.max(millis)),
                );
            }
            (HistoryEventType::FavoriteSet, HistoryPayload::Favorite { value }) => {
                let order = (timestamp.unix_timestamp_nanos(), event.id);
                let is_newer = match favorite_order.get(&path) {
                    Some(current) => order > *current,
                    None => true,
                };
                if is_newer {
                    favorite_order.insert(path, order);
                    projection.favorite = value;
                }
            }
            (HistoryEventType::Skipped, HistoryPayload::Seconds { seconds }) => {
                plays.insert(event.id, (path, millis, seconds, true));
            }
            (HistoryEventType::Recent, HistoryPayload::Seconds { .. }) => {}
            _ => unreachable!("validated history event payload"),
        }
        Ok(())
    })?;
    if links.is_err() {
        warnings.push("Skipped .musiclib/relinks.json: invalid track connections".into());
    }
    drop(unique_ids);
    sync.events = count;
    database.replace_history_projections(plays, by_path)?;
    sync.favorites = favorite_order;
    sync.ready = warnings.is_empty();
    Ok(warnings)
}

fn event_directory(root: &Path) -> std::path::PathBuf {
    root.join(MUSICLIB_DIRECTORY).join("events")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use uuid::Uuid;

    use crate::{
        domain::{
            history::{EventTrack, HistoryEvent, HistoryEventType, HistoryPayload},
            metadata::album_key,
            playlist::TrackHint,
            track::IndexedTrack,
        },
        index::db::IndexDatabase,
        portable::manifest::ensure_layout,
    };

    use super::{append_event, rebuild_projection, visit_events};

    #[test]
    fn rotation_preserves_complete_lines_and_never_joins_a_torn_record() {
        let root = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let event = event_at(
            "2026-08-30T22:00:00Z",
            HistoryEventType::Played,
            HistoryPayload::Seconds { seconds: 150. },
        );
        append_event(root.path(), id, event.clone()).unwrap();
        let p = super::event_directory(root.path()).join(format!("{id}.jsonl"));
        let mut bytes = fs::read(&p).unwrap();
        let second = super::writable_segment(root.path(), id, bytes.len() as u64).unwrap();
        assert_ne!(second, id);
        bytes.extend_from_slice(b"{bad");
        fs::write(&p, &bytes).unwrap();
        assert_eq!(super::next_segment(root.path(), id).unwrap(), second);
        append_event(root.path(), id, event).unwrap();
        assert_eq!(fs::read(p).unwrap(), bytes);
        let (n, w) = visit_events(root.path(), |_, _| Ok(())).unwrap();
        assert_eq!((n, w.len()), (2, 1));
    }

    #[test]
    fn device_logs_are_append_only_and_rebuild_local_projection() {
        let root = std::env::temp_dir().join(format!("basis-events-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        ensure_layout(&root).unwrap();
        let database = IndexDatabase::open(root.join("local.sqlite3")).unwrap();
        let library_id = Uuid::new_v4();
        let session = database.scan_session(1).unwrap();
        session.upsert_track(&track(library_id)).unwrap();
        session.finish().unwrap();
        let first_device = Uuid::new_v4();
        let second_device = Uuid::new_v4();

        let played = event_at(
            "2026-08-30T22:00:00Z",
            HistoryEventType::Played,
            HistoryPayload::Seconds { seconds: 150.0 },
        );
        append_event(&root, first_device, played.clone()).unwrap();
        append_event(&root, second_device, played).unwrap();
        append_event(
            &root,
            first_device,
            event_at(
                "2026-08-30T22:01:00Z",
                HistoryEventType::FavoriteSet,
                HistoryPayload::Favorite { value: false },
            ),
        )
        .unwrap();
        append_event(
            &root,
            second_device,
            event_at(
                "2026-08-30T22:02:00Z",
                HistoryEventType::FavoriteSet,
                HistoryPayload::Favorite { value: true },
            ),
        )
        .unwrap();
        append_event(
            &root,
            second_device,
            event_at(
                "2026-08-30T22:03:00Z",
                HistoryEventType::Skipped,
                HistoryPayload::Seconds { seconds: 4.0 },
            ),
        )
        .unwrap();

        assert_eq!(visit_events(&root, |_, _| Ok(())).unwrap().0, 5);
        assert_eq!(
            fs::read_dir(root.join(".musiclib/events"))
                .unwrap()
                .filter_map(Result::ok)
                .count(),
            2
        );
        rebuild_projection(&root, &database).unwrap();
        let projection = database.history_for_track("Artist/Album/01.flac").unwrap();
        assert_eq!(projection.0, 1);
        assert!(projection.1);
        let at = projection.2.unwrap() as f64;
        for (from, count) in [(at, 1), (at + 1.0, 0)] {
            let report = database
                .insights(
                    library_id,
                    crate::index::query::ReportKind::History,
                    Some(from),
                    at + 100.0,
                    0,
                    None,
                )
                .unwrap();
            assert_eq!(report.total, count);
            assert_eq!(report.rows.len(), count as usize);
            assert!(report.albums.is_empty() && report.artists.is_empty());
            let rankings = database
                .insights(
                    library_id,
                    crate::index::query::ReportKind::Rankings,
                    Some(from),
                    at + 100.0,
                    0,
                    None,
                )
                .unwrap();
            assert_eq!(rankings.albums.len(), count as usize);
            assert!(rankings.rows.is_empty() && rankings.cursor.is_none());
        }

        let database_path = database.path().to_path_buf();
        drop(database);
        fs::remove_file(&database_path).unwrap();
        let rebuilt = IndexDatabase::open(database_path).unwrap();
        let session = rebuilt.scan_session(2).unwrap();
        session.upsert_track(&track(library_id)).unwrap();
        session.finish().unwrap();
        assert_eq!(
            rebuilt.history_for_track("Artist/Album/01.flac").unwrap(),
            (0, false, None)
        );
        rebuild_projection(&root, &rebuilt).unwrap();
        assert_eq!(
            rebuilt.history_for_track("Artist/Album/01.flac").unwrap().0,
            1
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opening_a_migrated_index_restores_missing_album_keys_before_queries() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("migrated.sqlite3");
        let id = Uuid::new_v4();
        let db = IndexDatabase::open(path.clone()).unwrap();
        let session = db.scan_session(1).unwrap();
        session.upsert_track(&track(id)).unwrap();
        session.finish().unwrap();
        db.connect()
            .unwrap()
            .execute("UPDATE tracks SET album_key = ''", [])
            .unwrap();
        let (restored, count) = IndexDatabase::open_for_library(path, id).unwrap();
        assert_eq!(count, 1);
        assert!(!restored.album_identity_projection_is_stale().unwrap());
        let key: String = restored
            .connect()
            .unwrap()
            .query_row("SELECT album_key FROM tracks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(key, track(id).album_key.to_string());
    }

    #[test]
    #[ignore = "isolated filesystem and SQLite performance probe"]
    fn measure_history_projection() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        ensure_layout(root).unwrap();
        let db = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let id = Uuid::new_v4();
        let session = db.scan_session(1).unwrap();
        let mut log = Vec::new();
        for n in 0..1000 {
            let mut item = track(id);
            item.rel_path = format!("Album/{n}.flac");
            item.id = Uuid::new_v5(&id, item.rel_path.as_bytes());
            session.upsert_track(&item).unwrap();
            let mut event = event_at(
                "2026-08-30T22:00:00Z",
                HistoryEventType::Played,
                HistoryPayload::Seconds { seconds: 150.0 },
            );
            event.track.path = item.rel_path;
            serde_json::to_writer(&mut log, &event).unwrap();
            log.push(b'\n');
        }
        session.finish().unwrap();
        fs::write(
            super::event_directory(root).join(format!("{id}.jsonl")),
            log,
        )
        .unwrap();
        db.reproject_album_identities(id).unwrap();
        for i in 0..3 {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                let (_, count) =
                    IndexDatabase::open_for_library(root.join("index.sqlite3"), id).unwrap();
                assert_eq!(count, 1000);
            }
            println!(
                "10 warm opens and track counts pass {i}: {:?}",
                start.elapsed()
            );
            let start = std::time::Instant::now();
            rebuild_projection(root, &db).unwrap();
            println!("history 1000 tracks/events pass {i}: {:?}", start.elapsed());
            assert_eq!(db.history_for_track("Album/1.flac").unwrap().0, 1);
            let start = std::time::Instant::now();
            for _ in 0..10 {
                let results = db
                    .global_search(
                        id,
                        crate::domain::query::SearchRequest {
                            input: "song".to_owned(),
                            limit_per_section: 40,
                        },
                    )
                    .unwrap();
                assert_eq!(results.tracks.len(), 40);
            }
            println!("10 searches, 1000 tracks pass {i}: {:?}", start.elapsed());
        }
    }

    #[test]
    fn recents_include_partial_listens_without_changing_history_after_rebuild() {
        use crate::domain::query::{built_in_views, QueryItems, QueryRequest};
        use crate::index::query::ReportKind;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        ensure_layout(root).unwrap();
        let db = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let library = Uuid::new_v4();
        let device = Uuid::new_v4();
        let session = db.scan_session(1).unwrap();
        session.upsert_track(&track(library)).unwrap();
        session.finish().unwrap();
        rebuild_projection(root, &db).unwrap();
        let add = |ts, kind, seconds| {
            super::append_and_project(
                root,
                &db,
                device,
                event_at(ts, kind, HistoryPayload::Seconds { seconds }),
            )
            .unwrap();
        };
        let recent = || {
            let view = built_in_views()
                .into_iter()
                .find(|v| v.id == "builtin:recently-played")
                .unwrap();
            let request = QueryRequest {
                entity: view.entity,
                query: view.query,
                sort: view.sort,
                page: 0,
                page_size: 5,
            };
            let QueryItems::Tracks(rows) = db.execute_query(library, request).unwrap().items else {
                panic!()
            };
            rows
        };
        let report = |kind| {
            db.insights(library, kind, None, 4_000_000_000_000., 0, None)
                .unwrap()
        };
        add("2026-08-30T21:00:00Z", HistoryEventType::Skipped, 4.999);
        assert!(recent().is_empty());
        add("2026-08-30T21:01:00Z", HistoryEventType::Recent, 5.);
        let first = recent()[0].last_recent.unwrap();
        add("2026-08-30T21:02:00Z", HistoryEventType::Skipped, 95.);
        for _ in 0..2 {
            let rows = recent();
            assert_eq!(rows.len(), 1);
            assert!(rows[0].last_recent.unwrap() > first);
            assert_eq!((rows[0].play_count, rows[0].last_played), (0, None));
            assert_eq!(report(ReportKind::History).total, 0);
            assert!(report(ReportKind::Rankings).albums.is_empty());
            rebuild_projection(root, &db).unwrap();
        }
        add("2026-08-30T21:03:00Z", HistoryEventType::Played, 3.);
        assert_eq!(recent()[0].last_recent, recent()[0].last_played);
        assert_eq!(report(ReportKind::History).total, 1);
        assert_eq!(report(ReportKind::Rankings).albums.len(), 1);
        for _ in 0..2 {
            let summary = report(ReportKind::Rankings).summary.unwrap();
            assert_eq!(
                (summary.plays, summary.skips, summary.discoveries),
                (1, 2, 1)
            );
            assert!((summary.seconds - 102.999).abs() < 0.001);
            rebuild_projection(root, &db).unwrap();
        }
    }

    #[test]
    fn local_appends_are_incremental_and_external_replacements_reconcile() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        ensure_layout(root).unwrap();
        let db = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let session = db.scan_session(1).unwrap();
        let item = track(Uuid::new_v4());
        session.upsert_track(&item).unwrap();
        session.finish().unwrap();
        let id = Uuid::new_v4();
        rebuild_projection(root, &db).unwrap();
        for _ in 0..2 {
            super::append_and_project(
                root,
                &db,
                id,
                event_at(
                    "2026-08-30T22:00:00Z",
                    HistoryEventType::Played,
                    HistoryPayload::Seconds { seconds: 150.0 },
                ),
            )
            .unwrap();
        }
        for (ts, value) in [
            ("2026-08-30T22:01:00Z", true),
            ("2026-08-30T22:00:00Z", false),
        ] {
            super::append_and_project(
                root,
                &db,
                id,
                event_at(
                    ts,
                    HistoryEventType::FavoriteSet,
                    HistoryPayload::Favorite { value },
                ),
            )
            .unwrap();
        }
        let path = format!(".musiclib/events/{id}.jsonl");
        let paths = std::collections::BTreeSet::from([path.clone()]);
        assert!(!super::reconcile_history(root, &db, &paths).unwrap());
        let actual = db.history_for_track(&item.rel_path).unwrap();
        let count = || {
            db.insights(
                Uuid::nil(),
                crate::index::query::ReportKind::History,
                None,
                4_000_000_000_000.,
                0,
                None,
            )
            .unwrap()
            .total
        };
        assert_eq!(count(), 2);
        assert_eq!(actual.0, 2);
        assert!(actual.1);
        assert!(db.history.lock().unwrap().own_log.is_some());
        rebuild_projection(root, &db).unwrap();
        assert_eq!(actual, db.history_for_track(&item.rel_path).unwrap());
        assert_eq!(count(), 2);
        fs::write(root.join(path), b"").unwrap();
        assert!(super::reconcile_history(root, &db, &paths).unwrap());
        assert_eq!(count(), 0);
        assert_eq!(
            db.history_for_track(&item.rel_path).unwrap(),
            (0, false, None)
        );
    }

    fn event_at(
        timestamp: &str,
        event_type: HistoryEventType,
        payload: HistoryPayload,
    ) -> HistoryEvent {
        HistoryEvent {
            id: Uuid::new_v4(),
            ts: timestamp.to_owned(),
            event_type,
            track: EventTrack {
                path: "Artist/Album/01.flac".to_owned(),
                hint: hint(),
            },
            payload,
        }
    }

    fn hint() -> TrackHint {
        TrackHint {
            title: Some("Song".to_owned()),
            artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            duration_ms: Some(180_000.0),
            disc_no: Some(1),
            track_no: Some(1),
        }
    }

    fn track(library_id: Uuid) -> IndexedTrack {
        IndexedTrack {
            rating: None,
            labels: None,
            original_credit: None,
            edit_stamp: None,
            id: Uuid::new_v5(&library_id, b"Artist/Album/01.flac"),
            album_key: album_key(
                library_id,
                "Artist/Album/01.flac",
                Some("Artist"),
                Some("Artist"),
                Some("Album"),
                None,
                false,
            ),
            rel_path: "Artist/Album/01.flac".to_owned(),
            title: Some("Song".to_owned()),
            artist: Some("Artist".to_owned()),
            artists: vec!["Artist".to_owned()],
            album_artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            year: None,
            track_no: Some(1),
            disc_no: Some(1),
            genres: Vec::new(),
            composer: None,
            duration_ms: Some(180_000),
            codec: Some("flac".to_owned()),
            container: Some("flac".to_owned()),
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            bitrate: None,
            file_size: 1,
            mtime_ns: 1,
            artwork_key: None,
            compilation: false,
        }
    }
}
