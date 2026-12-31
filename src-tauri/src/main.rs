//! Desktop shell around `tinybinder-core`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod commands;
mod drop;
#[cfg(target_os = "macos")]
mod menu;
mod print;
mod state;

use tauri::{Emitter, Manager, WindowEvent, plugin};

fn main() {
    let builder = tauri::Builder::default();
    // Only macOS gets a menu bar; its Edit menu is what makes copy and paste work there.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::build);
    let result = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // The window only ever shows the bundled page.
        .plugin(
            plugin::Builder::<tauri::Wry>::new("guard")
                .on_navigation(|_, url| {
                    url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost")
                })
                .build(),
        )
        .register_uri_scheme_protocol("tinybinder-asset", |ctx, request| {
            assets::serve(ctx.app_handle(), &request)
        })
        // The page shows these; emitting only fails when the window is gone.
        .on_menu_event(|app, event| {
            let _ = app.emit("menu", event.id().as_ref());
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(drag) = event {
                drop::handle(window.app_handle(), drag);
            }
        })
        .setup(|app| {
            state::AppState::start(app.handle())?;
            // Lets a debug build be tested without clicking through the dialog.
            #[cfg(debug_assertions)]
            if std::env::var_os("TINYBINDER_PRINT_TEST").is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(8));
                    if let Some(window) = handle.get_webview_window("main")
                        && let Err(e) = print::print(&window, 54.0)
                    {
                        eprintln!("print test: {e}");
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_docs,
            commands::open_doc,
            commands::search,
            commands::add_root,
            commands::remove_root,
            commands::open_external,
            commands::source,
            commands::json,
            commands::format_text,
            commands::preview,
            commands::save,
            commands::create,
            commands::versions,
            commands::diff,
            commands::restore,
            commands::table,
            commands::column_stats,
            commands::export_table,
            commands::export,
            commands::print_page,
            commands::open_file,
            commands::remove_file,
            commands::quit,
            commands::app_info,
            commands::set_dollar_math,
            commands::pdf_pages,
            commands::pdf_page,
            commands::pdf_save,
            commands::edit_copy,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("tinybinder: {e}");
        std::process::exit(1);
    }
}
