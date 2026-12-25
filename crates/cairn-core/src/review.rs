//! Resurfacing: notes come back on a schedule so "look into later" actually happens.
//!
//! A new inbox note is due in 3 days. Each snooze pushes it further out
//! (3 → 7 → 21 → 60 days). Marking it done or archived stops it coming back.
//! Old inbox notes without a date (e.g. adopted files) are due once they're 3 days old.

use chrono::{Duration, Local, NaiveDate};

use crate::note::{Note, Status};

/// Days until the next review, by number of earlier snoozes.
pub const INTERVALS: [i64; 4] = [3, 7, 21, 60];

/// Inbox notes untouched this long are flagged as stale (archive them or act).
pub const STALE_DAYS: i64 = 30;

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn first_resurface() -> NaiveDate {
    today() + Duration::days(INTERVALS[0])
}

pub fn next_interval(reviews: u8) -> i64 {
    INTERVALS[usize::from(reviews).min(INTERVALS.len() - 1)]
}

/// Push the note's next review out: by `days` if given, else by the schedule.
pub fn snooze(note: &mut Note, days: Option<i64>) {
    let days = days
        .unwrap_or_else(|| next_interval(note.meta.reviews))
        .max(1);
    snooze_until(note, today() + Duration::days(days));
}

/// Bring the note back on `day`, and count the snooze.
pub fn snooze_until(note: &mut Note, day: NaiveDate) {
    note.meta.resurface = Some(day);
    note.meta.reviews = note.meta.reviews.saturating_add(1);
    if note.meta.status == Status::Done || note.meta.status == Status::Archived {
        note.meta.status = Status::Active;
    }
}

/// What a change to a note did, for the day's count ("your cairn today").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stone {
    /// Taken out of the inbox: kept, done or archived.
    Sorted,
    /// A note that was due got snoozed, finished or put away.
    Reviewed,
}

impl Stone {
    pub fn as_str(self) -> &'static str {
        match self {
            Stone::Sorted => "sorted",
            Stone::Reviewed => "reviewed",
        }
    }
}

/// Whether going from `before` to `after` adds a stone to today's cairn.
/// Edits to the text, tags or priority don't; sorting and reviewing do.
pub fn stone(before: &Note, after: &Note, today: NaiveDate) -> Option<Stone> {
    if before.meta.status == Status::Inbox && after.meta.status != Status::Inbox {
        return Some(Stone::Sorted);
    }
    let was_due = before.meta.resurface.is_some_and(|d| d <= today);
    let acted =
        after.meta.resurface != before.meta.resurface || after.meta.status != before.meta.status;
    (was_due && acted).then_some(Stone::Reviewed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note::NewNote;

    #[test]
    fn sorting_and_reviewing_add_stones() {
        let day = today();
        let fresh = Note::create(NewNote::default());

        let mut kept = fresh.clone();
        kept.set_status(Status::Active);
        assert_eq!(stone(&fresh, &kept, day), Some(Stone::Sorted));

        // An edit that sorts nothing adds nothing.
        let mut edited = fresh.clone();
        edited.body = "more words".into();
        assert_eq!(stone(&fresh, &edited, day), None);

        // A due note that gets snoozed was reviewed.
        let mut due = kept.clone();
        due.meta.resurface = Some(day);
        let mut snoozed = due.clone();
        snooze(&mut snoozed, None);
        assert_eq!(stone(&due, &snoozed, day), Some(Stone::Reviewed));

        // Snoozing a note that wasn't due yet isn't a review.
        let mut early = kept.clone();
        snooze(&mut early, None);
        assert_eq!(stone(&kept, &early, day), None);
    }

    #[test]
    fn schedule_grows_then_caps() {
        let mut note = Note::create(NewNote::default());
        assert_eq!(note.meta.resurface, Some(today() + Duration::days(3)));
        for expected in [3, 7, 21, 60, 60] {
            snooze(&mut note, None);
            assert_eq!(
                note.meta.resurface,
                Some(today() + Duration::days(expected))
            );
        }
        note.set_status(Status::Done);
        assert_eq!(note.meta.resurface, None);
    }

    #[test]
    fn imports_do_not_resurface() {
        let note = Note::create(NewNote {
            imported: Some("keep:x.json".into()),
            ..NewNote::default()
        });
        assert_eq!(note.meta.resurface, None);
    }
}
