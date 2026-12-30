use super::{vault::Account, Action, Service, Song};
use md5::{Digest, Md5};
use reqwest::blocking::{Client, Response};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Read, time::Duration};

const LAST: &str = "https://ws.audioscrobbler.com/2.0/";
const LB: &str = "https://api.listenbrainz.org/1";
const UNAVAILABLE: &str = "Service unavailable";
fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(4))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!(
            "Basis/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/JoaEinsson/Basis)"
        ))
        .build()
        .map_err(|_| UNAVAILABLE.into())
}
fn decode(response: reqwest::Result<Response>) -> Result<Value, String> {
    let response = response.map_err(|_| UNAVAILABLE)?;
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err("Check your credentials".into());
    }
    if !response.status().is_success() {
        return Err(UNAVAILABLE.into());
    }
    let mut bytes = Vec::new();
    response
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() > 65536 {
        return Err(UNAVAILABLE.into());
    }
    serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE.into())
}
// Required Last.fm API signature. The API signature is constructed only in Rust.
fn signed(a: &Account, method: &str, params: &[(&str, String)]) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::from([
        ("method".into(), method.to_string()),
        ("api_key".into(), a.key.clone()),
    ]);
    if !a.session.is_empty() {
        fields.insert("sk".into(), a.session.clone());
    }
    for (k, v) in params {
        fields.insert(k.to_string(), v.clone());
    }
    let mut signature = Md5::new();
    for (k, v) in &fields {
        signature.update(k.as_bytes());
        signature.update(v.as_bytes());
    }
    signature.update(a.secret.as_bytes());
    fields.insert("api_sig".into(), format!("{:x}", signature.finalize()));
    fields.insert("format".into(), "json".into());
    fields
}
fn last(a: &Account, method: &str, params: &[(&str, String)]) -> Result<Value, String> {
    let args = signed(a, method, params);
    let c = client()?;
    let req = if method.starts_with("auth.") {
        c.get(LAST).query(&args)
    } else {
        c.post(LAST).form(&args)
    };
    let v = decode(req.send())?;
    if let Some(err) = v.get("error") {
        return Err(match err.as_u64() {
            Some(14) => "Finish authorization in the browser",
            Some(4 | 9 | 10 | 13 | 15 | 26) => "Reconnect Last.fm",
            _ => UNAVAILABLE,
        }
        .into());
    }
    Ok(v)
}
fn text(v: &Value) -> Result<String, String> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or(UNAVAILABLE.into())
}
pub(super) fn begin(key: String, secret: String) -> Result<(Account, String), String> {
    if ![&key, &secret]
        .iter()
        .all(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Check the API key and shared secret".into());
    }
    let a = Account {
        key,
        secret,
        session: String::new(),
        name: String::new(),
    };
    let token = text(&last(&a, "auth.getToken", &[])?["token"])?;
    authorize(&a, &token)?;
    Ok((a, token))
}

pub(super) fn authorize(a: &Account, token: &str) -> Result<(), String> {
    let url = reqwest::Url::parse_with_params(
        "https://www.last.fm/api/auth/",
        [("api_key", a.key.as_str()), ("token", token)],
    )
    .map_err(|_| UNAVAILABLE)?;
    open::that(url.as_str()).map_err(|_| "Could not open your browser".into())
}
pub(super) fn finish(a: &Account, token: &str) -> Result<Account, String> {
    let v = last(a, "auth.getSession", &[("token", token.to_string())])?;
    Ok(Account {
        session: text(&v["session"]["key"])?,
        name: text(&v["session"]["name"])?,
        key: a.key.clone(),
        secret: a.secret.clone(),
    })
}
pub(super) fn listenbrainz(token: String) -> Result<Account, String> {
    if token.len() > 128 || token.trim().is_empty() {
        return Err("Check your user token".into());
    }
    let v = decode(
        client()?
            .get(format!("{LB}/validate-token"))
            .header("Authorization", format!("Token {token}"))
            .send(),
    )?;
    if !v["valid"].as_bool().unwrap_or(false) {
        return Err("Check your user token".into());
    }
    Ok(Account {
        name: text(&v["user_name"])?,
        key: String::new(),
        secret: String::new(),
        session: token,
    })
}
fn payload(song: &Song, now: bool) -> Value {
    let mut metadata = json!({"artist_name":song.artist,"track_name":song.title,"additional_info":{"media_player":"Basis","duration_ms":song.duration}});
    if !song.album.is_empty() {
        metadata["release_name"] = json!(song.album)
    }
    let mut entry = json!({"track_metadata":metadata});
    if !now {
        entry["listened_at"] = json!(song.started);
    }
    json!({"listen_type":if now{"playing_now"}else{"single"},"payload":[entry]})
}
pub(super) fn send(
    a: &Account,
    service: Service,
    song: &Song,
    action: Action,
) -> Result<(), String> {
    if service == Service::ListenBrainz {
        let response = decode(
            client()?
                .post(format!("{LB}/submit-listens"))
                .header("Authorization", format!("Token {}", a.session))
                .json(&payload(song, action == Action::Now))
                .send(),
        )?;
        return if response["status"] == "ok" {
            Ok(())
        } else {
            Err(UNAVAILABLE.into())
        };
    }
    let mut args = vec![
        ("artist", song.artist.clone()),
        ("track", song.title.clone()),
    ];
    if matches!(action, Action::Now | Action::Listen) {
        if !song.album.is_empty() {
            args.push(("album", song.album.clone()));
        }
        if song.duration > 0 {
            args.push(("duration", (song.duration / 1000).to_string()));
        }
    }
    let method = match action {
        Action::Now => "track.updateNowPlaying",
        Action::Listen => {
            args.push(("timestamp", song.started.to_string()));
            "track.scrobble"
        }
        Action::Love => "track.love",
        Action::Unlove => "track.unlove",
    };
    let result = last(a, method, &args)?;
    if action == Action::Listen {
        let count = &result["scrobbles"]["@attr"]["accepted"];
        if count != 1 && count != "1" {
            return Err("Last.fm ignored this listen".into());
        }
    }
    Ok(())
}
pub(super) fn profile(service: Service, name: &str) -> Result<(), String> {
    let base = if service == Service::LastFm {
        "https://www.last.fm/user/"
    } else {
        "https://listenbrainz.org/user/"
    };
    let mut url = reqwest::Url::parse(base).map_err(|_| UNAVAILABLE)?;
    url.path_segments_mut()
        .map_err(|_| UNAVAILABLE)?
        .pop_if_empty()
        .push(name);
    open::that(url.as_str()).map_err(|_| "Could not open your browser".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_fields_and_listenbrainz_payloads() {
        let a = Account {
            key: "key".into(),
            secret: "secret".into(),
            session: "session".into(),
            name: "user".into(),
        };
        let f = signed(
            &a,
            "track.love",
            &[("track", "Hello".into()), ("artist", "Example".into())],
        );
        assert_eq!(
            f["api_sig"],
            format!(
                "{:x}",
                Md5::digest(b"api_keykeyartistExamplemethodtrack.lovesksessiontrackHellosecret")
            )
        );
        assert!(!f.contains_key("secret"));
        let song = Song {
            artist: "Example".into(),
            title: "Test".into(),
            album: String::new(),
            folders: vec![],
            started: 123,
            duration: 32100,
        };
        assert!(payload(&song, true)["payload"][0]
            .get("listened_at")
            .is_none());
        assert_eq!(payload(&song, false)["payload"][0]["listened_at"], 123);
    }
}
