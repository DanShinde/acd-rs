//! Records from `Nameless.Dat`.
//!
//! Only 0xFAFA records are kept. Each holds an identifier (u32 at 8) and the
//! object id it belongs to (u32 at 0x0C); the rest of the buffer is kept as
//! is for later decoding.
//!
//! Ported from `acd/record/nameless.py` in hutcheb/acd.

use crate::dat::{Record, Tag};

/// One Nameless record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nameless<'a> {
    pub object_id: u32,
    pub identifier: u32,
    pub buffer: &'a [u8],
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

impl<'a> Nameless<'a> {
    /// Decode one record. `None` for other record kinds and for buffers too
    /// short to hold both ids.
    pub fn parse(record: &Record<'a>) -> Option<Self> {
        if record.tag != Tag::Fafa {
            return None;
        }
        Some(Nameless {
            identifier: u32_at(record.body, 8)?,
            object_id: u32_at(record.body, 0x0C)?,
            buffer: record.body,
        })
    }
}
