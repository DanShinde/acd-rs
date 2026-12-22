//! Add-On Instruction definitions.
//!
//! Ported from `ParameterBuilder`, `LocalTagBuilder`, `_parse_aoi_nameless`
//! and `AoiBuilder` in hutcheb/acd's `acd/l5x/elements.py`.

use super::model::{Aoi, LocalTag, Parameter, Routine};
use super::notes::Notes;
use super::programs::build_routine;
use super::{external_access_enum, radix_enum, u16_at, u32_at};
use crate::db::Db;
use crate::error::{Error, Result};
use crate::rx::Rx;

fn bad(msg: &str) -> Error {
    Error::Malformed(msg.into())
}

fn usage_flags(ext01: &[u8]) -> u8 {
    ext01.get(0x20E).copied().unwrap_or(0)
}

fn tag_data_type(db: &Db, raw: &[u8]) -> String {
    if raw.len() < 0x2E {
        return String::new();
    }
    u32_at(raw, 0x2A)
        .and_then(|id| db.get(id))
        .map(|o| o.name.clone())
        .unwrap_or_default()
}

fn dims(raw: &[u8]) -> Option<String> {
    u32_at(raw, 0x1A).filter(|d| *d != 0).map(|d| d.to_string())
}

fn member_description(db: &Db, raw: &[u8], r: &Rx<'_>) -> Option<String> {
    let member_ref = u32_at(raw, 14).filter(|m| *m != 0)?;
    let key = r.comment_key();
    db.comments
        .iter()
        .find(|c| c.parent == key && c.member_ref == member_ref)
        .filter(|c| !c.text.is_empty())
        .map(|c| c.text.clone())
}

fn build_parameter(db: &Db, object_id: u32) -> Option<Parameter> {
    let obj = db.get(object_id)?;
    let raw = &obj.record;
    let name = obj.name.clone();
    let data_type = tag_data_type(db, raw);
    let dimensions = dims(raw);
    let Ok(r) = Rx::parse(raw) else {
        return Some(Parameter {
            name,
            tag_type: "Base".into(),
            data_type,
            usage: "Input".into(),
            radix: None,
            required: "false".into(),
            visible: "false".into(),
            external_access: Some("Read/Write".into()),
            constant: None,
            dimensions,
            description: None,
        });
    };
    let ext01 = r.attr(0x01).unwrap_or(&[]);
    let flags = usage_flags(ext01);
    let usage = match flags & 0x0C {
        0x04 => "Input",
        0x08 => "Output",
        _ => "InOut",
    };
    let (external_access, constant) = if usage == "InOut" {
        (None, (data_type != "MESSAGE").then(|| "false".to_string()))
    } else if ext01.len() > 0x21F {
        (
            Some(external_access_enum(u16_at(ext01, 0x21E).unwrap_or(0) as u32).to_string()),
            None,
        )
    } else {
        (Some("Read/Write".to_string()), None)
    };
    let radix = if data_type.is_empty() || ext01.len() <= 0x20F {
        None
    } else {
        let i = ext01[0x20F] >> 4;
        (i != 0).then(|| radix_enum(i as u32).to_string())
    };
    let description = member_description(db, raw, &r);
    Some(Parameter {
        name,
        tag_type: "Base".into(),
        data_type,
        usage: usage.into(),
        radix,
        required: (if flags & 0x20 != 0 { "true" } else { "false" }).into(),
        visible: (if flags & 0x40 != 0 { "true" } else { "false" }).into(),
        external_access,
        constant,
        dimensions,
        description,
    })
}

fn build_local_tag(db: &Db, object_id: u32) -> Option<LocalTag> {
    let obj = db.get(object_id)?;
    let raw = &obj.record;
    let name = obj.name.clone();
    let data_type = tag_data_type(db, raw);
    let dimensions = dims(raw);
    let Ok(r) = Rx::parse(raw) else {
        return Some(LocalTag {
            name,
            data_type,
            dimensions,
            radix: None,
            external_access: "Read/Write".into(),
            description: None,
        });
    };
    let ext01 = r.attr(0x01).unwrap_or(&[]);
    let external_access = if ext01.len() > 0x21F {
        external_access_enum(u16_at(ext01, 0x21E).unwrap_or(0) as u32).to_string()
    } else {
        "Read/Write".to_string()
    };
    let radix = if ext01.len() > 0x20F {
        let i = ext01[0x20F] >> 4;
        (i != 0).then(|| radix_enum(i as u32).to_string())
    } else {
        None
    };
    let description = member_description(db, raw, &r);
    Some(LocalTag {
        name,
        data_type,
        dimensions,
        radix,
        external_access,
        description,
    })
}

/// One "FF FE FF len utf16" string; ("", offset) when there is none.
fn fffeff(data: &[u8], at: usize) -> Result<(String, usize)> {
    if at + 3 > data.len() || data[at..at + 3] != [0xFF, 0xFE, 0xFF] {
        return Ok((String::new(), at));
    }
    let len = *data
        .get(at + 3)
        .ok_or_else(|| bad("AOI metadata string is truncated"))? as usize;
    let end = (at + 4 + len * 2).min(data.len());
    let units: Vec<u16> = data[(at + 4).min(end)..end]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)]))
        .collect();
    let mut s = String::from_utf16_lossy(&units);
    if (end - (at + 4).min(end)) % 2 == 1 {
        // Python's errors="replace" turns a dangling byte into one U+FFFD.
        s.pop();
        s.push('\u{FFFD}');
    }
    Ok((s, at + 4 + len * 2))
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// A Windows FILETIME as `YYYY-MM-DDTHH:MM:SS.mmmZ`, or "" when empty or
/// past year 9999.
pub fn filetime_to_iso(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    let us = (ft / 10) as i64;
    // 1601-01-01 is 134774 days before 1970-01-01.
    let days = us.div_euclid(86_400_000_000) - 134_774;
    let rem = us.rem_euclid(86_400_000_000);
    let (y, mo, d) = civil(days);
    if y > 9999 {
        return String::new();
    }
    let secs = rem / 1_000_000;
    let ms = (rem % 1_000_000) / 1000;
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

#[derive(Default)]
struct Meta {
    created_by: String,
    created_date: String,
    edited_by: String,
    edited_date: String,
    software_revision: String,
    revision_extension: Option<String>,
}

fn u64_at(b: &[u8], at: usize) -> Result<u64> {
    b.get(at..at + 8)
        .map(|s| u64::from_le_bytes(s.try_into().unwrap_or([0; 8])))
        .ok_or_else(|| bad("AOI metadata date is truncated"))
}

fn parse_nameless(data: &[u8]) -> Result<Meta> {
    let mut m = Meta::default();
    let mut at = 0x1A;
    for _ in 0..3 {
        at = fffeff(data, at)?.1;
    }
    at += 8 + 2;
    (m.created_by, at) = fffeff(data, at)?;
    at = fffeff(data, at)?.1;
    at += 4;
    at = fffeff(data, at)?.1;
    m.created_date = filetime_to_iso(u64_at(data, at)?);
    at += 8;
    (m.edited_by, at) = fffeff(data, at)?;
    (m.software_revision, at) = fffeff(data, at)?;
    at += 4;
    let (ext, _) = fffeff(data, at)?;
    m.revision_extension = (!ext.is_empty()).then_some(ext);
    m.edited_date = filetime_to_iso(u64_at(data, data.len() - 8)?);
    Ok(m)
}

pub fn build_aoi(db: &Db, object_id: u32, notes: &mut Notes) -> Result<Aoi> {
    let obj = db
        .get(object_id)
        .ok_or_else(|| bad("AOI object is missing"))?;
    let rec = &obj.record;
    let name = obj.name.clone();
    let parsed = Rx::parse(rec).ok();
    let (major, minor) = match &parsed {
        Some(r) => {
            let e = r.attr(0x01).unwrap_or(&[]);
            (
                if e.len() > 0x1B {
                    u16_at(e, 0x1A).unwrap_or(1)
                } else {
                    1
                },
                if e.len() > 0x1D {
                    u16_at(e, 0x1C).unwrap_or(0)
                } else {
                    0
                },
            )
        }
        None => (1, 0),
    };
    let vlen = if rec.len() > 0xA8 {
        u16_at(rec, 0xA6).unwrap_or(0) as usize
    } else {
        0
    };
    let vendor = (vlen > 0).then(|| {
        let end = (0xA8 + vlen).min(rec.len());
        String::from_utf8_lossy(&rec[0xA8..end]).into_owned()
    });

    // The longest Nameless record that names this AOI; the first on a tie.
    let mut best: Option<&[u8]> = None;
    for n in db.nameless.iter().filter(|n| n.identifier == object_id) {
        if best.map_or(true, |b| n.record.len() > b.len()) {
            best = Some(&n.record);
        }
    }
    let meta = match best {
        Some(b) if b.len() > 50 => parse_nameless(b)?,
        _ => Meta::default(),
    };

    let mut parameters = Vec::new();
    let mut local_tags = Vec::new();
    if let Some(coll) = db.children_named(object_id, "RxTagCollection").next() {
        let mut children: Vec<_> = db
            .children(coll.object_id)
            .filter(|c| c.record_type != 512)
            .collect();
        children.sort_by_key(|c| c.seq_number);
        for c in children {
            let is_param = Rx::parse(&c.record)
                .map(|r| usage_flags(r.attr(0x01).unwrap_or(&[])) & 0x0C != 0)
                .unwrap_or(false);
            if is_param {
                parameters.extend(build_parameter(db, c.object_id));
            } else {
                local_tags.extend(build_local_tag(db, c.object_id));
            }
        }
    }

    let mut routines: Vec<Routine> = Vec::new();
    if let Some(coll) = db.children_named(object_id, "RxRoutineCollection").next() {
        for c in db.children(coll.object_id) {
            if let Ok(r) = build_routine(db, c.object_id, notes) {
                routines.push(r);
            }
        }
    }

    let mut description = None;
    let mut revision_note = String::new();
    if let Some(r) = &parsed {
        let key = r.comment_key();
        description = db
            .comments
            .iter()
            .find(|c| c.parent == key && c.member_ref == 0)
            .filter(|c| !c.text.is_empty())
            .map(|c| c.text.clone());
        if let Some(c) = db
            .comments
            .iter()
            .find(|c| c.parent == key && c.tag_reference == crate::comments::REVISION_NOTE)
        {
            revision_note = c.text.clone();
        }
    }

    Ok(Aoi {
        name,
        revision: format!("{major}.{minor}"),
        revision_extension: meta.revision_extension,
        vendor,
        execute_prescan: "false".into(),
        execute_postscan: "false".into(),
        execute_enable_in_false: "false".into(),
        created_date: meta.created_date,
        created_by: meta.created_by,
        edited_date: meta.edited_date,
        edited_by: meta.edited_by,
        software_revision: meta.software_revision,
        parameters,
        local_tags,
        routines,
        description,
        revision_note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetimes() {
        assert_eq!(filetime_to_iso(0), "");
        // 2022-10-19T15:48:50.123Z
        let ft = (1_666_194_530_123u64 + 11_644_473_600_000) * 10_000;
        assert_eq!(filetime_to_iso(ft), "2022-10-19T15:48:50.123Z");
        assert_eq!(filetime_to_iso(u64::MAX), "");
    }
}
