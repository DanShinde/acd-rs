//! The L5X element tree, with `to_xml` matching hutcheb/acd's output.

use super::xml::{bool_str, El};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub data_type: String,
    pub dimension: i64,
    pub radix: String,
    pub hidden: bool,
    pub target: Option<String>,
    pub bit_number: Option<u32>,
    pub external_access: String,
    pub description: Option<String>,
}

impl Member {
    pub fn to_xml(&self) -> String {
        El::new("Member")
            .attr("Name", &self.name)
            .attr("DataType", &self.data_type)
            .attr("Dimension", self.dimension.to_string())
            .attr("Radix", &self.radix)
            .attr("Hidden", bool_str(self.hidden))
            .opt("Target", self.target.as_deref())
            .opt("BitNumber", self.bit_number.map(|b| b.to_string()))
            .attr("ExternalAccess", &self.external_access)
            .finish_with_description(self.description.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataType {
    pub name: String,
    pub family: String,
    pub class: String,
    pub members: Vec<Member>,
    pub description: Option<String>,
}

impl DataType {
    /// Product-defined types and module types (names with ':') stay out of
    /// the L5X.
    pub fn excluded(&self) -> bool {
        self.class == "ProductDefined" || self.name.contains(':')
    }

    pub fn to_xml(&self) -> String {
        El::new("DataType")
            .attr("Name", &self.name)
            .attr("Family", &self.family)
            .attr("Class", &self.class)
            .section("Members", self.members.iter().map(Member::to_xml))
            .finish_with_description(self.description.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProduceInfo {
    pub produce_count: String,
    pub programmatically_send_event_trigger: String,
    pub unicast_permitted: String,
    pub minimum_rpi: String,
    pub maximum_rpi: String,
    pub default_rpi: String,
}

impl ProduceInfo {
    pub fn to_xml(&self) -> String {
        El::new("ProduceInfo")
            .attr("ProduceCount", &self.produce_count)
            .attr(
                "ProgrammaticallySendEventTrigger",
                &self.programmatically_send_event_trigger,
            )
            .attr("UnicastPermitted", &self.unicast_permitted)
            .attr("MinimumRPI", &self.minimum_rpi)
            .attr("MaximumRPI", &self.maximum_rpi)
            .attr("DefaultRPI", &self.default_rpi)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumeInfo {
    pub producer: String,
    pub remote_tag: String,
    pub remote_instance: String,
    pub rpi: String,
    pub unicast: String,
}

impl ConsumeInfo {
    pub fn to_xml(&self) -> String {
        El::new("ConsumeInfo")
            .attr("Producer", &self.producer)
            .attr("RemoteTag", &self.remote_tag)
            .attr("RemoteInstance", &self.remote_instance)
            .attr("RPI", &self.rpi)
            .attr("Unicast", &self.unicast)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub tag_type: String,
    pub data_type: Option<String>,
    pub radix: Option<String>,
    pub external_access: String,
    pub constant: Option<String>,
    pub dimensions: Option<String>,
    pub data_table_instance: u32,
    /// (tag reference, text) of every comment on the tag.
    pub comments: Vec<(String, String)>,
    pub alias_for: Option<String>,
    pub produce_info: Option<ProduceInfo>,
    pub consume_info: Option<ConsumeInfo>,
}

/// Write characters XML 1.0 forbids as character references, as Logix does.
pub fn sanitize_xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let cp = c as u32;
        if matches!(c, '\t' | '\n' | '\r')
            || (0x20..=0xD7FF).contains(&cp)
            || (0xE000..=0xFFFD).contains(&cp)
        {
            out.push(c);
        } else {
            out.push_str(&format!("&#x{cp:04X};"));
        }
    }
    out
}

fn identifier_start(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
}

impl Tag {
    pub fn excluded(&self) -> bool {
        let n = &self.name;
        !identifier_start(n)
            || n.contains(':')
            || n.starts_with("__l0")
            || n.starts_with("__CLONE")
            || n.starts_with("__SL")
    }

    pub fn to_xml(&self, types: &super::decorated::TypeMap) -> String {
        use super::decorated::{generate, primitive_l5k_zero, skip_decorated};
        let mut el = El::new("Tag")
            .attr("Name", &self.name)
            .attr("TagType", &self.tag_type)
            .opt("DataType", self.data_type.as_deref())
            .opt("Radix", self.radix.as_deref())
            .attr("ExternalAccess", &self.external_access)
            .opt("Constant", self.constant.as_deref())
            .opt("Dimensions", self.dimensions.as_deref())
            .opt("AliasFor", self.alias_for.as_deref());
        let mut tail = String::new();
        if let Some(p) = &self.produce_info {
            tail.push_str(&p.to_xml());
        }
        if let Some(c) = &self.consume_info {
            tail.push_str(&c.to_xml());
        }
        el = el.child(&tail);
        let base = el.finish();

        // The longest description among the tag's own (empty or "." reference)
        // comments; the first one wins a tie, like Python's max().
        // Python's max(key=len) counts code points.
        let mut desc: Option<(&str, usize)> = None;
        for (r, t) in &self.comments {
            if (r.is_empty() || r == ".") && !t.is_empty() {
                let n = t.chars().count();
                if desc.map_or(true, |(_, best)| n > best) {
                    desc = Some((t, n));
                }
            }
        }
        let desc = desc.map(|(t, _)| t);
        let desc_xml = desc
            .map(|d| {
                format!(
                    "<Description>\n<![CDATA[{}]]>\n</Description>",
                    sanitize_xml_text(d)
                )
            })
            .unwrap_or_default();

        let dt_base = self
            .data_type
            .as_deref()
            .map(|d| d.split('[').next().unwrap_or("").to_uppercase())
            .unwrap_or_default();
        let has_dims = self.dimensions.as_deref().is_some_and(|d| !d.is_empty());
        let l5k = if has_dims {
            None
        } else {
            primitive_l5k_zero(&dt_base)
        };
        let mut data_xml = l5k
            .map(|z| format!("<Data Format=\"L5K\">\n{z}\n</Data>"))
            .unwrap_or_default();
        if data_xml.is_empty() && !skip_decorated(&dt_base) && dt_base != "STRING" {
            data_xml = generate(&dt_base, self.dimensions.as_deref(), types);
        }
        if desc_xml.is_empty() && data_xml.is_empty() {
            return base;
        }
        let opening_end = base.find('>').map_or(base.len(), |i| i + 1);
        let mut base = base;
        base.insert_str(opening_end, &desc_xml);
        let mut insert_at = opening_end + desc_xml.len();
        for child in ["ProduceInfo", "ConsumeInfo"] {
            let close = format!("</{child}>");
            if let Some(i) = base[insert_at..].find(&close) {
                insert_at += i + close.len();
            }
        }
        base.insert_str(insert_at, &data_xml);
        base
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routine {
    pub name: String,
    pub kind: String,
    pub rungs: Vec<String>,
    pub rung_ids: Vec<u32>,
    /// Comment per 0-based rung index.
    pub rung_comments: std::collections::HashMap<usize, String>,
}

impl Routine {
    pub fn to_xml(&self) -> String {
        let mut rll = String::new();
        if self.kind == "RLL" && !self.rungs.is_empty() {
            let mut parts = String::new();
            for (i, text) in self.rungs.iter().enumerate() {
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                let comment = self
                    .rung_comments
                    .get(&i)
                    .map(|c| format!("<Comment><![CDATA[{c}]]></Comment>"))
                    .unwrap_or_default();
                parts.push_str(&format!(
                    "<Rung Number=\"{i}\" Type=\"N\">{comment}<Text><![CDATA[{text}]]></Text></Rung>"
                ));
            }
            if !parts.is_empty() {
                rll = format!("<RLLContent>{parts}</RLLContent>");
            }
        }
        format!(
            "<Routine Name=\"{}\" Type=\"{}\">{rll}</Routine>",
            super::xml::escape_attr(&self.name),
            self.kind
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    pub test_edits: String,
    pub main_routine_name: Option<String>,
    pub fault_routine_name: Option<String>,
    pub disabled: String,
    pub synchronize_redundancy_data_after_execution: Option<String>,
    pub use_as_folder: String,
    pub tags: Vec<Tag>,
    pub routines: Vec<Routine>,
}

impl Program {
    pub fn to_xml(&self, types: &super::decorated::TypeMap) -> String {
        El::new("Program")
            .attr("Name", &self.name)
            .attr("TestEdits", &self.test_edits)
            .opt("MainRoutineName", self.main_routine_name.as_deref())
            .opt("FaultRoutineName", self.fault_routine_name.as_deref())
            .attr("Disabled", &self.disabled)
            .opt(
                "SynchronizeRedundancyDataAfterExecution",
                self.synchronize_redundancy_data_after_execution.as_deref(),
            )
            .attr("UseAsFolder", &self.use_as_folder)
            .section(
                "Tags",
                self.tags
                    .iter()
                    .filter(|t| !t.excluded())
                    .map(|t| t.to_xml(types)),
            )
            .section("Routines", self.routines.iter().map(Routine::to_xml))
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    pub kind: String,
    pub rate: Option<String>,
    pub priority: String,
    pub watchdog: String,
    pub disable_update_outputs: String,
    pub inhibit_task: String,
    /// (EventTrigger, EnableTimeout) for event tasks.
    pub event_info: Option<(String, String)>,
    pub scheduled_programs: Vec<String>,
}

impl Task {
    pub fn to_xml(&self) -> String {
        let mut el = El::new("Task")
            .attr("Name", &self.name)
            .attr("Type", &self.kind)
            .opt("Rate", self.rate.as_deref())
            .attr("Priority", &self.priority)
            .attr("Watchdog", &self.watchdog)
            .attr("DisableUpdateOutputs", &self.disable_update_outputs)
            .attr("InhibitTask", &self.inhibit_task);
        if let Some((trigger, timeout)) = &self.event_info {
            el = el.child(
                &El::new("EventInfo")
                    .attr("EventTrigger", trigger)
                    .attr("EnableTimeout", timeout)
                    .finish(),
            );
        }
        el.section(
            "ScheduledPrograms",
            self.scheduled_programs
                .iter()
                .map(|p| El::new("ScheduledProgram").attr("Name", p).finish()),
        )
        .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub tag_type: String,
    pub data_type: String,
    pub usage: String,
    pub radix: Option<String>,
    pub required: String,
    pub visible: String,
    pub external_access: Option<String>,
    pub constant: Option<String>,
    pub dimensions: Option<String>,
    pub description: Option<String>,
}

impl Parameter {
    pub fn excluded(&self) -> bool {
        !identifier_start(&self.name)
    }

    pub fn to_xml(&self) -> String {
        El::new("Parameter")
            .attr("Name", &self.name)
            .attr("TagType", &self.tag_type)
            .attr("DataType", &self.data_type)
            .attr("Usage", &self.usage)
            .opt("Radix", self.radix.as_deref())
            .attr("Required", &self.required)
            .attr("Visible", &self.visible)
            .opt("ExternalAccess", self.external_access.as_deref())
            .opt("Constant", self.constant.as_deref())
            .opt("Dimensions", self.dimensions.as_deref())
            .finish_with_description(self.description.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTag {
    pub name: String,
    pub data_type: String,
    pub dimensions: Option<String>,
    pub radix: Option<String>,
    pub external_access: String,
    pub description: Option<String>,
}

impl LocalTag {
    pub fn excluded(&self) -> bool {
        let n = &self.name;
        !identifier_start(n) || n.contains(':') || n.starts_with("__l0") || n.starts_with("__CLONE")
    }

    pub fn to_xml(&self) -> String {
        El::new("LocalTag")
            .attr("Name", &self.name)
            .attr("DataType", &self.data_type)
            .opt("Dimensions", self.dimensions.as_deref())
            .opt("Radix", self.radix.as_deref())
            .attr("ExternalAccess", &self.external_access)
            .finish_with_description(self.description.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aoi {
    pub name: String,
    pub revision: String,
    pub revision_extension: Option<String>,
    pub vendor: Option<String>,
    pub execute_prescan: String,
    pub execute_postscan: String,
    pub execute_enable_in_false: String,
    pub created_date: String,
    pub created_by: String,
    pub edited_date: String,
    pub edited_by: String,
    pub software_revision: String,
    pub parameters: Vec<Parameter>,
    pub local_tags: Vec<LocalTag>,
    pub routines: Vec<Routine>,
    pub description: Option<String>,
    pub revision_note: String,
}

impl Aoi {
    pub fn to_xml(&self) -> String {
        let base = El::new("AddOnInstructionDefinition")
            .attr("Name", &self.name)
            .attr("Revision", &self.revision)
            .opt("RevisionExtension", self.revision_extension.as_deref())
            .opt("Vendor", self.vendor.as_deref())
            .attr("ExecutePrescan", &self.execute_prescan)
            .attr("ExecutePostscan", &self.execute_postscan)
            .attr("ExecuteEnableInFalse", &self.execute_enable_in_false)
            .attr("CreatedDate", &self.created_date)
            .attr("CreatedBy", &self.created_by)
            .attr("EditedDate", &self.edited_date)
            .attr("EditedBy", &self.edited_by)
            .attr("SoftwareRevision", &self.software_revision)
            .section(
                "Parameters",
                self.parameters
                    .iter()
                    .filter(|p| !p.excluded())
                    .map(Parameter::to_xml),
            )
            .section(
                "LocalTags",
                self.local_tags
                    .iter()
                    .filter(|t| !t.excluded())
                    .map(LocalTag::to_xml),
            )
            .section("Routines", self.routines.iter().map(Routine::to_xml))
            .finish();
        let mut inject = String::new();
        if let Some(d) = self.description.as_deref().filter(|d| !d.is_empty()) {
            inject.push_str(&format!("<Description>\n<![CDATA[{d}]]>\n</Description>"));
        }
        if !self.revision_note.is_empty() {
            inject.push_str(&format!(
                "<RevisionNote>\n<![CDATA[{}]]>\n</RevisionNote>",
                self.revision_note
            ));
        }
        let idx = base.find('>').map_or(base.len(), |i| i + 1);
        format!("{}{inject}{}", &base[..idx], &base[idx..])
    }
}
