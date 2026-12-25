//! What devices and the server exchange to stay the same.
//!
//! The server numbers every change to someone's notes and points. A device asks
//! for "everything after number N" and gets a [`Delta`]; it sends its own
//! [`Change`]s and gets a [`PushReply`]: how each one went, and the delta since N.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::changes::{Applied, Change, Op};
use crate::note::Note;
use crate::points::Point;

/// A note as stored: with its place in the order of changes, and what isn't part
/// of the note itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredNote {
    #[serde(flatten)]
    pub note: Note,
    #[serde(default)]
    pub version: i32,
    #[serde(default)]
    pub opens: u32,
    /// In the trash since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<DateTime<Utc>>,
    /// Number of the last change to it.
    #[serde(default)]
    pub seq: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredPoint {
    #[serde(flatten)]
    pub point: Point,
    #[serde(default)]
    pub seq: i64,
}

/// A topic group and the topics in it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GroupTags {
    pub name: String,
    pub tags: Vec<String>,
}

/// Everything that changed after some number (or everything there is).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Delta {
    /// Ask for what comes after this next time.
    pub seq: i64,
    /// Send it back with `wait` to be told about the next change.
    #[serde(default)]
    pub rev: u64,
    /// This is everything: drop whatever isn't in it.
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub notes: Vec<StoredNote>,
    #[serde(default)]
    pub points: Vec<StoredPoint>,
    /// Ids of notes and points deleted for good.
    #[serde(default)]
    pub gone: Vec<String>,
    /// All the topic groups, in order.
    #[serde(default)]
    pub groups: Vec<GroupTags>,
}

/// `POST /api/changes`
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Push {
    /// The device's number; the reply brings it up to date from there. Left out by
    /// clients that keep no copy (the terminal, the browser extension).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Applied, now or the first time it was sent.
    Done,
    /// The text was changed somewhere else too; everything but the text was applied.
    Clash,
    /// The note it changes was deleted for good.
    Gone,
    /// Not something the server accepts; `message` says why.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeResult {
    pub id: String,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PushReply {
    pub results: Vec<ChangeResult>,
    /// Only when the push had a `since`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<Delta>,
}

/// Apply a change to the note it's about (`None` if there's no such note). Writing
/// in a note that's in the trash takes it back out: an edit is never lost to a
/// delete on another device.
pub fn apply_to_note(op: &Op, slot: &mut Option<StoredNote>, at: DateTime<Utc>) -> Outcome {
    let Some(stored) = slot else {
        return match op {
            Op::NoteAdd { note } => {
                let mut note = note.clone();
                note.clean();
                *slot = Some(StoredNote {
                    note,
                    version: 1,
                    opens: 0,
                    deleted_at: None,
                    seq: 0,
                });
                Outcome::Done
            }
            Op::NoteEdit { edit, .. } if edit.is_writing() => Outcome::Gone,
            _ => Outcome::Done,
        };
    };
    let before = stored.note.clone();
    let mut outcome = Outcome::Done;
    match op {
        Op::NoteEdit { edit, .. } => {
            if edit.apply(&mut stored.note) == Applied::Clash {
                outcome = Outcome::Clash;
            }
            if edit.is_writing() {
                stored.deleted_at = None;
            }
        }
        Op::NoteSnooze { until, .. } if stored.note.meta.resurface != Some(*until) => {
            crate::review::snooze_until(&mut stored.note, *until);
        }
        Op::NoteOpened { .. } => stored.opens = stored.opens.saturating_add(1),
        Op::NoteTrash { .. } => {
            stored.deleted_at.get_or_insert(at);
        }
        Op::NoteRestore { .. } => stored.deleted_at = None,
        Op::NotePurge { .. } if stored.deleted_at.is_some() => {
            *slot = None;
            return Outcome::Done;
        }
        _ => {}
    }
    if stored.note != before {
        stored.note.meta.updated = at;
        stored.version += 1;
    }
    outcome
}

/// Apply a change to the point it's about.
pub fn apply_to_point(op: &Op, slot: &mut Option<Point>, at: DateTime<Utc>) {
    match (op, slot.as_mut()) {
        (Op::PointAdd { point }, None) => {
            let mut point = point.clone();
            point.clean();
            *slot = Some(point);
        }
        (Op::PointEdit { edit, .. }, Some(point)) => {
            edit.apply(point);
            point.updated = at;
        }
        (Op::PointRemove { .. }, Some(_)) => *slot = None,
        _ => {}
    }
}
