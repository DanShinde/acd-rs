//! Records of `Comps.Dat`, the project's object tree.
//!
//! Each 0xFAFA or 0xFDFD record holds one object: its id, its parent's id, a
//! name of up to 62 UTF-16 code units, a sequence number, a record type and a
//! payload (the object's attributes, decoded elsewhere). Other record tags
//! carry no object.
//!
//! Ported from `acd/record/comps.py` and the `FAFA_Comps.ksy` /
//! `FDFD_Comps.ksy` specs in hutcheb/acd, including its handling of the v20
//! layout and of deleted objects.

use std::collections::HashMap;

use crate::dat::{Dat, Record, Tag};
use crate::error::{Error, Result};

/// One object in the Comps tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comp<'a> {
    pub object_id: u32,
    pub parent_id: u32,
    pub name: String,
    pub seq_number: u16,
    pub record_type: u16,
    pub payload: &'a [u8],
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// A NUL-terminated UTF-16LE name inside `field`.
fn utf16z(field: &[u8]) -> String {
    let units: Vec<u16> = field
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn get<'a>(raw: &'a [u8], from: usize, to: usize) -> Result<&'a [u8]> {
    raw.get(from..to).ok_or_else(|| {
        Error::Malformed(format!(
            "Comps payload {from}..{to} is outside its record ({})",
            raw.len()
        ))
    })
}

impl<'a> Comp<'a> {
    /// Decode one `Comps.Dat` record. `Ok(None)` for records that carry no
    /// object (other tags, and deleted objects of the v20 layout).
    pub fn parse(record: &Record<'a>) -> Result<Option<Self>> {
        let raw = record.body;
        let short = || Error::Malformed(format!("Comps record at {} is truncated", record.offset));
        let len_record = raw.len() + 6;
        match record.tag {
            Tag::Fafa | Tag::Fdfd => {}
            _ => return Ok(None),
        }
        // The v20 layout leaves out the reserved word at 0x0C, so a nonzero
        // value there is the object id and everything after moves 4 bytes up.
        let legacy = u32_at(raw, 0x0C).ok_or_else(short)? != 0;
        if legacy {
            let object_id = u32_at(raw, 0x0C).ok_or_else(short)?;
            let parent_id = u32_at(raw, 0x10).ok_or_else(short)?;
            if object_id == 0xFFFF_FFFF {
                // Rockwell's "no object": a deleted record left behind.
                return Ok(None);
            }
            let name = utf16z(get(raw, 0x14, 0x90)?);
            let seq_offset = if record.tag == Tag::Fafa { 0x08 } else { 0x04 };
            let seq_number = u16_at(raw, seq_offset).ok_or_else(short)?;
            let record_type = u16_at(raw, 0x0A).ok_or_else(short)?;
            let (start, end) = if record.tag == Tag::Fafa {
                let mut end = u32_at(raw, 0).ok_or_else(short)? as usize;
                // Legacy FAFA lengths stop 4 bytes short; keep the trailer
                // when it is exactly there (always for the Region Map).
                if (name == "Region Map" && end + 4 <= raw.len()) || end + 4 == raw.len() {
                    end += 4;
                }
                (0x90, end)
            } else {
                (0x97, len_record - 8)
            };
            if end < start || end > raw.len() {
                return Err(Error::Malformed(format!(
                    "legacy Comps record at {} has an invalid length",
                    record.offset
                )));
            }
            return Ok(Some(Comp {
                object_id,
                parent_id,
                name,
                seq_number,
                record_type,
                payload: &raw[start..end],
            }));
        }
        let (header, payload) = if record.tag == Tag::Fafa {
            let record_length = u32_at(raw, 0).ok_or_else(short)? as usize;
            (get(raw, 4, 148)?, get(raw, 148, record_length)?)
        } else {
            let end = len_record.checked_sub(8).ok_or_else(short)?;
            (get(raw, 0, 155)?, get(raw, 155, end)?)
        };
        // Field positions inside the header differ between the two tags.
        let (seq, kind, id, parent, name) = if record.tag == Tag::Fafa {
            (0x04, 0x06, 0x0C, 0x10, 0x14)
        } else {
            (0x04, 0x0A, 0x10, 0x14, 0x18)
        };
        Ok(Some(Comp {
            object_id: u32_at(header, id).ok_or_else(short)?,
            parent_id: u32_at(header, parent).ok_or_else(short)?,
            name: utf16z(get(header, name, (name + 124).min(header.len()))?),
            seq_number: u16_at(header, seq).ok_or_else(short)?,
            record_type: u16_at(header, kind).ok_or_else(short)?,
            payload,
        }))
    }
}

/// Every object of a `Comps.Dat`, one per object id. When an id appears more
/// than once the record with the largest payload wins, as in hutcheb/acd: the
/// smaller copies are partial.
pub fn objects<'a>(dat: &Dat<'a>) -> Result<HashMap<u32, Comp<'a>>> {
    let mut out: HashMap<u32, Comp<'a>> = HashMap::new();
    for record in &dat.records {
        let Some(comp) = Comp::parse(record)? else {
            continue;
        };
        match out.get(&comp.object_id) {
            Some(have) if have.payload.len() >= comp.payload.len() => {}
            _ => {
                out.insert(comp.object_id, comp);
            }
        }
    }
    Ok(out)
}
