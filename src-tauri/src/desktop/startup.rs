use std::io;

#[cfg(windows)]
pub fn registration(_app: &tauri::AppHandle, change: Option<bool>) -> io::Result<bool> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let path = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let name = "io.github.joaeinsson.basis";
    let exe = std::env::current_exe()?;
    let command = format!("\"{}\" --login", exe.display());
    let current = match root
        .open_subkey(path)
        .and_then(|key| key.get_value::<String, _>(name))
    {
        Ok(value) => Some(value),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let owned = current.as_ref() == Some(&command);
    let stale = current.as_deref().is_some_and(stale_windows_command);
    if let Some(enabled) = change {
        if current.is_some() && !owned && !stale {
            return Err(io::Error::other("Another startup entry uses this name."));
        }
        if enabled != owned || stale {
            let (key, _) = root.create_subkey(path)?;
            if enabled {
                key.set_value(name, &command)?
            } else {
                key.delete_value(name)?
            }
        }
        return Ok(enabled);
    }
    Ok(owned)
}

// Only repair the exact command written by Basis, never another startup program.
#[cfg(windows)]
fn stale_windows_command(command: &str) -> bool {
    let Some(raw) = command
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix("\" --login"))
    else {
        return false;
    };
    let path = std::path::Path::new(raw);
    !raw.contains('"')
        && path.is_absolute()
        && path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("basis.exe"))
        && matches!(path.try_exists(), Ok(false))
}

#[cfg(target_os = "linux")]
fn startup_entry() -> io::Result<std::path::PathBuf> {
    use std::path::PathBuf;
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".config"))
                .filter(|p| p.is_absolute())
        })
        .ok_or_else(|| io::Error::other("Could not find the autostart folder."))?;
    Ok(dir.join("autostart/io.github.joaeinsson.basis.desktop"))
}

#[cfg(target_os = "linux")]
pub fn registration(app: &tauri::AppHandle, change: Option<bool>) -> io::Result<bool> {
    let exe = match std::env::var_os("APPIMAGE") {
        Some(p) => crate::commands::app::managed_appimage(app).unwrap_or_else(|| p.into()),
        None => std::env::current_exe()?,
    };
    xdg(&startup_entry()?, &exe, change)
}

#[cfg(target_os = "linux")]
pub fn sync_install(exe: &std::path::Path, install: bool) -> io::Result<()> {
    sync_entry(&startup_entry()?, exe, install)
}

#[cfg(any(target_os = "linux", test))]
fn sync_entry(entry: &std::path::Path, exe: &std::path::Path, install: bool) -> io::Result<()> {
    if xdg(entry, exe, None).unwrap_or(false) {
        let target = format!(
            "Exec={} --login",
            crate::commands::app::quote_desktop_exec(exe)
        );
        let points_here = std::fs::read_to_string(entry)?
            .lines()
            .any(|line| line == target);
        if install != points_here {
            xdg(entry, exe, Some(install))?;
        }
    }
    Ok(())
}

#[cfg(any(target_os = "linux", test))]
fn xdg(entry: &std::path::Path, exe: &std::path::Path, change: Option<bool>) -> io::Result<bool> {
    use std::{fs, io::Write};
    const MARK: &str = "X-Basis-Autostart=true";
    let owned = match fs::symlink_metadata(entry) {
        Ok(m)
            if m.is_file()
                && m.len() < 16384
                && fs::read_to_string(entry)?.lines().any(|l| l == MARK) =>
        {
            true
        }
        Ok(_) => return Err(io::Error::other("Another startup entry uses this name.")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    match change {
        None => Ok(owned),
        Some(false) => {
            if owned {
                fs::remove_file(entry)?
            }
            Ok(false)
        }
        Some(true) => {
            if !exe.is_absolute()
                || !exe.is_file()
                || !exe
                    .to_str()
                    .is_some_and(|s| !s.chars().any(char::is_control))
            {
                return Err(io::Error::other("Invalid startup path."));
            }
            let dir = entry
                .parent()
                .ok_or_else(|| io::Error::other("Invalid startup folder."))?;
            fs::create_dir_all(dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            writeln!(
                tmp,
                "[Desktop Entry]\nType=Application\nName=Basis\nExec={} --login\nTerminal=false\n{MARK}",
                crate::commands::app::quote_desktop_exec(exe)
            )?;
            tmp.as_file().sync_all()?;
            if owned {
                tmp.persist(entry)?;
            } else {
                tmp.persist_noclobber(entry)?;
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn only_repairs_missing_basis_login_command() {
        let dir = tempfile::tempdir().unwrap();
        let command = |name: &str| format!("\"{}\" --login", dir.path().join(name).display());
        assert!(stale_windows_command(&command("basis.exe")));
        assert!(!stale_windows_command(&command("another.exe")));
        assert!(!stale_windows_command("basis.exe --login"));
        std::fs::write(dir.path().join("basis.exe"), []).unwrap();
        assert!(!stale_windows_command(&command("basis.exe")));
    }

    #[test]
    fn xdg_changes_target_only_for_opted_in_installations() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("login.desktop");
        let source = dir.path().join("download.AppImage");
        let target = dir.path().join("Basis.AppImage");
        for exe in [&source, &target] {
            std::fs::write(exe, []).unwrap();
        }
        sync_entry(&entry, &target, true).unwrap();
        assert!(!entry.exists());
        xdg(&entry, &source, Some(true)).unwrap();
        sync_entry(&entry, &target, false).unwrap();
        assert!(entry.exists());
        sync_entry(&entry, &target, true).unwrap();
        assert!(std::fs::read_to_string(&entry)
            .unwrap()
            .contains("Basis.AppImage"));
        sync_entry(&entry, &target, false).unwrap();
        assert!(!entry.exists());
    }
    #[test]
    fn startup_is_explicit_reversible_and_preserves_unowned_entries() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("startup.desktop");
        let exe = dir.path().join("My 50% Basis.AppImage");
        std::fs::write(&exe, []).unwrap();
        assert!(!xdg(&file, &exe, None).unwrap());
        assert!(xdg(&file, &exe, Some(true)).unwrap());
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("50%% Basis.AppImage\" --login"));
        assert!(!xdg(&file, &exe, Some(false)).unwrap());
        assert!(!file.exists());
        std::fs::write(&file, "other app").unwrap();
        for change in [true, false] {
            assert!(xdg(&file, &exe, Some(change)).is_err())
        }
        assert_eq!(std::fs::read_to_string(file).unwrap(), "other app");
    }
}
