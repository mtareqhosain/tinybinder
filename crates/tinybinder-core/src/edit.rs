//! Writing documents. Every write stays inside a configured folder and is versioned.

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use serde::Serialize;
use similar::{ChangeTag, TextDiff};

use crate::{CoreError, DocId, Hub, Segment, Version, library::is_text};

/// Larger files would make the editor unusable.
const MAX_EDIT_BYTES: u64 = 8 * 1024 * 1024;

/// Text of a document as it is on disk.
#[derive(Debug, Clone, Serialize)]
pub struct Source {
    /// Full content.
    pub text: String,
    /// Hash of the content, passed back when saving to detect other edits.
    pub hash: String,
}

fn hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> CoreError {
    let path = path.to_path_buf();
    move |source| CoreError::Io { path, source }
}

/// Writes through a hidden temporary file, so a crash never leaves half a document.
fn write_atomic(path: &Path, text: &str) -> Result<(), CoreError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.tinybinder-tmp"));
    let result = (|| {
        fs::write(&temp, text)?;
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&temp, meta.permissions())?;
        }
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        // The original error matters more than a failed cleanup.
        let _ = fs::remove_file(&temp);
    }
    result.map_err(io_error(path))
}

impl Hub {
    /// Current text of a document.
    pub fn source(&self, id: DocId) -> Result<Source, CoreError> {
        let path = self.path_of(id)?;
        if fs::metadata(&path).map_err(io_error(&path))?.len() > MAX_EDIT_BYTES {
            return Err(CoreError::Invalid("too large to edit (over 8 MB)".into()));
        }
        let text = fs::read_to_string(&path).map_err(io_error(&path))?;
        Ok(Source {
            hash: hash(&text),
            text,
        })
    }

    /// Overwrites a document. Fails with [`CoreError::Conflict`] if the file no longer
    /// matches `base`, unless `base` is `None`. Returns the new hash.
    pub fn save(&self, id: DocId, text: &str, base: Option<&str>) -> Result<String, CoreError> {
        let path = self.path_of(id)?;
        // A file swapped for a symlink since the scan must not redirect the write.
        if fs::canonicalize(&path).map_err(io_error(&path))? != path {
            return Err(CoreError::OutsideRoot(path));
        }
        let old = fs::read_to_string(&path).map_err(io_error(&path))?;
        if base.is_some_and(|b| b != hash(&old)) {
            return Err(CoreError::Conflict);
        }
        if old != text {
            self.history().record(id, &old)?;
            write_atomic(&path, text)?;
            self.history().record(id, text)?;
            self.refresh()?;
        }
        Ok(hash(text))
    }

    /// Creates a new file at `rel`, relative to root number `root`. Never overwrites.
    pub fn create(&self, root: usize, rel: &str, text: &str) -> Result<DocId, CoreError> {
        let roots = self.roots();
        let base = roots
            .get(root)
            .ok_or_else(|| CoreError::Invalid("unknown folder".into()))?;
        let mut rel = PathBuf::from(rel.trim());
        // A name without a text file extension becomes Markdown.
        if !is_text(&rel) {
            rel.as_mut_os_string().push(".md");
        }
        // Hidden and skipped folders would make the file invisible to the app.
        let plain = rel.components().all(|c| match c {
            Component::Normal(part) => {
                let part = part.to_string_lossy();
                !part.starts_with('.') && !crate::library::SKIP_DIRS.contains(&part.as_ref())
            }
            _ => false,
        });
        if !plain {
            return Err(CoreError::Invalid("use a plain relative file name".into()));
        }
        let path = base.join(crate::library::normalize(&rel));
        // Check the nearest existing folder before creating any, to reject symlinks.
        let existing = path
            .ancestors()
            .skip(1)
            .find(|a| a.exists())
            .unwrap_or(base);
        if !fs::canonicalize(existing)
            .map_err(io_error(existing))?
            .starts_with(base)
        {
            return Err(CoreError::OutsideRoot(path));
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io_error(dir))?;
        }
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path);
        match file {
            Ok(mut f) => io::Write::write_all(&mut f, text.as_bytes()).map_err(io_error(&path))?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return Err(CoreError::Invalid("a file with that name exists".into()));
            }
            Err(e) => return Err(io_error(&path)(e)),
        }
        let id = DocId::of(&path);
        self.history().record(id, text)?;
        self.refresh()?;
        Ok(id)
    }

    /// Saved versions, newest first.
    pub fn versions(&self, id: DocId) -> Result<Vec<Version>, CoreError> {
        self.history().list(id)
    }

    /// Line differences from a version to the current file; `hit` marks changed lines.
    pub fn diff(&self, id: DocId, at: u64) -> Result<Vec<Segment>, CoreError> {
        let old = self.history().read(id, at)?;
        let new = self.source(id)?.text;
        Ok(TextDiff::from_lines(&old, &new)
            .iter_all_changes()
            .map(|c| {
                let sign = match c.tag() {
                    ChangeTag::Delete => "- ",
                    ChangeTag::Insert => "+ ",
                    ChangeTag::Equal => "  ",
                };
                Segment {
                    text: format!("{sign}{}", c.value().trim_end_matches('\n')),
                    hit: c.tag() != ChangeTag::Equal,
                }
            })
            .collect())
    }

    /// Puts an old version back. The current content stays in the history.
    pub fn restore(&self, id: DocId, at: u64) -> Result<String, CoreError> {
        let text = self.history().read(id, at)?;
        self.save(id, &text, None)
    }
}
