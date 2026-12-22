//! Data types and their members.
//!
//! Ported from `MemberBuilder` and `DataTypeBuilder` in hutcheb/acd's
//! `acd/l5x/elements.py`.

use std::collections::HashMap;

use super::model::{DataType, Member};
use super::{external_access_enum, radix_enum, u32_at};
use crate::db::Db;
use crate::error::Result;
use crate::rx::Rx;

/// Python's `MemberBuilder.build`. `record` is the member's attribute
/// (0x6E + index) from the data type. `None` where Python raises and the
/// caller drops the member.
fn build_member(
    db: &Db,
    object_id: u32,
    record: &[u8],
    offset60_to_name: &HashMap<u32, String>,
    fallback_target: Option<&str>,
) -> Result<Option<Member>> {
    let Some(obj) = db.get(object_id) else {
        return Ok(None);
    };
    let name = obj.name.clone();
    // Python parses once outside its try, so a parse error escapes.
    let r = Rx::parse(&obj.record)?;

    let Some(_cip) = u32_at(record, 0x78) else {
        return Ok(None);
    };
    let field = |at| u32_at(record, at).unwrap_or(0);
    let mut dimension = field(0x5C) as i64;
    let radix = radix_enum(field(0x54)).to_string();
    let data_type_id = field(0x58);
    let hidden = field(0x70) != 0;
    let external_access = external_access_enum(field(0x74)).to_string();
    let Some(dt) = db.get(data_type_id) else {
        return Ok(None);
    };
    let mut data_type = dt.name.clone();

    let mut target = None;
    let mut bit_number = None;
    if data_type == "BOOL" {
        let target_key = field(0x6C);
        let val_68 = field(0x68);
        if target_key != 0xFFFF_FFFF {
            data_type = "BIT".into();
            dimension = 0;
            bit_number = Some(field(0x64));
            target = offset60_to_name.get(&target_key).cloned();
        } else if val_68 == 0 {
            data_type = "BIT".into();
            dimension = 0;
            bit_number = Some(field(0x64));
            target = fallback_target.map(str::to_string);
        } else if val_68 == 1 {
            data_type = "BIT".into();
            dimension = 0;
            bit_number = Some(field(0x64));
            target = offset60_to_name.get(&field(0x60)).cloned();
        }
    }

    let mut description = None;
    if let Some(member_ref) = u32_at(&obj.record, 14) {
        if member_ref != 0 {
            let key = r.comment_key();
            if let Some(c) = db
                .comments
                .iter()
                .find(|c| c.parent == key && c.member_ref == member_ref)
            {
                if !c.text.is_empty() {
                    description = Some(c.text.clone());
                }
            }
        }
    }

    Ok(Some(Member {
        name,
        data_type,
        dimension,
        radix,
        hidden,
        target,
        bit_number,
        external_access,
        description,
    }))
}

/// Python's `DataTypeBuilder.build`.
pub fn build_data_type(db: &Db, object_id: u32) -> Result<Option<DataType>> {
    let Some(obj) = db.get(object_id) else {
        return Ok(None);
    };
    let name = obj.name.clone();
    let Ok(r) = Rx::parse(&obj.record) else {
        return Ok(Some(DataType {
            name,
            family: "NoFamily".into(),
            class: "User".into(),
            members: vec![],
            description: None,
        }));
    };
    let word = |id| {
        r.attr(id)
            .filter(|v| v.len() == 4)
            .and_then(|v| u32_at(v, 0))
            .unwrap_or(0)
    };
    let family = if word(0x6C) == 1 {
        "StringFamily"
    } else {
        "NoFamily"
    };
    let built_in = word(0x67);
    let module_defined = word(0x69);
    let mut class = "User";
    if module_defined > 0 {
        class = "IO";
    }
    if built_in & 0x03 != 0 {
        class = "ProductDefined";
    }

    let mut members = Vec::new();
    let collections: Vec<_> = db.children(object_id).collect();
    if let [collection] = collections[..] {
        let mut children: Vec<_> = db.children(collection.object_id).collect();
        children.sort_by_key(|c| c.seq_number);

        let mut offset60_to_name = HashMap::new();
        for (i, child) in children.iter().enumerate() {
            let Some(rec) = r.attr(0x6E + i as u32) else {
                break;
            };
            if rec.len() >= 0x70 {
                let target_key = u32_at(rec, 0x6C).unwrap_or(0);
                let val_68 = u32_at(rec, 0x68).unwrap_or(0);
                if target_key == 0xFFFF_FFFF && val_68 == 0x800 {
                    offset60_to_name.insert(u32_at(rec, 0x60).unwrap_or(0), child.name.clone());
                }
            }
        }

        let mut last_hidden: Option<String> = None;
        for (i, child) in children.iter().enumerate() {
            let Some(rec) = r.attr(0x6E + i as u32) else {
                break;
            };
            if rec.len() >= 0x74 && u32_at(rec, 0x70).unwrap_or(0) != 0 {
                last_hidden = Some(child.name.clone());
            }
            if let Ok(Some(m)) = build_member(
                db,
                child.object_id,
                rec,
                &offset60_to_name,
                last_hidden.as_deref(),
            ) {
                members.push(m);
            }
        }
    }

    let key = r.comment_key();
    let description = db
        .comments
        .iter()
        .find(|c| c.parent == key && c.member_ref == 0)
        .filter(|c| !c.text.is_empty())
        .map(|c| c.text.clone());

    Ok(Some(DataType {
        name,
        family: family.into(),
        class: class.into(),
        members,
        description,
    }))
}
