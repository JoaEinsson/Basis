use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use uuid::Uuid;

use crate::domain::query::{built_in_views, ViewDefinition};

use super::{
    manifest::MUSICLIB_DIRECTORY,
    workspace::{ensure_workspace, write_atomic_json, Workspace, WORKSPACE_FILE},
};

const MAX_VIEW_FILE_BYTES: u64 = 512 * 1024;
const MAX_PINNED_VIEWS: usize = 128;
const VIEW_ID_PREFIX: &str = "view:";
const DESTINATIONS: [&str; 2] = ["builtin:playlists", "builtin:insights"];
const NAVIGATION_CONFIGURED: &str = "toolbar_destinations_configured";

#[derive(serde::Serialize, specta::Type)]
pub struct NavigationCatalog {
    pub views: Vec<ViewDefinition>,
    pub pinned: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn load_views(root: &Path) -> Result<Vec<ViewDefinition>, String> {
    Ok(load_navigation(root)?.views)
}

pub fn load_navigation(root: &Path) -> Result<NavigationCatalog, String> {
    let mut warnings = Vec::new();
    let workspace = ensure_workspace(root).unwrap_or_else(|_| {
        warnings.push("Could not load .musiclib/workspace.json".into());
        Workspace::default_portable()
    });
    let pinned: HashSet<&str> = workspace.sidebar.iter().map(String::as_str).collect();
    let mut views = built_in_views();
    views.extend(load_custom_views(root, &mut warnings)?);
    for view in &mut views {
        view.pin_to_sidebar = pinned.contains(view.id.as_str());
    }
    let order: HashMap<&str, usize> = workspace
        .sidebar
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect();
    views.sort_by_key(|view| {
        order
            .get(view.id.as_str())
            .copied()
            .map(|index| (0, index))
            .unwrap_or((1, usize::MAX))
    });
    let mut ids = workspace.sidebar.clone();
    // Existing workspaces predate the two optional toolbar links.
    if !workspace.extra.contains_key(NAVIGATION_CONFIGURED) {
        for id in DESTINATIONS {
            if !pinned.contains(id) {
                ids.push(id.to_owned());
            }
        }
    }
    Ok(NavigationCatalog {
        views,
        pinned: ids,
        warnings,
    })
}

pub fn save_view(root: &Path, view: ViewDefinition) -> Result<ViewDefinition, String> {
    view.validate()?;
    custom_view_uuid(&view.id)?;
    let _guard = super::fields::RULES
        .lock()
        .map_err(|_| "Views unavailable")?;
    super::fields::RuleFields::new(root).view(&view)?;
    ensure_workspace(root)?;
    let path = view_path(root, &view.id)?;
    if path.try_exists().map_err(|e| e.to_string())? {
        read_view(&path)?;
    }
    write_atomic_json(&path, &view)?;
    update_pin_for_view(root, &view.id, view.pin_to_sidebar)?;
    Ok(view)
}

pub fn duplicate_view(
    root: &Path,
    source_id: &str,
    requested_name: &str,
) -> Result<ViewDefinition, String> {
    let name = requested_name.trim();
    if name.is_empty() || name.len() > 16 * 1024 {
        return Err("Duplicated View name is empty or exceeds the safety limit".to_owned());
    }
    let mut source = load_views(root)?
        .into_iter()
        .find(|view| view.id == source_id)
        .ok_or_else(|| format!("View {source_id} does not exist"))?;
    source.id = format!("{VIEW_ID_PREFIX}{}", Uuid::new_v4());
    source.name = name.to_owned();
    source.pin_to_sidebar = false;
    save_view(root, source)
}

pub fn delete_view(root: &Path, id: &str) -> Result<(), String> {
    ensure_workspace(root)?;
    let path = view_path(root, id)?;
    if path.try_exists().map_err(|e| e.to_string())? {
        read_view(&path)?;
        let _write = super::backup::writer()?;
        fs::remove_file(&path)
            .map_err(|error| format!("Could not delete custom View {id}: {error}"))?;
    }
    update_pin_for_view(root, id, false)
}

pub fn set_pinned_views(root: &Path, ids: Vec<String>) -> Result<Vec<String>, String> {
    if ids.len() > MAX_PINNED_VIEWS {
        return Err(format!(
            "Primary navigation may contain at most {MAX_PINNED_VIEWS} Views"
        ));
    }
    let mut known: HashSet<String> = load_views(root)?.into_iter().map(|view| view.id).collect();
    known.extend(DESTINATIONS.map(str::to_owned));
    let mut seen = HashSet::new();
    for id in &ids {
        if !known.contains(id) {
            return Err(format!("Cannot pin unknown View {id}"));
        }
        if !seen.insert(id.clone()) {
            return Err(format!("View {id} appears more than once"));
        }
    }

    let mut workspace = ensure_workspace(root)?;
    let unknown_references: Vec<String> = workspace
        .sidebar
        .iter()
        .filter(|id| !known.contains(*id))
        .cloned()
        .collect();
    workspace.sidebar = ids.clone();
    workspace.sidebar.extend(unknown_references);
    workspace
        .extra
        .insert(NAVIGATION_CONFIGURED.into(), true.into());
    write_workspace(root, &workspace)?;
    Ok(ids)
}

fn load_custom_views(
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Vec<ViewDefinition>, String> {
    let directory = root.join(MUSICLIB_DIRECTORY).join("views");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
    let mut paths = fs::read_dir(&directory)
        .map_err(|error| format!("Could not read {}: {error}", directory.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect::<Vec<_>>();
    paths.sort();

    let mut views = Vec::with_capacity(paths.len());
    for path in paths {
        if let Ok(view) = read_view(&path) {
            views.push(view)
        } else {
            warnings.push(format!(
                "Could not load .musiclib/views/{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
    }
    Ok(views)
}

pub(super) fn read_view(path: &Path) -> Result<ViewDefinition, String> {
    let view: ViewDefinition =
        super::workspace::read_json(path, "Custom View", MAX_VIEW_FILE_BYTES)?;
    view.validate()?;
    let expected = custom_view_uuid(&view.id)?;
    if path.file_stem().and_then(|stem| stem.to_str()) != Some(&expected.to_string()) {
        return Err(format!(
            "Custom View filename does not match its ID: {}",
            path.display()
        ));
    }
    Ok(view)
}

fn update_pin_for_view(root: &Path, id: &str, pinned: bool) -> Result<(), String> {
    let mut workspace = ensure_workspace(root)?;
    if !pinned {
        workspace.sidebar.retain(|candidate| candidate != id);
    } else if !workspace.sidebar.iter().any(|candidate| candidate == id) {
        workspace.sidebar.push(id.to_owned());
    }
    write_workspace(root, &workspace)
}

fn write_workspace(root: &Path, workspace: &Workspace) -> Result<(), String> {
    workspace.validate()?;
    write_atomic_json(
        &root.join(MUSICLIB_DIRECTORY).join(WORKSPACE_FILE),
        workspace,
    )
}

fn view_path(root: &Path, id: &str) -> Result<std::path::PathBuf, String> {
    let id = custom_view_uuid(id)?;
    Ok(root
        .join(MUSICLIB_DIRECTORY)
        .join("views")
        .join(format!("{id}.json")))
}

fn custom_view_uuid(id: &str) -> Result<Uuid, String> {
    let raw = id
        .strip_prefix(VIEW_ID_PREFIX)
        .ok_or_else(|| "Built-in Views are immutable; duplicate one before editing".to_owned())?;
    Uuid::parse_str(raw).map_err(|_| "Custom View ID must be view:<uuid>".to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::{
        domain::query::built_in_views,
        portable::{manifest::ensure_layout, workspace::ensure_workspace},
    };

    use super::{delete_view, duplicate_view, load_views, save_view, set_pinned_views};

    #[test]
    fn invalid_view_does_not_hide_other_views_or_allow_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        ensure_layout(root).unwrap();
        let good = duplicate_view(root, "builtin:albums", "Keep").unwrap();
        let bad = duplicate_view(root, "builtin:albums", "Bad").unwrap();
        let path = super::view_path(root, &bad.id).unwrap();
        fs::write(&path, "{").unwrap();
        let nav = super::load_navigation(root).unwrap();
        assert_eq!(nav.warnings.len(), 1);
        assert!(nav.views.iter().any(|v| v.id == good.id));
        assert!(delete_view(root, &bad.id).is_err());
        assert!(save_view(root, bad).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "{");
    }

    #[test]
    fn toolbar_links_default_on_and_keep_explicit_order_and_hidden_state() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        ensure_layout(root).unwrap();
        let mut workspace = ensure_workspace(root).unwrap();
        workspace.sidebar = vec!["builtin:artists".into(), "future:custom".into()];
        super::write_workspace(root, &workspace).unwrap();
        assert_eq!(
            super::load_navigation(root).unwrap().pinned,
            [
                "builtin:artists",
                "future:custom",
                "builtin:playlists",
                "builtin:insights"
            ]
        );
        set_pinned_views(
            root,
            vec!["builtin:insights".into(), "builtin:artists".into()],
        )
        .unwrap();
        assert_eq!(
            super::load_navigation(root).unwrap().pinned,
            ["builtin:insights", "builtin:artists", "future:custom"]
        );
        set_pinned_views(root, vec![]).unwrap();
        assert_eq!(
            super::load_navigation(root).unwrap().pinned,
            ["future:custom"]
        );
    }

    #[test]
    fn custom_views_and_primary_navigation_roundtrip_without_mutating_builtins() {
        let root = std::env::temp_dir().join(format!("basis-views-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        ensure_layout(&root).unwrap();
        ensure_workspace(&root).unwrap();

        let original = built_in_views()
            .into_iter()
            .find(|view| view.id == "builtin:albums")
            .unwrap();
        let mut duplicate = duplicate_view(&root, &original.id, "Favorite albums").unwrap();
        duplicate.pin_to_sidebar = true;
        save_view(&root, duplicate.clone()).unwrap();
        set_pinned_views(
            &root,
            vec![duplicate.id.clone(), "builtin:artists".to_owned()],
        )
        .unwrap();

        let loaded = load_views(&root).unwrap();
        let loaded_original = loaded.iter().find(|view| view.id == original.id).unwrap();
        let loaded_duplicate = loaded.iter().find(|view| view.id == duplicate.id).unwrap();
        assert_eq!(loaded_original.name, "Albums");
        assert!(!loaded_original.pin_to_sidebar);
        assert!(loaded_duplicate.pin_to_sidebar);

        delete_view(&root, &duplicate.id).unwrap();
        assert!(!load_views(&root)
            .unwrap()
            .iter()
            .any(|view| view.id == duplicate.id));
        fs::remove_dir_all(root).unwrap();
    }
}
