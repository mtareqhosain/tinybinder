//! Saved versions of documents, kept outside the document folders.
//!
//! Each version is a file `<millis>.md` in a folder named after the document id.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;

use crate::{CoreError, DocId};

/// Versions kept per document; older ones are removed.
const KEEP: usize = 100;

/// One saved version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    /// Save time in milliseconds since 1970, also the id.
    pub at: u64,
    /// Size in bytes.
    pub bytes: u64,
}

/// The version store.
#[derive(Debug, Clone)]
pub struct History {
    dir: PathBuf,
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> CoreError {
    let path = path.to_path_buf();
    move |source| CoreError::Io { path, source }
}

impl History {
    /// Versions are stored under `dir`, created on first use.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn folder(&self, id: DocId) -> PathBuf {
        self.dir.join(id.to_string())
    }

    /// Newest first.
    pub fn list(&self, id: DocId) -> Result<Vec<Version>, CoreError> {
        let folder = self.folder(id);
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_error(&folder)(e)),
        };
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.map_err(io_error(&folder))?;
            let name = entry.file_name();
            let at = name
                .to_str()
                .and_then(|n| n.strip_suffix(".md"))
                .and_then(|n| n.parse().ok());
            if let Some(at) = at {
                let bytes = entry.metadata().map_err(io_error(&folder))?.len();
                out.push(Version { at, bytes });
            }
        }
        out.sort_by_key(|v| std::cmp::Reverse(v.at));
        Ok(out)
    }

    /// Text of one version.
    pub fn read(&self, id: DocId, at: u64) -> Result<String, CoreError> {
        let path = self.folder(id).join(format!("{at}.md"));
        fs::read_to_string(&path).map_err(io_error(&path))
    }

    /// Stores `text` unless it equals the newest version.
    pub fn record(&self, id: DocId, text: &str) -> Result<(), CoreError> {
        let versions = self.list(id)?;
        if let Some(last) = versions.first()
            && self.read(id, last.at)? == text
        {
            return Ok(());
        }
        let folder = self.folder(id);
        fs::create_dir_all(&folder).map_err(io_error(&folder))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        // Strictly increasing, so two saves in one millisecond do not collide.
        let at = versions.first().map_or(now, |v| now.max(v.at + 1));
        let path = folder.join(format!("{at}.md"));
        fs::write(&path, text).map_err(io_error(&path))?;
        for old in versions.iter().skip(KEEP - 1) {
            let path = folder.join(format!("{}.md", old.at));
            fs::remove_file(&path).map_err(io_error(&path))?;
        }
        Ok(())
    }
}
