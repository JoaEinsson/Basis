use crate::{
    app_state::ActiveLibrary,
    domain::{metadata::album_key, query::TrackDto, track::IndexedTrack},
    library::{
        artwork::ArtworkBatch,
        scanner::{modified_ns, read_track},
    },
    portable::{
        manifest::ensure_directory,
        paths::{normalize_relative_path, resolve_inside_root},
        workspace::{read_json, write_atomic_bytes, write_bounded_json},
    },
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_IMAGE: u64 = 12 * 1024 * 1024;
pub const LIMIT: usize = 500;
pub static WRITER: Mutex<()> = Mutex::new(());
const FIELDS: [&str; 17] = [
    "title",
    "artist",
    "guests",
    "albumArtist",
    "album",
    "date",
    "track",
    "disc",
    "genres",
    "composer",
    "comment",
    "recordingId",
    "releaseId",
    "artistId",
    "cover",
    "rating",
    "labels",
];
pub type Fields = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditedTrack {
    pub id: Uuid,
    pub changes: Fields,
}
#[derive(Clone, Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub id: Uuid,
    pub path: String,
    pub original: Fields,
    pub changes: Fields,
    pub duration_ms: Option<f64>,
    pub artwork_key: Option<String>,
}
#[derive(Clone, Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub revision: Option<Uuid>,
    pub tracks: Vec<Details>,
    pub can_undo: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Undo {
    before: BTreeMap<String, Fields>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    schema: u32,
    revision: Option<Uuid>,
    tracks: BTreeMap<String, Fields>,
    undo: Option<Undo>,
}

// Keep the first undo in the legacy catalog. The sidecar has the older
// batches for both revisions of an atomic catalog replacement. A crash on
// either side of the rename leaves exactly one matching history.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditHistory {
    schema: u32,
    revisions: BTreeMap<Uuid, Vec<Undo>>,
}
const HISTORY: &str = ".musiclib/overrides/tracks/history.json";

impl EditHistory {
    fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(HISTORY);
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self {
                schema: 1,
                revisions: BTreeMap::new(),
            });
        }
        resolve_inside_root(root, HISTORY)?;
        let parsed: Self = read_json(&path, "Edit history", MAX_FILE)?;
        if parsed.schema != 1 || parsed.revisions.len() > 2 {
            return Err("Unsupported edit history".into());
        }
        for (revision, batches) in &parsed.revisions {
            if revision.is_nil() || batches.len() > 9 {
                return Err("Invalid edit history".into());
            }
            for batch in batches {
                if batch.before.is_empty() || batch.before.len() > LIMIT {
                    return Err("Invalid edit history".into());
                }
                for (path, fields) in &batch.before {
                    if !super::relink::audio(path) {
                        return Err("Invalid metadata path".into());
                    }
                    validate(fields)?;
                }
            }
        }
        Ok(parsed)
    }
    fn for_revision(root: &Path, revision: Option<Uuid>) -> Result<Vec<Undo>, String> {
        let mut history = Self::load(root)?;
        Ok(revision
            .and_then(|id| history.revisions.remove(&id))
            .unwrap_or_default())
    }
    fn prepare(
        root: &Path,
        old: Option<Uuid>,
        next: Uuid,
        previous: Vec<Undo>,
        new: Vec<Undo>,
    ) -> Result<(), String> {
        if previous.is_empty() && new.is_empty() {
            return Ok(());
        }
        let mut revisions = BTreeMap::from([(next, new)]);
        if let Some(id) = old {
            revisions.insert(id, previous);
        }
        write_bounded_json(
            &root.join(HISTORY),
            &Self {
                schema: 1,
                revisions,
            },
            MAX_FILE,
        )
    }
}

pub(super) fn check_history(root: &Path) -> Result<(), String> {
    let history = EditHistory::load(root)?;
    for digest in history
        .revisions
        .values()
        .flatten()
        .flat_map(|u| u.before.values())
        .filter_map(|f| f.get("cover"))
        .filter(|c| !c.is_empty())
        .collect::<BTreeSet<_>>()
    {
        cover_bytes(root, digest)?;
    }
    Ok(())
}

fn validate(f: &Fields) -> Result<(), String> {
    for (k, v) in f {
        if !FIELDS.contains(&k.as_str())
            || v.len() > 8192
            || v.chars()
                .any(|c| c.is_control() && !(k == "comment" && matches!(c, '\n' | '\r' | '\t')))
        {
            return Err(format!("Invalid metadata field: {k}"));
        }
        if v.is_empty() {
            continue;
        }
        let valid = match k.as_str() {
            "recordingId" | "releaseId" | "artistId" => Uuid::parse_str(v).is_ok(),
            "rating" => matches!(v.as_str(), "1" | "2" | "3" | "4" | "5"),
            "labels" => v.split(';').count() <= 64,
            "date" => valid_date(v),
            "disc" | "track" => v.parse::<u32>().is_ok_and(|n| (1..=9999).contains(&n)),
            "cover" => valid_digest(v),
            "guests" | "genres" => v.split(';').count() <= 64,
            _ => true,
        };
        if !valid {
            return Err(format!("Check {k}"));
        }
    }
    Ok(())
}
pub(crate) fn valid_date(value: &str) -> bool {
    let mut parts = value.split('-');
    let Some(year) = parts
        .next()
        .filter(|s| s.len() == 4)
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| *n > 0)
    else {
        return false;
    };
    let Some(m) = parts.next() else { return true };
    let Some(month) = m
        .parse::<u8>()
        .ok()
        .filter(|_| m.len() == 2)
        .and_then(|n| time::Month::try_from(n).ok())
    else {
        return false;
    };
    let Some(d) = parts.next() else { return true };
    d.len() == 2
        && parts.next().is_none()
        && d.parse::<u8>()
            .is_ok_and(|n| time::Date::from_calendar_date(year, month, n).is_ok())
}
pub(super) fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn folder(root: &Path, part: &str) -> Result<PathBuf, String> {
    let mut p = root.to_owned();
    if !p.is_dir() {
        return Err("Music folder unavailable".into());
    }
    for name in [".musiclib", "overrides", part] {
        p.push(name);
        ensure_directory(&p)?;
    }
    Ok(p)
}

#[derive(Serialize, Type)]
pub struct CoverPreview {
    pub digest: String,
    pub image: String,
}
type StagedCover = (Uuid, String, Vec<u8>);
static STAGED: Mutex<Vec<StagedCover>> = Mutex::new(Vec::new());
pub fn stage_cover(library_id: Uuid, bytes: &[u8]) -> Result<CoverPreview, String> {
    if bytes.len() as u64 > MAX_IMAGE {
        return Err("Choose an image under 12 MiB".into());
    }
    let image = crate::library::artwork::decode_sanitized(bytes)?.thumbnail(1200, 1200);
    let mut buffer = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut buffer, image::ImageOutputFormat::WebP)
        .map_err(|e| e.to_string())?;
    let bytes = buffer.into_inner();
    let digest = blake3::hash(&bytes).to_hex().to_string();
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut thumb = std::io::Cursor::new(Vec::new());
    image
        .thumbnail(144, 144)
        .write_to(&mut thumb, image::ImageOutputFormat::WebP)
        .map_err(|e| e.to_string())?;
    let image = format!(
        "data:image/webp;base64,{}",
        STANDARD.encode(thumb.into_inner())
    );
    let mut staged = STAGED.lock().map_err(|_| "Artwork unavailable")?;
    // A late preview from a previous library must not evict every preview
    // of the active one. Keep the same global count and byte limits.
    staged.retain(|(id, key, _)| *id != library_id || *key != digest);
    while !staged.is_empty()
        && (staged.len() >= 16
            || staged.iter().map(|(_, _, b)| b.len()).sum::<usize>() + bytes.len()
                > 32 * 1024 * 1024)
    {
        staged.remove(0);
    }
    staged.push((library_id, digest.clone(), bytes));
    Ok(CoverPreview { digest, image })
}

pub(super) fn persist_cover(root: &Path, library_id: Uuid, digest: &str) -> Result<(), String> {
    if !valid_digest(digest) {
        return Err("Invalid artwork key".into());
    }
    let path = folder(root, "artwork")?.join(format!("{digest}.webp"));
    if path.try_exists().map_err(|e| e.to_string())? {
        cover_bytes(root, digest)?;
    } else {
        let staged = STAGED.lock().map_err(|_| "Artwork unavailable")?;
        let (_, _, bytes) = staged
            .iter()
            .find(|(id, key, _)| *id == library_id && key == digest)
            .ok_or("Select the cover again")?;
        write_atomic_bytes(&path, bytes)?;
    }
    Ok(())
}
pub fn cover_bytes(root: &Path, digest: &str) -> Result<Vec<u8>, String> {
    if !valid_digest(digest) {
        return Err("Invalid artwork key".into());
    }
    let path = resolve_inside_root(root, &format!(".musiclib/overrides/artwork/{digest}.webp"))?;
    if !path.is_file() {
        return Err("Missing artwork".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_IMAGE + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_IMAGE || blake3::hash(&bytes).to_hex().as_str() != digest {
        return Err("Invalid artwork".into());
    }
    Ok(bytes)
}

fn list(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    text.split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .map(str::to_string)
        .collect()
}
impl Catalog {
    pub fn for_scan(root: &Path) -> Self {
        Self::load(root).unwrap_or_else(|_| Self::empty())
    }
    fn empty() -> Self {
        Self {
            schema: 1,
            revision: None,
            tracks: BTreeMap::new(),
            undo: None,
        }
    }
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(".musiclib/overrides/tracks/catalog.json");
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self::empty());
        }
        resolve_inside_root(root, ".musiclib/overrides/tracks/catalog.json")?;
        let catalog: Self = read_json(&path, "Metadata overrides", MAX_FILE)?;
        if catalog.schema != 1 || catalog.revision.is_none() {
            return Err("Unsupported metadata overrides".into());
        }
        for (path, fields) in catalog
            .tracks
            .iter()
            .chain(catalog.undo.iter().flat_map(|u| u.before.iter()))
        {
            if normalize_relative_path(path)? != *path || path.starts_with(".musiclib/") {
                return Err("Invalid metadata path".into());
            }
            validate(fields)?;
        }
        Ok(catalog)
    }

    pub(super) fn visit_paths(
        &self,
        root: &Path,
        mut visit: impl FnMut(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let previous = EditHistory::for_revision(root, self.revision)?;
        for path in self.tracks.keys().chain(
            self.undo
                .iter()
                .chain(&previous)
                .flat_map(|edit| edit.before.keys()),
        ) {
            visit(path)?;
        }
        Ok(())
    }

    pub(super) fn reconnect(&mut self, root: &Path, from: &str, to: &str) -> Result<(), String> {
        if self.tracks.contains_key(to)
            || self
                .undo
                .as_ref()
                .is_some_and(|u| u.before.contains_key(to))
        {
            return Err(super::relink::CONFLICT.into());
        }
        let mut changed = false;
        if let Some(fields) = self.tracks.remove(from) {
            self.tracks.insert(to.to_owned(), fields);
            changed = true;
        }
        let previous = EditHistory::for_revision(root, self.revision)?;
        let mut history = previous.clone();
        for undo in self.undo.iter_mut().chain(history.iter_mut()) {
            if undo.before.contains_key(to) {
                return Err(super::relink::CONFLICT.into());
            }
            if let Some(fields) = undo.before.remove(from) {
                undo.before.insert(to.to_owned(), fields);
                changed = true;
            }
        }
        if changed {
            let next = Uuid::new_v4();
            EditHistory::prepare(root, self.revision, next, previous, history)?;
            self.revision = Some(next);
            write_bounded_json(
                &root.join(".musiclib/overrides/tracks/catalog.json"),
                self,
                MAX_FILE,
            )?;
        }
        Ok(())
    }

    pub(super) fn cover_references(&self) -> impl Iterator<Item = &str> {
        self.tracks
            .values()
            .chain(self.undo.iter().flat_map(|undo| undo.before.values()))
            .filter_map(|f| f.get("cover"))
            .filter(|v| !v.is_empty())
            .map(String::as_str)
    }

    pub fn cover(&self, rel: &str) -> Option<&str> {
        self.tracks
            .get(rel)?
            .get("cover")
            .filter(|v| !v.is_empty())
            .map(String::as_str)
    }

    pub fn stamp(&self, path: &str) -> Option<String> {
        self.tracks.get(path).map(|f| {
            blake3::hash(&serde_json::to_vec(f).expect("string fields"))
                .to_hex()
                .to_string()
        })
    }

    pub fn apply(
        &self,
        root: &Path,
        library_id: Uuid,
        t: &mut IndexedTrack,
        art: &mut ArtworkBatch<'_>,
    ) -> Result<(), String> {
        let Some(f) = self.tracks.get(&t.rel_path) else {
            return Ok(());
        };
        let original =
            serde_json::to_string(&(&t.title, &t.artist, &t.album)).map_err(|e| e.to_string())?;
        let mut complete = true;
        let mut guests = t.artists.iter().skip(1).cloned().collect::<Vec<_>>();
        for (k, v) in f {
            let value = (!v.is_empty()).then(|| v.clone());
            match k.as_str() {
                "title" => t.title = value,
                "artist" => t.artist = value,
                "guests" => guests = list(v),
                "albumArtist" => t.album_artist = value,
                "album" => t.album = value,
                "date" => t.year = v.get(..4).and_then(|s| s.parse().ok()),
                "disc" => t.disc_no = v.parse().ok(),
                "track" => t.track_no = v.parse().ok(),
                "genres" => t.genres = list(v),
                "rating" => t.rating = v.parse().ok(),
                "labels" => t.labels = value,
                "composer" => t.composer = value,
                "cover" => {
                    t.artwork_key = if v.is_empty() {
                        None
                    } else {
                        match cover_bytes(root, v).and_then(|bytes| {
                            art.cache(&bytes, &t.rel_path, t.file_size, t.mtime_ns)
                        }) {
                            Ok(key) => Some(key),
                            Err(_) => {
                                complete = false;
                                t.artwork_key.take()
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        t.artists = t
            .artist
            .iter()
            .cloned()
            .chain(guests.into_iter().filter(|a| Some(a) != t.artist.as_ref()))
            .collect();
        t.album_key = album_key(
            library_id,
            &t.rel_path,
            t.album_artist.as_deref(),
            t.artist.as_deref(),
            t.album.as_deref(),
            t.year,
            t.compilation,
        );
        t.original_credit = Some(original);
        if complete {
            t.edit_stamp = self.stamp(&t.rel_path);
        }
        Ok(())
    }

    pub fn sheet(&self, root: &Path, tracks: &[TrackDto]) -> Result<Sheet, String> {
        use lofty::{file::TaggedFileExt, tag::ItemKey};
        let mut details = Vec::with_capacity(tracks.len());
        for track in tracks {
            let path = resolve_inside_root(root, &track.rel_path)?;
            let tagged = lofty::read_from_path(path)
                .map_err(|_| format!("Cannot read {}", track.rel_path))?;
            let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
            let mut original = Fields::new();
            let mut raw = track.clone();
            if let Some(s) = &raw.original_credit {
                (raw.title, raw.artist, raw.album) =
                    serde_json::from_str(s).map_err(|e| e.to_string())?;
            }
            let changes = self
                .tracks
                .get(&track.rel_path)
                .cloned()
                .unwrap_or_default();
            let text = |key| {
                tag.and_then(|t| t.get_string(key))
                    .unwrap_or_default()
                    .to_owned()
            };
            original.insert("title".into(), raw.title.unwrap_or_default());
            original.insert("artist".into(), raw.artist.unwrap_or_default());
            original.insert("album".into(), raw.album.unwrap_or_default());
            for (key, item) in [
                ("albumArtist", ItemKey::AlbumArtist),
                ("composer", ItemKey::Composer),
                ("comment", ItemKey::Comment),
                ("recordingId", ItemKey::MusicBrainzRecordingId),
                ("releaseId", ItemKey::MusicBrainzReleaseId),
                ("artistId", ItemKey::MusicBrainzArtistId),
            ] {
                original.insert(key.into(), text(item));
            }
            if let Some(tag) = tag {
                use lofty::tag::Accessor;
                original.insert(
                    "date".into(),
                    tag.date().map(|d| d.to_string()).unwrap_or_default(),
                );
                original.insert(
                    "track".into(),
                    tag.track().map(|n| n.to_string()).unwrap_or_default(),
                );
                original.insert(
                    "disc".into(),
                    tag.disk().map(|n| n.to_string()).unwrap_or_default(),
                );
                original.insert(
                    "genres".into(),
                    tag.get_strings(ItemKey::Genre)
                        .collect::<Vec<_>>()
                        .join("; "),
                );
                original.insert(
                    "guests".into(),
                    tag.get_strings(ItemKey::TrackArtists)
                        .skip(1)
                        .collect::<Vec<_>>()
                        .join("; "),
                );
            }
            details.push(Details {
                id: track.id,
                path: track.rel_path.clone(),
                original,
                changes,
                duration_ms: track.duration_ms,
                artwork_key: track.artwork_key.clone(),
            });
        }
        let can_undo = self.undo.as_ref().is_some_and(|u| {
            u.before.len() == tracks.len()
                && tracks.iter().all(|t| u.before.contains_key(&t.rel_path))
        });
        Ok(Sheet {
            revision: self.revision,
            tracks: details,
            can_undo,
        })
    }

    pub fn save(
        &mut self,
        library: &ActiveLibrary,
        tracks: &[TrackDto],
        edits: Vec<EditedTrack>,
        revision: Option<Uuid>,
        undo: bool,
    ) -> Result<(), String> {
        if revision != self.revision {
            return Err("Metadata changed. Reopen the editor.".into());
        }
        if edits.is_empty() || edits.len() > LIMIT || edits.len() != tracks.len() {
            return Err("Invalid track selection".into());
        }
        let root = &library.root;
        let mut before = BTreeMap::new();
        let mut artwork = ArtworkBatch::new(&library.artwork_cache_dir);
        let mut updated = Vec::new();
        let mut covers = BTreeSet::new();
        for (track, edit) in tracks.iter().zip(edits) {
            let rel = &track.rel_path;
            if track.id != edit.id
                || before
                    .insert(
                        rel.clone(),
                        self.tracks.get(rel).cloned().unwrap_or_default(),
                    )
                    .is_some()
            {
                return Err("Invalid or repeated track".into());
            }
            let fields = if undo {
                self.undo
                    .as_ref()
                    .filter(|u| u.before.len() == tracks.len())
                    .and_then(|u| u.before.get(rel))
                    .cloned()
                    .ok_or("Undo unavailable")?
            } else {
                edit.changes
            };
            validate(&fields)?;
            if let Some(cover) = fields.get("cover").filter(|s| !s.is_empty()) {
                if covers.insert(cover.clone()) {
                    persist_cover(root, library.summary.library_id, cover)?;
                }
            }
            if fields.is_empty() {
                self.tracks.remove(rel);
            } else {
                self.tracks.insert(rel.clone(), fields);
            }
            let path = resolve_inside_root(root, rel)?;
            let meta = path.metadata().map_err(|e| e.to_string())?;
            let mut item = read_track(
                &path,
                library.summary.library_id,
                rel.clone(),
                meta.len() as i64,
                modified_ns(&meta),
                &mut artwork,
            )?;
            if item.id != track.id {
                return Err("The library changed".into());
            }
            self.apply(root, library.summary.library_id, &mut item, &mut artwork)?;
            if item.edit_stamp != self.stamp(rel) {
                return Err("Cover could not be cached".into());
            }
            updated.push(item);
        }
        let previous = EditHistory::for_revision(root, self.revision)?;
        let mut history = previous.clone();
        let next = Uuid::new_v4();
        self.revision = Some(next);
        if undo {
            self.undo = history.pop();
        } else {
            if let Some(last) = self.undo.take() {
                history.push(last);
            }
            if history.len() > 9 {
                history.remove(0);
            }
            self.undo = Some(Undo { before });
        }
        let dir = folder(root, "tracks")?;
        let db = &library.database;
        let session = db.scan_session(0)?;
        for item in &updated {
            session.upsert_track(item)?;
        }
        if Catalog::load(root)?.revision != revision {
            return Err("Metadata changed. Reopen the editor.".into());
        }
        EditHistory::prepare(root, revision, next, previous, history)?;
        write_bounded_json(&dir.join("catalog.json"), self, MAX_FILE)?;
        session.commit()?;
        db.reproject_album_identities(library.summary.library_id)
    }
}
