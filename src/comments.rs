//! Descriptions and comments from `Comments.Dat`.
//!
//! Each 0xFAFA record is a u32 length, a 10-byte header (sequence number,
//! record type, sub-record length, parent id) and a body whose layout depends
//! on the record type. Types 1 and 2 hold an ASCII string, types 3, 4, 0x0D and
//! 0x0E a UTF-16 tag reference plus a string, types 0x17 and 0x19 controller
//! strings, and type 0x0C "UDI" metadata such as an AOI's revision note.
//! Records that don't decode are skipped, as hutcheb/acd skips them.
//!
//! Ported from `acd/record/comments.py` and `FAFA_Comments.ksy` in
//! hutcheb/acd.

use crate::dat::{Record, Tag};

/// One decoded comment record. Field names follow hutcheb/acd's `comments`
/// table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub seq_number: u16,
    pub sub_record_length: u16,
    pub object_id: u32,
    pub text: String,
    pub record_type: u16,
    pub parent: u32,
    /// The tag or member the comment is attached to (types 3, 4, 0x0D, 0x0E),
    /// `"__REVISION_NOTE__"` for an AOI revision note, else empty.
    pub tag_reference: String,
    /// Nonzero for rung comments (types 1 and 2).
    pub rung_content: u32,
    /// Nonzero for descriptions of a member rather than the object itself.
    pub member_ref: u32,
}

/// Marks an AOI revision note in [`Comment::tag_reference`].
pub const REVISION_NOTE: &str = "__REVISION_NOTE__";

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// A NUL-terminated UTF-8 string at `at`; `None` if it has no terminator or
/// isn't UTF-8. Returns the string and the position after the NUL.
fn strz(b: &[u8], at: usize) -> Option<(String, usize)> {
    let rest = b.get(at..)?;
    let end = rest.iter().position(|c| *c == 0)?;
    let s = std::str::from_utf8(&rest[..end]).ok()?;
    Some((s.to_string(), at + end + 1))
}

/// A NUL-terminated UTF-16LE string at `at`, strict like Kaitai's.
fn strz_utf16(b: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut units = Vec::new();
    loop {
        let u = u16_at(b, at)?;
        at += 2;
        if u == 0 {
            break;
        }
        units.push(u);
    }
    Some((String::from_utf16(&units).ok()?, at))
}

/// The text of a type 0x0C record: a UTF-16 UDI type at 16, NUL padding, then
/// a NUL-terminated string. Only UDI_HISTORY (the revision note) is kept.
fn udi_history(body: &[u8]) -> Option<String> {
    if body.len() < 20 {
        return None;
    }
    let mut pos = 16;
    let mut kind = String::new();
    while pos + 1 < body.len() {
        let u = u16::from_le_bytes([body[pos], body[pos + 1]]);
        if u == 0 {
            break;
        }
        kind.push(char::from_u32(u32::from(u)).unwrap_or('\u{FFFD}'));
        pos += 2;
    }
    pos += 2;
    while pos < body.len() && body[pos] == 0 {
        pos += 1;
    }
    let end = pos + body.get(pos..)?.iter().position(|c| *c == 0)?;
    if end <= pos || kind != "UDI_HISTORY" {
        return None;
    }
    Some(String::from_utf8_lossy(&body[pos..end]).into_owned())
}

impl Comment {
    /// Decode one record, or `None` if it isn't a comment hutcheb/acd keeps.
    pub fn parse(record: &Record<'_>) -> Option<Self> {
        if record.tag != Tag::Fafa {
            return None;
        }
        let raw = record.body;
        let record_length = u32_at(raw, 0)? as usize;
        let header = raw.get(4..14)?;
        let seq_number = u16_at(header, 0)?;
        let record_type = u16_at(header, 2)?;
        let sub_record_length = u16_at(header, 4)?;
        let parent = u32_at(header, 6)?;
        let body = raw.get(14..14 + record_length.checked_sub(10)?)?;
        let base = |object_id, text, tag_reference, rung_content, member_ref| Comment {
            seq_number,
            sub_record_length,
            object_id,
            text,
            record_type,
            parent,
            tag_reference,
            rung_content,
            member_ref,
        };
        match record_type {
            0x01 | 0x02 => {
                let object_id = u32_at(body, 13)?;
                let (text, _) = strz(body, 30)?;
                Some(base(
                    object_id,
                    text,
                    String::new(),
                    u32_at(body, 4)?,
                    u32_at(body, 0)?,
                ))
            }
            0x03 | 0x04 | 0x0D | 0x0E => {
                let object_id = u32_at(body, 8)?;
                u16_at(body, 16)?;
                let (tag, after) = strz_utf16(body, 18)?;
                let (text, _) = strz(body, after + 12)?;
                Some(base(object_id, text, tag, 0, 0))
            }
            0x17 | 0x19 => {
                let object_id = u32_at(body, 8)?;
                let (_, after) = strz_utf16(body, 16)?;
                let (text, _) = strz(body, after + 12)?;
                Some(base(object_id, text, String::new(), 0, 0))
            }
            0x0C => Some(base(1, udi_history(body)?, REVISION_NOTE.into(), 0, 0)),
            _ => None,
        }
    }
}
