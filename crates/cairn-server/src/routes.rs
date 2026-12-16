//! HTTP routes. `/api/auth/*` signs people in; every other `/api` route needs a
//! session token and only ever touches that user's notes. Other paths serve the web UI.

use std::sync::Arc;

use axum::extract::{Path, Query as UrlQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use cairn_core::{Graph, Hit, Order, Query, Stats, TagCount};
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::api::{
    ChangePassword, CheckUsername, Credentials, DeleteAccount, Health, ImportResult, LimitParams,
    NoteDto, NoteInput, SearchParams, Session, SnoozeBody, UpdateNote, User, UsernameStatus,
};
use crate::auth::{self, AuthUser, LoginLimiter};
use crate::db::Db;
use crate::error::{ApiError, Result};
use crate::web;

pub struct ServerConfig {
    /// Whether new accounts can be created (`CAIRN_SIGNUP=closed` turns it off).
    pub signup_open: bool,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Db>,
    pub config: Arc<ServerConfig>,
    pub limiter: Arc<LoginLimiter>,
}

impl AppState {
    pub fn new(db: Db, config: ServerConfig) -> AppState {
        AppState {
            db: Arc::new(db),
            config: Arc::new(config),
            limiter: Arc::new(LoginLimiter::default()),
        }
    }
}

/// At most this many notes per import request.
const MAX_IMPORT: usize = 1000;

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/auth/check", post(check_username))
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/password", post(change_password))
        .route("/auth/delete", post(delete_account))
        .route("/stats", get(stats))
        .route("/notes", get(search).post(create))
        .route("/notes/{id}", get(get_note).patch(update).delete(trash))
        .route("/notes/{id}/open", post(record_open))
        .route("/notes/{id}/snooze", post(snooze))
        .route("/notes/{id}/restore", post(restore))
        .route("/trash", get(trashed).delete(empty_trash))
        .route("/trash/{id}", axum::routing::delete(purge))
        .route("/resolve/{fragment}", get(resolve))
        .route("/review", get(review))
        .route("/graph", get(graph))
        .route("/tags", get(tags))
        .route("/import", post(import))
        .route("/export", get(export))
        .fallback(|| async { ApiError::NotFound("no such endpoint".into()) });

    // The desktop app and browser extensions call the API from their own origins.
    // (Requests carry a bearer token, never cookies, so this doesn't open CSRF.)
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin: &HeaderValue, _| {
            let o = origin.as_bytes();
            o.starts_with(b"chrome-extension://")
                || o.starts_with(b"moz-extension://")
                || o.starts_with(b"safari-web-extension://")
                || o == b"tauri://localhost"
                || o == b"http://tauri.localhost"
                || o == b"https://tauri.localhost"
        }))
        .allow_methods(tower_http::cors::Any)
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);

    Router::new()
        .nest("/api", api)
        .fallback(web::serve_ui)
        .layer(cors)
        .layer(CompressionLayer::new())
        .with_state(state)
}

async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        version: env!("CARGO_PKG_VERSION").into(),
    })
}

// ------------------------------------------------------------------ accounts

async fn check_username(
    State(state): State<AppState>,
    Json(body): Json<CheckUsername>,
) -> Result<Json<UsernameStatus>> {
    let signup_open = state.config.signup_open;
    let Some(name) = auth::normalize_username(&body.username) else {
        return Ok(Json(UsernameStatus {
            exists: false,
            valid: false,
            signup_open,
        }));
    };
    Ok(Json(UsernameStatus {
        exists: state.db.user_exists(&name).await?,
        valid: true,
        signup_open,
    }))
}

async fn start_session(state: &AppState, user: User, device: Option<String>) -> Result<Session> {
    let token = auth::new_token()?;
    state
        .db
        .create_session(&user.id, &auth::token_hash(&token), device.as_deref())
        .await?;
    Ok(Session { token, user })
}

async fn register(State(state): State<AppState>, Json(c): Json<Credentials>) -> Result<Response> {
    if !state.config.signup_open {
        return Err(ApiError::Forbidden(
            "this server isn't taking new accounts".into(),
        ));
    }
    let username = auth::normalize_username(&c.username).ok_or_else(|| {
        ApiError::BadRequest("usernames are 3-32 characters: a-z, 0-9, '.', '_' or '-'".into())
    })?;
    auth::check_password(&c.password)?;
    let hash = auth::hash_password(c.password).await?;
    let user = state.db.create_user(&username, &hash).await?;
    tracing::info!("new account: {username}");
    let session = start_session(&state, user, c.device).await?;
    Ok((StatusCode::CREATED, Json(session)).into_response())
}

async fn login(State(state): State<AppState>, Json(c): Json<Credentials>) -> Result<Json<Session>> {
    let username = auth::normalize_username(&c.username).ok_or(ApiError::BadLogin)?;
    state.limiter.check(&username)?;
    let Some((user, hash)) = state.db.find_user(&username).await? else {
        state.limiter.failed(&username);
        return Err(ApiError::BadLogin);
    };
    if !auth::verify_password(c.password, hash).await? {
        state.limiter.failed(&username);
        return Err(ApiError::BadLogin);
    }
    state.limiter.succeeded(&username);
    Ok(Json(start_session(&state, user, c.device).await?))
}

async fn logout(State(state): State<AppState>, auth: AuthUser) -> Result<StatusCode> {
    state.db.delete_session(&auth.token_hash).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn me(auth: AuthUser) -> Json<User> {
    Json(auth.user)
}

async fn change_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<ChangePassword>,
) -> Result<StatusCode> {
    let current = state.db.password_hash(&auth.user.id).await?;
    if !auth::verify_password(body.current, current).await? {
        return Err(ApiError::BadLogin);
    }
    auth::check_password(&body.new)?;
    let hash = auth::hash_password(body.new).await?;
    state.db.set_password(&auth.user.id, &hash).await?;
    state
        .db
        .delete_other_sessions(&auth.user.id, &auth.token_hash)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete the account and every note in it. Needs the password.
async fn delete_account(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<DeleteAccount>,
) -> Result<StatusCode> {
    let hash = state.db.password_hash(&auth.user.id).await?;
    if !auth::verify_password(body.password, hash).await? {
        return Err(ApiError::BadLogin);
    }
    state.db.delete_user(&auth.user.id).await?;
    tracing::info!("deleted account: {}", auth.user.username);
    Ok(StatusCode::NO_CONTENT)
}

// --------------------------------------------------------------------- notes

async fn stats(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Stats>> {
    Ok(Json(state.db.stats(&auth.user.id).await?))
}

async fn search(
    State(state): State<AppState>,
    auth: AuthUser,
    UrlQuery(params): UrlQuery<SearchParams>,
) -> Result<Json<Vec<Hit>>> {
    let query = Query::parse(params.q.as_deref().unwrap_or(""))?;
    let order = match params.order.as_deref() {
        Some("recent") => Order::Recent,
        Some("score") => Order::Score,
        _ if query.has_text() => Order::Score,
        _ => Order::Recent,
    };
    let limit = params.limit.unwrap_or(50).clamp(1, 500);
    Ok(Json(
        state.db.search(&auth.user.id, query, order, limit).await?,
    ))
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(input): Json<NoteInput>,
) -> Result<Response> {
    if input.is_empty() {
        return Err(ApiError::BadRequest("the note is empty".into()));
    }
    let note = state.db.create(&auth.user.id, input).await?;
    Ok((StatusCode::CREATED, Json(note)).into_response())
}

async fn get_note(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<NoteDto>> {
    Ok(Json(state.db.get(&auth.user.id, &id).await?))
}

async fn resolve(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(fragment): Path<String>,
) -> Result<Json<NoteDto>> {
    let id = state.db.resolve(&auth.user.id, &fragment).await?;
    Ok(Json(state.db.get(&auth.user.id, &id).await?))
}

async fn update(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateNote>,
) -> Result<Json<NoteDto>> {
    Ok(Json(
        state
            .db
            .update(&auth.user.id, &id, body.patch, body.version)
            .await?,
    ))
}

async fn trash(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    state.db.trash(&auth.user.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn restore(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<NoteDto>> {
    Ok(Json(state.db.restore(&auth.user.id, &id).await?))
}

async fn trashed(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Vec<Hit>>> {
    Ok(Json(state.db.trashed(&auth.user.id).await?))
}

/// Delete one note in the trash for good.
async fn purge(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    state.db.purge(&auth.user.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete everything in the trash for good.
async fn empty_trash(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<serde_json::Value>> {
    let deleted = state.db.empty_trash(&auth.user.id).await?;
    Ok(Json(serde_json::json!({ "deleted": deleted })))
}

async fn record_open(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    state.db.record_open(&auth.user.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn snooze(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    body: Option<Json<SnoozeBody>>,
) -> Result<Json<NoteDto>> {
    let days = body.and_then(|Json(b)| b.days);
    Ok(Json(state.db.snooze(&auth.user.id, &id, days).await?))
}

async fn review(
    State(state): State<AppState>,
    auth: AuthUser,
    UrlQuery(params): UrlQuery<LimitParams>,
) -> Result<Json<Vec<Hit>>> {
    let limit = params.limit.unwrap_or(20).clamp(1, 200);
    Ok(Json(state.db.due(&auth.user.id, limit).await?))
}

async fn graph(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Graph>> {
    Ok(Json(state.db.graph(&auth.user.id).await?))
}

async fn tags(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Vec<TagCount>>> {
    Ok(Json(state.db.tags(&auth.user.id).await?))
}

async fn import(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(notes): Json<Vec<NoteInput>>,
) -> Result<Json<ImportResult>> {
    if notes.len() > MAX_IMPORT {
        return Err(ApiError::BadRequest(format!(
            "send at most {MAX_IMPORT} notes per request"
        )));
    }
    Ok(Json(state.db.import(&auth.user.id, notes).await?))
}

async fn export(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Vec<NoteDto>>> {
    Ok(Json(state.db.export(&auth.user.id).await?))
}
