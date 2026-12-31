use tauri::{AppHandle, DragDropEvent, Emitter, Manager};

use crate::{commands, state::AppState};

/// Files dragged onto the window. Paths are handled here, never by the page.
pub fn handle(app: &AppHandle, event: &DragDropEvent) {
    // Emitting only fails when the window is already gone.
    match event {
        DragDropEvent::Enter { .. } => {
            let _ = app.emit("drag", true);
        }
        DragDropEvent::Leave => {
            let _ = app.emit("drag", false);
        }
        DragDropEvent::Drop { paths, .. } => {
            let _ = app.emit("drag", false);
            let (app, paths) = (app.clone(), paths.clone());
            tauri::async_runtime::spawn(async move {
                let state = app.state::<AppState>();
                let _ = match commands::add_paths(&state, paths).await {
                    Ok(added) => app.emit("opened", added),
                    Err(e) => app.emit("failed", e),
                };
            });
        }
        _ => {}
    }
}
