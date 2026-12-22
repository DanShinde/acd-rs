//! The attribute records inside Comps payloads ("Rx" records).
//!
//! Most Comps payloads share one layout: a 26-byte header (parent id, unique
//! tag id, format version, CIP type, comment id), a 60-byte main record, a
//! u32 length and count, then `count - 1` attribute records of (u32 id, u32
//! length, value). Tags (CIP type 0x68 and 0x6B) carry dimensions, data type,
//! radix and access in the main record.
//!
//! Older projects use a legacy layout with a 32-byte header and all `count`
//! attributes, the last one declaring 4 bytes more than it holds. Its tag
//! fields live in attribute 0x01.
//!
//! Ported from `acd/record/rx.py` and `resources/templates/Comps/RxGeneric.ksy`
//! in hutcheb/acd.

use crate::error::{Error, Result};

/// One (id, value) attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attribute<'a> {
    pub id: u32,
    pub value: &'a [u8],
}

/// Tag fields of the main record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TagFields {
    pub dimension_1: u32,
    pub dimension_2: u32,
    pub dimension_3: u32,
    pub data_type: u32,
    pub radix: u16,
    pub external_access: u16,
    pub data_table_instance: u32,
    pub cip_data_type: u32,
}

/// A decoded Rx record, either layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rx<'a> {
    pub legacy: bool,
    /// The scope (parent) id. In the legacy layout this is the data
    /// instance id instead, as in hutcheb/acd.
    pub parent_id: u32,
    pub unique_tag_identifier: u32,
    pub record_format_version: u16,
    pub cip_type: u16,
    pub comment_id: u16,
    /// Bytes 14..74 of the payload, as far as they exist.
    pub record_buffer: &'a [u8],
    /// Tag fields: set for CIP types 0x68 and 0x6B, and always for legacy
    /// records.
    pub tag: Option<TagFields>,
    pub len_record: u32,
    pub count_record: u32,
    pub attributes: Vec<Attribute<'a>>,
    /// Legacy only: the record's own object id (u32 at 20).
    pub object_id: Option<u32>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn short() -> Error {
    Error::Malformed("Rx record is truncated".into())
}

impl<'a> Rx<'a> {
    /// Pick the layout the way hutcheb/acd does: the modern length at 74
    /// first, then the legacy length at 24, else try the modern layout.
    pub fn parse(raw: &'a [u8]) -> Result<Self> {
        let n = raw.len();
        if n >= 82 && u32_at(raw, 74) == Some((n - 74) as u32) {
            return Self::parse_modern(raw);
        }
        if n >= 32 {
            let l = u32_at(raw, 24).ok_or_else(short)? as usize;
            if l == n - 28 || l == n - 24 {
                return Self::parse_legacy(raw);
            }
        }
        Self::parse_modern(raw)
    }

    /// The value of the first attribute with this id.
    pub fn attribute(&self, id: u32) -> Option<&'a [u8]> {
        self.attributes.iter().find(|a| a.id == id).map(|a| a.value)
    }

    /// The value of the last attribute with this id: what hutcheb/acd sees
    /// after collecting the attributes into a dict.
    pub fn attr(&self, id: u32) -> Option<&'a [u8]> {
        self.attributes
            .iter()
            .rev()
            .find(|a| a.id == id)
            .map(|a| a.value)
    }

    /// The key Comments rows use to point at this object.
    pub fn comment_key(&self) -> u32 {
        (self.comment_id as u32) * 0x10000 + self.cip_type as u32
    }

    fn parse_modern(raw: &'a [u8]) -> Result<Self> {
        let main = raw.get(14..74).ok_or_else(short)?;
        let cip_type = u16_at(raw, 10).ok_or_else(short)?;
        let tag = matches!(cip_type, 0x68 | 0x6B).then(|| TagFields {
            dimension_1: u32_at(main, 0x0C).unwrap_or(0),
            dimension_2: u32_at(main, 0x10).unwrap_or(0),
            dimension_3: u32_at(main, 0x14).unwrap_or(0),
            data_type: u32_at(main, 0x1C).unwrap_or(0),
            radix: u16_at(main, 0x20).unwrap_or(0),
            external_access: u16_at(main, 0x22).unwrap_or(0),
            data_table_instance: u32_at(main, 0x24).unwrap_or(0),
            cip_data_type: u16_at(main, 0x34).unwrap_or(0) as u32,
        });
        let count_record = u32_at(raw, 78).ok_or_else(short)?;
        let mut attributes = Vec::new();
        let mut at = 82;
        for _ in 1..count_record {
            let id = u32_at(raw, at).ok_or_else(short)?;
            let len = u32_at(raw, at + 4).ok_or_else(short)? as usize;
            let value = raw.get(at + 8..at + 8 + len).ok_or_else(short)?;
            attributes.push(Attribute { id, value });
            at += 8 + len;
        }
        Ok(Rx {
            legacy: false,
            parent_id: u32_at(raw, 0).ok_or_else(short)?,
            unique_tag_identifier: u32_at(raw, 4).ok_or_else(short)?,
            record_format_version: u16_at(raw, 8).ok_or_else(short)?,
            cip_type,
            comment_id: u16_at(raw, 12).ok_or_else(short)?,
            record_buffer: main,
            tag,
            len_record: u32_at(raw, 74).ok_or_else(short)?,
            count_record,
            attributes,
            object_id: None,
        })
    }

    fn parse_legacy(raw: &'a [u8]) -> Result<Self> {
        let n = raw.len();
        let count_record = u32_at(raw, 28).ok_or_else(short)?;
        let mut attributes = Vec::new();
        let mut at = 32usize;
        let padded = |i: usize| -> u32 {
            let mut b = [0u8; 4];
            for (k, x) in b.iter_mut().enumerate() {
                *x = raw.get(i + k).copied().unwrap_or(0);
            }
            u32::from_le_bytes(b)
        };
        for index in 0..count_record {
            let last = index + 1 == count_record;
            if at + 8 > n + if last { 4 } else { 0 } {
                return Err(Error::Malformed(
                    "invalid legacy Rx attribute header".into(),
                ));
            }
            let id = padded(at);
            let len = padded(at + 4) as usize;
            let mut end = at + 8 + len;
            if end > n {
                if last && end == n + 4 {
                    end = n;
                } else {
                    return Err(Error::Malformed(
                        "invalid legacy Rx attribute length".into(),
                    ));
                }
            }
            attributes.push(Attribute {
                id,
                value: raw.get(at + 8..end).unwrap_or(&[]),
            });
            at = end;
        }
        if at != n {
            return Err(Error::Malformed("invalid legacy Rx record length".into()));
        }

        let runtime_type = u32_at(raw, 16).ok_or_else(short)?;
        let mut tag = TagFields {
            data_type: runtime_type,
            cip_data_type: runtime_type & 0xFFFF,
            ..TagFields::default()
        };
        let metadata = attributes
            .iter()
            .find(|a| a.id == 0x01)
            .map_or(&[][..], |a| a.value);
        if metadata.len() >= 0x220 {
            let rt = u16_at(metadata, 0x100).unwrap_or(0) as u32;
            tag.data_type = rt;
            tag.cip_data_type = rt;
            tag.data_table_instance = u32_at(metadata, 0x102).unwrap_or(0);
            tag.radix = (metadata[0x20F] >> 4) as u16;
            tag.dimension_1 = u32_at(metadata, 0x212).unwrap_or(0);
            tag.dimension_2 = u32_at(metadata, 0x216).unwrap_or(0);
            tag.dimension_3 = u32_at(metadata, 0x21A).unwrap_or(0);
            tag.external_access = u16_at(metadata, 0x21E).unwrap_or(0);
        }

        Ok(Rx {
            legacy: true,
            parent_id: u32_at(raw, 0).ok_or_else(short)?,
            unique_tag_identifier: u32_at(raw, 4).ok_or_else(short)?,
            record_format_version: 0,
            cip_type: u16_at(raw, 8).ok_or_else(short)?,
            comment_id: u16_at(raw, 10).ok_or_else(short)?,
            record_buffer: &raw[14.min(n)..74.min(n)],
            tag: Some(tag),
            len_record: u32_at(raw, 24).ok_or_else(short)?,
            count_record,
            attributes,
            object_id: u32_at(raw, 20),
        })
    }

    /// Legacy records keep the logical name in attribute 0x01: a u16 length
    /// then UTF-8. Empty when absent or malformed.
    pub fn logical_name(&self) -> String {
        let m = self.attribute(0x01).unwrap_or(&[]);
        let Some(len) = u16_at(m, 0) else {
            return String::new();
        };
        let len = len as usize;
        if len > m.len() - 2 {
            return String::new();
        }
        String::from_utf8_lossy(&m[2..2 + len]).into_owned()
    }
}

#[cfg(test)]
mod tests {
    // Ported from hutcheb/acd's test/test_rx.py.
    use super::*;

    fn put(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn legacy(
        data_instance_id: u32,
        object_id: u32,
        runtime_type: u32,
        comment_id: u16,
        attrs: &[(u32, &[u8])],
    ) -> Vec<u8> {
        let mut raw = vec![0u8; 32];
        put(&mut raw, 0, data_instance_id);
        put(&mut raw, 4, 0x1234_5678);
        raw[8..10].copy_from_slice(&0x6Bu16.to_le_bytes());
        raw[10..12].copy_from_slice(&comment_id.to_le_bytes());
        put(&mut raw, 16, runtime_type);
        put(&mut raw, 20, object_id);
        put(&mut raw, 28, attrs.len() as u32);
        for (id, v) in attrs {
            raw.extend_from_slice(&id.to_le_bytes());
            raw.extend_from_slice(&(v.len() as u32).to_le_bytes());
            raw.extend_from_slice(v);
        }
        let n = raw.len() as u32 - 28;
        put(&mut raw, 24, n);
        raw
    }

    #[test]
    fn legacy_layout() {
        let attrs: [(u32, &[u8]); 2] = [(0x65, &[1, 2, 3, 4]), (0x66, &[5, 6, 7, 8])];
        let raw = legacy(0xFFFF_FFFF, 0x8765_4321, 0xC4, 3, &attrs);
        let r = Rx::parse(&raw).unwrap();
        assert!(r.legacy);
        assert_eq!(r.parent_id, 0xFFFF_FFFF);
        assert_eq!(r.unique_tag_identifier, 0x1234_5678);
        assert_eq!(r.record_format_version, 0);
        assert_eq!(r.cip_type, 0x6B);
        assert_eq!(r.comment_id, 3);
        assert_eq!(r.object_id, Some(0x8765_4321));
        assert_eq!(r.tag.unwrap().data_type, 0xC4);
        assert_eq!(r.record_buffer, &raw[14..raw.len().min(74)]);
        let got: Vec<_> = r.attributes.iter().map(|a| (a.id, a.value)).collect();
        assert_eq!(got, attrs);
    }

    #[test]
    fn modern_length_wins_over_a_colliding_legacy_length() {
        let mut raw = vec![0u8; 82];
        raw[10..12].copy_from_slice(&0x6Bu16.to_le_bytes());
        put(&mut raw, 24, 82 - 24);
        put(&mut raw, 74, 82 - 74);
        put(&mut raw, 78, 1);
        let r = Rx::parse(&raw).unwrap();
        assert!(!r.legacy);
        assert_eq!(r.cip_type, 0x6B);
    }

    #[test]
    fn legacy_last_attribute_may_declare_four_bytes_too_many() {
        let mut raw = legacy(0, 1, 0, 0, &[(0x01, &[1, 2, 3, 4])]);
        put(&mut raw, 36, 8);
        let n = raw.len() as u32 - 24;
        put(&mut raw, 24, n);
        let r = Rx::parse(&raw).unwrap();
        assert_eq!(r.attributes[0].value, &[1, 2, 3, 4]);
    }

    #[test]
    fn legacy_short_last_attribute_cuts_into_its_header() {
        let mut raw = legacy(0, 1, 0, 0, &[(0x6E, &[1; 12]), (0x6A, &[0, 0])]);
        raw.truncate(raw.len() - 4);
        let n = raw.len() as u32 - 24;
        put(&mut raw, 24, n);
        let r = Rx::parse(&raw).unwrap();
        assert!(r.legacy);
        let got: Vec<_> = r.attributes.iter().map(|a| (a.id, a.value)).collect();
        assert_eq!(got, [(0x6E, &[1u8; 12][..]), (0x6A, &[][..])]);
    }
}
