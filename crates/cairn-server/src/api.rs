//! JSON types of the HTTP API. The web UI, the CLI, the desktop app and the
//! browser extension all speak these.

use cairn_core::note::Frontmatter;
use cairn_core::{Kind, Link, NewNote, Note, NotePatch, NoteRef, Source, SourceType, Status};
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

/// A full note, with what links to it and what it links to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteDto {
    pub id: String,
    pub short_id: String,
    /// Increases on every change; send it back with an edit to catch conflicts.
    pub version: i32,
    pub meta: Frontmatter,
    pub body: String,
    #[serde(default)]
    pub backlinks: Vec<NoteRef>,
    #[serde(default)]
    pub links: Vec<Link>,
}

impl NoteDto {
    pub fn into_note(self) -> Note {
        Note {
            meta: self.meta,
            body: self.body,
        }
    }
}

/// A new note: `POST /api/notes`, and each item of `POST /api/import`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteInput {
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Defaults to `snippet` with a URL, else `note`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Page the note came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// How it was captured; defaults to `web` with a URL, else `manual`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceType>,
    /// Page or window title it was captured from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// For imports: keep the original dates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<DateTime<Utc>>,
    /// For imports: a stable key so the same thing is never imported twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<String>,
}

impl NoteInput {
    pub fn is_empty(&self) -> bool {
        self.body.trim().is_empty() && self.title.as_deref().unwrap_or("").trim().is_empty()
    }

    pub fn into_note(self) -> Note {
        let url = self.url.filter(|u| !u.trim().is_empty());
        let kind = self.kind.unwrap_or(if url.is_some() {
            Kind::Snippet
        } else {
            Kind::Note
        });
        let source = Source {
            kind: self.source.unwrap_or(if url.is_some() {
                SourceType::Web
            } else {
                SourceType::Manual
            }),
            url,
            title: self.source_title.filter(|t| !t.trim().is_empty()),
            repo: self.repo.filter(|r| !r.trim().is_empty()),
            branch: self.branch.filter(|b| !b.trim().is_empty()),
        };
        let mut note = Note::create(NewNote {
            body: self.body,
            title: self.title,
            kind,
            status: self.status.unwrap_or_default(),
            priority: self.priority.unwrap_or(0),
            tags: self.tags,
            source,
            created: self.created,
            imported: self.imported,
            ..NewNote::default()
        });
        if let Some(updated) = self.updated {
            note.meta.updated = updated.max(note.meta.created);
        }
        note
    }
}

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
