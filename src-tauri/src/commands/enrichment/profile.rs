use super::*;
use crate::portable::profile::{
    self, Article, PhotoCredit, ProfileEdit, ProfileSheet, WikiLanguage,
};
const INVALID: &str = "Invalid artist information.";
const PHOTO: &str = "No reusable photo found.";
const MAX_PICTURE: u64 = 12 * 1024 * 1024;

#[derive(Serialize, Type)]
pub struct Biography {
    article: Article,
    bio: String,
    picture: Option<String>,
}
#[derive(Serialize, Type)]
pub struct ArtistPhoto {
    credit: PhotoCredit,
    preview: CoverPreview,
}
#[derive(Deserialize, Type)]
#[serde(tag = "source", rename_all = "camelCase", deny_unknown_fields)]
pub enum ArtistSource {
    Wikipedia { language: WikiLanguage, page: u32 },
    Commons { page: u32 },
    License { code: String },
}

#[tauri::command]
#[specta::specta]
pub async fn artist_profile(
    state: State<'_, AppState>,
    library_id: Uuid,
    root_hash: String,
    key: Uuid,
) -> Result<ProfileSheet, String> {
    let lib = state.active_library()?.ok_or("Choose a library")?;
    if lib.summary.library_id != library_id || lib.summary.root_instance_hash != root_hash {
        return Err("The library changed. Try again.".into());
    }
    tauri::async_runtime::spawn_blocking(move || profile::load(&lib, key))
        .await
        .map_err(|_| INVALID)?
}
#[tauri::command]
#[specta::specta]
pub async fn artist_profile_save(
    state: State<'_, AppState>,
    library_id: Uuid,
    root_hash: String,
    name: String,
    revision: Option<Uuid>,
    edit: ProfileEdit,
) -> Result<ProfileSheet, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.lock_switch()?;
        let lib = super::super::library::current(&state, library_id, &root_hash)?;
        profile::save(&lib, &name, revision, edit)
    })
    .await
    .map_err(|_| INVALID)?
}
#[tauri::command]
#[specta::specta]
pub async fn artist_source(source: ArtistSource) -> Result<(), String> {
    let url = match source {
        ArtistSource::Wikipedia { language, page } if page > 0 => {
            format!("https://{}/?curid={page}", language.domain())
        }
        ArtistSource::Commons { page } if page > 0 => {
            format!("https://commons.wikimedia.org/?curid={page}")
        }
        ArtistSource::License { code } => profile::license(&code).ok_or(INVALID)?.into(),
        _ => return Err(INVALID.into()),
    };
    tauri::async_runtime::spawn_blocking(move || {
        open::that(url).map_err(|_| "Could not open your browser".into())
    })
    .await
    .map_err(|_| INVALID)?
}
fn wiki(host: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    let url = reqwest::Url::parse_with_params(
        &format!("https://{host}/w/api.php?action=query&format=json&formatversion=2"),
        params,
    )
    .map_err(|_| INVALID)?;
    let bytes = fetch(url.as_str(), false)?;
    serde_json::from_slice(&bytes).map_err(|_| INVALID.into())
}
fn page_id(page: &Value) -> Option<u32> {
    u32::try_from(page["pageid"].as_u64()?)
        .ok()
        .filter(|n| *n != 0)
}
fn valid_picture(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 512
        && !name.contains(['|', '/', '\\', ':'])
        && !name.chars().any(char::is_control)
}
fn articles(data: &Value, language: WikiLanguage) -> Result<Vec<Biography>, String> {
    if data["query"].is_null() && data["error"].is_null() && data["batchcomplete"] == true {
        return Ok(vec![]);
    }
    let pages = data["query"]["pages"].as_array().ok_or(INVALID)?;
    let mut sorted: Vec<_> = pages.iter().take(5).collect();
    sorted.sort_by_key(|p| p["index"].as_u64());
    Ok(sorted
        .into_iter()
        .filter_map(|p| {
            let page = page_id(p)?;
            let title = text(&p["title"]).to_string();
            let bio = p["extract"].as_str()?.trim();
            if title.is_empty()
                || bio.is_empty()
                || bio.len() > 32768
                || bio
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return None;
            }
            let picture = text(&p["pageimage"]);
            Some(Biography {
                article: Article {
                    page,
                    language,
                    title,
                },
                bio: bio.into(),
                picture: valid_picture(picture).then(|| picture.to_owned()),
            })
        })
        .collect())
}
fn search(language: WikiLanguage, name: &str) -> Result<Vec<Biography>, String> {
    if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err("Check the search terms".into());
    }
    let data = wiki(
        language.domain(),
        &[
            ("generator", "search"),
            ("gsrsearch", name.trim()),
            ("gsrlimit", "5"),
            ("gsrnamespace", "0"),
            ("prop", "extracts|pageimages"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("exlimit", "5"),
            ("piprop", "name"),
            ("pilicense", "free"),
            ("pilimit", "5"),
        ],
    )?;
    articles(&data, language)
}
#[tauri::command]
#[specta::specta]
pub async fn artist_biographies(
    language: WikiLanguage,
    name: String,
) -> Result<Vec<Biography>, String> {
    tauri::async_runtime::spawn_blocking(move || search(language, &name))
        .await
        .map_err(|_| INVALID)?
}

fn creator(raw: &str) -> Option<String> {
    if raw.len() > 8192 {
        return None;
    }
    let mut tag = false;
    let mut out = String::new();
    for c in raw.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => (),
        }
    }
    let name = out
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"");
    (!tag && !name.is_empty() && name.len() <= 512 && !name.chars().any(char::is_control))
        .then_some(name)
}
fn photo_info(data: &Value) -> Result<(PhotoCredit, reqwest::Url), String> {
    let page = &data["query"]["pages"][0];
    let id = page_id(page).ok_or(PHOTO)?;
    let info = &page["imageinfo"][0];
    let meta = &info["extmetadata"];
    let license = text(&meta["LicenseShortName"]["value"]);
    let terms = profile::license(license).ok_or(PHOTO)?;
    if license.starts_with("CC BY")
        && text(&meta["LicenseUrl"]["value"])
            .replace("http://", "https://")
            .trim_end_matches('/')
            != terms.trim_end_matches('/')
    {
        return Err(PHOTO.into());
    }
    let creator = ["Attribution", "Artist"]
        .iter()
        .find_map(|k| creator(meta[*k]["value"].as_str()?))
        .ok_or(PHOTO)?;
    let link = info["thumburl"]
        .as_str()
        .filter(|s| s.len() <= 2048)
        .ok_or(PHOTO)?;
    let mut url = reqwest::Url::parse(link).map_err(|_| PHOTO)?;
    if url.scheme() != "https"
        || !matches!(
            url.host_str(),
            Some("upload.wikimedia.org" | "thumb.wikimedia.org")
        )
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.path().starts_with("/wikipedia/commons/")
    {
        return Err(PHOTO.into());
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok((
        PhotoCredit {
            creator,
            license: license.into(),
            page: id,
        },
        url,
    ))
}
fn lookup_photo(id: Uuid, picture: &str) -> Result<ArtistPhoto, String> {
    if !valid_picture(picture) {
        return Err(PHOTO.into());
    }
    let data = wiki(
        "commons.wikimedia.org",
        &[
            ("titles", &format!("File:{picture}")),
            ("prop", "imageinfo"),
            ("iiprop", "url|extmetadata"),
            ("iiurlwidth", "640"),
        ],
    )?;
    let (credit, url) = photo_info(&data)?;
    let response = http(false)?
        .get(url)
        .send()
        .map_err(|_| "Could not reach the provider")?;
    if !response.status().is_success() {
        return Err(PHOTO.into());
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_PICTURE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PHOTO)?;
    Ok(ArtistPhoto {
        credit,
        preview: stage_cover(id, &bytes)?,
    })
}
#[tauri::command]
#[specta::specta]
pub async fn artist_photo(
    state: State<'_, AppState>,
    picture: String,
) -> Result<ArtistPhoto, String> {
    let id = state
        .active_library()?
        .ok_or("Choose a library")?
        .summary
        .library_id;
    tauri::async_runtime::spawn_blocking(move || lookup_photo(id, &picture))
        .await
        .map_err(|_| PHOTO)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_plain_articles_and_known_wikimedia_licenses() {
        let data = json!({"query":{"pages":[{"pageid":42,"title":"Band","extract":"Bio","pageimage":"file.jpg"},{"pageid":0,"title":"Unknown","extract":"Skip"}]}});
        let hits = articles(&data, WikiLanguage::Pt).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].article.page, 42);
        assert!(!valid_picture("file.jpg|File:other"));
        let mut data = json!({"query":{"pages":[{"pageid":42,"imageinfo":[{"thumburl":"https://upload.wikimedia.org/wikipedia/commons/a.jpg?token=abc","extmetadata":{"Artist":{"value":"<a href='link'>John &amp; Ana</a>"},"LicenseShortName":{"value":"CC BY 4.0"},"LicenseUrl":{"value":"https://creativecommons.org/licenses/by/4.0/"}}}]}]}});
        let (credit, url) = photo_info(&data).unwrap();
        assert_eq!(credit.creator, "John & Ana");
        assert!(url.query().is_none());
        let info = &mut data["query"]["pages"][0]["imageinfo"][0];
        info["thumburl"] =
            json!("https://upload.wikimedia.org.example.net/wikipedia/commons/a.jpg");
        assert!(photo_info(&data).is_err());
        data["query"]["pages"][0]["imageinfo"][0]["thumburl"] =
            json!("https://upload.wikimedia.org/wikipedia/commons/a.jpg");
        data["query"]["pages"][0]["imageinfo"][0]["extmetadata"]["LicenseShortName"]["value"] =
            json!("NonCommercial");
        assert!(photo_info(&data).is_err());
    }
    #[test]
    #[ignore = "contacts Wikipedia and Wikimedia Commons using a public example"]
    fn public_biography_and_photo() {
        let hits = search(WikiLanguage::En, "Miles Davis").unwrap();
        let first = hits.iter().find(|h| h.article.page == 20405).unwrap();
        assert!(!first.bio.is_empty());
        let photo = lookup_photo(Uuid::new_v4(), first.picture.as_ref().unwrap()).unwrap();
        assert!(!photo.preview.image.is_empty());
        println!(
            "{} articles, preview with {} attribution",
            hits.len(),
            photo.credit.license
        );
    }
}
