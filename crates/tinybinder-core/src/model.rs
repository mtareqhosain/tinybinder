use std::{path::PathBuf, time::SystemTime};

use serde::{Serialize, Serializer};

/// Stable id of a document: a hash of its canonical path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(pub u64);

impl DocId {
    /// Id for a canonical path.
    pub fn of(path: &std::path::Path) -> Self {
        let hash = blake3::hash(path.as_os_str().as_encoded_bytes());
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&hash.as_bytes()[..8]);
        Self(u64::from_le_bytes(bytes))
    }

    /// Parses the hexadecimal form.
    pub fn parse(s: &str) -> Option<Self> {
        u64::from_str_radix(s, 16).ok().map(Self)
    }
}

impl std::fmt::Display for DocId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

// A string, because JavaScript numbers cannot hold a u64.
impl Serialize for DocId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// What a file is shown as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    /// Markdown.
    Markdown,
    /// CSV or TSV.
    Table,
    /// Word, RTF or OpenDocument text, shown read-only.
    Word,
    /// PDF.
    Pdf,
    /// JSON or JSON Lines.
    Json,
    /// YAML.
    Yaml,
    /// Other plain text.
    Text,
}

/// Metadata of one document.
#[derive(Debug, Clone, Serialize)]
pub struct DocMeta {
    /// Id.
    pub id: DocId,
    /// Kind of file.
    pub kind: DocKind,
    /// Index of the root folder in the configuration.
    pub root: usize,
    /// Canonical path.
    pub path: PathBuf,
    /// Path relative to the root.
    #[serde(serialize_with = "forward_slashes")]
    pub rel_path: PathBuf,
    /// Frontmatter title, first heading or file name.
    pub title: String,
    /// Frontmatter `name`.
    pub name: Option<String>,
    /// Frontmatter tags.
    pub tags: Vec<String>,
    /// Last modification time.
    #[serde(skip)]
    pub modified: SystemTime,
    /// Size in bytes.
    pub bytes: u64,
    /// Hash of the content.
    #[serde(skip)]
    pub content_hash: [u8; 32],
}

/// One heading of a document.
#[derive(Debug, Clone, Serialize)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// Plain text.
    pub text: String,
    /// Element id in the rendered page.
    pub anchor: String,
}

/// A problem that did not stop rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RenderWarning {
    /// A diagram could not be drawn; its source is shown.
    Mermaid {
        /// Line in the source file.
        line: usize,
        /// Reason.
        msg: String,
    },
    /// A formula could not be converted; its source is shown.
    Math {
        /// Line in the source file.
        line: usize,
        /// Reason.
        msg: String,
    },
    /// A wikilink or relative Markdown link with no target.
    BrokenLink {
        /// Link target as written.
        target: String,
    },
}

/// A rendered document.
#[derive(Debug, Clone, Serialize)]
pub struct RenderedDoc {
    /// Metadata.
    pub meta: DocMeta,
    /// Sanitized HTML.
    pub html: String,
    /// Table of contents.
    pub toc: Vec<Heading>,
    /// Documents linking here.
    pub backlinks: Vec<DocRef>,
    /// Problems found.
    pub warnings: Vec<RenderWarning>,
}

/// A short reference to a document.
#[derive(Debug, Clone, Serialize)]
pub struct DocRef {
    /// Id.
    pub id: DocId,
    /// Title.
    pub title: String,
    /// Full path.
    pub path: PathBuf,
}

/// Part of a search snippet.
#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    /// Plain text.
    pub text: String,
    /// Whether it matched the query.
    pub hit: bool,
}

/// One search result.
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    /// The document.
    #[serde(flatten)]
    pub doc: DocRef,
    /// Snippet as plain-text segments, never HTML.
    pub snippet: Vec<Segment>,
    /// Relevance.
    pub score: f32,
    /// Other documents with identical content.
    pub duplicates: Vec<DocRef>,
}

/// A problem found while scanning.
#[derive(Debug, Clone, Serialize)]
pub struct ScanIssue {
    /// File or folder.
    pub path: PathBuf,
    /// Reason.
    pub msg: String,
}

fn forward_slashes<S: Serializer>(path: &std::path::Path, s: S) -> Result<S::Ok, S::Error> {
    if cfg!(windows) {
        s.serialize_str(&path.to_string_lossy().replace('\\', "/"))
    } else {
        path.serialize(s)
    }
}
