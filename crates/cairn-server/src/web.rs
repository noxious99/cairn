//! The web UI (`web/dist`), built into the binary in release builds.
//! Unknown paths get `index.html` so the app's own routes (and `/share`) work.

use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Assets;

pub async fn serve_ui(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if !path.is_empty() && path != "index.html" {
        if let Some(file) = Assets::get(path) {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            // Vite puts content-hashed files under assets/; they never change.
            let cache = if path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            return (
                [
                    (header::CONTENT_TYPE, mime.as_ref().to_string()),
                    (header::CACHE_CONTROL, cache.to_string()),
                ],
                file.data,
            )
                .into_response();
        }
        // A missing file that looks like one (has an extension) is a real 404.
        if path
            .rsplit('/')
            .next()
            .is_some_and(|last| last.contains('.'))
        {
            return StatusCode::NOT_FOUND.into_response();
        }
    }

    let Some(index) = Assets::get("index.html") else {
        return Html(
            "<h1>Cairn</h1><p>The web UI isn't built. Run <code>npm install && npm run build</code> \
             in <code>web/</code>, then rebuild.</p>",
        )
        .into_response();
    };
    let html = String::from_utf8_lossy(&index.data).into_owned();
    ([(header::CACHE_CONTROL, "no-cache")], Html(html)).into_response()
}
