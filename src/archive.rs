//! The ACD container.
//!
//! An ACD is a flat archive. The last 8 bytes hold the number of entries and
//! an unknown word. The directory sits right before them: one 528-byte slot per
//! entry, a NUL-terminated UTF-16LE file name padded to 520 bytes, then the
//! entry's length and offset (u32 LE each). Entries that start with the gzip
//! magic are compressed. The first entry is a text file, so the archive starts
//! with CR LF.
//!
//! Ported from `acd/zip/unzip.py` in hutcheb/acd.

use std::io::Read;

use flate2::read::GzDecoder;

use crate::error::{Error, Result};

const SLOT_SIZE: usize = 528;
const NAME_SIZE: usize = 520;

/// One file stored in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub offset: u32,
    pub length: u32,
}

/// An ACD archive held in memory.
#[derive(Debug, Clone)]
pub struct Archive {
    bytes: Vec<u8>,
    entries: Vec<Entry>,
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| Error::Malformed(format!("u32 at {at} is past the end")))
}

impl Archive {
    /// Parse an archive from its bytes.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        if !bytes.starts_with(b"\r\n") {
            return Err(Error::NotAcd("does not start with CR LF".into()));
        }
        if bytes.len() < 8 {
            return Err(Error::NotAcd("shorter than its trailer".into()));
        }
        let trailer = bytes.len() - 8;
        let count = u32_at(&bytes, trailer)? as usize;
        let dir_len = count
            .checked_mul(SLOT_SIZE)
            .filter(|n| *n <= trailer)
            .ok_or_else(|| Error::NotAcd(format!("{count} entries do not fit the file")))?;
        let dir = trailer - dir_len;
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let slot = &bytes[dir + i * SLOT_SIZE..dir + (i + 1) * SLOT_SIZE];
            let units: Vec<u16> = slot[..NAME_SIZE]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|u| *u != 0)
                .collect();
            let name = String::from_utf16(&units)
                .map_err(|_| Error::Malformed(format!("entry {i} name is not UTF-16")))?;
            let length = u32_at(slot, NAME_SIZE)?;
            let offset = u32_at(slot, NAME_SIZE + 4)?;
            let end = offset as usize + length as usize;
            if end > dir {
                return Err(Error::Malformed(format!(
                    "entry {name:?} runs past the directory ({end} > {dir})"
                )));
            }
            entries.push(Entry {
                name,
                offset,
                length,
            });
        }
        Ok(Self { bytes, entries })
    }

    /// Read and parse an archive from a file.
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::from_bytes(std::fs::read(path)?)
    }

    /// The entries, in directory order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The stored (possibly compressed) bytes of an entry.
    pub fn raw(&self, entry: &Entry) -> &[u8] {
        &self.bytes[entry.offset as usize..(entry.offset + entry.length) as usize]
    }

    /// The contents of an entry, gunzipped if it was compressed.
    pub fn contents(&self, entry: &Entry) -> Result<Vec<u8>> {
        let raw = self.raw(entry);
        if raw.starts_with(&[0x1f, 0x8b]) {
            let mut out = Vec::new();
            GzDecoder::new(raw).read_to_end(&mut out)?;
            Ok(out)
        } else {
            Ok(raw.to_vec())
        }
    }

    /// The contents of the entry with this name (case-insensitive).
    pub fn file(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| Error::MissingEntry(name.into()))?;
        self.contents(entry)
    }
}
