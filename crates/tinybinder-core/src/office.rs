//! Reads Word documents as Markdown. `.docx` is parsed here; `.doc`, `.rtf` and `.odt` are
//! first converted to `.docx` by the converter that ships with macOS.
//!
//! Text, headings, lists, tables, bold, italic and web links survive. Page layout, images,
//! comments and deleted tracked changes do not.

use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read},
    path::Path,
    process::Command,
};

use roxmltree::{Document, Node};

use crate::CoreError;

/// Largest XML part that is read, so a crafted archive cannot exhaust memory.
const MAX_PART: u64 = 32 * 1024 * 1024;
/// Deepest nesting followed inside a document.
const MAX_DEPTH: usize = 32;

fn invalid(what: impl std::fmt::Display) -> CoreError {
    CoreError::Invalid(format!("cannot read this document: {what}"))
}

/// The document as Markdown.
pub(crate) fn markdown(path: &Path) -> Result<String, CoreError> {
    let is_docx = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"));
    let bytes = if is_docx {
        fs::read(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?
    } else {
        textutil(path)?
    };
    from_docx(&bytes)
}

fn textutil(path: &Path) -> Result<Vec<u8>, CoreError> {
    if !cfg!(target_os = "macos") {
        return Err(invalid("only .docx can be read on this system"));
    }
    let out = Command::new("/usr/bin/textutil")
        .args(["-convert", "docx", "-stdout"])
        // The path is absolute, so it can never be read as an option.
        .arg(path)
        .output()
        .map_err(invalid)?;
    if out.status.success() && !out.stdout.is_empty() {
        Ok(out.stdout)
    } else {
        Err(invalid("conversion failed"))
    }
}

fn part(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut text = String::new();
    zip.by_name(name)
        .ok()?
        .take(MAX_PART)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

// Word namespaces differ between writers, so elements are matched by local name.
fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.tag_name().name() == name)
}

fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}

fn val<'a>(node: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    attr(child(node, name)?, "val")
}

#[derive(Default)]
struct Parts {
    /// Style id to heading level.
    headings: HashMap<String, usize>,
    /// `(list id, level)` pairs that are numbered rather than bulleted.
    numbered: HashMap<(String, String), bool>,
    /// Relationship id to web address.
    links: HashMap<String, String>,
}

fn heading_level(name: &str) -> Option<usize> {
    let name = name.to_ascii_lowercase().replace(' ', "");
    if name == "title" {
        return Some(1);
    }
    let level: usize = name.strip_prefix("heading")?.parse().ok()?;
    (1..=6).contains(&level).then_some(level)
}

fn parts(zip: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Parts {
    let mut out = Parts::default();
    if let Some(xml) = part(zip, "word/styles.xml")
        && let Ok(doc) = Document::parse(&xml)
    {
        for style in doc.descendants().filter(|n| n.tag_name().name() == "style") {
            if let (Some(id), Some(level)) = (
                attr(style, "styleId"),
                val(style, "name").and_then(heading_level),
            ) {
                out.headings.insert(id.to_string(), level);
            }
        }
    }
    if let Some(xml) = part(zip, "word/numbering.xml")
        && let Ok(doc) = Document::parse(&xml)
    {
        let mut lists: HashMap<&str, Vec<(&str, bool)>> = HashMap::new();
        let named = |name| {
            doc.descendants()
                .filter(move |n| n.tag_name().name() == name)
        };
        for list in named("abstractNum") {
            let Some(id) = attr(list, "abstractNumId") else {
                continue;
            };
            for level in list.children().filter(|c| c.tag_name().name() == "lvl") {
                let numbered = !matches!(val(level, "numFmt"), Some("bullet" | "none") | None);
                lists
                    .entry(id)
                    .or_default()
                    .push((attr(level, "ilvl").unwrap_or("0"), numbered));
            }
        }
        for num in named("num") {
            let (Some(id), Some(source)) = (attr(num, "numId"), val(num, "abstractNumId")) else {
                continue;
            };
            for (level, numbered) in lists.get(source).into_iter().flatten() {
                out.numbered
                    .insert((id.to_string(), (*level).to_string()), *numbered);
            }
        }
    }
    if let Some(xml) = part(zip, "word/_rels/document.xml.rels")
        && let Ok(doc) = Document::parse(&xml)
    {
        for rel in doc.descendants() {
            if let (Some(id), Some(target)) = (attr(rel, "Id"), attr(rel, "Target"))
                && ["http://", "https://", "mailto:"]
                    .iter()
                    .any(|s| target.starts_with(s))
            {
                out.links.insert(id.to_string(), target.to_string());
            }
        }
    }
    out
}

/// Stops document text from being read as Markdown.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Escapes what would start a block at the beginning of a line.
fn escape_start(line: &str) -> String {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && matches!(line[digits..].chars().next(), Some('.' | ')')) {
        format!("{}\\{}", &line[..digits], &line[digits..])
    } else if line.starts_with(['#', '-', '+', '=']) {
        format!("\\{line}")
    } else {
        line.to_string()
    }
}

/// Text with one formatting, so neighbouring runs can share their markers.
#[derive(PartialEq, Eq, Clone, Default)]
struct Format {
    bold: bool,
    italic: bool,
    link: Option<String>,
}

fn runs(
    node: Node<'_, '_>,
    parts: &Parts,
    link: Option<&str>,
    out: &mut Vec<(Format, String)>,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in node.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "r" => {
                let props = child(c, "rPr");
                let on = |name| {
                    props
                        .and_then(|p| child(p, name))
                        .is_some_and(|n| !matches!(attr(n, "val"), Some("0" | "false" | "none")))
                };
                let format = Format {
                    bold: on("b"),
                    italic: on("i"),
                    link: link.map(str::to_string),
                };
                for piece in c.children() {
                    let text = match piece.tag_name().name() {
                        "t" => escape(piece.text().unwrap_or_default()),
                        "tab" => " ".to_string(),
                        "br" | "cr" => "\n".to_string(),
                        "drawing" | "pict" | "object" => "\\[image\\]".to_string(),
                        _ => continue,
                    };
                    match out.last_mut() {
                        Some((last, all)) if *last == format => all.push_str(&text),
                        _ => out.push((format.clone(), text)),
                    }
                }
            }
            "hyperlink" => {
                let target = attr(c, "id").and_then(|id| parts.links.get(id));
                runs(c, parts, target.map(String::as_str), out, depth + 1);
            }
            // Deleted tracked changes are left out; everything else is looked into.
            "del" | "moveFrom" | "pPr" => {}
            _ => runs(c, parts, link, out, depth + 1),
        }
    }
}

fn inline(paragraph: Node<'_, '_>, parts: &Parts) -> String {
    let mut pieces = Vec::new();
    runs(paragraph, parts, None, &mut pieces, 0);
    let mut out = String::new();
    for (format, text) in pieces {
        // Markers must touch the text, so outer spaces stay outside them.
        let core = text.trim();
        if core.is_empty() {
            out.push_str(&text);
            continue;
        }
        let lead = &text[..text.len() - text.trim_start().len()];
        let tail = &text[text.trim_end().len()..];
        let mut marked = core.to_string();
        if format.italic {
            marked = format!("*{marked}*");
        }
        if format.bold {
            marked = format!("**{marked}**");
        }
        if let Some(url) = format.link {
            marked = format!("[{marked}](<{}>)", url.replace(['<', '>'], ""));
        }
        out.push_str(lead);
        out.push_str(&marked);
        out.push_str(tail);
    }
    out.trim().to_string()
}

fn table(node: Node<'_, '_>, parts: &Parts, out: &mut String) {
    let rows: Vec<Vec<String>> = node
        .children()
        .filter(|c| c.tag_name().name() == "tr")
        .map(|row| {
            row.children()
                .filter(|c| c.tag_name().name() == "tc")
                .map(|cell| {
                    cell.descendants()
                        .filter(|p| p.tag_name().name() == "p")
                        .map(|p| inline(p, parts).replace('\n', " "))
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return;
    }
    for (i, row) in rows.iter().enumerate() {
        out.push('|');
        for column in 0..width {
            out.push(' ');
            out.push_str(row.get(column).map_or("", String::as_str));
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(width));
            out.push('\n');
        }
    }
    out.push('\n');
}

fn blocks(node: Node<'_, '_>, parts: &Parts, out: &mut String, in_list: &mut bool, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in node.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "p" => {
                let text = inline(c, parts);
                if text.is_empty() {
                    continue;
                }
                let props = child(c, "pPr");
                let heading = props
                    .and_then(|p| val(p, "pStyle"))
                    .and_then(|s| parts.headings.get(s).copied().or_else(|| heading_level(s)));
                let list = props.and_then(|p| child(p, "numPr")).and_then(|n| {
                    let id = val(n, "numId")?;
                    (id != "0").then(|| (id, val(n, "ilvl").unwrap_or("0")))
                });
                if *in_list && (heading.is_some() || list.is_none()) {
                    out.push('\n');
                }
                *in_list = false;
                if let Some(level) = heading {
                    out.push_str(&"#".repeat(level));
                    out.push(' ');
                    out.push_str(&text.replace('\n', " "));
                    out.push_str("\n\n");
                } else if let Some((id, level)) = list {
                    let numbered = parts.numbered.get(&(id.to_string(), level.to_string()));
                    out.push_str(&"   ".repeat(level.parse::<usize>().unwrap_or(0).min(8)));
                    out.push_str(if numbered == Some(&true) { "1. " } else { "- " });
                    out.push_str(&text.replace('\n', " "));
                    out.push('\n');
                    *in_list = true;
                } else {
                    let lines: Vec<String> = text.lines().map(escape_start).collect();
                    out.push_str(&lines.join("\\\n"));
                    out.push_str("\n\n");
                }
            }
            "tbl" => {
                if std::mem::take(in_list) {
                    out.push('\n');
                }
                table(c, parts, out);
            }
            _ => blocks(c, parts, out, in_list, depth + 1),
        }
    }
}

fn from_docx(bytes: &[u8]) -> Result<String, CoreError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    let parts = parts(&mut zip);
    let xml = part(&mut zip, "word/document.xml").ok_or_else(|| invalid("no document text"))?;
    let doc = Document::parse(&xml).map_err(invalid)?;
    let body = child(doc.root_element(), "body").ok_or_else(|| invalid("no document body"))?;
    let mut out = String::new();
    blocks(body, &parts, &mut out, &mut false, 0);
    Ok(out)
}
