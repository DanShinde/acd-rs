//! Zero-valued `<Data Format="Decorated">` blocks for tags, built from the
//! data type definitions.
//!
//! Ported from `_member_decorated_xml`, `_array_member_xml`,
//! `_struct_members_xml` and `_generate_decorated` in hutcheb/acd's
//! `acd/l5x/elements.py`.

use std::collections::HashMap;

use super::model::DataType;

/// Radix used for each numeric primitive.
pub fn primitive_radix(dt: &str) -> Option<&'static str> {
    match dt {
        "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT" => Some("Decimal"),
        "REAL" | "LREAL" => Some("Float"),
        _ => None,
    }
}

/// Zero value written for each primitive.
pub fn primitive_zero(dt: &str) -> Option<&'static str> {
    match dt {
        "BOOL" | "BIT" | "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT"
        | "ULINT" => Some("0"),
        "REAL" | "LREAL" => Some("0.0"),
        _ => None,
    }
}

/// L5K zero value for primitives.
pub fn primitive_l5k_zero(dt: &str) -> Option<&'static str> {
    match dt {
        "BOOL" | "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT" => {
            Some("0")
        }
        "REAL" | "LREAL" => Some("0.00000000e+000"),
        _ => None,
    }
}

fn builtin_members(dt: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match dt {
        "TIMER" => Some(&[
            ("PRE", "DINT"),
            ("ACC", "DINT"),
            ("EN", "BOOL"),
            ("TT", "BOOL"),
            ("DN", "BOOL"),
        ]),
        "COUNTER" => Some(&[
            ("PRE", "DINT"),
            ("ACC", "DINT"),
            ("CU", "BOOL"),
            ("CD", "BOOL"),
            ("DN", "BOOL"),
            ("OV", "BOOL"),
            ("UN", "BOOL"),
        ]),
        "CONTROL" => Some(&[
            ("LEN", "DINT"),
            ("POS", "DINT"),
            ("EN", "BOOL"),
            ("EU", "BOOL"),
            ("DN", "BOOL"),
            ("EM", "BOOL"),
            ("ER", "BOOL"),
            ("UL", "BOOL"),
            ("IN", "BOOL"),
            ("FD", "BOOL"),
        ]),
        _ => None,
    }
}

/// Types with no Decorated data at all.
pub fn skip_decorated(dt: &str) -> bool {
    matches!(
        dt,
        "ALARM_DIGITAL" | "MESSAGE" | "AXIS_SERVO" | "PID_ENHANCED"
    )
}

pub type TypeMap = HashMap<String, DataType>;

fn member_xml(name: &str, dt: &str, dim: i64, types: &TypeMap) -> String {
    if dim > 0 {
        return array_member_xml(name, dt, dim, types);
    }
    if dt == "BOOL" || dt == "BIT" {
        return format!(r#"<DataValueMember Name="{name}" DataType="BOOL" Value="0"/>"#);
    }
    if let (Some(radix), Some(zero)) = (primitive_radix(dt), primitive_zero(dt)) {
        return format!(
            r#"<DataValueMember Name="{name}" DataType="{dt}" Radix="{radix}" Value="{zero}"/>"#
        );
    }
    match struct_members_xml(dt, types) {
        Some(inner) => {
            format!(r#"<StructureMember Name="{name}" DataType="{dt}">{inner}</StructureMember>"#)
        }
        None => String::new(),
    }
}

fn array_member_xml(name: &str, dt: &str, dim: i64, types: &TypeMap) -> String {
    if dt == "BOOL" || dt == "BIT" {
        let elems: String = (0..dim)
            .map(|i| format!(r#"<Element Index="[{i}]" Value="0"/>"#))
            .collect();
        return format!(
            r#"<ArrayMember Name="{name}" DataType="BOOL" Dimensions="{dim}" Radix="Decimal">{elems}</ArrayMember>"#
        );
    }
    if let (Some(radix), Some(zero)) = (primitive_radix(dt), primitive_zero(dt)) {
        let elems: String = (0..dim)
            .map(|i| format!(r#"<Element Index="[{i}]" Value="{zero}"/>"#))
            .collect();
        return format!(
            r#"<ArrayMember Name="{name}" DataType="{dt}" Dimensions="{dim}" Radix="{radix}">{elems}</ArrayMember>"#
        );
    }
    let Some(inner) = struct_members_xml(dt, types) else {
        return String::new();
    };
    let s = format!(r#"<Structure DataType="{dt}">{inner}</Structure>"#);
    let elems: String = (0..dim)
        .map(|i| format!(r#"<Element Index="[{i}]">{s}</Element>"#))
        .collect();
    format!(
        r#"<ArrayMember Name="{name}" DataType="{dt}" Dimensions="{dim}">{elems}</ArrayMember>"#
    )
}

/// The members inside a `<Structure>` of this type, or `None` to skip it.
pub fn struct_members_xml(dt: &str, types: &TypeMap) -> Option<String> {
    if skip_decorated(dt) {
        return None;
    }
    if dt == "STRING" {
        return Some(
            "<DataValueMember Name=\"LEN\" DataType=\"DINT\" Radix=\"Decimal\" Value=\"0\"/>\
             <DataValueMember Name=\"DATA\" DataType=\"STRING\" Radix=\"ASCII\">\n\n</DataValueMember>"
                .to_string(),
        );
    }
    if let Some(members) = builtin_members(dt) {
        return Some(
            members
                .iter()
                .map(|(n, t)| match (primitive_radix(t), primitive_zero(t)) {
                    (Some(r), Some(z)) => format!(
                        r#"<DataValueMember Name="{n}" DataType="{t}" Radix="{r}" Value="{z}"/>"#
                    ),
                    _ => format!(r#"<DataValueMember Name="{n}" DataType="{t}" Value="0"/>"#),
                })
                .collect(),
        );
    }
    let d = types.get(dt)?;
    Some(
        d.members
            .iter()
            .filter(|m| !m.hidden)
            .map(|m| member_xml(&m.name, &m.data_type.to_uppercase(), m.dimension, types))
            .collect(),
    )
}

fn nested(
    parts: &mut Vec<i64>,
    remaining: &[i64],
    leaf: &dyn Fn(&str) -> String,
    out: &mut String,
) {
    match remaining.split_first() {
        None => {
            let idx: Vec<String> = parts.iter().map(|p| p.to_string()).collect();
            out.push_str(&leaf(&format!("[{}]", idx.join("]["))));
        }
        Some((first, rest)) => {
            for i in 0..*first {
                parts.push(i);
                nested(parts, rest, leaf, out);
                parts.pop();
            }
        }
    }
}

/// A tag's whole `<Data Format="Decorated">` block, or "" for none.
/// `dimensions` is the comma-separated dimension string of an array tag.
pub fn generate(dt: &str, dimensions: Option<&str>, types: &TypeMap) -> String {
    if skip_decorated(dt) {
        return String::new();
    }
    let body = match dimensions {
        None => {
            let Some(inner) = struct_members_xml(dt, types) else {
                return String::new();
            };
            format!(r#"<Structure DataType="{dt}">{inner}</Structure>"#)
        }
        Some(dims) => {
            let dims: Vec<i64> = dims
                .split(',')
                .filter(|d| !d.trim().is_empty() && d.trim().bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|d| d.trim().parse().ok())
                .collect();
            if dims.is_empty() {
                return String::new();
            }
            let dim_str: Vec<String> = dims.iter().map(|d| d.to_string()).collect();
            let dim_str = dim_str.join(",");
            let mut elems = String::new();
            if dt == "BOOL" || dt == "BIT" {
                nested(
                    &mut Vec::new(),
                    &dims,
                    &|i| format!(r#"<Element Index="{i}" Value="0"/>"#),
                    &mut elems,
                );
                format!(
                    r#"<Array DataType="BOOL" Dimensions="{dim_str}" Radix="Decimal">{elems}</Array>"#
                )
            } else if let (Some(radix), Some(zero)) = (primitive_radix(dt), primitive_zero(dt)) {
                nested(
                    &mut Vec::new(),
                    &dims,
                    &|i| format!(r#"<Element Index="{i}" Value="{zero}"/>"#),
                    &mut elems,
                );
                format!(
                    r#"<Array DataType="{dt}" Dimensions="{dim_str}" Radix="{radix}">{elems}</Array>"#
                )
            } else {
                let Some(inner) = struct_members_xml(dt, types) else {
                    return String::new();
                };
                let s = format!(r#"<Structure DataType="{dt}">{inner}</Structure>"#);
                nested(
                    &mut Vec::new(),
                    &dims,
                    &|i| format!(r#"<Element Index="{i}">{s}</Element>"#),
                    &mut elems,
                );
                format!(r#"<Array DataType="{dt}" Dimensions="{dim_str}">{elems}</Array>"#)
            }
        }
    };
    format!("<Data Format=\"Decorated\">\n{body}\n</Data>")
}
