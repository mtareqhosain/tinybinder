//! JSON and JSON Lines, read for viewing. [`JsonDoc`] also carries YAML.
//!
//! The text is checked with `serde_json`, then walked as written, so long numbers,
//! key order and repeated keys are shown exactly as they are in the file.

use serde::Serialize;
use serde_json::Value;

/// One value of a JSON or YAML document.
#[derive(Debug, Clone, Serialize)]
pub struct JsonNode {
    /// Key, for a member of an object.
    #[serde(rename = "k", skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `o` object, `a` array, `s` string, `n` number, `b` boolean, `z` null or `r` YAML alias.
    #[serde(rename = "t")]
    pub kind: char,
    /// Text of a scalar.
    #[serde(rename = "v", skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// Members of an object or array.
    #[serde(rename = "c", skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<JsonNode>,
}

/// A JSON or YAML file as shown in the app.
#[derive(Debug, Clone, Serialize)]
pub struct JsonDoc {
    /// The file as it is.
    pub raw: String,
    /// Indented text; empty when the file is not valid.
    pub formatted: String,
    /// Parsed values; absent when the file is not valid.
    pub tree: Option<JsonNode>,
    /// Why the file is not valid.
    pub error: Option<String>,
    /// What the formatted text leaves out.
    pub note: Option<String>,
}

/// Parses `raw`. With `lines`, every non-empty line is one value of a list.
pub(crate) fn read(raw: String, lines: bool) -> JsonDoc {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let parsed = if lines {
        text.lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(i, line)| value(line).map_err(|e| format!("line {}: {e}", i + 1)))
            .collect::<Result<Vec<_>, _>>()
            .map(|children| JsonNode {
                key: None,
                kind: 'a',
                value: String::new(),
                children,
            })
    } else {
        value(text).map_err(|e| e.to_string())
    };
    let (tree, error) = match parsed {
        Ok(tree) => (Some(tree), None),
        Err(e) => (None, Some(e)),
    };
    let mut formatted = String::new();
    if let Some(tree) = &tree {
        write(tree, 0, &mut formatted);
    }
    JsonDoc {
        raw,
        formatted,
        tree,
        error,
        note: None,
    }
}

// Parsing into `Value` also rejects nesting deep enough to overflow the stack.
fn value(text: &str) -> Result<JsonNode, serde_json::Error> {
    serde_json::from_str::<Value>(text)?;
    Ok(Scan { text, at: 0 }.node())
}

/// Walks text already known to be valid.
struct Scan<'a> {
    text: &'a str,
    at: usize,
}

impl Scan<'_> {
    fn peek(&mut self) -> u8 {
        let bytes = self.text.as_bytes();
        while bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b',' | b':'))
        {
            self.at += 1;
        }
        bytes.get(self.at).copied().unwrap_or_default()
    }

    fn string(&mut self) -> String {
        let start = self.at;
        self.at += 1;
        let bytes = self.text.as_bytes();
        while let Some(&b) = bytes.get(self.at) {
            self.at += if b == b'\\' { 2 } else { 1 };
            if b == b'"' {
                break;
            }
        }
        serde_json::from_str(&self.text[start..self.at]).unwrap_or_default()
    }

    fn node(&mut self) -> JsonNode {
        let mut node = JsonNode {
            key: None,
            kind: 'n',
            value: String::new(),
            children: Vec::new(),
        };
        match self.peek() {
            open @ (b'{' | b'[') => {
                node.kind = if open == b'{' { 'o' } else { 'a' };
                self.at += 1;
                while !matches!(self.peek(), b'}' | b']' | 0) {
                    let key = (open == b'{').then(|| self.string());
                    let mut child = self.node();
                    child.key = key;
                    node.children.push(child);
                }
                self.at += 1;
            }
            b'"' => {
                node.kind = 's';
                node.value = self.string();
            }
            first => {
                node.kind = match first {
                    b't' | b'f' => 'b',
                    b'n' => 'z',
                    _ => 'n',
                };
                let rest = &self.text[self.at..];
                let end = rest
                    .find(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | '}' | ']'))
                    .unwrap_or(rest.len());
                node.value = rest[..end].to_string();
                self.at += end;
            }
        }
        node
    }
}

fn quote(text: &str) -> String {
    Value::from(text).to_string()
}

fn write(node: &JsonNode, depth: usize, out: &mut String) {
    let (open, close) = match node.kind {
        'o' => ('{', '}'),
        'a' => ('[', ']'),
        's' => return out.push_str(&quote(&node.value)),
        _ => return out.push_str(&node.value),
    };
    out.push(open);
    for (i, child) in node.children.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        out.push_str(&"  ".repeat(depth + 1));
        if let Some(key) = &child.key {
            out.push_str(&quote(key));
            out.push_str(": ");
        }
        write(child, depth + 1, out);
    }
    if !node.children.is_empty() {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
    out.push(close);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_numbers_order_and_repeated_keys() {
        let doc = read(
            r#"{"z":12345678901234567890,"a":[1.50,true,null,{}],"z":"q\\\"}é"}"#.into(),
            false,
        );
        assert_eq!(
            doc.formatted,
            "{\n  \"z\": 12345678901234567890,\n  \"a\": [\n    1.50,\n    true,\n    null,\n    {}\n  ],\n  \"z\": \"q\\\\\\\"}é\"\n}"
        );
    }

    #[test]
    fn reports_invalid_text_and_deep_nesting() {
        for bad in ["{\"a\":}".to_string(), "[".repeat(100_000)] {
            let doc = read(bad, false);
            assert!(doc.tree.is_none() && doc.error.is_some());
        }
        let doc = read("{}\n\n{oops}\n".into(), true);
        assert!(doc.error.is_some_and(|e| e.starts_with("line 3:")));
    }

    #[test]
    fn reads_json_lines_as_a_list() {
        let doc = read("\u{feff}{\"a\":1}\n{\"a\":2}\n".into(), true);
        assert_eq!(doc.tree.map(|t| t.children.len()), Some(2));
    }
}
