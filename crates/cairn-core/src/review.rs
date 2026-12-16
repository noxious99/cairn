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
    note.meta.resurface = Some(today() + Duration::days(days));
    note.meta.reviews = note.meta.reviews.saturating_add(1);
    if note.meta.status == Status::Done || note.meta.status == Status::Archived {
        note.meta.status = Status::Active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note::NewNote;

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
