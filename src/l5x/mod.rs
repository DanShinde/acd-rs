//! L5X export, ported from hutcheb/acd's `acd/l5x` package.

pub mod aoi;
pub mod controller;
pub mod datatypes;
pub mod decorated;
pub mod model;
pub mod modules;
pub mod notes;
pub mod programs;
pub mod project;
pub mod tables;
pub mod tags;
pub mod xml;

/// Python's `radix_enum`.
pub fn radix_enum(i: u32) -> &'static str {
    match i {
        0 => "NullType",
        2 => "Binary",
        3 => "Octal",
        4 => "Decimal",
        5 => "Hex",
        6 => "Exponential",
        7 => "Float",
        8 => "ASCII",
        9 => "Unicode",
        10 => "Date/Time",
        11 => "Date/Time (ns)",
        12 => "UseTypeStyle",
        _ => "General",
    }
}

/// Python's `external_access_enum`.
pub fn external_access_enum(i: u32) -> &'static str {
    match i {
        2 => "Read Only",
        3 => "None",
        _ => "Read/Write",
    }
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(crate) fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
