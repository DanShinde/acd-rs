//! Builders for synthetic records, shared by unit tests (ported from
//! the helpers in hutcheb/acd's test/test_rx.py).

use crate::db::Obj;

pub fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub fn metadata(name: &str, runtime_type: u16, dims: [u32; 3]) -> Vec<u8> {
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

pub fn legacy(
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

pub fn obj(object_id: u32, name: &str, record: Vec<u8>) -> Obj {
    Obj {
        object_id,
        parent_id: 0,
        name: name.into(),
        seq_number: 0,
        record_type: 256,
        record,
    }
}
