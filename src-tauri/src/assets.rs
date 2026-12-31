use std::{fs, path::PathBuf};

use percent_encoding::percent_decode_str;
use tauri::{
    AppHandle, Manager,
    http::{Request, Response, StatusCode, header},
};

use crate::state::AppState;

/// Serves images that lie inside a configured folder.
pub fn serve(app: &AppHandle, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let encoded = request.uri().path().trim_start_matches('/');
    let path = PathBuf::from(percent_decode_str(encoded).decode_utf8_lossy().into_owned());
    let found = app
        .try_state::<AppState>()
        .and_then(|s| s.hub.asset(&path).ok())
        .and_then(|real| fs::read(&real).ok().map(|bytes| (real, bytes)));
    let mut response = match found {
        Some((real, bytes)) => {
            let ext = real
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let mime = match ext.as_str() {
                "svg" => "image/svg+xml",
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "webp" => "image/webp",
                _ => "image/png",
            };
            let mut r = Response::new(bytes);
            r.headers_mut()
                .insert(header::CONTENT_TYPE, header::HeaderValue::from_static(mime));
            r
        }
        None => {
            let mut r = Response::new(Vec::new());
            *r.status_mut() = StatusCode::NOT_FOUND;
            r
        }
    };
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        header::HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    response
}
