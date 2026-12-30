use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};

use super::manifest::MUSICLIB_DIRECTORY;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const WORKSPACE_FILE: &str = "workspace.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub schema_version: u32,
    pub default_view: String,
    pub theme: ThemeSelection,
    pub sidebar: Vec<String>,
    pub home_sections: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeSelection {
    pub light_selection: String,
    pub dark_selection: String,
    pub follow_system_appearance: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Workspace {
    pub fn default_portable() -> Self {
        Self {
            schema_version: 1,
            default_view: "builtin:home".to_owned(),
            theme: ThemeSelection {
                light_selection: "builtin:paper".to_owned(),
                dark_selection: "builtin:nocturne".to_owned(),
                follow_system_appearance: false,
                extra: BTreeMap::new(),
            },
            sidebar: vec![
                "builtin:home".to_owned(),
                "builtin:albums".to_owned(),
                "builtin:artists".to_owned(),
                "builtin:tracks".to_owned(),
                "builtin:folders".to_owned(),
                "builtin:genres".to_owned(),
                "builtin:favorites".to_owned(),
            ],
            home_sections: vec![
                "builtin:recently-added".to_owned(),
                "builtin:recently-played".to_owned(),
                "builtin:favorites".to_owned(),
            ],
            extra: BTreeMap::new(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err(format!(
                "workspace.json schema version {} is unsupported",
                self.schema_version
            ));
        }
        if self.default_view.len() > 16 * 1024 {
            return Err("workspace.json default_view exceeds the safety limit".to_owned());
        }
        Ok(())
    }
}

pub fn ensure_workspace(root: &Path) -> Result<Workspace, String> {
    let path = root.join(MUSICLIB_DIRECTORY).join(WORKSPACE_FILE);
    let workspace = if path.try_exists().map_err(|e| e.to_string())? {
        read_json(&path, "workspace.json", 512 * 1024)?
    } else {
        let workspace = Workspace::default_portable();
        write_atomic_json(&path, &workspace)?;
        workspace
    };
    workspace.validate()?;
    Ok(workspace)
}

pub fn write_atomic_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    write_bounded_json(path, value, 512 * 1024)
}

pub fn write_bounded_json<T: Serialize>(path: &Path, value: &T, limit: u64) -> Result<(), String> {
    // Limit serialization itself, including the final newline, before replacing anything.
    let mut serialized = Vec::new();
    let mut writer = LimitedJson {
        data: &mut serialized,
        limit,
    };
    serde_json::to_writer_pretty(&mut writer, value)
        .map_err(|error| format!("Could not serialize data: {error}"))?;
    writer.write_all(b"\n").map_err(|e| e.to_string())?;
    serde_json::from_slice::<serde::de::IgnoredAny>(&serialized)
        .map_err(|error| format!("Invalid JSON: {error}"))?;
    write_atomic_bytes(path, &serialized)
}

struct LimitedJson<'a> {
    data: &'a mut Vec<u8>,
    limit: u64,
}
impl Write for LimitedJson<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if (self.data.len().saturating_add(bytes.len()) as u64) > self.limit {
            return Err(std::io::Error::other("File exceeds the safety limit"));
        }
        self.data.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn write_atomic_bytes(path: &Path, contents: &[u8]) -> Result<(), String> {
    let _write = super::backup::writer()?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("Portable path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;

    #[cfg(windows)]
    let target = super::paths::windows_write_path(path)?;
    #[cfg(windows)]
    let path = target.as_path();
    #[cfg(windows)]
    let parent = path.parent().ok_or("Missing portable file directory")?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".basis-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create temporary portable file: {error}"))?;
    let write_result = (|| -> Result<(), String> {
        temporary
            .write_all(contents)
            .map_err(|error| format!("Could not write temporary portable file: {error}"))?;
        temporary
            .as_file()
            .sync_all()
            .map_err(|error| format!("Could not sync temporary portable file: {error}"))?;
        temporary.persist(path).map_err(|error| {
            format!(
                "Could not atomically replace portable file {}: {}",
                path.display(),
                error.error
            )
        })?;
        Ok(())
    })();
    write_result
}

pub fn read_json<T: DeserializeOwned>(path: &Path, name: &str, limit: u64) -> Result<T, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|e| format!("Could not inspect {name}: {e}"))?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(format!(
            "{name} is not a regular file or exceeds the safety limit"
        ));
    }
    let mut contents = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut contents))
        .map_err(|e| format!("Could not read {name}: {e}"))?;
    if contents.len() as u64 > limit {
        return Err(format!("{name} exceeds the safety limit"));
    }
    serde_json::from_slice(&contents).map_err(|error| format!("{name} is invalid JSON: {error}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{ensure_workspace, write_atomic_json};
    use crate::portable::manifest::ensure_layout;

    #[test]
    fn over_limit_writes_preserve_the_previous_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("test.json");
        super::write_bounded_json(&p, &"abc", 6).unwrap();
        assert!(super::write_bounded_json(&p, &"abcd", 6).is_err());
        assert!(super::read_json::<String>(&p, "test", 5).is_err());
        assert_eq!(super::read_json::<String>(&p, "test", 6).unwrap(), "abc");
    }

    #[test]
    fn manifest_workspace_roundtrip_and_atomic_write() {
        let temp = std::env::temp_dir().join(format!("basis-portable-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp).unwrap();

        let first_manifest = ensure_layout(&temp).unwrap();
        let workspace = ensure_workspace(&temp).unwrap();
        write_atomic_json(&temp.join(".musiclib/workspace.json"), &workspace).unwrap();
        let second_manifest = ensure_layout(&temp).unwrap();
        let second_workspace = ensure_workspace(&temp).unwrap();

        assert_eq!(first_manifest.library_id, second_manifest.library_id);
        assert_eq!(workspace.default_view, second_workspace.default_view);
        assert!(temp.join(".musiclib/views").is_dir());

        fs::remove_dir_all(temp).unwrap();
    }
}
