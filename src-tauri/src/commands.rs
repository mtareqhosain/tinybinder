use std::{
    path::PathBuf,
    sync::{Arc, PoisonError},
};

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tinybinder_core::{
    ColumnStats, CoreError, DocId, DocMeta, Hub, JsonDoc, PagePick, PageSize, Rendered,
    RenderedDoc, ScanIssue, SearchHit, Segment, Source, TablePage, TableQuery, Version,
    config::{Config, Root},
};

use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    kind: &'static str,
    message: String,
}

impl From<CoreError> for Failure {
    fn from(e: CoreError) -> Self {
        Self {
            kind: e.kind(),
            message: e.to_string(),
        }
    }
}

fn failure(kind: &'static str, message: impl ToString) -> Failure {
    Failure {
        kind,
        message: message.to_string(),
    }
}

#[derive(Serialize)]
pub struct Listing {
    roots: Vec<PathBuf>,
    docs: Vec<DocMeta>,
    issues: Vec<ScanIssue>,
    problem: Option<String>,
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| failure("internal", e))?
}

#[tauri::command]
pub async fn list_docs(state: State<'_, AppState>) -> Result<Listing, Failure> {
    Ok(Listing {
        roots: state.hub.roots(),
        docs: state.hub.list(),
        issues: state.hub.issues(),
        problem: state
            .problem
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone(),
    })
}

#[tauri::command]
pub async fn open_doc(state: State<'_, AppState>, id: String) -> Result<RenderedDoc, Failure> {
    let hub = Arc::clone(&state.hub);
    let id = DocId::parse(&id).ok_or_else(|| failure("not_found", "bad id"))?;
    blocking(move || Ok(RenderedDoc::clone(&*hub.open(id)?))).await
}

#[tauri::command]
pub async fn search(state: State<'_, AppState>, query: String) -> Result<Vec<SearchHit>, Failure> {
    let hub = Arc::clone(&state.hub);
    blocking(move || Ok(hub.search(&query, 30)?)).await
}

async fn apply(state: &State<'_, AppState>, config: Config) -> Result<(), Failure> {
    let hub = Arc::clone(&state.hub);
    let path = state.config_path.clone();
    blocking(move || {
        config.save(&path)?;
        hub.reload(config)?;
        Ok(())
    })
    .await?;
    state.rewatch();
    Ok(())
}

/// Asks for a folder and adds it.
#[tauri::command]
pub async fn add_root(app: AppHandle, state: State<'_, AppState>) -> Result<(), Failure> {
    let picked = blocking(move || Ok(app.dialog().file().blocking_pick_folder())).await?;
    let Some(picked) = picked else {
        return Ok(());
    };
    let path = picked.into_path().map_err(|e| failure("config", e))?;
    let mut config = state.hub.config();
    if config.roots.iter().all(|r| r.path != path) {
        config.roots.push(Root {
            path,
            dollar_math: false,
        });
    }
    apply(&state, config).await
}

#[tauri::command]
pub async fn remove_root(state: State<'_, AppState>, index: usize) -> Result<(), Failure> {
    let mut config = state.hub.config();
    if index < config.roots.len() {
        config.roots.remove(index);
    }
    apply(&state, config).await
}

/// Opens a web or mail link in the default application.
#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> Result<(), Failure> {
    let lower = url.to_ascii_lowercase();
    if !["http://", "https://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
    {
        return Err(failure("blocked", "only web and mail links can be opened"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| failure("internal", e))
}

/// Runs `work` on a document off the UI thread.
async fn on_doc<T: Send + 'static>(
    state: &State<'_, AppState>,
    id: &str,
    work: impl FnOnce(&Hub, DocId) -> Result<T, CoreError> + Send + 'static,
) -> Result<T, Failure> {
    let hub = Arc::clone(&state.hub);
    let id = DocId::parse(id).ok_or_else(|| failure("not_found", "bad id"))?;
    blocking(move || Ok(work(&hub, id)?)).await
}

#[tauri::command]
pub async fn json(state: State<'_, AppState>, id: String) -> Result<JsonDoc, Failure> {
    on_doc(&state, &id, Hub::json).await
}

#[tauri::command]
pub async fn format_text(text: String, yaml: bool) -> Result<JsonDoc, Failure> {
    blocking(move || Ok(Hub::format_text(text, yaml))).await
}

#[tauri::command]
pub async fn source(state: State<'_, AppState>, id: String) -> Result<Source, Failure> {
    on_doc(&state, &id, Hub::source).await
}

#[tauri::command]
pub async fn preview(
    state: State<'_, AppState>,
    id: String,
    text: String,
) -> Result<String, Failure> {
    on_doc(&state, &id, move |hub, id| {
        hub.preview(id, &text).map(|r: Rendered| r.html)
    })
    .await
}

/// `base` is the hash from [`source`]; `None` overwrites whatever is on disk.
#[tauri::command]
pub async fn save(
    state: State<'_, AppState>,
    id: String,
    text: String,
    base: Option<String>,
) -> Result<String, Failure> {
    on_doc(&state, &id, move |hub, id| {
        hub.save(id, &text, base.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn create(
    state: State<'_, AppState>,
    root: usize,
    path: String,
    text: String,
) -> Result<DocId, Failure> {
    let hub = Arc::clone(&state.hub);
    blocking(move || Ok(hub.create(root, &path, &text)?)).await
}

#[tauri::command]
pub async fn versions(state: State<'_, AppState>, id: String) -> Result<Vec<Version>, Failure> {
    on_doc(&state, &id, Hub::versions).await
}

#[tauri::command]
pub async fn diff(
    state: State<'_, AppState>,
    id: String,
    at: u64,
) -> Result<Vec<Segment>, Failure> {
    on_doc(&state, &id, move |hub, id| hub.diff(id, at)).await
}

#[tauri::command]
pub async fn restore(state: State<'_, AppState>, id: String, at: u64) -> Result<String, Failure> {
    on_doc(&state, &id, move |hub, id| hub.restore(id, at)).await
}

#[tauri::command]
pub async fn table(
    state: State<'_, AppState>,
    id: String,
    query: TableQuery,
) -> Result<TablePage, Failure> {
    on_doc(&state, &id, move |hub, id| hub.table(id, &query)).await
}

/// Asks where to save, then writes a `.md`, `.docx` or `.html` copy. False if cancelled.
#[tauri::command]
pub async fn export(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    format: String,
    name: String,
    text: Option<String>,
) -> Result<bool, Failure> {
    let picked = blocking(move || {
        Ok(app
            .dialog()
            .file()
            .add_filter(&format, &[format.as_str()])
            .set_file_name(format!("{name}.{format}"))
            .blocking_save_file())
    })
    .await?;
    let Some(picked) = picked else {
        return Ok(false);
    };
    let path = picked.into_path().map_err(|e| failure("invalid", e))?;
    on_doc(&state, &id, move |hub, id| {
        hub.export(id, text.as_deref(), &path)
    })
    .await?;
    Ok(true)
}

/// Opens the system print dialog, which can save as PDF.
#[tauri::command]
pub async fn print_page(window: WebviewWindow, margin: f64) -> Result<(), Failure> {
    crate::print::print(&window, margin).map_err(|e| failure("internal", e))
}

/// Documents to show and paths that were not accepted.
#[derive(Clone, Serialize)]
pub struct Added {
    ids: Vec<DocId>,
    rejected: Vec<String>,
}

/// Adds dropped or chosen paths and saves the configuration.
pub async fn add_paths(state: &State<'_, AppState>, paths: Vec<PathBuf>) -> Result<Added, Failure> {
    let hub = Arc::clone(&state.hub);
    let config_path = state.config_path.clone();
    let added = blocking(move || {
        let (ids, rejected) = hub.add_paths(&paths)?;
        hub.config().save(&config_path)?;
        Ok(Added { ids, rejected })
    })
    .await?;
    state.rewatch();
    Ok(added)
}

/// Asks for a file and opens it.
#[tauri::command]
pub async fn open_file(app: AppHandle, state: State<'_, AppState>) -> Result<Added, Failure> {
    let picked = blocking(move || {
        Ok(app
            .dialog()
            .file()
            .add_filter(
                "Documents",
                &[
                    "md", "markdown", "csv", "tsv", "docx", "doc", "rtf", "odt", "pdf", "json",
                    "jsonl", "ndjson", "yaml", "yml", "txt", "text", "log", "sql", "toml", "ini",
                    "conf", "cfg", "xml", "sh", "py",
                ],
            )
            .blocking_pick_file())
    })
    .await?;
    let paths = picked
        .map(|p| p.into_path().map_err(|e| failure("invalid", e)))
        .transpose()?;
    add_paths(&state, paths.into_iter().collect()).await
}

/// Forgets a single file. It is not deleted.
#[tauri::command]
pub async fn remove_file(state: State<'_, AppState>, path: PathBuf) -> Result<(), Failure> {
    let mut config = state.hub.config();
    config.files.retain(|f| *f != path);
    apply(&state, config).await
}

/// Quits the app. The page asks about unsaved text first.
#[tauri::command]
pub async fn quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub async fn column_stats(
    state: State<'_, AppState>,
    id: String,
    query: TableQuery,
    column: usize,
) -> Result<ColumnStats, Failure> {
    on_doc(&state, &id, move |hub, id| {
        hub.column_stats(id, &query, column)
    })
    .await
}

/// Asks where to save the filtered rows. False if cancelled.
#[tauri::command]
pub async fn export_table(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    query: TableQuery,
    name: String,
) -> Result<bool, Failure> {
    let picked = blocking(move || {
        Ok(app
            .dialog()
            .file()
            .add_filter("Table", &["csv", "tsv"])
            .set_file_name(name)
            .blocking_save_file())
    })
    .await?;
    let Some(picked) = picked else {
        return Ok(false);
    };
    let path = picked.into_path().map_err(|e| failure("invalid", e))?;
    on_doc(&state, &id, move |hub, id| {
        hub.export_table(id, &query, &path)
    })
    .await?;
    Ok(true)
}

#[derive(Serialize)]
pub struct Folder {
    path: PathBuf,
    dollar_math: bool,
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    config: PathBuf,
    history: PathBuf,
    folders: Vec<Folder>,
    documents: usize,
}

/// What the About and Settings panels show.
#[tauri::command]
pub async fn app_info(app: AppHandle, state: State<'_, AppState>) -> Result<AppInfo, Failure> {
    let data = app
        .path()
        .app_data_dir()
        .map_err(|e| failure("internal", e))?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        config: state.config_path.clone(),
        history: data.join("history"),
        folders: state
            .hub
            .config()
            .roots
            .into_iter()
            .map(|r| Folder {
                path: r.path,
                dollar_math: r.dollar_math,
            })
            .collect(),
        documents: state.hub.list().len(),
    })
}

/// Turns `$...$` math on or off for one folder.
#[tauri::command]
pub async fn set_dollar_math(
    state: State<'_, AppState>,
    index: usize,
    enabled: bool,
) -> Result<(), Failure> {
    let mut config = state.hub.config();
    if let Some(root) = config.roots.get_mut(index) {
        root.dollar_math = enabled;
    }
    apply(&state, config).await
}

#[tauri::command]
pub async fn pdf_pages(state: State<'_, AppState>, id: String) -> Result<Vec<PageSize>, Failure> {
    on_doc(&state, &id, Hub::pdf_pages).await
}

#[tauri::command]
pub async fn pdf_page(
    state: State<'_, AppState>,
    id: String,
    page: usize,
    width: u32,
) -> Result<String, Failure> {
    on_doc(&state, &id, move |hub, id| hub.pdf_page(id, page, width)).await
}

/// Asks where to save the chosen pages. Returns the new document, or nothing if cancelled.
#[tauri::command]
pub async fn pdf_save(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    pages: Vec<PagePick>,
    name: String,
) -> Result<Option<Added>, Failure> {
    let Some(path) = ask_target(app, "PDF", "pdf", name).await? else {
        return Ok(None);
    };
    let target = path.clone();
    on_doc(&state, &id, move |hub, id| {
        hub.pdf_save(id, &pages, &target)
    })
    .await?;
    add_paths(&state, vec![path]).await.map(Some)
}

/// Saves a Markdown copy of a read-only document, so it can be edited.
#[tauri::command]
pub async fn edit_copy(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<Option<Added>, Failure> {
    let Some(path) = ask_target(app, "Markdown", "md", name).await? else {
        return Ok(None);
    };
    let target = path.clone();
    on_doc(&state, &id, move |hub, id| hub.export(id, None, &target)).await?;
    add_paths(&state, vec![path]).await.map(Some)
}

async fn ask_target(
    app: AppHandle,
    label: &'static str,
    extension: &'static str,
    name: String,
) -> Result<Option<PathBuf>, Failure> {
    let picked = blocking(move || {
        Ok(app
            .dialog()
            .file()
            .add_filter(label, &[extension])
            .set_file_name(name)
            .blocking_save_file())
    })
    .await?;
    picked
        .map(|p| p.into_path().map_err(|e| failure("invalid", e)))
        .transpose()
}
