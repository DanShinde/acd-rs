//! Writing XML the way hutcheb/acd's `L5xElement.to_xml` does: compact, with
//! attributes in field order and no pretty printing, so the output can be
//! diffed byte for byte against the Python exporter.

/// Escape a value for a double-quoted attribute: drop characters XML 1.0
/// forbids, escape like Python's `html.escape(quote=True)`, then write TAB,
/// CR and LF as character references.
pub fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\u{0}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{fffe}'
            | '\u{ffff}' => {}
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            '\t' => out.push_str("&#x9;"),
            '\r' => out.push_str("&#xD;"),
            '\n' => out.push_str("&#xA;"),
            c => out.push(c),
        }
    }
    out
}

/// Python's `str(bool).lower()`.
pub fn bool_str(b: bool) -> &'static str {
    if b {
        "true"
    } else {
        "false"
    }
}

/// An element under construction. `None` attributes are skipped, like
/// `None`-valued dataclass fields.
#[derive(Debug, Default)]
pub struct El {
    name: String,
    attrs: Vec<String>,
    children: String,
}

impl El {
    pub fn new(name: &str) -> Self {
        El {
            name: name.to_string(),
            ..El::default()
        }
    }

    pub fn attr(mut self, key: &str, value: impl AsRef<str>) -> Self {
        self.attrs
            .push(format!("{key}=\"{}\"", escape_attr(value.as_ref())));
        self
    }

    pub fn opt(self, key: &str, value: Option<impl AsRef<str>>) -> Self {
        match value {
            Some(v) => self.attr(key, v),
            None => self,
        }
    }

    pub fn child(mut self, xml: &str) -> Self {
        self.children.push_str(xml);
        self
    }

    /// A list section such as `<Tags>...</Tags>`, written even when empty.
    pub fn section<I: IntoIterator<Item = String>>(mut self, name: &str, items: I) -> Self {
        self.children.push('<');
        self.children.push_str(name);
        self.children.push('>');
        for i in items {
            self.children.push_str(&i);
        }
        self.children.push_str("</");
        self.children.push_str(name);
        self.children.push('>');
        self
    }

    /// `<Name a="1" b="2">children</Name>`; with no attributes Python
    /// writes `<Name >`, and so does this.
    pub fn finish(self) -> String {
        format!(
            "<{} {}>{}</{}>",
            self.name,
            self.attrs.join(" "),
            self.children,
            self.name
        )
    }

    /// Insert a CDATA `<Description>` right after the opening tag, as the
    /// Python `Member`/`DataType` overrides do.
    pub fn finish_with_description(self, description: Option<&str>) -> String {
        let base = self.finish();
        match description {
            Some(d) if !d.is_empty() => {
                let idx = base.find('>').map_or(base.len(), |i| i + 1);
                format!(
                    "{}<Description>\n<![CDATA[{d}]]>\n</Description>{}",
                    &base[..idx],
                    &base[idx..]
                )
            }
            _ => base,
        }
    }
}
