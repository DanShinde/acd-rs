//! Programs, routines and tasks.
//!
//! Ported from `RoutineBuilder`, `ProgramBuilder`, `_program_schedule_id`
//! and `TaskBuilder` in hutcheb/acd's `acd/l5x/elements.py`.

use std::collections::HashMap;

use super::model::{Program, Routine, Task};
use super::notes::Notes;
use super::tags::build_tag;
use super::{u16_at, u32_at};
use crate::db::Db;
use crate::error::{Error, Result};
use crate::rx::Rx;

fn bad(msg: impl Into<String>) -> Error {
    Error::Malformed(msg.into())
}

pub fn routine_type_enum(i: u16) -> &'static str {
    match i {
        0 => "TypeLess",
        1 => "RLL",
        2 => "FBD",
        3 => "SFC",
        4 => "ST",
        5 => "External",
        6 => "Encrypted",
        _ => "Typeless",
    }
}

/// Replace `&<8 lower-case hex digits>:` object references with names.
fn resolve_amp_refs(text: &str, db: &Db) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let cand = &rest[i + 1..];
        let hex = cand.get(..8).filter(|h| {
            h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
        let name = match (hex, cand.as_bytes().get(8)) {
            (Some(h), Some(b':')) => u32::from_str_radix(h, 16).ok().and_then(|id| db.get(id)),
            _ => None,
        };
        match name {
            Some(o) => {
                out.push_str(&o.name);
                out.push(':');
                rest = &cand[9..];
            }
            None => {
                out.push('&');
                rest = cand;
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn build_routine(db: &Db, object_id: u32, notes: &mut Notes) -> Result<Routine> {
    let obj = db
        .get(object_id)
        .ok_or_else(|| bad(format!("no routine {object_id}")))?;
    let name = obj.name.clone();
    let Ok(r) = Rx::parse(&obj.record) else {
        return Ok(Routine {
            name,
            kind: String::new(),
            rungs: vec![],
            rung_ids: vec![],
            rung_comments: HashMap::new(),
        });
    };
    let mut kind = routine_type_enum(
        u16_at(r.record_buffer, 0x30).ok_or_else(|| bad("routine record is truncated"))?,
    );

    // region_map rows of this routine joined to their rung text, sorted by
    // the "unknown" field.
    let mut entries: Vec<_> = db
        .region_map
        .iter()
        .filter(|e| e.parent_id == object_id)
        .collect();
    entries.sort_by_key(|e| e.unknown);
    let mut rung_ids = Vec::new();
    let mut rungs = Vec::new();
    for e in entries {
        let Some(id) = e.object_id else { continue };
        for rung in db.rungs.iter().filter(|r| r.object_id == id) {
            rung_ids.push(id);
            rungs.push(resolve_amp_refs(&rung.text, db));
        }
    }

    let key = r.comment_key();
    let mut rung_comments = HashMap::new();
    for c in db
        .comments
        .iter()
        .filter(|c| c.parent == key && c.record_type == 1 && c.rung_content != 0)
    {
        if c.object_id >= 1 && !c.text.is_empty() {
            rung_comments
                .entry((c.object_id - 1) as usize)
                .or_insert_with(|| c.text.clone());
        }
    }

    if kind == "TypeLess" && !rungs.is_empty() {
        kind = "RLL";
        notes.warn_grouped(
            "Routines with no readable type but with ladder rungs, exported as RLL",
            &name,
        );
    }
    Ok(Routine {
        name,
        kind: kind.into(),
        rungs,
        rung_ids,
        rung_comments,
    })
}

fn required_collection(
    db: &Db,
    program: &str,
    program_id: u32,
    record_type: u16,
    name: &str,
) -> Result<u32> {
    let rows: Vec<_> = db.children_named(program_id, name).collect();
    let context =
        format!("program '{program}' (object_id={program_id}, record_type={record_type})");
    match rows[..] {
        [c] => Ok(c.object_id),
        [] => Err(bad(format!("{context} is missing required {name}"))),
        _ => Err(bad(format!("{context} has multiple {name} children"))),
    }
}

pub fn build_program(
    db: &Db,
    object_id: u32,
    redundancy_enabled: bool,
    notes: &mut Notes,
) -> Result<Program> {
    let obj = db
        .get(object_id)
        .ok_or_else(|| bad(format!("program object_id={object_id} was not found")))?;
    let r = Rx::parse(&obj.record)?;
    let name_of = |attr: u32| {
        r.attr(attr)
            .filter(|v| v.len() >= 4)
            .and_then(|v| u32_at(v, 0))
            .filter(|id| *id != 0)
            .and_then(|id| db.get(id))
            .map(|o| o.name.clone())
    };
    let main_routine_name = name_of(0x12D);
    let fault_routine_name = name_of(0x66);
    let ext01 = r.attr(0x01).unwrap_or(&[]);
    let disabled = ext01.len() >= 0x28 && u32_at(ext01, 0x24) != Some(0);

    let coll = required_collection(
        db,
        &obj.name,
        object_id,
        obj.record_type,
        "RxRoutineCollection",
    )?;
    let mut routines = Vec::new();
    for child in db.children(coll) {
        routines.push(build_routine(db, child.object_id, notes)?);
    }
    let tag_coll =
        required_collection(db, &obj.name, object_id, obj.record_type, "RxTagCollection")?;
    let mut tags = Vec::new();
    for child in db.children(tag_coll) {
        match build_tag(db, child.object_id, notes)? {
            Ok(t) => tags.push(t),
            Err(e) => return Err(bad(e)),
        }
    }
    Ok(Program {
        name: obj.name.clone(),
        test_edits: "false".into(),
        main_routine_name,
        fault_routine_name,
        disabled: (if disabled { "true" } else { "false" }).into(),
        synchronize_redundancy_data_after_execution: redundancy_enabled.then(|| "true".to_string()),
        use_as_folder: "false".into(),
        tags,
        routines,
    })
}

/// The id tasks use to name a program: the Rx comment id, or a field of
/// attribute 0x01 in legacy records.
pub fn program_schedule_id(record: &[u8]) -> Result<u32> {
    let r = Rx::parse(record)?;
    if r.legacy {
        let m = r.attribute(0x01).unwrap_or(&[]);
        if m.len() < 271 {
            return Err(bad("Program record does not contain a schedule ID"));
        }
        return Ok(u32_at(m, 267).unwrap_or(0));
    }
    Ok(r.comment_id as u32)
}

pub fn build_task(db: &Db, object_id: u32, programs: &HashMap<u32, String>) -> Result<Task> {
    let obj = db
        .get(object_id)
        .ok_or_else(|| bad(format!("no task {object_id}")))?;
    let record = &obj.record;
    let parsed;
    let (data, rate_at, type_at, prio_at, wd_at, disable_update, prog_at): (
        &[u8],
        usize,
        usize,
        usize,
        usize,
        u8,
        usize,
    ) = if record.len() > 0x112E {
        (record, 0x106C, 0x10F6, 0x10F8, 0x110A, record[0x112E], 0x5A)
    } else {
        parsed = Rx::parse(record)?;
        let d = parsed.attr(0x01).unwrap_or(&[]);
        if d.len() < 806 {
            return Err(bad("Task record does not contain configuration data"));
        }
        (d, 514, 652, 654, 802, 0, 0)
    };
    let rate_us = u32_at(data, rate_at).unwrap_or(0);
    let type_val = u16_at(data, type_at).unwrap_or(0);
    let priority = u16_at(data, prio_at).unwrap_or(0);
    let watchdog_us = u32_at(data, wd_at).unwrap_or(0);
    let kind = match type_val {
        1 => "EVENT",
        4 => "CONTINUOUS",
        _ => "PERIODIC",
    };
    let count = u16_at(data, prog_at).ok_or_else(|| bad("task record is truncated"))? as usize;
    if count > (rate_at - prog_at - 2) / 4 {
        return Err(bad("Task record contains too many scheduled programs"));
    }
    let mut scheduled = Vec::new();
    for i in 0..count {
        let cid =
            u32_at(data, prog_at + 2 + i * 4).ok_or_else(|| bad("task record is truncated"))?;
        if let Some(p) = programs.get(&cid).filter(|p| !p.is_empty()) {
            scheduled.push(p.clone());
        }
    }
    Ok(Task {
        name: obj.name.clone(),
        kind: kind.into(),
        rate: (kind != "CONTINUOUS").then(|| (rate_us / 1000).to_string()),
        priority: priority.to_string(),
        watchdog: (watchdog_us / 1000).to_string(),
        disable_update_outputs: (if disable_update != 0 { "true" } else { "false" }).into(),
        inhibit_task: "false".into(),
        event_info: (kind == "EVENT")
            .then(|| ("EVENT Instruction Only".to_string(), "false".to_string())),
        scheduled_programs: scheduled,
    })
}

#[cfg(test)]
mod tests {
    // Ported from hutcheb/acd's test/test_rx.py.
    use super::*;
    use crate::testutil::*;

    #[test]
    fn legacy_program_schedule_id_and_task() {
        let schedule_id = 0x2420u32;
        let mut m = metadata("MainProgram", 0xC4, [0; 3]);
        put32(&mut m, 267, schedule_id);
        let program = legacy(0x68, 0, 1, 0, &[(0x01, m)]);
        assert_eq!(program_schedule_id(&program).unwrap(), schedule_id);

        let mut d = vec![0u8; 806];
        put16(&mut d, 0, 1);
        put32(&mut d, 2, schedule_id);
        put32(&mut d, 514, 10_000);
        put16(&mut d, 652, 2);
        put16(&mut d, 654, 5);
        put32(&mut d, 802, 500_000);
        let db = Db::from_objects(vec![obj(
            100,
            "MainTask",
            legacy(0x70, 0, 1, 0, &[(0x01, d)]),
        )]);
        let t = build_task(
            &db,
            100,
            &HashMap::from([(schedule_id, "MainProgram".to_string())]),
        )
        .unwrap();
        assert_eq!(t.kind, "PERIODIC");
        assert_eq!(t.rate.as_deref(), Some("10"));
        assert_eq!(t.priority, "5");
        assert_eq!(t.watchdog, "500");
        assert_eq!(t.scheduled_programs, ["MainProgram"]);
    }

    #[test]
    fn legacy_task_rejects_excess_program_count() {
        let mut d = vec![0u8; 806];
        put16(&mut d, 0, 129);
        let db = Db::from_objects(vec![obj(
            100,
            "MainTask",
            legacy(0x70, 0, 1, 0, &[(0x01, d)]),
        )]);
        let e = build_task(&db, 100, &HashMap::new()).unwrap_err();
        assert!(e.to_string().contains("too many scheduled programs"));
    }

    #[test]
    fn amp_references_resolve_to_names() {
        let db = Db::from_objects(vec![obj(0x0a0b0c0d, "Motor", vec![])]);
        assert_eq!(
            resolve_amp_refs("XIC(&0a0b0c0d:I.Data) &zz &0A0B0C0D:", &db),
            "XIC(Motor:I.Data) &zz &0A0B0C0D:"
        );
    }
}
