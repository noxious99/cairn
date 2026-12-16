//! Shapes the API returns for lists and lookups.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::note::{Kind, SourceType, Status};

/// Markers around matched words in `Hit::snippet`.
pub const HIGHLIGHT_START: char = '\u{1}';
pub const HIGHLIGHT_END: char = '\u{2}';

/// One search or list result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hit {
    pub id: String,
    pub short_id: String,
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub priority: u8,
    pub tags: Vec<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    pub source_type: SourceType,
    pub source_url: Option<String>,
    pub source_domain: Option<String>,
    pub source_repo: Option<String>,
    pub resurface: Option<NaiveDate>,
    pub opens: u32,
    pub backlinks: u32,
    pub score: f64,
    /// Matching excerpt for text searches, with highlight markers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    /// When it was moved to the trash (trash listings only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    /// Newest first.
    Recent,
    /// By `rank::score` (text relevance + your signals).
    Score,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Stats {
    pub notes: u64,
    pub inbox: u64,
    /// Due for review today.
    pub due: u64,
    /// In the trash.
    #[serde(default)]
    pub trash: u64,
}

/// A note referenced from another note.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteRef {
    pub id: String,
    pub title: String,
}

/// An outgoing [[link]] and the note it points to, if that note exists.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Link {
    pub target: String,
    pub id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
}
