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
    notes: &mut super::notes::Notes,
) -> Result<Vec<super::model::Tag>> {
    let coll = one_child(db, controller, "RxTagCollection")?;
    let mut tags = Vec::new();
    for child in db.children(coll) {
        match super::tags::build_tag(db, child.object_id, notes)? {
            Err(e) => notes.warn(
                format!("Tag '{}' could not be read and was left out", child.name),
                &format!("object {}: {e}", child.object_id),
            ),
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

/// Programs, and the schedule id → program name map tasks need.
pub fn programs(
    db: &Db,
    controller: u32,
    redundancy_enabled: bool,
    notes: &mut super::notes::Notes,
) -> Result<(
    Vec<super::model::Program>,
    std::collections::HashMap<u32, String>,
)> {
    let coll = one_child(db, controller, "RxProgramCollection")?;
    let mut out = Vec::new();
    for p in db.children(coll).filter(|c| c.record_type == 256) {
        out.push(super::programs::build_program(
            db,
            p.object_id,
            redundancy_enabled,
            notes,
        )?);
    }
    let mut ids = std::collections::HashMap::new();
    for p in db.children(coll) {
        ids.insert(
            super::programs::program_schedule_id(&p.record)?,
            p.name.clone(),
        );
    }
    Ok((out, ids))
}

/// Tasks, if the controller has a task collection.
pub fn tasks(
    db: &Db,
    controller: u32,
    program_ids: &std::collections::HashMap<u32, String>,
) -> Result<Vec<super::model::Task>> {
    let Some(coll) = db.children_named(controller, "RxTaskCollection").next() else {
        return Ok(vec![]);
    };
    db.children(coll.object_id)
        .filter(|c| c.record_type == 256)
        .map(|t| super::programs::build_task(db, t.object_id, program_ids))
        .collect()
}

/// Add-On Instruction definitions (none before v16).
pub fn aois(
    db: &Db,
    controller: u32,
    notes: &mut super::notes::Notes,
) -> Result<Vec<super::model::Aoi>> {
    let colls: Vec<_> = db
        .children_named(controller, "RxUDIDefinitionCollection")
        .collect();
    match colls[..] {
        [] => Ok(vec![]),
        [c] => db
            .children(c.object_id)
            .filter(|a| a.record_type == 256)
            .map(|a| super::aoi::build_aoi(db, a.object_id, notes))
            .collect(),
        _ => Err(Error::Malformed(
            "contains more than one AOI collection".into(),
        )),
    }
}
