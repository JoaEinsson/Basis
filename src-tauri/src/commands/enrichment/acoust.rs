use super::*;
use crate::integrations::vault::{self, AcoustKeys};
use crate::portable::paths::resolve_inside_root;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
const DECODE: &str = "Could not identify this audio file.";
const INVALID: &str = "Invalid AcoustID response.";
const KEYS: &str = "Check the AcoustID keys in Settings.";
const BUSY: &str = "Identification in progress.";
const RETRY: &str = "AcoustID is busy. Try again later.";
static NEXT_LOOKUP: Mutex<Option<Instant>> = Mutex::new(None);
static CURRENT: Mutex<Option<(Uuid, Arc<AtomicBool>)>> = Mutex::new(None);
const CANCELLED: &str = "Search cancelled";

#[tauri::command]
#[specta::specta]
pub fn cancel_identification(request_id: Uuid) {
    if let Ok(guard) = CURRENT.lock() {
        if let Some((id, flag)) = &*guard {
            if *id == request_id {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
}
struct Running(Uuid);
impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut current) = CURRENT.lock() {
            if current.as_ref().is_some_and(|(id, _)| *id == self.0) {
                current.take();
            }
        }
    }
}

#[derive(Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum AcoustAction {
    Status,
    ApplicationPage,
    UserPage,
    Save { client: String, user: String },
    Remove,
}
fn valid_key(key: &str) -> bool {
    (1..=128).contains(&key.len())
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
fn checked(keys: AcoustKeys) -> Result<AcoustKeys, String> {
    if !valid_key(&keys.client) || !valid_key(&keys.user) {
        return Err(KEYS.into());
    }
    Ok(keys)
}
#[tauri::command]
#[specta::specta]
pub async fn acoust_settings(action: AcoustAction) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || match action {
        AcoustAction::Status => Ok(vault::acoust_keys()?.is_some()),
        AcoustAction::ApplicationPage | AcoustAction::UserPage => {
            let url = if matches!(action, AcoustAction::UserPage) {
                "https://acoustid.org/api-key"
            } else {
                "https://acoustid.org/new-application"
            };
            open::that(url).map_err(|_| "Could not open your browser")?;
            Ok(false)
        }
        AcoustAction::Save { client, user } => {
            vault::update_acoust_keys(Some(checked(AcoustKeys { client, user })?))?;
            Ok(true)
        }
        AcoustAction::Remove => {
            vault::update_acoust_keys(None)?;
            Ok(false)
        }
    })
    .await
    .map_err(|_| "AcoustID unavailable.")?
}

struct Print {
    duration: u32,
    data: String,
}
fn fingerprint(
    path: &Path,
    duration_ms: Option<f64>,
    cancel: &AtomicBool,
) -> Result<Print, String> {
    let metadata = fs::metadata(path).map_err(|_| DECODE)?;
    if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 * 1024u64 {
        return Err(DECODE.into());
    }
    let mut decoder =
        voxio::AnalysisDecoder::open(path.to_str().ok_or(DECODE)?).map_err(|_| DECODE)?;
    let (rate, channels) = (decoder.sample_rate(), decoder.channels());
    if !(8000..=384000).contains(&rate) || !(1..=16).contains(&channels) {
        return Err(DECODE.into());
    }
    let duration = duration_ms
        .map(|d| d / 1000.)
        .or_else(|| decoder.duration());
    let config = Configuration::default();
    let mut fp = Fingerprinter::new(&config);
    fp.start(rate, channels as u32).map_err(|_| DECODE)?;
    let mut frames = 0;
    let limit = rate as usize * 120;
    let mut buf = Vec::new();
    let start = Instant::now();
    while frames < limit {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        if start.elapsed() > Duration::from_secs(90) {
            return Err(DECODE.into());
        }
        let Some(packet) = decoder.next_packet().map_err(|_| DECODE)? else {
            break;
        };
        if packet.is_empty() || packet.len() % channels != 0 {
            return Err(DECODE.into());
        }
        let n = (packet.len() / channels).min(limit - frames);
        for part in packet[..n * channels].chunks(4096 * channels) {
            buf.clear();
            buf.extend(part.iter().map(|x| (x * 32768.).round() as i16));
            fp.consume(&buf);
        }
        frames += n;
    }
    if frames < rate as usize * 4 {
        return Err("Track too short to identify.".into());
    }
    fp.finish();
    let duration = if frames < limit {
        frames as f64 / rate as f64
    } else {
        duration.ok_or(DECODE)?
    };
    if !(4.0..=86400.).contains(&duration) || fp.fingerprint().is_empty() {
        return Err(DECODE.into());
    }
    let compressed = FingerprintCompressor::from(&config).compress(fp.fingerprint());
    Ok(Print {
        duration: duration.round() as u32,
        data: URL_SAFE_NO_PAD.encode(compressed),
    })
}

fn parse_matches(data: &Value) -> Result<Suggestions, String> {
    if data["error"]["code"] == 21 {
        return Err(KEYS.into());
    }
    if data["status"] != "ok" {
        return Err(INVALID.into());
    }
    let mut matches = BTreeMap::<String, Suggestion>::new();
    for hit in data["results"].as_array().ok_or(INVALID)?.iter().take(50) {
        let Some(score) = hit["score"].as_f64().filter(|s| (0.0..=1.0).contains(s)) else {
            continue;
        };
        let score = (score * 100.).round() as u8;
        for rec in array(&hit["recordings"]).iter().take(50) {
            let Some(rid) = id(rec) else { continue };
            let title = text(&rec["title"]);
            if title.is_empty() || matches.get(&rid).is_some_and(|s| s.score >= score) {
                continue;
            }
            let mut fields = Fields::from([
                ("title".into(), title.into()),
                ("recordingId".into(), rid.clone()),
            ]);
            let artists = array(&rec["artists"]);
            let mut names = String::new();
            for (index, a) in artists.iter().take(16).enumerate() {
                if index > 0
                    && artists[index - 1]["joinphrase"]
                        .as_str()
                        .unwrap_or_default()
                        .is_empty()
                {
                    names.push_str(", ");
                }
                names.push_str(text(&a["name"]));
                if let Some(join) = a["joinphrase"]
                    .as_str()
                    .filter(|s| s.len() <= 48 && !s.chars().any(char::is_control))
                {
                    names.push_str(join)
                }
            }
            if !names.trim().is_empty() && names.len() <= 1024 {
                fields.insert("artist".into(), names.trim().to_string());
            }
            if let [a] = artists {
                if let Some(artist) = id(a) {
                    fields.insert("artistId".into(), artist);
                }
            }
            let edition = array(&rec["releasegroups"])
                .iter()
                .find_map(|r| {
                    let title = text(&r["title"]);
                    (!title.is_empty()).then(|| title.to_owned())
                })
                .unwrap_or_default();
            matches.insert(
                rid,
                Suggestion {
                    fields,
                    edition,
                    score,
                },
            );
        }
    }
    let mut items = matches.into_values().collect::<Vec<_>>();
    items.sort_by_key(|s| std::cmp::Reverse(s.score));
    items.truncate(20);
    Ok(Suggestions {
        items,
        cached: false,
    })
}

fn request(
    client: &Client,
    keys: &AcoustKeys,
    print: &Print,
) -> Result<reqwest::blocking::Request, String> {
    let mut req = client.post("https://api.acoustid.org/v2/lookup");
    for (header, key) in [
        ("Acoustid-App-Key", &keys.client),
        ("Acoustid-User-Key", &keys.user),
    ] {
        if !key.is_empty() {
            let mut value = reqwest::header::HeaderValue::from_str(key).map_err(|_| KEYS)?;
            value.set_sensitive(true);
            req = req.header(header, value);
        }
    }
    req.form(&[
        ("duration", print.duration.to_string().as_str()),
        ("fingerprint", print.data.as_str()),
        ("meta", "recordings releasegroups compress"),
    ])
    .build()
    .map_err(|_| "Could not start lookup".into())
}
fn identify(
    lib: &crate::app_state::ActiveLibrary,
    id: Uuid,
    path: &str,
    state: &AppState,
    cancel: &AtomicBool,
) -> Result<Suggestions, String> {
    let mut next = NEXT_LOOKUP.try_lock().map_err(|_| BUSY)?;
    if next.is_some_and(|at| Instant::now() < at) {
        return Err(RETRY.into());
    }
    let track = lib.database.tracks_by_ids(&[id])?.remove(0);
    if track.rel_path != path {
        return Err("Track changed".into());
    }
    let resolved = resolve_inside_root(&lib.root, &track.rel_path)?;
    let keys = checked(vault::acoust_keys()?.ok_or(KEYS)?)?;
    let print = std::panic::catch_unwind(|| fingerprint(&resolved, track.duration_ms, cancel))
        .map_err(|_| DECODE)??;
    super::super::library::current(
        state,
        lib.summary.library_id,
        &lib.summary.root_instance_hash,
    )?;
    let client = http(false)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    *next = Some(Instant::now() + Duration::from_millis(400));
    let response = client
        .execute(request(&client, &keys, &print)?)
        .map_err(|_| "Could not reach the provider")?;
    match response.status() {
        StatusCode::OK | StatusCode::BAD_REQUEST => {}
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            let delay = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(30)
                .clamp(5, 86400);
            *next = Some(Instant::now() + Duration::from_secs(delay));
            return Err(RETRY.into());
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(KEYS.into()),
        _ => return Err("Lookup failed".into()),
    }
    let mut bytes = Vec::new();
    response
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Incomplete response")?;
    if bytes.len() as u64 > LIMIT {
        return Err("Response too large".into());
    }
    parse_matches(&serde_json::from_slice(&bytes).map_err(|_| INVALID)?)
}
#[tauri::command]
#[specta::specta]
pub async fn identify_track(
    state: State<'_, AppState>,
    library_id: Uuid,
    root_hash: String,
    id: Uuid,
    path: String,
    request_id: Uuid,
) -> Result<Suggestions, String> {
    let state = state.inner().clone();
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut current = CURRENT.lock().map_err(|_| BUSY)?;
        if current.is_some() {
            return Err(BUSY.into());
        }
        *current = Some((request_id, flag.clone()));
    }
    let guard = Running(request_id);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let lib = super::super::library::current(&state, library_id, &root_hash)?;
        identify(&lib, id, &path, &state, &flag)
    })
    .await
    .map_err(|_| DECODE)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn signal(rate: u32) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = b"RIFF".to_vec();
        let count = rate * 19;
        bytes.extend((36 + count * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 2).to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((count * 2).to_le_bytes());
        for i in 0..count {
            let t = i as f64 / rate as f64;
            let sample =
                (20000.0 * ((370.0 * t + 69.0 * t * t) * std::f64::consts::TAU).sin()) as i16;
            bytes.extend(sample.to_le_bytes());
        }
        fs::write(dir.path().join("sweep.wav"), bytes).unwrap();
        dir
    }
    #[test]
    fn bounded_print_and_lookup_keep_local_data_and_keys_out_of_url() {
        let dir = signal(44100);
        let path = dir.path().join("sweep.wav");
        let original = fs::read(&path).unwrap();
        assert_eq!(
            fingerprint(&path, None, &AtomicBool::new(true))
                .err()
                .as_deref(),
            Some(CANCELLED)
        );
        let print = fingerprint(&path, None, &AtomicBool::new(false)).unwrap();
        assert_eq!(print.duration, 19);
        assert!(print.data.starts_with("AQ"));
        assert!(print.data.len() > 40);
        assert_eq!(fs::read(&path).unwrap(), original);
        let keys = AcoustKeys {
            client: "unit-client".into(),
            user: "unit-user".into(),
        };
        let req = request(&http(false).unwrap(), &keys, &print).unwrap();
        assert_eq!(req.url().as_str(), "https://api.acoustid.org/v2/lookup");
        assert_eq!(req.method(), reqwest::Method::POST);
        assert!(req.headers()["acoustid-app-key"].is_sensitive());
        assert!(req.headers()["acoustid-user-key"].is_sensitive());
        let form = reqwest::Url::parse(&format!(
            "https://localhost/?{}",
            std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap()
        ))
        .unwrap();
        let params = form.query_pairs().collect::<BTreeMap<_, _>>();
        assert_eq!(params.len(), 3);
        assert_eq!(params["duration"], "19");
        assert_eq!(params["fingerprint"], print.data);
        assert!(params.contains_key("meta"));
        assert!(!valid_key("secret\n"));
        assert!(!valid_key(""));
        fs::write(&path, b"broken").unwrap();
        assert!(fingerprint(&path, None, &AtomicBool::new(false)).is_err());
    }
    #[test]
    fn ranked_recordings_preserve_identity_and_do_not_infer_release_from_group() {
        let rec = json!({"id":Uuid::new_v4(),"title":"Take","artists":[{"id":Uuid::new_v4(),"name":"Test"}],"releasegroups":[{"title":"Group"}]});
        let data = json!({"status":"ok","results":[{"score":0.4,"recordings":[rec]},{"score":0.99,"recordings":[rec,{"title":"Bad","id":"?"}]}]});
        let out = parse_matches(&data).unwrap();
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].score, 99);
        assert_eq!(out.items[0].fields["artist"], "Test");
        assert!(!out.items[0].fields.contains_key("album"));
        assert!(parse_matches(&json!({"status":"ok"})).is_err());
        assert!(parse_matches(&json!({"status":"error","results":[]})).is_err());
    }
    #[test]
    #[ignore = "requires FFmpeg with the Chromaprint muxer"]
    fn reference_fingerprint() {
        let dir = signal(11025);
        let path = dir.path().join("sweep.wav");
        let print = fingerprint(&path, None, &AtomicBool::new(false)).unwrap();
        let reference = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-f", "chromaprint", "-"])
            .output()
            .unwrap();
        assert!(reference.status.success());
        assert_eq!(
            print.data,
            String::from_utf8(reference.stdout).unwrap().trim()
        );
    }
}
