use super::{
    map_track, query_album_by_key, sql_error, track_select, AlbumDto, IndexDatabase, TrackDto, Uuid,
};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BinaryHeap, HashSet};

#[derive(Clone, Copy, Debug, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Mix {
    Daily,
    Rediscover,
    BSide,
    Season,
    Albums,
}

#[derive(Serialize, Type, Default)]
pub struct Discovery {
    pub tracks: Vec<TrackDto>,
    pub albums: Vec<AlbumDto>,
}

const DAY: i64 = 86400;
const MIX_SIZE: usize = 30;
const POOL: usize = MIX_SIZE * 8;
const DAILY: &str = "SELECT t.id, COALESCE(a.normalized_artist,''), t.album_key,
  1 + t.favorite*3 + (COALESCE(t.rating,0)>=4)*2 + MIN(t.play_count,4) + (t.play_count=0)*2,
  COALESCE(t.last_recent,t.last_played,0)>?1
  FROM tracks t LEFT JOIN track_artists a ON a.track_id=t.id AND a.position=0
  WHERE COALESCE(t.rating,3)>1";

const REDISCOVER: &str = "SELECT t.id FROM tracks t
  WHERE t.last_played IS NOT NULL AND MAX(t.last_played, COALESCE(t.last_recent,0))<?1
  AND (t.favorite OR t.rating>=4 OR t.play_count>=3) AND COALESCE(t.rating,3)>1
  ORDER BY t.favorite DESC,t.play_count DESC,t.last_played,t.id LIMIT 30";
const B_SIDE: &str = "WITH favorites AS (
  SELECT a.normalized_artist, SUM(t.play_count+4*t.favorite+2*(COALESCE(t.rating,0)>=4)) affinity
  FROM tracks t JOIN track_artists a ON a.track_id=t.id AND a.position=0
  WHERE a.normalized_artist<>'' GROUP BY 1 HAVING affinity>=3 ORDER BY affinity DESC,1 LIMIT 15
  ), picks AS (
  SELECT t.id, f.affinity, ROW_NUMBER() OVER (PARTITION BY a.normalized_artist
      ORDER BY t.play_count,t.last_played,t.id) AS position
  FROM favorites f JOIN track_artists a ON a.normalized_artist=f.normalized_artist AND a.position=0
  JOIN tracks t ON t.id=a.track_id
  WHERE t.play_count<=1 AND t.favorite=0 AND COALESCE(t.rating,3) BETWEEN 2 AND 3
  AND COALESCE(t.last_recent,t.last_played,0)<?1)
  SELECT id FROM picks ORDER BY position,affinity DESC,id LIMIT 30";
const SEASON:&str="SELECT t.id FROM indexed_plays p JOIN tracks t ON p.rel_path=t.rel_path
  WHERE p.skipped=0 AND p.played_at<?1
  AND strftime('%m',p.played_at/1000,'unixepoch','localtime')=strftime('%m',?1/1000,'unixepoch','localtime')
  AND strftime('%Y',p.played_at/1000,'unixepoch','localtime')<strftime('%Y',?1/1000,'unixepoch','localtime')
  GROUP BY t.id ORDER BY COUNT(*) DESC,MAX(p.played_at) DESC,t.id LIMIT 30";

fn random_key(day: &str, id: &str) -> u64 {
    let mut hash = blake3::Hasher::new();
    hash.update(day.as_bytes());
    hash.update(id.as_bytes());
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&hash.finalize().as_bytes()[..8]);
    u64::from_le_bytes(bytes)
}

fn daily(
    db: &Connection,
    day: &str,
    now: i64,
    excluded: &HashSet<Uuid>,
) -> rusqlite::Result<Vec<String>> {
    // Keep only a bounded sample of IDs and credits, even for very large libraries.
    let mut stmt = db.prepare(DAILY)?;
    let mut rows = stmt.query([(now - 2 * DAY) * 1000])?;
    let mut pool = BinaryHeap::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if !excluded.is_empty() && Uuid::parse_str(&id).is_ok_and(|id| excluded.contains(&id)) {
            continue;
        }
        let weight: i64 = row.get(3)?;
        let rank = random_key(day, &id) / weight.max(1) as u64;
        let recent: bool = row.get(4)?;
        if pool.len() == POOL
            && pool
                .peek()
                .is_some_and(|(r, k, _, _, _)| (*r, *k) < (recent, rank))
        {
            continue;
        }
        pool.push((
            recent,
            rank,
            id,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ));
        if pool.len() > POOL {
            pool.pop();
        }
    }
    let mut pool = pool.into_sorted_vec();
    let mut picks = Vec::new();
    let mut last = String::new();
    let mut last_album = String::new();
    while picks.len() < MIX_SIZE && !pool.is_empty() {
        let i = pool
            .iter()
            .position(|(_, _, _, artist, album)| {
                (artist.is_empty() || *artist != last) && *album != last_album
            })
            .unwrap_or(0);
        let (_, _, id, artist, album) = pool.remove(i);
        last = artist;
        last_album = album;
        picks.push(id);
    }
    Ok(picks)
}

fn albums(db: &Connection, day: &str, now: i64) -> rusqlite::Result<Vec<AlbumDto>> {
    let mut stmt = db.prepare(
        "SELECT album_key, MAX(COALESCE(last_recent,last_played,0)) FROM tracks
        WHERE NULLIF(TRIM(album),'') IS NOT NULL GROUP BY album_key HAVING COUNT(*)>1",
    )?;
    let mut rows = stmt.query([])?;
    let mut picks = BinaryHeap::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let last: i64 = row.get(1)?;
        picks.push((last > (now - 7 * DAY) * 1000, random_key(day, &key), key));
        if picks.len() > 6 {
            picks.pop();
        }
    }
    let mut result = vec![];
    for (_, _, key) in picks.into_sorted_vec() {
        let id = Uuid::parse_str(&key).map_err(|_| rusqlite::Error::InvalidQuery)?;
        if let Some(album) =
            query_album_by_key(db, id).map_err(|_| rusqlite::Error::InvalidQuery)?
        {
            result.push(album);
        }
    }
    Ok(result)
}

impl IndexDatabase {
    pub fn discovery(&self, mix: Mix, now: i64) -> Result<Discovery, String> {
        self.discover_except(mix, now, &HashSet::new())
    }
    pub(crate) fn discover_except(
        &self,
        mix: Mix,
        now: i64,
        excluded: &HashSet<Uuid>,
    ) -> Result<Discovery, String> {
        let mut db = self.connect()?;
        let tx = db.transaction().map_err(sql_error)?;
        let day: String = tx
            .query_row("SELECT date(?1,'unixepoch','localtime')", [now], |r| {
                r.get(0)
            })
            .map_err(sql_error)?;
        if mix == Mix::Albums {
            return Ok(Discovery {
                albums: albums(&tx, &day, now).map_err(sql_error)?,
                ..Default::default()
            });
        }
        let ids = if mix == Mix::Daily {
            daily(&tx, &day, now, excluded).map_err(sql_error)?
        } else {
            let (sql, days) = match mix {
                Mix::Rediscover => (REDISCOVER, 90),
                Mix::BSide => (B_SIDE, 7),
                Mix::Season => (SEASON, 0),
                _ => return Err("Unknown mix".into()),
            };
            let mut stmt = tx.prepare(sql).map_err(sql_error)?;
            let rows = stmt
                .query_map([(now - days * DAY) * 1000], |row| row.get(0))
                .map_err(sql_error)?;
            rows.collect::<rusqlite::Result<Vec<String>>>()
                .map_err(sql_error)?
        };
        let mut stmt = tx
            .prepare(&format!("{} WHERE t.id=?1", track_select()))
            .map_err(sql_error)?;
        let mut tracks = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(track) = stmt
                .query_row([id], map_track)
                .optional()
                .map_err(sql_error)?
            {
                tracks.push(track);
            }
        }
        Ok(Discovery {
            tracks,
            albums: vec![],
        })
    }
}
