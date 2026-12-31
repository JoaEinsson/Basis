use std::collections::BTreeMap;

use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension, Row};
use uuid::Uuid;

use crate::domain::{
    metadata::{artist_key, artist_names, comparison_key},
    playlist::{ResolvedPlaylistItem, StaticPlaylistItem, TrackHint},
    query::{
        built_in_views, parse_query, validate_expr, AlbumDetailDto, AlbumDto, ArtistDetailDto,
        ArtistDto, EntityKind, Expr, FolderDto, GenreDto, GlobalSearchResults, NamedSearchResult,
        QueryField, QueryItems, QueryOperator, QueryPage, QueryRequest, QuerySort, QueryValue,
        SearchRequest, SortDirection, TrackDto,
    },
};

use super::db::IndexDatabase;

#[path = "insights.rs"]
mod insights;
pub use insights::{HistoryCursor, LibraryReport, ReportKind};
#[path = "discovery.rs"]
mod discovery;
pub use discovery::{Discovery, Mix};

const DEFAULT_PAGE_SIZE: u32 = 100;
const MAX_PAGE_SIZE: u32 = 500;
const MAX_SEARCH_SECTION_SIZE: u32 = 50;

impl IndexDatabase {
    pub fn track_destinations(
        &self,
        id: Uuid,
        library_id: Uuid,
    ) -> Result<crate::domain::desktop::TrackDestinations, String> {
        let track = self
            .tracks_by_ids(&[id])?
            .into_iter()
            .next()
            .ok_or("Track unavailable")?;
        let connection = self.connect()?;
        let album: String = connection
            .query_row(
                "SELECT album_key FROM tracks WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        Ok(crate::domain::desktop::TrackDestinations {
            album_key: Uuid::parse_str(&album).ok(),
            artists: track
                .artists
                .iter()
                .filter(|a| !a.trim().is_empty())
                .map(|a| (a.clone(), artist_key(library_id, a)))
                .collect(),
            artist_key: track
                .artists
                .first()
                .map(|artist| artist_key(library_id, artist)),
            folder: track
                .rel_path
                .rsplit_once('/')
                .map(|(folder, _)| folder)
                .unwrap_or("")
                .to_owned(),
        })
    }
    pub fn tracks_by_ids(&self, ids: &[Uuid]) -> Result<Vec<TrackDto>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(&format!("{} WHERE t.id = ?1", track_select()))
            .map_err(sql_error)?;
        let mut tracks = Vec::with_capacity(ids.len());
        for id in ids {
            let track = statement
                .query_row([id.to_string()], map_track)
                .optional()
                .map_err(sql_error)?
                .ok_or_else(|| format!("Track {id} is no longer in the local index"))?;
            tracks.push(track);
        }
        Ok(tracks)
    }

    pub(crate) fn open_path_on(
        db: &Connection,
        path: &str,
        folder: bool,
        remaining: usize,
    ) -> Result<Vec<TrackDto>, String> {
        let mut values = Vec::new();
        let filter = if !folder {
            values.push(Value::Text(path.to_owned()));
            "WHERE t.rel_path = ?"
        } else if path.is_empty() {
            ""
        } else {
            // Binary collation: '/' is immediately followed by '0'. This
            // range uses the path index and treats '%' and '_' literally.
            values.extend([
                Value::Text(format!("{path}/")),
                Value::Text(format!("{path}0")),
            ]);
            "WHERE t.rel_path >= ? AND t.rel_path < ?"
        };
        let mut stmt = db
            .prepare_cached(&format!(
                "{} {filter} ORDER BY t.rel_path LIMIT ?",
                track_select()
            ))
            .map_err(sql_error)?;
        values.push(Value::Integer(remaining as i64 + 1));
        let rows = stmt
            .query_map(params_from_iter(values), map_track)
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        Ok(rows)
    }
    pub fn tracks_by_paths(&self, paths: &[String]) -> Result<Vec<Option<TrackDto>>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(&format!("{} WHERE t.rel_path = ?1", track_select()))
            .map_err(sql_error)?;
        paths
            .iter()
            .map(|path| {
                statement
                    .query_row([path], map_track)
                    .optional()
                    .map_err(sql_error)
            })
            .collect()
    }

    // An import may refer to the same file thousands of times. Project only
    // portable hints and let the caller bound the preview as rows arrive.
    pub(crate) fn playlist_hints(
        &self,
        paths: impl IntoIterator<Item = Option<String>>,
        mut visit: impl FnMut(usize, StaticPlaylistItem) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut db = self.connect()?;
        let tx = db.transaction().map_err(sql_error)?;
        let mut stmt = tx.prepare(
            "SELECT title,artist,album,duration_ms,disc_no,track_no FROM tracks WHERE rel_path=?1",
        ).map_err(sql_error)?;
        for (index, path) in paths.into_iter().enumerate() {
            let Some(path) = path else { continue };
            let hint = stmt
                .query_row([&path], |row| {
                    Ok(TrackHint {
                        title: row.get(0)?,
                        artist: row.get(1)?,
                        album: row.get(2)?,
                        duration_ms: optional_f64(row.get(3)?),
                        disc_no: optional_u32(row.get(4)?),
                        track_no: optional_u32(row.get(5)?),
                    })
                })
                .optional()
                .map_err(sql_error)?;
            if let Some(hint) = hint {
                visit(
                    index,
                    StaticPlaylistItem {
                        path,
                        hint,
                        cue_ms: None,
                        cue_end_ms: None,
                    },
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn resolve_static_playlist(
        &self,
        items: &[StaticPlaylistItem],
    ) -> Result<Vec<ResolvedPlaylistItem>, String> {
        // Resolve paths and suggestions against one snapshot, even during a scan.
        let mut db = self.connect()?;
        let tx = db.transaction().map_err(sql_error)?;
        let mut by_path = tx
            .prepare(&format!("{} WHERE t.rel_path = ?1", track_select()))
            .map_err(sql_error)?;
        items
            .iter()
            .map(|item| {
                let track = by_path
                    .query_row([&item.path], map_track)
                    .optional()
                    .map_err(sql_error)?;
                let suggested_path = if track.is_none() {
                    Self::unique_relink_on(&tx, &item.hint)?
                } else {
                    None
                };
                Ok(ResolvedPlaylistItem {
                    item: item.clone(),
                    track,
                    suggested_path,
                })
            })
            .collect()
    }

    pub(crate) fn unique_relink_on(
        connection: &Connection,
        hint: &TrackHint,
    ) -> Result<Option<String>, String> {
        let mut paths = Self::relink_on(connection, hint)?;
        Ok(if paths.len() == 1 { paths.pop() } else { None })
    }

    pub(crate) fn relink_on(
        connection: &Connection,
        hint: &TrackHint,
    ) -> Result<Vec<String>, String> {
        hint.validate()?;
        let (Some(title), Some(artist), Some(album), Some(duration_ms)) = (
            hint.title.as_deref(),
            hint.artist.as_deref(),
            hint.album.as_deref(),
            hint.duration_ms,
        ) else {
            return Ok(Vec::new());
        };
        let mut statement = connection.prepare_cached(
            "SELECT t.rel_path FROM tracks t
             WHERE t.title_search = ?1 AND t.album_search = ?2
               AND (EXISTS (SELECT 1 FROM track_artists ta
                           WHERE ta.track_id = t.id AND ta.position = 0 AND ta.normalized_artist = ?3)
                    OR (t.container='m4a' AND instr(t.artist,'/')>0 AND t.artist=?8))
               AND t.duration_ms BETWEEN ?4 AND ?5
               AND (?6 IS NULL OR t.disc_no = ?6) AND (?7 IS NULL OR t.track_no = ?7)
             ORDER BY t.rel_path LIMIT 2",
        ).map_err(sql_error)?;
        let candidates = statement
            .query_map(
                rusqlite::params![
                    comparison_key(title),
                    comparison_key(album),
                    comparison_key(artist_names(artist).first().copied().unwrap_or(artist)),
                    duration_ms - 2_000.0,
                    duration_ms + 2_000.0,
                    hint.disc_no,
                    hint.track_no,
                    artist,
                ],
                |row| row.get(0),
            )
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        Ok(candidates)
    }

    pub fn execute_query(
        &self,
        library_id: Uuid,
        request: QueryRequest,
    ) -> Result<QueryPage, String> {
        Self::execute_on(&self.connect()?, library_id, request)
    }

    fn execute_on(
        connection: &Connection,
        library_id: Uuid,
        request: QueryRequest,
    ) -> Result<QueryPage, String> {
        validate_expr(&request.query)?;
        super::fields::validate_fields(connection, &request.query, &request.sort)?;
        let page_size = normalized_page_size(request.page_size);
        match request.entity {
            EntityKind::Track => Self::query_tracks(connection, request, page_size),
            EntityKind::Album => Self::query_albums(connection, request, page_size),
            EntityKind::Artist => Self::query_artists(connection, library_id, request, page_size),
            EntityKind::Folder => Self::query_folders(connection, request, page_size),
            EntityKind::Genre => Self::query_genres(connection, request, page_size),
        }
    }

    pub fn album_detail(&self, album_key: Uuid) -> Result<Option<AlbumDetailDto>, String> {
        let connection = self.connect()?;
        let album = query_album_by_key(&connection, album_key)?;
        let Some(album) = album else {
            return Ok(None);
        };
        let mut statement = connection
            .prepare(&format!(
                "{} WHERE t.album_key = ?1 ORDER BY COALESCE(NULLIF(t.disc_no, 0), 1), COALESCE(t.track_no, 0), t.rel_path",
                track_select()
            ))
            .map_err(sql_error)?;
        let tracks = statement
            .query_map([album_key.to_string()], map_track)
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        Ok(Some(AlbumDetailDto { album, tracks }))
    }

    pub fn artist_detail(
        &self,
        library_id: Uuid,
        requested_key: Uuid,
    ) -> Result<Option<ArtistDetailDto>, String> {
        let connection = self.connect()?;
        let Some((normalized_artist, display_name)) =
            find_artist_identity(&connection, library_id, requested_key)?
        else {
            return Ok(None);
        };
        let expression = Expr::Predicate {
            field: QueryField::Artist,
            op: QueryOperator::Eq,
            value: QueryValue::Text(display_name.clone()),
        };
        let artist =
            query_artist_summary(&connection, library_id, &normalized_artist, &display_name)?;
        let albums_page = Self::execute_on(
            &connection,
            library_id,
            QueryRequest {
                entity: EntityKind::Album,
                query: expression.clone(),
                sort: vec![QuerySort {
                    field: QueryField::Year,
                    direction: SortDirection::Asc,
                }],
                page: 0,
                page_size: MAX_PAGE_SIZE,
            },
        )?;
        let tracks_page = Self::execute_on(
            &connection,
            library_id,
            QueryRequest {
                entity: EntityKind::Track,
                query: expression,
                sort: vec![
                    QuerySort {
                        field: QueryField::Album,
                        direction: SortDirection::Asc,
                    },
                    QuerySort {
                        field: QueryField::Disc,
                        direction: SortDirection::Asc,
                    },
                    QuerySort {
                        field: QueryField::Track,
                        direction: SortDirection::Asc,
                    },
                ],
                page: 0,
                page_size: MAX_PAGE_SIZE,
            },
        )?;
        let QueryItems::Albums(albums) = albums_page.items else {
            return Err("Album query returned an unexpected entity kind".to_owned());
        };
        let QueryItems::Tracks(tracks) = tracks_page.items else {
            return Err("Track query returned an unexpected entity kind".to_owned());
        };
        Ok(Some(ArtistDetailDto {
            artist,
            albums,
            tracks,
        }))
    }

    #[cfg(test)]
    pub fn global_search(
        &self,
        library_id: Uuid,
        request: SearchRequest,
    ) -> Result<GlobalSearchResults, String> {
        self.search_while(library_id, request, || true)
    }

    pub fn search_while(
        &self,
        library_id: Uuid,
        request: SearchRequest,
        current: impl Fn() -> bool,
    ) -> Result<GlobalSearchResults, String> {
        let query = parse_query(&request.input)?;
        let connection = self.connect()?;
        let run = |library_id, request| {
            if !current() {
                return Err("Search superseded".to_owned());
            }
            Self::execute_on(&connection, library_id, request)
        };
        let limit = request.limit_per_section.clamp(1, MAX_SEARCH_SECTION_SIZE);
        let candidate_limit = limit.saturating_mul(4).min(MAX_PAGE_SIZE);

        let mut tracks = take_tracks(run(
            library_id,
            search_query_request(EntityKind::Track, &query, candidate_limit),
        )?)?;
        let mut albums = take_albums(run(
            library_id,
            search_query_request(EntityKind::Album, &query, candidate_limit),
        )?)?;
        let mut artists = take_artists(run(
            library_id,
            search_query_request(EntityKind::Artist, &query, candidate_limit),
        )?)?;
        let mut folders = take_folders(run(
            library_id,
            search_query_request(EntityKind::Folder, &query, candidate_limit),
        )?)?;
        let mut genres = take_genres(run(
            library_id,
            search_query_request(EntityKind::Genre, &query, candidate_limit),
        )?)?;

        rank_tracks(&request.input, &mut tracks);
        rank_albums(&request.input, &mut albums);
        rank_artists(&request.input, &mut artists);
        rank_folders(&request.input, &mut folders);
        rank_genres(&request.input, &mut genres);
        truncate_to(&mut tracks, limit);
        truncate_to(&mut albums, limit);
        truncate_to(&mut artists, limit);
        truncate_to(&mut folders, limit);
        truncate_to(&mut genres, limit);

        let input_key = comparison_key(&request.input);
        let views = if is_simple_text_query(&query) {
            built_in_views()
                .into_iter()
                .filter(|view| comparison_key(&view.name).contains(&input_key))
                .take(usize::try_from(limit).unwrap_or(usize::MAX))
                .map(|view| NamedSearchResult {
                    id: view.id,
                    name: view.name,
                    kind: "view".to_owned(),
                })
                .collect()
        } else {
            Vec::new()
        };

        Ok(GlobalSearchResults {
            query,
            artists,
            albums,
            tracks,
            folders,
            genres,
            playlists: Vec::new(),
            views,
        })
    }

    fn track_query(request: &QueryRequest) -> Result<(String, Vec<Value>), String> {
        validate_sort(EntityKind::Track, &request.sort)?;
        validate_expr(&request.query)?;
        let rank_query = if request.sort.is_empty() {
            fts_rank_query(&request.query)
        } else {
            None
        };
        let ranked = rank_query.is_some();
        let mut parameters = Vec::new();
        // Pure text predicates share a single FTS cursor for matching and BM25.
        // A correlated MATCH per row recomputed corpus statistics for every hit.
        let filter = if let Some(rank_query) = rank_query {
            parameters.push(Value::Text(rank_query));
            "JOIN tracks_fts ON tracks_fts.rowid = t.rowid WHERE tracks_fts MATCH ?".to_owned()
        } else {
            format!("WHERE {}", compile_node(&request.query, &mut parameters)?)
        };

        let order = track_order(&request.sort, ranked, &mut parameters);
        Ok((format!("{filter} ORDER BY {order}"), parameters))
    }

    pub fn playlist_exceeds(&self, query: &Expr, limit: usize) -> Result<bool, String> {
        let mut filter = compile_expression(query)?;
        filter.parameters.push(Value::Integer(limit as i64));
        let db = self.connect()?;
        super::fields::validate_fields(&db, query, &[])?;
        db.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM tracks t WHERE {} LIMIT 1 OFFSET ?)",
                filter.sql
            ),
            params_from_iter(filter.parameters),
            |row| row.get(0),
        )
        .map_err(sql_error)
    }

    pub fn playlist_ids(&self, request: &QueryRequest, limit: usize) -> Result<Vec<Uuid>, String> {
        self.playlist_column(request, limit, |row| {
            Uuid::parse_str(&row.get::<_, String>(0)?).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })
    }

    pub(crate) fn playlist_paths(
        &self,
        request: &QueryRequest,
        limit: usize,
    ) -> Result<Vec<String>, String> {
        self.playlist_column(request, limit, |row| row.get(1))
    }

    fn playlist_column<T>(
        &self,
        request: &QueryRequest,
        limit: usize,
        read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, String> {
        let (query, mut params) = Self::track_query(request)?;
        params.push(Value::Integer(limit as i64));
        let db = self.connect()?;
        super::fields::validate_fields(&db, &request.query, &request.sort)?;
        let mut stmt = db
            .prepare(&format!(
                "SELECT t.id,t.rel_path FROM tracks t {query} LIMIT ?"
            ))
            .map_err(sql_error)?;
        let rows = stmt
            .query_map(params_from_iter(params), read)
            .map_err(sql_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(sql_error)
    }

    fn query_tracks(
        connection: &Connection,
        request: QueryRequest,
        page_size: u32,
    ) -> Result<QueryPage, String> {
        let (query, mut parameters) = Self::track_query(&request)?;
        let (limit, offset) = page_window(request.page, page_size);
        parameters.push(Value::Integer(limit));
        parameters.push(Value::Integer(offset));
        let sql = format!("{} {query} LIMIT ? OFFSET ?", track_select());
        let mut statement = connection.prepare(&sql).map_err(sql_error)?;
        let mut tracks = statement
            .query_map(params_from_iter(parameters), map_track)
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        let has_more = tracks.len() > usize::try_from(page_size).unwrap_or(usize::MAX);
        if has_more {
            tracks.pop();
        }
        super::fields::attach_values(connection, &mut tracks)?;
        Ok(QueryPage {
            entity: EntityKind::Track,
            page: request.page,
            page_size,
            has_more,
            items: QueryItems::Tracks(tracks),
        })
    }

    fn query_albums(
        connection: &Connection,
        request: QueryRequest,
        page_size: u32,
    ) -> Result<QueryPage, String> {
        validate_sort(EntityKind::Album, &request.sort)?;
        let compiled = compile_expression(&request.query)?;
        let mut parameters = compiled.parameters;
        let order = album_order(&request.sort);
        let (limit, offset) = page_window(request.page, page_size);
        parameters.push(Value::Integer(limit));
        parameters.push(Value::Integer(offset));
        let sql = format!(
            r#"
            SELECT
                t.album_key,
                COALESCE(MIN(t.album), 'Unknown Album') AS title,
                CASE
                    WHEN MAX(t.compilation) = 1 THEN 'Various Artists'
                    ELSE COALESCE(MIN(t.album_artist), MIN(t.artist), 'Unknown Artist')
                END AS album_artist,
                MIN(t.year) AS year,
                COUNT(*) AS track_count,
                COALESCE(SUM(t.duration_ms), 0) AS duration_ms,
                MIN(t.artwork_key) AS artwork_key,
                MAX(CASE WHEN t.album IS NULL THEN 1 ELSE 0 END) AS unknown,
                MIN(t.rel_path) AS stable_path
            FROM tracks t
            WHERE {}
            GROUP BY t.album_key
            ORDER BY {}
            LIMIT ? OFFSET ?
            "#,
            compiled.sql, order
        );
        let mut statement = connection.prepare(&sql).map_err(sql_error)?;
        let mut albums = statement
            .query_map(params_from_iter(parameters), map_album)
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        let has_more = albums.len() > usize::try_from(page_size).unwrap_or(usize::MAX);
        if has_more {
            albums.pop();
        }
        Ok(QueryPage {
            entity: EntityKind::Album,
            page: request.page,
            page_size,
            has_more,
            items: QueryItems::Albums(albums),
        })
    }

    fn query_artists(
        connection: &Connection,
        library_id: Uuid,
        request: QueryRequest,
        page_size: u32,
    ) -> Result<QueryPage, String> {
        validate_sort(EntityKind::Artist, &request.sort)?;
        let compiled = compile_expression(&request.query)?;
        let mut parameters = compiled.parameters;
        let order = artist_order(&request.sort);
        let (limit, offset) = page_window(request.page, page_size);
        parameters.push(Value::Integer(limit));
        parameters.push(Value::Integer(offset));
        let sql = format!(
            r#"
            WITH matching AS (
                SELECT t.id, t.album_key
                FROM tracks t
                WHERE {}
            )
            SELECT
                ta.normalized_artist,
                MIN(ta.artist) AS name,
                COUNT(DISTINCT ta.track_id) AS track_count,
                COUNT(DISTINCT matching.album_key) AS album_count
            FROM track_artists ta
            JOIN matching ON matching.id = ta.track_id
            GROUP BY ta.normalized_artist
            ORDER BY {}
            LIMIT ? OFFSET ?
            "#,
            compiled.sql, order
        );
        let mut statement = connection.prepare(&sql).map_err(sql_error)?;
        let mut artists = statement
            .query_map(params_from_iter(parameters), |row| {
                let name = row.get::<_, String>(1)?;
                Ok(ArtistDto {
                    artist_key: artist_key(library_id, &name),
                    name,
                    track_count: ui_count(row.get::<_, i64>(2)?),
                    album_count: ui_count(row.get::<_, i64>(3)?),
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        let has_more = artists.len() > usize::try_from(page_size).unwrap_or(usize::MAX);
        if has_more {
            artists.pop();
        }
        Ok(QueryPage {
            entity: EntityKind::Artist,
            page: request.page,
            page_size,
            has_more,
            items: QueryItems::Artists(artists),
        })
    }

    fn query_folders(
        connection: &Connection,
        request: QueryRequest,
        page_size: u32,
    ) -> Result<QueryPage, String> {
        validate_sort(EntityKind::Folder, &request.sort)?;
        let compiled = compile_expression(&request.query)?;
        let sql = format!("SELECT t.rel_path FROM tracks t WHERE {}", compiled.sql);
        let mut statement = connection.prepare(&sql).map_err(sql_error)?;
        let mut paths = statement
            .query(params_from_iter(compiled.parameters))
            .map_err(sql_error)?;
        let mut counts = BTreeMap::<String, u32>::new();
        while let Some(row) = paths.next().map_err(sql_error)? {
            let path = row
                .get_ref(0)
                .map_err(sql_error)?
                .as_str()
                .map_err(|e| e.to_string())?;
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            if let Some(count) = counts.get_mut(folder) {
                *count = count.saturating_add(1);
            } else {
                counts.insert(folder.to_owned(), 1);
            }
        }
        let mut folders = counts
            .into_iter()
            .map(|(path, track_count)| FolderDto {
                name: path
                    .rsplit_once('/')
                    .map_or_else(|| path.clone(), |(_, name)| name.to_owned()),
                path,
                track_count,
            })
            .collect::<Vec<_>>();
        sort_folders(&mut folders, &request.sort);
        let (folders, has_more) = paginate_vec(folders, request.page, page_size);
        Ok(QueryPage {
            entity: EntityKind::Folder,
            page: request.page,
            page_size,
            has_more,
            items: QueryItems::Folders(folders),
        })
    }

    fn query_genres(
        connection: &Connection,
        request: QueryRequest,
        page_size: u32,
    ) -> Result<QueryPage, String> {
        validate_sort(EntityKind::Genre, &request.sort)?;
        let compiled = compile_expression(&request.query)?;
        let mut parameters = compiled.parameters;
        let (limit, offset) = page_window(request.page, page_size);
        parameters.push(Value::Integer(limit));
        parameters.push(Value::Integer(offset));
        let direction = request
            .sort
            .first()
            .map(|sort| sql_direction(sort.direction))
            .unwrap_or("ASC");
        let sql = format!(
            r#"
            WITH matching AS (
                SELECT t.id FROM tracks t WHERE {}
            )
            SELECT MIN(tg.genre), COUNT(DISTINCT tg.track_id), tg.normalized_genre
            FROM track_genres tg
            JOIN matching ON matching.id = tg.track_id
            GROUP BY tg.normalized_genre
            ORDER BY tg.normalized_genre {}, MIN(tg.genre) ASC
            LIMIT ? OFFSET ?
            "#,
            compiled.sql, direction
        );
        let mut statement = connection.prepare(&sql).map_err(sql_error)?;
        let mut genres = statement
            .query_map(params_from_iter(parameters), |row| {
                Ok(GenreDto {
                    name: row.get(0)?,
                    track_count: ui_count(row.get::<_, i64>(1)?),
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        let has_more = genres.len() > usize::try_from(page_size).unwrap_or(usize::MAX);
        if has_more {
            genres.pop();
        }
        Ok(QueryPage {
            entity: EntityKind::Genre,
            page: request.page,
            page_size,
            has_more,
            items: QueryItems::Genres(genres),
        })
    }
}

struct CompiledExpression {
    sql: String,
    parameters: Vec<Value>,
}

fn compile_expression(expression: &Expr) -> Result<CompiledExpression, String> {
    validate_expr(expression)?;
    let mut parameters = Vec::new();
    let sql = compile_node(expression, &mut parameters)?;
    Ok(CompiledExpression { sql, parameters })
}

fn compile_node(expression: &Expr, parameters: &mut Vec<Value>) -> Result<String, String> {
    match expression {
        Expr::And { items } => compile_group(items, "AND", "1 = 1", parameters),
        Expr::Or { items } => compile_group(items, "OR", "0 = 1", parameters),
        Expr::Not { item } => Ok(format!("NOT ({})", compile_node(item, parameters)?)),
        Expr::Text { value } => {
            parameters.push(Value::Text(fts_prefix_query(value)));
            Ok("t.rowid IN (SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?)".to_owned())
        }
        Expr::Predicate { field, op, value } => compile_predicate(*field, *op, value, parameters),
    }
}

fn compile_group(
    items: &[Expr],
    operator: &str,
    empty: &str,
    parameters: &mut Vec<Value>,
) -> Result<String, String> {
    if items.is_empty() {
        return Ok(empty.to_owned());
    }
    let clauses = items
        .iter()
        .map(|item| compile_node(item, parameters))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("({})", clauses.join(&format!(" {operator} "))))
}

fn compile_predicate(
    field: QueryField,
    operator: QueryOperator,
    value: &QueryValue,
    parameters: &mut Vec<Value>,
) -> Result<String, String> {
    match field {
        QueryField::Custom(c) => {
            use crate::portable::fields::FieldKind;
            let normalized = match c.kind {
                FieldKind::Number => number_value(value)?,
                FieldKind::Boolean => boolean_value(value)?,
                _ => normalize_text_value(value)?,
            };
            let negative = operator == QueryOperator::Neq;
            parameters.push(Value::Text(c.id.to_string()));
            let predicate = compile_scalar_predicate(
                "fv.value",
                if negative {
                    QueryOperator::Eq
                } else {
                    operator
                },
                normalized,
                parameters,
            )?;
            let sql=format!("EXISTS (SELECT 1 FROM field_values fv WHERE fv.path=t.rel_path AND fv.field=? AND {predicate})");
            Ok(if negative {
                format!("NOT ({sql})")
            } else {
                sql
            })
        }
        QueryField::Artist => compile_relation_predicate(
            "track_artists",
            "normalized_artist",
            operator,
            value,
            parameters,
        ),
        QueryField::Genre => compile_relation_predicate(
            "track_genres",
            "normalized_genre",
            operator,
            value,
            parameters,
        ),
        QueryField::Title
        | QueryField::AlbumArtist
        | QueryField::Album
        | QueryField::Labels
        | QueryField::Composer
        | QueryField::Codec
        | QueryField::Path => compile_scalar_predicate(
            text_column(field),
            operator,
            normalize_text_value(value)?,
            parameters,
        ),
        QueryField::Favorite => {
            compile_scalar_predicate("t.favorite", operator, boolean_value(value)?, parameters)
        }
        QueryField::Rating
        | QueryField::Year
        | QueryField::Track
        | QueryField::Disc
        | QueryField::Duration
        | QueryField::SampleRate
        | QueryField::BitDepth
        | QueryField::Channels
        | QueryField::Bitrate
        | QueryField::AddedAt
        | QueryField::LastPlayed
        | QueryField::LastRecent
        | QueryField::PlayCount => compile_scalar_predicate(
            number_column(field),
            operator,
            number_value(value)?,
            parameters,
        ),
    }
}

fn compile_relation_predicate(
    table: &str,
    column: &str,
    operator: QueryOperator,
    value: &QueryValue,
    parameters: &mut Vec<Value>,
) -> Result<String, String> {
    let normalized = normalize_text_value(value)?;
    let predicate = compile_scalar_predicate(
        &format!("relation.{column}"),
        if operator == QueryOperator::Neq {
            QueryOperator::Eq
        } else {
            operator
        },
        normalized,
        parameters,
    )?;
    let exists = format!(
        "EXISTS (SELECT 1 FROM {table} relation WHERE relation.track_id = t.id AND {predicate})"
    );
    Ok(if operator == QueryOperator::Neq {
        format!("NOT ({exists})")
    } else {
        exists
    })
}

fn compile_scalar_predicate(
    column: &str,
    operator: QueryOperator,
    value: QueryValue,
    parameters: &mut Vec<Value>,
) -> Result<String, String> {
    match (operator, value) {
        (QueryOperator::Eq, value) => {
            parameters.push(single_sql_value(value)?);
            Ok(format!("{column} = ?"))
        }
        (QueryOperator::Neq, value) => {
            parameters.push(single_sql_value(value)?);
            Ok(format!("({column} IS NULL OR {column} != ?)"))
        }
        (QueryOperator::Contains, QueryValue::Text(value)) => {
            parameters.push(Value::Text(value));
            Ok(format!("INSTR(COALESCE({column}, ''), ?) > 0"))
        }
        (QueryOperator::StartsWith, QueryValue::Text(value)) => {
            parameters.push(Value::Text(value.clone()));
            parameters.push(Value::Text(value));
            Ok(format!("SUBSTR(COALESCE({column}, ''), 1, LENGTH(?)) = ?"))
        }
        (QueryOperator::Gt, value)
        | (QueryOperator::Gte, value)
        | (QueryOperator::Lt, value)
        | (QueryOperator::Lte, value) => {
            let symbol = match operator {
                QueryOperator::Gt => ">",
                QueryOperator::Gte => ">=",
                QueryOperator::Lt => "<",
                QueryOperator::Lte => "<=",
                _ => unreachable!(),
            };
            parameters.push(single_sql_value(value)?);
            Ok(format!("{column} {symbol} ?"))
        }
        (QueryOperator::In, value) => {
            let values = list_sql_values(value)?;
            let placeholders = vec!["?"; values.len()].join(", ");
            parameters.extend(values);
            Ok(format!("{column} IN ({placeholders})"))
        }
        _ => Err("Query operator and value are incompatible".to_owned()),
    }
}

fn normalize_text_value(value: &QueryValue) -> Result<QueryValue, String> {
    match value {
        QueryValue::Text(value) => Ok(QueryValue::Text(comparison_key(value))),
        QueryValue::TextList(values) => Ok(QueryValue::TextList(
            values.iter().map(|value| comparison_key(value)).collect(),
        )),
        _ => Err("Text field requires text values".to_owned()),
    }
}

fn number_value(value: &QueryValue) -> Result<QueryValue, String> {
    match value {
        QueryValue::Number(value) => Ok(QueryValue::Number(*value)),
        QueryValue::NumberList(values) => Ok(QueryValue::NumberList(values.clone())),
        _ => Err("Numeric field requires numeric values".to_owned()),
    }
}

fn boolean_value(value: &QueryValue) -> Result<QueryValue, String> {
    match value {
        QueryValue::Boolean(value) => Ok(QueryValue::Boolean(*value)),
        _ => Err("Boolean field requires boolean values".to_owned()),
    }
}

fn single_sql_value(value: QueryValue) -> Result<Value, String> {
    match value {
        QueryValue::Text(value) => Ok(Value::Text(value)),
        QueryValue::Number(value) => Ok(Value::Real(value)),
        QueryValue::Boolean(value) => Ok(Value::Integer(i64::from(value))),
        QueryValue::TextList(_) | QueryValue::NumberList(_) => {
            Err("A scalar operator cannot receive a list".to_owned())
        }
    }
}

fn list_sql_values(value: QueryValue) -> Result<Vec<Value>, String> {
    match value {
        QueryValue::TextList(values) => Ok(values.into_iter().map(Value::Text).collect()),
        QueryValue::NumberList(values) => Ok(values.into_iter().map(Value::Real).collect()),
        _ => Err("IN requires a list value".to_owned()),
    }
}

fn text_column(field: QueryField) -> &'static str {
    match field {
        QueryField::Title => "t.title_search",
        QueryField::AlbumArtist => "t.album_artist_search",
        QueryField::Album => "t.album_search",
        QueryField::Labels => "t.labels_search",
        QueryField::Composer => "t.composer_search",
        QueryField::Codec => "t.codec_search",
        QueryField::Path => "t.path_search",
        _ => unreachable!("text_column requires a scalar text field"),
    }
}

fn number_column(field: QueryField) -> &'static str {
    match field {
        QueryField::Rating => "t.rating",
        QueryField::Year => "t.year",
        QueryField::Track => "t.track_no",
        QueryField::Disc => "t.disc_no",
        QueryField::Duration => "t.duration_ms",
        QueryField::SampleRate => "t.sample_rate",
        QueryField::BitDepth => "t.bit_depth",
        QueryField::Channels => "t.channels",
        QueryField::Bitrate => "t.bitrate",
        QueryField::AddedAt => "t.added_at",
        QueryField::LastPlayed => "t.last_played",
        QueryField::LastRecent => "t.last_recent",
        QueryField::PlayCount => "t.play_count",
        _ => unreachable!("number_column requires a numeric field"),
    }
}

fn fts_prefix_query(value: &str) -> String {
    let escaped = value.trim().replace('"', "\"\"");
    format!("\"{escaped}\"*")
}

fn fts_rank_query(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Text { value } => Some(fts_prefix_query(value)),
        Expr::And { items } if !items.is_empty() => items
            .iter()
            .map(fts_rank_query)
            .collect::<Option<Vec<_>>>()
            .map(|items| items.join(" AND ")),
        Expr::Or { items } if !items.is_empty() => items
            .iter()
            .map(fts_rank_query)
            .collect::<Option<Vec<_>>>()
            .map(|items| format!("({})", items.join(" OR "))),
        Expr::And { .. } | Expr::Or { .. } | Expr::Not { .. } | Expr::Predicate { .. } => None,
    }
}

fn validate_sort(entity: EntityKind, sorts: &[QuerySort]) -> Result<(), String> {
    if sorts.len() > 8 {
        return Err("A query may contain at most eight sort fields".to_owned());
    }
    for sort in sorts {
        let valid = match entity {
            EntityKind::Track => true,
            EntityKind::Album => matches!(
                sort.field,
                QueryField::Album
                    | QueryField::AlbumArtist
                    | QueryField::Artist
                    | QueryField::Year
                    | QueryField::Duration
                    | QueryField::AddedAt
            ),
            EntityKind::Artist => matches!(sort.field, QueryField::Artist),
            EntityKind::Folder => matches!(sort.field, QueryField::Path),
            EntityKind::Genre => matches!(sort.field, QueryField::Genre),
        };
        if !valid {
            return Err(format!(
                "Sort field {:?} is not valid for entity {:?}",
                sort.field, entity
            ));
        }
    }
    Ok(())
}

fn track_order(sorts: &[QuerySort], use_fts_rank: bool, parameters: &mut Vec<Value>) -> String {
    let mut clauses = sorts
        .iter()
        .map(|sort| {
            let column = match sort.field {
                QueryField::Custom(c)=>{
                    parameters.push(Value::Text(c.id.to_string()));
                    "(SELECT value FROM field_values WHERE path=t.rel_path AND field=? AND position=0)"
                }
                QueryField::Title => "t.title_search",
                QueryField::Artist => "t.artist",
                QueryField::AlbumArtist => "t.album_artist_search",
                QueryField::Album => "t.album_search",
                QueryField::Genre => "t.genres_text",
                QueryField::Labels => "t.labels_search",
                QueryField::Composer => "t.composer_search",
                QueryField::Rating => "t.rating",
                QueryField::Year => "t.year",
                QueryField::Track => "t.track_no",
                QueryField::Disc => "t.disc_no",
                QueryField::Duration => "t.duration_ms",
                QueryField::Codec => "t.codec_search",
                QueryField::SampleRate => "t.sample_rate",
                QueryField::BitDepth => "t.bit_depth",
                QueryField::Channels => "t.channels",
                QueryField::Bitrate => "t.bitrate",
                QueryField::Path => "t.path_search",
                QueryField::AddedAt => "t.added_at",
                QueryField::LastPlayed => "t.last_played",
                QueryField::LastRecent => "t.last_recent",
                QueryField::PlayCount => "t.play_count",
                QueryField::Favorite => "t.favorite",
            };
            format!("{column} {}", sql_direction(sort.direction))
        })
        .collect::<Vec<_>>();
    if use_fts_rank {
        clauses.push("bm25(tracks_fts) ASC".to_owned());
    } else if clauses.is_empty() {
        clauses.push("t.title_search ASC".to_owned());
    }
    clauses.push("t.rel_path ASC".to_owned());
    clauses.join(", ")
}

fn album_order(sorts: &[QuerySort]) -> String {
    let mut clauses = sorts
        .iter()
        .map(|sort| {
            let column = match sort.field {
                QueryField::Album => "title",
                QueryField::AlbumArtist | QueryField::Artist => "album_artist",
                QueryField::Year => "year",
                QueryField::Duration => "duration_ms",
                QueryField::AddedAt => "MAX(t.added_at)",
                _ => unreachable!(),
            };
            format!("{column} {}", sql_direction(sort.direction))
        })
        .collect::<Vec<_>>();
    if clauses.is_empty() {
        clauses.push("title COLLATE NOCASE ASC".to_owned());
    }
    clauses.push("stable_path ASC".to_owned());
    clauses.join(", ")
}

fn artist_order(sorts: &[QuerySort]) -> String {
    let direction = sorts
        .first()
        .map(|sort| sql_direction(sort.direction))
        .unwrap_or("ASC");
    format!("ta.normalized_artist {direction}, name ASC")
}

fn sql_direction(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Asc => "ASC",
        SortDirection::Desc => "DESC",
    }
}

const TRACK_COLUMNS: &str = r#"
        t.id, t.rel_path, t.title, t.artist, t.artists_text, t.album_artist, t.album,
        t.year, t.track_no, t.disc_no, t.genres_json, t.composer, t.duration_ms,
        t.codec, t.container, t.sample_rate, t.bit_depth, t.channels, t.bitrate,
        t.artwork_key, t.added_at, t.last_played, t.play_count, t.favorite, t.last_recent, t.original_credit,t.rating,t.labels,
        CASE WHEN t.container='m4a' AND instr(t.artists_text,'/')>0
             AND instr(t.artists_text,char(10))=0 AND instr(t.artists_text,';')=0
             THEN EXISTS(SELECT 1 FROM track_artists a WHERE a.track_id=t.id AND a.position=1)
             ELSE 0 END AS split_m4a
    "#;
fn track_select() -> String {
    format!("SELECT {TRACK_COLUMNS} FROM tracks t")
}

fn map_track(row: &Row<'_>) -> rusqlite::Result<TrackDto> {
    let id = row.get::<_, String>(0)?;
    let mut artist = row.get::<_, Option<String>>(3)?;
    let mut artists_text = row.get::<_, String>(4)?;
    let title: Option<String> = row.get(2)?;
    let album: Option<String> = row.get(6)?;
    let mut original_credit: Option<String> = row.get(25)?;
    if row.get::<_, bool>(28)? {
        // Keep lyric identity and the editor tied to the unmodified file tag.
        if original_credit.is_none() {
            original_credit = serde_json::to_string(&(&title, &artist, &album)).ok();
        }
        artists_text = artists_text.replace('/', ";");
        artist = Some(artist_names(&artists_text).join("; "));
    }
    let credits = if artists_text.is_empty() {
        artist.as_deref().unwrap_or_default()
    } else {
        &artists_text
    };
    let artists = artist_names(credits)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let genres_json = row.get::<_, String>(10)?;
    let genres = serde_json::from_str(&genres_json).unwrap_or_default();
    Ok(TrackDto {
        custom_fields: None,
        original_credit,
        rating: row.get(26)?,
        labels: row.get(27)?,
        id: Uuid::parse_str(&id).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        rel_path: row.get(1)?,
        title,
        artist,
        artists,
        album_artist: row.get(5)?,
        album,
        year: optional_i32(row.get(7)?),
        track_no: optional_u32(row.get(8)?),
        disc_no: optional_u32(row.get(9)?),
        genres,
        composer: row.get(11)?,
        duration_ms: optional_f64(row.get(12)?),
        codec: row.get(13)?,
        container: row.get(14)?,
        sample_rate: optional_u32(row.get(15)?),
        bit_depth: optional_u32(row.get(16)?),
        channels: optional_u32(row.get(17)?),
        bitrate: optional_u32(row.get(18)?),
        artwork_key: row.get(19)?,
        added_at: row.get::<_, i64>(20)? as f64,
        last_played: optional_f64(row.get(21)?),
        last_recent: optional_f64(row.get(24)?),
        play_count: ui_count(row.get(22)?),
        favorite: row.get::<_, i64>(23)? != 0,
    })
}

fn map_album(row: &Row<'_>) -> rusqlite::Result<AlbumDto> {
    let key = row.get::<_, String>(0)?;
    Ok(AlbumDto {
        album_key: Uuid::parse_str(&key).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        title: row.get(1)?,
        album_artist: row.get(2)?,
        year: optional_i32(row.get(3)?),
        track_count: ui_count(row.get(4)?),
        duration_ms: row.get::<_, i64>(5)? as f64,
        artwork_key: row.get(6)?,
        unknown: row.get::<_, i64>(7)? != 0,
    })
}

fn query_album_by_key(
    connection: &Connection,
    album_key: Uuid,
) -> Result<Option<AlbumDto>, String> {
    connection
        .query_row(
            r#"
            SELECT
                t.album_key,
                COALESCE(MIN(t.album), 'Unknown Album'),
                CASE
                    WHEN MAX(t.compilation) = 1 THEN 'Various Artists'
                    ELSE COALESCE(MIN(t.album_artist), MIN(t.artist), 'Unknown Artist')
                END,
                MIN(t.year),
                COUNT(*),
                COALESCE(SUM(t.duration_ms), 0),
                MIN(t.artwork_key),
                MAX(CASE WHEN t.album IS NULL THEN 1 ELSE 0 END)
            FROM tracks t
            WHERE t.album_key = ?1
            GROUP BY t.album_key
            "#,
            [album_key.to_string()],
            map_album,
        )
        .optional()
        .map_err(sql_error)
}

fn find_artist_identity(
    connection: &Connection,
    library_id: Uuid,
    requested_key: Uuid,
) -> Result<Option<(String, String)>, String> {
    let mut statement = connection
        .prepare(
            "SELECT normalized_artist, MIN(artist) FROM track_artists GROUP BY normalized_artist",
        )
        .map_err(sql_error)?;
    let identities = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql_error)?;
    for identity in identities {
        let (normalized, display) = identity.map_err(sql_error)?;
        if artist_key(library_id, &display) == requested_key {
            return Ok(Some((normalized, display)));
        }
    }
    Ok(None)
}

fn query_artist_summary(
    connection: &Connection,
    library_id: Uuid,
    normalized_artist: &str,
    display_name: &str,
) -> Result<ArtistDto, String> {
    connection
        .query_row(
            r#"
            SELECT COUNT(DISTINCT ta.track_id), COUNT(DISTINCT t.album_key)
            FROM track_artists ta
            JOIN tracks t ON t.id = ta.track_id
            WHERE ta.normalized_artist = ?1
            "#,
            [normalized_artist],
            |row| {
                Ok(ArtistDto {
                    artist_key: artist_key(library_id, display_name),
                    name: display_name.to_owned(),
                    track_count: ui_count(row.get(0)?),
                    album_count: ui_count(row.get(1)?),
                })
            },
        )
        .map_err(sql_error)
}

fn search_query_request(entity: EntityKind, query: &Expr, page_size: u32) -> QueryRequest {
    QueryRequest {
        entity,
        query: query.clone(),
        sort: Vec::new(),
        page: 0,
        page_size,
    }
}

fn take_tracks(page: QueryPage) -> Result<Vec<TrackDto>, String> {
    match page.items {
        QueryItems::Tracks(items) => Ok(items),
        _ => Err("Query returned an unexpected entity kind".to_owned()),
    }
}

fn take_albums(page: QueryPage) -> Result<Vec<AlbumDto>, String> {
    match page.items {
        QueryItems::Albums(items) => Ok(items),
        _ => Err("Query returned an unexpected entity kind".to_owned()),
    }
}

fn take_artists(page: QueryPage) -> Result<Vec<ArtistDto>, String> {
    match page.items {
        QueryItems::Artists(items) => Ok(items),
        _ => Err("Query returned an unexpected entity kind".to_owned()),
    }
}

fn take_folders(page: QueryPage) -> Result<Vec<FolderDto>, String> {
    match page.items {
        QueryItems::Folders(items) => Ok(items),
        _ => Err("Query returned an unexpected entity kind".to_owned()),
    }
}

fn take_genres(page: QueryPage) -> Result<Vec<GenreDto>, String> {
    match page.items {
        QueryItems::Genres(items) => Ok(items),
        _ => Err("Query returned an unexpected entity kind".to_owned()),
    }
}

fn rank_tracks(input: &str, items: &mut [TrackDto]) {
    items.sort_by_key(|item| {
        let primary = item.title.as_deref().unwrap_or_default();
        let related = item
            .artists
            .iter()
            .map(String::as_str)
            .chain(item.album_artist.iter().map(String::as_str))
            .chain(item.album.iter().map(String::as_str))
            .chain(item.genres.iter().map(String::as_str))
            .chain(item.codec.iter().map(String::as_str))
            .collect::<Vec<_>>();
        (
            match_tier(input, primary, &related),
            comparison_key(primary),
            item.rel_path.clone(),
        )
    });
}

fn rank_albums(input: &str, items: &mut [AlbumDto]) {
    items.sort_by_key(|item| {
        (
            match_tier(input, &item.title, &[item.album_artist.as_str()]),
            comparison_key(&item.title),
            item.album_key,
        )
    });
}

fn rank_artists(input: &str, items: &mut [ArtistDto]) {
    items.sort_by_key(|item| {
        (
            match_tier(input, &item.name, &[]),
            comparison_key(&item.name),
            item.artist_key,
        )
    });
}

fn rank_folders(input: &str, items: &mut [FolderDto]) {
    items.sort_by_key(|item| {
        (
            match_tier(input, &item.name, &[item.path.as_str()]),
            comparison_key(&item.path),
        )
    });
}

fn rank_genres(input: &str, items: &mut [GenreDto]) {
    items.sort_by_key(|item| {
        (
            match_tier(input, &item.name, &[]),
            comparison_key(&item.name),
        )
    });
}

fn match_tier(input: &str, primary: &str, related: &[&str]) -> u8 {
    let input = comparison_key(input);
    let primary = comparison_key(primary);
    if primary == input {
        0
    } else if related.iter().any(|value| comparison_key(value) == input) {
        1
    } else if primary.starts_with(&input) {
        2
    } else if primary.contains(&input) {
        3
    } else {
        4
    }
}

fn is_simple_text_query(query: &Expr) -> bool {
    matches!(query, Expr::Text { .. } | Expr::And { .. })
}

fn truncate_to<T>(items: &mut Vec<T>, limit: u32) {
    items.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
}

fn sort_folders(folders: &mut [FolderDto], sorts: &[QuerySort]) {
    folders.sort_by(|left, right| {
        let ordering = comparison_key(&left.path).cmp(&comparison_key(&right.path));
        if sorts
            .first()
            .is_some_and(|sort| sort.direction == SortDirection::Desc)
        {
            ordering.reverse()
        } else {
            ordering
        }
    });
}

fn paginate_vec<T>(items: Vec<T>, page: u32, page_size: u32) -> (Vec<T>, bool) {
    let start = usize::try_from(u64::from(page) * u64::from(page_size)).unwrap_or(usize::MAX);
    if start >= items.len() {
        return (Vec::new(), false);
    }
    let end = start
        .saturating_add(usize::try_from(page_size).unwrap_or(usize::MAX))
        .min(items.len());
    let has_more = end < items.len();
    (
        items.into_iter().skip(start).take(end - start).collect(),
        has_more,
    )
}

fn normalized_page_size(page_size: u32) -> u32 {
    if page_size == 0 {
        DEFAULT_PAGE_SIZE
    } else {
        page_size.min(MAX_PAGE_SIZE)
    }
}

fn page_window(page: u32, page_size: u32) -> (i64, i64) {
    let limit = i64::from(page_size.saturating_add(1));
    let offset = u64::from(page) * u64::from(page_size);
    (limit, i64::try_from(offset).unwrap_or(i64::MAX))
}

fn optional_i32(value: Option<i64>) -> Option<i32> {
    value.and_then(|value| i32::try_from(value).ok())
}

fn optional_u32(value: Option<i64>) -> Option<u32> {
    value.and_then(|value| u32::try_from(value).ok())
}

fn optional_f64(value: Option<i64>) -> Option<f64> {
    value.map(|value| value as f64)
}

fn ui_count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(if value.is_negative() { 0 } else { u32::MAX })
}

fn sql_error(error: rusqlite::Error) -> String {
    format!("Local query error: {error}")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use uuid::Uuid;

    use crate::domain::{
        metadata::album_key,
        query::{
            parse_query, EntityKind, Expr, QueryField, QueryItems, QueryOperator, QueryRequest,
            QueryValue, SearchRequest, SortDirection,
        },
        track::IndexedTrack,
    };

    use super::IndexDatabase;

    #[test]
    fn compiler_uses_bound_values_and_rejects_invalid_entity_sorts() {
        let (root, database, library_id) = database_with_tracks();
        let malicious = "x' OR 1=1 --";
        let page = database
            .execute_query(
                library_id,
                QueryRequest {
                    entity: EntityKind::Track,
                    query: Expr::Predicate {
                        field: QueryField::Title,
                        op: QueryOperator::Eq,
                        value: QueryValue::Text(malicious.to_owned()),
                    },
                    sort: Vec::new(),
                    page: 0,
                    page_size: 100,
                },
            )
            .unwrap();
        let QueryItems::Tracks(tracks) = page.items else {
            panic!("expected tracks")
        };
        assert!(tracks.is_empty());
        assert_eq!(database.track_count().unwrap(), 4);

        let invalid = database.execute_query(
            library_id,
            QueryRequest {
                entity: EntityKind::Artist,
                query: Expr::all(),
                sort: vec![crate::domain::query::QuerySort {
                    field: QueryField::Bitrate,
                    direction: SortDirection::Asc,
                }],
                page: 0,
                page_size: 100,
            },
        );
        assert!(invalid.is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn single_fts_cursor_preserves_rank_ties_and_pagination() {
        let (root, db, id) = database_with_tracks();
        let conn = db.connect().unwrap();
        for text in [
            "sleep",
            "sleep token",
            "unrelated OR sleep",
            r#""Sleep Token""#,
        ] {
            let query = parse_query(text).unwrap();
            let ranked = super::fts_rank_query(&query).unwrap();
            let compiled = super::compile_expression(&query).unwrap();
            let mut params = compiled.parameters;
            params.push(rusqlite::types::Value::Text(ranked));
            let sql = format!("SELECT t.rel_path FROM tracks t WHERE {} ORDER BY
                (SELECT bm25(tracks_fts) FROM tracks_fts WHERE tracks_fts.rowid=t.rowid AND tracks_fts MATCH ?) ASC, t.rel_path ASC",compiled.sql);
            let expected = conn
                .prepare(&sql)
                .unwrap()
                .query_map(rusqlite::params_from_iter(params), |r| {
                    r.get::<_, String>(0)
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert!(!expected.is_empty(), "{text}");
            let mut actual = Vec::new();
            for page in 0..=expected.len() as u32 {
                let result = db
                    .execute_query(
                        id,
                        QueryRequest {
                            entity: EntityKind::Track,
                            query: query.clone(),
                            sort: vec![],
                            page,
                            page_size: 1,
                        },
                    )
                    .unwrap();
                let QueryItems::Tracks(items) = result.items else {
                    panic!()
                };
                actual.extend(items.into_iter().map(|t| t.rel_path));
                if !result.has_more {
                    break;
                }
            }
            assert_eq!(actual, expected, "{text}");
        }
        drop(conn);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn fts_follows_insert_update_and_delete() {
        let root = temporary_root();
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let library_id = Uuid::new_v4();
        let session = database.scan_session(1).unwrap();
        session
            .upsert_track(&track(
                library_id,
                "album/one.flac",
                "Original",
                "Artist",
                "Album",
                1,
            ))
            .unwrap();
        session.finish().unwrap();
        assert_eq!(search_track_count(&database, library_id, "Original"), 1);

        let session = database.scan_session(2).unwrap();
        session
            .upsert_track(&track(
                library_id,
                "album/one.flac",
                "Updated",
                "Artist",
                "Album",
                1,
            ))
            .unwrap();
        session.finish().unwrap();
        assert_eq!(search_track_count(&database, library_id, "Original"), 0);
        assert_eq!(search_track_count(&database, library_id, "Updated"), 1);

        database.scan_session(3).unwrap().finish().unwrap();
        assert_eq!(search_track_count(&database, library_id, "Updated"), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recent_albums_order_by_newest_track_and_paginate_by_release() {
        let (root, database, library_id) = database_with_tracks();
        let connection = database.connect().unwrap();
        connection
            .execute(
                "UPDATE tracks SET added_at = CASE title WHEN 'Second' THEN 3 WHEN 'Unrelated' THEN 2 ELSE 1 END",
                [],
            )
            .unwrap();
        drop(connection);
        for (page, expected) in [(0, "Even in Arcadia"), (1, "Other Album")] {
            let result = database
                .execute_query(
                    library_id,
                    QueryRequest {
                        entity: EntityKind::Album,
                        query: Expr::And { items: vec![] },
                        sort: vec![super::QuerySort {
                            field: QueryField::AddedAt,
                            direction: SortDirection::Desc,
                        }],
                        page,
                        page_size: 1,
                    },
                )
                .unwrap();
            let QueryItems::Albums(albums) = result.items else {
                panic!("expected albums")
            };
            assert_eq!(albums.len(), 1);
            assert_eq!(albums[0].title, expected);
            assert_eq!(result.has_more, page == 0);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn album_detail_is_isolated_and_orders_disc_then_track() {
        let (root, database, library_id) = database_with_tracks();
        let albums = database
            .execute_query(
                library_id,
                QueryRequest {
                    entity: EntityKind::Album,
                    query: Expr::Predicate {
                        field: QueryField::Album,
                        op: QueryOperator::Eq,
                        value: QueryValue::Text("Even in Arcadia".to_owned()),
                    },
                    sort: Vec::new(),
                    page: 0,
                    page_size: 100,
                },
            )
            .unwrap();
        let QueryItems::Albums(albums) = albums.items else {
            panic!("expected albums")
        };
        assert_eq!(albums.len(), 1);
        let detail = database.album_detail(albums[0].album_key).unwrap().unwrap();
        assert_eq!(detail.tracks.len(), 3);
        assert_eq!(detail.tracks[0].title.as_deref(), Some("First"));
        assert_eq!(detail.tracks[1].title.as_deref(), Some("Second"));
        assert_eq!(detail.tracks[2].title.as_deref(), Some("Disc Two"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_artist_search_relationally_exposes_albums_and_tracks() {
        let (root, database, library_id) = database_with_tracks();
        let results = database
            .global_search(
                library_id,
                SearchRequest {
                    input: "Sleep Token".to_owned(),
                    limit_per_section: 20,
                },
            )
            .unwrap();
        assert_eq!(results.artists.len(), 1);
        assert_eq!(results.artists[0].name, "Sleep Token");
        assert_eq!(results.albums.len(), 1);
        assert_eq!(results.albums[0].title, "Even in Arcadia");
        assert_eq!(results.tracks.len(), 3);
        let detail = database
            .artist_detail(library_id, results.artists[0].artist_key)
            .unwrap()
            .unwrap();
        assert_eq!(detail.albums.len(), 1);
        assert_eq!(detail.tracks.len(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ratings_and_labels_filter_indexed_tracks() {
        let (root, db, library) = database_with_tracks();
        let query = parse_query("rating:>=4 labels:road").unwrap();
        let page = db
            .execute_query(
                library,
                QueryRequest {
                    entity: EntityKind::Track,
                    query,
                    sort: vec![],
                    page: 0,
                    page_size: 20,
                },
            )
            .unwrap();
        let QueryItems::Tracks(rows) = page.items else {
            panic!()
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rating, Some(5));
        assert_eq!(rows[0].labels.as_deref(), Some("Driving; Road"));
        assert_eq!(
            IndexDatabase::open_path_on(&db.connect().unwrap(), "Sleep Token", true, 200)
                .unwrap()
                .len(),
            3
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn path_prefix_query_resolves_only_tracks_inside_the_selected_folder() {
        let (root, database, library_id) = database_with_tracks();
        let page = database
            .execute_query(
                library_id,
                QueryRequest {
                    entity: EntityKind::Track,
                    query: Expr::Predicate {
                        field: QueryField::Path,
                        op: QueryOperator::StartsWith,
                        value: QueryValue::Text("Sleep Token/Even in Arcadia/".to_owned()),
                    },
                    sort: Vec::new(),
                    page: 0,
                    page_size: 100,
                },
            )
            .unwrap();
        let QueryItems::Tracks(tracks) = page.items else {
            panic!("expected tracks")
        };
        assert_eq!(tracks.len(), 3);
        assert!(tracks
            .iter()
            .all(|track| track.rel_path.starts_with("Sleep Token/Even in Arcadia/")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn free_text_and_structured_filters_share_one_ast_and_query_path() {
        let (root, database, library_id) = database_with_tracks();
        let query =
            parse_query(r#""Sleep Token" codec:flac year:>=2020 samplerate:>=48000 genre:metal"#)
                .unwrap();
        let page = database
            .execute_query(
                library_id,
                QueryRequest {
                    entity: EntityKind::Track,
                    query,
                    sort: Vec::new(),
                    page: 0,
                    page_size: 2,
                },
            )
            .unwrap();
        assert!(page.has_more);
        let QueryItems::Tracks(tracks) = page.items else {
            panic!("expected tracks")
        };
        assert_eq!(tracks.len(), 2);
        assert!(tracks
            .iter()
            .all(|track| track.artist.as_deref() == Some("Sleep Token")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn m4a_pair_is_reversible_on_existing_and_incremental_indexes() {
        let root = temporary_root();
        let path = root.join("index.sqlite3");
        let library = Uuid::new_v4();
        let db = IndexDatabase::open(path.clone()).unwrap();
        let band = "Bullet For My Valentine";
        let raw = "Bullet For My Valentine/Komorebi";
        let mut first = track(
            library,
            "Scream/01.m4a",
            "First",
            band,
            "Scream Aim Fire",
            1,
        );
        let mut guest = track(
            library,
            "Scream/05.m4a",
            "Disappear",
            raw,
            "Scream Aim Fire",
            5,
        );
        let scan = db.scan_session(22).unwrap();
        for t in [&mut first, &mut guest] {
            t.container = Some("m4a".into());
            t.album_artist = None;
            scan.upsert_track(t).unwrap();
        }
        scan.finish().unwrap();
        let old = db.tracks_by_ids(&[guest.id]).unwrap().remove(0);
        assert_eq!(old.artists, [raw]);
        db.connect()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO index_metadata VALUES('album_identity_projection', '1')",
                [],
            )
            .unwrap();
        let (db, _) = IndexDatabase::open_for_library(path, library).unwrap();
        let links = db.track_destinations(guest.id, library).unwrap();
        assert_eq!(links.artists.len(), 2);
        assert_eq!(links.artists[1].0, "Komorebi");
        assert_eq!(
            links.album_key,
            db.track_destinations(first.id, library).unwrap().album_key
        );
        let detail = db
            .artist_detail(library, links.artists[1].1)
            .unwrap()
            .unwrap();
        let projected = &detail.tracks[0];
        assert_eq!(
            projected.artist.as_deref(),
            Some("Bullet For My Valentine; Komorebi")
        );
        assert_eq!(projected.album_artist.as_deref(), Some(band));
        assert_eq!(projected.recording_credit(), old.recording_credit());
        assert_eq!(projected.added_at, old.added_at);
        for item in [&old, projected] {
            let hint = crate::domain::playlist::TrackHint::from_track(item);
            assert_eq!(
                IndexDatabase::unique_relink_on(&db.connect().unwrap(), &hint)
                    .unwrap()
                    .as_deref(),
                Some("Scream/05.m4a")
            );
        }
        let scan = db.scan_session(23).unwrap();
        scan.remove_path(&first.rel_path).unwrap();
        scan.commit().unwrap();
        db.reproject_album_identities(library).unwrap();
        assert_eq!(db.tracks_by_ids(&[guest.id]).unwrap()[0].artists, [raw]);
        assert!(db
            .artist_detail(library, links.artists[1].1)
            .unwrap()
            .is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn semicolon_credits_repair_cached_relations_and_preserve_track_identity() {
        let root = temporary_root();
        let path = root.join("index.sqlite3");
        let library = Uuid::new_v4();
        let db = IndexDatabase::open(path.clone()).unwrap();
        let session = db.scan_session(1).unwrap();
        let credit = "After Forever; Floor Jansen";
        let song = track(library, "01.flac", "First", credit, "Album", 1);
        session.upsert_track(&song).unwrap();
        session
            .upsert_track(&track(
                library,
                "02.flac",
                "Second",
                "Floor Jansen;After Forever; Damian Wilson; ;floor jansen",
                "Second Album",
                1,
            ))
            .unwrap();
        session.finish().unwrap();
        db.reproject_album_identities(library).unwrap();
        let links = db.track_destinations(song.id, library).unwrap();
        assert_eq!(links.artists.len(), 2);
        assert_eq!(links.artists[0].0, "After Forever");
        assert_eq!(links.artists[1].0, "Floor Jansen");
        // Simulate the old combined relation with no file changes on next open.
        db.connect()
            .unwrap()
            .execute_batch(
                "DELETE FROM track_artists;
             INSERT INTO track_artists SELECT id, artist, lower(artist), 0 FROM tracks;
             UPDATE tracks SET play_count = 17, added_at = 22;",
            )
            .unwrap();
        for _ in 0..2 {
            let (db, count) = IndexDatabase::open_for_library(path.clone(), library).unwrap();
            assert_eq!(count, 2);
            let detail = db
                .artist_detail(library, links.artists[1].1)
                .unwrap()
                .unwrap();
            assert_eq!(detail.tracks.len(), 2);
            let original = detail.tracks.iter().find(|t| t.id == song.id).unwrap();
            assert_eq!(original.artist.as_deref(), Some(credit));
            assert_eq!(original.artists, ["After Forever", "Floor Jansen"]);
            assert_eq!(original.play_count, 17);
            assert_eq!(original.added_at, 22.0);
            let other = detail.tracks.iter().find(|t| t.id != song.id).unwrap();
            assert_eq!(
                other.artists,
                ["Floor Jansen", "After Forever", "Damian Wilson"]
            );
            assert_eq!(
                db.track_destinations(song.id, library).unwrap().album_key,
                links.album_key
            );
            assert!(db
                .artist_detail(library, super::artist_key(library, credit))
                .unwrap()
                .is_none());
        }
        assert_eq!(
            super::artist_names("AC/DC; Earth, Wind & Fire\nA & B"),
            ["AC/DC", "Earth, Wind & Fire", "A & B"]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn album_projection_merges_correlated_feature_credit_without_rewriting_track_credit() {
        let root = temporary_root();
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let library_id = Uuid::new_v4();
        let session = database.scan_session(1).unwrap();
        session
            .upsert_track(&track(
                library_id,
                "Bullet/Fever/01.flac",
                "Your Betrayal",
                "Bullet For My Valentine",
                "Fever",
                1,
            ))
            .unwrap();
        let mut featured = track(
            library_id,
            "Bullet/Fever/02.flac",
            "Road to Nowhere",
            "Bullet For My Valentine ft. Lindemann",
            "Fever",
            2,
        );
        featured.artists = vec!["Bullet For My Valentine".to_owned(), "Lindemann".to_owned()];
        featured.album_artist = Some("Bullet For My Valentine ft. Lindemann".to_owned());
        session.upsert_track(&featured).unwrap();
        session.finish().unwrap();
        database.reproject_album_identities(library_id).unwrap();

        let albums = database
            .execute_query(
                library_id,
                QueryRequest {
                    entity: EntityKind::Album,
                    query: Expr::Predicate {
                        field: QueryField::Album,
                        op: QueryOperator::Eq,
                        value: QueryValue::Text("Fever".to_owned()),
                    },
                    sort: Vec::new(),
                    page: 0,
                    page_size: 100,
                },
            )
            .unwrap();
        let QueryItems::Albums(albums) = albums.items else {
            panic!("expected albums")
        };
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].album_artist, "Bullet For My Valentine");

        let detail = database.album_detail(albums[0].album_key).unwrap().unwrap();
        assert_eq!(detail.tracks.len(), 2);
        assert!(detail.tracks.iter().any(|track| {
            track.artist.as_deref() == Some("Bullet For My Valentine ft. Lindemann")
                && track.artists == ["Bullet For My Valentine", "Lindemann"]
        }));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_playlist_suggestions_require_one_match_and_keep_occurrences() {
        use crate::domain::playlist::{StaticPlaylistItem, TrackHint};

        let (root, db, _) = database_with_tracks();
        let path = "Sleep Token/Even in Arcadia/01.flac".to_owned();
        let current = db
            .tracks_by_paths(std::slice::from_ref(&path))
            .unwrap()
            .pop()
            .unwrap()
            .unwrap();
        let mut missing = StaticPlaylistItem {
            path: "prior/01.flac".into(),
            hint: TrackHint::from_track(&current),
            cue_ms: Some(0),
            cue_end_ms: Some(12000),
        };
        let mut present = missing.clone();
        present.path = path.clone();
        let mut incomplete = missing.clone();
        incomplete.hint.artist = None;
        let items = [missing.clone(), present, incomplete, missing.clone()];
        let rows = db.resolve_static_playlist(&items).unwrap();
        assert_eq!(rows.len(), items.len());
        for (row, expected) in rows.iter().zip(&items) {
            assert_eq!(&row.item, expected);
        }
        for i in [0, 3] {
            assert!(rows[i].track.is_none());
            assert_eq!(rows[i].suggested_path.as_ref(), Some(&path));
        }
        assert_eq!(rows[1].track.as_ref().unwrap().id, current.id);
        assert!(rows[1].suggested_path.is_none());
        assert!(rows[2].track.is_none() && rows[2].suggested_path.is_none());

        db.connect()
            .unwrap()
            .execute(
                "UPDATE tracks SET title_search='first' WHERE title='Disc Two'",
                [],
            )
            .unwrap();
        missing.hint.disc_no = None;
        let rows = db
            .resolve_static_playlist(&[missing, items[0].clone()])
            .unwrap();
        assert!(rows[0].suggested_path.is_none());
        assert_eq!(rows[1].suggested_path, Some(path));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "synthetic playlist with moved files, explicit performance check"]
    fn measure_missing_playlist() {
        use crate::domain::playlist::{StaticPlaylistItem, TrackHint};

        let temp = tempfile::tempdir().unwrap();
        let db = IndexDatabase::open(temp.path().join("playlist.sqlite3")).unwrap();
        let id = Uuid::new_v4();
        let session = db.scan_session(1).unwrap();
        let mut items = Vec::new();
        for i in 0..10_000 {
            let title = format!("Signal {i}");
            let album = format!("Album {}", i / 10);
            session
                .upsert_track(&track(
                    id,
                    &format!("new/{i}.flac"),
                    &title,
                    "Artist",
                    &album,
                    1,
                ))
                .unwrap();
            if i % 10 == 0 {
                items.push(StaticPlaylistItem {
                    path: format!("old/{i}.flac"),
                    hint: TrackHint {
                        title: Some(title),
                        artist: Some("Artist".into()),
                        album: Some(album),
                        duration_ms: Some(180_000.),
                        disc_no: Some(1),
                        track_no: Some(1),
                    },
                    cue_ms: None,
                    cue_end_ms: None,
                });
            }
        }
        session.commit().unwrap();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let rows = db.resolve_static_playlist(&items).unwrap();
            assert_eq!(rows.len(), items.len());
            for (i, row) in rows.iter().enumerate() {
                assert!(row.track.is_none());
                assert_eq!(row.suggested_path, Some(format!("new/{}.flac", i * 10)));
            }
            println!("1000 missing of 10000: {:?}", start.elapsed());
        }
    }

    #[test]
    #[ignore = "large synthetic index, explicit performance check"]
    fn measure_large_catalogs() {
        let temp = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let db = IndexDatabase::open(temp.path().join("large.sqlite3")).unwrap();
        let mut previous = 0;
        for size in [1000, 10_000, 50_000, 100_000] {
            let start = std::time::Instant::now();
            let session = db.scan_session(1).unwrap();
            for i in previous..size {
                let t = track(
                    id,
                    &format!("Artist {}/Release {}/{}.flac", i / 100, i / 10, i),
                    &format!("Signal {i}"),
                    &format!("Artist {}", i / 100),
                    &format!("Release {}", i / 10),
                    i % 10 + 1,
                );
                session.upsert_track(&t).unwrap();
                if i % 1000 == 999 {
                    session.flush_batch().unwrap()
                }
            }
            session.commit().unwrap();
            let ingest = start.elapsed();
            let start = std::time::Instant::now();
            db.reproject_album_identities(id).unwrap();
            let project = start.elapsed();
            assert_eq!(db.track_count().unwrap(), size as u64);
            let start = std::time::Instant::now();
            assert!(search_track_count(&db, id, &format!("Signal {}", size - 1)) > 0);
            let search = start.elapsed();
            let start = std::time::Instant::now();
            let (_, count) =
                IndexDatabase::open_for_library(temp.path().join("large.sqlite3"), id).unwrap();
            assert_eq!(count, size as u64);
            let warm = start.elapsed();
            let start = std::time::Instant::now();
            let now = time::OffsetDateTime::now_utc().unix_timestamp();
            let mix = db.discovery(super::Mix::Daily, now).unwrap();
            assert_eq!(mix.tracks.len(), 30);
            let daily = start.elapsed();
            let start = std::time::Instant::now();
            let albums = db.discovery(super::Mix::Albums, now).unwrap();
            assert_eq!(albums.albums.len(), 6);
            let albums = start.elapsed();
            println!("rows={size} added={} ingest={ingest:?} project={project:?} search={search:?} warm={warm:?} daily={daily:?} albums={albums:?}",size-previous);
            previous = size;
        }
    }
    fn search_track_count(database: &IndexDatabase, library_id: Uuid, query: &str) -> usize {
        database
            .global_search(
                library_id,
                SearchRequest {
                    input: query.to_owned(),
                    limit_per_section: 50,
                },
            )
            .unwrap()
            .tracks
            .len()
    }

    #[test]
    fn discovery_is_local_stable_and_ignores_skips_and_recent_markers_for_ranking() {
        use super::Mix::*;
        let (root, db, library) = database_with_tracks();
        let now = 1_750_000_000;
        let tracks = |kind| db.discovery(kind, now).unwrap().tracks;
        let all = tracks(Daily);
        assert_eq!(all.len(), 4);
        assert_eq!(
            all.iter().map(|t| t.id).collect::<Vec<_>>(),
            tracks(Daily).iter().map(|t| t.id).collect::<Vec<_>>()
        );
        assert!(db
            .discover_except(Daily, now, &all.iter().map(|t| t.id).collect())
            .unwrap()
            .tracks
            .is_empty());
        assert_eq!(db.discovery(Albums, now).unwrap().albums[0].track_count, 3);
        for kind in [BSide, Rediscover, Season] {
            assert!(tracks(kind).is_empty());
        }
        let conn = db.connect().unwrap();
        conn.execute_batch(
            "UPDATE tracks SET last_played=1000,play_count=7,favorite=1 WHERE title='First';
          INSERT INTO indexed_plays(event_id,rel_path,played_at,skipped)
          SELECT id,rel_path,1718464000000,title<>'First' FROM tracks;",
        )
        .unwrap();
        assert_eq!(tracks(Rediscover)[0].title.as_deref(), Some("First"));
        assert_eq!(tracks(BSide)[0].title.as_deref(), Some("Second"));
        assert_eq!(tracks(Season).len(), 1);
        assert_eq!(tracks(Season)[0].title.as_deref(), Some("First"));
        conn.execute(
            "UPDATE tracks SET last_recent=?1 WHERE title='First'",
            [now * 1000],
        )
        .unwrap();
        assert!(tracks(Rediscover).is_empty());
        let stats = db
            .insights(
                library,
                super::ReportKind::Rankings,
                None,
                (now * 1000) as f64,
                0,
                None,
            )
            .unwrap()
            .summary
            .unwrap();
        assert_eq!((stats.active_days, stats.plays, stats.skips), (1, 1, 3));
        assert_eq!(stats.top_tracks.len(), 1);
        assert_eq!(stats.top_tracks[0].track.title.as_deref(), Some("First"));
        drop(conn);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reports_separate_disc_numbers_and_flag_possible_duplicates() {
        use super::ReportKind::*;
        let (root, db, id) = database_with_tracks();
        let report = |kind| db.insights(id, kind, None, 1000., 0, None).unwrap();
        assert_eq!(report(Collections).total, 1);
        assert_eq!(report(Duplicates).total, 0);
        db.connect().unwrap().execute_batch("UPDATE tracks SET title_search='match',duration_ms=130000 WHERE track_no=1 AND artist='Sleep Token'; UPDATE tracks SET year=NULL;").unwrap();
        assert_eq!(report(Duplicates).total, 2);
        db.connect().unwrap().execute_batch("UPDATE tracks SET artist=CASE WHEN disc_no=2 THEN 'BJÖRK' ELSE 'Björk' END; UPDATE track_artists SET normalized_artist='björk';").unwrap();
        assert_eq!(report(Duplicates).total, 2);
        assert_eq!(report(Metadata).total, 4);
        assert_eq!(report(History).total, 0);
        db.connect().unwrap().execute_batch("WITH RECURSIVE numbers(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM numbers WHERE i<52)
        INSERT INTO indexed_plays(event_id,rel_path,played_at) SELECT i,(SELECT MIN(rel_path) FROM tracks),i FROM numbers;").unwrap();
        let first = report(History);
        assert_eq!(first.total, 52);
        assert!(first.has_more);
        assert_eq!(first.rows.len(), 50);
        db.connect()
            .unwrap()
            .execute(
                "INSERT INTO indexed_plays(event_id,rel_path,played_at) SELECT 'new',MIN(rel_path),60 FROM tracks",
                [],
            )
            .unwrap();
        let second = db
            .insights(id, History, None, 1000., 1, first.cursor)
            .unwrap();
        assert_eq!(second.rows[0].played_at, Some(2.));
        assert_eq!(second.rows.len(), 2);
        assert!(!second.has_more);
        assert!(db
            .insights(id, History, Some(1000.), 900., 0, None)
            .is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn playlist_import_reads_only_hints_in_order_and_stops_on_rejection() {
        let (root, db, _) = database_with_tracks();
        let path = "Sleep Token/Even in Arcadia/Disc 2/01.flac".to_string();
        let track = db
            .tracks_by_paths(std::slice::from_ref(&path))
            .unwrap()
            .pop()
            .unwrap()
            .unwrap();
        let expected = super::TrackHint::from_track(&track);
        let mut seen = vec![];
        let paths = [
            None,
            Some(path.clone()),
            Some("missing.flac".into()),
            Some(path.clone()),
        ];
        db.playlist_hints(paths, |index, item| {
            assert_eq!(item.hint, expected);
            assert_eq!(item.path, path);
            seen.push(index);
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, [1, 3]);
        let mut visited = 0;
        let repeated = (0..50_000).map(|_| {
            visited += 1;
            Some(path.clone())
        });
        let error = db
            .playlist_hints(repeated, |_, _| Err("preview full".into()))
            .unwrap_err();
        assert_eq!(error, "preview full");
        assert_eq!(visited, 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn large_smart_playlist_stays_browsable_beyond_queue_limit() {
        let (root, db, library) = database_with_tracks();
        db.connect().unwrap().execute_batch("WITH RECURSIVE series(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM series WHERE n<10001)
        INSERT INTO tracks(id,rel_path,path_search,genres_json,file_size,mtime_ns,added_at,scanned_at)
        SELECT printf('00000000-0000-4000-8000-%012d',n),printf('large/%05d',n),printf('large/%05d',n),'[]',0,0,0,0 FROM series").unwrap();
        let query = Expr::Predicate {
            field: QueryField::Path,
            op: QueryOperator::StartsWith,
            value: QueryValue::Text("large/".into()),
        };
        assert!(db.playlist_exceeds(&query, 10000).unwrap());
        assert!(!db.playlist_exceeds(&query, 10001).unwrap());
        let request = QueryRequest {
            entity: EntityKind::Track,
            query,
            sort: vec![],
            page: 40,
            page_size: 250,
        };
        let ids = db.playlist_ids(&request, 10001).unwrap();
        let paths = db.playlist_paths(&request, 10001).unwrap();
        assert_eq!(paths.len(), ids.len());
        assert_eq!(db.playlist_paths(&request, 2).unwrap(), &paths[..2]);
        let tail = db.execute_query(library, request).unwrap();
        let QueryItems::Tracks(rows) = tail.items else {
            panic!()
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, ids[10000]);
        assert_eq!(rows[0].rel_path, paths[10000]);
        fs::remove_dir_all(root).unwrap();
    }
    fn database_with_tracks() -> (std::path::PathBuf, IndexDatabase, Uuid) {
        let root = temporary_root();
        let database = IndexDatabase::open(root.join("index.sqlite3")).unwrap();
        let library_id = Uuid::new_v4();
        let session = database.scan_session(1).unwrap();
        session
            .upsert_track(&track(
                library_id,
                "Sleep Token/Even in Arcadia/02.flac",
                "Second",
                "Sleep Token",
                "Even in Arcadia",
                2,
            ))
            .unwrap();
        session
            .upsert_track(&track(
                library_id,
                "Sleep Token/Even in Arcadia/01.flac",
                "First",
                "Sleep Token",
                "Even in Arcadia",
                1,
            ))
            .unwrap();
        let mut disc_two = track(
            library_id,
            "Sleep Token/Even in Arcadia/Disc 2/01.flac",
            "Disc Two",
            "Sleep Token",
            "Even in Arcadia",
            1,
        );
        disc_two.disc_no = Some(2);
        disc_two.rating = Some(5);
        disc_two.labels = Some("Driving; Road".into());
        session.upsert_track(&disc_two).unwrap();
        session
            .upsert_track(&track(
                library_id,
                "Other/Other Album/01.flac",
                "Unrelated",
                "Other Artist",
                "Other Album",
                1,
            ))
            .unwrap();
        session.finish().unwrap();
        (root, database, library_id)
    }

    fn track(
        library_id: Uuid,
        path: &str,
        title: &str,
        artist: &str,
        album: &str,
        track_no: i64,
    ) -> IndexedTrack {
        IndexedTrack {
            rating: None,
            labels: None,
            original_credit: None,
            edit_stamp: None,
            id: Uuid::new_v5(&library_id, path.as_bytes()),
            album_key: album_key(
                library_id,
                path,
                Some(artist),
                Some(artist),
                Some(album),
                Some(2025),
                false,
            ),
            rel_path: path.to_owned(),
            title: Some(title.to_owned()),
            artist: Some(artist.to_owned()),
            artists: vec![artist.to_owned()],
            album_artist: Some(artist.to_owned()),
            album: Some(album.to_owned()),
            year: Some(2025),
            track_no: Some(track_no),
            disc_no: Some(1),
            genres: vec!["Metal".to_owned()],
            composer: None,
            duration_ms: Some(180_000),
            codec: Some("flac".to_owned()),
            container: Some("flac".to_owned()),
            sample_rate: Some(48_000),
            bit_depth: Some(24),
            channels: Some(2),
            bitrate: Some(1_000),
            file_size: 100,
            mtime_ns: 1,
            artwork_key: None,
            compilation: false,
        }
    }

    fn temporary_root() -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("basis-query-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        root
    }
}
