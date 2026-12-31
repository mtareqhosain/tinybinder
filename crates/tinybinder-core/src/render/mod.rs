//! Markdown to sanitized HTML.
//!
//! Highlighted code, formulas and diagrams are generated separately from the user's HTML:
//! they are replaced by placeholders, the rest is sanitized, and then they are filled in.

mod code;
mod math;
mod mermaid;
mod sanitize;

use std::{
    hash::{BuildHasher, RandomState},
    path::Path,
};

use comrak::{Anchorizer, Arena, Node, Options, format_html, nodes::NodeValue, parse_document};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::{CoreError, DocId, Heading, RenderWarning};

/// Address of the image protocol; Windows webviews spell custom schemes differently.
const ASSETS: &str = if cfg!(windows) {
    "http://tinybinder-asset.localhost/"
} else {
    "tinybinder-asset://localhost/"
};

/// Code blocks highlighted per document; the rest are shown plain to stay fast.
const MAX_HIGHLIGHTED_BLOCKS: usize = 500;

/// Prefix of heading ids, so documents cannot collide with the app's own ids.
const PREFIX: &str = "h-";

/// Where a link points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Document.
    pub doc: DocId,
    /// Heading inside it.
    pub anchor: Option<String>,
}

/// Looks up link targets for the document being rendered.
pub trait LinkResolver {
    /// `wiki` is true for `[[...]]` links.
    fn resolve(&self, target: &str, wiki: bool) -> Option<Target>;
    /// Folder of the document, used for relative images.
    fn dir(&self) -> Option<&Path>;
}

/// Result of rendering.
#[derive(Debug, Clone, Default)]
pub struct Rendered {
    /// Sanitized HTML.
    pub html: String,
    /// Table of contents.
    pub toc: Vec<Heading>,
    /// Problems found.
    pub warnings: Vec<RenderWarning>,
}

pub(crate) struct Analysis {
    pub headings: Vec<(u8, String)>,
    pub links: Vec<(String, bool)>,
}

pub(crate) fn options(dollar_math: bool) -> Options<'static> {
    let mut o = Options::default();
    o.extension.table = true;
    o.extension.strikethrough = true;
    o.extension.tasklist = true;
    o.extension.autolink = true;
    o.extension.footnotes = true;
    o.extension.alerts = true;
    o.extension.wikilinks_title_after_pipe = true;
    o.extension.math_code = true;
    o.extension.math_dollars = dollar_math;
    o.extension.header_id_prefix = Some(PREFIX.to_string());
    o.extension.header_id_prefix_in_href = true;
    o.extension.front_matter_delimiter = Some("---".to_string());
    // Raw HTML is passed through here and cleaned by `sanitize`.
    o.render.r#unsafe = true;
    o
}

fn text_of<'a>(node: Node<'a>) -> String {
    let mut out = String::new();
    for n in node.descendants() {
        match &n.data().value {
            NodeValue::Text(t) => out.push_str(t),
            NodeValue::Code(c) => out.push_str(&c.literal),
            NodeValue::Math(m) => out.push_str(&m.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

fn is_external(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

fn decode(url: &str) -> String {
    percent_decode_str(url).decode_utf8_lossy().into_owned()
}

fn is_doc_link(url: &str) -> bool {
    let path = url
        .split('#')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    path.ends_with(".md") || path.ends_with(".markdown")
}

/// Headings and links, without rendering.
pub(crate) fn analyze(body: &str) -> Analysis {
    let arena = Arena::new();
    let root = parse_document(&arena, body, &options(false));
    let mut out = Analysis {
        headings: Vec::new(),
        links: Vec::new(),
    };
    for node in root.descendants() {
        match &node.data().value {
            NodeValue::Heading(h) => out.headings.push((h.level, text_of(node))),
            NodeValue::WikiLink(l) => out.links.push((decode(&l.url), true)),
            NodeValue::Link(l) if !is_external(&l.url) && is_doc_link(&l.url) => {
                out.links.push((decode(&l.url), false));
            }
            _ => {}
        }
    }
    out
}

enum Slot {
    Code {
        lang: String,
        text: String,
    },
    Math {
        tex: String,
        block: bool,
        line: usize,
    },
    Mermaid {
        text: String,
        line: usize,
    },
}

/// Markdown renderer. Cheap to share between threads.
pub struct Renderer {
    code: code::Highlighter,
    math: math::Math,
    mermaid: mermaid::Mermaid,
}

impl Renderer {
    /// Loads grammars and sets up the converters.
    pub fn new() -> Result<Self, CoreError> {
        Ok(Self {
            code: code::Highlighter::new(),
            math: math::Math::new()?,
            mermaid: mermaid::Mermaid::new(),
        })
    }

    /// Renders a document. Parts that fail are shown as source with a warning.
    pub fn render(&self, src: &str, dollar_math: bool, links: &dyn LinkResolver) -> Rendered {
        let options = options(dollar_math);
        let arena = Arena::new();
        let root = parse_document(&arena, src, &options);
        let nonce = RandomState::new().hash_one(src.len());
        let marker = |n: usize| format!("tinybinder-slot-{nonce:016x}-{n}-end");
        let mut slots = Vec::new();
        let mut out = Rendered::default();
        let mut anchors = Anchorizer::new();

        for node in root.descendants() {
            let line = node.data().sourcepos.start.line;
            if let NodeValue::Heading(h) = &node.data().value {
                let text = text_of(node);
                out.toc.push(Heading {
                    level: h.level,
                    anchor: format!("{PREFIX}{}", anchors.anchorize(&text)),
                    text,
                });
                continue;
            }
            let value = &mut node.data_mut().value;
            match value {
                NodeValue::CodeBlock(block) => {
                    let lang = block
                        .info
                        .split([' ', ',', '{'])
                        .next()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let text = std::mem::take(&mut block.literal);
                    let literal = marker(slots.len());
                    slots.push(match lang.as_str() {
                        "mermaid" => Slot::Mermaid { text, line },
                        "math" => Slot::Math {
                            tex: text,
                            block: true,
                            line,
                        },
                        _ => Slot::Code { lang, text },
                    });
                    *value = NodeValue::Raw(literal);
                }
                NodeValue::Math(m) => {
                    let literal = marker(slots.len());
                    slots.push(Slot::Math {
                        tex: std::mem::take(&mut m.literal),
                        block: m.display_math,
                        line,
                    });
                    *value = NodeValue::Raw(literal);
                }
                NodeValue::WikiLink(l) => {
                    let target = decode(&l.url);
                    l.url = match links.resolve(&target, true) {
                        Some(t) => doc_url(&t),
                        None => broken(&mut out.warnings, target),
                    };
                }
                NodeValue::Link(l) => {
                    if let Some(anchor) = l.url.strip_prefix('#') {
                        if !anchor.starts_with("fn") && !anchor.starts_with(PREFIX) {
                            l.url = format!("#{PREFIX}{anchor}");
                        }
                    } else if !is_external(&l.url) && is_doc_link(&l.url) {
                        let target = decode(&l.url);
                        l.url = match links.resolve(&target, false) {
                            Some(t) => doc_url(&t),
                            None => broken(&mut out.warnings, target),
                        };
                    }
                }
                NodeValue::Image(l) if !is_external(&l.url) => {
                    if let Some(dir) = links.dir() {
                        let path = crate::library::normalize(&dir.join(decode(&l.url)));
                        let path = utf8_percent_encode(&path.to_string_lossy(), NON_ALPHANUMERIC)
                            .to_string();
                        l.url = format!("{ASSETS}{path}");
                    }
                }
                _ => {}
            }
        }

        let mut html = String::new();
        if format_html(root, &options, &mut html).is_err() {
            html = String::from("<p>Rendering failed.</p>");
        }
        let mut html = sanitize::document(&html);
        let mut highlighted = 0;
        for (n, slot) in slots.into_iter().enumerate() {
            let filled = match slot {
                Slot::Code { lang, text } => {
                    highlighted += 1;
                    let lang = if highlighted > MAX_HIGHLIGHTED_BLOCKS {
                        ""
                    } else {
                        &lang
                    };
                    self.code.html(lang, &text)
                }
                Slot::Math { tex, block, line } => {
                    self.math.html(&tex, block).unwrap_or_else(|msg| {
                        out.warnings.push(RenderWarning::Math { line, msg });
                        self.code.html("latex", &tex)
                    })
                }
                Slot::Mermaid { text, line } => self.mermaid.html(&text).unwrap_or_else(|msg| {
                    out.warnings.push(RenderWarning::Mermaid { line, msg });
                    self.code.html("", &text)
                }),
            };
            html = html.replacen(&marker(n), &filled, 1);
        }
        out.html = html;
        out
    }
}

fn doc_url(t: &Target) -> String {
    match &t.anchor {
        Some(a) if !a.is_empty() => {
            format!("#doc/{}/{PREFIX}{}", t.doc, Anchorizer::new().anchorize(a))
        }
        _ => format!("#doc/{}", t.doc),
    }
}

fn broken(warnings: &mut Vec<RenderWarning>, target: String) -> String {
    warnings.push(RenderWarning::BrokenLink { target });
    "#broken".to_string()
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
