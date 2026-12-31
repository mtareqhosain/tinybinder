//! Printing with page margins.
//!
//! Tauri's `print()` sets every margin to zero and offers no way to change them, so the
//! native print operation is started here on macOS. This is the only `unsafe` code in the
//! project.

#[cfg(target_os = "macos")]
mod native {
    use std::ptr;

    use objc2_app_kit::{NSPrintInfo, NSPrintJobSavingURL, NSPrintSaveJob};
    use objc2_foundation::{NSCopying, NSString, NSURL};
    use objc2_web_kit::WKWebView;
    use tauri::WebviewWindow;

    /// Opens the print dialog. Debug builds print straight to `TINYBINDER_PRINT_TEST` if it is set.
    #[allow(unsafe_code)]
    pub fn print(window: &WebviewWindow, margin: f64) -> tauri::Result<()> {
        // Keeps the printable area usable whatever the page asks for.
        let margin = margin.clamp(0.0, 144.0);
        let test_file = cfg!(debug_assertions)
            .then(|| std::env::var("TINYBINDER_PRINT_TEST").ok())
            .flatten();
        window.with_webview(move |webview| {
            // SAFETY: `with_webview` runs on the main thread and `inner` is this window's
            // WKWebView, which outlives the closure. The print operation retains what it needs.
            unsafe {
                let view: &WKWebView = &*webview.inner().cast::<WKWebView>();
                let Some(parent) = view.window() else {
                    return;
                };
                // A copy keeps the chosen paper size without changing the shared settings.
                let info = NSPrintInfo::sharedPrintInfo().copy();
                info.setTopMargin(margin);
                info.setBottomMargin(margin);
                info.setLeftMargin(margin);
                info.setRightMargin(margin);
                if let Some(file) = &test_file {
                    info.setJobDisposition(NSPrintSaveJob);
                    let url = NSURL::fileURLWithPath(&NSString::from_str(file));
                    info.dictionary().insert(NSPrintJobSavingURL, url.as_ref());
                }
                let operation = view.printOperationWithPrintInfo(&info);
                operation.setShowsPrintPanel(test_file.is_none());
                operation.setCanSpawnSeparateThread(true);
                if let Some(printed) = operation.view() {
                    printed.setFrame(view.bounds());
                }
                operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                    &parent,
                    None,
                    None,
                    ptr::null_mut(),
                );
            }
        })
    }
}

#[cfg(target_os = "macos")]
pub use native::print;

/// Opens the webview's print dialog; margins are chosen there.
#[cfg(not(target_os = "macos"))]
pub fn print(window: &tauri::WebviewWindow, _margin: f64) -> tauri::Result<()> {
    window.print()
}
