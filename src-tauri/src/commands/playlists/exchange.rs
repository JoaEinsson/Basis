use super::*;
use crate::portable::{paths::normalize_relative_path, workspace::write_atomic_bytes};
use std::path::Path;

const LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq)]
struct Entry {
    path: String,
    title: Option<String>,
    cue: Option<u32>,
}

fn time(s: &str) -> Result<u32, String> {
    let p = s
        .split(':')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Invalid CUE time")?;
    match p.as_slice() {
        &[m, s, f] if m < 70000 && s < 60 && f < 75 => Ok(m * 60000 + s * 1000 + f * 1000 / 75),
        _ => Err("Invalid CUE time".into()),
    }
}

fn parse(text: &str, cue: bool) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::<Entry>::new();
    let mut file = "";
    let mut audio = false;
    let mut title = None;
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if line.len() > 16384 || line.contains('\0') {
            return Err("Invalid playlist line".into());
        }
        if !cue {
            entries.push(Entry {
                path: line.into(),
                title: None,
                cue: None,
            });
        } else {
            let (key, arg) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let arg = arg.trim();
            match key.to_ascii_uppercase().as_str() {
                "FILE" => {
                    file = arg
                        .rsplit_once(char::is_whitespace)
                        .ok_or("Invalid CUE file")?
                        .0
                        .trim()
                        .trim_matches('"');
                    audio = false;
                }
                "TRACK" => {
                    audio = arg
                        .split_whitespace()
                        .last()
                        .is_some_and(|s| s.eq_ignore_ascii_case("audio"));
                    title = None;
                }
                "TITLE" if audio => title = Some(arg.trim_matches('"').to_owned()),
                "INDEX" if audio && arg.split_whitespace().next() == Some("01") => {
                    let start = time(arg.split_whitespace().nth(1).ok_or("Missing CUE time")?)?;
                    if file.is_empty()
                        || entries
                            .last()
                            .is_some_and(|e| e.path == file && e.cue >= Some(start))
                    {
                        return Err("Invalid CUE order".into());
                    }
                    entries.push(Entry {
                        path: file.into(),
                        title: title.take(),
                        cue: Some(start),
                    });
                    audio = false;
                }
                _ => (),
            }
        }
        if entries.len() > 50000 {
            return Err("Too many playlist entries".into());
        }
    }
    if entries.is_empty() {
        return Err("No audio entries found".into());
    }
    Ok(entries)
}

// The picker uses drive paths while canonicalize() returns verbatim drive paths.
fn drive_path(path: &Path) -> &Path {
    #[cfg(windows)]
    if let Some(drive) = path
        .to_str()
        .and_then(|p| p.strip_prefix(r"\\?\"))
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
    {
        return Path::new(drive);
    }
    path
}

// Resolve text lexically, never open or follow a path from a playlist.
fn relative(root: &Path, base: &Path, raw: &str) -> Option<String> {
    let raw = raw.replace('\\', "/");
    if raw.starts_with("//") || raw.contains("://") || raw.chars().any(char::is_control) {
        return None;
    }
    if raw.contains(':') && !Path::new(&raw).is_absolute() {
        return None;
    }
    let full = drive_path(base).join(raw);
    let mut clean = std::path::PathBuf::new();
    for c in full.components() {
        match c {
            std::path::Component::ParentDir => {
                if !clean.pop() {
                    return None;
                }
            }
            _ => clean.push(c),
        }
    }
    normalize_relative_path(clean.strip_prefix(drive_path(root)).ok()?.to_str()?).ok()
}

pub(super) fn import(library: &ActiveLibrary, path: &Path) -> Result<(Playlist, u32), String> {
    let text = crate::lyrics::notes::read_limited(path, LIMIT)
        .map_err(|_| "Choose a UTF-8 playlist up to 16 MiB")?;
    let entries = parse(
        &text,
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cue")),
    )?;
    let base = path.parent().ok_or("Missing folder")?;
    let paths = entries
        .iter()
        .map(|e| relative(&library.root, base, &e.path).unwrap_or_default())
        .collect::<Vec<_>>();
    let tracks = library.database.tracks_by_paths(&paths)?;
    let count = entries.len();
    let mut items = Vec::new();
    for (entry, track) in entries.into_iter().zip(tracks) {
        let Some(track) = track else { continue };
        if let (Some(t), Some(duration)) = (entry.cue, track.duration_ms) {
            if duration > 0. && t as f64 >= duration {
                return Err("CUE time exceeds recording length".into());
            }
        }
        let mut hint = TrackHint::from_track(&track);
        if entry.title.is_some() {
            hint.title = entry.title;
        }
        items.push(StaticPlaylistItem {
            path: track.rel_path,
            hint,
            cue_ms: entry.cue,
        });
    }
    if items.is_empty() {
        return Err("No tracks found in this library".into());
    }
    let skipped = (count - items.len()) as u32;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported")
        .to_owned();
    create_playlist(&library.root, PlaylistDraft::Static { name, items }).map(|p| (p, skipped))
}

pub(super) fn export(library: &ActiveLibrary, path: &Path, id: Uuid) -> Result<(), String> {
    let paths = match find_playlist(&library.root, id)? {
        Playlist::Static { items, .. } => {
            if items.iter().any(|i| i.cue_ms.is_some()) {
                return Err("M3U cannot preserve CUE chapters".into());
            }
            items.into_iter().map(|i| i.path).collect::<Vec<_>>()
        }
        Playlist::Smart { query, sort, .. } => {
            let ids = library.database.playlist_ids(
                &QueryRequest {
                    entity: EntityKind::Track,
                    query,
                    sort,
                    page: 0,
                    page_size: RESOLVE_PAGE_SIZE,
                },
                50001,
            )?;
            if ids.len() > 50000 {
                return Err("Too many tracks to export".into());
            }
            library
                .database
                .tracks_by_ids(&ids)?
                .into_iter()
                .map(|t| t.rel_path)
                .collect()
        }
    };
    let mut out = String::from("#EXTM3U\n");
    let parent = path.parent().ok_or("Missing folder")?;
    for rel in paths {
        let file = drive_path(&library.root).join(rel);
        let local = file.strip_prefix(drive_path(parent)).ok();
        if local.is_some() {
            out.push_str("./")
        }
        let value = local
            .unwrap_or(&file)
            .to_str()
            .ok_or("Invalid playlist path")?;
        if value.chars().any(char::is_control) {
            return Err("Invalid path in playlist".into());
        }
        out.push_str(&value.replace('\\', "/"));
        out.push('\n');
        if out.len() > LIMIT {
            return Err("Playlist exceeds 16 MiB".into());
        }
    }
    write_atomic_bytes(path, out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chapters_and_repeated_paths() {
        let rows=parse("FILE \"A B.flac\" WAVE\n TRACK 01 AUDIO\n TITLE \"Start\"\n INDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 00 00:01:00\nINDEX 01 01:02:15",true).unwrap();
        assert_eq!(rows[0].path, "A B.flac");
        assert_eq!(rows[0].title.as_deref(), Some("Start"));
        assert_eq!(rows[1].cue, Some(62200));
        assert!(time("00:61:00").is_err());
        assert!(time("03:01:75").is_err());
        assert_eq!(
            parse("\u{feff}#EXTM3U\r\none\n#EXTINF:3\none\n", false)
                .unwrap()
                .len(),
            2
        );
    }
    #[test]
    fn indexed_playlist_roundtrip_keeps_order_and_chapters() {
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("music");
        let outside = temp.path().join("exports");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        let audio = root.join("Café.wav");
        let bytes = include_bytes!("../../../../fixtures/library-a/Café/four.wav");
        fs::write(&audio, bytes).unwrap();
        let lib =
            crate::library::service::open_library(root.clone(), temp.path(), temp.path()).unwrap();
        crate::library::scanner::scan_library(
            &lib.root,
            lib.summary.library_id,
            &lib.database,
            &lib.artwork_cache_dir,
            |_| {},
        )
        .unwrap();
        let source = root.join("source.m3u");
        fs::write(
            &source,
            format!(
                "#EXTM3U\n./Café.wav\n../outside.wav\n{}\n",
                drive_path(&audio).display()
            ),
        )
        .unwrap();
        let (list, skipped) = import(&lib, &source).unwrap();
        assert_eq!(skipped, 1);
        for output in [root.join("local.m3u8"), outside.join("external.m3u8")] {
            export(&lib, &output, list.id()).unwrap();
            let text = fs::read_to_string(&output).unwrap();
            assert!(text.starts_with("#EXTM3U\n"));
            assert!(!text.contains("//?/"));
            let (Playlist::Static { items, .. }, 0) = import(&lib, &output).unwrap() else {
                panic!()
            };
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|e| e.path == "Café.wav"));
        }
        let cue = root.join("chapters.cue");
        fs::write(&cue,"FILE \"Café.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Part 2\"\nINDEX 01 00:00:15").unwrap();
        let (chapters, skipped) = import(&lib, &cue).unwrap();
        assert_eq!(skipped, 0);
        assert!(export(&lib, &root.join("lossy.m3u"), chapters.id()).is_err());
        let Playlist::Static { items, .. } = chapters else {
            panic!()
        };
        assert_eq!(items[1].cue_ms, Some(200));
        assert_eq!(items[1].hint.title.as_deref(), Some("Part 2"));
        assert_eq!(fs::read(audio).unwrap(), bytes);
    }

    #[test]
    fn no_external_paths() {
        let root = Path::new("music");
        let base = Path::new("music/mixes");
        assert_eq!(
            relative(root, base, "../songs/a.flac").as_deref(),
            Some("songs/a.flac")
        );
        for path in [
            "../../remote",
            "https://example.org",
            "\\\\host\\share\\file",
        ] {
            assert_eq!(relative(root, base, path), None)
        }
    }
}
