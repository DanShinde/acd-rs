//! Tags, including the legacy produced/consumed and alias forms.
//!
//! Ported from `TagBuilder` in hutcheb/acd's `acd/l5x/elements.py`.

use std::collections::HashMap;

use super::model::{ConsumeInfo, ProduceInfo, Tag};
use super::{external_access_enum, radix_enum, u16_at, u32_at};
use crate::db::Db;
use crate::error::{Error, Result};
use crate::rx::Rx;

/// What Python raises as `ValueError`: the caller skips the tag with a note.
/// Anything else is an `Err` of the outer `Result`.
pub type TagResult = std::result::Result<Tag, String>;

fn format_rpi(us: u32) -> String {
    if us % 1000 == 0 {
        (us / 1000).to_string()
    } else {
        format!("{:.3}", us as f64 / 1000.0)
    }
}

fn attrs<'a>(r: &Rx<'a>) -> HashMap<u32, &'a [u8]> {
    r.attributes.iter().map(|a| (a.id, a.value)).collect()
}

fn base_tag(name: &str, external_access: &str, constant: Option<String>) -> Tag {
    Tag {
        name: name.to_string(),
        tag_type: "Base".into(),
        data_type: Some(String::new()),
        radix: None,
        external_access: external_access.to_string(),
        constant,
        dimensions: None,
        data_table_instance: 0,
        comments: vec![],
        alias_for: None,
        produce_info: None,
        consume_info: None,
    }
}

fn dims_text(d: [u32; 3]) -> Option<String> {
    let parts: Vec<String> = d
        .iter()
        .filter(|x| **x != 0)
        .map(|x| x.to_string())
        .collect();
    (!parts.is_empty()).then(|| parts.join(","))
}

struct Builder<'d> {
    db: &'d Db,
    object_id: u32,
}

impl Builder<'_> {
    fn connection_descriptor(
        &self,
        attribute_id: u32,
        kind: u16,
    ) -> std::result::Result<Vec<u8>, String> {
        let mut matches = Vec::new();
        for c in &self.db.comps {
            if c.record.len() < 10 || c.record[8..10] != [0x7E, 0x00] {
                continue;
            }
            let Ok(p) = Rx::parse(&c.record) else {
                continue;
            };
            if p.cip_type != 0x7E {
                continue;
            }
            let a = attrs(&p);
            let reference = a.get(&attribute_id).copied().unwrap_or(&[]);
            let data = a.get(&0x01).copied().unwrap_or(&[]);
            if u32_at(reference, 0) == Some(self.object_id) && u16_at(data, 0) == Some(kind) {
                matches.push(data.to_vec());
            }
        }
        if matches.len() != 1 {
            return Err("Tag does not have exactly one connection descriptor".into());
        }
        Ok(matches.pop().unwrap_or_default())
    }

    fn linked_data(&self, ext: &HashMap<u32, &[u8]>) -> std::result::Result<(u32, u32), String> {
        let link = ext.get(&0x6B).copied().unwrap_or(&[]);
        let Some(linked_id) = u32_at(link, 0) else {
            return Err("Tag connection does not reference linked data".into());
        };
        let Some(row) = self.db.get(linked_id) else {
            return Err("Tag connection linked data does not exist".into());
        };
        let linked = Rx::parse(&row.record).map_err(|e| e.to_string())?;
        let a = attrs(&linked);
        let Some(size) = a.get(&0x64).and_then(|m| u32_at(m, 0)) else {
            return Err("Tag connection linked data is incomplete".into());
        };
        Ok((linked.unique_tag_identifier, size))
    }

    fn processor_minimum_rpi(&self) -> u32 {
        for c in self.db.comps.iter().filter(|c| c.name == "Local") {
            let Ok(p) = Rx::parse(&c.record) else {
                continue;
            };
            if p.cip_type != 0x69 {
                continue;
            }
            let m = attrs(&p).get(&0x01).copied().unwrap_or(&[]);
            if m.len() >= 8
                && (u16_at(m, 2), u16_at(m, 4), u16_at(m, 6)) == (Some(1), Some(14), Some(72))
            {
                return 1000;
            }
        }
        0
    }

    fn produce_info(&self, ext: &HashMap<u32, &[u8]>) -> std::result::Result<ProduceInfo, String> {
        let data = self.connection_descriptor(0x191, 0x0A)?;
        let (linked_uid, size) = self.linked_data(ext)?;
        if data.len() < 0x156 || u16_at(&data, 0) != Some(0x0A) {
            return Err(format!(
                "Invalid produced tag descriptor for object {}",
                self.object_id
            ));
        }
        let w = |at| u32_at(&data, at).unwrap_or(0);
        if w(0x1A) != size {
            return Err("Produced tag descriptor has the wrong element size".into());
        }
        if w(0x1E) != linked_uid {
            return Err("Produced tag descriptor has the wrong linked data".into());
        }
        let n = data.len();
        let minimum = w(n - 0x10).max(self.processor_minimum_rpi());
        Ok(ProduceInfo {
            produce_count: u16_at(&data, 0x141).unwrap_or(0).to_string(),
            programmatically_send_event_trigger: (if w(0x134) != 0 { "true" } else { "false" })
                .into(),
            unicast_permitted: (if data[0x144] != 0 { "true" } else { "false" }).into(),
            minimum_rpi: format_rpi(minimum),
            maximum_rpi: format_rpi(w(n - 0x0C)),
            default_rpi: format_rpi(w(n - 0x08)),
        })
    }

    fn consume_info(&self, ext: &HashMap<u32, &[u8]>) -> std::result::Result<ConsumeInfo, String> {
        let data = self.connection_descriptor(0x190, 0x09)?;
        let (linked_uid, size) = self.linked_data(ext)?;
        if data.len() <= 0x143 || u16_at(&data, 0) != Some(0x09) {
            return Err(format!(
                "Invalid consumed tag descriptor for object {}",
                self.object_id
            ));
        }
        let w = |at| u32_at(&data, at).unwrap_or(0);
        if w(0x0C) != size {
            return Err("Consumed tag descriptor has the wrong element size".into());
        }
        if w(0x10) != linked_uid {
            return Err("Consumed tag descriptor has the wrong linked data".into());
        }
        let end = 0x24 + u16_at(&data, 0x22).unwrap_or(0) as usize;
        if end > data.len() {
            return Err("Consumed tag descriptor has an invalid remote tag".into());
        }
        let remote_tag = String::from_utf8(data[0x24..end].to_vec()).map_err(|e| e.to_string())?;
        let unicast = data[0x143];
        if unicast != 1 && unicast != 2 {
            return Err("Consumed tag descriptor has an invalid unicast value".into());
        }
        let Some(producer_id) = ext.get(&0x66).and_then(|p| u32_at(p, 0)) else {
            return Err("Consumed tag does not reference a producer".into());
        };
        let Some(producer) = self.db.get(producer_id) else {
            return Err("Consumed tag producer does not exist".into());
        };
        Ok(ConsumeInfo {
            producer: producer.name.clone(),
            remote_tag,
            remote_instance: u16_at(&data, 0x06).unwrap_or(0).to_string(),
            rpi: format_rpi(w(0x02)),
            unicast: (if unicast == 2 { "true" } else { "false" }).into(),
        })
    }

    fn legacy_data_type(&self, r: &Rx<'_>) -> String {
        let runtime = r.tag.map_or(0, |t| t.data_type);
        if let Some(row) = self.db.get(r.parent_id) {
            let raw = &row.record;
            let cip = if raw.len() >= 10 {
                u16_at(raw, 8).unwrap_or(0)
            } else {
                0
            };
            match cip {
                0x8D => return "MESSAGE".into(),
                0xB0 => return "MOTION_GROUP".into(),
                0xB1 => {
                    return if runtime & 0xFF == 0xC7 {
                        "AXIS_SERVO_DRIVE"
                    } else {
                        "AXIS_SERVO"
                    }
                    .into();
                }
                _ => {}
            }
            if let Ok(d) = Rx::parse(raw) {
                // Only the legacy layout has a data instance id; on a modern
                // record Python's attribute lookup fails and is ignored.
                if d.legacy && d.cip_type == 0x6A {
                    if let Some(t) = self.db.get(d.parent_id) {
                        return t.name.clone();
                    }
                }
            }
        }
        match runtime & 0xFF {
            0xC1 => "BOOL",
            0xC2 => "SINT",
            0xC3 => "INT",
            0xC4 => "DINT",
            0xC5 => "LINT",
            0xC6 => "USINT",
            0xC7 => "UINT",
            0xC8 => "UDINT",
            0xC9 => "ULINT",
            0xCA => "REAL",
            0xCB => "LREAL",
            _ => "",
        }
        .into()
    }

    fn legacy_alias_for(&self, value: &[u8]) -> std::result::Result<String, String> {
        if value.len() % 2 != 0 {
            return Err("Invalid legacy alias path".into());
        }
        let units: Vec<u16> = value
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let path = String::from_utf16(&units).map_err(|e| e.to_string())?;
        let path = path.trim_end_matches('\0');
        let mut out = String::new();
        let mut rest = path;
        while let Some(i) = rest.find('@') {
            let cand = &rest[i + 1..];
            let hex = cand
                .get(..8)
                .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
            match (hex, cand.as_bytes().get(8)) {
                (Some(h), Some(b'@')) => {
                    out.push_str(&rest[..i]);
                    let id = u32::from_str_radix(h, 16).unwrap_or(0);
                    let Some(row) = self.db.get(id) else {
                        return Err("Legacy alias target does not exist".into());
                    };
                    let logical = Rx::parse(&row.record)
                        .ok()
                        .filter(|t| t.legacy)
                        .map(|t| t.logical_name())
                        .unwrap_or_default();
                    out.push_str(if logical.is_empty() {
                        &row.name
                    } else {
                        &logical
                    });
                    rest = &cand[9..];
                }
                _ => {
                    out.push_str(&rest[..=i]);
                    rest = cand;
                }
            }
        }
        out.push_str(rest);
        if has_object_ref(&out) {
            return Err("Legacy alias target could not be resolved".into());
        }
        Ok(out)
    }
}

fn has_object_ref(s: &str) -> bool {
    let b = s.as_bytes();
    (0..b.len()).any(|i| {
        b[i] == b'@'
            && b.len() >= i + 10
            && b[i + 1..i + 9].iter().all(u8::is_ascii_hexdigit)
            && b[i + 9] == b'@'
    })
}

/// Python's `TagBuilder.build`.
pub fn build_tag(db: &Db, object_id: u32, notes: &mut Vec<String>) -> Result<TagResult> {
    let obj = db
        .get(object_id)
        .ok_or_else(|| Error::Malformed(format!("no object {object_id}")))?;
    let raw = &obj.record;
    let (mut external_access, constant) = if raw.len() > 0x279 {
        (
            external_access_enum(raw[0x278] as u32).to_string(),
            (raw[0x279] != 0).then(|| "true".to_string()),
        )
    } else {
        ("Read/Write".to_string(), None)
    };
    let Ok(r) = Rx::parse(raw) else {
        return Ok(Ok(base_tag(&obj.name, &external_access, constant)));
    };
    if r.cip_type != 0x6B && r.cip_type != 0x68 {
        return Ok(Ok(base_tag(&obj.name, &external_access, constant)));
    }
    let key = r.comment_key();
    let comments: Vec<(String, String)> = db
        .comments_for(key)
        .map(|c| (c.tag_reference.clone(), c.text.clone()))
        .collect();
    let ext = attrs(&r);
    let t = r.tag.unwrap_or_default();
    let b = Builder { db, object_id };

    if r.legacy {
        let logical = r.logical_name();
        let name = if logical.is_empty() {
            obj.name.clone()
        } else {
            logical
        };
        let radix = (t.radix != 0).then(|| radix_enum(t.radix as u32).to_string());
        external_access = external_access_enum(t.external_access as u32).to_string();
        if let Some(v) = ext.get(&0x65) {
            let alias = match b.legacy_alias_for(v) {
                Ok(a) => a,
                Err(e) => return Ok(Err(e)),
            };
            return Ok(Ok(Tag {
                name,
                tag_type: "Alias".into(),
                data_type: None,
                radix,
                external_access,
                constant: None,
                dimensions: None,
                data_table_instance: t.data_table_instance,
                comments,
                alias_for: Some(alias),
                produce_info: None,
                consume_info: None,
            }));
        }
        let data_type = b.legacy_data_type(&r);
        let mut dims = [t.dimension_1, t.dimension_2, t.dimension_3];
        if data_type == "BOOL" && t.data_type == 0x20D3 && dims[0] == 1 {
            dims[0] = 32;
        }
        let mut tag_type = "Base";
        if ext.get(&0x6B).is_some_and(|v| v.len() >= 4) && !name.contains(':') {
            tag_type = if ext.contains_key(&0x66) {
                "Consumed"
            } else {
                "Produced"
            };
        }
        let infos = match tag_type {
            "Produced" => b.produce_info(&ext).map(|p| (Some(p), None)),
            "Consumed" => b.consume_info(&ext).map(|c| (None, Some(c))),
            _ => Ok((None, None)),
        };
        let (produce_info, consume_info) = match infos {
            Ok(x) => x,
            Err(e) => {
                notes.push(format!(
                    "Tag '{name}': {} connection info could not be read; exported as a Base tag ({e})",
                    tag_type.to_lowercase()
                ));
                tag_type = "Base";
                (None, None)
            }
        };
        return Ok(Ok(Tag {
            name,
            tag_type: tag_type.into(),
            data_type: Some(data_type),
            radix,
            external_access,
            constant: (tag_type == "Produced").then(|| "false".to_string()),
            dimensions: dims_text(dims),
            data_table_instance: t.data_table_instance,
            comments,
            alias_for: None,
            produce_info,
            consume_info,
        }));
    }

    let data_type = if t.data_type == 0xFFFF_FFFF {
        String::new()
    } else {
        db.get(t.data_type)
            .map(|d| d.name.clone())
            .unwrap_or_default()
    };
    let radix = Some(radix_enum(t.radix as u32).to_string());
    let dimensions = dims_text([t.dimension_1, t.dimension_2, t.dimension_3]);
    let name = match ext.get(&0x01) {
        None => obj.name.clone(),
        Some(v) => {
            let len = u16_at(v, 0)
                .ok_or_else(|| Error::Malformed("tag name length is truncated".into()))?
                as usize;
            let end = (len + 2).min(v.len());
            String::from_utf8_lossy(&v[2.min(end)..end]).into_owned()
        }
    };
    Ok(Ok(Tag {
        name,
        tag_type: "Base".into(),
        data_type: Some(data_type),
        radix,
        external_access,
        constant,
        dimensions,
        data_table_instance: t.data_table_instance,
        comments,
        alias_for: None,
        produce_info: None,
        consume_info: None,
    }))
}

#[cfg(test)]
mod tests {
    // Ported from the legacy tag cases in hutcheb/acd's test/test_rx.py.
    use super::*;
    use crate::db::Obj;

    fn put16(b: &mut [u8], at: usize, v: u16) {
        b[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn metadata(name: &str, runtime_type: u16, dims: [u32; 3]) -> Vec<u8> {
        let mut v = vec![0u8; 544];
        put16(&mut v, 0, name.len() as u16);
        v[2..2 + name.len()].copy_from_slice(name.as_bytes());
        put16(&mut v, 0x100, runtime_type);
        put32(&mut v, 0x102, 123);
        v[0x20F] = 4 << 4;
        for (i, d) in dims.iter().enumerate() {
            put32(&mut v, 0x212 + 4 * i, *d);
        }
        v
    }

    fn legacy(
        cip_type: u16,
        data_instance_id: u32,
        object_id: u32,
        runtime_type: u32,
        attrs: &[(u32, Vec<u8>)],
    ) -> Vec<u8> {
        let mut raw = vec![0u8; 32];
        put32(&mut raw, 0, data_instance_id);
        put32(&mut raw, 4, 0x1234_5678);
        put16(&mut raw, 8, cip_type);
        put32(&mut raw, 16, runtime_type);
        put32(&mut raw, 20, object_id);
        put32(&mut raw, 28, attrs.len() as u32);
        for (id, v) in attrs {
            raw.extend_from_slice(&id.to_le_bytes());
            raw.extend_from_slice(&(v.len() as u32).to_le_bytes());
            raw.extend_from_slice(v);
        }
        let n = raw.len() as u32 - 28;
        put32(&mut raw, 24, n);
        raw
    }

    fn obj(object_id: u32, name: &str, record: Vec<u8>) -> Obj {
        Obj {
            object_id,
            parent_id: 0,
            name: name.into(),
            seq_number: 0,
            record_type: 256,
            record,
        }
    }

    fn build(db: &Db) -> TagResult {
        build_tag(db, 100, &mut Vec::new()).unwrap()
    }

    #[test]
    fn legacy_base_tags() {
        let cases = [
            ("DINT", 0xC4u16, [0, 0, 0], None),
            ("REAL", 0x20CA, [10, 0, 0], Some("10")),
            ("strItemInfo", 0xA1E7, [200, 0, 0], Some("200")),
            ("BOOL", 0x20D3, [1, 0, 0], Some("32")),
        ];
        for (type_name, rt, dims, want) in cases {
            let db = Db::from_objects(vec![
                obj(300, type_name, vec![]),
                obj(200, "DataInstance", legacy(0x6A, 300, 200, 0, &[])),
                obj(
                    100,
                    "LegacyTag",
                    legacy(
                        0x6B,
                        200,
                        100,
                        rt as u32,
                        &[(0x01, metadata("LegacyTag", rt, dims))],
                    ),
                ),
            ]);
            let t = build(&db).unwrap();
            assert_eq!(t.name, "LegacyTag");
            assert_eq!(t.tag_type, "Base");
            assert_eq!(t.data_type.as_deref(), Some(type_name));
            assert_eq!(t.dimensions.as_deref(), want);
            assert_eq!(t.radix.as_deref(), Some("Decimal"));
            assert_eq!(t.external_access, "Read/Write");
        }
    }

    #[test]
    fn legacy_message_and_motion_tags() {
        let db = Db::from_objects(vec![
            obj(200, "MessageData", legacy(0x8D, 0, 200, 0, &[])),
            obj(
                100,
                "LegacyMessage",
                legacy(
                    0x6B,
                    200,
                    100,
                    0,
                    &[(0x01, metadata("LegacyMessage", 0xC4, [0; 3]))],
                ),
            ),
        ]);
        assert_eq!(build(&db).unwrap().data_type.as_deref(), Some("MESSAGE"));

        for (class, rt, want) in [
            (0xB0, 0x8FFD, "MOTION_GROUP"),
            (0xB1, 0x8FC8, "AXIS_SERVO"),
            (0xB1, 0x8FC7, "AXIS_SERVO_DRIVE"),
        ] {
            let mut m = metadata("LegacyMotion", rt, [0; 3]);
            m[0x20F] = 0;
            let db = Db::from_objects(vec![
                obj(200, "MotionData", legacy(class, 0, 200, 0, &[])),
                obj(100, "LegacyMotion", legacy(0x6B, 200, 100, 0, &[(0x01, m)])),
            ]);
            let t = build(&db).unwrap();
            assert_eq!(t.data_type.as_deref(), Some(want));
            assert_eq!(t.radix, None);
        }
    }

    #[test]
    fn legacy_produced_and_consumed_tags() {
        for (kind, len) in [
            ("Produced", 0x156usize),
            ("Produced", 0x316),
            ("Consumed", 0x150),
        ] {
            let mut linked = Vec::new();
            for v in [4u32, 3, 0, 2] {
                linked.extend_from_slice(&v.to_le_bytes());
            }
            let mut objs = vec![
                obj(300, "DINT", vec![]),
                obj(200, "DataInstance", legacy(0x6A, 300, 200, 0, &[])),
                obj(
                    201,
                    "LinkedData",
                    legacy(0x6A, 0, 201, 0, &[(0x64, linked)]),
                ),
            ];
            let mut tag_attrs = vec![
                (0x01, metadata("LegacyTag", 0xC4, [0; 3])),
                (0x6B, 201u32.to_le_bytes().to_vec()),
            ];
            let (descriptor, attr) = if kind == "Produced" {
                let mut d = vec![0u8; len];
                put16(&mut d, 0, 0x0A);
                put32(&mut d, 0x16, 0x1234_5678);
                put32(&mut d, 0x1A, 4);
                put32(&mut d, 0x1E, 0x1234_5678);
                put16(&mut d, 0x141, 3);
                d[0x144] = 1;
                put32(&mut d, len - 0x10, 200);
                put32(&mut d, len - 0x0C, 536_870_900);
                (d, 0x191)
            } else {
                let mut d = vec![0u8; 0x150];
                put16(&mut d, 0, 0x09);
                put32(&mut d, 0x02, 500_000);
                put16(&mut d, 0x06, 7);
                put32(&mut d, 0x08, 0x1234_5678);
                put32(&mut d, 0x0C, 4);
                put32(&mut d, 0x10, 0x1234_5678);
                put16(&mut d, 0x22, 9);
                d[0x24..0x24 + 9].copy_from_slice(b"RemoteTag");
                d[0x143] = 2;
                objs.push(obj(400, "ProducerPLC", vec![]));
                tag_attrs.insert(1, (0x66, 400u32.to_le_bytes().to_vec()));
                (d, 0x190)
            };
            let reference = (attr, 100u32.to_le_bytes().to_vec());
            let desc_attrs = if len == 0x316 {
                vec![(0x01, descriptor), reference]
            } else {
                vec![reference, (0x01, descriptor)]
            };
            objs.push(obj(
                500,
                "ConnectionDescriptor",
                legacy(0x7E, 0, 500, 0, &desc_attrs),
            ));
            objs.push(obj(100, "LegacyTag", legacy(0x6B, 200, 100, 0, &tag_attrs)));
            let db = Db::from_objects(objs);
            let t = build(&db).unwrap();
            assert_eq!(t.tag_type, kind);
            let xml = t.to_xml(&Default::default());
            if kind == "Produced" {
                let p = t.produce_info.as_ref().unwrap();
                assert_eq!(p.produce_count, "3");
                assert_eq!(p.minimum_rpi, "0.200");
                assert_eq!(t.constant.as_deref(), Some("false"));
                assert!(xml.contains("ProduceCount=\"3\""));
                assert!(xml.contains("MaximumRPI=\"536870.900\""));
            } else {
                let c = t.consume_info.as_ref().unwrap();
                assert_eq!(c.producer, "ProducerPLC");
                assert_eq!(c.remote_tag, "RemoteTag");
                assert_eq!(c.remote_instance, "7");
                assert!(xml.contains("Producer=\"ProducerPLC\""));
                assert!(xml.contains("RPI=\"500\""));
            }
        }
    }

    #[test]
    fn legacy_processor_minimum_rpi() {
        let mut m = vec![0u8; 48];
        put16(&mut m, 2, 1);
        put16(&mut m, 4, 14);
        put16(&mut m, 6, 72);
        let db = Db::from_objects(vec![obj(
            600,
            "Local",
            legacy(0x69, 0, 600, 0, &[(0x01, m)]),
        )]);
        assert_eq!(
            Builder {
                db: &db,
                object_id: 0
            }
            .processor_minimum_rpi(),
            1000
        );
    }

    #[test]
    fn legacy_alias_tags() {
        let target = 0x44CD_5793u32;
        let path: Vec<u8> = format!("@{target:08x}@.11\0")
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let alias = obj(
            100,
            "LegacyAlias",
            legacy(
                0x6B,
                target,
                100,
                0,
                &[(0x01, metadata("LegacyAlias", 0xC1, [0; 3])), (0x65, path)],
            ),
        );
        let db = Db::from_objects(vec![
            obj(
                target,
                "$Target$",
                legacy(
                    0x6B,
                    0,
                    target,
                    0,
                    &[(0x01, metadata("Automation_Bits", 0xC4, [0; 3]))],
                ),
            ),
            alias.clone(),
        ]);
        let t = build(&db).unwrap();
        assert_eq!(t.tag_type, "Alias");
        assert_eq!(t.data_type, None);
        assert_eq!(t.alias_for.as_deref(), Some("Automation_Bits.11"));
        let xml = t.to_xml(&Default::default());
        assert!(xml.contains("AliasFor=\"Automation_Bits.11\""));
        assert!(!xml.contains("DataType="));

        let db = Db::from_objects(vec![alias]);
        assert!(build(&db).unwrap_err().contains("target does not exist"));
    }
}
