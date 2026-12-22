//! The controller and everything under it.
//!
//! Ported from `ControllerBuilder` in hutcheb/acd's `acd/l5x/elements.py`.

use crate::db::Db;
use crate::error::{Error, Result};

use super::datatypes::build_data_type;
use super::decorated::TypeMap;
use super::model::DataType;

/// The one root controller object.
pub fn controller_id(db: &Db) -> Result<u32> {
    let roots: Vec<_> = db.children(0).filter(|c| c.record_type == 256).collect();
    match roots[..] {
        [c] => Ok(c.object_id),
        _ => Err(Error::Malformed(
            "does not contain exactly one root controller node".into(),
        )),
    }
}

fn one_child(db: &Db, parent: u32, name: &str) -> Result<u32> {
    let found: Vec<_> = db.children_named(parent, name).collect();
    match found[..] {
        [c] => Ok(c.object_id),
        [] => Err(Error::Malformed(format!("no {name}"))),
        _ => Err(Error::Malformed(format!("more than one {name}"))),
    }
}

/// User data types for the L5X, plus a map of every type by upper-case
/// name for the Decorated data.
pub fn data_types(db: &Db, controller: u32) -> Result<(Vec<DataType>, TypeMap)> {
    let coll = one_child(db, controller, "RxDataTypeCollection")?;
    let mut user = Vec::new();
    let mut all = TypeMap::new();
    for child in db.children(coll) {
        let Some(dt) = build_data_type(db, child.object_id)? else {
            continue;
        };
        if dt.class == "User" {
            user.push(dt.clone());
        }
        all.insert(dt.name.to_uppercase(), dt);
    }
    Ok((user, all))
}

/// Controller-scoped tags. A tag that can't be read is left out with a note.
pub fn controller_tags(
    db: &Db,
    controller: u32,
    notes: &mut Vec<String>,
) -> Result<Vec<super::model::Tag>> {
    let coll = one_child(db, controller, "RxTagCollection")?;
    let mut tags = Vec::new();
    for child in db.children(coll) {
        match super::tags::build_tag(db, child.object_id, notes)? {
            Err(e) => notes.push(format!(
                "Tag '{}' could not be read and was left out (object {}: {e})",
                child.name, child.object_id
            )),
            Ok(tag) => {
                let has_type = tag.data_type.as_deref().is_some_and(|d| !d.is_empty());
                if (has_type || tag.tag_type == "Alias")
                    && !tag.name.starts_with('$')
                    && !tag.name.contains(':')
                    && !tag.name.starts_with("__")
                {
                    tags.push(tag);
                }
            }
        }
    }
    Ok(tags)
}
