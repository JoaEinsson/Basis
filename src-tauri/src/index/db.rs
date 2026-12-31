use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::{
    metadata::{
        artist_names, comparison_key, project_m4a_credits, resolve_album_identities,
        AlbumCreditObservation,
    },
    track::IndexedTrack,
};

const ALBUM_IDENTITY_PROJECTION_VERSION: &str = "2";

#[derive(Debug, Clone)]
pub struct IndexDatabase {
    path: PathBuf,
    pub(crate) history: Arc<Mutex<crate::portable::events::HistorySync>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryProjection {
    pub rel_path: String,
    pub last_played: Option<i64>,
    pub last_recent: Option<i64>,
    pub play_count: u32,
    pub favorite: bool,
}

impl HistoryProjection {
    pub fn new(rel_path: String) -> Self {
        Self {
            rel_path,
            last_played: None,
            last_recent: None,
            play_count: 0,
            favorite: false,
        }
    }
}

impl IndexDatabase {
    #[cfg(test)]
    pub fn open(path: PathBuf) -> Result<Self, String> {
        Self::open_index(path).map(|(database, _)| database)
    }

    fn open_index(path: PathBuf) -> Result<(Self, Connection), String> {
        let parent = path
            .parent()
            .ok_or_else(|| format!("Index path has no parent: {}", path.display()))?;
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "Could not create index directory {}: {error}",
                parent.display()
            )
        })?;
        #[cfg(windows)]
        let path = crate::portable::paths::windows_write_path(&path)?;
        let database = Self {
            path,
            history: Default::default(),
        };
        let mut connection = database.connect()?;
        migrate(&mut connection)?;
        Ok((database, connection))
    }

    pub fn open_for_library(path: PathBuf, library_id: uuid::Uuid) -> Result<(Self, u64), String> {
        let (database, mut connection) = Self::open_index(path)?;
        Self::upgrade_artist_relations(&mut connection)?;
        // New, migrated and interrupted catalogs have no current marker.
        // The full projection also supplies album keys for pre-v3 rows.
        if Self::projection_is_stale(&connection)? {
            Self::project_albums(&mut connection, library_id)?;
        }
        let count = Self::count_tracks(&connection)?;
        Ok((database, count))
    }

    pub(crate) fn album_identity_projection_is_stale(&self) -> Result<bool, String> {
        Self::projection_is_stale(&self.connect()?)
    }

    fn upgrade_artist_relations(connection: &mut Connection) -> Result<(), String> {
        let current: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM index_metadata WHERE key='artist_relations' AND value='1')",
            [], |row| row.get(0)
        ).map_err(sql_error)?;
        if current {
            return Ok(());
        }
        let tx = connection.transaction().map_err(sql_error)?;
        {
            // Read only the source table. Do not touch audio, dates, counts or album keys.
            let mut statement = tx
                .prepare("SELECT id, artists_text FROM tracks WHERE instr(artists_text, ';') > 0")
                .map_err(sql_error)?;
            let mut rows = statement.query([]).map_err(sql_error)?;
            while let Some(row) = rows.next().map_err(sql_error)? {
                let id: String = row.get(0).map_err(sql_error)?;
                let credits: String = row.get(1).map_err(sql_error)?;
                replace_artists(&tx, &id, &credits)?;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO index_metadata(key, value) VALUES ('artist_relations', '1')",
            [],
        )
        .map_err(sql_error)?;
        tx.commit().map_err(sql_error)
    }

    fn projection_is_stale(connection: &Connection) -> Result<bool, String> {
        let current = connection
            .query_row(
                "SELECT value FROM index_metadata WHERE key = 'album_identity_projection'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(sql_error)?;
        Ok(current.as_deref() != Some(ALBUM_IDENTITY_PROJECTION_VERSION))
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.path
    }

    #[cfg(test)]
    pub fn track_title(&self, rel_path: &str) -> Result<Option<String>, String> {
        let connection = self.connect()?;
        connection
            .query_row(
                "SELECT title FROM tracks WHERE rel_path = ?1",
                [rel_path],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_error)
    }

    #[cfg(test)]
    pub fn scan_failure_message(&self, rel_path: &str) -> Result<Option<String>, String> {
        let connection = self.connect()?;
        connection
            .query_row(
                "SELECT message FROM scan_failures WHERE rel_path = ?1",
                [rel_path],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_error)
    }

    pub fn track_count(&self) -> Result<u64, String> {
        Self::count_tracks(&self.connect()?)
    }

    fn count_tracks(connection: &Connection) -> Result<u64, String> {
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM tracks", [], |row| row.get(0))
            .map_err(sql_error)?;
        u64::try_from(count).map_err(|_| "Local index returned an invalid track count".to_owned())
    }

    // A normal append has one known target. External changes and rebuilds
    // compute a full projection, but still only write differences.
    pub fn replace_history_projections(
        &self,
        mut plays: std::collections::HashMap<uuid::Uuid, (String, i64, f64, bool)>,
        mut projections: std::collections::HashMap<String, HistoryProjection>,
    ) -> Result<(), String> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction().map_err(sql_error)?;
        {
            // Diff the disposable play log too. A warm scan must not rewrite history.
            let mut played = transaction
                .prepare(
                    "SELECT event_id, rel_path, played_at, seconds, skipped FROM indexed_plays",
                )
                .map_err(sql_error)?;
            let mut remove = transaction
                .prepare("DELETE FROM indexed_plays WHERE event_id=?1")
                .map_err(sql_error)?;
            let mut rows = played.query([]).map_err(sql_error)?;
            while let Some(row) = rows.next().map_err(sql_error)? {
                let id: String = row.get(0).map_err(sql_error)?;
                if let Some((key, (path, time, seconds, skipped))) = uuid::Uuid::parse_str(&id)
                    .ok()
                    .and_then(|key| plays.get_key_value(&key))
                {
                    if path == &row.get::<_, String>(1).map_err(sql_error)?
                        && *time == row.get::<_, i64>(2).map_err(sql_error)?
                        && *seconds == row.get::<_, f64>(3).map_err(sql_error)?
                        && *skipped == row.get::<_, bool>(4).map_err(sql_error)?
                    {
                        let key = *key;
                        plays.remove(&key);
                    }
                } else {
                    remove.execute([id]).map_err(sql_error)?;
                }
            }
            let mut insert = transaction
                .prepare(
                    "INSERT OR REPLACE INTO indexed_plays(event_id,rel_path,played_at,seconds,skipped)
                 VALUES (?1,?2,?3,?4,?5)",
                )
                .map_err(sql_error)?;
            for (id, (path, time, seconds, skipped)) in plays {
                insert
                    .execute(params![id.to_string(), path, time, seconds, skipped])
                    .map_err(sql_error)?;
            }
            let mut previous = transaction
                .prepare(
                    "SELECT rel_path, last_played, play_count, favorite, last_recent FROM tracks
                     WHERE last_played IS NOT NULL OR last_recent IS NOT NULL OR play_count != 0 OR favorite != 0",
                )
                .map_err(sql_error)?;
            let rows = previous
                .query_map([], |row| {
                    Ok(HistoryProjection {
                        rel_path: row.get(0)?,
                        last_played: row.get(1)?,
                        last_recent: row.get(4)?,
                        play_count: row.get(2)?,
                        favorite: row.get(3)?,
                    })
                })
                .map_err(sql_error)?;
            for row in rows {
                let old = row.map_err(sql_error)?;
                match projections.entry(old.rel_path.clone()) {
                    std::collections::hash_map::Entry::Occupied(entry) if entry.get() == &old => {
                        entry.remove();
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(HistoryProjection::new(old.rel_path));
                    }
                    _ => {}
                }
            }
            let mut statement = transaction
                .prepare(
                    "UPDATE tracks SET last_played=?1, play_count=?2, favorite=?3, last_recent=?5 WHERE rel_path=?4",
                )
                .map_err(sql_error)?;
            for projection in projections.into_values() {
                statement
                    .execute(params![
                        projection.last_played,
                        projection.play_count,
                        projection.favorite,
                        projection.rel_path,
                        projection.last_recent
                    ])
                    .map_err(sql_error)?;
            }
        }
        transaction.commit().map_err(sql_error)
    }

    #[cfg(test)]
    pub fn history_for_track(&self, rel_path: &str) -> Result<(u32, bool, Option<i64>), String> {
        let connection = self.connect()?;
        connection
            .query_row(
                "SELECT play_count, favorite, last_played FROM tracks WHERE rel_path = ?1",
                [rel_path],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(sql_error)
    }

    pub fn scan_session(&self, marker: i64) -> Result<IndexScanSession, String> {
        let connection = self.connect()?;
        connection
            .execute_batch("CREATE TEMP TABLE unchanged(rel_path TEXT PRIMARY KEY) WITHOUT ROWID; BEGIN IMMEDIATE TRANSACTION;")
            .map_err(sql_error)?;
        Ok(IndexScanSession {
            connection: Some(connection),
            marker,
            projection_dirty: std::cell::Cell::new(false),
        })
    }

    pub fn reproject_album_identities(&self, library_id: uuid::Uuid) -> Result<(), String> {
        Self::project_albums(&mut self.connect()?, library_id)
    }

    fn project_albums(connection: &mut Connection, library_id: uuid::Uuid) -> Result<(), String> {
        let transaction = connection.transaction().map_err(sql_error)?;
        let mut possible_pairs = Vec::new();
        let mut observations = {
            let mut statement = transaction
                .prepare(
                    r#"
                    SELECT rel_path, raw_album_artist, artists_text, album, year, compilation, id,
                        CASE WHEN container='m4a' AND instr(artists_text,'/')>0
                                  AND instr(artists_text, char(10))=0 AND instr(artists_text,';')=0
                        THEN EXISTS(SELECT 1 FROM track_artists a WHERE a.track_id=t.id AND a.position=1)
                        END
                    FROM tracks t
                    ORDER BY rel_path
                    "#,
                )
                .map_err(sql_error)?;
            let mut index = 0;
            let rows = statement
                .query_map([], |row| {
                    if let Some(split) = row.get::<_, Option<bool>>(7)? {
                        possible_pairs.push((index, row.get::<_, String>(6)?, split));
                    }
                    index += 1;
                    let artists = row.get::<_, String>(2)?;
                    Ok(AlbumCreditObservation {
                        rel_path: row.get(0)?,
                        raw_album_artist: row.get(1)?,
                        artists: artists
                            .split('\n')
                            .filter(|artist| !artist.trim().is_empty())
                            .map(str::to_owned)
                            .collect(),
                        album: row.get(3)?,
                        year: row.get(4)?,
                        compilation: row.get::<_, i64>(5)? != 0,
                    })
                })
                .map_err(sql_error)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sql_error)?;
            rows
        };
        project_m4a_credits(&mut observations);
        // Re-evaluate both directions when a sibling is edited or removed.
        // Keep the original fields as the source for the next projection.
        for (index, id, split) in possible_pairs {
            let artists = &observations[index].artists;
            if split != (artists.len() == 2) {
                replace_artists(&transaction, &id, &artists.join("\n"))?;
            }
        }
        let identities = resolve_album_identities(library_id, &observations);
        {
            let mut update = transaction
                .prepare(
                    r#"
                    UPDATE tracks
                    SET album_key = ?1, album_artist = ?2, album_artist_search = ?3
                    WHERE rel_path = ?4
                      AND (
                        album_key <> ?1
                        OR album_artist IS NOT ?2
                        OR album_artist_search IS NOT ?3
                      )
                    "#,
                )
                .map_err(sql_error)?;
            for identity in identities {
                let album_artist_search = identity.album_artist.as_deref().map(comparison_key);
                update
                    .execute(params![
                        identity.album_key.to_string(),
                        identity.album_artist,
                        album_artist_search,
                        identity.rel_path,
                    ])
                    .map_err(sql_error)?;
            }
        }
        transaction
            .execute(
                r#"
                INSERT INTO index_metadata (key, value)
                VALUES ('album_identity_projection', ?1)
                ON CONFLICT(key) DO UPDATE SET value = excluded.value
                "#,
                [ALBUM_IDENTITY_PROJECTION_VERSION],
            )
            .map_err(sql_error)?;
        transaction.commit().map_err(sql_error)
    }

    pub(crate) fn connect(&self) -> Result<Connection, String> {
        #[cfg(windows)]
        let connection = Connection::open_with_flags_and_vfs(
            &self.path,
            rusqlite::OpenFlags::default(),
            "win32-longpath",
        )
        .map_err(sql_error)?;
        #[cfg(not(windows))]
        let connection = Connection::open(&self.path).map_err(sql_error)?;
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
            )
            .map_err(sql_error)?;
        Ok(connection)
    }
}

pub struct IndexScanSession {
    connection: Option<Connection>,
    marker: i64,
    projection_dirty: std::cell::Cell<bool>,
}

impl IndexScanSession {
    // Persist the invalidation in the same transaction as the first change.
    // A cancelled scan may have committed batches without reaching finish().
    fn invalidate_albums(&self) -> Result<(), String> {
        if !self.projection_dirty.get() {
            self.connection()
                .execute(
                    "DELETE FROM index_metadata WHERE key = 'album_identity_projection'",
                    [],
                )
                .map_err(sql_error)?;
            self.projection_dirty.set(true);
        }
        Ok(())
    }

    pub fn is_unchanged(
        &self,
        rel_path: &str,
        file_size: i64,
        mtime_ns: i64,
        stamp: Option<String>,
    ) -> Result<bool, String> {
        self.connection()
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM tracks WHERE rel_path=?1 AND file_size=?2 AND mtime_ns=?3 AND edit_stamp IS ?4
                              UNION ALL SELECT 1 FROM scan_failures WHERE rel_path=?1 AND file_size=?2 AND mtime_ns=?3)")
            .map_err(sql_error)?
            .query_row(params![rel_path, file_size, mtime_ns,stamp], |row| row.get(0))
            .map_err(sql_error)
    }

    pub fn touch_unchanged(&self, rel_path: &str) -> Result<(), String> {
        self.connection()
            .prepare_cached("INSERT OR IGNORE INTO unchanged VALUES (?1)")
            .map_err(sql_error)?
            .execute([rel_path])
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn upsert_track(&self, track: &IndexedTrack) -> Result<(), String> {
        self.invalidate_albums()?;
        let genres_json = serde_json::to_string(&track.genres)
            .map_err(|error| format!("Could not serialize indexed genres: {error}"))?;
        let artists_text = track.artists.join("\n");
        let genres_text = track.genres.join("\n");
        let year_text = track.year.map(|year| year.to_string()).unwrap_or_default();
        self.connection()
            .execute(
                r#"
                INSERT INTO tracks (
                    id, album_key, rel_path, title, artist, artists_text, album_artist, album,
                    year, year_text, track_no, disc_no, genres_json, genres_text, composer,
                    duration_ms, codec, container, sample_rate, bit_depth, channels, bitrate,
                    file_size, mtime_ns, artwork_key, added_at, scanned_at, compilation,
                    title_search, album_artist_search, album_search, composer_search,
                    codec_search, path_search, raw_album_artist,original_credit,edit_stamp,rating,labels,labels_search
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                    ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                    ?16, ?17, ?18, ?19, ?20, ?21, ?22,
                    ?23, ?24, ?25, ?26, ?27, ?28,
                    ?29, ?30, ?31, ?32, ?33, ?34, ?35,?36,?37,?38,?39,?40
                )
                ON CONFLICT(rel_path) DO UPDATE SET
                    id = excluded.id,
                    album_key = excluded.album_key,
                    title = excluded.title,
                    artist = excluded.artist,
                    artists_text = excluded.artists_text,
                    album_artist = excluded.album_artist,
                    album = excluded.album,
                    year = excluded.year,
                    year_text = excluded.year_text,
                    track_no = excluded.track_no,
                    disc_no = excluded.disc_no,
                    genres_json = excluded.genres_json,
                    genres_text = excluded.genres_text,
                    composer = excluded.composer,
                    duration_ms = excluded.duration_ms,
                    codec = excluded.codec,
                    container = excluded.container,
                    sample_rate = excluded.sample_rate,
                    bit_depth = excluded.bit_depth,
                    channels = excluded.channels,
                    bitrate = excluded.bitrate,
                    file_size = excluded.file_size,
                    mtime_ns = excluded.mtime_ns,
                    artwork_key = excluded.artwork_key,
                    scanned_at = excluded.scanned_at,
                    compilation = excluded.compilation,
                    title_search = excluded.title_search,
                    album_artist_search = excluded.album_artist_search,
                    album_search = excluded.album_search,
                    composer_search = excluded.composer_search,
                    codec_search = excluded.codec_search,
                    path_search = excluded.path_search,
                    raw_album_artist = excluded.raw_album_artist,original_credit=excluded.original_credit,edit_stamp=excluded.edit_stamp,rating=excluded.rating,labels=excluded.labels,labels_search=excluded.labels_search
                "#,
                params![
                    track.id.to_string(),
                    track.album_key.to_string(),
                    track.rel_path,
                    track.title,
                    track.artist,
                    artists_text,
                    track.album_artist,
                    track.album,
                    track.year,
                    year_text,
                    track.track_no,
                    track.disc_no,
                    genres_json,
                    genres_text,
                    track.composer,
                    track.duration_ms,
                    track.codec,
                    track.container,
                    track.sample_rate,
                    track.bit_depth,
                    track.channels,
                    track.bitrate,
                    track.file_size,
                    track.mtime_ns,
                    track.artwork_key,
                    self.marker,
                    self.marker,
                    track.compilation,
                    track.title.as_deref().map(comparison_key),
                    track.album_artist.as_deref().map(comparison_key),
                    track.album.as_deref().map(comparison_key),
                    track.composer.as_deref().map(comparison_key),
                    track.codec.as_deref().map(comparison_key),
                    comparison_key(&track.rel_path),
                    track.album_artist,&track.original_credit,&track.edit_stamp,track.rating,&track.labels,track.labels.as_deref().map(comparison_key),
                ],
            )
            .map_err(sql_error)?;
        self.clear_failure(&track.rel_path)
            .and_then(|_| self.replace_relations(track, &artists_text))
    }

    pub fn record_failure(
        &self,
        rel_path: &str,
        file_size: i64,
        mtime_ns: i64,
        message: &str,
    ) -> Result<(), String> {
        let message = truncate(message, 16 * 1024);
        self.connection()
            .execute(
                r#"
                INSERT INTO scan_failures (rel_path, file_size, mtime_ns, message, scanned_at)
                VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT(rel_path) DO UPDATE SET
                    file_size = excluded.file_size,
                    mtime_ns = excluded.mtime_ns,
                    message = excluded.message,
                    scanned_at = excluded.scanned_at
                "#,
                params![rel_path, file_size, mtime_ns, message, self.marker],
            )
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn remove_path(&self, rel_path: &str) -> Result<(), String> {
        self.invalidate_albums()?;
        self.connection()
            .execute("DELETE FROM tracks WHERE rel_path = ?1", [rel_path])
            .map_err(sql_error)?;
        self.connection()
            .execute("DELETE FROM scan_failures WHERE rel_path = ?1", [rel_path])
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn remove_path_prefix(&self, rel_path: &str) -> Result<bool, String> {
        const DELETE_TRACKS: &str =
              "DELETE FROM tracks WHERE (rel_path = ?1 OR substr(rel_path, 1, length(?1) + 1) = ?1 || '/') AND rel_path NOT IN unchanged";
        const DELETE_FAILURES: &str =
              "DELETE FROM scan_failures WHERE (rel_path = ?1 OR substr(rel_path, 1, length(?1) + 1) = ?1 || '/') AND rel_path NOT IN unchanged";
        let removed = self
            .connection()
            .execute(DELETE_TRACKS, [rel_path])
            .map_err(sql_error)?;
        let failures = self
            .connection()
            .execute(DELETE_FAILURES, [rel_path])
            .map_err(sql_error)?;
        if removed > 0 {
            self.invalidate_albums()?;
        }
        Ok(removed > 0 || failures > 0)
    }

    pub fn commit(mut self) -> Result<(), String> {
        let connection = self
            .connection
            .take()
            .ok_or_else(|| "Index scan connection is already closed".to_owned())?;
        connection.execute_batch("COMMIT;").map_err(sql_error)
    }

    pub fn finish(mut self) -> Result<bool, String> {
        let connection = self
            .connection
            .take()
            .ok_or_else(|| "Index scan connection is already closed".to_owned())?;
        let removed = connection
            .execute(
                "DELETE FROM tracks WHERE scanned_at != ?1 AND rel_path NOT IN unchanged",
                [self.marker],
            )
            .map_err(sql_error)?;
        connection
            .execute(
                "DELETE FROM scan_failures WHERE scanned_at != ?1 AND rel_path NOT IN unchanged",
                [self.marker],
            )
            .map_err(sql_error)?;
        if removed > 0 && !self.projection_dirty.get() {
            connection
                .execute(
                    "DELETE FROM index_metadata WHERE key = 'album_identity_projection'",
                    [],
                )
                .map_err(sql_error)?;
        }
        connection.execute_batch("COMMIT;").map_err(sql_error)?;
        Ok(removed > 0)
    }

    pub fn flush_batch(&self) -> Result<(), String> {
        self.connection()
            .execute_batch("COMMIT; BEGIN IMMEDIATE TRANSACTION;")
            .map_err(sql_error)
    }

    fn clear_failure(&self, rel_path: &str) -> Result<(), String> {
        self.connection()
            .execute("DELETE FROM scan_failures WHERE rel_path = ?1", [rel_path])
            .map_err(sql_error)?;
        Ok(())
    }

    fn replace_relations(&self, track: &IndexedTrack, artists_text: &str) -> Result<(), String> {
        let id = track.id.to_string();
        replace_artists(self.connection(), &id, artists_text)?;
        self.connection()
            .execute("DELETE FROM track_genres WHERE track_id = ?1", [&id])
            .map_err(sql_error)?;

        for (position, genre) in track.genres.iter().enumerate() {
            self.connection()
                .execute(
                    "INSERT INTO track_genres (track_id, genre, normalized_genre, position) VALUES (?1, ?2, ?3, ?4)",
                    params![id, genre, comparison_key(genre), i64::try_from(position).unwrap_or(i64::MAX)],
                )
                .map_err(sql_error)?;
        }
        Ok(())
    }

    fn connection(&self) -> &Connection {
        self.connection
            .as_ref()
            .expect("IndexScanSession methods require an open connection")
    }
}

fn replace_artists(connection: &Connection, id: &str, credits: &str) -> Result<(), String> {
    connection
        .prepare_cached("DELETE FROM track_artists WHERE track_id = ?1")
        .map_err(sql_error)?
        .execute([id])
        .map_err(sql_error)?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO track_artists (track_id, artist, normalized_artist, position) VALUES (?1, ?2, ?3, ?4)"
    ).map_err(sql_error)?;
    for (position, artist) in (0_i64..).zip(artist_names(credits)) {
        insert
            .execute(params![id, artist, comparison_key(artist), position])
            .map_err(sql_error)?;
    }
    Ok(())
}

fn migrate(connection: &mut Connection) -> Result<(), String> {
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(sql_error)?;
    if version > 7 {
        return Err(format!(
            "Local index schema version {version} is newer than Basis supports"
        ));
    }
    if version == 0 {
        let transaction = connection.transaction().map_err(sql_error)?;
        transaction
            .execute_batch(
                r#"
                CREATE TABLE tracks (
                    id TEXT PRIMARY KEY,
                    rel_path TEXT NOT NULL UNIQUE,
                    title TEXT,
                    artist TEXT,
                    album_artist TEXT,
                    album TEXT,
                    year INTEGER,
                    track_no INTEGER,
                    disc_no INTEGER,
                    genres_json TEXT NOT NULL,
                    composer TEXT,
                    duration_ms INTEGER,
                    codec TEXT,
                    container TEXT,
                    sample_rate INTEGER,
                    bit_depth INTEGER,
                    channels INTEGER,
                    bitrate INTEGER,
                    file_size INTEGER NOT NULL,
                    mtime_ns INTEGER NOT NULL,
                    artwork_key TEXT,
                    added_at INTEGER NOT NULL,
                    scanned_at INTEGER NOT NULL
                );
                CREATE INDEX idx_tracks_album ON tracks(album_artist, album, disc_no, track_no);
                CREATE INDEX idx_tracks_artist ON tracks(artist);
                CREATE INDEX idx_tracks_year ON tracks(year);
                CREATE INDEX idx_tracks_rel_path ON tracks(rel_path);
                CREATE TABLE scan_failures (
                    rel_path TEXT PRIMARY KEY,
                    file_size INTEGER NOT NULL,
                    mtime_ns INTEGER NOT NULL,
                    message TEXT NOT NULL,
                    scanned_at INTEGER NOT NULL
                );
                PRAGMA user_version = 1;
                "#,
            )
            .map_err(sql_error)?;
        transaction.commit().map_err(sql_error)?;
    }
    if version < 2 {
        let transaction = connection.transaction().map_err(sql_error)?;
        transaction
            .execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS track_artists (
                    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
                    artist TEXT NOT NULL,
                    normalized_artist TEXT NOT NULL,
                    position INTEGER NOT NULL,
                    PRIMARY KEY (track_id, position)
                );
                CREATE INDEX IF NOT EXISTS idx_track_artists_normalized ON track_artists(normalized_artist);
                CREATE TABLE IF NOT EXISTS track_genres (
                    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
                    genre TEXT NOT NULL,
                    normalized_genre TEXT NOT NULL,
                    position INTEGER NOT NULL,
                    PRIMARY KEY (track_id, position)
                );
                CREATE INDEX IF NOT EXISTS idx_track_genres_normalized ON track_genres(normalized_genre);
                PRAGMA user_version = 2;
                "#,
            )
            .map_err(sql_error)?;
        transaction.commit().map_err(sql_error)?;
    }
    if version < 3 {
        let transaction = connection.transaction().map_err(sql_error)?;
        transaction
            .execute_batch(
                r#"
                ALTER TABLE tracks ADD COLUMN album_key TEXT NOT NULL DEFAULT '';
                ALTER TABLE tracks ADD COLUMN artists_text TEXT NOT NULL DEFAULT '';
                ALTER TABLE tracks ADD COLUMN genres_text TEXT NOT NULL DEFAULT '';
                ALTER TABLE tracks ADD COLUMN year_text TEXT NOT NULL DEFAULT '';
                ALTER TABLE tracks ADD COLUMN compilation INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE tracks ADD COLUMN title_search TEXT;
                ALTER TABLE tracks ADD COLUMN album_artist_search TEXT;
                ALTER TABLE tracks ADD COLUMN album_search TEXT;
                ALTER TABLE tracks ADD COLUMN composer_search TEXT;
                ALTER TABLE tracks ADD COLUMN codec_search TEXT;
                ALTER TABLE tracks ADD COLUMN path_search TEXT NOT NULL DEFAULT '';
                ALTER TABLE tracks ADD COLUMN last_played INTEGER;
                ALTER TABLE tracks ADD COLUMN play_count INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE tracks ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;

                UPDATE tracks SET
                    artists_text = COALESCE(artist, ''),
                    genres_text = genres_json,
                    year_text = COALESCE(CAST(year AS TEXT), ''),
                    title_search = LOWER(title),
                    album_artist_search = LOWER(album_artist),
                    album_search = LOWER(album),
                    composer_search = LOWER(composer),
                    codec_search = LOWER(codec),
                    path_search = LOWER(rel_path),
                    mtime_ns = -1;

                CREATE VIRTUAL TABLE tracks_fts USING fts5(
                    title,
                    artists_text,
                    album_artist,
                    album,
                    year_text,
                    genres_text,
                    composer,
                    codec,
                    rel_path,
                    content = 'tracks',
                    content_rowid = 'rowid',
                    tokenize = 'unicode61 remove_diacritics 2'
                );

                CREATE TRIGGER tracks_fts_insert AFTER INSERT ON tracks BEGIN
                    INSERT INTO tracks_fts(
                        rowid, title, artists_text, album_artist, album, year_text,
                        genres_text, composer, codec, rel_path
                    ) VALUES (
                        new.rowid, new.title, new.artists_text, new.album_artist, new.album,
                        new.year_text, new.genres_text, new.composer, new.codec, new.rel_path
                    );
                END;

                CREATE TRIGGER tracks_fts_delete AFTER DELETE ON tracks BEGIN
                    INSERT INTO tracks_fts(
                        tracks_fts, rowid, title, artists_text, album_artist, album,
                        year_text, genres_text, composer, codec, rel_path
                    ) VALUES (
                        'delete', old.rowid, old.title, old.artists_text, old.album_artist,
                        old.album, old.year_text, old.genres_text, old.composer, old.codec,
                        old.rel_path
                    );
                END;

                CREATE TRIGGER tracks_fts_update AFTER UPDATE OF
                    title, artists_text, album_artist, album, year_text,
                    genres_text, composer, codec, rel_path
                ON tracks BEGIN
                    INSERT INTO tracks_fts(
                        tracks_fts, rowid, title, artists_text, album_artist, album,
                        year_text, genres_text, composer, codec, rel_path
                    ) VALUES (
                        'delete', old.rowid, old.title, old.artists_text, old.album_artist,
                        old.album, old.year_text, old.genres_text, old.composer, old.codec,
                        old.rel_path
                    );
                    INSERT INTO tracks_fts(
                        rowid, title, artists_text, album_artist, album, year_text,
                        genres_text, composer, codec, rel_path
                    ) VALUES (
                        new.rowid, new.title, new.artists_text, new.album_artist, new.album,
                        new.year_text, new.genres_text, new.composer, new.codec, new.rel_path
                    );
                END;

                INSERT INTO tracks_fts(tracks_fts) VALUES ('rebuild');
                PRAGMA user_version = 3;
                "#,
            )
            .map_err(sql_error)?;
        transaction.commit().map_err(sql_error)?;
    }
    if version < 4 {
        let transaction = connection.transaction().map_err(sql_error)?;
        transaction
            .execute_batch(
                r#"
                ALTER TABLE tracks ADD COLUMN raw_album_artist TEXT;
                UPDATE tracks SET raw_album_artist = album_artist;
                CREATE TABLE IF NOT EXISTS index_metadata (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                PRAGMA user_version = 4;
                "#,
            )
            .map_err(sql_error)?;
        transaction.commit().map_err(sql_error)?;
    }
    if version < 5 {
        let transaction = connection.transaction().map_err(sql_error)?;
        transaction
            .execute_batch(
                "ALTER TABLE tracks ADD COLUMN last_recent INTEGER;
             UPDATE tracks SET last_recent=last_played WHERE last_played IS NOT NULL;
             PRAGMA user_version = 5;",
            )
            .map_err(sql_error)?;
        transaction.commit().map_err(sql_error)?;
    }
    if version < 6 {
        let tx = connection.transaction().map_err(sql_error)?;
        tx.execute_batch(
            "ALTER TABLE tracks ADD COLUMN original_credit TEXT;
        ALTER TABLE tracks ADD COLUMN edit_stamp TEXT; PRAGMA user_version=6;",
        )
        .map_err(sql_error)?;
        tx.commit().map_err(sql_error)?;
    }
    if version < 7 {
        let tx = connection.transaction().map_err(sql_error)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS indexed_plays (event_id TEXT PRIMARY KEY, rel_path TEXT NOT NULL, played_at INTEGER NOT NULL);
ALTER TABLE indexed_plays ADD COLUMN seconds REAL NOT NULL DEFAULT 0;
ALTER TABLE indexed_plays ADD COLUMN skipped INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tracks ADD COLUMN rating INTEGER; ALTER TABLE tracks ADD COLUMN labels TEXT; ALTER TABLE tracks ADD COLUMN labels_search TEXT; PRAGMA user_version=7;").map_err(sql_error)?;
        tx.commit().map_err(sql_error)?;
    }
    connection
        .execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS indexed_plays (
                event_id TEXT PRIMARY KEY, rel_path TEXT NOT NULL, played_at INTEGER NOT NULL,seconds REAL NOT NULL DEFAULT 0,skipped INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_artwork_source ON tracks(artwork_key) WHERE artwork_key IS NOT NULL;
            -- Keep a small hint when either a watcher or a full scan prunes a path.
            -- The portable state, not this table, owns accepted matches.
            CREATE TABLE IF NOT EXISTS missing_tracks (
                path TEXT PRIMARY KEY, title TEXT, artist TEXT, album TEXT,
                original_credit TEXT, duration_ms INTEGER, file_size INTEGER, mtime_ns INTEGER,
                disc_no INTEGER, track_no INTEGER, missing_at_ms INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS replay_gain (
              path TEXT PRIMARY KEY, size INTEGER NOT NULL, modified INTEGER NOT NULL,
              album_key TEXT NOT NULL, track_gain REAL, track_peak REAL, album_gain REAL, album_peak REAL
            ) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS idx_gain_album ON replay_gain(album_key);
            CREATE INDEX IF NOT EXISTS idx_gain_tracks ON tracks(album_key,rel_path);
            CREATE TRIGGER IF NOT EXISTS gain_remove AFTER DELETE ON tracks BEGIN
              DELETE FROM replay_gain WHERE album_key=OLD.album_key;
            END;
            CREATE TRIGGER IF NOT EXISTS gain_change AFTER UPDATE OF file_size,mtime_ns,album_key,rel_path ON tracks
              WHEN OLD.file_size!=NEW.file_size OR OLD.mtime_ns!=NEW.mtime_ns OR OLD.album_key!=NEW.album_key OR OLD.rel_path!=NEW.rel_path BEGIN
              DELETE FROM replay_gain WHERE album_key IN (OLD.album_key, NEW.album_key);
            END;
            CREATE TRIGGER IF NOT EXISTS gain_insert AFTER INSERT ON tracks BEGIN
              DELETE FROM replay_gain WHERE album_key=NEW.album_key;
            END;
            CREATE TABLE IF NOT EXISTS field_types(id TEXT PRIMARY KEY,kind TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS field_values(
              path TEXT NOT NULL, field TEXT NOT NULL, position INTEGER NOT NULL,
              value NOT NULL, display TEXT NOT NULL, PRIMARY KEY(path,field,position)
            ) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS idx_move_size ON tracks(file_size);
            CREATE INDEX IF NOT EXISTS idx_relink_title_duration ON tracks(title_search,duration_ms)
              WHERE title_search IS NOT NULL;
            CREATE TRIGGER IF NOT EXISTS forget_returned AFTER INSERT ON tracks BEGIN
              DELETE FROM missing_tracks WHERE path=NEW.rel_path;
            END;
            CREATE INDEX IF NOT EXISTS idx_plays_time ON indexed_plays(played_at DESC, event_id DESC);
            CREATE TABLE IF NOT EXISTS index_metadata (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )
        .map_err(sql_error)?;
    // Upgrade the disposable move hints without resetting existing candidates.
    let tx = connection.transaction().map_err(sql_error)?;
    let dated: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('missing_tracks') WHERE name='missing_at_ms')",
        [], |row| row.get(0)
    ).map_err(sql_error)?;
    if !dated {
        tx.execute_batch(
            "ALTER TABLE missing_tracks ADD COLUMN missing_at_ms INTEGER NOT NULL DEFAULT 0;
            DROP TRIGGER IF EXISTS remember_missing;",
        )
        .map_err(sql_error)?;
    }
    tx.execute_batch(
        "CREATE TRIGGER IF NOT EXISTS remember_missing BEFORE DELETE ON tracks BEGIN
           INSERT OR REPLACE INTO missing_tracks VALUES (
             OLD.rel_path, OLD.title, OLD.artist, OLD.album, OLD.original_credit, OLD.duration_ms,
             OLD.file_size, OLD.mtime_ns, OLD.disc_no, OLD.track_no,
             CAST(round(unixepoch('subsec') * 1000) AS INTEGER)
           );
         END;",
    )
    .map_err(sql_error)?;
    tx.commit().map_err(sql_error)?;
    Ok(())
}

fn sql_error(error: rusqlite::Error) -> String {
    format!("Local index error: {error}")
}

#[cfg(windows)]
#[test]
fn long_library_paths_support_index_reopen_and_atomic_session_replacement() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("a".repeat(125)).join("b".repeat(124));
    let path = folder.join("index.sqlite3");
    let db = IndexDatabase::open(path.clone()).unwrap();
    let writer = db.connect().unwrap();
    writer
        .execute(
            "INSERT INTO index_metadata(key, value) VALUES ('test', 'ok')",
            [],
        )
        .unwrap();
    let reopened = IndexDatabase::open(path).unwrap();
    let value: String = reopened
        .connect()
        .unwrap()
        .query_row(
            "SELECT value FROM index_metadata WHERE key='test'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(value, "ok");
    let progress = folder.join("session.progress.json");
    for data in [b"1", b"2"] {
        crate::portable::workspace::write_atomic_bytes(&progress, data).unwrap();
        assert_eq!(fs::read(&progress).unwrap(), data);
    }
}

#[test]
fn v4_upgrade_keeps_existing_plays_in_recents() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE tracks(last_played INTEGER, play_count INTEGER,artwork_key TEXT,file_size INTEGER,album_key TEXT,rel_path TEXT,mtime_ns INTEGER,title_search TEXT,duration_ms INTEGER);
        INSERT INTO tracks(last_played,play_count) VALUES (123456789,2),(NULL,0);
        PRAGMA user_version = 4;",
    )
    .unwrap();
    migrate(&mut db).unwrap();
    migrate(&mut db).unwrap();
    let row: (i64, i64, i64) = db
        .query_row(
            "SELECT count(last_recent),max(last_recent),sum(play_count) FROM tracks",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(row, (1, 123456789, 2));
}

fn truncate(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}
