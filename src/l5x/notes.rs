//! Notes about fallbacks taken during one conversion, written into the L5X
//! as an XML comment so a reader can tell "couldn't read" from "empty".
//!
//! Ported from hutcheb/acd's `acd/l5x/conversion_notes.py`.

use std::collections::HashMap;

/// How many names a grouped note lists before "and N more".
const MAX_NAMES: usize = 5;

#[derive(Debug, Default, Clone)]
pub struct Notes {
    entries: Vec<String>,
    groups: HashMap<String, Vec<String>>,
}

impl Notes {
    /// Record one note. Details only go to stderr, as Python only logs them.
    pub fn warn(&mut self, note: impl Into<String>, detail: &str) {
        let note = note.into();
        if detail.is_empty() {
            log(&note);
        } else {
            log(&format!("{note} ({detail})"));
        }
        self.entries.push(note);
    }

    /// Add `name` to the one note for `summary`.
    pub fn warn_grouped(&mut self, summary: &str, name: &str) {
        log(&format!("{summary}: {name}"));
        let names = self.groups.entry(summary.to_string()).or_default();
        if names.is_empty() {
            self.entries.push(summary.to_string());
        }
        names.push(name.to_string());
    }

    pub fn current(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|e| match self.groups.get(e) {
                None => e.clone(),
                Some(names) => {
                    let shown: Vec<String> = names
                        .iter()
                        .take(MAX_NAMES)
                        .map(|n| format!("'{n}'"))
                        .collect();
                    let mut s = format!("{e}: {}", shown.join(", "));
                    if names.len() > MAX_NAMES {
                        s.push_str(&format!(" and {} more", names.len() - MAX_NAMES));
                    }
                    s
                }
            })
            .collect()
    }
}

fn log(msg: &str) {
    if std::env::var_os("ACD_QUIET").is_none() {
        eprintln!("warning: {msg}");
    }
}

/// The notes as one XML comment, or "" when there are none.
pub fn xml_comment(notes: &[String]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = notes
        .iter()
        .map(|n| {
            let joined = n.lines().collect::<Vec<_>>().join(" ");
            let clean: String = joined
                .chars()
                .filter(|c| {
                    !matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
                })
                .collect();
            let mut out = String::new();
            for c in clean.chars() {
                if c == '-' && out.ends_with('-') {
                    continue;
                }
                out.push(c);
            }
            out
        })
        .collect();
    format!(
        "<!-- acd-tools conversion notes:\n{}\n-->\n",
        lines.join("\n")
    )
}
