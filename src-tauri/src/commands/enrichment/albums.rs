use super::*;
use crate::portable::overrides::valid_date;
use std::collections::HashSet;

#[derive(Serialize, Type)]
pub struct AlbumEdition {
    id: String,
    title: String,
    artist: String,
    details: String,
}
#[derive(Serialize, Type)]
pub struct EditionTrack {
    fields: Fields,
    seconds: Option<u32>,
}
#[derive(Serialize, Type)]
pub struct ArchivePicture {
    id: String,
    types: Vec<String>,
    sizes: Vec<u16>,
}

fn editions(data: &Value) -> Result<Vec<AlbumEdition>, String> {
    let mut seen = HashSet::new();
    Ok(data["releases"]
        .as_array()
        .ok_or("Invalid MusicBrainz response")?
        .iter()
        .take(40)
        .filter_map(|r| {
            let key = id(r)?;
            let title = text(&r["title"]);
            if title.is_empty() || !seen.insert(key.clone()) {
                return None;
            }
            let mut details = vec![];
            for v in [
                &r["date"],
                &r["country"],
                &r["status"],
                &r["disambiguation"],
                &r["label-info"][0]["label"]["name"],
                &r["label-info"][0]["catalog-number"],
                &r["barcode"],
            ] {
                let s = text(v);
                if !s.is_empty() {
                    details.push(s.to_string())
                }
            }
            for m in array(&r["media"]).iter().take(10) {
                let format = text(&m["format"]);
                if !format.is_empty() && !details.iter().any(|s| s == format) {
                    details.push(format.to_string())
                }
            }
            if let Some(n) = r["track-count"].as_u64() {
                details.push(format!("{n} ♫"))
            }
            Some(AlbumEdition {
                id: key,
                title: title.to_string(),
                artist: credit(r),
                details: details.join(" · "),
            })
        })
        .collect())
}

fn pos(v: &Value) -> Result<String, String> {
    v.as_u64()
        .or_else(|| text(v).parse().ok())
        .filter(|n| (1..=9999).contains(n))
        .map(|n| n.to_string())
        .ok_or_else(|| "Invalid track positions".into())
}

fn tracks(r: &Value, release: Uuid) -> Result<Vec<EditionTrack>, String> {
    let album = text(&r["title"]);
    if id(r) != Some(release.to_string()) || album.is_empty() {
        return Err("Invalid MusicBrainz response".into());
    }
    let album_artist = credit(r);
    let mut out = vec![];
    let mut seen = HashSet::new();
    for medium in array(&r["media"]) {
        let disc = pos(&medium["position"])?;
        for t in array(&medium["tracks"]) {
            let track = pos(&t["position"])?;
            if !seen.insert((disc.clone(), track.clone())) {
                return Err("Invalid track positions".into());
            }
            if out.len() >= 1000 {
                return Err("Too many tracks".into());
            }
            let rec = &t["recording"];
            let credits = if array(&t["artist-credit"]).is_empty() {
                rec
            } else {
                t
            };
            let mut fields = Fields::from([
                ("album".into(), album.into()),
                ("releaseId".into(), release.to_string()),
                ("disc".into(), disc.clone()),
                ("track".into(), track),
            ]);
            let title = [t, rec]
                .iter()
                .map(|v| text(&v["title"]))
                .find(|s| !s.is_empty())
                .ok_or("Invalid MusicBrainz response")?;
            fields.insert("title".into(), title.into());
            if let Some(rid) = id(rec) {
                fields.insert("recordingId".into(), rid);
            }
            if let [c] = array(&credits["artist-credit"]) {
                if let Some(aid) = id(&c["artist"]) {
                    fields.insert("artistId".into(), aid);
                }
            }
            for (key, s) in [
                ("albumArtist", album_artist.clone()),
                ("artist", credit(credits)),
            ] {
                if !s.is_empty() && s.len() <= 8192 {
                    fields.insert(key.into(), s);
                }
            }
            let date = text(&r["date"]);
            if valid_date(date) {
                fields.insert("date".into(), date.into());
            }
            let seconds = [t, rec]
                .iter()
                .find_map(|v| v["length"].as_u64())
                .filter(|n| *n > 0 && *n <= 86_400_000)
                .map(|n| ((n + 500) / 1000) as u32);
            out.push(EditionTrack { fields, seconds });
        }
    }
    if out.is_empty() {
        return Err("No tracks for this edition".into());
    }
    Ok(out)
}

const SIZES: [u16; 3] = [250, 500, 1200];
fn pictures(data: &Value) -> Result<Vec<ArchivePicture>, String> {
    let mut seen = HashSet::new();
    Ok(data["images"]
        .as_array()
        .ok_or("Invalid artwork response")?
        .iter()
        .take(100)
        .filter_map(|pic| {
            let number = pic["id"].as_u64()?;
            if number == 0 || !seen.insert(number) {
                return None;
            }
            let mut types: Vec<_> = array(&pic["types"])
                .iter()
                .take(6)
                .map(text)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if types.is_empty() && pic["front"] == true {
                types.push("Front".into());
            }
            let sizes = SIZES
                .into_iter()
                .filter(|n| pic["thumbnails"][n.to_string()].is_string())
                .collect();
            Some(ArchivePicture {
                id: number.to_string(),
                types,
                sizes,
            })
        })
        .collect())
}

fn picture_url(release: Uuid, image: &str, size: u16) -> Result<String, String> {
    let number = image
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("Invalid artwork")?;
    let suffix = match size {
        0 => String::new(),
        n if SIZES.contains(&n) => format!("-{n}"),
        _ => return Err("Invalid artwork size".into()),
    };
    Ok(format!(
        "https://coverartarchive.org/release/{release}/{number}{suffix}"
    ))
}
pub(super) async fn requested<T: Send + 'static>(
    app: AppHandle,
    url: String,
    art: bool,
    parse: impl Fn(&Value) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("basis/musicbrainz");
    tauri::async_runtime::spawn_blocking(move || {
        cached_response(&dir, &url, false, art, parse).map(|(items, _)| items)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
#[specta::specta]
pub async fn metadata_editions(
    app: AppHandle,
    album: String,
    artist: String,
) -> Result<Vec<AlbumEdition>, String> {
    if album.trim().is_empty() {
        return Err("Enter an album title".into());
    }
    let url = query_url("release", &[("release", &album), ("artist", &artist)], "40")?;
    requested(app, url, false, editions).await
}
#[tauri::command]
#[specta::specta]
pub async fn metadata_edition(app: AppHandle, release: Uuid) -> Result<Vec<EditionTrack>, String> {
    requested(
        app,
        format!(
            "https://musicbrainz.org/ws/2/release/{release}?inc=recordings+artist-credits&fmt=json"
        ),
        false,
        move |data| tracks(data, release),
    )
    .await
}
#[tauri::command]
#[specta::specta]
pub async fn metadata_artwork(
    app: AppHandle,
    release: Uuid,
) -> Result<Vec<ArchivePicture>, String> {
    match requested(
        app,
        format!("https://coverartarchive.org/release/{release}"),
        true,
        pictures,
    )
    .await
    {
        Err(e) if e == "No front cover for this edition" => Ok(vec![]),
        result => result,
    }
}
#[tauri::command]
#[specta::specta]
pub async fn metadata_picture(
    state: State<'_, AppState>,
    release: Uuid,
    image: String,
    size: u16,
) -> Result<CoverPreview, String> {
    let id = state
        .active_library()?
        .ok_or("Select a library")?
        .summary
        .library_id;
    let url = picture_url(release, &image, size)?;
    tauri::async_runtime::spawn_blocking(move || stage_cover(id, &fetch(&url, true)?))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "contacts MusicBrainz using public album metadata"]
    fn public_edition_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let url = query_url(
            "release",
            &[("release", "Kind of Blue"), ("artist", "Miles Davis")],
            "40",
        )
        .unwrap();
        let (items, cached) = cached_response(dir.path(), &url, false, false, editions).unwrap();
        assert!(!cached && !items.is_empty());
        assert!(
            cached_response(dir.path(), &url, false, false, editions)
                .unwrap()
                .1
        );
        let release = Uuid::parse_str(&items[0].id).unwrap();
        println!("{} editions, checking {release}", items.len());
        sleep(Duration::from_secs(3));
        let url = format!(
            "https://musicbrainz.org/ws/2/release/{release}?inc=recordings+artist-credits&fmt=json"
        );
        let (list, _) =
            cached_response(dir.path(), &url, false, false, |v| tracks(v, release)).unwrap();
        assert!(!list.is_empty());
        println!("{} tracks", list.len());
    }
    #[test]
    #[ignore = "contacts Cover Art Archive using its public API example"]
    fn public_artwork_preview() {
        let dir = tempfile::tempdir().unwrap();
        let release = Uuid::parse_str("76df3287-6cda-33eb-8e9a-044b5e15ffdd").unwrap();
        let url = format!("https://coverartarchive.org/release/{release}");
        let (art, _) = cached_response(dir.path(), &url, false, true, pictures).unwrap();
        println!("{} pictures", art.len());
        let pic = art.iter().find(|pic| pic.sizes.contains(&250)).unwrap();
        let url = picture_url(release, &pic.id, 250).unwrap();
        let preview = stage_cover(Uuid::new_v4(), &fetch(&url, true).unwrap()).unwrap();
        assert!(!preview.image.is_empty());
    }
    #[test]
    #[ignore = "contacts MusicBrainz with a public release ID"]
    fn public_track_list() {
        let dir = tempfile::tempdir().unwrap();
        let release = Uuid::parse_str("76df3287-6cda-33eb-8e9a-044b5e15ffdd").unwrap();
        let url = format!(
            "https://musicbrainz.org/ws/2/release/{release}?inc=recordings+artist-credits&fmt=json"
        );
        let (list, _) =
            cached_response(dir.path(), &url, false, false, |v| tracks(v, release)).unwrap();
        assert!(!list.is_empty());
        println!("{} tracks", list.len());
    }
    #[test]
    fn disc_positions_and_credits_stay_separate() {
        let release = Uuid::new_v4();
        let medium = json!({"position":1,"tracks":[{"position":1,"length":3456,"recording":{"id":Uuid::new_v4(),"title":"First","artist-credit":[{"name":"Guest"}]}}]});
        let mut r = json!({"id":release,"title":"Album","country":"BR","artist-credit":[{"name":"Group"}],"media":[medium,medium]});
        assert!(tracks(&r, release).is_err());
        r["media"][1]["position"] = json!(2);
        let items = tracks(&r, release).unwrap();
        assert_eq!(items[1].fields["disc"], "2");
        assert_eq!(items[1].fields["artist"], "Guest");
        assert_eq!(items[1].fields["albumArtist"], "Group");
        assert_eq!(items[1].seconds, Some(3));
        assert!(tracks(&r, Uuid::new_v4()).is_err());
        assert_eq!(
            editions(&json!({"releases":[r,r]})).unwrap()[0].details,
            "BR"
        );
    }
    #[test]
    fn artwork_never_follows_urls_in_provider_json() {
        let release = Uuid::new_v4();
        let list=pictures(&json!({"images":[{"id":123,"types":["Booklet"],"thumbnails":{"250":"file:///etc","10":"x"}}]})).unwrap();
        assert_eq!(list[0].sizes, [250]);
        assert_eq!(
            picture_url(release, &list[0].id, 250).unwrap(),
            format!("https://coverartarchive.org/release/{release}/123-250")
        );
        assert!(picture_url(release, "../abc", 250).is_err());
        assert!(picture_url(release, "12", 123).is_err());
    }
}
