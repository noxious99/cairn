//! The note model: YAML frontmatter + Markdown body, stored as one `.md` file.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, NaiveDate, SubsecRound, Utc};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{Error, Result};
use crate::links;

/// Defines a lowercase string enum with `as_str`, `Display`, `FromStr`, serde and `ALL`.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident default $default:ident { $($variant:ident => $s:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $s)] $variant),+
        }

        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];

            pub fn as_str(&self) -> &'static str {
                match self { $($name::$variant => $s),+ }
            }
        }

        impl Default for $name {
            fn default() -> Self { $name::$default }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.pad(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = Error;
            fn from_str(s: &str) -> Result<Self> {
                match s.to_ascii_lowercase().as_str() {
                    $($s => Ok($name::$variant),)+
                    _ => Err(Error::Invalid(format!(
                        "unknown {} '{}' (expected one of: {})",
                        stringify!($name).to_lowercase(),
                        s,
                        [$($s),+].join(", ")
                    ))),
                }
            }
        }
    };
}

string_enum! {
    /// What kind of thing the note is.
    Kind default Note {
        Note => "note",
        Snippet => "snippet",
        Idea => "idea",
        Fix => "fix",
        Todo => "todo",
    }
}

string_enum! {
    /// Where the note is in its life. Everything starts in the inbox.
    Status default Inbox {
        Inbox => "inbox",
        Active => "active",
        Done => "done",
        Archived => "archived",
    }
}

string_enum! {
    /// How the note was captured.
    SourceType default Manual {
        Manual => "manual",
        Terminal => "terminal",
        Web => "web",
        Claude => "claude",
        Phone => "phone",
        Import => "import",
    }
}

/// Context captured automatically with the note.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    #[serde(rename = "type", default)]
    pub kind: SourceType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Page or window title the note was captured from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frontmatter {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: Source,
    #[serde(default = "now")]
    pub created: DateTime<Utc>,
    #[serde(default = "now")]
    pub updated: DateTime<Utc>,
    /// When the note should come back for review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resurface: Option<NaiveDate>,
    /// How many times it has been snoozed in review (sets the next interval).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reviews: u8,
    /// Where an imported note came from, e.g. `keep:Some note.json`; prevents double imports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<String>,
    /// Fields written by other tools (e.g. Obsidian `aliases`), kept as-is.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_yaml_ng::Value>,
}

impl Frontmatter {
    fn blank() -> Self {
        let now = now();
        Frontmatter {
            id: String::new(),
            title: String::new(),
            kind: Kind::default(),
            status: Status::default(),
            priority: 0,
            tags: Vec::new(),
            source: Source::default(),
            created: now,
            updated: now,
            resurface: None,
            reviews: 0,
            imported: None,
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub meta: Frontmatter,
    pub body: String,
}

/// Everything needed to create a note. Unset fields get sensible defaults.
#[derive(Debug, Clone, Default)]
pub struct NewNote {
    pub body: String,
    pub title: Option<String>,
    pub kind: Kind,
    pub status: Status,
    pub priority: u8,
    pub tags: Vec<String>,
    pub source: Source,
    /// Defaults to now.
    pub created: Option<DateTime<Utc>>,
    /// Defaults to a few days out for inbox notes (see `review`); none for imports.
    pub resurface: Option<NaiveDate>,
    pub imported: Option<String>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

pub const MAX_PRIORITY: u8 = 3;

pub fn now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(0)
}

/// A new ULID: 26 chars, sortable by creation time, unique across devices.
pub fn new_id() -> String {
    Ulid::generate().to_string()
}

/// Whether `id` looks like one of ours: a ULID.
pub fn is_id(id: &str) -> bool {
    id.len() == 26
        && id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

impl Note {
    pub fn create(new: NewNote) -> Note {
        let body = clean_body(&new.body);
        let title = match new.title {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ => derive_title(&body),
        };
        let mut meta = Frontmatter::blank();
        meta.id = new_id();
        meta.title = title;
        meta.kind = new.kind;
        meta.status = new.status;
        meta.priority = new.priority.min(MAX_PRIORITY);
        meta.tags = normalize_tags(&new.tags);
        meta.source = new.source;
        if let Some(created) = new.created {
            meta.created = created.trunc_subsecs(0);
            meta.updated = meta.created;
        }
        meta.resurface = new.resurface.or_else(|| {
            (new.imported.is_none() && new.status == Status::Inbox)
                .then(crate::review::first_resurface)
        });
        meta.imported = new.imported;
        Note { meta, body }
    }

    /// Bring a note made elsewhere into the shape [`Note::create`] gives.
    pub fn clean(&mut self) {
        self.body = clean_body(&self.body);
        let title = self.meta.title.trim();
        self.meta.title = if title.is_empty() {
            derive_title(&self.body)
        } else {
            title.to_string()
        };
        self.meta.priority = self.meta.priority.min(MAX_PRIORITY);
        self.meta.tags = normalize_tags(&self.meta.tags);
    }

    /// Change status; finished notes stop coming back for review.
    pub fn set_status(&mut self, status: Status) {
        self.meta.status = status;
        if matches!(status, Status::Done | Status::Archived) {
            self.meta.resurface = None;
        }
    }

    /// Parse a file's text. A file without frontmatter parses fine but has an empty
    /// `id`; the caller decides whether to adopt it (assign an id and rewrite).
    pub fn parse(text: &str) -> Result<Note> {
        let (meta, body) = match split_frontmatter(text) {
            Some((yaml, body)) if !yaml.trim().is_empty() => {
                (serde_yaml_ng::from_str::<Frontmatter>(yaml)?, body)
            }
            Some((_, body)) => (Frontmatter::blank(), body),
            None => (
                Frontmatter::blank(),
                text.strip_prefix('\u{feff}').unwrap_or(text),
            ),
        };
        let mut note = Note {
            meta,
            body: clean_body(body),
        };
        if note.meta.title.trim().is_empty() {
            note.meta.title = derive_title(&note.body);
        }
        note.meta.priority = note.meta.priority.min(MAX_PRIORITY);
        note.meta.tags = normalize_tags(&note.meta.tags);
        Ok(note)
    }

    pub fn to_markdown(&self) -> Result<String> {
        let yaml = serde_yaml_ng::to_string(&self.meta)?;
        let mut out = format!("---\n{yaml}---\n");
        if !self.body.is_empty() {
            out.push('\n');
            out.push_str(&self.body);
            out.push('\n');
        }
        Ok(out)
    }

    /// `01JF3K8Q2V...-borrow-checker-fix.md`
    pub fn file_name(&self) -> String {
        format!("{}-{}.md", self.meta.id, slug(&self.meta.title))
    }

    pub fn short_id(&self) -> String {
        short_id(&self.meta.id)
    }

    /// Frontmatter tags plus inline `#tags` from the body.
    pub fn all_tags(&self) -> Vec<String> {
        let mut tags = self.meta.tags.clone();
        for t in links::hashtags(&self.body) {
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
        tags
    }

    pub fn links(&self) -> Vec<String> {
        links::wikilinks(&self.body)
    }
}

/// A partial edit, e.g. from the web UI. Unset fields are left alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NotePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    /// Replaces the frontmatter tags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl NotePatch {
    pub fn apply(&self, note: &mut Note) {
        if let Some(body) = &self.body {
            note.body = clean_body(body);
        }
        if let Some(title) = &self.title {
            note.meta.title = if title.trim().is_empty() {
                derive_title(&note.body)
            } else {
                title.trim().to_string()
            };
        }
        if let Some(kind) = self.kind {
            note.meta.kind = kind;
        }
        if let Some(status) = self.status {
            note.set_status(status);
        }
        if let Some(p) = self.priority {
            note.meta.priority = p.min(MAX_PRIORITY);
        }
        if let Some(tags) = &self.tags {
            note.meta.tags = normalize_tags(tags);
        }
        if let Some(url) = &self.url {
            note.meta.source.url = Some(url.trim().to_string()).filter(|u| !u.is_empty());
        }
    }
}

/// The last 6 characters of a ULID. The first 10 encode time, so notes made close
/// together share a prefix; the tail is random and makes a good handle.
pub fn short_id(id: &str) -> String {
    let start = id.len().saturating_sub(6);
    id[start..].to_lowercase()
}

/// Split `---\nyaml\n---\nbody` into (yaml, body). `None` if there is no frontmatter.
fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare == "---" || bare == "..." {
            return Some((&rest[..offset], &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    None
}

fn clean_body(body: &str) -> String {
    body.trim_start_matches(['\r', '\n']).trim_end().to_string()
}

/// First meaningful line of the body, without Markdown markers, at most 80 chars.
pub fn derive_title(body: &str) -> String {
    let line = body
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['#', '-', '*', '>', ' '])
                .trim()
        })
        .find(|l| !l.is_empty() && !l.starts_with("```"))
        .unwrap_or("");
    if line.is_empty() {
        return "Untitled".to_string();
    }
    const MAX: usize = 80;
    if line.chars().count() <= MAX {
        line.to_string()
    } else {
        let cut: String = line.chars().take(MAX - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

/// `"Fix: Borrow checker (parser)!"` -> `"fix-borrow-checker-parser"`
pub fn slug(title: &str) -> String {
    let mut s = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() {
            s.extend(c.to_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    let s: String = s.chars().take(48).collect();
    let s = s.trim_matches('-');
    if s.is_empty() {
        "note".to_string()
    } else {
        s.to_string()
    }
}

fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.iter().flat_map(|t| t.split(',')) {
        let t = links::normalize_tag(t);
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_roundtrip() {
        let note = Note::create(NewNote {
            body: "\n# Borrow checker fix\n\nSplit the borrow. #rust see [[Lifetimes]]\n\n".into(),
            tags: vec!["Rust, Parser".into()],
            priority: 9,
            ..Default::default()
        });
        assert_eq!(note.meta.title, "Borrow checker fix");
        assert_eq!(note.meta.tags, vec!["rust", "parser"]);
        assert_eq!(note.meta.priority, MAX_PRIORITY);
        assert_eq!(note.all_tags(), vec!["rust", "parser"]);
        assert_eq!(note.links(), vec!["Lifetimes"]);

        let text = note.to_markdown().unwrap();
        assert!(text.starts_with("---\nid: "));
        assert_eq!(Note::parse(&text).unwrap(), note);
    }

    #[test]
    fn parses_plain_markdown_without_frontmatter() {
        let note = Note::parse("# Old notes from repo\n\nsome text").unwrap();
        assert!(note.meta.id.is_empty());
        assert_eq!(note.meta.title, "Old notes from repo");
        assert_eq!(note.body, "# Old notes from repo\n\nsome text");
    }

    #[test]
    fn keeps_unknown_frontmatter_fields() {
        let text = "---\nid: 01ABC\ntitle: T\naliases:\n- other\n---\nbody\n";
        let note = Note::parse(text).unwrap();
        assert!(note.meta.extra.contains_key("aliases"));
        assert!(note.to_markdown().unwrap().contains("aliases:"));
    }

    #[test]
    fn crlf_frontmatter() {
        let note = Note::parse("---\r\nid: X1\r\ntitle: Win\r\n---\r\nbody\r\n").unwrap();
        assert_eq!(note.meta.id, "X1");
        assert_eq!(note.body, "body");
    }

    #[test]
    fn slugs_and_titles() {
        assert_eq!(
            slug("Fix: Borrow checker (parser)!"),
            "fix-borrow-checker-parser"
        );
        assert_eq!(slug("!!!"), "note");
        assert_eq!(derive_title(""), "Untitled");
        assert_eq!(derive_title("```rust\nfn main() {}"), "fn main() {}");
    }
}
