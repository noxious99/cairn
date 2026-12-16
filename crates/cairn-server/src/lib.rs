//! Cairn's server: accounts, the notes API and the web UI, over Postgres (Neon).
//!
//! Every client — the web UI and phone app, the `tn` CLI, the desktop app and the
//! browser extension — talks to this server; only the server talks to Neon.

pub mod api;
pub mod auth;
pub mod db;
pub mod error;
pub mod routes;
mod web;

pub use routes::{AppState, ServerConfig, router};

/// Serve until Ctrl+C.
pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> std::io::Result<()> {
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}
