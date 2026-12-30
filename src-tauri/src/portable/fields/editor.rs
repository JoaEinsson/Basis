use super::*;
use crate::{
    app_state::ActiveLibrary,
    domain::{playlist::Playlist, query::QueryField},
    portable::{overrides::LIMIT as SELECTION_LIMIT, playlists, views},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Previous {
    id: Uuid,
    definition: Option<FieldDefinition>,
    // None represents an unset value before a batch assignment.
    values: BTreeMap<String, Option<FieldValue>>,
}

impl Previous {
    pub(super) fn paths(&self) -> impl Iterator<Item = &String> {
        self.values.keys()
    }

    pub(super) fn valid(&self) -> bool {
        !self.id.is_nil()
            && match &self.definition {
                None => self.values.is_empty(),
                Some(def) => {
                    valid_text(&def.name, 128)
                        && self.values.iter().all(|(p, v)| {
                            relink::audio(p) && v.as_ref().is_none_or(|v| def.kind.accepts(v))
                        })
                }
            }
    }
    pub(super) fn reconnect(&mut self, from: &str, to: &str) -> Result<bool, String> {
        if self.values.contains_key(to) {
            return Err(relink::CONFLICT.into());
        }
        if let Some(v) = self.values.remove(from) {
            self.values.insert(to.to_owned(), v);
            return Ok(true);
        }
        Ok(false)
    }
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldInfo {
    pub id: Uuid,
    pub definition: FieldDefinition,
    pub used: u32,
    pub views: Vec<String>,
    pub playlists: Vec<String>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldSheet {
    pub revision: Option<Uuid>,
    pub fields: Vec<FieldInfo>,
    pub values: Vec<Values>,
    pub undo: Option<String>,
}

#[derive(Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum FieldAction {
    Create {
        definition: FieldDefinition,
        value: Option<FieldValue>,
    },
    Update {
        id: Uuid,
        definition: FieldDefinition,
    },
    Remove {
        id: Uuid,
    },
    Assign {
        id: Uuid,
        value: Option<FieldValue>,
    },
    Undo,
}

const IN_USE: &str = "Remove the field from saved views and playlists first.";
const UNREADABLE: &str = "Check unreadable views and playlists before changing this field.";

type References = BTreeMap<Uuid, BTreeSet<String>>;

fn references(root: &Path) -> Result<(References, References, bool), String> {
    let nav = views::load_navigation(root)?;
    let lists = playlists::load_playlists(root)?;
    let mut view_names = BTreeMap::<Uuid, BTreeSet<String>>::new();
    let mut list_names = BTreeMap::<Uuid, BTreeSet<String>>::new();
    for view in nav.views {
        let mut visit = |field| {
            if let QueryField::Custom(c) = field {
                view_names
                    .entry(c.id)
                    .or_default()
                    .insert(view.name.clone());
            }
        };
        view.query.visit_fields(&mut visit);
        view.group_by
            .into_iter()
            .chain(view.layout.visible_fields)
            .chain(view.sort.into_iter().map(|s| s.field))
            .for_each(visit);
    }
    for item in lists.playlists {
        if let Playlist::Smart {
            name, query, sort, ..
        } = item
        {
            let mut visit = |field| {
                if let QueryField::Custom(c) = field {
                    list_names.entry(c.id).or_default().insert(name.clone());
                }
            };
            query.visit_fields(&mut visit);
            sort.into_iter().map(|s| s.field).for_each(visit);
        }
    }
    Ok((
        view_names,
        list_names,
        !nav.warnings.is_empty() || !lists.warnings.is_empty(),
    ))
}

fn paths(lib: &ActiveLibrary, ids: &[Uuid]) -> Result<Vec<String>, String> {
    if ids.is_empty()
        || ids.len() > SELECTION_LIMIT
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
    {
        return Err("Select up to 500 tracks".into());
    }
    Ok(lib
        .database
        .tracks_by_ids(ids)?
        .into_iter()
        .map(|t| t.rel_path)
        .collect())
}

fn sheet(root: &Path, fields: &Fields, paths: &[String]) -> Result<FieldSheet, String> {
    let (mut views, mut lists, _) = references(root)?;
    let mut counts = BTreeMap::new();
    for id in fields.tracks.values().flat_map(|v| v.keys()) {
        *counts.entry(*id).or_insert(0u32) += 1;
    }
    let mut info = fields
        .definitions
        .iter()
        .map(|(&id, def)| FieldInfo {
            id,
            definition: def.clone(),
            used: counts.get(&id).copied().unwrap_or(0),
            views: views.remove(&id).unwrap_or_default().into_iter().collect(),
            playlists: lists.remove(&id).unwrap_or_default().into_iter().collect(),
        })
        .collect::<Vec<_>>();
    info.sort_by_cached_key(|i| comparison_key(&i.definition.name));
    Ok(FieldSheet {
        revision: fields.revision,
        fields: info,
        values: paths
            .iter()
            .map(|p| fields.tracks.get(p).cloned().unwrap_or_default())
            .collect(),
        undo: fields
            .history
            .last()
            .and_then(|h| fields.definitions.get(&h.id).or(h.definition.as_ref()))
            .map(|d| d.name.clone()),
    })
}

pub fn read(lib: &ActiveLibrary, ids: &[Uuid]) -> Result<FieldSheet, String> {
    lib.check_drive()?;
    sheet(&lib.root, &Fields::load(&lib.root)?, &paths(lib, ids)?)
}

fn require_unused(root: &Path, id: Uuid) -> Result<(), String> {
    let (views, lists, unreadable) = references(root)?;
    if unreadable {
        return Err(UNREADABLE.into());
    }
    if views.contains_key(&id) || lists.contains_key(&id) {
        return Err(IN_USE.into());
    }
    Ok(())
}

impl Fields {
    fn put(&mut self, id: Uuid, path: String, value: Option<FieldValue>) {
        if let Some(value) = value {
            self.tracks.entry(path).or_default().insert(id, value);
        } else if let Some(row) = self.tracks.get_mut(&path) {
            row.remove(&id);
            if row.is_empty() {
                self.tracks.remove(&path);
            }
        }
    }

    fn change(&mut self, root: &Path, paths: &[String], action: FieldAction) -> Result<(), String> {
        let previous = match action {
            FieldAction::Create { definition, value } => {
                let id = Uuid::new_v4();
                self.definitions.insert(id, definition);
                if value.is_some() {
                    for p in paths {
                        self.put(id, p.clone(), value.clone());
                    }
                }
                Previous {
                    id,
                    definition: None,
                    values: BTreeMap::new(),
                }
            }
            FieldAction::Assign { id, value } => {
                let old = self.definitions.get(&id).ok_or(CHANGED)?.clone();
                let mut values = BTreeMap::new();
                for p in paths {
                    let current = self.tracks.get(p).and_then(|r| r.get(&id)).cloned();
                    if current != value {
                        values.insert(p.clone(), current);
                        self.put(id, p.clone(), value.clone());
                    }
                }
                if values.is_empty() {
                    return Err("No changes".into());
                }
                Previous {
                    id,
                    definition: Some(old),
                    values,
                }
            }
            FieldAction::Remove { id } | FieldAction::Update { id, .. } => {
                let old = self.definitions.remove(&id).ok_or(CHANGED)?;
                if let FieldAction::Update { definition, .. } = action {
                    self.definitions.insert(id, definition);
                }
                let mut values = BTreeMap::new();
                if self.definitions.get(&id).map(|d| d.kind) != Some(old.kind) {
                    require_unused(root, id)?;
                    for (p, row) in &mut self.tracks {
                        if let Some(v) = row.remove(&id) {
                            values.insert(p.clone(), Some(v));
                        }
                    }
                    self.tracks.retain(|_, row| !row.is_empty());
                }
                Previous {
                    id,
                    definition: Some(old),
                    values,
                }
            }
            FieldAction::Undo => {
                let prev = self.history.pop().ok_or("Undo unavailable")?;
                if self.definitions.get(&prev.id).map(|d| d.kind)
                    != prev.definition.as_ref().map(|d| d.kind)
                {
                    require_unused(root, prev.id)?;
                }
                if let Some(def) = prev.definition {
                    self.definitions.insert(prev.id, def);
                    for (path, value) in prev.values {
                        self.put(prev.id, path, value);
                    }
                } else {
                    self.definitions.remove(&prev.id);
                    self.tracks.retain(|_, row| {
                        row.remove(&prev.id);
                        !row.is_empty()
                    });
                }
                return self.validate();
            }
        };
        self.history.push(previous);
        if self.history.len() > 10 {
            self.history.remove(0);
        }
        self.validate()
    }
}

pub fn edit(
    lib: &ActiveLibrary,
    ids: &[Uuid],
    revision: Option<Uuid>,
    action: FieldAction,
) -> Result<FieldSheet, String> {
    let _writer = super::super::overrides::WRITER
        .lock()
        .map_err(|_| CHANGED)?;
    lib.check_drive()?;
    let mut fields = Fields::load(&lib.root)?;
    if revision != fields.revision {
        return Err(CHANGED.into());
    }
    let paths = paths(lib, ids)?;
    let _rules = RULES.lock().map_err(|_| CHANGED)?;
    fields.change(&lib.root, &paths, action)?;
    lib.check_drive()?;
    fields.save(&lib.root)?;
    lib.database.project_fields(Some(&fields))?;
    sheet(&lib.root, &fields, &paths)
}
