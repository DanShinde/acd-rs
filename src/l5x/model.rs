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
