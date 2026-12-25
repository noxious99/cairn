//! HTTP routes. `/api/auth/*` signs people in; every other `/api` route needs a
//! session token and only ever touches that user's notes. Other paths serve the web UI.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query as UrlQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use cairn_core::changes::{Change, Op};
use cairn_core::library::{Library, PointView, Stored};
use cairn_core::points::NewPoint;
use cairn_core::sync::{Push, PushReply};
use cairn_core::{Graph, Hit, Order, Query, Stats, TagCount};
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::api::{
    ChangePassword, Changed, CheckUsername, Credentials, DeleteAccount, GroupOrder, Health,
    ImportResult, LimitParams, NewGroup, NoteDto, NoteInput, PlaceTopic, RenameGroup, RenameTopic,
    SearchParams, Session, Shelf, ShelfInput, ShelfParams, SnoozeBody, SyncParams, Today,
    TodayParams, Topics, UpdateNote, User, UsernameStatus,
};
use crate::auth::{self, AuthUser, LoginLimiter, SessionCache};
use crate::db::Db;
use crate::error::{ApiError, Result};
use crate::sync::MAX_CHANGES;
use crate::{shelf, web};

pub struct ServerConfig {
    /// Whether new accounts can be created (`CAIRN_SIGNUP=closed` turns it off).
    pub signup_open: bool,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Db>,
    pub config: Arc<ServerConfig>,
    pub limiter: Arc<LoginLimiter>,
    pub sessions: Arc<SessionCache>,
    pub shelf: Arc<shelf::Hub>,
    /// Wakes devices when someone's notes, points or groups change.
    pub changes: Arc<shelf::Hub>,
}

impl AppState {
    pub fn new(db: Db, config: ServerConfig) -> AppState {
        AppState {
            db: Arc::new(db),
            config: Arc::new(config),
            limiter: Arc::new(LoginLimiter::default()),
            sessions: Arc::new(SessionCache::default()),
            shelf: Arc::new(shelf::Hub::default()),
            changes: Arc::new(shelf::Hub::default()),
        }
    }
}

/// At most this many notes per import request.
const MAX_IMPORT: usize = 1000;

/// Changes made offline can add up; notes carry the text they were edited from.
const MAX_PUSH_BYTES: usize = 32 * 1024 * 1024;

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
        .route("/today", get(today))
        .route("/topics", get(topics))
        .route("/topics/order", axum::routing::put(order_groups))
        .route("/topics/groups", post(create_group))
        .route(
            "/topics/groups/{name}",
            axum::routing::patch(rename_group).delete(delete_group),
        )
        .route(
            "/topics/tags/{tag}",
            axum::routing::put(place_topic).delete(delete_topic),
        )
        .route("/topics/tags/{tag}/rename", post(rename_topic))
        .route("/topics/hashtags/{tag}", post(adopt_hashtag))
        .route("/shelf", get(shelf_items).post(shelve))
        .route("/shelf/{id}", axum::routing::delete(unshelve))
        .route("/sync", get(sync))
        .route(
            "/changes",
            post(push).layer(DefaultBodyLimit::max(MAX_PUSH_BYTES)),
        )
        .route("/points", get(points).post(add_point))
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
    state.sessions.forget(&auth.token_hash);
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
    state
        .sessions
        .forget_user(&auth.user.id, Some(&auth.token_hash));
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
    state.sessions.forget_user(&auth.user.id, None);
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
    state.changes.changed(&auth.user.id);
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
    let note = state
        .db
        .update(&auth.user.id, &id, body.patch, body.version)
        .await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(note))
}

async fn trash(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    state.db.trash(&auth.user.id, &id).await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn restore(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<NoteDto>> {
    let note = state.db.restore(&auth.user.id, &id).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(note))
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
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

/// Delete everything in the trash for good.
async fn empty_trash(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<serde_json::Value>> {
    let deleted = state.db.empty_trash(&auth.user.id).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(serde_json::json!({ "deleted": deleted })))
}

async fn record_open(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    state.db.record_open(&auth.user.id, &id).await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn snooze(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    body: Option<Json<SnoozeBody>>,
) -> Result<Json<NoteDto>> {
    let days = body.and_then(|Json(b)| b.days);
    let note = state.db.snooze(&auth.user.id, &id, days).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(note))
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

// -------------------------------------------------------------------- topics

/// Notes sorted and reviewed today, where the person is (`tz`: minutes east of UTC).
async fn today(
    State(state): State<AppState>,
    auth: AuthUser,
    UrlQuery(params): UrlQuery<TodayParams>,
) -> Result<Json<Today>> {
    let tz = params.tz.unwrap_or(0).clamp(-14 * 60, 14 * 60);
    Ok(Json(state.db.today(&auth.user.id, tz).await?))
}

async fn topics(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Topics>> {
    Ok(Json(state.db.topics(&auth.user.id).await?))
}

async fn create_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<NewGroup>,
) -> Result<StatusCode> {
    state.db.create_group(&auth.user.id, &body.name).await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::CREATED)
}

async fn rename_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(name): Path<String>,
    Json(body): Json<RenameGroup>,
) -> Result<StatusCode> {
    state
        .db
        .rename_group(&auth.user.id, &name, &body.name)
        .await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(name): Path<String>,
) -> Result<StatusCode> {
    state.db.delete_group(&auth.user.id, &name).await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn order_groups(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<GroupOrder>,
) -> Result<StatusCode> {
    state.db.order_groups(&auth.user.id, &body.groups).await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn place_topic(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(tag): Path<String>,
    Json(body): Json<PlaceTopic>,
) -> Result<StatusCode> {
    state
        .db
        .place_topic(&auth.user.id, &tag, body.group.as_deref())
        .await?;
    state.changes.changed(&auth.user.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn rename_topic(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(tag): Path<String>,
    Json(body): Json<RenameTopic>,
) -> Result<Json<Changed>> {
    let changed = state.db.rename_topic(&auth.user.id, &tag, &body.to).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(changed))
}

async fn delete_topic(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(tag): Path<String>,
) -> Result<Json<Changed>> {
    let changed = state.db.delete_topic(&auth.user.id, &tag).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(changed))
}

/// Make a `#hashtag` written in notes' text into a topic on those notes.
async fn adopt_hashtag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(tag): Path<String>,
) -> Result<Json<Changed>> {
    let changed = state.db.adopt_hashtag(&auth.user.id, &tag).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(changed))
}

// --------------------------------------------------------------------- shelf

/// The Shelf. With `rev` (from the last answer) and `wait`, holds the request
/// until the Shelf changes or `wait` seconds pass (then 204 No Content).
async fn shelf_items(
    State(state): State<AppState>,
    auth: AuthUser,
    UrlQuery(params): UrlQuery<ShelfParams>,
) -> Result<Response> {
    let Some(rev) = state
        .shelf
        .wait(&auth.user.id, params.rev, params.wait)
        .await
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let items = state.db.shelf(&auth.user.id, &auth.token_hash).await?;
    Ok(Json(Shelf { rev, items }).into_response())
}

async fn shelve(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(input): Json<ShelfInput>,
) -> Result<Response> {
    let input = shelf::clean_input(input)?;
    let item = state
        .db
        .shelve(
            &auth.user.id,
            input,
            &auth.token_hash,
            auth.device.as_deref(),
        )
        .await?;
    state.shelf.changed(&auth.user.id);
    Ok((StatusCode::CREATED, Json(item)).into_response())
}

/// Take an item off the Shelf. Fine if another device already did.
async fn unshelve(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    if state.db.unshelve(&auth.user.id, &id).await? {
        state.shelf.changed(&auth.user.id);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------- sync

/// What changed after `since` (or everything). With `rev` (from the last answer)
/// and `wait`, holds the request until something does (else 204 No Content).
async fn sync(
    State(state): State<AppState>,
    auth: AuthUser,
    UrlQuery(params): UrlQuery<SyncParams>,
) -> Result<Response> {
    let Some(rev) = state
        .changes
        .wait(&auth.user.id, params.rev, params.wait)
        .await
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let mut delta = state.db.changes_since(&auth.user.id, params.since).await?;
    delta.rev = rev;
    Ok(Json(delta).into_response())
}

/// Changes made on a device. Sending the same ones again is harmless.
async fn push(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Push>,
) -> Result<Json<PushReply>> {
    if body.changes.len() > MAX_CHANGES {
        return Err(ApiError::BadRequest(format!(
            "send at most {MAX_CHANGES} changes per request"
        )));
    }
    let results = state
        .db
        .apply_changes(
            &auth.user.id,
            &body.changes,
            &auth.token_hash,
            auth.device.as_deref(),
        )
        .await?;
    let is_shelf = |c: &Change| matches!(c.op, Op::ShelfAdd { .. });
    if body.changes.iter().any(is_shelf) {
        state.shelf.changed(&auth.user.id);
    }
    if !body.changes.iter().all(is_shelf) {
        state.changes.changed(&auth.user.id);
    }
    let delta = match body.since {
        Some(since) => Some(state.db.changes_since(&auth.user.id, Some(since)).await?),
        None => None,
    };
    Ok(Json(PushReply { results, delta }))
}

/// Study points, newest first.
async fn points(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Vec<PointView>>> {
    let library = Library::load(Stored {
        points: state.db.points(&auth.user.id).await?,
        ..Stored::default()
    });
    Ok(Json(library.points()))
}

/// Save a study point; see [`crate::db::Db::add_point`].
async fn add_point(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(new): Json<NewPoint>,
) -> Result<(StatusCode, Json<PointView>)> {
    let point = state
        .db
        .add_point(&auth.user.id, new, &auth.token_hash, auth.device.as_deref())
        .await?;
    state.changes.changed(&auth.user.id);
    Ok((StatusCode::CREATED, Json(point)))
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
    let result = state.db.import(&auth.user.id, notes).await?;
    state.changes.changed(&auth.user.id);
    Ok(Json(result))
}

async fn export(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Vec<NoteDto>>> {
    Ok(Json(state.db.export(&auth.user.id).await?))
}
