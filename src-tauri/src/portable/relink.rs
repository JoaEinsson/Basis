use super::{
    backup, events,
    overrides::Catalog,
    paths::{normalize_relative_path, resolve_inside_root},
    playlists,
    workspace::{read_json, write_bounded_json},
};
use crate::{
    app_state::ActiveLibrary,
    domain::{
        playlist::{Playlist, TrackHint},
        query::{OriginalCredit, TrackDto},
    },
    library::scanner::{is_supported_audio_path, modified_ns},
    lyrics,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use time::OffsetDateTime;

pub(crate) const CONFLICT: &str =
    "The destination already has library data. Choose a different track.";
const CHANGED: &str = "The tracks changed. Check for missing tracks again.";
const INVALID: &str = "Invalid track connections.";
const LINKS: &str = ".musiclib/relinks.json";
const LIMIT: u64 = 16 * 1024 * 1024;
const PAGE: usize = 25;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    until_ms: i64,
    to: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Links {
    version: u32,
    paths: BTreeMap<String, Vec<Move>>,
}

pub(super) fn audio(path: &str) -> bool {
    path.len() <= 4096
        && normalize_relative_path(path).as_deref() == Ok(path)
        && path.split('/').all(backup::safe_name)
        && !path.split('/').any(|p| {
            p.eq_ignore_ascii_case(".musiclib") || p.eq_ignore_ascii_case(backup::RECOVERY)
        })
        && is_supported_audio_path(Path::new(path))
}

impl Links {
    pub(super) fn load(root: &Path) -> Result<Self, String> {
        let file = root.join(LINKS);
        if !file.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self {
                version: 1,
                paths: BTreeMap::new(),
            });
        }
        let result: Self = read_json(&file, "Track connections", LIMIT)?;
        if result.version != 1
            || result.paths.iter().any(|(path, moves)| {
                !audio(path)
                    || moves.is_empty()
                    || moves.windows(2).any(|w| w[0].until_ms >= w[1].until_ms)
                    || moves.iter().any(|m| !audio(&m.to))
            })
        {
            return Err(INVALID.into());
        }
        Ok(result)
    }

    // Historical events retain their original paths. A file later added at
    // that path owns its new plays, even after a SQLite rebuild.
    pub(super) fn resolve<'a>(&'a self, path: &'a str, when: OffsetDateTime) -> &'a str {
        let ms = (when.unix_timestamp_nanos() / 1_000_000) as i64;
        self.paths
            .get(path)
            .and_then(|moves| moves.iter().find(|m| ms <= m.until_ms))
            .map_or(path, |m| m.to.as_str())
    }

    fn connect(&mut self, root: &Path, from: &str, to: &str) -> Result<(), String> {
        let now = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
        if self.paths.values().flatten().any(|m| m.to == to) {
            return Err(CONFLICT.into());
        }
        for (path, moves) in &mut self.paths {
            for m in moves.iter_mut() {
                if m.to == from {
                    m.to = to.to_string();
                }
            }
            // Only a trailing return is redundant. Earlier returns delimit
            // plays at this path before a later recording moved elsewhere.
            while moves.last().is_some_and(|m| m.to == *path) {
                moves.pop();
            }
        }
        self.paths.retain(|_, v| !v.is_empty());
        let moves = self.paths.entry(from.into()).or_default();
        if moves.last().is_some_and(|m| m.until_ms >= now) {
            return Err(CHANGED.into());
        }
        moves.push(Move {
            until_ms: now,
            to: to.into(),
        });
        write_bounded_json(&root.join(LINKS), self, LIMIT)
    }
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MissingTrack {
    pub(crate) path: String,
    pub(crate) candidates: Vec<String>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MissingPage {
    pub(crate) tracks: Vec<MissingTrack>,
    more: bool,
}

#[derive(Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct TrackMatch {
    pub from: String,
    pub to: String,
}

fn sql(e: rusqlite::Error) -> String {
    e.to_string()
}

// Reconstruct authored references even if the original index has gone away.
// Run only on request. A temporary table keeps large sets out of the webview.
fn missing(active: &ActiveLibrary) -> Result<Connection, String> {
    active.check_drive()?;
    let db = active.database.connect()?;
    let links = Links::load(&active.root)?;
    db.execute_batch(
        "CREATE TEMP TABLE review(path TEXT PRIMARY KEY,hint TEXT);
        INSERT INTO review SELECT path,NULL FROM missing_tracks WHERE NOT EXISTS
        (SELECT 1 FROM tracks WHERE rel_path=path);",
    )
    .map_err(sql)?;
    {
        // A later recording can reuse a confirmed path and go missing
        // without ever having been played or edited.
        let mut remove = db
            .prepare(
                "DELETE FROM review WHERE path=?1 AND EXISTS
                (SELECT 1 FROM missing_tracks WHERE path=?1 AND missing_at_ms<=?2)",
            )
            .map_err(sql)?;
        for (old, moves) in &links.paths {
            if let Some(last) = moves.last() {
                remove.execute(params![old, last.until_ms]).map_err(sql)?;
            }
        }
        let mut add = db
            .prepare(
                "INSERT OR IGNORE INTO review SELECT ?1,?2 WHERE NOT EXISTS
            (SELECT 1 FROM tracks WHERE rel_path=?1)",
            )
            .map_err(sql)?;
        let mut insert = |p: &str, h: Option<&TrackHint>| -> Result<(), String> {
            if audio(p) {
                let hint = h
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|e| e.to_string())?;
                add.execute(params![p, hint]).map_err(sql)?;
            }
            Ok(())
        };
        let lists = playlists::load_playlists(&active.root)?;
        for playlist in lists.playlists {
            if let Playlist::Static { items, .. } = playlist {
                for item in items {
                    insert(&item.path, Some(&item.hint))?;
                }
            }
        }
        events::visit_events(&active.root, |event, when| {
            insert(
                links.resolve(&event.track.path, when),
                Some(&event.track.hint),
            )
        })?;
        for (old, moves) in &links.paths {
            for target in moves {
                if &target.to != old {
                    insert(&target.to, None)?;
                }
            }
        }
        backup::lyric_references(&active.root, |p| insert(p, None))?;
        for p in super::credits::Credits::load(&active.root)?.paths() {
            insert(p, None)?;
        }
        for p in super::fields::Fields::load(&active.root)?.paths() {
            insert(p, None)?;
        }
        Catalog::load(&active.root)?.visit_paths(&active.root, |p| insert(p, None))?;
    }
    active.check_drive()?;
    Ok(db)
}

pub fn review(active: &ActiveLibrary, after: Option<String>) -> Result<MissingPage, String> {
    let db = missing(active)?;
    let mut query = db
        .prepare(
            "SELECT r.path,r.hint,m.file_size,m.mtime_ns,m.duration_ms,m.original_credit,
        m.title,m.artist,m.album FROM review r LEFT JOIN missing_tracks m ON r.path=m.path
        WHERE r.path>?1 ORDER BY r.path LIMIT ?2",
        )
        .map_err(sql)?;
    let mut rows = query
        .query(params![after.unwrap_or_default(), PAGE as i64 + 1])
        .map_err(sql)?;
    let mut tracks = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        if tracks.len() == PAGE {
            return Ok(MissingPage { tracks, more: true });
        }
        let path: String = row.get(0).map_err(sql)?;
        if !audio(&path) {
            continue;
        }
        let mut candidates = Vec::new();
        if let Some(size) = row.get::<_, Option<i64>>(2).map_err(sql)? {
            let original = row
                .get::<_, Option<String>>(5)
                .map_err(sql)?
                .and_then(|c| serde_json::from_str::<OriginalCredit>(&c).ok())
                .unwrap_or((
                    row.get(6).map_err(sql)?,
                    row.get(7).map_err(sql)?,
                    row.get(8).map_err(sql)?,
                ));
            let mut options=db.prepare_cached("SELECT rel_path FROM tracks WHERE file_size=?1
                AND duration_ms IS ?2 AND (mtime_ns=?3 OR (title IS ?4 AND artist IS ?5 AND album IS ?6))
                ORDER BY (mtime_ns=?3) DESC,rel_path LIMIT 10").map_err(sql)?;
            candidates = options
                .query_map(
                    params![
                        size,
                        row.get::<_, Option<i64>>(4).map_err(sql)?,
                        row.get::<_, i64>(3).map_err(sql)?,
                        original.0,
                        original.1,
                        original.2
                    ],
                    |r| r.get(0),
                )
                .map_err(sql)?
                .collect::<Result<Vec<String>, _>>()
                .map_err(sql)?;
        } else if let Some(hint) = row.get::<_, Option<String>>(1).map_err(sql)? {
            let hint = serde_json::from_str(&hint).map_err(|_| INVALID)?;
            candidates = crate::index::db::IndexDatabase::relink_on(&db, &hint)?;
        }
        tracks.push(MissingTrack { path, candidates });
    }
    Ok(MissingPage {
        tracks,
        more: false,
    })
}

fn validate_pair(active: &ActiveLibrary, db: &Connection, pair: &TrackMatch) -> Result<(), String> {
    if !audio(&pair.from)
        || !audio(&pair.to)
        || pair.from == pair.to
        || !matches!(fs::symlink_metadata(active.root.join(&pair.from)),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
    {
        return Err(CHANGED.into());
    }
    let target = resolve_inside_root(&active.root, &pair.to)?;
    let meta = fs::symlink_metadata(&target).map_err(|_| CHANGED)?;
    if !meta.is_file() || target != active.root.join(&pair.to) {
        return Err(CHANGED.into());
    }
    let found = db
        .query_row(
            "SELECT 1 FROM review r JOIN tracks t ON t.rel_path=?2
        WHERE r.path=?1 AND t.file_size=?3 AND t.mtime_ns=?4 AND NOT EXISTS
        (SELECT 1 FROM tracks WHERE rel_path=?1)",
            params![
                pair.from,
                pair.to,
                i64::try_from(meta.len()).map_err(|_| CHANGED)?,
                modified_ns(&meta)
            ],
            |_| Ok(()),
        )
        .optional()
        .map_err(sql)?;
    found.ok_or_else(|| CHANGED.to_owned())
}

pub fn reconnect(active: &ActiveLibrary, pairs: Vec<TrackMatch>) -> Result<PathBuf, String> {
    if pairs.is_empty() || pairs.len() > PAGE {
        return Err(CHANGED.into());
    }
    let _metadata = super::overrides::WRITER.lock().map_err(|_| CHANGED)?;
    let db = missing(active)?;
    let mut used = BTreeSet::new();
    for pair in &pairs {
        if !used.insert(&pair.from) || !used.insert(&pair.to) {
            return Err(CONFLICT.into());
        }
        validate_pair(active, &db, pair)?;
    }
    let tracks = active
        .database
        .tracks_by_paths(&pairs.iter().map(|p| p.to.clone()).collect::<Vec<_>>())?;
    let targets = pairs
        .iter()
        .zip(tracks.iter())
        .map(|(p, t)| Ok((p.from.as_str(), t.as_ref().ok_or(CHANGED)?)))
        .collect::<Result<BTreeMap<&str, &TrackDto>, String>>()?;
    backup::edit_snapshot(
        &active.root,
        active.summary.library_id,
        &pairs,
        |stage| {
            let mut links = Links::load(stage)?;
            // Check the frozen logs before changing aliases. A stale index
            // cannot tell whether the target already owns plays or favorites.
            let destinations: BTreeSet<_> = targets.values().map(|t| t.rel_path.as_str()).collect();
            events::visit_events(stage, |event, when| {
                if destinations.contains(links.resolve(&event.track.path, when)) {
                    return Err(CONFLICT.into());
                }
                Ok(())
            })?;
            let mut catalog = Catalog::load(stage)?;
            let mut fields = super::fields::Fields::load(stage)?;
            let mut credits = super::credits::Credits::load(stage)?;
            let mut changed_credits = false;
            let mut changed_fields = false;
            for (&from, &track) in &targets {
                changed_fields |= fields.reconnect(from, &track.rel_path)?;
                changed_credits |= credits.reconnect(from, &track.rel_path)?;
                catalog.reconnect(stage, from, &track.rel_path)?;
                lyrics::service::reconnect(stage, from, track)?;
                links.connect(stage, from, &track.rel_path)?;
            }
            if changed_credits {
                credits.save(stage)?;
            }
            if changed_fields {
                fields.save(stage)?;
            }
            let lists = playlists::load_playlists(stage)?;
            if !lists.warnings.is_empty() {
                return Err(INVALID.into());
            }
            for mut list in lists.playlists {
                if let Playlist::Static { items, .. } = &mut list {
                    let mut changed = false;
                    for item in items {
                        if let Some(track) = targets.get(item.path.as_str()) {
                            item.path = track.rel_path.clone();
                            let mut hint = TrackHint::from_track(track);
                            // The CUE title identifies this chapter, not the backing file.
                            if item.cue_ms.is_some() && item.hint.title.is_some() {
                                hint.title = item.hint.title.take();
                            }
                            item.hint = hint;
                            changed = true;
                        }
                    }
                    if changed {
                        playlists::save_playlist(stage, list)?;
                    }
                }
            }
            Ok(())
        },
        || {
            for pair in &pairs {
                validate_pair(active, &db, pair)?;
            }
            Ok(())
        },
    )
}
