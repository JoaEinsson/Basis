use super::{
    manifest::{check_directory, ensure_directory},
    overrides::{self, WRITER},
    workspace::{read_json, write_bounded_json},
};
use crate::{app_state::ActiveLibrary, domain::metadata::artist_key};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use uuid::Uuid;

const LIMIT: u64 = 1024 * 1024;
const INVALID: &str = "Invalid artist profile.";
const CHANGED: &str = "Artist profile changed. Reopen the editor.";

#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum WikiLanguage {
    En,
    Pt,
}
impl WikiLanguage {
    pub fn domain(self) -> &'static str {
        match self {
            Self::En => "en.wikipedia.org",
            Self::Pt => "pt.wikipedia.org",
        }
    }
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Article {
    pub language: WikiLanguage,
    pub page: u32,
    pub title: String,
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoCredit {
    pub page: u32,
    pub creator: String,
    pub license: String,
}
pub fn license(code: &str) -> Option<&'static str> {
    match code {
        "Public domain" => Some("https://creativecommons.org/publicdomain/mark/1.0/"),
        "CC0" => Some("https://creativecommons.org/publicdomain/zero/1.0/"),
        "CC BY 2.0" => Some("https://creativecommons.org/licenses/by/2.0/"),
        "CC BY 2.5" => Some("https://creativecommons.org/licenses/by/2.5/"),
        "CC BY 3.0" => Some("https://creativecommons.org/licenses/by/3.0/"),
        "CC BY 4.0" => Some("https://creativecommons.org/licenses/by/4.0/"),
        "CC BY-SA 2.0" => Some("https://creativecommons.org/licenses/by-sa/2.0/"),
        "CC BY-SA 2.5" => Some("https://creativecommons.org/licenses/by-sa/2.5/"),
        "CC BY-SA 3.0" => Some("https://creativecommons.org/licenses/by-sa/3.0/"),
        "CC BY-SA 4.0" => Some("https://creativecommons.org/licenses/by-sa/4.0/"),
        _ => None,
    }
}

#[derive(Default, Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtistProfile {
    pub bio: String,
    pub article: Option<Article>,
    pub photo: Option<String>,
    pub credit: Option<PhotoCredit>,
}
impl ArtistProfile {
    fn valid(&self) -> bool {
        let text =
            |s: &str| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control);
        self.bio.len() <= 32768
            && !self
                .bio
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            && self
                .article
                .as_ref()
                .is_none_or(|a| a.page > 0 && text(&a.title) && !self.bio.trim().is_empty())
            && self
                .photo
                .as_ref()
                .is_none_or(|d| overrides::valid_digest(d))
            && self.credit.as_ref().is_none_or(|c| {
                c.page > 0
                    && text(&c.creator)
                    && license(&c.license).is_some()
                    && self.photo.is_some()
            })
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u8,
    artist: Uuid,
    revision: Option<Uuid>,
    current: ArtistProfile,
    history: Vec<ArtistProfile>,
}
#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSheet {
    pub revision: Option<Uuid>,
    pub current: ArtistProfile,
    pub image: Option<String>,
    pub undo: Option<ArtistProfile>,
    pub undo_image: Option<String>,
}
#[derive(Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum ProfileEdit {
    Replace { profile: ArtistProfile },
    Undo,
}

fn read(root: &Path, key: Uuid) -> Result<Record, String> {
    let folder = root.join(".musiclib/overrides/artists");
    for directory in [
        root.join(".musiclib"),
        root.join(".musiclib/overrides"),
        folder.clone(),
    ] {
        if directory.try_exists().map_err(|e| e.to_string())? {
            check_directory(&directory)?
        }
    }
    let file = folder.join(format!("{key}.json"));
    if !file.try_exists().map_err(|e| e.to_string())? {
        return Ok(Record {
            schema: 1,
            artist: key,
            ..Record::default()
        });
    }
    let r: Record = read_json(&file, "Artist profile", LIMIT)?;
    if key.is_nil()
        || r.artist != key
        || r.schema != 1
        || !r.revision.is_some_and(|v| !v.is_nil())
        || !r.current.valid()
        || r.history.len() > 10
        || !r.history.iter().all(ArtistProfile::valid)
    {
        return Err(INVALID.into());
    }
    Ok(r)
}

pub(super) fn references(root: &Path, name: &str) -> Result<Vec<String>, String> {
    let key = Uuid::parse_str(name.strip_suffix(".json").ok_or(INVALID)?).map_err(|_| INVALID)?;
    if format!("{key}.json") != name {
        return Err(INVALID.into());
    }
    let data = read(root, key)?;
    if data.revision.is_none() {
        return Err(INVALID.into());
    }
    Ok(data
        .history
        .into_iter()
        .chain([data.current])
        .filter_map(|p| p.photo)
        .collect())
}
fn preview(root: &Path, digest: Option<&str>) -> Result<Option<String>, String> {
    let Some(digest) = digest else {
        return Ok(None);
    };
    let bytes = overrides::cover_bytes(root, digest)?;
    let image = crate::library::artwork::decode_sanitized(&bytes)?.thumbnail(480, 480);
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageOutputFormat::WebP)
        .map_err(|_| INVALID)?;
    Ok(Some(format!(
        "data:image/webp;base64,{}",
        STANDARD.encode(out.into_inner())
    )))
}
fn sheet(root: &Path, mut record: Record) -> Result<ProfileSheet, String> {
    let undo = record.history.pop();
    let image = preview(root, record.current.photo.as_deref())?;
    let undo_image = match &undo {
        Some(prev) if prev.photo == record.current.photo => image.clone(),
        Some(prev) => preview(root, prev.photo.as_deref())?,
        None => None,
    };
    Ok(ProfileSheet {
        revision: record.revision,
        current: record.current,
        image,
        undo,
        undo_image,
    })
}
pub fn load(lib: &ActiveLibrary, key: Uuid) -> Result<ProfileSheet, String> {
    lib.check_drive()?;
    sheet(&lib.root, read(&lib.root, key)?)
}
pub fn save(
    lib: &ActiveLibrary,
    name: &str,
    revision: Option<Uuid>,
    edit: ProfileEdit,
) -> Result<ProfileSheet, String> {
    let _guard = WRITER.lock().map_err(|_| CHANGED)?;
    lib.check_drive()?;
    let key = artist_key(lib.summary.library_id, name);
    if lib
        .database
        .artist_detail(lib.summary.library_id, key)?
        .is_none()
    {
        return Err(CHANGED.into());
    }
    let mut record = read(&lib.root, key)?;
    if revision != record.revision {
        return Err(CHANGED.into());
    }
    match edit {
        ProfileEdit::Undo => record.current = record.history.pop().ok_or("Undo unavailable")?,
        ProfileEdit::Replace { profile } => {
            if !profile.valid() {
                return Err(INVALID.into());
            }
            if profile == record.current {
                return Err("No changes".into());
            }
            if let Some(d) = &profile.photo {
                overrides::persist_cover(&lib.root, lib.summary.library_id, d)?;
            }
            record
                .history
                .push(std::mem::replace(&mut record.current, profile));
            if record.history.len() > 10 {
                record.history.remove(0);
            }
        }
    }
    let folder = lib.root.join(".musiclib/overrides/artists");
    ensure_directory(&lib.root.join(".musiclib/overrides"))?;
    ensure_directory(&folder)?;
    if read(&lib.root, key)?.revision != revision {
        return Err(CHANGED.into());
    }
    lib.check_drive()?;
    record.revision = Some(Uuid::new_v4());
    write_bounded_json(&folder.join(format!("{key}.json")), &record, LIMIT)?;
    sheet(&lib.root, record)
}
