//! Cairn's server: accounts, the notes API and the web UI, over Postgres (Neon).
//!
//! Every client — the web UI and phone app, the `tn` CLI, the desktop app and the
//! browser extension — talks to this server; only the server talks to Neon.

pub mod api;
pub mod auth;
pub mod db;
pub mod error;
pub mod routes;
pub mod shelf;
pub mod sync;
pub mod topics;
mod web;

pub use routes::{AppState, ServerConfig, router};

/// The Postgres connection string: `DATABASE_URL` (or `DATABASE_URI`) from the
/// environment, else from a `.env` file in the current folder.
pub fn database_url() -> Option<String> {
    database_url_from(std::path::Path::new(".env"))
}

/// Like [`database_url`], reading the given `.env` file as the fallback.
/// Tolerant of quotes, `export`, and stray whitespace.
pub fn database_url_from(env_file: &std::path::Path) -> Option<String> {
    const KEYS: [&str; 2] = ["DATABASE_URL", "DATABASE_URI"];
    let from_env = KEYS.iter().find_map(|k| std::env::var(k).ok());
    let from_file = || {
        let text = std::fs::read_to_string(env_file).ok()?;
        text.lines().find_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            let key = key.trim().trim_start_matches("export ").trim();
            KEYS.contains(&key).then(|| value.to_string())
        })
    };
    from_env
        .or_else(from_file)
        .map(|u| u.trim().trim_matches(['"', '\'']).trim().to_string())
        .filter(|u| !u.is_empty())
}

/// Serve until Ctrl+C.
pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> std::io::Result<()> {
    let (shelf, changes) = (state.shelf.clone(), state.changes.clone());
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            // Devices waiting for news would otherwise hold shutdown up.
            shelf.close();
            changes.close();
        })
        .await
}
