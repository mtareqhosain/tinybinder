//! User configuration, stored as TOML.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// One folder of documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    /// Folder path.
    pub path: PathBuf,
    /// Treat `$...$` and `$$...$$` as math. Off by default because SQL uses `$$`.
    #[serde(default)]
    pub dollar_math: bool,
}

/// The configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Extra ignore globs, in `.gitignore` syntax.
    pub ignore: Vec<String>,
    /// Single files opened from outside the folders.
    pub files: Vec<PathBuf>,
    /// Document folders.
    pub roots: Vec<Root>,
}

impl Config {
    /// Reads the file. A missing or invalid file gives the defaults plus a message.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(e) => (Self::default(), Some(format!("{}: {e}", path.display()))),
            Ok(text) => match toml::from_str(&text) {
                Ok(cfg) => (cfg, None),
                Err(e) => (Self::default(), Some(format!("{}: {e}", path.display()))),
            },
        }
    }

    /// Writes the file, creating its folder.
    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        let io = |source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| CoreError::Config(e.to_string()))?;
        fs::write(path, text).map_err(io)
    }
}
