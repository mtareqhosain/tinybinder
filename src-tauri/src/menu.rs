use tauri::{
    AppHandle, Wry,
    menu::{Menu, MenuItem, PredefinedMenuItem as Item, Submenu},
};

/// The standard menu without the ⌘Q and ⌘W items, which the page uses for tabs.
/// The Edit menu is what makes copy and paste work.
pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let main = Submenu::with_items(
        app,
        "TinyBinder",
        true,
        &[
            &MenuItem::with_id(app, "about", "About TinyBinder", true, None::<&str>)?,
            &MenuItem::with_id(app, "preferences", "Settings…", true, Some("Cmd+,"))?,
            &MenuItem::with_id(app, "shortcuts", "Keyboard Shortcuts", true, Some("Cmd+/"))?,
            &Item::separator(app)?,
            &Item::hide(app, None)?,
            &Item::hide_others(app, None)?,
            &Item::show_all(app, None)?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &Item::undo(app, None)?,
            &Item::redo(app, None)?,
            &Item::separator(app)?,
            &Item::cut(app, None)?,
            &Item::copy(app, None)?,
            &Item::paste(app, None)?,
            &Item::select_all(app, None)?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[&Item::minimize(app, None)?, &Item::fullscreen(app, None)?],
    )?;
    Menu::with_items(app, &[&main, &edit, &window])
}
