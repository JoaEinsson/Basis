use super::*;
use plist::Value;
use quick_xml::{events::Event, Reader};
use std::collections::{BTreeMap, HashMap};
const INVALID: &str = "Invalid playlist or library file";

pub(in crate::commands::playlists) struct Selection {
    pub name: String,
    pub items: Vec<StaticPlaylistItem>,
    pub skipped: u32,
    pub unavailable: Vec<String>,
}

// Display names only. Never surface credentials, query strings or remote hosts.
pub(super) fn record_missing(out: &mut Vec<String>, raw: &str) {
    if out.len() >= 6 {
        return;
    }
    let raw = raw.trim();
    let path = if raw.contains("://") {
        let Ok(url) = tauri::Url::parse(raw) else {
            return;
        };
        if url.scheme() == "file" && url.host_str().is_none() {
            url.to_file_path()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            url.path_segments()
                .and_then(|mut parts| parts.next_back())
                .unwrap_or_default()
                .to_owned()
        }
    } else {
        raw.to_owned()
    };
    let mut label: Vec<_> = path
        .chars()
        .rev()
        .filter(|c| !c.is_control())
        .take(256)
        .collect();
    label.reverse();
    if !label.is_empty() {
        out.push(label.into_iter().collect());
    }
}
fn plain(path: String) -> Entry {
    Entry {
        path,
        cue: None,
        title: None,
    }
}

fn pls(text: &str) -> Result<Vec<Entry>, String> {
    let mut files = BTreeMap::new();
    for line in text.lines() {
        let Some((key, path)) = line.trim().split_once('=') else {
            continue;
        };
        let Some(id) = key
            .to_ascii_lowercase()
            .strip_prefix("file")
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if id == 0 || files.insert(id, plain(path.trim().to_string())).is_some() {
            return Err(INVALID.into());
        }
        if files.len() > MAX_PLAYLIST_ITEMS {
            return Err(LARGE.into());
        }
    }
    Ok(files.into_values().collect())
}

// Bound nesting and element count before handing the dictionary to plist.
// No DTD resolution, custom entities, URLs or network access.
fn xml(text: &str, apple: bool) -> Result<Vec<Entry>, String> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().expand_empty_elements = true;
    let mut entries = Vec::new();
    let mut stack = Vec::new();
    let mut location = String::new();
    let mut count = 0;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(tag) => {
                count += 1;
                if stack.len() >= 32 || count > 500_000 {
                    return Err(LARGE.into());
                }
                stack.push(
                    String::from_utf8(tag.local_name().as_ref().to_vec()).map_err(|_| INVALID)?,
                );
            }
            Event::End(_) => {
                if !apple && stack == ["playlist", "trackList", "track", "location"] {
                    entries.push(plain(location.trim().to_owned()));
                    if entries.len() > MAX_PLAYLIST_ITEMS {
                        return Err(LARGE.into());
                    }
                }
                location.clear();
                stack.pop().ok_or(INVALID)?;
            }
            Event::DocType(d) if d.contains(&b'[') => return Err(INVALID.into()),
            Event::Eof => break,
            e if !apple && stack.last().is_some_and(|tag| tag == "location") => match e {
                Event::Text(t) => location.push_str(&t.decode().map_err(|_| INVALID)?),
                Event::CData(t) => location.push_str(&t.decode().map_err(|_| INVALID)?),
                Event::GeneralRef(r) => {
                    let entity = format!("&{};", r.decode().map_err(|_| INVALID)?);
                    location.push_str(&quick_xml::escape::unescape(&entity).map_err(|_| INVALID)?);
                }
                _ => (),
            },
            _ => (),
        }
    }
    if !stack.is_empty() {
        return Err(INVALID.into());
    }
    Ok(entries)
}

fn apple_library(
    library: &ActiveLibrary,
    path: &Path,
    text: &str,
    name: String,
) -> Result<Vec<Selection>, String> {
    xml(text, true)?;
    let input = Value::from_reader_xml(text.as_bytes()).map_err(|_| INVALID)?;
    let dict = input.as_dictionary().ok_or(INVALID)?;
    let tracks = dict
        .get("Tracks")
        .and_then(Value::as_dictionary)
        .ok_or(INVALID)?;
    if tracks.len() > MAX_PLAYLIST_ITEMS {
        return Err(LARGE.into());
    }
    let base = path.parent().ok_or(INVALID)?;
    let mut ids = HashMap::new();
    let mut keys = Vec::with_capacity(tracks.len());
    for id in tracks.keys() {
        let key = id.parse::<u64>().map_err(|_| INVALID)?;
        if ids.insert(key, None).is_some() {
            return Err(INVALID.into());
        }
        keys.push(key);
    }
    let paths = tracks.values().map(|t| {
        t.as_dictionary()
            .and_then(|d| d.get("Location"))
            .and_then(Value::as_string)
            .and_then(|raw| relative(&library.root, base, raw))
    });
    let mut budget = PreviewBudget::new();
    let mut all = Vec::new();
    library.database.playlist_hints(paths, |i, item| {
        budget.charge(&item)?;
        ids.insert(keys[i], Some(all.len()));
        all.push(item);
        Ok(())
    })?;
    let locations: HashMap<_, _> = keys
        .iter()
        .copied()
        .zip(tracks.values().map(|t| {
            t.as_dictionary()
                .and_then(|d| d.get("Location"))
                .and_then(Value::as_string)
        }))
        .collect();
    let mut unavailable = Vec::new();
    let describe = |key: u64, out: &mut Vec<String>| {
        if out.len() >= 6 {
            return;
        }
        if let Some(Some(raw)) = locations.get(&key) {
            record_missing(out, raw);
        } else {
            out.push(format!("#{key}"));
        }
    };
    for key in keys.into_iter().filter(|key| ids[key].is_none()).take(6) {
        describe(key, &mut unavailable);
    }
    let mut result = vec![Selection {
        unavailable,
        name,
        skipped: (tracks.len() - all.len()) as u32,
        items: all,
    }];
    for p in dict
        .get("Playlists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary)
    {
        if p.get("Master").and_then(Value::as_boolean) == Some(true) {
            continue;
        }
        let Some(title) = p.get("Name").and_then(Value::as_string).filter(|s| {
            !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)
        }) else {
            continue;
        };
        let Some(list) = p.get("Playlist Items").and_then(Value::as_array) else {
            continue;
        };
        if result.len() >= 256 || list.len() > MAX_PLAYLIST_ITEMS {
            return Err(LARGE.into());
        }
        let mut items = Vec::new();
        let mut unavailable = Vec::new();
        for index in list.iter().filter_map(|entry| {
            let key = entry
                .as_dictionary()?
                .get("Track ID")?
                .as_unsigned_integer()?;
            let index = ids.get(&key).copied().flatten();
            if index.is_none() {
                describe(key, &mut unavailable);
            }
            index
        }) {
            let item = &result[0].items[index];
            budget.charge(item)?;
            items.push(item.clone());
        }
        result.push(Selection {
            unavailable,
            name: title.into(),
            skipped: (list.len() - items.len()) as u32,
            items,
        });
    }
    Ok(result)
}
pub(in crate::commands::playlists) fn load(
    library: &ActiveLibrary,
    path: &Path,
) -> Result<Vec<Selection>, String> {
    let text = crate::lyrics::notes::read_limited(path, LIMIT)
        .map_err(|_| "Choose a UTF-8 playlist up to 16 MiB")?;
    let text = text.trim_start_matches('\u{feff}');
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported")
        .to_string();
    let mut uri_base = None;
    let entries = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "xml" => return apple_library(library, path, text, name),
        "pls" => pls(text)?,
        "xspf" => {
            uri_base = Some(tauri::Url::from_file_path(drive_path(path)).map_err(|_| INVALID)?);
            xml(text, false)?
        }
        "cue" => parse(text, true)?,
        "m3u" | "m3u8" => parse(text, false)?,
        _ => return Err(INVALID.into()),
    };
    let mut unavailable = Vec::new();
    let (items, skipped) = resolve(library, path, entries, uri_base.as_ref(), &mut unavailable)?;
    Ok(vec![Selection {
        unavailable,
        name,
        items,
        skipped,
    }])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_order_and_rejects_unsafe_xml() {
        let rows = pls("[playlist]\nFile2=b\nFile1=a").unwrap();
        assert_eq!(rows[0].path, "a");
        assert!(pls("File1=a\nFile1=b").is_err());
        let entries=xml("<playlist><trackList><track><location>a&amp;b</location></track></trackList></playlist>",false).unwrap();
        assert_eq!(entries[0].path, "a&b");
        assert!(xml("<!DOCTYPE xml [<!ENTITY x 'a'>]><plist/>", true).is_err());
        assert!(xml(&"<dict>".repeat(40), true).is_err());
    }
}
