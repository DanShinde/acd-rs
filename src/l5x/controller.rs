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
