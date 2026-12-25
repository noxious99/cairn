//! JSON types of the HTTP API. The web UI, the CLI, the desktop app and the
//! browser extension all speak these.

pub use cairn_core::model::{NoteDto, NoteInput, TopicGroup, Topics, UngroupedTopic};

use cairn_core::NotePatch;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------------- accounts

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
}

/// `POST /api/auth/check`: does this username exist? Lets the UI say
/// "welcome back" or "create a new account".
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CheckUsername {
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsernameStatus {
    pub exists: bool,
    /// Whether the name is allowed (3-32 chars: a-z, 0-9, `.`, `_`, `-`).
    pub valid: bool,
    /// New accounts can be created on this server.
    pub signup_open: bool,
}

/// `POST /api/auth/register` and `POST /api/auth/login`
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// Shown in the session list, e.g. "tn on DESKTOP-1".
    #[serde(default)]
    pub device: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    /// Send as `Authorization: Bearer <token>`.
    pub token: String,
    pub user: User,
}

/// `POST /api/auth/password`
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChangePassword {
    pub current: String,
    pub new: String,
}

/// `POST /api/auth/delete`
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DeleteAccount {
    pub password: String,
}

// ---------------------------------------------------------------------- notes

/// `PATCH /api/notes/{id}`: the fields to change, plus the version you edited.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateNote {
    #[serde(flatten)]
    pub patch: NotePatch,
    /// If given and the note has changed since, the edit is rejected (409).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i32>,
}

/// `GET /api/notes?q=...&order=score|recent&limit=...`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchParams {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub order: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LimitParams {
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `POST /api/notes/{id}/snooze`
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SnoozeBody {
    #[serde(default)]
    pub days: Option<i64>,
}

// --------------------------------------------------------------------- shelf

/// `POST /api/shelf`: a link or some text to put on the Shelf.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShelfInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Something on the Shelf.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShelfItem {
    pub id: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub text: String,
    /// The device it was put there from, e.g. "web on Android".
    pub from: Option<String>,
    /// Put there from the device asking.
    pub mine: bool,
    pub created: DateTime<Utc>,
}

/// `GET /api/shelf` result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shelf {
    /// Send it back as `rev` to wait for the next change.
    pub rev: u64,
    /// Newest first.
    pub items: Vec<ShelfItem>,
}

/// `GET /api/shelf?rev=&wait=`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShelfParams {
    /// The `rev` of the last answer; with `wait`, the request is held until it changes.
    #[serde(default)]
    pub rev: Option<u64>,
    /// Seconds to wait for a change (at most 60).
    #[serde(default)]
    pub wait: Option<u64>,
}

/// `GET /api/sync?since=&rev=&wait=`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SyncParams {
    /// The `seq` of the last answer; left out, everything is sent.
    #[serde(default)]
    pub since: Option<i64>,
    /// The `rev` of the last answer; with `wait`, the request is held until it changes.
    #[serde(default)]
    pub rev: Option<u64>,
    /// Seconds to wait for a change (at most 60).
    #[serde(default)]
    pub wait: Option<u64>,
}

/// `POST /api/import` result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResult {
    pub imported: u64,
    /// Already imported earlier (same key).
    pub skipped: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Health {
    pub ok: bool,
    pub version: String,
}

// -------------------------------------------------------------------- topics

/// `GET /api/today?tz=<minutes>`: the stones on today's cairn.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Today {
    /// Notes taken out of the inbox today.
    pub sorted: u64,
    /// Due notes snoozed, finished or put away today.
    pub reviewed: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TodayParams {
    /// Minutes to add to UTC for local time (UTC+6 is 360).
    #[serde(default)]
    pub tz: Option<i32>,
}

/// `POST /api/topics/groups`
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NewGroup {
    pub name: String,
}

/// `PATCH /api/topics/groups/{name}`
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RenameGroup {
    pub name: String,
}

/// `PUT /api/topics/order`: group names, first to last.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct GroupOrder {
    pub groups: Vec<String>,
}

/// `PUT /api/topics/tags/{tag}`: put a topic in a group, or none.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct PlaceTopic {
    #[serde(default)]
    pub group: Option<String>,
}

/// `POST /api/topics/tags/{tag}/rename`: renaming to an existing topic merges them.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RenameTopic {
    pub to: String,
}

/// How many notes a topic change touched.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Changed {
    pub notes: u64,
}
