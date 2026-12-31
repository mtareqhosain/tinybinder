//! File watching with debounce.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use notify_debouncer_full::{
    DebounceEventResult, Debouncer, RecommendedCache, new_debouncer,
    notify::{EventKind, RecommendedWatcher, RecursiveMode},
};

use crate::{
    CoreError,
    library::{SKIP_DIRS, is_doc},
};

const DEBOUNCE: Duration = Duration::from_millis(300);

/// Keeps watching until dropped.
pub struct Watch(#[allow(dead_code)] Debouncer<RecommendedWatcher, RecommendedCache>);

/// Whether a change to this path can affect the document list.
fn relevant(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(rel) = roots.iter().find_map(|r| path.strip_prefix(r).ok()) else {
        return false;
    };
    if rel
        .components()
        .any(|c| SKIP_DIRS.iter().any(|s| c.as_os_str() == *s))
    {
        return false;
    }
    // No extension: probably a folder that was renamed or removed.
    path.extension().is_none() || is_doc(path) || path.is_dir()
}

/// Calls `on_change` after relevant changes, or when events may have been lost.
pub fn watch(roots: &[PathBuf], on_change: impl Fn() + Send + 'static) -> Result<Watch, CoreError> {
    let watched = roots.to_vec();
    let handler = move |result: DebounceEventResult| {
        let changed = match result {
            Ok(events) => events.iter().any(|e| {
                e.need_rescan()
                    || (!matches!(e.kind, EventKind::Access(_))
                        && e.paths.iter().any(|p| relevant(p, &watched)))
            }),
            Err(_) => true,
        };
        if changed {
            on_change();
        }
    };
    let error = |e: notify_debouncer_full::notify::Error| CoreError::Config(e.to_string());
    let mut debouncer = new_debouncer(DEBOUNCE, None, handler).map_err(error)?;
    for root in roots.iter().filter(|r| r.is_dir()) {
        debouncer
            .watch(root, RecursiveMode::Recursive)
            .map_err(error)?;
    }
    Ok(Watch(debouncer))
}
