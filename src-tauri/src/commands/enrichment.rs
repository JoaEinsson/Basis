use crate::{
    app_state::AppState,
    domain::metadata::comparison_key,
    library::cache::Cache,
    portable::{
        overrides::{stage_cover, CoverPreview, Fields},
        workspace::{read_json, write_bounded_json},
    },
};
use reqwest::{blocking::Client, redirect::Policy, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::{
    fs,
    io::Read,
    path::Path,
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;
mod acoust;
pub use acoust::*;
mod albums;
mod credits;
mod profile;
pub use albums::*;
pub use credits::*;
pub use profile::*;

const LIMIT: u64 = 2 * 1024 * 1024;
static NEXT: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetadataQuery {
    title: String,
    artist: String,
    album: String,
    duration_ms: Option<f64>,
}
#[derive(Clone, Serialize, Deserialize, Type, Debug)]
pub struct Suggestion {
    pub fields: Fields,
    pub edition: String,
    pub score: u8,
}
#[derive(Serialize, Type)]
pub struct Suggestions {
    items: Vec<Suggestion>,
    cached: bool,
}

fn http(art: bool) -> Result<Client, String> {
    let policy = Policy::custom(move |a| {
        let u = a.url();
        if art
            && a.previous().len() < 5
            && u.scheme() == "https"
            && u.port_or_known_default() == Some(443)
            && u.host_str().is_some_and(|h| {
                h == "coverartarchive.org" || h == "archive.org" || h.ends_with(".archive.org")
            })
        {
            a.follow()
        } else {
            a.stop()
        }
    });
    Client::builder()
        .user_agent(concat!(
            "Basis/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/JoaEinsson/Basis)"
        ))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(policy)
        .build()
        .map_err(|_| "Could not start lookup".into())
}
fn retry_wait(delay: Duration) -> Result<Duration, String> {
    if delay > Duration::from_secs(8) {
        return Err("Provider busy. Try again later.".into());
    }
    Ok(delay)
}
fn fetch(url: &str, art: bool) -> Result<Vec<u8>, String> {
    let client = http(art)?;
    let mut next = NEXT.lock().map_err(|_| "Lookup unavailable")?;
    for attempt in 0..3 {
        if let Some(at) = *next {
            sleep(retry_wait(at.saturating_duration_since(Instant::now()))?);
        }
        *next = Some(Instant::now() + Duration::from_millis(1050));
        let response = client
            .get(url)
            .send()
            .map_err(|_| "Could not reach the provider")?;
        match response.status() {
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
                let delay = response
                    .headers()
                    .get("retry-after")
                    .and_then(|s| s.to_str().ok()?.parse::<u64>().ok())
                    .unwrap_or(0)
                    .max(2 << attempt);
                *next = Some(Instant::now() + Duration::from_secs(delay.min(3600)));
                if delay > 8 {
                    break;
                }
                continue;
            }
            StatusCode::NOT_FOUND if art => return Err("No front cover for this edition".into()),
            StatusCode::NOT_FOUND => return Err("No matches".into()),
            StatusCode::BAD_REQUEST => return Err("Check the search terms".into()),
            StatusCode::OK => {}
            _ => return Err("Lookup failed".into()),
        }
        let limit = if art { 12 * 1024 * 1024 } else { LIMIT };
        let mut data = Vec::new();
        response
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|_| "Incomplete response")?;
        if data.len() as u64 > limit {
            return Err("Response too large".into());
        }
        return Ok(data);
    }
    Err("Provider busy. Try again later.".into())
}
fn search_url(q: &MetadataQuery) -> Result<String, String> {
    if q.title.trim().is_empty() {
        return Err("Enter a track title".into());
    }
    query_url(
        "recording",
        &[
            ("recording", &q.title),
            ("artist", &q.artist),
            ("release", &q.album),
        ],
        "8",
    )
}
fn query_url(endpoint: &str, terms: &[(&str, &str)], limit: &str) -> Result<String, String> {
    let mut parts = vec![];
    for (key, v) in terms {
        let value = v.trim();
        if value.len() > 512 || value.chars().any(char::is_control) {
            return Err("Check the search terms".into());
        }
        if !value.is_empty() {
            parts.push(format!(
                "{}:\"{}\"",
                key,
                value.replace('\\', "\\\\").replace('"', "\\\"")
            ));
        }
    }
    Ok(reqwest::Url::parse_with_params(
        &format!("https://musicbrainz.org/ws/2/{endpoint}/"),
        [
            ("query", parts.join(" AND ").as_str()),
            ("fmt", "json"),
            ("limit", limit),
        ],
    )
    .map_err(|_| "Invalid query")?
    .into())
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn text(v: &Value) -> &str {
    v.as_str()
        .filter(|s| s.len() <= 512 && !s.chars().any(char::is_control))
        .unwrap_or_default()
        .trim()
}
fn credit(v: &Value) -> String {
    array(&v["artist-credit"])
        .iter()
        .take(16)
        .map(|c| {
            let mut n = text(&c["name"]);
            if n.is_empty() {
                n = text(&c["artist"]["name"])
            }
            let join = c["joinphrase"]
                .as_str()
                .filter(|s| s.len() < 48 && !s.chars().any(char::is_control))
                .unwrap_or_default();
            format!("{n}{join}")
        })
        .collect()
}
fn id(v: &Value) -> Option<String> {
    Uuid::parse_str(text(&v["id"])).ok().map(|u| u.to_string())
}
fn parse(v: &Value, q: &MetadataQuery) -> Result<Vec<Suggestion>, String> {
    if !v["recordings"].is_array() {
        return Err("Invalid MusicBrainz response".into());
    }
    let mut items = vec![];
    for rec in array(&v["recordings"]).iter().take(8) {
        let Some(rid) = id(rec) else { continue };
        let title = text(&rec["title"]);
        if title.is_empty() {
            continue;
        }
        let artist = credit(rec);
        let matches = |s: &str, t: &str| !s.is_empty() && comparison_key(s) == comparison_key(t);
        let duration = q
            .duration_ms
            .zip(rec["length"].as_f64())
            .is_some_and(|(a, b)| (a - b).abs() <= 2500.);
        let releases = array(&rec["releases"]);
        for rel in releases
            .iter()
            .take(10)
            .chain(releases.is_empty().then_some(&Value::Null))
        {
            let album = text(&rel["title"]);
            let score = 40 * u8::from(matches(title, &q.title))
                + 30 * u8::from(matches(&artist, &q.artist))
                + 15 * u8::from(matches(album, &q.album))
                + 15 * u8::from(duration);
            let mut fields = Fields::new();
            let mut set = |k: &str, s: &str| {
                if !s.is_empty() && s.len() <= 1024 {
                    fields.insert(k.into(), s.to_string());
                }
            };
            set("title", title);
            set("artist", &artist);
            set("recordingId", &rid);
            if array(&rec["artist-credit"]).len() == 1 {
                if let Some(a) = id(&rec["artist-credit"][0]["artist"]) {
                    set("artistId", &a);
                }
            }
            if let Some(release) = id(rel) {
                set("releaseId", &release);
                set("album", album);
                set("albumArtist", &credit(rel));
                set("date", text(&rel["date"]));
                // A recording can occur more than once on the same release.
                if let [medium] = array(&rel["media"]) {
                    let position = |v: &Value| {
                        v.as_u64()
                            .or_else(|| v.as_str()?.parse().ok())
                            .filter(|n| (1..=9999).contains(n))
                    };
                    if let Some(disc) = position(&medium["position"]) {
                        set("disc", &disc.to_string());
                    }
                    if let [track] = array(&medium["track"]) {
                        if let Some(n) =
                            position(&track["position"]).or_else(|| position(&track["number"]))
                        {
                            set("track", &n.to_string());
                        }
                    }
                }
            }
            let edition = [
                album,
                text(&rel["date"]),
                text(&rel["country"]),
                text(&rel["media"][0]["format"]),
                text(&rel["disambiguation"]),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            items.push(Suggestion {
                fields,
                edition,
                score,
            });
        }
    }
    items.sort_by_key(|r| std::cmp::Reverse(r.score));
    Ok(items)
}
fn lookup(dir: &Path, q: MetadataQuery, refresh: bool) -> Result<Suggestions, String> {
    let url = search_url(&q)?;
    let (items, cached) = cached_response(dir, &url, refresh, false, |v| parse(v, &q))?;
    Ok(Suggestions { items, cached })
}
fn cached_response<T>(
    dir: &Path,
    url: &str,
    refresh: bool,
    art: bool,
    parse: impl Fn(&Value) -> Result<T, String>,
) -> Result<(T, bool), String> {
    let key = blake3::hash(url.as_bytes()).to_hex();
    let path = dir.join(format!("{key}.json"));
    if !refresh
        && fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|a| a < Duration::from_secs(7 * 86400))
    {
        if let Ok(v) = read_json::<Value>(&path, "MusicBrainz", LIMIT) {
            if let Ok(items) = parse(&v) {
                return Ok((items, true));
            }
        }
    }
    let v: Value =
        serde_json::from_slice(&fetch(url, art)?).map_err(|_| "Invalid MusicBrainz response")?;
    let items = parse(&v)?;
    if write_bounded_json(&path, &v, LIMIT).is_ok() {
        Cache::Metadata.maintain(dir);
    }
    Ok((items, false))
}
#[tauri::command]
#[specta::specta]
pub async fn metadata_lookup(
    app: AppHandle,
    query: MetadataQuery,
    refresh: bool,
) -> Result<Suggestions, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("basis/musicbrainz");
    tauri::async_runtime::spawn_blocking(move || lookup(&dir, query, refresh))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
#[specta::specta]
pub async fn metadata_lookup_cover(
    state: State<'_, AppState>,
    release: Uuid,
) -> Result<CoverPreview, String> {
    let id = state
        .active_library()?
        .ok_or("Select a library")?
        .summary
        .library_id;
    tauri::async_runtime::spawn_blocking(move || {
        stage_cover(
            id,
            &fetch(
                &format!("https://coverartarchive.org/release/{release}/front-1200"),
                true,
            )?,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_retry_after_rejects_followup_without_blocking_the_worker() {
        assert!(retry_wait(Duration::from_secs(3600)).is_err());
        assert_eq!(
            retry_wait(Duration::from_millis(1050)).unwrap(),
            Duration::from_millis(1050)
        );
    }
    #[test]
    fn numbers_only_unambiguous_recording_positions() {
        let q = MetadataQuery {
            title: "Sample".into(),
            artist: "Artist".into(),
            album: "Collection".into(),
            duration_ms: None,
        };
        let v = serde_json::json!({"recordings": [{
            "id": Uuid::new_v4(), "title": q.title, "releases": [
                {"id": Uuid::new_v4(), "media": [{"position": "2", "track": [{"number": "03"}]}]},
                {"id": Uuid::new_v4(), "media": [{"position": 1, "track": [{"position": 1}, {"position": 3}]}]},
                {"id": Uuid::new_v4(), "media": [{"position": 1}, {"position": 2}]}
            ]
        }]});
        let items = parse(&v, &q).unwrap();
        assert_eq!(items[0].fields["disc"], "2");
        assert_eq!(items[0].fields["track"], "3");
        assert!(!items[1].fields.contains_key("track"));
        assert!(!items[2].fields.contains_key("disc"));
    }
    #[test]
    fn offline_edition_ranking_and_cache() {
        let q = MetadataQuery {
            title: "A \"song\"".into(),
            artist: "Sample".into(),
            album: "Collection".into(),
            duration_ms: Some(123000.),
        };
        let v = serde_json::json!({"recordings":[{"id":Uuid::new_v4(),"title":q.title,"artist-credit":[{"name":"Sample"}],"length":124000,"releases":[{"id":Uuid::new_v4(),"title":"Other"},{"id":Uuid::new_v4(),"title":"Collection","country":"BR","date":"2020"}]}]});
        let d = tempfile::tempdir().unwrap();
        let url = search_url(&q).unwrap();
        assert!(url.contains("%5C%22song"));
        write_bounded_json(
            &d.path()
                .join(format!("{}.json", blake3::hash(url.as_bytes()).to_hex())),
            &v,
            LIMIT,
        )
        .unwrap();
        let out = lookup(d.path(), q, false).unwrap();
        assert!(out.cached);
        assert_eq!(out.items.len(), 2);
        assert_eq!(out.items[0].score, 100);
        assert_eq!(out.items[0].edition, "Collection · 2020 · BR");
    }
}
