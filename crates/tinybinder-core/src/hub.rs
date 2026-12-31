//! Ties the library, renderer and search index together.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
};

use moka::sync::Cache;

use crate::{
    ColumnStats, CoreError, DocId, DocKind, DocMeta, History, Library, LinkResolver, Rendered,
    RenderedDoc, Renderer, ScanIssue, SearchHit, SearchIndex, TablePage, TableQuery, Target,
    config::{Config, Root},
    json::{self, JsonDoc},
    library::{is_doc, split_front_matter},
    office,
    pdf::{self, PagePick, PageSize},
    table::Parsed,
    yaml,
};

const CACHE_BYTES: u64 = 64 * 1024 * 1024;

/// A parsed table with the file it came from.
type CachedTable = (DocId, [u8; 32], Arc<Parsed>);

/// Documents, rendering and search. Share it behind an `Arc`.
pub struct Hub {
    // The last table read, so sorting and paging do not parse it again.
    table: Mutex<Option<CachedTable>>,
    history: History,
    renderer: Renderer,
    state: RwLock<State>,
    search: Mutex<SearchIndex>,
    cache: Cache<(DocId, [u8; 32]), Arc<RenderedDoc>>,
    // Serialises reloads.
    reloading: Mutex<()>,
}

struct State {
    config: Config,
    library: Library,
    issues: Vec<ScanIssue>,
}

struct Links<'a> {
    library: &'a Library,
    from: DocId,
    dir: Option<&'a Path>,
}

impl LinkResolver for Links<'_> {
    fn resolve(&self, target: &str, wiki: bool) -> Option<Target> {
        self.library.resolve(self.from, target, wiki)
    }
    fn dir(&self) -> Option<&Path> {
        self.dir
    }
}

// A panic elsewhere must not disable the app; the data is replaced whole.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hub {
    /// An empty hub; call [`Hub::reload`] to scan. Versions are stored in `history_dir`.
    pub fn new(history_dir: PathBuf) -> Result<Self, CoreError> {
        Ok(Self {
            history: History::new(history_dir),
            table: Mutex::new(None),
            renderer: Renderer::new()?,
            state: RwLock::new(State {
                config: Config::default(),
                library: Library::default(),
                issues: Vec::new(),
            }),
            search: Mutex::new(SearchIndex::new()?),
            cache: Cache::builder()
                .max_capacity(CACHE_BYTES)
                .weigher(|_, d: &Arc<RenderedDoc>| u32::try_from(d.html.len()).unwrap_or(u32::MAX))
                .build(),
            reloading: Mutex::new(()),
        })
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, State> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Scans the folders and updates the index. Returns the documents that changed or vanished.
    pub fn reload(&self, config: Config) -> Result<Vec<DocId>, CoreError> {
        let guard = lock(&self.reloading);
        self.reload_locked(config, &guard)
    }

    /// Rescans with the current configuration.
    pub fn refresh(&self) -> Result<Vec<DocId>, CoreError> {
        let guard = lock(&self.reloading);
        self.reload_locked(self.config(), &guard)
    }

    fn reload_locked(
        &self,
        config: Config,
        _guard: &MutexGuard<'_, ()>,
    ) -> Result<Vec<DocId>, CoreError> {
        let (library, mut issues) = Library::scan(&config)?;
        let old: HashMap<DocId, [u8; 32]> = self
            .read()
            .library
            .docs()
            .map(|d| (d.meta.id, d.meta.content_hash))
            .collect();
        let mut changed = Vec::new();
        {
            let mut search = lock(&self.search);
            for doc in library.docs() {
                let meta = &doc.meta;
                if old.get(&meta.id) == Some(&meta.content_hash) {
                    continue;
                }
                let text = match meta.kind {
                    // Only the name of these is searchable.
                    DocKind::Table
                    | DocKind::Pdf
                    | DocKind::Json
                    | DocKind::Yaml
                    | DocKind::Text => Ok(String::new()),
                    DocKind::Markdown => fs::read_to_string(&meta.path),
                    // Older formats need an external converter, too slow for a scan.
                    DocKind::Word
                        if meta
                            .path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("docx")) =>
                    {
                        office::markdown(&meta.path).map_err(std::io::Error::other)
                    }
                    DocKind::Word => Ok(String::new()),
                };
                match text {
                    Ok(text) => search.upsert(
                        meta.id,
                        &meta.title,
                        &doc.headings.join("\n"),
                        &meta.rel_path.to_string_lossy(),
                        split_front_matter(&text).1,
                    )?,
                    Err(e) => issues.push(ScanIssue {
                        path: meta.path.clone(),
                        msg: e.to_string(),
                    }),
                }
                changed.push(meta.id);
            }
            for id in old.keys() {
                if library.get(*id).is_err() {
                    search.remove(*id);
                    changed.push(*id);
                }
            }
            if !changed.is_empty() {
                search.commit()?;
            }
        }
        *self.state.write().unwrap_or_else(PoisonError::into_inner) = State {
            config,
            library,
            issues,
        };
        // Links and backlinks can change without the file changing.
        self.cache.invalidate_all();
        Ok(changed)
    }

    /// Adds dropped or chosen paths: a folder becomes a root, a document a single file.
    /// Returns the documents to show and messages for anything not accepted.
    /// The caller saves [`Hub::config`].
    pub fn add_paths(&self, paths: &[PathBuf]) -> Result<(Vec<DocId>, Vec<String>), CoreError> {
        let guard = lock(&self.reloading);
        let mut config = self.config();
        let (mut ids, mut rejected) = (Vec::new(), Vec::new());
        let known = self.roots();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match fs::canonicalize(path) {
                Ok(real) if real.is_dir() => {
                    if !known.contains(&real) && config.roots.iter().all(|r| r.path != real) {
                        config.roots.push(Root {
                            path: real,
                            dollar_math: false,
                        });
                    }
                }
                Ok(real) if is_doc(&real) => {
                    let inside = known.iter().any(|r| real.starts_with(r));
                    if !inside && !config.files.contains(&real) {
                        config.files.push(real.clone());
                    }
                    ids.push(DocId::of(&real));
                }
                Ok(_) => rejected.push(format!("{name}: this file type does not open here")),
                Err(e) => rejected.push(format!("{name}: {e}")),
            }
        }
        self.reload_locked(config, &guard)?;
        // A file can be refused by the scan, for example when it is too large.
        let listed = self.read();
        ids.retain(|id| listed.library.get(*id).is_ok());
        Ok((ids, rejected))
    }

    /// Current configuration.
    pub fn config(&self) -> Config {
        self.read().config.clone()
    }

    /// All documents.
    pub fn list(&self) -> Vec<DocMeta> {
        self.read().library.list()
    }

    /// Problems from the last scan.
    pub fn issues(&self) -> Vec<ScanIssue> {
        self.read().issues.clone()
    }

    /// Canonical root folders.
    pub fn roots(&self) -> Vec<PathBuf> {
        self.read().library.roots().to_vec()
    }

    /// Canonical path of an image inside a root.
    pub fn asset(&self, path: &Path) -> Result<PathBuf, CoreError> {
        self.read().library.asset(path)
    }

    pub(crate) fn history(&self) -> &History {
        &self.history
    }

    /// Path of a text document. Word and PDF files cannot be read as text or written.
    pub(crate) fn path_of(&self, id: DocId) -> Result<PathBuf, CoreError> {
        let state = self.read();
        let meta = state.library.get(id)?;
        match meta.kind {
            DocKind::Word | DocKind::Pdf => {
                Err(CoreError::Invalid("this file is read-only".into()))
            }
            _ => Ok(meta.path.clone()),
        }
    }

    /// Markdown of a document: the file itself, or the converted text of a Word file.
    pub fn markdown_of(&self, id: DocId) -> Result<String, CoreError> {
        let meta = self.read().library.get(id)?.clone();
        match meta.kind {
            DocKind::Markdown => fs::read_to_string(&meta.path).map_err(|source| CoreError::Io {
                path: meta.path,
                source,
            }),
            DocKind::Word => office::markdown(&meta.path),
            DocKind::Table | DocKind::Pdf | DocKind::Json | DocKind::Yaml | DocKind::Text => {
                Err(CoreError::Invalid("this file has no editable text".into()))
            }
        }
    }

    /// A JSON, JSON Lines or YAML file, parsed for viewing.
    pub fn json(&self, id: DocId) -> Result<JsonDoc, CoreError> {
        let meta = self.read().library.get(id)?.clone();
        if !matches!(meta.kind, DocKind::Json | DocKind::Yaml) {
            return Err(CoreError::Invalid("not a JSON or YAML file".into()));
        }
        let lines = !meta
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let raw = fs::read_to_string(&meta.path).map_err(|source| CoreError::Io {
            path: meta.path,
            source,
        })?;
        Ok(match meta.kind {
            DocKind::Yaml => yaml::read(raw),
            _ => json::read(raw, lines),
        })
    }

    /// Parses and formats pasted JSON or YAML.
    pub fn format_text(text: String, yaml: bool) -> JsonDoc {
        if yaml {
            yaml::read(text)
        } else {
            json::read(text, false)
        }
    }

    fn pdf_bytes(&self, id: DocId) -> Result<Arc<Vec<u8>>, CoreError> {
        let meta = self.read().library.get(id)?.clone();
        if meta.kind != DocKind::Pdf {
            return Err(CoreError::Invalid("not a PDF".into()));
        }
        fs::read(&meta.path)
            .map(Arc::new)
            .map_err(|source| CoreError::Io {
                path: meta.path,
                source,
            })
    }

    /// Page sizes of a PDF.
    pub fn pdf_pages(&self, id: DocId) -> Result<Vec<PageSize>, CoreError> {
        pdf::pages(self.pdf_bytes(id)?)
    }

    /// One page as a PNG data URI, `width` pixels wide.
    pub fn pdf_page(&self, id: DocId, page: usize, width: u32) -> Result<String, CoreError> {
        pdf::image(self.pdf_bytes(id)?, page, width)
    }

    /// Writes the chosen pages to a new PDF, never over the source.
    pub fn pdf_save(&self, id: DocId, picks: &[PagePick], path: &Path) -> Result<(), CoreError> {
        let source = self.read().library.get(id)?.path.clone();
        if fs::canonicalize(path).is_ok_and(|p| p == source) {
            return Err(CoreError::Invalid("choose a different file".into()));
        }
        let bytes = pdf::assemble(&self.pdf_bytes(id)?, picks)?;
        fs::write(path, bytes).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Rows of a CSV or TSV file.
    pub fn table(&self, id: DocId, query: &TableQuery) -> Result<TablePage, CoreError> {
        Ok(self.parsed(id)?.page(query))
    }

    /// Summary of one column over the filtered rows.
    pub fn column_stats(
        &self,
        id: DocId,
        query: &TableQuery,
        column: usize,
    ) -> Result<ColumnStats, CoreError> {
        self.parsed(id)?.stats(query, column)
    }

    /// Writes the filtered and sorted rows to a new file, never over the source. A `.tsv`
    /// name gives tabs, anything else commas.
    pub fn export_table(
        &self,
        id: DocId,
        query: &TableQuery,
        path: &Path,
    ) -> Result<(), CoreError> {
        let source = self.read().library.get(id)?.path.clone();
        if fs::canonicalize(path).is_ok_and(|p| p == source) {
            return Err(CoreError::Invalid("choose a different file".into()));
        }
        let tabs = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
        let bytes = self
            .parsed(id)?
            .to_csv(query, if tabs { b'\t' } else { b',' })?;
        fs::write(path, bytes).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    fn parsed(&self, id: DocId) -> Result<Arc<Parsed>, CoreError> {
        let meta = self.read().library.get(id)?.clone();
        if meta.kind != DocKind::Table {
            return Err(CoreError::Invalid("not a table".into()));
        }
        let mut cached = lock(&self.table);
        let parsed = match cached.as_ref() {
            Some((i, hash, parsed)) if *i == id && *hash == meta.content_hash => Arc::clone(parsed),
            _ => {
                let parsed = Arc::new(Parsed::read(&meta.path)?);
                *cached = Some((id, meta.content_hash, Arc::clone(&parsed)));
                parsed
            }
        };
        Ok(parsed)
    }

    /// Renders unsaved text as if it were document `id`.
    pub fn preview(&self, id: DocId, text: &str) -> Result<Rendered, CoreError> {
        let state = self.read();
        let meta = state.library.get(id)?;
        let links = Links {
            library: &state.library,
            from: id,
            dir: meta.path.parent(),
        };
        let dollar = state
            .config
            .roots
            .get(meta.root)
            .is_some_and(|r| r.dollar_math);
        Ok(self.renderer.render(text, dollar, &links))
    }

    /// Renders a document, using the cache.
    pub fn open(&self, id: DocId) -> Result<Arc<RenderedDoc>, CoreError> {
        let (meta, dollar_math) = {
            let state = self.read();
            let meta = state.library.get(id)?.clone();
            let dollar = state
                .config
                .roots
                .get(meta.root)
                .is_some_and(|r| r.dollar_math);
            (meta, dollar)
        };
        let text = self.markdown_of(id)?;
        let key = (id, *blake3::hash(text.as_bytes()).as_bytes());
        if let Some(doc) = self.cache.get(&key) {
            return Ok(doc);
        }
        let state = self.read();
        let links = Links {
            library: &state.library,
            from: id,
            dir: meta.path.parent(),
        };
        let out = self.renderer.render(&text, dollar_math, &links);
        let doc = Arc::new(RenderedDoc {
            backlinks: state.library.backlinks(id),
            meta,
            html: out.html,
            toc: out.toc,
            warnings: out.warnings,
        });
        self.cache.insert(key, Arc::clone(&doc));
        Ok(doc)
    }

    /// Searches, folding documents with identical content into one result.
    pub fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchHit>, CoreError> {
        let matches = lock(&self.search).search(q, limit.saturating_mul(5))?;
        let state = self.read();
        let mut seen: HashMap<[u8; 32], usize> = HashMap::new();
        let mut hits: Vec<SearchHit> = Vec::new();
        for m in matches {
            let (Ok(meta), Some(doc)) = (state.library.get(m.id), state.library.doc_ref(m.id))
            else {
                continue;
            };
            if let Some(&i) = seen.get(&meta.content_hash) {
                hits[i].duplicates.push(doc);
            } else if hits.len() < limit {
                seen.insert(meta.content_hash, hits.len());
                hits.push(SearchHit {
                    doc,
                    snippet: m.snippet,
                    score: m.score,
                    duplicates: Vec::new(),
                });
            }
        }
        Ok(hits)
    }
}
