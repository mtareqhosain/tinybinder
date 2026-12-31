//! YAML, read for viewing and reformatting.
//!
//! Scalars keep their text, so long numbers, key order and repeated keys are shown as
//! written. Aliases are kept as references and never expanded.

use std::collections::HashMap;

use granit_parser::{Event, Options, Parser, ScalarStyle, Tag};

use crate::{JsonDoc, JsonNode};

const MAX_DEPTH: usize = 128;

#[derive(Debug, PartialEq)]
enum Body {
    /// Text, and whether it was unquoted (so `true` or `12` are not strings).
    Scalar(String, bool),
    List(Vec<Node>),
    Map(Vec<(Node, Node)>),
    Alias(String),
}

#[derive(Debug, PartialEq)]
struct Node {
    anchor: Option<String>,
    tag: Option<String>,
    body: Body,
}

fn tag_text(tag: &Tag) -> String {
    match (tag.core_suffix(), tag.handle()) {
        (Some(suffix), _) => format!("!!{suffix}"),
        (None, "!") => format!("!{}", tag.suffix()),
        _ => format!("!<{}{}>", tag.handle(), tag.suffix()),
    }
}

struct Loader<'a> {
    events: std::iter::Peekable<std::vec::IntoIter<Event<'a>>>,
    names: HashMap<usize, String>,
}

impl Loader<'_> {
    // The anchor event follows the node it names.
    fn anchor(&mut self, id: usize) -> Option<String> {
        match self.events.next_if(|e| matches!(e, Event::Anchor { .. })) {
            Some(Event::Anchor { name, .. }) => {
                self.names.insert(id, name.to_string());
                Some(name.into_owned())
            }
            _ => None,
        }
    }

    fn node(&mut self, depth: usize) -> Result<Node, String> {
        if depth > MAX_DEPTH {
            return Err("nested too deeply".into());
        }
        match self.events.next() {
            Some(Event::Scalar {
                value,
                style,
                anchor_id,
                tag,
                ..
            }) => Ok(Node {
                anchor: self.anchor(anchor_id),
                tag: tag.map(|t| tag_text(&t)),
                // Text with a line break is a string however it was written.
                body: {
                    let plain = matches!(style, ScalarStyle::Plain { .. }) && !value.contains('\n');
                    Body::Scalar(value.into_owned(), plain)
                },
            }),
            Some(Event::SequenceStart { anchor_id, tag, .. }) => {
                let anchor = self.anchor(anchor_id);
                let mut items = Vec::new();
                while !matches!(self.events.peek(), Some(Event::SequenceEnd { .. }) | None) {
                    items.push(self.node(depth + 1)?);
                }
                self.events.next();
                Ok(Node {
                    anchor,
                    tag: tag.map(|t| tag_text(&t)),
                    body: Body::List(items),
                })
            }
            Some(Event::MappingStart { anchor_id, tag, .. }) => {
                let anchor = self.anchor(anchor_id);
                let mut members = Vec::new();
                while !matches!(self.events.peek(), Some(Event::MappingEnd { .. }) | None) {
                    let key = self.node(depth + 1)?;
                    members.push((key, self.node(depth + 1)?));
                }
                self.events.next();
                Ok(Node {
                    anchor,
                    tag: tag.map(|t| tag_text(&t)),
                    body: Body::Map(members),
                })
            }
            Some(Event::Alias { anchor_id, .. }) => Ok(Node {
                anchor: None,
                tag: None,
                body: Body::Alias(self.names.get(&anchor_id).cloned().unwrap_or_default()),
            }),
            _ => Err("unexpected end of document".into()),
        }
    }
}

/// The documents of a stream, and whether it has comments.
fn load(text: &str) -> Result<(Vec<Node>, bool), String> {
    let mut options = Options::default();
    options.emit_anchor_events = true;
    let mut events = Vec::new();
    let mut comments = false;
    for event in Parser::new_from_str_with_options(text, options) {
        match event.map_err(|e| e.to_string())?.0 {
            Event::Comment { .. } => comments = true,
            event => events.push(event),
        }
    }
    let mut loader = Loader {
        events: events.into_iter().peekable(),
        names: HashMap::new(),
    };
    let mut documents = Vec::new();
    while let Some(event) = loader.events.next() {
        if matches!(event, Event::DocumentStart { .. }) {
            documents.push(loader.node(0)?);
        }
    }
    Ok((documents, comments))
}

fn kind_of(text: &str, plain: bool) -> char {
    if !plain {
        return 's';
    }
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    match text {
        "" | "~" | "null" | "Null" | "NULL" => 'z',
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => 'b',
        _ if digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
            && text.parse::<f64>().is_ok() =>
        {
            'n'
        }
        _ => 's',
    }
}

fn view(node: &Node, key: Option<String>) -> JsonNode {
    let (kind, value, children) = match &node.body {
        Body::Scalar(text, plain) => {
            let kind = match node.tag.as_deref() {
                Some("!!str") => 's',
                _ => kind_of(text, *plain),
            };
            let text = if kind == 'z' { "null" } else { text };
            (kind, text.to_string(), Vec::new())
        }
        Body::Alias(name) => ('r', format!("*{name}"), Vec::new()),
        Body::List(items) => (
            'a',
            String::new(),
            items.iter().map(|n| view(n, None)).collect(),
        ),
        Body::Map(members) => (
            'o',
            String::new(),
            members
                .iter()
                .map(|(k, v)| {
                    let key = match &k.body {
                        Body::Scalar(text, _) => text.clone(),
                        _ => scalar(k, 0),
                    };
                    view(v, Some(key))
                })
                .collect(),
        ),
    };
    JsonNode {
        key,
        kind,
        value,
        children,
    }
}

/// Anchor and tag written before a node.
fn properties(node: &Node) -> String {
    let anchor = node.anchor.as_ref().map(|a| format!("&{a}"));
    let parts: Vec<_> = anchor.into_iter().chain(node.tag.clone()).collect();
    parts.join(" ")
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// Multi-line text as a `|` block, when it reads back the same.
fn literal(text: &str, depth: usize) -> Option<String> {
    let fits = depth > 0
        && text.contains('\n')
        && !text.starts_with([' ', '\n'])
        && !text.ends_with("\n\n")
        && !text.chars().any(|c| c.is_control() && c != '\n');
    fits.then(|| {
        let mut out = String::from(if text.ends_with('\n') { "|" } else { "|-" });
        for line in text.lines() {
            out.push('\n');
            if !line.is_empty() {
                out.push_str(&"  ".repeat(depth));
                out.push_str(line);
            }
        }
        out
    })
}

/// A scalar, alias or empty collection on one line; other collections in flow style.
fn scalar(node: &Node, depth: usize) -> String {
    let body = match &node.body {
        Body::Alias(name) => format!("*{name}"),
        Body::Scalar(text, true) if !text.contains('\n') => text.clone(),
        Body::Scalar(text, _) => literal(text, depth).unwrap_or_else(|| quoted(text)),
        Body::List(items) => {
            let inner: Vec<_> = items.iter().map(|n| scalar(n, 0)).collect();
            format!("[{}]", inner.join(", "))
        }
        Body::Map(members) => {
            let inner: Vec<_> = members
                .iter()
                .map(|(k, v)| format!("{}: {}", scalar(k, 0), scalar(v, 0)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    };
    let properties = properties(node);
    match (properties.is_empty(), body.is_empty()) {
        (true, _) => body,
        (false, true) => properties,
        (false, false) => format!("{properties} {body}"),
    }
}

fn is_block(node: &Node) -> bool {
    match &node.body {
        Body::List(items) => !items.is_empty(),
        Body::Map(members) => !members.is_empty(),
        _ => false,
    }
}

/// Writes one `-` or `key:` entry and what hangs under it.
fn entry(lead: &str, value: &Node, depth: usize, out: &mut String) {
    out.push_str(&"  ".repeat(depth));
    out.push_str(lead);
    let text = if is_block(value) {
        properties(value)
    } else {
        scalar(value, depth + 1)
    };
    if !text.is_empty() {
        out.push(' ');
        out.push_str(&text);
    }
    out.push('\n');
    if is_block(value) {
        block(value, depth + 1, out);
    }
}

/// Writes a block collection, one entry per line, indented by `depth`.
fn block(node: &Node, depth: usize, out: &mut String) {
    match &node.body {
        Body::List(items) => {
            for item in items {
                entry("-", item, depth, out);
            }
        }
        Body::Map(members) => {
            for (key, value) in members {
                // An alias needs a space, or the colon becomes part of its name.
                let gap = if matches!(key.body, Body::Alias(_)) {
                    " "
                } else {
                    ""
                };
                entry(&format!("{}{gap}:", scalar(key, 0)), value, depth, out);
            }
        }
        _ => {}
    }
}

fn format(documents: &[Node]) -> String {
    let parts: Vec<_> = documents
        .iter()
        .map(|doc| {
            if !is_block(doc) {
                return format!("{}\n", scalar(doc, 1));
            }
            let properties = properties(doc);
            let mut out = if properties.is_empty() {
                String::new()
            } else {
                format!("--- {properties}\n")
            };
            block(doc, 0, &mut out);
            out
        })
        .collect();
    parts.join("---\n")
}

/// Parses and reformats `raw`.
pub(crate) fn read(raw: String) -> JsonDoc {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut doc = JsonDoc {
        formatted: String::new(),
        tree: None,
        error: None,
        note: None,
        raw: String::new(),
    };
    match load(text) {
        Ok((documents, comments)) => {
            let mut trees: Vec<_> = documents.iter().map(|d| view(d, None)).collect();
            doc.tree = Some(match trees.len() {
                1 => trees.remove(0),
                _ => JsonNode {
                    key: None,
                    kind: 'a',
                    value: String::new(),
                    children: trees,
                },
            });
            // Only offer text that reads back as the same data.
            let formatted = format(&documents);
            if load(&formatted).is_ok_and(|(again, _)| again == documents) {
                doc.formatted = formatted;
                doc.note = comments.then(|| "Comments are not kept in the formatted text.".into());
            } else {
                doc.note = Some("This text could not be reformatted without changing it.".into());
            }
        }
        Err(e) => doc.error = Some(e),
    }
    doc.raw = raw;
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formatted(src: &str) -> String {
        let doc = read(src.into());
        assert_eq!(doc.error, None, "{src}");
        doc.formatted
    }

    #[test]
    fn reformats_without_changing_values() {
        assert_eq!(
            formatted("b:   12345678901234567890\na: [x, 'true', {}]\nb:\n"),
            "b: 12345678901234567890\na:\n  - x\n  - \"true\"\n  - {}\nb: ~\n"
        );
        assert_eq!(
            formatted("base: &b {k: 1}\nuse: *b\nsql: |\n  select 1\n  from t\nt: !Ref x\n"),
            "base: &b\n  k: 1\nuse: *b\nsql: |\n  select 1\n  from t\nt: !Ref x\n"
        );
    }

    #[test]
    fn round_trips_awkward_input() {
        for src in [
            "- - a\n  - b: c\n    d: e\n",
            "---\na: 1\n---\n- 2\n",
            "a: \"x\\ty\"\nb: '- not a list'\nc: >\n  folded\n  text\n\nd: |-\n  x\n\n  y\n",
            "? [a, b]\n: c\n",
            "a: !!str 12\nb: &n\nc: *n\n",
            "{a: 'x: y', b: \"#\", c: ''}",
            "a: first\n\n  second\n",
        ] {
            assert!(!formatted(src).is_empty(), "{src:?}");
        }
    }

    #[test]
    fn types_notes_and_errors() {
        let doc = read("# c\na: 1\nb: yes\nc: ~\nd: '1'\n".into());
        let kinds: String = doc
            .tree
            .iter()
            .flat_map(|t| &t.children)
            .map(|c| c.kind)
            .collect();
        assert_eq!(kinds, "nszs");
        assert!(doc.note.is_some());
        assert!(read("a: [".into()).error.is_some());
        assert!(read("[".repeat(100_000)).error.is_some());
    }
}
