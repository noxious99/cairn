//! Shapes the API returns for lists and lookups.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::note::{Frontmatter, Kind, NewNote, Note, Source, SourceType, Status};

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
    /// Study points ready today.
    #[serde(default)]
    pub study: u64,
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
    /// Given by the device, so sending the same note twice saves it once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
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
        if let Some(id) = self.id.filter(|id| crate::note::is_id(id)) {
            note.meta.id = id;
        }
        note
    }
}

/// `GET /api/topics`: topics (the tags added to notes as chips) in their groups.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Topics {
    pub groups: Vec<TopicGroup>,
    /// Topics in no group yet, each with the group Cairn would put it in.
    pub ungrouped: Vec<UngroupedTopic>,
    /// `#words` written in notes' text that aren't topics, most used first.
    pub hashtags: Vec<TagCount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopicGroup {
    pub name: String,
    /// Notes with any topic in the group (archived ones left out).
    pub count: u32,
    pub tags: Vec<TagCount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UngroupedTopic {
    pub tag: String,
    pub count: u32,
    /// The group of the topics it's most often used with.
    pub suggest: Option<String>,
}
