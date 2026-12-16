//! The Cairn server. Run it on Render, or locally while developing.
//!
//! Environment (`DATABASE_URL` can also come from a `.env` file in the working folder):
//! - `DATABASE_URL`  Postgres connection string (Neon: the direct, non-pooled one;
//!                   `DATABASE_URI` works too)
//! - `PORT`          port to listen on (Render sets this; default 8080)
//! - `HOST`          address to bind (default 0.0.0.0; use 127.0.0.1 for local-only)
//! - `CAIRN_SIGNUP`  `closed` to stop new accounts being created

use cairn_server::db::Db;
use cairn_server::{AppState, ServerConfig};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn".into()),
        )
        .init();

    if let Err(e) = run().await {
        tracing::error!("{e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let url = cairn_server::database_url().ok_or("DATABASE_URL is not set")?;
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let signup_open =
        !std::env::var("CAIRN_SIGNUP").is_ok_and(|v| v.eq_ignore_ascii_case("closed"));

    tracing::info!("connecting to the database…");
    let db = Db::connect(&url).await.map_err(|e| e.to_string())?;
    let state = AppState::new(db, ServerConfig { signup_open });
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .map_err(|e| format!("can't listen on {host}:{port}: {e}"))?;
    tracing::info!("cairn listening on http://{host}:{port}");
    cairn_server::serve(listener, state)
        .await
        .map_err(|e| e.to_string())
}
