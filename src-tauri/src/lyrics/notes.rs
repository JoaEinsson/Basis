use crate::{
    domain::{lyrics::LyricsLine, query::TrackDto},
    lyrics::lrc::parse_lrc,
    portable::{paths::resolve_inside_root, workspace::write_atomic_bytes},
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{fs, io::Read, path::Path, sync::Mutex};
use uuid::Uuid;
pub(crate) const LRC_LIMIT: usize = 1024 * 1024;
const FILE_LIMIT: usize = 5 * LRC_LIMIT;
static NOTE_WRITER: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bookmark {
    pub position_ms: u32,
    pub label: String,
    pub lyric: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListeningNotes {
    pub revision: Option<Uuid>,
    pub edited: Option<String>,
    pub translation: Option<String>,
    pub bookmarks: Vec<Bookmark>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    schema: u32,
    rel_path: String,
    recording: String,
    notes: ListeningNotes,
}

#[derive(Serialize, Type)]
pub struct ListeningSheet {
    pub(crate) notes: ListeningNotes,
    pub(crate) lines: Vec<LyricsLine>,
    pub(crate) translations: Vec<LyricsLine>,
}

pub(crate) fn validated_lrc(text: &str) -> Result<Vec<LyricsLine>, String> {
    let lines = parse_lrc(text)?;
    if text.contains('\0') || !lines.iter().any(|line| !line.text.trim().is_empty()) {
        return Err("Choose an LRC file with timed lyrics".into());
    }
    Ok(lines)
}

pub(crate) fn read_limited(path: &Path, limit: usize) -> Result<String, String> {
    let mut s = String::new();
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Choose a regular file".into());
    }
    file.take(limit as u64 + 1)
        .read_to_string(&mut s)
        .map_err(|_| "Use a UTF-8 text file")?;
    if s.len() > limit {
        return Err("Lyrics file is too large".into());
    }
    Ok(s)
}

fn sheet(notes: ListeningNotes) -> Result<ListeningSheet, String> {
    if notes.bookmarks.len() > 512
        || notes
            .bookmarks
            .iter()
            .any(|b| b.label.trim().is_empty() || b.label.len() > 1024 || b.label.contains('\0'))
    {
        return Err("Check bookmark names and the 512 bookmark limit".into());
    }
    Ok(ListeningSheet {
        lines: notes
            .edited
            .as_deref()
            .map(validated_lrc)
            .transpose()?
            .unwrap_or_default(),
        translations: notes
            .translation
            .as_deref()
            .map(validated_lrc)
            .transpose()?
            .unwrap_or_default(),
        notes,
    })
}

pub(crate) fn notes_at(
    root: &Path,
    track: &TrackDto,
    changes: Option<ListeningNotes>,
) -> Result<ListeningSheet, String> {
    let _lock = NOTE_WRITER
        .lock()
        .map_err(|_| "Listening notes unavailable")?;
    resolve_inside_root(root, &track.rel_path)?;
    let (title, artist, album) = track.recording_credit();
    let recording = serde_json::to_string(&(title, artist, album, track.duration_ms))
        .map_err(|e| e.to_string())?;
    let key = blake3::hash(format!("{}\0{recording}", track.rel_path).as_bytes());
    let mut dir = root.to_path_buf();
    for name in [".musiclib", "lyrics", "listening"] {
        dir.push(name);
        match fs::symlink_metadata(&dir) {
            Ok(meta) => {
                if !meta.is_dir()
                    || meta.is_symlink()
                    || !dir
                        .canonicalize()
                        .map_err(|e| e.to_string())?
                        .starts_with(root.canonicalize().map_err(|e| e.to_string())?)
                {
                    return Err("Invalid lyrics folder".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if changes.is_none() {
                    return sheet(ListeningNotes::default());
                }
                fs::create_dir(&dir).map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let path = dir.join(format!("{key}.json"));
    let current = match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && !m.is_symlink() => {
            let saved: Stored = serde_json::from_str(&read_limited(&path, FILE_LIMIT)?)
                .map_err(|_| "Invalid listening notes")?;
            if saved.schema != 1
                || saved.recording != recording
                || saved.rel_path != track.rel_path
                || saved.notes.revision.is_none()
            {
                return Err("Unsupported listening notes".into());
            }
            sheet(saved.notes)?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => sheet(ListeningNotes::default())?,
        _ => return Err("Cannot open listening notes".into()),
    };
    let Some(mut notes) = changes else {
        return Ok(current);
    };
    if notes.revision != current.notes.revision {
        return Err("Lyrics changed. Reopen the track before saving.".into());
    }
    notes.revision = Some(Uuid::new_v4());
    let result = sheet(notes)?;
    let bytes = serde_json::to_vec(&Stored {
        schema: 1,
        rel_path: track.rel_path.clone(),
        recording,
        notes: result.notes.clone(),
    })
    .map_err(|e| e.to_string())?;
    if bytes.len() > FILE_LIMIT {
        return Err("Listening notes are too large".into());
    }
    write_atomic_bytes(&path, &bytes)?;
    Ok(result)
}
