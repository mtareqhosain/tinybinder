//! Export to a standalone HTML page or a Word document.

use std::{
    fs,
    io::{Cursor, Write},
};

use comrak::{Arena, Node, nodes::NodeValue, parse_document};
use zip::{ZipWriter, write::SimpleFileOptions};

use crate::{CoreError, DocId, Hub, render};

const STYLE: &str = "body{max-width:820px;margin:32px auto;padding:0 16px;font:15px/1.55 -apple-system,sans-serif}\
table{border-collapse:collapse}th,td{border:1px solid #ccc;padding:4px 10px}\
pre{background:#f4f6f8;padding:12px;overflow-x:auto}img{max-width:100%}";

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
}

fn xml(s: &str) -> String {
    render::escape(&s.replace(|c: char| c.is_control() && c != '\t', ""))
}

fn run(out: &mut String, text: &str, s: Style) {
    out.push_str("<w:r><w:rPr>");
    if s.code {
        out.push_str(r#"<w:rFonts w:ascii="Menlo" w:hAnsi="Menlo"/><w:sz w:val="18"/>"#);
    }
    for (on, tag) in [
        (s.bold, "<w:b/>"),
        (s.italic, "<w:i/>"),
        (s.strike, "<w:strike/>"),
    ] {
        if on {
            out.push_str(tag);
        }
    }
    out.push_str(r#"</w:rPr><w:t xml:space="preserve">"#);
    out.push_str(&xml(text));
    out.push_str("</w:t></w:r>");
}

fn inline<'a>(out: &mut String, node: Node<'a>, style: Style) {
    for child in node.children() {
        let mut s = style;
        match &child.data().value {
            NodeValue::Text(t) => run(out, t, s),
            NodeValue::Code(c) => {
                s.code = true;
                run(out, &c.literal, s);
            }
            NodeValue::Math(m) => run(out, &m.literal, s),
            NodeValue::SoftBreak => run(out, " ", s),
            NodeValue::LineBreak => out.push_str("<w:r><w:br/></w:r>"),
            NodeValue::Strong(_) => s.bold = true,
            NodeValue::Emph(_) => s.italic = true,
            NodeValue::Strikethrough(_) => s.strike = true,
            _ => {}
        }
        inline(out, child, s);
    }
}

fn paragraph(out: &mut String, props: &str, fill: impl FnOnce(&mut String)) {
    out.push_str("<w:p><w:pPr>");
    out.push_str(props);
    out.push_str("</w:pPr>");
    fill(out);
    out.push_str("</w:p>");
}

fn indent(depth: usize) -> String {
    format!(r#"<w:ind w:left="{}"/>"#, depth * 360)
}

fn block<'a>(out: &mut String, node: Node<'a>, depth: usize, marker: &mut Option<String>) {
    match &node.data().value {
        NodeValue::FrontMatter(_) => {}
        NodeValue::Heading(h) => {
            let props = format!(r#"<w:pStyle w:val="Heading{}"/>"#, h.level);
            paragraph(out, &props, |o| inline(o, node, Style::default()));
        }
        NodeValue::Paragraph => paragraph(out, &indent(depth), |o| {
            if let Some(m) = marker.take() {
                run(o, &m, Style::default());
            }
            inline(o, node, Style::default());
        }),
        NodeValue::CodeBlock(c) => {
            for line in c.literal.lines() {
                let props = format!(r#"<w:spacing w:after="0"/>{}"#, indent(depth));
                let style = Style {
                    code: true,
                    ..Style::default()
                };
                paragraph(out, &props, |o| run(o, line, style));
            }
        }
        NodeValue::List(list) => {
            for (i, item) in node.children().enumerate() {
                let mut marker = Some(match (&item.data().value, list.list_type) {
                    (NodeValue::TaskItem(t), _) if t.symbol.is_some() => "☒ ".to_string(),
                    (NodeValue::TaskItem(_), _) => "☐ ".to_string(),
                    (_, comrak::nodes::ListType::Ordered) => format!("{}. ", list.start + i),
                    _ => "• ".to_string(),
                });
                for child in item.children() {
                    block(out, child, depth + 1, &mut marker);
                }
            }
        }
        NodeValue::Table(_) => {
            out.push_str(r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:tblBorders>"#);
            for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                out.push_str(&format!(
                    r#"<w:{side} w:val="single" w:sz="4" w:color="BBBBBB"/>"#
                ));
            }
            out.push_str("</w:tblBorders></w:tblPr>");
            for row in node.children() {
                let header = matches!(row.data().value, NodeValue::TableRow(ref r) if r.header);
                out.push_str("<w:tr>");
                for cell in row.children() {
                    out.push_str("<w:tc>");
                    let style = Style {
                        bold: header,
                        ..Style::default()
                    };
                    paragraph(out, "", |o| inline(o, cell, style));
                    out.push_str("</w:tc>");
                }
                out.push_str("</w:tr>");
            }
            // Word needs a paragraph between adjacent tables.
            out.push_str("</w:tbl><w:p/>");
        }
        _ => {
            for child in node.children() {
                block(out, child, depth, marker);
            }
        }
    }
}

fn docx(markdown: &str) -> Result<Vec<u8>, CoreError> {
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &render::options(false));
    let mut body = String::new();
    block(&mut body, root, 0, &mut None);

    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let headings: String = (1..=6)
        .map(|n| {
            format!(
                r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:sz w:val="{}"/></w:rPr></w:style>"#,
                n - 1,
                36 - n * 3
            )
        })
        .collect();
    let files = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string(),
        ),
        (
            "word/_rels/document.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.to_string(),
        ),
        ("word/styles.xml", format!(r#"<w:styles xmlns:w="{W}">{headings}</w:styles>"#)),
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134"/></w:sectPr></w:body></w:document>"#)),
    ];
    let failed = |e: String| CoreError::Invalid(format!("cannot write Word file: {e}"));
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        zip.start_file(name, SimpleFileOptions::default())
            .map_err(|e| failed(e.to_string()))?;
        zip.write_all(content.as_bytes())
            .map_err(|e| failed(e.to_string()))?;
    }
    Ok(zip
        .finish()
        .map_err(|e| failed(e.to_string()))?
        .into_inner())
}

impl Hub {
    /// A Word document. Diagrams and formulas appear as their source text.
    pub fn export_docx(&self, id: DocId) -> Result<Vec<u8>, CoreError> {
        docx(&self.markdown_of(id)?)
    }

    /// A single HTML file with styles inline. `text` replaces the content on disk.
    pub fn export_html(&self, id: DocId, text: Option<&str>) -> Result<String, CoreError> {
        let doc = self.open(id)?;
        let body = match text {
            Some(text) => self.preview(id, text)?.html,
            None => doc.html.clone(),
        };
        Ok(format!(
            "<!doctype html>\n<html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\"><title>{}</title><style>{STYLE}</style></head><body>\n{body}</body></html>\n",
            render::escape(&doc.meta.title),
        ))
    }

    /// Writes an export chosen by the file extension, `.md`, `.docx` or `.html`, never over the
    /// document itself. `text` is unsaved content to export instead of the file.
    pub fn export(
        &self,
        id: DocId,
        text: Option<&str>,
        path: &std::path::Path,
    ) -> Result<(), CoreError> {
        let markdown = self.markdown_of(id)?;
        let source = self.open(id)?.meta.path.clone();
        if fs::canonicalize(path).is_ok_and(|p| p == source) {
            return Err(CoreError::Invalid("choose a different file".into()));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let bytes = match ext.to_ascii_lowercase().as_str() {
            "docx" => match text {
                Some(text) => docx(text)?,
                None => self.export_docx(id)?,
            },
            "html" => self.export_html(id, text)?.into_bytes(),
            "md" => text.map_or(markdown, str::to_string).into_bytes(),
            _ => return Err(CoreError::Invalid("export to .md, .docx or .html".into())),
        };
        fs::write(path, bytes).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}
