use super::{
    events,
    fields::RuleFields,
    manifest::{check_directory, existing_manifest, MUSICLIB_DIRECTORY},
    overrides, playlists, views,
    workspace::{read_json, write_atomic_json, Workspace},
};
use crate::{app_state::ActiveLibrary, lyrics, theme_engine};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{RwLock, RwLockReadGuard},
};
use uuid::Uuid;

pub(crate) const RECOVERY: &str = ".basis-recovery";
const INDEX: &str = "backup.json";
const LIMIT: &str = "The library data exceeds the backup limit.";
const BAD_COPY: &str = "The backup is incomplete or damaged.";
const INVALID: &str = "Check the library for damaged data before backing up.";
const FOREIGN: &str = "This backup belongs to another library.";
const BUSY: &str = "The library changed. Try again.";
const UNSAFE: &str = "Unsupported file or link in library data.";
const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
const MAX_ISSUES: usize = 24;

// Ordinary writes share the lock. Only the final directory exchange needs
// exclusive access. In particular, no audio thread waits for a full backup.
static EXCHANGE: RwLock<()> = RwLock::new(());
pub(crate) fn writer() -> Result<RwLockReadGuard<'static, ()>, String> {
    EXCHANGE.read().map_err(|_| BUSY.into())
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    version: u32,
    library: Uuid,
    files: u32,
    digest: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityReport {
    files: u32,
    scan_failures: u32,
    issues: Vec<String>,
}

type Inventory = BTreeMap<String, (u64, std::time::SystemTime)>;

fn io_error(e: std::io::Error) -> String {
    e.to_string()
}

pub(super) fn safe_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.contains([':', '\\', '/', '<', '>', '"', '|', '?', '*'])
        && !name.chars().any(char::is_control)
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !(base.chars().count() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.ends_with([
                '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
            ]))
}

fn supported(relative: &str) -> bool {
    if matches!(
        relative,
        "workspace.json"
            | "manifest.json"
            | "overrides/tracks/catalog.json"
            | "overrides/tracks/history.json"
            | "relinks.json"
            | "fields.json"
            | "credits.json"
    ) {
        return true;
    }
    let Some((dir, file)) = relative.rsplit_once('/') else {
        return false;
    };
    match dir {
        "themes" => file.ends_with(".json") || file.ends_with(".json.bak"),
        "views" | "playlists" => file.ends_with(".json"),
        "events" => file.ends_with(".jsonl"),
        "overrides/artwork" => file.ends_with(".webp"),
        "overrides/artists" => file.ends_with(".json"),
        _ if relative.starts_with("lyrics/") => {
            file.ends_with(".lrc")
                || lyrics::notes::is_note(relative)
                || (relative.starts_with("lyrics/preferences/") && file.ends_with(".json"))
        }
        _ => false,
    }
}

fn inventory(root: &Path, current: bool) -> Result<Inventory, String> {
    let base = root.join(MUSICLIB_DIRECTORY);
    let mut pending = vec![String::new()];
    let mut files = Inventory::new();
    let mut bytes = 0;
    let mut count = 0;
    while let Some(prefix) = pending.pop() {
        let dir = base.join(&prefix);
        check_directory(&dir)?;
        for item in fs::read_dir(&dir).map_err(io_error)? {
            count += 1;
            if count > MAX_ENTRIES {
                return Err(LIMIT.into());
            }
            let item = item.map_err(io_error)?;
            let name = item.file_name().into_string().map_err(|_| UNSAFE)?;
            if !safe_name(&name) {
                return Err(UNSAFE.into());
            }
            let relative = format!("{prefix}{name}");
            if relative.len() > 4096 || relative.matches('/').count() > 48 {
                return Err(LIMIT.into());
            }
            let meta = fs::symlink_metadata(item.path()).map_err(io_error)?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return Err(UNSAFE.into());
            }
            if meta.is_dir() {
                pending.push(format!("{relative}/"));
            } else if meta.is_file()
                && (supported(&relative)
                    || current && name.starts_with(".basis-") && name.ends_with(".tmp"))
            {
                if meta.len() > MAX_FILE || bytes + meta.len() > MAX_BYTES {
                    return Err(LIMIT.into());
                }
                bytes += meta.len();
                files.insert(relative, (meta.len(), meta.modified().map_err(io_error)?));
            } else {
                return Err(format!("{UNSAFE} {relative}"));
            }
        }
    }
    Ok(files)
}

// Paths come exclusively from a checked directory walk. The external index
// contains no paths to extract. Length prefixes make the digest unambiguous.
fn snapshot(
    root: &Path,
    library: Uuid,
    files: &Inventory,
    destination: Option<&Path>,
) -> Result<Snapshot, String> {
    let mut digest = blake3::Hasher::new();
    let mut buffer = vec![0; 64 * 1024];
    for (relative, (len, _)) in files {
        let source = root.join(MUSICLIB_DIRECTORY).join(relative);
        if !fs::symlink_metadata(&source).map_err(io_error)?.is_file() {
            return Err(UNSAFE.into());
        }
        let mut file = File::open(&source).map_err(io_error)?.take(len + 1);
        let mut output = if let Some(dest) = destination {
            let path = dest.join(MUSICLIB_DIRECTORY).join(relative);
            fs::create_dir_all(path.parent().ok_or(UNSAFE)?).map_err(io_error)?;
            Some(File::create_new(&path).map_err(io_error)?)
        } else {
            None
        };
        digest.update(&(relative.len() as u64).to_le_bytes());
        digest.update(relative.as_bytes());
        digest.update(&len.to_le_bytes());
        let mut read = 0;
        loop {
            let n = file.read(&mut buffer).map_err(io_error)?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
            if let Some(target) = output.as_mut() {
                target.write_all(&buffer[..n]).map_err(io_error)?;
            }
            read += n as u64;
        }
        if read != *len {
            return Err(BUSY.into());
        }
        if let Some(target) = output {
            target.sync_all().map_err(io_error)?;
        }
    }
    Ok(Snapshot {
        version: 1,
        library,
        files: files.len() as u32,
        digest: digest.finalize().to_hex().to_string(),
    })
}

fn validate_file(
    root: &Path,
    relative: &str,
    files: &Inventory,
    rules: &RuleFields<'_>,
) -> Result<Option<String>, String> {
    let path = root.join(MUSICLIB_DIRECTORY).join(relative);
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(UNSAFE)?;
    match relative {
        "manifest.json" => (),
        "credits.json" => {
            super::credits::Credits::load(root)?;
        }
        "fields.json" => {
            rules.definitions()?;
        }
        "relinks.json" => {
            super::relink::Links::load(root)?;
        }
        "workspace.json" => read_json::<Workspace>(&path, relative, 512 * 1024)?.validate()?,
        "overrides/tracks/history.json" => overrides::check_history(root)?,
        "overrides/tracks/catalog.json" => {
            for key in overrides::Catalog::load(root)?.cover_references() {
                if !files.contains_key(&format!("overrides/artwork/{key}.webp")) {
                    return Err("Missing artwork".into());
                }
            }
        }
        _ if relative.starts_with("overrides/artists/") => {
            for digest in super::profile::references(root, name)? {
                if !files.contains_key(&format!("overrides/artwork/{digest}.webp")) {
                    return Err("Missing artwork".into());
                }
            }
        }
        _ if relative.starts_with("overrides/artwork/") => {
            let bytes = overrides::cover_bytes(root, name.strip_suffix(".webp").ok_or(UNSAFE)?)?;
            crate::library::artwork::decode_sanitized(&bytes)?;
        }
        _ if relative.starts_with("views/") => {
            rules.view(&views::read_view(&path)?)?;
        }
        _ if relative.starts_with("playlists/") => {
            rules.playlist(&playlists::read_playlist(&path, relative)?)?;
        }
        _ if relative.starts_with("themes/") && name.ends_with(".json") => {
            theme_engine::service::read_custom_theme(&path)?;
        }
        _ if relative.starts_with("themes/") && name.ends_with(".json.bak") => {
            let _: serde_json::Value = read_json(&path, relative, 512 * 1024)?;
        }
        _ if relative.starts_with("events/") => (),
        _ if lyrics::notes::is_note(relative) => {
            return lyrics::notes::validate_saved(&path).map(Some);
        }
        _ if relative.starts_with("lyrics/") => {
            lyrics::service::validate_saved(&path, relative)?;
            return Ok(preference_track(relative).map(str::to_owned));
        }
        _ => return Err(UNSAFE.into()),
    }
    Ok(None)
}

fn preference_track(relative: &str) -> Option<&str> {
    relative
        .strip_prefix("lyrics/preferences/")?
        .strip_suffix(".json")
}

pub(super) fn lyric_references(
    root: &Path,
    mut visit: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    for relative in inventory(root, true)?.keys() {
        if !relative.ends_with(".json") {
            continue;
        }
        if let Some(path) = preference_track(relative) {
            visit(path)?;
        } else if lyrics::notes::is_note(relative) {
            let file = root.join(MUSICLIB_DIRECTORY).join(relative);
            if let Ok(path) = lyrics::notes::validate_saved(&file) {
                visit(&path)?;
            }
        }
    }
    Ok(())
}

fn inspect(root: &Path, id: Uuid, files: &Inventory) -> Result<Vec<String>, String> {
    inspect_with(root, id, files, |_| Ok(()))
}

// Check ownership during normal validation, without rereading every lyric file.
fn inspect_with(
    root: &Path,
    id: Uuid,
    files: &Inventory,
    check_lyric: impl Fn(&str) -> Result<(), String>,
) -> Result<Vec<String>, String> {
    existing_manifest(root, Some(id))?;
    let mut issues = Vec::new();
    if !files.contains_key("workspace.json") {
        issues.push("workspace.json".into());
    }
    let rules = RuleFields::new(root);
    for relative in files.keys() {
        match validate_file(root, relative, files, &rules) {
            Ok(Some(track)) => check_lyric(&track)?,
            Ok(None) => (),
            Err(_) => issues.push(relative.clone()),
        }
        if issues.len() >= MAX_ISSUES {
            return Ok(issues);
        }
    }
    match events::visit_events(root, |_, _| Ok(())) {
        Ok((_, warnings)) => {
            for warning in warnings {
                let location = warning
                    .strip_prefix("Skipped .musiclib/")
                    .unwrap_or("events")
                    .split(": ")
                    .next()
                    .unwrap_or("events");
                if issues.len() >= MAX_ISSUES {
                    break;
                }
                issues.push(location.to_owned());
            }
        }
        Err(_) => issues.push("events/".into()),
    }
    Ok(issues)
}

pub fn check(active: &ActiveLibrary) -> Result<IntegrityReport, String> {
    let files = inventory(&active.root, true)?;
    let mut issues = inspect(&active.root, active.summary.library_id, &files)?;
    let connection = active.database.connect()?;
    if connection
        .query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0))
        .as_deref()
        != Ok("ok")
    {
        issues.push("index.sqlite3".into());
    }
    let scan_failures = connection
        .query_row("SELECT COUNT(*) FROM scan_failures", [], |row| {
            row.get::<_, u32>(0)
        })
        .map_err(|e| e.to_string())?;
    if scan_failures > 0 {
        let mut query = connection
            .prepare("SELECT rel_path FROM scan_failures ORDER BY rel_path LIMIT 5")
            .map_err(|e| e.to_string())?;
        for path in query
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
        {
            issues.push(path.map_err(|e| e.to_string())?);
        }
    }
    active.check_drive()?;
    Ok(IntegrityReport {
        files: files.len() as u32,
        issues,
        scan_failures,
    })
}

fn verify(root: &Path, expected: &Snapshot) -> Result<(), String> {
    verify_with(root, expected, |_| Ok(()))
}

fn verify_with(
    root: &Path,
    expected: &Snapshot,
    check_lyric: impl Fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    let files = inventory(root, false)?;
    if snapshot(root, expected.library, &files, None)? != *expected
        || !inspect_with(root, expected.library, &files, check_lyric)?.is_empty()
    {
        return Err(BAD_COPY.into());
    }
    Ok(())
}

fn outside(root: &Path, folder: &Path) -> Result<PathBuf, String> {
    let path = folder.canonicalize().map_err(io_error)?;
    if path.starts_with(root.canonicalize().map_err(io_error)?) {
        return Err("Choose a folder outside the music folder.".into());
    }
    check_directory(&path)?;
    Ok(path)
}

pub fn create(root: &Path, id: Uuid, parent: &Path) -> Result<PathBuf, String> {
    existing_manifest(root, Some(id))?;
    let parent = outside(root, parent)?;
    let temp = tempfile::Builder::new()
        .prefix(".basis-copy-")
        .tempdir_in(&parent)
        .map_err(io_error)?;
    let files = inventory(root, true)?;
    let mut portable = files.clone();
    portable.retain(|name, _| supported(name));
    let index = snapshot(root, id, &portable, Some(temp.path()))?;
    if inventory(root, true)? != files {
        return Err(BUSY.into());
    }
    verify(temp.path(), &index).map_err(|_| INVALID)?;
    write_atomic_json(&temp.path().join(INDEX), &index)?;
    let date = time::OffsetDateTime::now_utc().date();
    let name = format!(
        "Basis-{date}-{}",
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let dest = parent.join(name);
    if dest.try_exists().map_err(io_error)? {
        return Err(BUSY.into());
    }
    fs::rename(temp.path(), &dest).map_err(io_error)?;
    Ok(dest)
}

fn saved_state(root: &Path, id: Uuid) -> Result<PathBuf, String> {
    let folder = root.join(RECOVERY);
    super::manifest::ensure_directory(&folder)?;
    let pending = folder.join("interrupted");
    if pending.try_exists().map_err(io_error)? {
        check_directory(&pending)?;
        // A previous run finished activation but not the final bookkeeping.
        existing_manifest(root, Some(id))?;
        archive(&pending)?;
    }
    fs::create_dir(&pending).map_err(io_error)?;
    Ok(pending)
}

fn archive(pending: &Path) -> Result<PathBuf, String> {
    let path = pending.with_file_name(Uuid::new_v4().to_string());
    fs::rename(pending, &path).map_err(io_error)?;
    Ok(path)
}

// Only roll back when the active directory is absent. A second interruption
// after activation must never undo a completed restore.
pub fn recover(root: &Path, expected: Option<Uuid>) -> Result<(), String> {
    let state = root.join(MUSICLIB_DIRECTORY);
    if state.try_exists().map_err(io_error)? {
        return Ok(());
    }
    let folder = root.join(RECOVERY);
    if !folder.try_exists().map_err(io_error)? {
        return Ok(());
    }
    check_directory(&folder)?;
    let pending = folder.join("interrupted");
    if !pending.try_exists().map_err(io_error)? {
        return Ok(());
    }
    check_directory(&pending)?;
    let id = expected.ok_or("Reopen the original folder from Recent folders.")?;
    existing_manifest(&pending, Some(id))?;
    fs::rename(pending.join(MUSICLIB_DIRECTORY), state).map_err(io_error)?;
    Ok(())
}

pub(crate) fn selected_backup(
    root: &Path,
    id: Uuid,
    source: &Path,
) -> Result<(PathBuf, Snapshot), String> {
    existing_manifest(root, Some(id))?;
    let folder = root.join(RECOVERY);
    let source = source.canonicalize().map_err(io_error)?;
    if source.starts_with(root)
        && !(source.parent() == Some(&folder)
            && source
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| Uuid::parse_str(s).is_ok()))
    {
        return Err(BAD_COPY.into());
    }
    let index: Snapshot = read_json(&source.join(INDEX), INDEX, 4096).map_err(|_| BAD_COPY)?;
    if index.version != 1 {
        return Err("Unsupported backup version.".into());
    }
    if index.library != id {
        return Err(FOREIGN.into());
    }
    Ok((source, index))
}

#[cfg(test)]
fn restore(root: &Path, id: Uuid, source: &Path) -> Result<PathBuf, String> {
    let (source, index) = selected_backup(root, id, source)?;
    restore_selected(root, &source, &index)
}

pub(crate) fn restore_selected(
    root: &Path,
    source: &Path,
    reviewed: &Snapshot,
) -> Result<PathBuf, String> {
    let id = reviewed.library;
    let (source, index) = selected_backup(root, id, source)?;
    if &index != reviewed {
        return Err("The backup changed. Choose it again.".into());
    }
    let folder = root.join(RECOVERY);
    let files = inventory(&source, false)?;
    super::manifest::ensure_directory(&folder)?;
    let stage = tempfile::Builder::new()
        .prefix("incoming-")
        .tempdir_in(&folder)
        .map_err(io_error)?;
    if snapshot(&source, id, &files, Some(stage.path()))? != index {
        return Err(BAD_COPY.into());
    }
    verify(stage.path(), &index).map_err(|_| BAD_COPY)?;
    super::manifest::ensure_subdirectories(stage.path())?;
    let before = inventory(root, true)?;
    // Retain unreadable or torn data verbatim. Only a valid previous snapshot
    // is advertised as directly restorable via the same folder picker.
    let previous = if inspect(root, id, &before)?.is_empty() {
        Some(snapshot(root, id, &before, None)?)
    } else {
        None
    };
    exchange(root, id, stage, before, previous, || Ok(()))
}

// Confirmed multi-file edits use the same rollback boundary as restoration.
// Build and validate the entire next state before taking the exchange lock.
pub(super) fn edit_snapshot(
    root: &Path,
    id: Uuid,
    pairs: &[super::relink::TrackMatch],
    apply: impl FnOnce(&Path) -> Result<(), String>,
    recheck: impl FnOnce() -> Result<(), String>,
) -> Result<PathBuf, String> {
    existing_manifest(root, Some(id))?;
    let before = inventory(root, true)?;
    let mut portable = before.clone();
    portable.retain(|name, _| supported(name));
    if !inspect(root, id, &portable)?.is_empty() {
        return Err("Check library integrity before reconnecting tracks.".into());
    }
    let folder = root.join(RECOVERY);
    super::manifest::ensure_directory(&folder)?;
    let stage = tempfile::Builder::new()
        .prefix("incoming-")
        .tempdir_in(&folder)
        .map_err(io_error)?;
    let previous = snapshot(root, id, &portable, Some(stage.path()))?;
    verify_with(stage.path(), &previous, |path| {
        if pairs.iter().any(|pair| pair.to == path) {
            return Err(super::relink::CONFLICT.into());
        }
        Ok(())
    })?;
    super::manifest::ensure_subdirectories(stage.path())?;
    apply(stage.path())?;
    // Notes are addressed by the recording as well as the path. A wrong
    // recording leaves the source document behind in the staged snapshot.
    let issues = inspect_with(stage.path(), id, &inventory(stage.path(), false)?, |path| {
        if pairs.iter().any(|pair| pair.from == path) {
            return Err("The saved lyrics belong to another recording.".into());
        }
        Ok(())
    })?;
    if !issues.is_empty() {
        return Err(BAD_COPY.into());
    }
    // Keep abandoned atomic writes in the original recovery copy only.
    let healthy = before.len() == portable.len();
    exchange(
        root,
        id,
        stage,
        before,
        healthy.then_some(previous),
        recheck,
    )
}

fn exchange(
    root: &Path,
    id: Uuid,
    stage: tempfile::TempDir,
    before: Inventory,
    previous: Option<Snapshot>,
    recheck: impl FnOnce() -> Result<(), String>,
) -> Result<PathBuf, String> {
    let pending = saved_state(root, id)?;
    if let Some(previous) = previous {
        write_atomic_json(&pending.join(INDEX), &previous)?;
    }
    recheck()?;
    let _exclusive = EXCHANGE.write().map_err(|_| BUSY)?;
    if inventory(root, true)? != before {
        return Err(BUSY.into());
    }
    existing_manifest(root, Some(id))?;
    let state = root.join(MUSICLIB_DIRECTORY);
    let saved = pending.join(MUSICLIB_DIRECTORY);
    fs::rename(&state, &saved).map_err(io_error)?;
    if let Err(error) = fs::rename(stage.path().join(MUSICLIB_DIRECTORY), &state) {
        fs::rename(&saved, &state)
            .map_err(|_| "Reopen the original folder from Recent folders.")?;
        return Err(io_error(error));
    }
    Ok(archive(&pending).unwrap_or(pending))
}

#[cfg(test)]
mod tests;
