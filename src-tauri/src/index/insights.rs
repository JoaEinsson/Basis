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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub summary: Option<ListeningSummary>,
    pub total: u32,
    pub rows: Vec<ReportRow>,
    pub albums: Vec<Ranking>,
    pub artists: Vec<Ranking>,
    pub has_more: bool,
    pub cursor: Option<HistoryCursor>,
}

const PLAYS: &str = "FROM indexed_plays p JOIN tracks t ON t.rel_path=p.rel_path";
const PERIOD: &str = "WHERE p.skipped=0 AND p.played_at>=?1 AND p.played_at<?2";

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
            summary: None,
            total: 0,
            rows: vec![],
            albums: vec![],
            artists: vec![],
            has_more: false,
            cursor: None,
        };
        let (source, order) = match kind {
            ReportKind::Rankings => {
                report.summary = Some(summary(&tx, from, until).map_err(sql_error)?);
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

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ListeningSummary {
    pub seconds: f64,
    pub previous_seconds: Option<f64>,
    pub plays: u32,
    pub skips: u32,
    pub discoveries: u32,
    pub complete_albums: u32,
    pub genres: Vec<(String, u32)>,
    pub months: Vec<(String, u32)>,
    pub hours: Vec<(String, u32)>,
    pub active_days: u32,
    pub top_tracks: Vec<RankedTrack>,
}
#[derive(Serialize, Type)]
pub struct RankedTrack {
    pub track: TrackDto,
    pub plays: u32,
}

fn previous_start(db: &Connection, from: i64, until: i64) -> rusqlite::Result<Option<i64>> {
    let calendar: Option<i64> = db.query_row(
        "WITH local(d) AS (SELECT datetime(?1/1000,'unixepoch','localtime'))
         SELECT CASE
           WHEN unixepoch(d,'start of year','utc')*1000=?1 AND unixepoch(d,'+1 year','utc')*1000=?2
           THEN unixepoch(d,'-1 year','utc')*1000
           WHEN unixepoch(d,'start of month','utc')*1000=?1 AND unixepoch(d,'+1 month','utc')*1000=?2
           THEN unixepoch(d,'-1 month','utc')*1000
         END FROM local", [from,until], |row| row.get(0))?;
    Ok(calendar.or_else(|| {
        until
            .checked_sub(from)
            .and_then(|length| from.checked_sub(length))
    }))
}

fn summary(db: &Connection, from: i64, until: i64) -> rusqlite::Result<ListeningSummary> {
    let range = [from, until];
    let totals="SELECT COALESCE(SUM(MIN(p.seconds,86400)),0),COUNT(*) FILTER(WHERE p.skipped=0),COUNT(*) FILTER(WHERE p.skipped=1) FROM indexed_plays p WHERE p.played_at>=?1 AND p.played_at<?2";
    let (seconds, plays, skips) =
        db.query_row(totals, range, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let previous_seconds = if let Some(before) = previous_start(db, from, until)? {
        Some(db.query_row(totals, [before, from], |r| r.get(0))?)
    } else {
        None
    };
    let discoveries=db.query_row("SELECT COUNT(*) FROM (SELECT rel_path FROM indexed_plays WHERE skipped=0 GROUP BY rel_path HAVING MIN(played_at)>=?1 AND MIN(played_at)<?2)",range,|r|r.get(0))?;
    let complete_albums=db.query_row("WITH played AS (SELECT DISTINCT rel_path FROM indexed_plays WHERE skipped=0 AND played_at>=?1 AND played_at<?2) SELECT COUNT(*) FROM (SELECT t.album_key FROM tracks t LEFT JOIN played p ON t.rel_path=p.rel_path WHERE TRIM(t.album)<>'' GROUP BY t.album_key HAVING COUNT(*)>1 AND COUNT(*)=COUNT(p.rel_path))",range,|r|r.get(0))?;
    let groups = |expr: &str, join: &str, order: &str| -> rusqlite::Result<Vec<(String, u32)>> {
        let mut stmt = db.prepare(&format!(
            "SELECT {expr}, COUNT(*) n {PLAYS} {join} {PERIOD} GROUP BY 1 ORDER BY {order}"
        ))?;
        let result = stmt
            .query_map(range, |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect();
        result
    };
    let active_days=db.query_row("SELECT COUNT(DISTINCT date(played_at/1000,'unixepoch','localtime')) FROM indexed_plays WHERE played_at>=?1 AND played_at<?2 AND skipped=0",range,|r|r.get(0))?;
    let mut stmt=db.prepare(&format!("WITH top AS (SELECT p.rel_path,COUNT(*) n {PLAYS} {PERIOD} GROUP BY p.rel_path ORDER BY n DESC,p.rel_path LIMIT 10)
        SELECT {TRACK_COLUMNS},top.n FROM top JOIN tracks t ON t.rel_path=top.rel_path ORDER BY top.n DESC,t.rel_path"))?;
    let top_tracks = stmt
        .query_map(range, |r| {
            Ok(RankedTrack {
                track: map_track(r)?,
                plays: r.get("n")?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ListeningSummary {
        active_days,
        top_tracks,
        seconds,
        previous_seconds,
        plays,
        skips,
        discoveries,
        complete_albums,
        genres: groups(
            "g.genre",
            "JOIN track_genres g ON g.track_id=t.id AND g.position=0",
            "n DESC,1 LIMIT 6",
        )?,
        months: groups(
            "COALESCE(strftime('%Y-%m',p.played_at/1000,'unixepoch','localtime'),'?')",
            "",
            "1 DESC LIMIT 12",
        )?,
        hours: groups(
            "COALESCE(strftime('%H',p.played_at/1000,'unixepoch','localtime'),'?')",
            "",
            "n DESC,1 LIMIT 3",
        )?,
    })
}

#[test]
fn compares_calendar_months_and_years_across_leap_days() {
    let db = Connection::open_in_memory().unwrap();
    let local = |d: &str| {
        db.query_row("SELECT unixepoch(?1,'utc')*1000", [d], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };
    for (a, b, c) in [
        ("2024-01-01", "2024-02-01", "2024-03-01"),
        ("2023-01-01", "2024-01-01", "2025-01-01"),
    ] {
        assert_eq!(
            previous_start(&db, local(b), local(c)).unwrap(),
            Some(local(a))
        );
    }
    assert_eq!(previous_start(&db, 12000, 15000).unwrap(), Some(9000));
}
