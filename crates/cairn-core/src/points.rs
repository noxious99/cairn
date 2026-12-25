//! Study points: one-line things to look at again later.
//!
//! A point is lighter than a note. It has no title, kind or place in the inbox,
//! only the words, what was highlighted, where it came from and one subject (a
//! topic). It waits on the Study page until it's understood, and comes back after
//! 1, 3, 7, then 21 days each time it isn't. Writing the answer turns it into a note.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::links::normalize_tag;
use crate::note;

/// Days until a point comes back, by how many times it wasn't understood yet.
pub const INTERVALS: [i64; 4] = [1, 3, 7, 21];

/// A new source takes the subject used last, if that was at most this long ago.
pub const RECENT: Duration = Duration::hours(2);

/// Longest text or quote a point keeps; anything bigger belongs in a note.
pub const MAX_TEXT: usize = 10_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointStatus {
    #[default]
    Open,
    /// Understood, or answered in a note.
    Done,
}

impl PointStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            PointStatus::Open => "open",
            PointStatus::Done => "done",
        }
    }

    pub fn from_text(s: &str) -> PointStatus {
        match s {
            "done" => PointStatus::Done,
            _ => PointStatus::Open,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub id: String,
    /// What was typed. May be empty when something was highlighted.
    #[serde(default)]
    pub text: String,
    /// What was highlighted when it was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// The topic it's studied under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The page, document or window it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub status: PointStatus,
    /// Not before this day. `None`: ready now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<NaiveDate>,
    /// How many times it was put off as not understood yet.
    #[serde(default)]
    pub reviews: u8,
    /// The note its answer was written in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
}

/// What it takes to make a point.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NewPoint {
    /// Given by whoever saves it, so sending it twice makes one point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// When it was saved, if that wasn't now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<DateTime<Utc>>,
}

/// A change to a point. Unset fields are left alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PointEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Empty takes the subject away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<PointStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviews: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
}

fn tidy(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| s.trim().chars().take(max).collect::<String>())
        .filter(|s| !s.is_empty())
}

fn tidy_subject(s: Option<String>) -> Option<String> {
    s.map(|s| normalize_tag(&s)).filter(|s| !s.is_empty())
}

impl Point {
    /// A new point, or `None` if there's nothing in it. A `#subject` typed in the
    /// text is taken out of it and wins over the one given.
    pub fn create(new: NewPoint) -> Option<Point> {
        let (text, typed) = split_subject(&new.text);
        let now = note::now();
        let mut point = Point {
            id: new
                .id
                .filter(|id| note::is_id(id))
                .unwrap_or_else(note::new_id),
            text,
            quote: new.quote,
            subject: typed.or(new.subject),
            source: new.source,
            url: new.url,
            status: PointStatus::Open,
            due: None,
            reviews: 0,
            note_id: None,
            created: new.created.unwrap_or(now),
            updated: now,
        };
        point.clean();
        (!point.is_empty()).then_some(point)
    }

    /// Trim everything and cut what's too long. Run on points from other devices too.
    pub fn clean(&mut self) {
        self.text = self.text.trim().chars().take(MAX_TEXT).collect();
        self.quote = tidy(self.quote.take(), MAX_TEXT);
        self.subject = tidy_subject(self.subject.take());
        self.source = tidy(self.source.take(), 500);
        self.url = tidy(self.url.take(), 4096);
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.quote.is_none()
    }

    /// Waiting to be studied today.
    pub fn ready(&self, today: NaiveDate) -> bool {
        self.status == PointStatus::Open && self.due.is_none_or(|d| d <= today)
    }

    /// One line to show for it: the words typed, else the highlight.
    pub fn label(&self) -> String {
        let text = if self.text.is_empty() {
            self.quote.as_deref().unwrap_or("")
        } else {
            &self.text
        };
        note::derive_title(text)
    }

    /// "Not yet": the change that brings it back tomorrow, then after longer gaps.
    pub fn not_yet(&self, today: NaiveDate) -> PointEdit {
        let days = INTERVALS[usize::from(self.reviews).min(INTERVALS.len() - 1)];
        PointEdit {
            status: Some(PointStatus::Open),
            due: Some(today + Duration::days(days)),
            reviews: Some(self.reviews.saturating_add(1)),
            ..PointEdit::default()
        }
    }
}

impl PointEdit {
    pub fn apply(&self, point: &mut Point) {
        if let Some(text) = &self.text {
            point.text = text.clone();
        }
        if let Some(subject) = &self.subject {
            point.subject = Some(subject.clone());
        }
        if let Some(status) = self.status {
            point.status = status;
        }
        if let Some(due) = self.due {
            point.due = Some(due);
        }
        if let Some(reviews) = self.reviews {
            point.reviews = reviews;
        }
        if let Some(id) = &self.note_id {
            point.note_id = Some(id.clone()).filter(|i| !i.is_empty());
        }
        point.clean();
    }

    /// Whether this is studying the point rather than fixing its words or subject.
    pub fn is_study(&self) -> bool {
        self.status.is_some() || self.due.is_some()
    }
}

/// Take a `#subject` out of typed text: `"why? #physics"` is `("why?", "physics")`.
/// With several, the last one is the subject and the rest stay in the text.
pub fn split_subject(text: &str) -> (String, Option<String>) {
    let Some(subject) = crate::links::hashtags(text).pop() else {
        return (text.trim().to_string(), None);
    };
    let mut words: Vec<&str> = text.split(' ').collect();
    let at = words
        .iter()
        .rposition(|w| w.starts_with('#') && normalize_tag(w) == subject);
    match at {
        Some(i) => {
            words.remove(i);
            (words.join(" ").trim().to_string(), Some(subject))
        }
        // Written in some other way (e.g. next to a line break): leave the text be.
        None => (text.trim().to_string(), Some(subject)),
    }
}

/// A window title without what changes from day to day: unread counts, "and 3
/// more pages", and the browser's or reader's own name.
pub fn clean_source(title: &str) -> String {
    const APPS: [&str; 17] = [
        "Google Chrome",
        "Microsoft Edge",
        "Microsoft\u{200b} Edge",
        "Mozilla Firefox",
        "Mozilla Firefox Private Browsing",
        "Brave",
        "Opera",
        "Vivaldi",
        "Chromium",
        "Adobe Acrobat Reader (64-bit)",
        "Adobe Acrobat Reader (32-bit)",
        "Adobe Acrobat Reader",
        "Adobe Acrobat Pro (64-bit)",
        "Foxit PDF Reader",
        "SumatraPDF",
        "Word",
        "PowerPoint",
    ];
    let mut t = title.trim();
    // "(3) Lecture 4", "● main.rs"
    if let Some((count, rest)) = t.strip_prefix('(').and_then(|r| r.split_once(')'))
        && !count.is_empty()
        && count.chars().all(|c| c.is_ascii_digit() || c == '+')
    {
        t = rest.trim_start();
    }
    t = t.trim_start_matches(['●', '*']).trim_start();
    let mut in_browser = false;
    if let Some((rest, app)) = split_last(t)
        && APPS.iter().any(|a| a.eq_ignore_ascii_case(app))
    {
        in_browser = app.ends_with("Edge");
        t = rest;
    }
    if in_browser {
        // Edge adds the profile ("Personal") and "and 5 more pages".
        if let Some((rest, profile)) = split_last(t)
            && (profile == "Personal" || profile == "Work" || profile.starts_with("Profile "))
        {
            t = rest;
        }
        if let Some(at) = t.rfind(" and ")
            && let Some(n) = t[at + 5..]
                .strip_suffix(" more pages")
                .or_else(|| t[at + 5..].strip_suffix(" more page"))
            && n.chars().all(|c| c.is_ascii_digit())
        {
            t = &t[..at];
        }
    }
    let t = t.trim();
    if t.is_empty() { title.trim() } else { t }.to_string()
}

/// Split at the last " - " or " — ".
fn split_last(t: &str) -> Option<(&str, &str)> {
    [" - ", " — "]
        .iter()
        .filter_map(|sep| t.rfind(sep).map(|i| (i, sep.len())))
        .max()
        .map(|(i, len)| (t[..i].trim_end(), t[i + len..].trim()))
}

/// Points from the same place share this. The title decides, so two videos on one
/// site are two places; a page without a title goes by its address.
pub fn source_key(source: Option<&str>, url: Option<&str>) -> Option<String> {
    let title = source.map(clean_source).filter(|t| !t.is_empty());
    title
        .or_else(|| url.map(|u| u.split(['#', '?']).next().unwrap_or(u).to_string()))
        .map(|k| k.to_lowercase())
}

/// The subject a new point most likely has: the one this source had last time,
/// else the one used last if that was within [`RECENT`].
pub fn guess_subject<'a>(
    points: impl Iterator<Item = &'a Point>,
    source: Option<&str>,
    url: Option<&str>,
    now: DateTime<Utc>,
) -> Option<String> {
    let key = source_key(source, url);
    let mut same: Option<&Point> = None;
    let mut last: Option<&Point> = None;
    for p in points {
        let newer =
            |than: Option<&Point>| than.is_none_or(|t| (p.created, &p.id) > (t.created, &t.id));
        if key.is_some() && source_key(p.source.as_deref(), p.url.as_deref()) == key && newer(same)
        {
            same = Some(p);
        }
        if newer(last) {
            last = Some(p);
        }
    }
    same.and_then(|p| p.subject.clone()).or_else(|| {
        last.filter(|p| now - p.created <= RECENT)
            .and_then(|p| p.subject.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(text: &str, subject: Option<&str>, source: &str, minutes_ago: i64) -> Point {
        let mut p = Point::create(NewPoint {
            text: text.into(),
            subject: subject.map(Into::into),
            source: Some(source.into()),
            ..NewPoint::default()
        })
        .unwrap();
        p.created = note::now() - Duration::minutes(minutes_ago);
        p
    }

    #[test]
    fn a_typed_subject_is_taken_out_of_the_text() {
        assert_eq!(
            split_subject("why is entropy never negative? #Physics"),
            (
                "why is entropy never negative?".into(),
                Some("physics".into())
            )
        );
        assert_eq!(
            split_subject("#rust what is Pin for"),
            ("what is Pin for".into(), Some("rust".into()))
        );
        assert_eq!(
            split_subject("is C# like Java, see #1"),
            ("is C# like Java, see #1".into(), None)
        );
        assert!(
            Point::create(NewPoint {
                text: " #rust ".into(),
                ..NewPoint::default()
            })
            .is_none()
        );
    }

    #[test]
    fn a_highlight_alone_is_enough() {
        let p = Point::create(NewPoint {
            quote: Some("  A monad is a monoid in the category of endofunctors ".into()),
            ..NewPoint::default()
        })
        .unwrap();
        assert_eq!(
            p.label(),
            "A monad is a monoid in the category of endofunctors"
        );
    }

    #[test]
    fn window_titles_lose_what_changes() {
        for (title, want) in [
            (
                "thermodynamics.pdf - Adobe Acrobat Reader (64-bit)",
                "thermodynamics.pdf",
            ),
            (
                "(3) Lecture 4 - Entropy - YouTube - Google Chrome",
                "Lecture 4 - Entropy - YouTube",
            ),
            (
                "The Rust Book and 5 more pages - Personal - Microsoft\u{200b} Edge",
                "The Rust Book",
            ),
            ("Salt and pepper — Mozilla Firefox", "Salt and pepper"),
            (
                "● main.rs - parser - Visual Studio Code",
                "main.rs - parser - Visual Studio Code",
            ),
            ("Google Chrome", "Google Chrome"),
            ("", ""),
        ] {
            assert_eq!(clean_source(title), want);
        }
    }

    #[test]
    fn subjects_are_guessed_from_the_source_then_from_the_last_one() {
        let now = note::now();
        let guess =
            |points: &[Point], source: &str| guess_subject(points.iter(), Some(source), None, now);
        let mut points = vec![
            point("a", Some("physics"), "thermo.pdf - SumatraPDF", 5000),
            point("b", Some("rust"), "The Rust Book - Google Chrome", 30),
        ];
        // Seen before, even days ago and in another app
        assert_eq!(
            guess(&points, "thermo.pdf - Google Chrome").as_deref(),
            Some("physics")
        );
        // New: what was being studied half an hour ago
        assert_eq!(
            guess(&points, "Some video - Google Chrome").as_deref(),
            Some("rust")
        );
        // Refiling the source changes what comes next
        points.push(point("c", Some("chemistry"), "thermo.pdf - SumatraPDF", 10));
        assert_eq!(
            guess(&points, "thermo.pdf - SumatraPDF").as_deref(),
            Some("chemistry")
        );
        // Nothing recent, nothing known
        let old = [point("d", Some("rust"), "x", 500)];
        assert_eq!(guess(&old, "y"), None);
    }

    #[test]
    fn not_yet_comes_back_after_longer_gaps() {
        let today = crate::review::today();
        let mut p = point("a", None, "x", 0);
        assert!(p.ready(today));
        for days in [1, 3, 7, 21, 21] {
            p.not_yet(today).apply(&mut p);
            assert_eq!(p.due, Some(today + Duration::days(days)));
            assert!(!p.ready(today));
        }
        assert!(p.ready(today + Duration::days(21)));
        PointEdit {
            status: Some(PointStatus::Done),
            ..PointEdit::default()
        }
        .apply(&mut p);
        assert!(!p.ready(today + Duration::days(99)));
    }
}
