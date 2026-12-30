use super::db::IndexDatabase;
use crate::{
    domain::{
        metadata::comparison_key,
        query::{Expr, QueryField, QuerySort},
    },
    portable::{
        fields::{FieldValue, Fields},
        overrides::WRITER,
    },
};
use rusqlite::{params, types::Value, Connection, OptionalExtension};
use std::{collections::HashSet, path::Path};

fn sql(e: rusqlite::Error) -> String {
    format!("Could not index custom fields: {e}")
}

impl IndexDatabase {
    pub fn refresh_fields(&self, root: &Path) -> Result<(), String> {
        let _lock = WRITER.lock().map_err(|_| "Metadata unavailable")?;
        // An unreadable document must disable its rules including negated
        // predicates. Keep the standard library usable and the file intact.
        let fields = Fields::load(root);
        self.project_fields(fields.as_ref().ok())
    }

    pub fn project_fields(&self, fields: Option<&Fields>) -> Result<(), String> {
        let mut db = self.connect()?;
        let revision = fields.and_then(|f| f.revision).map(|id| id.to_string());
        let current: Option<String> = db
            .query_row(
                "SELECT value FROM index_metadata WHERE key='fields_revision'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(sql)?;
        if current == revision {
            return Ok(());
        }
        let tx = db.transaction().map_err(sql)?;
        tx.execute_batch("DELETE FROM field_values; DELETE FROM field_types; DELETE FROM index_metadata WHERE key='fields_revision';").map_err(sql)?;
        if let (Some(fields), Some(revision)) = (fields, revision) {
            tx.execute(
                "INSERT INTO index_metadata(key,value) VALUES('fields_revision',?)",
                [revision],
            )
            .map_err(sql)?;
            for (id, def) in &fields.definitions {
                tx.execute(
                    "INSERT INTO field_types(id,kind) VALUES(?,?)",
                    params![id.to_string(), def.kind.key()],
                )
                .map_err(sql)?;
            }
            let mut stmt = tx
                .prepare(
                    "INSERT INTO field_values(path,field,position,value,display) VALUES(?,?,?,?,?)",
                )
                .map_err(sql)?;
            for (path, values) in &fields.tracks {
                for (id, value) in values {
                    let key = id.to_string();
                    let mut add = |pos: usize, v: Value, display: &str| {
                        stmt.execute(params![path, key, pos as i64, v, display])
                            .map_err(sql)
                    };
                    match value {
                        FieldValue::Text(s) => {
                            add(0, Value::Text(comparison_key(s)), s)?;
                        }
                        FieldValue::Number(n) => {
                            add(0, Value::Real(*n), &n.to_string())?;
                        }
                        FieldValue::Boolean(b) => {
                            add(
                                0,
                                Value::Integer(i64::from(*b)),
                                if *b { "true" } else { "false" },
                            )?;
                        }
                        FieldValue::List(items) => {
                            for (pos, item) in items.iter().enumerate() {
                                add(pos, Value::Text(comparison_key(item)), item)?;
                            }
                        }
                    }
                }
            }
        }
        tx.commit().map_err(sql)
    }
}

// Load the visible page in one statement. Keep personal values off the
// playback DTOs used for desktop controls and external service lookups.
pub(super) fn attach_values(
    db: &Connection,
    tracks: &mut [crate::domain::query::TrackDto],
) -> Result<(), String> {
    if tracks.is_empty()
        || !db
            .query_row("SELECT EXISTS(SELECT 1 FROM field_types)", [], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(sql)?
    {
        return Ok(());
    }
    let positions = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.rel_path.clone(), i))
        .collect::<std::collections::HashMap<_, _>>();
    let marks = vec!["?"; positions.len()].join(",");
    let mut stmt=db.prepare(&format!("SELECT path,field,display FROM field_values WHERE path IN ({marks}) ORDER BY path,field,position")).map_err(sql)?;
    let mut rows = stmt
        .query(rusqlite::params_from_iter(positions.keys()))
        .map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let path: String = row.get(0).map_err(sql)?;
        if let Some(&pos) = positions.get(&path) {
            tracks[pos]
                .custom_fields
                .get_or_insert_with(Default::default)
                .entry(row.get(1).map_err(sql)?)
                .or_default()
                .push(row.get(2).map_err(sql)?);
        }
    }
    Ok(())
}

pub(super) fn validate_fields(
    db: &Connection,
    query: &Expr,
    sort: &[QuerySort],
) -> Result<(), String> {
    let mut keys = HashSet::new();
    query.visit_fields(&mut |f| {
        if let QueryField::Custom(c) = f {
            keys.insert(c);
        }
    });
    for item in sort {
        if let QueryField::Custom(c) = item.field {
            keys.insert(c);
        }
    }
    for key in keys {
        if !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM field_types WHERE id=? AND kind=?)",
                params![key.id.to_string(), key.kind.key()],
                |r| r.get::<_, bool>(0),
            )
            .map_err(sql)?
        {
            return Err("This rule uses an unavailable custom field.".into());
        }
    }
    Ok(())
}
