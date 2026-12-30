use crate::{
    app_state::ActiveLibrary,
    domain::desktop::{FileRegistration, OpenFilesReview, MAX_OPEN_TRACKS},
    index::db::IndexDatabase,
    library::scanner::is_supported_audio_path,
    portable::paths::normalize_relative_path,
};
use std::path::{Path, PathBuf};
use tauri::AppHandle;
#[cfg(target_os = "linux")]
use tauri::Manager;

#[cfg(windows)]
pub fn reveal(path: &Path) -> Result<(), String> {
    let text = path.to_str().ok_or("Invalid track location")?;
    let display = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(text).to_string()
    };
    let explorer = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").ok_or("Windows folder unavailable")?,
    )
    .join("explorer.exe");
    std::process::Command::new(explorer)
        .arg("/select,")
        .arg(display)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
pub fn reveal(path: &Path) -> Result<(), String> {
    let uri = tauri::Url::from_file_path(path).map_err(|_| "Invalid track location")?;
    if let Ok(bus) = dbus::blocking::Connection::new_session() {
        let proxy = bus.with_proxy(
            "org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            std::time::Duration::from_secs(2),
        );
        let result: Result<(), _> = proxy.method_call(
            "org.freedesktop.FileManager1",
            "ShowItems",
            (vec![uri.as_str()], ""),
        );
        if result.is_ok() {
            return Ok(());
        }
    }
    std::process::Command::new("xdg-open")
        .arg(path.parent().ok_or("Track folder unavailable")?)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn launch_paths(args: impl IntoIterator<Item = String>, cwd: &Path) -> Vec<PathBuf> {
    args.into_iter()
        .filter(|s| !s.starts_with('-'))
        .filter_map(|s| {
            if s.get(..5).is_some_and(|v| v.eq_ignore_ascii_case("file:")) {
                let url = tauri::Url::parse(&s).ok()?;
                if url.host_str().is_some() || url.fragment().is_some() || url.query().is_some() {
                    return None;
                }
                url.to_file_path().ok()
            } else if s.contains("://") || s.starts_with("//") || s.starts_with(r"\\") {
                None
            } else {
                Some(PathBuf::from(s))
            }
        })
        .map(|p| if p.is_absolute() { p } else { cwd.join(p) })
        .filter(|p| is_supported_audio_path(p) || p.is_dir())
        .take(MAX_OPEN_TRACKS + 1)
        .collect()
}
pub fn review(
    library: Option<ActiveLibrary>,
    paths: Vec<PathBuf>,
) -> Result<OpenFilesReview, String> {
    let mut result = OpenFilesReview::default();
    if paths.len() > MAX_OPEN_TRACKS {
        result.limit_exceeded = true;
        return Ok(result);
    }
    let Some(library) = library.filter(|lib| lib.check_drive().is_ok()) else {
        result.unavailable = paths.iter().map(|path| display_path(path)).collect();
        return Ok(result);
    };
    let root = library.root.canonicalize().map_err(|e| e.to_string())?;
    // Finish filesystem access before starting a read snapshot.
    let selection: Vec<_> = paths
        .iter()
        .map(|path| {
            let resolved = path.canonicalize().ok()?;
            let rel = resolved.strip_prefix(&root).ok()?;
            let folder = resolved.is_dir();
            if !folder && (!is_supported_audio_path(&resolved) || !resolved.is_file()) {
                return None;
            }
            let key = if rel.as_os_str().is_empty() && folder {
                String::new()
            } else {
                normalize_relative_path(rel.to_str()?).ok()?
            };
            Some((key, folder))
        })
        .collect();

    let mut db = library.database.connect()?;
    let tx = db.transaction().map_err(|e| e.to_string())?;
    for (path, entry) in paths.iter().zip(selection) {
        if let Some((key, folder)) = entry {
            let remaining = MAX_OPEN_TRACKS - result.tracks.len();
            let tracks = IndexDatabase::open_path_on(&tx, &key, folder, remaining)?;
            if tracks.len() > remaining {
                // Don't offer to replace the queue with a partial selection.
                result.limit_exceeded = true;
                result.tracks.clear();
                break;
            }
            if !tracks.is_empty() {
                result.tracks.extend(tracks);
                continue;
            }
        }
        result.unavailable.push(display_path(path));
    }
    Ok(result)
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().chars().take(4096).collect()
}

pub fn registration(app: &AppHandle, change: Option<bool>) -> Result<FileRegistration, String> {
    #[cfg(target_os = "linux")]
    {
        if crate::local_settings::PACKAGE_MANAGED {
            return Ok(FileRegistration {
                supported: false,
                registered: false,
            });
        }
        linux_registration(app, change)
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Windows registration belongs to the installed executable, never a dev build.
        let _ = (app, change);
        Ok(FileRegistration {
            supported: false,
            registered: false,
        })
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn remove_managed_open_with(app: &AppHandle, exe: &Path) -> Result<(), String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let file = data.join("applications/basis-open.desktop");
    let target = format!(
        "Exec={} --open %F",
        crate::commands::app::quote_desktop_exec(exe)
    );
    if !file.is_symlink()
        && std::fs::read_to_string(file).is_ok_and(|s| {
            s.lines().any(|l| l == target) && s.lines().any(|l| l == "X-Basis-OpenWith=true")
        })
    {
        linux_registration(app, Some(false))?;
    }
    Ok(())
}
#[cfg(target_os = "linux")]
fn linux_registration(app: &AppHandle, change: Option<bool>) -> Result<FileRegistration, String> {
    use crate::commands::app::{atomic_write, quote_desktop_exec};
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let entry = data.join("applications/basis-open.desktop");
    let owned = !entry.is_symlink()
        && std::fs::read_to_string(&entry)
            .is_ok_and(|s| s.lines().any(|l| l == "X-Basis-OpenWith=true"));
    if let Some(enabled) = change {
        if entry.is_symlink()
            || data
                .join("icons/hicolor/256x256/apps/basis-open.png")
                .is_symlink()
        {
            return Err("Choose a regular desktop entry and icon".into());
        }
        if enabled {
            if (entry.exists()
                || data
                    .join("icons/hicolor/256x256/apps/basis-open.png")
                    .exists())
                && !owned
            {
                return Err("An unrelated basis-open.desktop already exists".into());
            }
            let exe = if std::env::var_os("APPIMAGE").is_some() {
                let managed = home.join(".local/bin/Basis.AppImage");
                if !managed.is_file() {
                    return Err(
                        "Install Linux desktop integration first to use a stable AppImage path"
                            .into(),
                    );
                }
                managed
            } else {
                std::env::current_exe().map_err(|e| e.to_string())?
            };
            let icon = data.join("icons/hicolor/256x256/apps/basis-open.png");
            atomic_write(&icon, include_bytes!("../../icons/128x128@2x.png"))?;
            let text=format!("[Desktop Entry]\nType=Application\nName=Basis\nExec={} --open %F\nIcon=basis-open\nTerminal=false\nNoDisplay=true\nMimeType=audio/mpeg;audio/flac;audio/mp4;audio/aac;audio/ogg;audio/opus;audio/x-wav;audio/x-aiff;audio/x-wavpack;audio/x-ape;\nX-Basis-OpenWith=true\n",quote_desktop_exec(&exe));
            atomic_write(&entry, text.as_bytes())?;
        } else if owned {
            std::fs::remove_file(&entry).map_err(|e| e.to_string())?;
            let icon = data.join("icons/hicolor/256x256/apps/basis-open.png");
            if icon.is_file() {
                std::fs::remove_file(icon).map_err(|e| e.to_string())?;
            }
        }
        // A missing optional desktop cache utility must not invalidate registration.
        let _ = std::process::Command::new("update-desktop-database")
            .arg(data.join("applications"))
            .output();
    }
    Ok(FileRegistration {
        supported: true,
        registered: change.unwrap_or(owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_selection_respects_order_library_and_expansion_limit() {
        use crate::library::{scanner::scan_library, service::open_library};
        use std::fs;
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("music");
        let folder = root.join("a%_");
        let sibling = root.join("a%_other");
        let outside = d.path().join("outside.wav");
        let song = folder.join("b.wav");
        fs::create_dir_all(folder.join("disc")).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        for path in [
            song.clone(),
            folder.join("disc/a.wav"),
            sibling.join("c.wav"),
            outside.clone(),
        ] {
            fs::write(
                path,
                include_bytes!("../../../fixtures/library-a/Café/four.wav"),
            )
            .unwrap();
        }
        let lib = open_library(
            root.clone(),
            &d.path().join("data"),
            &d.path().join("cache"),
        )
        .unwrap();
        scan_library(
            &lib.root,
            lib.summary.library_id,
            &lib.database,
            &lib.artwork_cache_dir,
            |_| {},
        )
        .unwrap();
        let check = |paths| review(Some(lib.clone()), paths).unwrap();
        let mixed = check(vec![
            song.clone(),
            folder.clone(),
            outside.clone(),
            song.clone(),
        ]);
        assert_eq!(
            mixed
                .tracks
                .iter()
                .map(|t| t.rel_path.as_str())
                .collect::<Vec<_>>(),
            ["a%_/b.wav", "a%_/b.wav", "a%_/disc/a.wav", "a%_/b.wav"]
        );
        assert_eq!(mixed.unavailable, [display_path(&outside)]);
        assert_eq!(check(vec![root]).tracks.len(), 3);
        assert_eq!(
            check(vec![song.clone(); MAX_OPEN_TRACKS]).tracks.len(),
            MAX_OPEN_TRACKS
        );
        let mut many = vec![song.clone(); MAX_OPEN_TRACKS - 1];
        many.push(folder);
        for paths in [many, vec![song; MAX_OPEN_TRACKS + 1]] {
            let result = check(paths);
            assert!(result.limit_exceeded);
            assert!(result.tracks.is_empty());
        }
    }
    #[test]
    fn launch_arguments_are_bounded_and_filtered() {
        let args = vec![
            "--open".into(),
            "song.flac".into(),
            "https://invalid/test.txt".into(),
            "https://invalid/test.flac".into(),
            "file://untrusted/remote.flac".into(),
            "bad.exe".into(),
        ];
        assert_eq!(
            launch_paths(args, Path::new("root")),
            vec![Path::new("root").join("song.flac")]
        );
    }
    #[test]
    fn outside_or_unindexed_files_never_materialize_queue_items() {
        let result = review(None, vec![PathBuf::from("missing.flac")]).unwrap();
        assert!(result.tracks.is_empty());
        assert_eq!(result.unavailable.len(), 1);
    }
}
