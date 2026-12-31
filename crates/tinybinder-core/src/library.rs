//! The set of documents found under the configured folders.

use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

use ignore::{WalkBuilder, overrides::OverrideBuilder};
use serde::Deserialize;

use crate::{
    CoreError, DocId, DocKind, DocMeta, DocRef, ScanIssue, Target,
    config::Config,
    render::{Analysis, analyze},
};

/// Files larger than this are skipped.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Tables are not read until opened, so they may be larger.
const MAX_TABLE_BYTES: u64 = 32 * 1024 * 1024;
/// Word and PDF files are not read until needed either.
const MAX_BINARY_BYTES: u64 = 64 * 1024 * 1024;
/// Folders that are never searched.
pub(crate) const SKIP_DIRS: [&str; 3] = ["node_modules", "target", ".git"];

#[derive(Debug, Clone)]
pub(crate) struct Doc {
    pub meta: DocMeta,
    pub headings: Vec<String>,
    pub links: Vec<(String, bool)>,
}

/// Documents and the folders they came from.
#[derive(Debug, Default)]
pub struct Library {
    roots: Vec<PathBuf>,
    docs: HashMap<DocId, Doc>,
    by_name: HashMap<String, Vec<DocId>>,
}

#[derive(Debug, Default, Deserialize)]
struct FrontMatter {
    name: Option<String>,
    title: Option<String>,
    tags: Option<Tags>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Tags {
    One(String),
    Many(Vec<String>),
}

/// Splits a leading `---` block from the body.
pub(crate) fn split_front_matter(src: &str) -> (Option<&str>, &str) {
    let Some(rest) = src
        .strip_prefix("---\n")
        .or_else(|| src.strip_prefix("---\r\n"))
    else {
        return (None, src);
    };
    let mut pos = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (Some(&rest[..pos]), &rest[pos + line.len()..]);
        }
        pos += line.len();
    }
    (None, src)
}

fn kind_of(path: &Path) -> Option<DocKind> {
    // Word leaves `~$name.docx` lock files next to open documents.
    if path.file_name()?.to_string_lossy().starts_with("~$") {
        return None;
    }
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "md" | "markdown" => DocKind::Markdown,
            "csv" | "tsv" => DocKind::Table,
            "docx" | "doc" | "rtf" | "odt" => DocKind::Word,
            "pdf" => DocKind::Pdf,
            "json" | "jsonl" | "ndjson" => DocKind::Json,
            "yaml" | "yml" => DocKind::Yaml,
            "txt" | "text" | "log" | "sql" | "toml" | "ini" | "conf" | "cfg" | "xml" | "sh"
            | "py" => DocKind::Text,
            _ => return None,
        },
    )
}

/// Whether the file is edited as the text on disk.
pub(crate) fn is_text(path: &Path) -> bool {
    !matches!(
        kind_of(path),
        None | Some(DocKind::Word) | Some(DocKind::Pdf)
    )
}

/// Whether the app lists this file.
pub(crate) fn is_doc(path: &Path) -> bool {
    kind_of(path).is_some()
}

/// Resolves `.` and `..` without touching the file system.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

impl Library {
    /// Walks every root. Unreadable files are reported and skipped.
    pub fn scan(cfg: &Config) -> Result<(Self, Vec<ScanIssue>), CoreError> {
        let mut lib = Self::default();
        let mut issues = Vec::new();
        for (index, root) in cfg.roots.iter().enumerate() {
            let dir = match fs::canonicalize(&root.path) {
                Ok(dir) => dir,
                Err(e) => {
                    issues.push(ScanIssue {
                        path: root.path.clone(),
                        msg: e.to_string(),
                    });
                    lib.roots.push(root.path.clone());
                    continue;
                }
            };
            lib.roots.push(dir.clone());
            let mut globs = OverrideBuilder::new(&dir);
            for glob in &cfg.ignore {
                // In an override set, `!` means "exclude".
                globs
                    .add(&format!("!{glob}"))
                    .map_err(|e| CoreError::Config(e.to_string()))?;
            }
            let globs = globs
                .build()
                .map_err(|e| CoreError::Config(e.to_string()))?;
            let walk = WalkBuilder::new(&dir)
                .overrides(globs)
                .filter_entry(|e| !SKIP_DIRS.iter().any(|skip| e.file_name() == *skip))
                .build();
            for entry in walk {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) => {
                        issues.push(ScanIssue {
                            path: dir.clone(),
                            msg: e.to_string(),
                        });
                        continue;
                    }
                };
                // Symlinks are not followed, so nothing outside the root gets in.
                let is_file = entry.file_type().is_some_and(|t| t.is_file());
                if is_file && is_doc(entry.path()) {
                    lib.add(index, &dir, entry.path(), &mut issues);
                }
            }
        }
        // Added after the folders, so a file inside one is listed only there.
        for path in &cfg.files {
            match fs::canonicalize(path) {
                Ok(path) if path.is_file() && is_doc(&path) => {
                    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                    lib.add(cfg.roots.len(), &dir, &path, &mut issues);
                }
                Ok(_) => {}
                Err(e) => issues.push(ScanIssue {
                    path: path.clone(),
                    msg: e.to_string(),
                }),
            }
        }
        Ok((lib, issues))
    }

    fn add(&mut self, root: usize, dir: &Path, path: &Path, issues: &mut Vec<ScanIssue>) {
        let id = DocId::of(path);
        if self.docs.contains_key(&id) {
            return;
        }
        let mut issue = |msg: String| {
            issues.push(ScanIssue {
                path: path.to_path_buf(),
                msg,
            })
        };
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(e) => return issue(e.to_string()),
        };
        let kind = match kind_of(path) {
            Some(DocKind::Markdown) | None => None,
            Some(kind) => Some(kind),
        };
        if let Some(kind) = kind {
            let limit = match kind {
                DocKind::Table => MAX_TABLE_BYTES,
                DocKind::Json | DocKind::Yaml | DocKind::Text => MAX_BYTES,
                _ => MAX_BINARY_BYTES,
            };
            if meta.len() > limit {
                return issue(format!("skipped: {} bytes", meta.len()));
            }
            return self.add_unread(kind, root, dir, path, &meta);
        }
        if meta.len() > MAX_BYTES {
            return issue(format!("skipped: {} bytes", meta.len()));
        }
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => return issue(e.to_string()),
        };
        let (front, body) = split_front_matter(&text);
        let front = match front.map(serde_saphyr::from_str::<FrontMatter>) {
            Some(Ok(front)) => front,
            Some(Err(e)) => {
                issue(format!("frontmatter: {e}"));
                FrontMatter::default()
            }
            None => FrontMatter::default(),
        };
        let Analysis { headings, links } = analyze(body);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = front
            .title
            .or_else(|| headings.iter().find(|h| h.0 == 1).map(|h| h.1.clone()))
            .unwrap_or_else(|| stem.clone());
        let meta = DocMeta {
            id,
            kind: DocKind::Markdown,
            root,
            path: path.to_path_buf(),
            rel_path: path.strip_prefix(dir).unwrap_or(path).to_path_buf(),
            title,
            name: front.name.clone(),
            tags: match front.tags {
                Some(Tags::One(t)) => vec![t],
                Some(Tags::Many(t)) => t,
                None => Vec::new(),
            },
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            bytes: meta.len(),
            content_hash: blake3::hash(text.as_bytes()).into(),
        };
        for key in front.name.into_iter().chain([stem]) {
            let ids = self.by_name.entry(key.to_lowercase()).or_default();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        self.docs.insert(
            id,
            Doc {
                meta,
                headings: headings.into_iter().map(|h| h.1).collect(),
                links,
            },
        );
    }

    // Size and time stand in for the content hash, so the file is not read here.
    fn add_unread(
        &mut self,
        kind: DocKind,
        root: usize,
        dir: &Path,
        path: &Path,
        meta: &fs::Metadata,
    ) {
        let id = DocId::of(path);
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let stamp = format!("{} {} {modified:?}", path.display(), meta.len());
        let meta = DocMeta {
            id,
            kind,
            root,
            path: path.to_path_buf(),
            rel_path: path.strip_prefix(dir).unwrap_or(path).to_path_buf(),
            title: path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            name: None,
            tags: Vec::new(),
            modified,
            bytes: meta.len(),
            content_hash: blake3::hash(stamp.as_bytes()).into(),
        };
        self.docs.insert(
            id,
            Doc {
                meta,
                headings: Vec::new(),
                links: Vec::new(),
            },
        );
    }

    /// All documents, ordered by root and path.
    pub fn list(&self) -> Vec<DocMeta> {
        let mut all: Vec<_> = self.docs.values().map(|d| d.meta.clone()).collect();
        all.sort_by(|a, b| (a.root, &a.rel_path).cmp(&(b.root, &b.rel_path)));
        all
    }

    /// Metadata of one document.
    pub fn get(&self, id: DocId) -> Result<&DocMeta, CoreError> {
        self.docs
            .get(&id)
            .map(|d| &d.meta)
            .ok_or(CoreError::NotFound(id))
    }

    pub(crate) fn docs(&self) -> impl Iterator<Item = &Doc> {
        self.docs.values()
    }

    /// Canonical root folders.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Reference to a document, if it exists.
    pub fn doc_ref(&self, id: DocId) -> Option<DocRef> {
        self.docs.get(&id).map(|d| DocRef {
            id,
            title: d.meta.title.clone(),
            path: d.meta.path.clone(),
        })
    }

    /// Resolves a link written in document `from`.
    pub fn resolve(&self, from: DocId, target: &str, wiki: bool) -> Option<Target> {
        let (path, anchor) = match target.split_once('#') {
            Some((p, a)) => (p, Some(a.to_string())),
            None => (target, None),
        };
        if path.is_empty() {
            return Some(Target { doc: from, anchor });
        }
        let base = self.docs.get(&from)?;
        let doc = if wiki {
            let ids = self.by_name.get(&path.trim().to_lowercase())?;
            // Prefer the same root, then the longest shared path.
            *ids.iter().max_by_key(|id| {
                let other = &self.docs[*id].meta;
                let shared = other
                    .path
                    .components()
                    .zip(base.meta.path.components())
                    .take_while(|(a, b)| a == b)
                    .count();
                (
                    other.root == base.meta.root,
                    shared,
                    std::cmp::Reverse(&other.path),
                )
            })?
        } else {
            let id = DocId::of(&normalize(&base.meta.path.parent()?.join(path)));
            self.docs.contains_key(&id).then_some(id)?
        };
        Some(Target { doc, anchor })
    }

    /// Documents that link to `id`.
    pub fn backlinks(&self, id: DocId) -> Vec<DocRef> {
        let mut out: Vec<_> = self
            .docs
            .values()
            .filter(|d| d.meta.id != id)
            .filter(|d| {
                d.links.iter().any(|(t, wiki)| {
                    self.resolve(d.meta.id, t, *wiki)
                        .is_some_and(|t| t.doc == id)
                })
            })
            .filter_map(|d| self.doc_ref(d.meta.id))
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Canonical path of an image, only if it lies inside a root.
    pub fn asset(&self, path: &Path) -> Result<PathBuf, CoreError> {
        let real = fs::canonicalize(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let image = real.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["png", "jpg", "jpeg", "gif", "webp", "svg"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        });
        if image && self.roots.iter().any(|r| real.starts_with(r)) {
            Ok(real)
        } else {
            Err(CoreError::OutsideRoot(real))
        }
    }
}
