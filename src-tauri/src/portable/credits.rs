//! Ordered, role-specific credits are independent of display tags and album matching.
use super::{
    overrides::WRITER,
    relink,
    workspace::{read_json, write_bounded_json},
};
use crate::{app_state::ActiveLibrary, domain::metadata::comparison_key};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use uuid::Uuid;

pub const FILE: &str = ".musiclib/credits.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const INVALID: &str = "Invalid credits.";
const CHANGED: &str = "Credits changed. Reopen the editor.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrackCredit {
    pub name: String,
    pub role: String,
    pub detail: String,
    pub artist_id: Option<Uuid>,
}
impl TrackCredit {
    pub fn valid(&self) -> bool {
        let clean = |v: &str, max: usize| {
            v.len() <= max && v.trim() == v && !v.chars().any(char::is_control)
        };
        !self.name.is_empty()
            && clean(&self.name, 512)
            && !self.role.is_empty()
            && clean(&self.role, 128)
            && clean(&self.detail, 512)
            && !self.artist_id.is_some_and(|id| id.is_nil())
    }
    pub fn identity(&self) -> (String, String, String) {
        (
            comparison_key(&self.name),
            comparison_key(&self.role),
            comparison_key(&self.detail),
        )
    }
}
fn valid_list(items: &[TrackCredit]) -> bool {
    let mut seen = BTreeSet::new();
    items.len() <= 128 && items.iter().all(|c| c.valid() && seen.insert(c.identity()))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    revision: Uuid,
    items: Vec<TrackCredit>,
    history: Vec<Vec<TrackCredit>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credits {
    schema: u32,
    revision: Option<Uuid>,
    tracks: BTreeMap<String, Entry>,
}
#[derive(Serialize, Type)]
pub struct CreditSheet {
    pub path: String,
    pub revision: Option<Uuid>,
    pub items: Vec<TrackCredit>,
    pub undo: Option<Vec<TrackCredit>>,
}
#[derive(Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum CreditAction {
    Replace { items: Vec<TrackCredit> },
    Undo,
}

impl Credits {
    pub fn load(root: &Path) -> Result<Self, String> {
        let file = root.join(FILE);
        if !file.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self {
                schema: 1,
                revision: None,
                tracks: BTreeMap::new(),
            });
        }
        super::paths::resolve_inside_root(root, FILE)?;
        let data: Self = read_json(&file, "Credits", MAX_BYTES)?;
        if !data.revision.is_some_and(|id| !id.is_nil()) {
            return Err(INVALID.into());
        }
        data.validate()?;
        Ok(data)
    }
    fn validate(&self) -> Result<(), String> {
        if self.schema != 1
            || self.tracks.iter().any(|(path, e)| {
                !relink::audio(path)
                    || e.revision.is_nil()
                    || !valid_list(&e.items)
                    || e.history.len() > 10
                    || !e.history.iter().all(|prior| valid_list(prior))
            })
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    pub(super) fn paths(&self) -> impl Iterator<Item = &String> {
        self.tracks.keys()
    }
    pub(super) fn reconnect(&mut self, from: &str, to: &str) -> Result<bool, String> {
        if self.tracks.contains_key(to) {
            return Err(relink::CONFLICT.into());
        }
        if let Some(mut entry) = self.tracks.remove(from) {
            entry.revision = Uuid::new_v4();
            self.tracks.insert(to.into(), entry);
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn save(&mut self, root: &Path) -> Result<(), String> {
        self.validate()?;
        if Self::load(root)?.revision != self.revision {
            return Err(CHANGED.into());
        }
        let old = self.revision.replace(Uuid::new_v4());
        if let Err(e) = write_bounded_json(&root.join(FILE), self, MAX_BYTES) {
            self.revision = old;
            return Err(e);
        }
        Ok(())
    }
    fn sheet(&self, path: String) -> CreditSheet {
        let entry = self.tracks.get(&path);
        CreditSheet {
            path,
            revision: entry.map(|e| e.revision),
            items: entry.map(|e| e.items.clone()).unwrap_or_default(),
            undo: entry.and_then(|e| e.history.last().cloned()),
        }
    }
}
fn path(lib: &ActiveLibrary, id: Uuid) -> Result<String, String> {
    lib.check_drive()?;
    Ok(lib.database.tracks_by_ids(&[id])?.remove(0).rel_path)
}
pub fn read(lib: &ActiveLibrary, id: Uuid) -> Result<CreditSheet, String> {
    let path = path(lib, id)?;
    Ok(Credits::load(&lib.root)?.sheet(path))
}
pub fn apply(
    lib: &ActiveLibrary,
    id: Uuid,
    expected: &str,
    revision: Option<Uuid>,
    action: CreditAction,
) -> Result<CreditSheet, String> {
    let _guard = WRITER.lock().map_err(|_| CHANGED)?;
    let path = path(lib, id)?;
    let mut data = Credits::load(&lib.root)?;
    if path != expected || data.tracks.get(&path).map(|e| e.revision) != revision {
        return Err(CHANGED.into());
    }
    let entry = data.tracks.entry(path.clone()).or_insert_with(|| Entry {
        revision: Uuid::new_v4(),
        items: vec![],
        history: vec![],
    });
    match action {
        CreditAction::Undo => entry.items = entry.history.pop().ok_or("Undo unavailable")?,
        CreditAction::Replace { items } => {
            if !valid_list(&items) {
                return Err(INVALID.into());
            }
            if entry.items == items {
                return Err("No changes".into());
            }
            entry
                .history
                .push(std::mem::replace(&mut entry.items, items));
            if entry.history.len() > 10 {
                entry.history.remove(0);
            }
        }
    }
    entry.revision = Uuid::new_v4();
    lib.check_drive()?;
    data.save(&lib.root)?;
    Ok(data.sheet(path))
}
