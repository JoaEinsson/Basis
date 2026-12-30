//! Personal fields deliberately live outside the standard override catalog.
//! Old versions must be able to save standard edits without rewriting this file.
use super::{
    relink,
    workspace::{read_json, write_bounded_json},
};
use crate::domain::{
    metadata::comparison_key,
    playlist::Playlist,
    query::{Expr, QueryField, ViewDefinition},
};
mod editor;
pub use editor::{edit, read, FieldAction, FieldSheet};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use uuid::Uuid;

pub const FILE: &str = ".musiclib/fields.json";
const LIMIT: u64 = 32 * 1024 * 1024;
const INVALID: &str = "Invalid custom field data.";
const CHANGED: &str = "Custom fields changed. Reopen the editor.";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Text,
    Number,
    Date,
    List,
    Boolean,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct FieldDefinition {
    pub name: String,
    pub kind: FieldKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum FieldValue {
    Text(String),
    Number(f64),
    Boolean(bool),
    List(Vec<String>),
}

pub type Values = BTreeMap<Uuid, FieldValue>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    schema: u32,
    pub revision: Option<Uuid>,
    pub definitions: BTreeMap<Uuid, FieldDefinition>,
    pub tracks: BTreeMap<String, Values>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    history: Vec<editor::Previous>,
}

pub fn valid_date(s: &str) -> bool {
    if s.len() != 10 || !s.is_ascii() || &s[4..5] != "-" || &s[7..8] != "-" {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        s[..4].parse::<i32>(),
        s[5..7].parse::<u8>(),
        s[8..].parse::<u8>(),
    ) else {
        return false;
    };
    y > 0
        && time::Month::try_from(m).is_ok_and(|month| {
            time::Date::from_calendar_date(y, month, d).is_ok_and(|date| date.to_string() == s)
        })
}

fn valid_text(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= max && !s.chars().any(char::is_control)
}

impl FieldKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Date => "date",
            Self::List => "list",
            Self::Boolean => "boolean",
        }
    }
    pub fn accepts(self, value: &FieldValue) -> bool {
        match (self, value) {
            (Self::Text, FieldValue::Text(s)) => valid_text(s, 4096),
            (Self::Date, FieldValue::Text(s)) => valid_date(s),
            (Self::Number, FieldValue::Number(n)) => n.is_finite(),
            (Self::Boolean, FieldValue::Boolean(_)) => true,
            (Self::List, FieldValue::List(items)) => {
                let mut keys = BTreeSet::new();
                !items.is_empty()
                    && items.len() <= 64
                    && items
                        .iter()
                        .all(|s| valid_text(s, 256) && keys.insert(comparison_key(s)))
            }
            _ => false,
        }
    }
}

// Serialize reference-changing saves with definition changes. The writer
// for ordinary metadata is independent so reconnect can save static lists.
pub(super) static RULES: std::sync::Mutex<()> = std::sync::Mutex::new(());

// One catalog read per inspection, even with many saved rules. Ordinary
// saves that have no custom fields do not depend on the catalog.
pub(super) struct RuleFields<'a> {
    root: &'a Path,
    definitions: OnceCell<Result<BTreeMap<Uuid, FieldDefinition>, String>>,
}

impl<'a> RuleFields<'a> {
    pub(super) fn new(root: &'a Path) -> Self {
        Self {
            root,
            definitions: OnceCell::new(),
        }
    }

    pub(super) fn definitions(&self) -> Result<&BTreeMap<Uuid, FieldDefinition>, String> {
        self.definitions
            .get_or_init(|| Fields::load(self.root).map(|f| f.definitions))
            .as_ref()
            .map_err(Clone::clone)
    }

    pub(super) fn view(&self, view: &ViewDefinition) -> Result<(), String> {
        self.validate(
            &view.query,
            view.group_by
                .iter()
                .chain(&view.layout.visible_fields)
                .copied()
                .chain(view.sort.iter().map(|s| s.field)),
        )
    }

    pub(super) fn playlist(&self, playlist: &Playlist) -> Result<(), String> {
        if let Playlist::Smart { query, sort, .. } = playlist {
            self.validate(query, sort.iter().map(|s| s.field))?;
        }
        Ok(())
    }

    fn validate(&self, expr: &Expr, extra: impl Iterator<Item = QueryField>) -> Result<(), String> {
        let mut refs = Vec::new();
        let mut add = |field| {
            if let QueryField::Custom(c) = field {
                refs.push(c);
            }
        };
        expr.visit_fields(&mut add);
        extra.for_each(add);
        if !refs.is_empty() {
            let definitions = self.definitions()?;
            if refs
                .iter()
                .any(|c| definitions.get(&c.id).map(|d| d.kind) != Some(c.kind))
            {
                return Err("This rule uses an unavailable custom field.".into());
            }
        }
        Ok(())
    }
}

impl Fields {
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(FILE);
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self {
                schema: 1,
                revision: None,
                definitions: BTreeMap::new(),
                tracks: BTreeMap::new(),
                history: Vec::new(),
            });
        }
        super::paths::resolve_inside_root(root, FILE)?;
        let fields: Self = read_json(&path, "Custom fields", LIMIT)?;
        if !fields.revision.is_some_and(|id| !id.is_nil()) {
            return Err(INVALID.into());
        }
        fields.validate()?;
        Ok(fields)
    }

    fn validate(&self) -> Result<(), String> {
        let mut names = BTreeSet::new();
        if self.history.len() > 10
            || self.history.iter().any(|h| !h.valid())
            || self.schema != 1
            || self.definitions.len() > 128
            || self.definitions.iter().any(|(id, def)| {
                id.is_nil()
                    || !valid_text(&def.name, 128)
                    || !names.insert(comparison_key(&def.name))
            })
            || self.tracks.iter().any(|(path, values)| {
                !relink::audio(path)
                    || values.is_empty()
                    || values.iter().any(|(id, value)| {
                        !self
                            .definitions
                            .get(id)
                            .is_some_and(|def| def.kind.accepts(value))
                    })
            })
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    // Callers serialize changes with the metadata writer or edit a private stage.
    pub fn save(&mut self, root: &Path) -> Result<(), String> {
        self.validate()?;
        if Self::load(root)?.revision != self.revision {
            return Err(CHANGED.into());
        }
        let old = self.revision.replace(Uuid::new_v4());
        if let Err(e) = write_bounded_json(&root.join(FILE), self, LIMIT) {
            self.revision = old;
            return Err(e);
        }
        Ok(())
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &String> {
        self.tracks
            .keys()
            .chain(self.history.iter().flat_map(editor::Previous::paths))
    }

    pub(super) fn reconnect(&mut self, from: &str, to: &str) -> Result<bool, String> {
        if self.tracks.contains_key(to) {
            return Err(relink::CONFLICT.into());
        }
        let mut changed = false;
        for edit in &mut self.history {
            changed |= edit.reconnect(from, to)?;
        }
        if let Some(values) = self.tracks.remove(from) {
            self.tracks.insert(to.into(), values);
            return Ok(true);
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests;
