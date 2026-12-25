//! Changes made on a device and sent to the server later.
//!
//! Every device keeps its own copy of the notes and records what it does as
//! [`Change`]s. The device and the server apply a change with the same code, so
//! both end up with the same note. A change has its own id, so sending it twice
//! (after a timeout, say) does nothing the second time.
//!
//! When two devices change the same note: different fields are both kept; the same
//! field goes to whichever change reaches the server last; text is merged line by
//! line, and if both changed the same lines the change [clashes](Applied::Clash):
//! the server keeps its text and the device keeps its own until the person chooses.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::note::{Kind, Note, NotePatch, Status};
use crate::points::{Point, PointEdit};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub id: String,
    /// When it was made, by the device's clock.
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub op: Op,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    NoteAdd {
        note: Note,
    },
    NoteEdit {
        note_id: String,
        edit: Edit,
    },
    /// Bring it back for review on `until`.
    NoteSnooze {
        note_id: String,
        until: NaiveDate,
    },
    NoteOpened {
        note_id: String,
    },
    NoteTrash {
        note_id: String,
    },
    NoteRestore {
        note_id: String,
    },
    /// Delete a note in the trash for good.
    NotePurge {
        note_id: String,
    },
    PointAdd {
        point: Point,
    },
    PointEdit {
        point_id: String,
        edit: PointEdit,
    },
    PointRemove {
        point_id: String,
    },
    ShelfAdd {
        item: ShelfAdd,
    },
}

/// Something to put on the Shelf, with the id the device gave it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ShelfAdd {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// A change to a note's fields. Topics are added and removed one by one, and text
/// carries what it was changed from, so edits from two devices can be combined.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<BodyEdit>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyEdit {
    /// The text the edit started from.
    pub base: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Applied {
    Done,
    /// The same lines were changed somewhere else. Everything but the text was applied.
    Clash,
}

impl Change {
    pub fn new(op: Op) -> Change {
        Change {
            id: crate::note::new_id(),
            at: crate::note::now(),
            op,
        }
    }

    /// The note this changes, if it's about a note.
    pub fn note_id(&self) -> Option<&str> {
        match &self.op {
            Op::NoteAdd { note } => Some(&note.meta.id),
            Op::NoteEdit { note_id, .. }
            | Op::NoteSnooze { note_id, .. }
            | Op::NoteOpened { note_id }
            | Op::NoteTrash { note_id }
            | Op::NoteRestore { note_id }
            | Op::NotePurge { note_id } => Some(note_id),
            _ => None,
        }
    }

    /// The point this changes, if it's about a point.
    pub fn point_id(&self) -> Option<&str> {
        match &self.op {
            Op::PointAdd { point } => Some(&point.id),
            Op::PointEdit { point_id, .. } | Op::PointRemove { point_id } => Some(point_id),
            _ => None,
        }
    }

    /// Fold `next` into this change, if it carries straight on from it. Typing makes
    /// an edit every second or so; joined up, they're sent as one.
    pub fn join(&mut self, next: &Change) -> bool {
        match (&mut self.op, &next.op) {
            (
                Op::NoteEdit { note_id: a, edit },
                Op::NoteEdit {
                    note_id: b,
                    edit: then,
                },
            ) if a == b => {
                if let (Some(mine), Some(theirs)) = (&edit.body, &then.body)
                    && mine.text != theirs.base
                {
                    return false;
                }
                edit.join(then);
                self.at = next.at;
                true
            }
            _ => false,
        }
    }
}

impl Edit {
    /// The edit that takes `note` to `patch`. `base` is the text the new text was
    /// written over, when that isn't what the note says now.
    pub fn from_patch(note: &Note, patch: NotePatch, base: Option<String>) -> Edit {
        let mut edit = Edit {
            title: patch.title,
            kind: patch.kind,
            status: patch.status,
            priority: patch.priority,
            url: patch.url,
            body: patch.body.map(|text| BodyEdit {
                base: base.unwrap_or_else(|| note.body.clone()),
                text,
            }),
            ..Edit::default()
        };
        if let Some(tags) = patch.tags {
            let mut wanted = note.clone();
            NotePatch {
                tags: Some(tags),
                ..NotePatch::default()
            }
            .apply(&mut wanted);
            let (had, want) = (&note.meta.tags, wanted.meta.tags);
            edit.remove_tags = had.iter().filter(|t| !want.contains(t)).cloned().collect();
            edit.add_tags = want.into_iter().filter(|t| !had.contains(t)).collect();
        }
        edit
    }

    pub fn is_empty(&self) -> bool {
        *self == Edit::default()
    }

    /// Whether it changes what the note says, rather than how it's sorted.
    pub fn is_writing(&self) -> bool {
        self.title.is_some() || self.body.is_some() || !self.add_tags.is_empty()
    }

    pub fn apply(&self, note: &mut Note) -> Applied {
        let mut tags = note.meta.tags.clone();
        tags.retain(|t| !self.remove_tags.contains(t));
        tags.extend(self.add_tags.iter().cloned());
        let (body, applied) = match &self.body {
            None => (None, Applied::Done),
            Some(b) => match merge_text(&b.base, &b.text, &note.body) {
                Some(merged) => (Some(merged), Applied::Done),
                None => (None, Applied::Clash),
            },
        };
        NotePatch {
            title: self.title.clone(),
            body,
            kind: self.kind,
            status: self.status,
            priority: self.priority,
            tags: Some(tags),
            url: self.url.clone(),
        }
        .apply(note);
        applied
    }

    fn join(&mut self, then: &Edit) {
        fn over<T: Clone>(a: &mut Option<T>, b: &Option<T>) {
            if b.is_some() {
                a.clone_from(b);
            }
        }
        over(&mut self.title, &then.title);
        over(&mut self.kind, &then.kind);
        over(&mut self.status, &then.status);
        over(&mut self.priority, &then.priority);
        over(&mut self.url, &then.url);
        self.add_tags.retain(|t| !then.remove_tags.contains(t));
        self.remove_tags.retain(|t| !then.add_tags.contains(t));
        for t in &then.add_tags {
            if !self.add_tags.contains(t) {
                self.add_tags.push(t.clone());
            }
        }
        for t in &then.remove_tags {
            if !self.remove_tags.contains(t) {
                self.remove_tags.push(t.clone());
            }
        }
        match (&mut self.body, &then.body) {
            (Some(b), Some(next)) => b.text.clone_from(&next.text),
            (None, Some(next)) => self.body = Some(next.clone()),
            _ => {}
        }
    }
}

/// Combine two edits of `base`, line by line. `None` if both changed the same lines
/// in different ways.
pub fn merge_text(base: &str, mine: &str, theirs: &str) -> Option<String> {
    let clean = |s: &str| {
        s.replace("\r\n", "\n")
            .trim_start_matches('\n')
            .trim_end()
            .to_string()
    };
    let (base, mine, theirs) = (clean(base), clean(mine), clean(theirs));
    if mine == theirs || theirs == base {
        return Some(mine);
    }
    if mine == base {
        return Some(theirs);
    }
    // Every line ends with a newline, or a new last line would count as a change
    // to the line before it.
    let lines = |s: String| s + "\n";
    diffy::merge(&lines(base), &lines(mine), &lines(theirs))
        .ok()
        .map(|m| m.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note::NewNote;

    fn note(body: &str, tags: &[&str]) -> Note {
        Note::create(NewNote {
            body: body.into(),
            title: Some("t".into()),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..NewNote::default()
        })
    }

    fn body_edit(base: &str, text: &str) -> Edit {
        Edit {
            body: Some(BodyEdit {
                base: base.into(),
                text: text.into(),
            }),
            ..Edit::default()
        }
    }

    #[test]
    fn different_paragraphs_merge() {
        let base = "one\n\ntwo\n\nthree";
        assert_eq!(
            merge_text(base, "ONE\n\ntwo\n\nthree", "one\n\ntwo\n\nTHREE").as_deref(),
            Some("ONE\n\ntwo\n\nTHREE")
        );
        // One added at the end, the other changed the start
        assert_eq!(
            merge_text(base, "one\n\ntwo\n\nthree\n\nfour", "uno\n\ntwo\n\nthree").as_deref(),
            Some("uno\n\ntwo\n\nthree\n\nfour")
        );
    }

    #[test]
    fn the_same_paragraph_clashes_and_keeps_theirs() {
        let mut n = note("their words", &[]);
        let mut edit = body_edit("words", "my words");
        edit.priority = Some(2);
        assert_eq!(edit.apply(&mut n), Applied::Clash);
        assert_eq!((n.body.as_str(), n.meta.priority), ("their words", 2));
    }

    #[test]
    fn applying_twice_changes_nothing_more() {
        let mut n = note("a\n\nb", &["x"]);
        let mut edit = body_edit("a\n\nb", "a\n\nb\n\nc");
        edit.add_tags = vec!["y".into()];
        edit.remove_tags = vec!["x".into()];
        assert_eq!(edit.apply(&mut n), Applied::Done);
        let once = n.clone();
        assert_eq!(edit.apply(&mut n), Applied::Done);
        assert_eq!(n, once);
        assert_eq!(n.meta.tags, ["y"]);
    }

    #[test]
    fn topics_from_two_devices_are_both_kept() {
        let start = note("a", &["x"]);
        let patch = |tags: &[&str]| NotePatch {
            tags: Some(tags.iter().map(|t| t.to_string()).collect()),
            ..NotePatch::default()
        };
        let phone = Edit::from_patch(&start, patch(&["x", "phone"]), None);
        let pc = Edit::from_patch(&start, patch(&["PC"]), None);
        let mut n = start;
        phone.apply(&mut n);
        pc.apply(&mut n);
        assert_eq!(n.meta.tags, ["phone", "pc"]);
    }

    #[test]
    fn typing_is_joined_into_one_change() {
        let edit = |base: &str, text: &str| {
            Change::new(Op::NoteEdit {
                note_id: "n".into(),
                edit: body_edit(base, text),
            })
        };
        let mut first = edit("a", "ab");
        let id = first.id.clone();
        assert!(first.join(&edit("ab", "abc")));
        assert_eq!(first.id, id);
        let Op::NoteEdit { edit: joined, .. } = &first.op else {
            unreachable!()
        };
        assert_eq!(joined, &body_edit("a", "abc"));
        // Written over different text: it can't be joined
        assert!(!first.join(&edit("something else", "x")));
    }

    #[test]
    fn changes_survive_json() {
        for op in [
            Op::NoteAdd {
                note: note("a", &["x"]),
            },
            Op::NoteTrash {
                note_id: "n".into(),
            },
            Op::NoteEdit {
                note_id: "n".into(),
                edit: body_edit("a", "b"),
            },
        ] {
            let change = Change::new(op);
            let json = serde_json::to_string(&change).unwrap();
            assert_eq!(serde_json::from_str::<Change>(&json).unwrap(), change);
        }
    }
}
