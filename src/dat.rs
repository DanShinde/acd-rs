//! The `.Dat` record databases inside an ACD (Comps, SbRegion, Comments,
//! Nameless, ...).
//!
//! A 24-byte header (format type, a blank word, file length, position of the
//! first record, a blank word, the number of 0xFAFA records) is followed by
//! padding up to the first record. From there the file is a run of records,
//! each a u16 tag (0xFAFA, 0xFDFD, 0xFEFE or 0xFBBF), a u32 length that counts
//! the 6 bytes of tag and length, and the body.
//!
//! Ported from `resources/templates/Dat/Dat.ksy` and `acd/generated/dat.py` in
//! hutcheb/acd.

use crate::error::{Error, Result};

/// Record tags seen in `.Dat` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tag {
    Fafa,
    Fdfd,
    Fefe,
    Fbbf,
}

impl Tag {
    fn from_u16(v: u16) -> Option<Self> {
        match v {
            0xFAFA => Some(Tag::Fafa),
            0xFDFD => Some(Tag::Fdfd),
            0xFEFE => Some(Tag::Fefe),
            0xFBBF => Some(Tag::Fbbf),
            _ => None,
        }
    }

    /// The tag as stored in the file.
    pub fn value(self) -> u16 {
        match self {
            Tag::Fafa => 0xFAFA,
            Tag::Fdfd => 0xFDFD,
            Tag::Fefe => 0xFEFE,
            Tag::Fbbf => 0xFBBF,
        }
    }
}

/// The fixed header of a `.Dat` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub format_type: u32,
    pub file_length: u32,
    pub first_record_position: u32,
    pub number_records_fafa: u32,
}

/// One record. `body` is what hutcheb/acd calls `record_buffer`: for 0xFEFE
/// records it starts after the 16-byte sub-header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record<'a> {
    pub tag: Tag,
    /// Offset of the record's tag in the file.
    pub offset: usize,
    pub body: &'a [u8],
}

/// A parsed `.Dat` file borrowing the bytes it was read from.
#[derive(Debug, Clone)]
pub struct Dat<'a> {
    pub header: Header,
    pub records: Vec<Record<'a>>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

impl<'a> Dat<'a> {
    /// Parse a `.Dat` file.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        let short = || Error::Malformed("Dat header is truncated".into());
        let header = Header {
            format_type: u32_at(bytes, 0).ok_or_else(short)?,
            file_length: u32_at(bytes, 8).ok_or_else(short)?,
            first_record_position: u32_at(bytes, 12).ok_or_else(short)?,
            number_records_fafa: u32_at(bytes, 20).ok_or_else(short)?,
        };
        let start = header.first_record_position as usize;
        // Same span as the Python reader: file_length - first_record_position + 1.
        let end = (header.file_length as usize + 1).min(bytes.len());
        if start < 24 || start > end {
            return Err(Error::Malformed(format!(
                "first record at {start} is outside the file (end {end})"
            )));
        }
        let mut records = Vec::new();
        let mut at = start;
        while at < end {
            let bad = |what: &str| Error::Malformed(format!("record at {at}: {what}"));
            let raw_tag = u16_at(bytes, at)
                .filter(|_| at + 6 <= end)
                .ok_or_else(|| bad("truncated"))?;
            let tag = Tag::from_u16(raw_tag)
                .ok_or_else(|| bad(&format!("unknown tag {raw_tag:#06X}")))?;
            let len = u32_at(bytes, at + 2).ok_or_else(|| bad("truncated"))? as usize;
            if len < 6 || at + len > end {
                return Err(bad(&format!("length {len} does not fit")));
            }
            let body = &bytes[at + 6..at + len];
            let body = if tag == Tag::Fefe {
                let n = u32_at(body, 0).ok_or_else(|| bad("FEFE header truncated"))? as usize;
                body.get(16..16 + n)
                    .ok_or_else(|| bad("FEFE buffer past record"))?
            } else {
                body
            };
            records.push(Record {
                tag,
                offset: at,
                body,
            });
            at += len;
        }
        Ok(Self { header, records })
    }
}
