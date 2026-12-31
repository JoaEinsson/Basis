use super::*;
use crate::{
    domain::playlist::MAX_PLAYLIST_ITEMS,
    portable::{
        paths::normalize_relative_path, playlists::MAX_PLAYLIST_FILE_BYTES,
        workspace::write_atomic_bytes,
    },
};
use std::path::Path;

mod sources;
pub(super) use sources::{load, Selection};
const LIMIT: usize = 16 * 1024 * 1024;
const LARGE: &str = "Too many playlist entries";

// Bound the expanded preview, including repeated metadata, before retaining
// each row. The portable writer separately enforces the exact JSON file size.
struct PreviewBudget(usize);

impl PreviewBudget {
    fn new() -> Self {
        Self(MAX_PLAYLIST_FILE_BYTES as usize)
    }

    fn charge(&mut self, item: &StaticPlaylistItem) -> Result<(), String> {
        item.hint
            .validate()
            .map_err(|_| "Invalid playlist or library file")?;
        let bytes = serde_json::to_vec(item).map_err(|e| e.to_string())?.len();
        self.0 = self.0.checked_sub(bytes + 128).ok_or(LARGE)?;
        Ok(())
    }
}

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
    let mut cue_path_bytes = 0;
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
                    // A pregap can end the previous file. Keep the pending
                    // TRACK and TITLE until INDEX 01 in the next file.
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
                    cue_path_bytes += file.len();
                    if cue_path_bytes > MAX_PLAYLIST_FILE_BYTES as usize {
                        return Err(LARGE.into());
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
        if entries.len() > MAX_PLAYLIST_ITEMS {
            return Err(LARGE.into());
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

fn below_folder<'a>(path: &'a Path, folder: &Path) -> Option<&'a Path> {
    if let Ok(relative) = path.strip_prefix(folder) {
        return Some(relative);
    }
    #[cfg(windows)]
    {
        // Windows can canonicalize an ancestor's spelling differently from
        // the playlist. Preserve the original relative text for index lookup.
        let mut parts = path.components();
        for expected in folder.components() {
            if !parts
                .next()?
                .as_os_str()
                .eq_ignore_ascii_case(expected.as_os_str())
            {
                return None;
            }
        }
        Some(parts.as_path())
    }
    #[cfg(not(windows))]
    None
}

// Resolve text lexically, never open or follow a path from a playlist.
fn relative(root: &Path, base: &Path, raw: &str) -> Option<String> {
    let decoded;
    let raw = if raw
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    {
        let url = tauri::Url::parse(raw).ok()?;
        if url.host_str().is_some() || url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        decoded = url.to_file_path().ok()?;
        decoded.to_str()?
    } else {
        raw
    };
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
    normalize_relative_path(below_folder(&clean, drive_path(root))?.to_str()?).ok()
}

#[cfg(test)]
fn import(library: &ActiveLibrary, path: &Path) -> Result<(Playlist, u32), String> {
    let mut groups = load(library, path)?;
    let selection = groups.remove(0);
    create_playlist(
        &library.root,
        PlaylistDraft::Static {
            name: selection.name,
            items: selection.items,
        },
    )
    .map(|p| (p, selection.skipped))
}

fn resolve(
    library: &ActiveLibrary,
    path: &Path,
    entries: Vec<Entry>,
    uri_base: Option<&tauri::Url>,
    unavailable: &mut Vec<String>,
) -> Result<(Vec<StaticPlaylistItem>, u32), String> {
    let base = path.parent().ok_or("Missing folder")?;
    let paths = entries.iter().map(|e| {
        // XSPF locations are URI references. Expand them one at a time so
        // the base directory is never duplicated for an entire playlist.
        if let Some(uri) = uri_base {
            let url = uri.join(&e.path).ok()?;
            if url.scheme() != "file" || url.host_str().is_some() {
                return None;
            }
            relative(&library.root, base, url.as_str())
        } else {
            relative(&library.root, base, &e.path)
        }
    });
    let count = entries.len();
    let mut matched = vec![false; count];
    let mut items = Vec::new();
    let mut budget = PreviewBudget::new();
    library.database.playlist_hints(paths, |i, mut item| {
        matched[i] = true;
        let entry = &entries[i];
        if let (Some(t), Some(duration)) = (entry.cue, item.hint.duration_ms) {
            if duration > 0. && t as f64 >= duration {
                return Err("CUE time exceeds recording length".into());
            }
        }
        if entry.title.is_some() {
            item.hint.title.clone_from(&entry.title);
        }
        item.cue_ms = entry.cue;
        budget.charge(&item)?;
        items.push(item);
        Ok(())
    })?;
    let skipped = (count - items.len()) as u32;
    for (entry, _) in entries
        .iter()
        .zip(matched)
        .filter(|(_, found)| !found)
        .take(6)
    {
        sources::record_missing(unavailable, &entry.path);
    }
    Ok((items, skipped))
}

pub(super) fn playlist_paths(library: &ActiveLibrary, id: Uuid) -> Result<Vec<String>, String> {
    Ok(match find_playlist(&library.root, id)? {
        Playlist::Static { items, .. } => {
            if items.iter().any(|i| i.cue_ms.is_some()) {
                return Err("M3U cannot preserve CUE chapters".into());
            }
            items.into_iter().map(|i| i.path).collect::<Vec<_>>()
        }
        Playlist::Smart { query, sort, .. } => {
            let paths = library.database.playlist_paths(
                &QueryRequest {
                    entity: EntityKind::Track,
                    query,
                    sort,
                    page: 0,
                    page_size: RESOLVE_PAGE_SIZE,
                },
                MAX_PLAYLIST_ITEMS + 1,
            )?;
            if paths.len() > MAX_PLAYLIST_ITEMS {
                return Err("Too many tracks to export".into());
            }
            paths
        }
    })
}
pub(super) fn export(library: &ActiveLibrary, path: &Path, id: Uuid) -> Result<(), String> {
    let paths = playlist_paths(library, id)?;
    let mut out = String::from("#EXTM3U\n");
    let parent = path.parent().ok_or("Missing folder")?;
    for rel in paths {
        let file = drive_path(&library.root).join(rel);
        let local = below_folder(&file, drive_path(parent));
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
    #[ignore = "measures preview of a 50,000-entry import with synthetic metadata"]
    fn measure_import_preview() {
        use std::{fs, time::Instant};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("music");
        fs::create_dir(&root).unwrap();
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
        let file = root.join("import.m3u8");
        fs::write(&file, "Café.wav\n".repeat(MAX_PLAYLIST_ITEMS)).unwrap();
        let db = lib.database.connect().unwrap();
        // Large unrelated metadata must not be expanded per occurrence.
        db.execute("UPDATE tracks SET labels=?1", ["x".repeat(8192)])
            .unwrap();
        let start = Instant::now();
        let preview = load(&lib, &file).unwrap();
        assert_eq!(preview[0].items.len(), MAX_PLAYLIST_ITEMS);
        assert!(preview[0].items.iter().all(|item| item.path == "Café.wav"));
        eprintln!("50,000 matched entries: {:?}", start.elapsed());
        drop(preview);
        // The same small input exceeds the expanded budget with large hints.
        db.execute("UPDATE tracks SET title=?1", ["y".repeat(8192)])
            .unwrap();
        let start = Instant::now();
        assert_eq!(load(&lib, &file).err().as_deref(), Some(LARGE));
        eprintln!("oversized preview rejected: {:?}", start.elapsed());
        assert!(load_playlists(&root).unwrap().playlists.is_empty());
        assert_eq!(fs::read(audio).unwrap(), bytes);
    }

    #[test]
    fn preview_limits_include_expanded_hints_and_repeated_items() {
        let mut item = StaticPlaylistItem {
            path: "Café.wav".into(),
            hint: TrackHint {
                title: Some("T".repeat(2048)),
                artist: None,
                album: None,
                duration_ms: None,
                track_no: None,
                disc_no: None,
            },
            cue_ms: None,
            cue_end_ms: None,
        };
        let mut budget = PreviewBudget(4096);
        budget.charge(&item).unwrap();
        let remaining = budget.0;
        assert_eq!(budget.charge(&item).unwrap_err(), LARGE);
        assert_eq!(budget.0, remaining);
        item.hint.title = Some("T".repeat(16 * 1024 + 1));
        assert!(PreviewBudget::new().charge(&item).is_err());
    }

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
        let other = root.join("Disc two.wav");
        fs::write(&other, bytes).unwrap();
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
        let uri = tauri::Url::from_file_path(&audio).unwrap();
        let xspf = outside.join("List.xspf");
        fs::write(
            &xspf,
            r#"<playlist><trackList>
          <track><location>../music/Caf%C3%A9.wav</location></track>
          <track><location>https://example.invalid/music/Caf%C3%A9.wav</location></track>
          <track><location>file://server/share/Caf%C3%A9.wav</location></track>
          <track><location>../exports/Caf%C3%A9.wav</location></track>
        </trackList></playlist>"#,
        )
        .unwrap();
        let lists = load(&lib, &xspf).unwrap();
        assert_eq!(lists[0].items.len(), 1);
        assert_eq!(lists[0].items[0].path, "Café.wav");
        assert_eq!(lists[0].skipped, 3);
        assert!(lists[0]
            .unavailable
            .iter()
            .all(|s| !s.contains("example.invalid")));
        assert!(lists[0].unavailable.iter().any(|s| s.contains("Caf")));
        let xml = outside.join("Library.xml");
        fs::write(&xml,format!(r#"<?xml version="1.0"?><plist version="1.0"><dict>
        <key>Tracks</key><dict><key>1</key><dict><key>Location</key><string>{uri}</string></dict></dict>
        <key>Playlists</key><array><dict><key>Name</key><string>Sample</string>
        <key>Playlist Items</key><array>
        <dict><key>Track ID</key><integer>1</integer></dict>
        <dict><key>Track ID</key><integer>2</integer></dict>
        <dict><key>Track ID</key><integer>1</integer></dict>
        </array></dict></array></dict></plist>"#)).unwrap();
        let preview = load(&lib, &xml).unwrap();
        assert_eq!(preview.len(), 2);
        assert_eq!(preview[1].items.len(), 2);
        assert_eq!(preview[1].skipped, 1);
        assert_eq!(preview[1].unavailable, ["#2"]);
        assert_eq!(preview[1].name, "Sample");
        let edited = fs::read_to_string(&xml)
            .unwrap()
            .replace("<key>1</key>", "<key>2</key><dict/><key>1</key>");
        fs::write(&xml, &edited).unwrap();
        let incomplete = load(&lib, &xml).unwrap();
        assert_eq!(incomplete[0].skipped, 1);
        assert_eq!(incomplete[1].skipped, 1);
        assert_eq!(incomplete[1].items, preview[1].items);
        fs::write(&xml, edited.replace("<key>2</key>", "<key>01</key>")).unwrap();
        assert!(load(&lib, &xml).is_err());
        assert!(load_playlists(&root).unwrap().playlists.is_empty());
        let paths = preview[1]
            .items
            .iter()
            .map(|i| i.path.clone())
            .collect::<Vec<_>>();
        use std::sync::atomic::AtomicBool;
        let stopped = AtomicBool::new(false);
        let copy = |parent: &Path| {
            transfers::copy_tracks(&lib, parent, &paths, "../Test", &stopped, |_| Ok(()))
        };
        assert!(copy(&root).is_err());
        let folder = copy(&outside).unwrap();
        let contents = fs::read_to_string(folder.join("Playlist.m3u8")).unwrap();
        let lines = contents.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], lines[2]);
        assert_eq!(fs::read(folder.join(lines[1])).unwrap(), bytes);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        let output_entries = || {
            fs::read_dir(&outside)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let before_cancel = output_entries();
        stopped.store(true, std::sync::atomic::Ordering::Release);
        assert!(copy(&outside).is_err());
        assert_eq!(output_entries(), before_cancel);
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
        assert_eq!(items[0].cue_end_ms, Some(200));
        assert_eq!(items[1].cue_end_ms, None);
        assert_eq!(items[1].cue_ms, Some(200));
        assert_eq!(items[1].hint.title.as_deref(), Some("Part 2"));
        fs::write(
            &cue,
            r#"FILE "Café.wav" WAVE
  TRACK 01 AUDIO
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Across files"
    INDEX 00 00:00:15
FILE "Disc two.wav" WAVE
    INDEX 01 00:00:00
  TRACK 03 AUDIO
    INDEX 01 00:00:15
"#,
        )
        .unwrap();
        let (Playlist::Static { items, .. }, 0) = import(&lib, &cue).unwrap() else {
            panic!("multi-file CUE should import all chapters")
        };
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].path, "Café.wav");
        assert_eq!(items[0].cue_end_ms, None);
        assert_eq!(items[1].path, "Disc two.wav");
        assert_eq!(items[1].hint.title.as_deref(), Some("Across files"));
        assert_eq!((items[1].cue_ms, items[1].cue_end_ms), (Some(0), Some(200)));
        assert_eq!((items[2].cue_ms, items[2].cue_end_ms), (Some(200), None));
        assert_eq!(fs::read(other).unwrap(), bytes);
        assert_eq!(fs::read(audio).unwrap(), bytes);
    }

    #[test]
    #[cfg(windows)]
    fn windows_playlist_preserves_track_case_with_different_root_spelling() {
        let root = Path::new(r"\\?\C:\Data\Music");
        let base = Path::new(r"C:\data\playlists");
        assert_eq!(
            relative(root, base, "../Music/Café.wav").as_deref(),
            Some("Café.wav")
        );
        assert_eq!(relative(root, base, "../Music2/Café.wav"), None);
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
