use super::{artist_key, map_track, sql_error, IndexDatabase, TrackDto, Uuid, TRACK_COLUMNS};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ReportKind {
    History,
    Rankings,
    Duplicates,
    Metadata,
    Collections,
}

#[derive(Clone, Debug, Deserialize, Serialize, Type)]
pub struct HistoryCursor {
    at: f64,
    id: String,
}

#[derive(Serialize, Type)]
pub struct Ranking {
    key: Uuid,
    name: String,
    credit: Option<String>,
    plays: u32,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReportRow {
    track: TrackDto,
    album_key: String,
    pub(super) played_at: Option<f64>,
    conflict: bool,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryReport {
    pub total: u32,
    pub rows: Vec<ReportRow>,
    pub albums: Vec<Ranking>,
    pub artists: Vec<Ranking>,
    pub has_more: bool,
    pub cursor: Option<HistoryCursor>,
}

const PLAYS: &str = "FROM indexed_plays p JOIN tracks t ON t.rel_path=p.rel_path";
const PERIOD: &str = "WHERE p.played_at>=?1 AND p.played_at<?2";

// Compare adjacent durations within each credit instead of an all-pairs join.
const DUPLICATES: &str = "
    SELECT id,NULL at_ms,0 conflict,credit_key FROM (
        SELECT tracks.id,duration_ms,credit.normalized_artist credit_key,LAG(duration_ms) OVER w prev,LEAD(duration_ms) OVER w following
        FROM tracks JOIN track_artists credit ON credit.track_id=tracks.id AND credit.position=0 WHERE title_search<>'' AND credit.normalized_artist<>'' AND duration_ms>0
        WINDOW w AS (PARTITION BY title_search,credit.normalized_artist ORDER BY duration_ms,rel_path)
    ) WHERE duration_ms-prev<=2000 OR following-duration_ms<=2000";

const METADATA: &str = "
    SELECT id,NULL at_ms,conflict FROM (
        SELECT id,title,artist,album,year,track_no,artwork_key,
            (COALESCE(track_no,0)>0 AND COALESCE(album,'')<>'' AND COUNT(*) OVER
            (PARTITION BY album_key,COALESCE(NULLIF(disc_no,0),1),track_no)>1) conflict
        FROM tracks
    ) WHERE conflict OR COALESCE(TRIM(title),'')='' OR COALESCE(TRIM(artist),'')=''
        OR COALESCE(TRIM(album),'')='' OR COALESCE(year,0)<=0
        OR COALESCE(track_no,0)<=0 OR artwork_key IS NULL";

const COLLECTIONS: &str = "
    SELECT MIN(id) id,NULL at_ms,0 conflict FROM tracks
    WHERE COALESCE(TRIM(album),'')<>'' GROUP BY album_key
    HAVING MAX(compilation)=1 OR COUNT(DISTINCT COALESCE(NULLIF(disc_no,0),1))>1";

fn ranking(
    db: &Connection,
    library: Uuid,
    from: i64,
    until: i64,
    artists: bool,
) -> rusqlite::Result<Vec<Ranking>> {
    let sql = if artists {
        format!(
            "SELECT MIN(a.artist),NULL,NULL,COUNT(*) n {PLAYS}
 JOIN track_artists a ON a.track_id=t.id AND a.position=0 {PERIOD}
 GROUP BY a.normalized_artist ORDER BY n DESC,1,a.normalized_artist LIMIT 6"
        )
    } else {
        format!("SELECT MIN(t.album), CASE WHEN MAX(t.compilation)=1 THEN 'Various Artists' ELSE COALESCE(MIN(t.album_artist),MIN(t.artist)) END,t.album_key,COUNT(*) n {PLAYS} {PERIOD}
 AND NULLIF(TRIM(t.album),'') IS NOT NULL GROUP BY t.album_key ORDER BY n DESC,1,t.album_key LIMIT 6")
    };
    let mut stmt = db.prepare(&sql)?;
    let results = stmt
        .query_map([from, until], |r| {
            let name: String = r.get(0)?;
            let key = if artists {
                artist_key(library, &name)
            } else {
                Uuid::parse_str(&r.get::<_, String>(2)?)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?
            };
            Ok(Ranking {
                key,
                name,
                credit: r.get(1)?,
                plays: r.get(3)?,
            })
        })?
        .collect();
    results
}

impl IndexDatabase {
    pub fn insights(
        &self,
        library: Uuid,
        kind: ReportKind,
        from: Option<f64>,
        until: f64,
        page: u32,
        cursor: Option<HistoryCursor>,
    ) -> Result<LibraryReport, String> {
        if !until.is_finite() || from.is_some_and(|f| !f.is_finite() || f >= until) {
            return Err("Invalid date range".into());
        }
        let from = from.map_or(i64::MIN, |f| f as i64);
        let until = until as i64;
        let mut db = self.connect()?;
        let tx = db.transaction().map_err(sql_error)?;
        let mut report = LibraryReport {
            total: 0,
            rows: vec![],
            albums: vec![],
            artists: vec![],
            has_more: false,
            cursor: None,
        };
        let (source, order) = match kind {
            ReportKind::Rankings => {
                report.albums = ranking(&tx, library, from, until, false).map_err(sql_error)?;
                report.artists = ranking(&tx, library, from, until, true).map_err(sql_error)?;
                return Ok(report);
            }
            ReportKind::History => {
                report.total = tx
                    .query_row(
                        &format!("SELECT COUNT(*) {PLAYS} {PERIOD}"),
                        [from, until],
                        |r| r.get(0),
                    )
                    .map_err(sql_error)?;
                let mut values = vec![
                    rusqlite::types::Value::Integer(from),
                    rusqlite::types::Value::Integer(until),
                ];
                let boundary = if let Some(c) = cursor {
                    if !c.at.is_finite() || c.id.len() > 64 {
                        return Err("Invalid history cursor".into());
                    }
                    values.push((c.at as i64).into());
                    values.push(c.id.into());
                    "AND (p.played_at,p.event_id)<(?3,?4)"
                } else {
                    ""
                };
                let sql = format!(
                    "SELECT {TRACK_COLUMNS},t.album_key,p.played_at,p.event_id
                     {PLAYS} {PERIOD} {boundary}
                     ORDER BY p.played_at DESC,p.event_id DESC LIMIT 51"
                );
                let mut stmt = tx.prepare(&sql).map_err(sql_error)?;
                let mut rows = stmt
                    .query(rusqlite::params_from_iter(values))
                    .map_err(sql_error)?;
                while let Some(row) = rows.next().map_err(sql_error)? {
                    if report.rows.len() == 50 {
                        report.has_more = true;
                        break;
                    }
                    let at = row.get::<_, i64>("played_at").map_err(sql_error)? as f64;
                    report.cursor = Some(HistoryCursor {
                        at,
                        id: row.get("event_id").map_err(sql_error)?,
                    });
                    report.rows.push(ReportRow {
                        track: map_track(row).map_err(sql_error)?,
                        album_key: row.get("album_key").map_err(sql_error)?,
                        played_at: Some(at),
                        conflict: false,
                    });
                }
                return Ok(report);
            }
            ReportKind::Duplicates => (
                DUPLICATES.to_owned(),
                "t.title_search,r.credit_key,t.duration_ms,t.rel_path",
            ),
            ReportKind::Metadata => (
                METADATA.to_owned(),
                "t.album_key,t.disc_no,t.track_no,t.rel_path",
            ),
            ReportKind::Collections => (COLLECTIONS.to_owned(), "t.album_search,t.album_key"),
        };
        // Only the fixed projections and ordering above are interpolated.
        let sql = format!(
            "WITH report AS ({source}), page AS (
            SELECT r.*,COUNT(*) OVER () AS total FROM report r JOIN tracks t ON t.id=r.id
            ORDER BY {order} LIMIT 51 OFFSET ?3)
            SELECT {TRACK_COLUMNS}, t.album_key, r.at_ms, r.conflict, r.total
            FROM page r JOIN tracks t ON t.id=r.id ORDER BY {order}"
        );
        let mut stmt = tx.prepare(&sql).map_err(sql_error)?;
        let mut rows = stmt
            .query(params![from, until, i64::from(page) * 50])
            .map_err(sql_error)?;
        while let Some(row) = rows.next().map_err(sql_error)? {
            if report.rows.len() == 50 {
                report.has_more = true;
                break;
            }
            report.total = row.get("total").map_err(sql_error)?;
            report.rows.push(ReportRow {
                track: map_track(row).map_err(sql_error)?,
                album_key: row.get("album_key").map_err(sql_error)?,
                played_at: row.get("at_ms").map_err(sql_error)?,
                conflict: row.get("conflict").map_err(sql_error)?,
            });
        }
        Ok(report)
    }
}
