//! I/O modules.
//!
//! Ported from `Module` and `ModuleBuilder` in hutcheb/acd's
//! `acd/l5x/elements.py`.

use std::collections::HashMap;

use regex::Regex;

use super::tables::{PortDef, CATALOG_NUMBERS, PORT_STRUCTURES};
use super::xml::escape_attr;
use super::{u16_at, u32_at};
use crate::db::Db;
use crate::rx::Rx;

pub fn port_defs(key: (u16, u16, u16)) -> Option<&'static [PortDef]> {
    PORT_STRUCTURES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, d)| *d)
}

/// The catalog number for a CIP identity: the built-in table, else a
/// `CIP-v-t-c` placeholder, or "" for the all-zero identity.
pub fn catalog_number(key: (u16, u16, u16)) -> String {
    if key == (0, 0, 0) {
        return String::new();
    }
    CATALOG_NUMBERS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.to_string())
        .unwrap_or_else(|| format!("CIP-{}-{}-{}", key.0, key.1, key.2))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub catalog_number: String,
    pub vendor: u16,
    pub product_type: u16,
    pub product_code: u16,
    pub major: u8,
    pub minor: u8,
    pub parent_module: String,
    pub parent_mod_port_id: u16,
    pub inhibited: String,
    pub major_fault: String,
    pub ekey_state: String,
    pub slot: u32,
    pub ip_address: String,
    pub backplane_slot: Option<u16>,
    pub chassis_size: Option<u32>,
    pub port_child_counts: HashMap<u32, u32>,
    pub description: String,
    pub comm_method: Option<String>,
    pub connections: Vec<(String, String, String)>,
    pub extended_properties: String,
}

impl Module {
    fn empty(name: &str, major_fault: &str) -> Self {
        Module {
            name: name.into(),
            catalog_number: String::new(),
            vendor: 0,
            product_type: 0,
            product_code: 0,
            major: 0,
            minor: 0,
            parent_module: "Local".into(),
            parent_mod_port_id: 1,
            inhibited: "false".into(),
            major_fault: major_fault.into(),
            ekey_state: "CompatibleModule".into(),
            slot: 0,
            ip_address: String::new(),
            backplane_slot: None,
            chassis_size: None,
            port_child_counts: HashMap::new(),
            description: String::new(),
            comm_method: None,
            connections: vec![],
            extended_properties: String::new(),
        }
    }

    pub fn identity(&self) -> (u16, u16, u16) {
        (self.vendor, self.product_type, self.product_code)
    }

    /// Python writes these attributes without escaping; so does this.
    pub fn to_xml(&self) -> String {
        let name_attr = if self.name == "?" {
            String::new()
        } else {
            format!("Name=\"{}\" ", self.name)
        };
        let attrs = format!(
            "{name_attr}CatalogNumber=\"{}\" Vendor=\"{}\" ProductType=\"{}\" ProductCode=\"{}\" Major=\"{}\" Minor=\"{}\" ParentModule=\"{}\" ParentModPortId=\"{}\" Inhibited=\"{}\" MajorFault=\"{}\"",
            self.catalog_number,
            self.vendor,
            self.product_type,
            self.product_code,
            self.major,
            self.minor,
            self.parent_module,
            self.parent_mod_port_id,
            self.inhibited,
            self.major_fault
        );
        let desc = if self.description.is_empty() {
            String::new()
        } else {
            format!(
                "<Description>\n<![CDATA[{}]]>\n</Description>",
                self.description
            )
        };
        let ekey = format!("<EKey State=\"{}\"/>", self.ekey_state);
        let ports = self.ports_xml();
        let mut comm = String::new();
        if let Some(method) = &self.comm_method {
            let mut parts = String::new();
            for (name, rpi, kind) in &self.connections {
                let stubs = if kind == "Output" {
                    "<OutputTag ExternalAccess=\"Read/Write\"><Comments/></OutputTag>"
                } else {
                    "<InputTag ExternalAccess=\"Read Only\"><Comments/></InputTag><OutputTag ExternalAccess=\"Read/Write\"><Comments/></OutputTag>"
                };
                parts.push_str(&format!(
                    "<Connection Name=\"{}\" RPI=\"{rpi}\" Type=\"{kind}\" EventID=\"0\" ProgrammaticallySendEventTrigger=\"false\" Unicast=\"false\">{stubs}</Connection>",
                    escape_attr(name)
                ));
            }
            let conns = if parts.is_empty() {
                "<Connections/>".to_string()
            } else {
                format!("<Connections>{parts}</Connections>")
            };
            comm = format!("<Communications CommMethod=\"{method}\">{conns}</Communications>");
        }
        let ext = if self.extended_properties.is_empty() {
            String::new()
        } else {
            format!(
                "<ExtendedProperties><public>{}</public></ExtendedProperties>",
                self.extended_properties
            )
        };
        format!("<Module {attrs}>{desc}{ekey}{ports}{comm}{ext}</Module>")
    }

    fn ports_xml(&self) -> String {
        let Some(defs) = port_defs(self.identity()) else {
            return "<Ports/>".into();
        };
        let is_root = self.major_fault == "true";
        let mut parts = String::new();
        for pd in defs {
            let upstream = if is_root {
                false
            } else if pd.upstream_fixed {
                pd.upstream_port
            } else {
                pd.port_id == self.parent_mod_port_id as u32
            };
            let addr = match pd.address_mode {
                "omit" => String::new(),
                "slot" => match self.backplane_slot {
                    Some(b) if !upstream => format!(" Address=\"{b}\""),
                    _ => format!(
                        " Address=\"{}\"",
                        if self.slot != 0xFFFF_FFFF {
                            self.slot
                        } else {
                            0
                        }
                    ),
                },
                "zero" => " Address=\"0\"".into(),
                _ => format!(" Address=\"{}\"", self.ip_address),
            };
            let up = if upstream { "true" } else { "false" };
            let bus = self.bus_xml(pd, upstream);
            if bus.is_empty() {
                parts.push_str(&format!(
                    "<Port Id=\"{}\"{addr} Type=\"{}\" Upstream=\"{up}\"/>\n",
                    pd.port_id, pd.port_type
                ));
            } else {
                parts.push_str(&format!(
                    "<Port Id=\"{}\"{addr} Type=\"{}\" Upstream=\"{up}\">\n{bus}\n</Port>\n",
                    pd.port_id, pd.port_type
                ));
            }
        }
        format!("<Ports>\n{parts}</Ports>\n")
    }

    fn bus_xml(&self, pd: &PortDef, upstream: bool) -> String {
        if upstream || pd.bus_mode == "none" {
            return String::new();
        }
        if pd.bus_mode == "always" {
            return "<Bus/>".into();
        }
        if let Some(size) = pd.bus_mode.strip_prefix("fixed:") {
            return match self.chassis_size {
                Some(c) => format!("<Bus Size=\"{c}\"/>"),
                None => format!("<Bus Size=\"{size}\"/>"),
            };
        }
        let mut count = self
            .port_child_counts
            .get(&pd.port_id)
            .copied()
            .unwrap_or(0);
        if let Some(c) = self.chassis_size {
            count = count.max(c);
        }
        if pd.bus_mode == "children_or_none" && count == 0 {
            return String::new();
        }
        format!("<Bus Size=\"{count}\"/>")
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// The records under the first RxDataCollection, in order.
fn data_collection(db: &Db) -> Option<Vec<&[u8]>> {
    let coll = db.comps.iter().find(|c| c.name == "RxDataCollection")?;
    Some(
        db.children(coll.object_id)
            .map(|c| c.record.as_slice())
            .collect(),
    )
}

fn ip_from_data_collection(db: &Db, slot: u32) -> String {
    let needle = format!("Type=\"ICP\" Addr=\"{slot}\"");
    let re = Regex::new(r#"Type="EN" Addr="([^"]+)""#).expect("valid regex");
    for raw in data_collection(db).unwrap_or_default() {
        if !contains(raw, needle.as_bytes()) {
            continue;
        }
        // The Python searches bytes and decodes the match as ASCII.
        let text = latin1(raw);
        return re
            .captures(&text)
            .map(|c| {
                c[1].chars()
                    .map(|ch| if ch.is_ascii() { ch } else { '\u{FFFD}' })
                    .collect()
            })
            .unwrap_or_default();
    }
    String::new()
}

fn extract_comms(raw: &[u8]) -> (Option<String>, String) {
    let Some(start) = raw.iter().position(|b| *b == b'<') else {
        return (None, String::new());
    };
    let text = latin1(&raw[start..]);
    let cf = Regex::new(r"<CF>(\d+)</CF>").expect("valid regex");
    let method = cf.captures(&text).map(|c| c[1].to_string());
    let mut public = String::new();
    if let Some(p) = text.find("<public>") {
        let after = &text[p + "<public>".len()..];
        public = match after.find("</pub") {
            Some(e) => after[..e].to_string(),
            None => after.trim_end_matches(['\0', ' ', '\r', '\n']).to_string(),
        };
    }
    (method, public)
}

fn comms_from_data_collection(db: &Db, slot: u32, ip: &str) -> (Option<String>, String) {
    let Some(recs) = data_collection(db) else {
        return (None, String::new());
    };
    if slot != 0 {
        let needle = format!("Type=\"ICP\" Addr=\"{slot}\"");
        for raw in &recs {
            if contains(raw, needle.as_bytes()) {
                let r = extract_comms(raw);
                if r.0.is_some() || !r.1.is_empty() {
                    return r;
                }
            }
        }
    }
    if !ip.is_empty() {
        let needle = format!("Addr=\"{ip}\"");
        for raw in &recs {
            if contains(raw, needle.as_bytes()) {
                let r = extract_comms(raw);
                if r.0.is_some() || !r.1.is_empty() {
                    return r;
                }
            }
        }
    }
    (None, String::new())
}

fn chassis_size_from_data_collection(db: &Db) -> Option<u32> {
    let re = Regex::new(r#"<Bus\b[^>]*\bSize="(\d+)""#).expect("valid regex");
    for raw in data_collection(db)? {
        if !contains(raw, br#"Type="ICP" Addr="0""#) {
            continue;
        }
        let Some(start) = raw.iter().position(|b| *b == b'<') else {
            continue;
        };
        if let Some(c) = re.captures(&latin1(&raw[start..])) {
            return c[1].parse().ok();
        }
    }
    None
}

pub fn display_name(db_name: &str) -> String {
    if db_name.starts_with('$') && db_name.ends_with('$') {
        "?".into()
    } else {
        db_name.into()
    }
}

pub fn build_module(
    db: &Db,
    object_id: u32,
    modid_to_name: &HashMap<u32, String>,
) -> Option<Module> {
    let obj = db.get(object_id)?;
    let name = display_name(&obj.name);
    let Ok(r) = Rx::parse(&obj.record) else {
        return Some(Module::empty(&name, "false"));
    };
    if r.cip_type != 0x69 {
        return Some(Module::empty(&name, "false"));
    }
    let e1 = r.attr(0x01).unwrap_or(&[]);
    if e1.len() < 0x30 {
        let mf = if name == "Local" { "true" } else { "false" };
        return Some(Module::empty(&name, mf));
    }
    let vendor = u16_at(e1, 2).unwrap_or(0);
    let mut product_type = u16_at(e1, 4).unwrap_or(0);
    let mut product_code = u16_at(e1, 6).unwrap_or(0);
    let major = e1[8] & 0x7F;
    let minor = e1[9];
    let parent_modid = u32_at(e1, 0x16).unwrap_or(0);
    let parent_port = u16_at(e1, 0x1A).unwrap_or(0);
    let slot = u32_at(e1, 0x1C).unwrap_or(0);
    if name == "?" {
        product_type = 0;
        product_code = 28;
    }
    let parent_name = modid_to_name
        .get(&parent_modid)
        .cloned()
        .unwrap_or_else(|| "Local".into());
    let major_fault = if parent_name == name { "true" } else { "false" };
    let ekey_state = if e1[0] & 0x04 != 0 {
        "Disabled"
    } else {
        "CompatibleModule"
    };

    let mut ip_address = String::new();
    if e1.len() > 0x32 {
        let n = u16_at(e1, 0x30).unwrap_or(0) as usize;
        if n > 0 {
            let end = (0x32 + n).min(e1.len());
            let mut b = &e1[0x32..end];
            while let [rest @ .., 0] = b {
                b = rest;
            }
            ip_address = b
                .iter()
                .map(|&c| if c.is_ascii() { c as char } else { '\u{FFFD}' })
                .collect();
        }
    }
    if ip_address.is_empty() && slot != 0 {
        ip_address = ip_from_data_collection(db, slot);
    }

    let mut backplane_slot = None;
    let mut chassis_size = None;
    let output = db
        .children_named(object_id, "RxMapConnectionCollection")
        .flat_map(|coll| db.children_named(coll.object_id, "Output"))
        .next();
    if let Some(out) = output {
        let rec = &out.record;
        if rec.len() > 0x70 {
            backplane_slot = u16_at(rec, 0x6E);
            chassis_size = u16_at(rec, 0x4E).map(u32::from);
        }
    }
    if chassis_size.is_none() && slot == 0xFFFF_FFFF {
        chassis_size = chassis_size_from_data_collection(db);
    }

    let key = r.comment_key();
    let description = db
        .comments
        .iter()
        .find(|c| c.parent == key && c.member_ref == 0)
        .map(|c| c.text.clone())
        .unwrap_or_default();

    let (comm_method, extended_properties) = if slot != 0 || !ip_address.is_empty() {
        comms_from_data_collection(db, slot, &ip_address)
    } else {
        (None, String::new())
    };

    let mut conns: Vec<_> = db
        .children_named(object_id, "RxMapConnectionCollection")
        .flat_map(|coll| db.children(coll.object_id))
        .filter(|c| c.name != "Output")
        .collect();
    conns.sort_by_key(|c| c.seq_number);
    let connections = conns
        .iter()
        .map(|c| {
            let lower = c.name.to_lowercase();
            let kind = if lower.contains("output") || lower == "config" {
                "Output"
            } else {
                "Input"
            };
            (c.name.clone(), "0.0".to_string(), kind.to_string())
        })
        .collect();

    Some(Module {
        catalog_number: catalog_number((vendor, product_type, product_code)),
        name,
        vendor,
        product_type,
        product_code,
        major,
        minor,
        parent_module: parent_name,
        parent_mod_port_id: parent_port,
        inhibited: "false".into(),
        major_fault: major_fault.into(),
        ekey_state: ekey_state.into(),
        slot,
        ip_address,
        backplane_slot,
        chassis_size,
        port_child_counts: HashMap::new(),
        description,
        comm_method,
        connections,
        extended_properties,
    })
}

/// Every module under the controller's RxMapDeviceCollection, in seq order,
/// with parent names resolved and per-port child counts filled in.
pub fn modules(db: &Db, controller: u32) -> Vec<Module> {
    let Some(coll) = db
        .children_named(controller, "RxMapDeviceCollection")
        .next()
    else {
        return vec![];
    };
    let mut rows: Vec<_> = db.children(coll.object_id).collect();
    rows.sort_by_key(|c| c.seq_number);

    let mut modid_to_name = HashMap::new();
    for row in &rows {
        if let Ok(r) = Rx::parse(&row.record) {
            if r.cip_type == 0x69 {
                let e1 = r.attr(0x01).unwrap_or(&[]);
                if e1.len() >= 0x30 {
                    if let Some(id) = u32_at(e1, 0x2C) {
                        modid_to_name.insert(id, display_name(&row.name));
                    }
                }
            }
        }
    }
    let mut mods: Vec<Module> = rows
        .iter()
        .filter_map(|row| build_module(db, row.object_id, &modid_to_name))
        .collect();
    let mut counts: HashMap<(String, u16), u32> = HashMap::new();
    for m in &mods {
        *counts
            .entry((m.parent_module.clone(), m.parent_mod_port_id))
            .or_default() += 1;
    }
    for m in &mut mods {
        m.port_child_counts = (1..20u16)
            .filter_map(|p| counts.get(&(m.name.clone(), p)).map(|c| (p as u32, *c)))
            .collect();
    }
    mods
}
