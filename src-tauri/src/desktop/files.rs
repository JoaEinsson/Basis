use crate::{
    app_state::ActiveLibrary,
    domain::desktop::{FileRegistration, OpenFilesReview},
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
        .map(PathBuf::from)
        .map(|p| if p.is_absolute() { p } else { cwd.join(p) })
        .filter(|p| is_supported_audio_path(p))
        .take(200)
        .collect()
}
pub fn review(
    library: Option<ActiveLibrary>,
    paths: Vec<PathBuf>,
) -> Result<OpenFilesReview, String> {
    let mut result = OpenFilesReview {
        tracks: vec![],
        unavailable: vec![],
    };
    for path in paths.into_iter().take(200) {
        if path.is_dir() {
            let mut matches = Vec::new();
            if let Some(library) = &library {
                if let (Ok(root), Ok(folder)) = (library.root.canonicalize(), path.canonicalize()) {
                    if let Ok(rel) = folder.strip_prefix(root) {
                        let prefix = if rel.as_os_str().is_empty() {
                            String::new()
                        } else {
                            format!(
                                "{}/",
                                normalize_relative_path(rel.to_str().ok_or("Invalid path")?)?
                            )
                        };
                        matches = library.database.folder_tracks(&prefix)?;
                    }
                }
            }
            if matches.is_empty() || matches.len() + result.tracks.len() > 200 {
                result.unavailable.push(if matches.is_empty() {
                    path.to_string_lossy().into_owned()
                } else {
                    "Select a smaller folder (200 tracks maximum)".into()
                });
            } else {
                result.tracks.extend(matches)
            }
            continue;
        }
        let resolved = (|| {
            if !is_supported_audio_path(&path) {
                return None;
            }
            let library = library.as_ref()?;
            let root = library.root.canonicalize().ok()?;
            let path = path.canonicalize().ok()?;
            let relative = path.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
            let relative = normalize_relative_path(&relative).ok()?;
            library
                .database
                .tracks_by_paths(&[relative])
                .ok()?
                .into_iter()
                .next()
                .flatten()
        })();
        if let Some(track) = resolved.filter(|_| result.tracks.len() < 200) {
            result.tracks.push(track);
        } else {
            result
                .unavailable
                .push(path.to_string_lossy().chars().take(4096).collect());
        }
    }
    Ok(result)
}

#[cfg(target_os = "windows")]
const EXTENSIONS: &[&str] = &["mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav"];

pub fn registration(_app: &AppHandle, change: Option<bool>) -> Result<FileRegistration, String> {
    #[cfg(target_os = "windows")]
    {
        windows_registration(change)
    }
    #[cfg(target_os = "linux")]
    {
        linux_registration(_app, change)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (_app, change);
        Ok(FileRegistration {
            supported: false,
            registered: false,
        })
    }
}

#[cfg(target_os = "windows")]
fn windows_registration(change: Option<bool>) -> Result<FileRegistration, String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let base = "Software\\Classes\\Basis.Audio";
    let owned = root
        .open_subkey(base)
        .ok()
        .and_then(|k| k.get_value::<String, _>("BasisManaged").ok())
        .is_some_and(|v| v == "io.github.joaeinsson.basis");
    if let Some(enabled) = change {
        if enabled {
            if root.open_subkey(base).is_ok() && !owned {
                return Err("An unrelated Basis.Audio registration already exists".into());
            }
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let (key, _) = root.create_subkey(base).map_err(|e| e.to_string())?;
            key.set_value("", &"Basis audio file")
                .map_err(|e| e.to_string())?;
            key.set_value("BasisManaged", &"io.github.joaeinsson.basis")
                .map_err(|e| e.to_string())?;
            key.create_subkey("shell\\open\\command")
                .map_err(|e| e.to_string())?
                .0
                .set_value("", &format!("\"{}\" --open \"%1\"", exe.display()))
                .map_err(|e| e.to_string())?;
            key.create_subkey("DefaultIcon")
                .map_err(|e| e.to_string())?
                .0
                .set_value("", &format!("\"{}\",0", exe.display()))
                .map_err(|e| e.to_string())?;
            for ext in EXTENSIONS {
                let (k, _) = root
                    .create_subkey(format!("Software\\Classes\\.{ext}\\OpenWithProgids"))
                    .map_err(|e| e.to_string())?;
                k.set_raw_value(
                    "Basis.Audio",
                    &winreg::RegValue {
                        bytes: vec![],
                        vtype: winreg::enums::REG_NONE,
                    },
                )
                .map_err(|e| e.to_string())?;
            }
        } else if owned {
            for ext in EXTENSIONS {
                if let Ok(k) = root.open_subkey_with_flags(
                    format!("Software\\Classes\\.{ext}\\OpenWithProgids"),
                    winreg::enums::KEY_WRITE,
                ) {
                    let _ = k.delete_value("Basis.Audio");
                }
            }
            root.delete_subkey_all(base).map_err(|e| e.to_string())?;
        }
    }
    Ok(FileRegistration {
        supported: true,
        registered: change.unwrap_or(owned),
    })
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
            let text=format!("[Desktop Entry]\nType=Application\nName=Basis\nExec={} --open %F\nIcon=basis-open\nTerminal=false\nNoDisplay=true\nMimeType=audio/mpeg;audio/flac;audio/mp4;audio/aac;audio/ogg;audio/opus;audio/x-wav;\nX-Basis-OpenWith=true\n",quote_desktop_exec(&exe));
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
    fn launch_arguments_are_bounded_and_filtered() {
        let args = vec![
            "--open".into(),
            "song.flac".into(),
            "https://invalid/test.txt".into(),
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
