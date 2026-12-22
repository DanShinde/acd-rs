//! Rung text from `SbRegion.Dat`.
//!
//! A 0xFAFA record holds a u32 length, a u16, the rung's object id (u32), a
//! 41-byte NUL-padded language name, then a u32 length and the text. Only
//! "Rung NT" and "REGION NT" records carry ladder text, as UTF-16LE with tag
//! references written as `@<hex object id>@`.
//!
//! Ported from `acd/record/sbregion.py` and `FAFA_SbRegion.ksy` in hutcheb/acd.

use std::collections::HashMap;

use crate::dat::{Record, Tag};
use crate::error::{Error, Result};

/// One rung's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rung {
    pub object_id: u32,
    pub text: String,
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Replace `@<hex id>@` references with object names. Like hutcheb/acd, the
/// references are collected first and replaced in order; replacing stops at
/// the first id that has no name.
pub fn resolve_references(text: &str, names: &HashMap<u32, String>) -> String {
    let mut refs = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('@') {
        let after = &rest[start + 1..];
        let len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        if after.as_bytes().get(len) == Some(&b'@') {
            refs.push(&after[..len]);
            rest = &after[len + 1..];
        } else {
            rest = after;
        }
    }
    let mut out = text.to_string();
    for r in refs {
        let Some(name) = u32::from_str_radix(r, 16)
            .ok()
            .and_then(|id| names.get(&id))
        else {
            break;
        };
        out = out.replace(&format!("@{r}@"), name);
    }
    out
}

impl Rung {
    /// Decode one record. `Ok(None)` for records that are not rung text.
    pub fn parse(record: &Record<'_>, names: &HashMap<u32, String>) -> Result<Option<Self>> {
        if record.tag != Tag::Fafa {
            return Ok(None);
        }
        let raw = record.body;
        let short =
            || Error::Malformed(format!("SbRegion record at {} is truncated", record.offset));
        let object_id = u32_at(raw, 6).ok_or_else(short)?;
        let lang = raw.get(10..51).ok_or_else(short)?;
        let lang = &lang[..lang.iter().position(|b| *b == 0).unwrap_or(lang.len())];
        if lang != b"Rung NT" && lang != b"REGION NT" {
            return Ok(None);
        }
        let len = u32_at(raw, 51).ok_or_else(short)? as usize;
        let buf = raw.get(55..55 + len).ok_or_else(short)?;
        let units: Vec<u16> = buf
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let text = String::from_utf16_lossy(&units);
        let text = text.trim_end_matches('\0');
        Ok(Some(Rung {
            object_id,
            text: resolve_references(text, names),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_resolve_in_order_and_stop_at_an_unknown_id() {
        let names = HashMap::from([(0x10, "Start".to_string()), (0x20, "Motor".to_string())]);
        assert_eq!(
            resolve_references("XIC(@10@)OTE(@20@);", &names),
            "XIC(Start)OTE(Motor);"
        );
        assert_eq!(
            resolve_references("XIC(@99@)OTE(@20@);", &names),
            "XIC(@99@)OTE(@20@);"
        );
        assert_eq!(resolve_references("a@b c@10@", &names), "a@b cStart");
    }
}
