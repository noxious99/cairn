//! A device's own copy of someone's notes and points, held in memory.
//!
//! It keeps three things apart: what the server last said (`base`), the changes
//! made here that it hasn't confirmed (`pending`), and what to show, which is the
//! first with the second applied on top. Lists, search, topics, the graph and
//! review are all answered from here, so nothing waits for the network.
//!
//! The library never touches storage. Whatever should change comes out as
//! [`Writes`]; the caller stores them and then hands them to [`Library::absorb`],
//! in every open window.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::changes::{BodyEdit, Change, Edit, Op};
use crate::context::domain_of;
use crate::error::{Error, Result};
use crate::graph::{self, Graph, GraphInput};
use crate::model::{
    HIGHLIGHT_END, HIGHLIGHT_START, Hit, Link, NoteDto, NoteInput, NoteRef, Order, Stats, TagCount,
    TopicGroup, Topics, UngroupedTopic,
};
use crate::note::{self, NewNote, Note, NotePatch, Status, short_id};
use crate::points::{self, NewPoint, Point, PointEdit, PointStatus};
use crate::query::{Query, SourceFilter, Term, group_slug};
use crate::rank::{self, Signals};
use crate::review;
use crate::sync::{
    ChangeResult, Delta, GroupTags, Outcome, StoredNote, StoredPoint, apply_to_note, apply_to_point,
};

/// What to store, and then show. Every way the library changes goes through this.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Writes {
    /// New changes to send, or new contents for ones with the same id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
    /// Changes the server has dealt with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub done: Vec<String>,
    /// Changes the server won't take.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<ChangeResult>,
    /// Notes whose text was changed here and somewhere else, with our text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clashes: Vec<Clash>,
    /// Notes whose clash is over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<Delta>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clash {
    pub id: String,
    /// The text written here.
    pub mine: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Mine,
    Theirs,
    Both,
}

/// Everything stored on the device, as loaded at startup.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stored {
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub notes: Vec<StoredNote>,
    #[serde(default)]
    pub points: Vec<StoredPoint>,
    #[serde(default)]
    pub groups: Vec<GroupTags>,
    /// Oldest first.
    #[serde(default)]
    pub changes: Vec<Change>,
    #[serde(default)]
    pub clashes: Vec<Clash>,
}

/// A note as shown, with what's particular to this device.
#[derive(Debug, Clone, Serialize)]
pub struct LocalNote {
    #[serde(flatten)]
    pub dto: NoteDto,
    /// Has changes the server hasn't confirmed.
    pub pending: bool,
    /// The text on the server, when it was changed in the same place as ours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theirs: Option<String>,
}

/// A point as shown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointView {
    #[serde(flatten)]
    pub point: Point,
    pub label: String,
    /// Where it came from, without the browser's name and unread counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Points with the same key came from the same place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// To study today.
    pub ready: bool,
}

impl PointView {
    pub fn new(point: Point, today: NaiveDate) -> PointView {
        PointView {
            label: point.label(),
            place: point
                .source
                .as_deref()
                .map(points::clean_source)
                .or_else(|| point.url.as_deref().and_then(domain_of)),
            key: points::source_key(point.source.as_deref(), point.url.as_deref()),
            ready: point.ready(today),
            point,
        }
    }
}

/// A note with what search needs worked out once.
struct Shown {
    stored: StoredNote,
    pending: bool,
    theirs: Option<String>,
    all_tags: Vec<String>,
    /// Lowercased [[link]] targets.
    links: Vec<String>,
    title_lc: String,
    /// Title, topics and text, lowercased: a quick first check before looking closer.
    haystack: String,
}

impl Shown {
    fn new(stored: StoredNote, pending: bool, theirs: Option<String>) -> Shown {
        let all_tags = stored.note.all_tags();
        let title_lc = stored.note.meta.title.to_lowercase();
        Shown {
            links: stored
                .note
                .links()
                .iter()
                .map(|l| l.to_lowercase())
                .collect(),
            haystack: format!(
                "{title_lc}\n{}\n{}",
                all_tags.join(" "),
                stored.note.body.to_lowercase()
            ),
            all_tags,
            title_lc,
            stored,
            pending,
            theirs,
        }
    }

    fn live(&self) -> bool {
        self.stored.deleted_at.is_none()
    }

    fn status(&self) -> Status {
        self.stored.note.meta.status
    }

    /// Not in the trash or the archive: what counts and the graph look at.
    fn current(&self) -> bool {
        self.live() && self.status() != Status::Archived
    }

    fn due(&self, today: NaiveDate) -> bool {
        let m = &self.stored.note.meta;
        matches!(m.status, Status::Inbox | Status::Active)
            && match m.resurface {
                Some(d) => d <= today,
                None => {
                    m.status == Status::Inbox
                        && local_day(m.created) < today - Duration::days(review::INTERVALS[0] - 1)
                }
            }
    }
}

fn local_day(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&Local).date_naive()
}

#[derive(Default)]
pub struct Library {
    seq: i64,
    base: HashMap<String, StoredNote>,
    base_points: HashMap<String, StoredPoint>,
    groups: Vec<GroupTags>,
    pending: Vec<Change>,
    /// Ids of changes already dealt with, in case another window's news of one
    /// arrives after the news that it's done.
    finished: HashSet<String>,
    clashes: HashMap<String, String>,
    notes: HashMap<String, Shown>,
    points: HashMap<String, Point>,
}

impl Library {
    pub fn load(stored: Stored) -> Library {
        let mut lib = Library {
            seq: stored.seq,
            base: stored
                .notes
                .into_iter()
                .map(|n| (n.note.meta.id.clone(), n))
                .collect(),
            base_points: stored
                .points
                .into_iter()
                .map(|p| (p.point.id.clone(), p))
                .collect(),
            groups: stored.groups,
            pending: stored.changes,
            clashes: stored.clashes.into_iter().map(|c| (c.id, c.mine)).collect(),
            ..Library::default()
        };
        lib.rebuild_all();
        lib
    }

    /// The number of the last change received. 0 before the first sync.
    pub fn seq(&self) -> i64 {
        self.seq
    }

    // ------------------------------------------------------ keeping it current

    fn rebuild_all(&mut self) {
        self.notes.clear();
        self.points.clear();
        let mut notes: HashSet<String> = self.base.keys().cloned().collect();
        let mut points: HashSet<String> = self.base_points.keys().cloned().collect();
        for c in &self.pending {
            notes.extend(c.note_id().map(Into::into));
            points.extend(c.point_id().map(Into::into));
        }
        for id in notes {
            self.rebuild_note(&id);
        }
        for id in points {
            self.rebuild_point(&id);
        }
    }

    /// Work out a note again: the server's copy with our changes on top.
    fn rebuild_note(&mut self, id: &str) {
        let mut slot = self.base.get(id).cloned();
        let mut pending = false;
        for c in self.pending.iter().filter(|c| c.note_id() == Some(id)) {
            pending = true;
            let outcome = apply_to_note(&c.op, &mut slot, c.at);
            // Changed elsewhere too, and that got here before the server's answer to
            // our edit. The answer decides what happens; until then, what was written
            // here must stay in sight, or it would be lost when the answer comes.
            let Op::NoteEdit { edit, .. } = &c.op else {
                continue;
            };
            let Some(ours) = &edit.body else { continue };
            match outcome {
                Outcome::Clash => {
                    if let Some(stored) = &mut slot {
                        stored.note.body = ours.text.clone();
                    }
                }
                Outcome::Gone => {
                    let mut stored = match self.notes.get(id) {
                        Some(shown) => shown.stored.clone(),
                        None => {
                            let mut blank = stored_blank(id);
                            blank.note.meta.updated = c.at;
                            blank
                        }
                    };
                    stored.note.body = ours.text.clone();
                    slot = Some(stored);
                }
                Outcome::Done | Outcome::Refused => {}
            }
        }
        let Some(mut stored) = slot else {
            self.notes.remove(id);
            return;
        };
        let mut theirs = None;
        if let Some(mine) = self.clashes.get(id)
            && *mine != stored.note.body
        {
            theirs = Some(std::mem::replace(&mut stored.note.body, mine.clone()));
        }
        self.notes
            .insert(id.to_string(), Shown::new(stored, pending, theirs));
    }

    fn rebuild_point(&mut self, id: &str) {
        let mut slot = self.base_points.get(id).map(|p| p.point.clone());
        for c in self.pending.iter().filter(|c| c.point_id() == Some(id)) {
            apply_to_point(&c.op, &mut slot, c.at);
        }
        match slot {
            Some(p) => self.points.insert(id.to_string(), p),
            None => self.points.remove(id),
        };
    }

    /// Take in writes that have been stored, from this window or another.
    pub fn absorb(&mut self, w: Writes) {
        let mut notes: HashSet<String> = HashSet::new();
        let mut points: HashSet<String> = HashSet::new();
        for id in w.done {
            if let Some(at) = self.pending.iter().position(|c| c.id == id) {
                let c = self.pending.remove(at);
                notes.extend(c.note_id().map(Into::into));
                points.extend(c.point_id().map(Into::into));
            }
            self.finished.insert(id);
        }
        for c in w.changes {
            if self.finished.contains(&c.id) {
                continue;
            }
            notes.extend(c.note_id().map(Into::into));
            points.extend(c.point_id().map(Into::into));
            match self.pending.iter_mut().find(|p| p.id == c.id) {
                Some(p) => *p = c,
                None => self.pending.push(c),
            }
        }
        for c in w.clashes {
            notes.insert(c.id.clone());
            self.clashes.insert(c.id, c.mine);
        }
        for id in w.settled {
            self.clashes.remove(&id);
            notes.insert(id);
        }
        let mut all = false;
        if let Some(d) = w.delta {
            all = d.full;
            if d.full {
                self.base.clear();
                self.base_points.clear();
            }
            for id in d.gone {
                self.base.remove(&id);
                self.base_points.remove(&id);
                notes.insert(id.clone());
                points.insert(id);
            }
            for n in d.notes {
                let id = n.note.meta.id.clone();
                if self.base.get(&id).is_none_or(|old| old.seq <= n.seq) {
                    self.base.insert(id.clone(), n);
                    notes.insert(id);
                }
            }
            for p in d.points {
                let id = p.point.id.clone();
                if self.base_points.get(&id).is_none_or(|old| old.seq <= p.seq) {
                    self.base_points.insert(id.clone(), p);
                    points.insert(id);
                }
            }
            self.groups = d.groups;
            self.seq = d.seq;
        }
        if all {
            self.rebuild_all();
        } else {
            for id in notes {
                self.rebuild_note(&id);
            }
            for id in points {
                self.rebuild_point(&id);
            }
        }
    }

    /// What to store after hearing from the server: a delta, and how the changes
    /// that were sent went.
    pub fn received(&self, results: &[ChangeResult], delta: Option<Delta>) -> Writes {
        let mut w = Writes {
            // An answer overtaken by a newer one has nothing new in it.
            delta: delta.filter(|d| d.full || d.seq >= self.seq),
            ..Writes::default()
        };
        let answered: HashSet<&str> = results.iter().map(|r| r.id.as_str()).collect();
        let mut handled: HashSet<&str> = HashSet::new();
        for r in results {
            let change = self.pending.iter().find(|c| c.id == r.id);
            let note_id = change.and_then(Change::note_id);
            match r.outcome {
                Outcome::Done => w.done.push(r.id.clone()),
                Outcome::Refused => w.failed.push(r.clone()),
                Outcome::Clash => {
                    w.done.push(r.id.clone());
                    let Some(id) = note_id else { continue };
                    if !handled.insert(id) {
                        continue;
                    }
                    let Some(shown) = self.notes.get(id) else {
                        continue;
                    };
                    w.clashes.push(Clash {
                        id: id.to_string(),
                        mine: shown.stored.note.body.clone(),
                    });
                    // Our latest text is in the clash now; edits still waiting to be
                    // sent keep only their other parts.
                    for c in self
                        .pending
                        .iter()
                        .filter(|c| c.note_id() == Some(id) && !answered.contains(c.id.as_str()))
                    {
                        let mut c = c.clone();
                        if let Op::NoteEdit { edit, .. } = &mut c.op
                            && edit.body.take().is_some()
                        {
                            if edit.is_empty() {
                                w.done.push(c.id);
                            } else {
                                w.changes.push(c);
                            }
                        }
                    }
                }
                Outcome::Gone => {
                    w.done.push(r.id.clone());
                    let Some(id) = note_id else { continue };
                    if !handled.insert(id) {
                        continue;
                    }
                    // Deleted for good elsewhere while it was being written here:
                    // what's here becomes a new note.
                    if let Some(shown) = self.notes.get(id) {
                        let mut note = shown.stored.note.clone();
                        note.meta.id = note::new_id();
                        w.changes.push(Change::new(Op::NoteAdd { note }));
                    }
                    w.done.extend(
                        self.pending
                            .iter()
                            .filter(|c| {
                                c.note_id() == Some(id) && !answered.contains(c.id.as_str())
                            })
                            .map(|c| c.id.clone()),
                    );
                }
            }
        }
        w
    }

    // ---------------------------------------------------------- making changes

    fn change(op: Op) -> Writes {
        Writes {
            changes: vec![Change::new(op)],
            ..Writes::default()
        }
    }

    fn shown(&self, id: &str) -> Result<&Shown> {
        self.notes
            .get(id)
            .ok_or_else(|| Error::Invalid("that note isn't here any more".into()))
    }

    pub fn add_note(&self, input: NoteInput) -> Result<Writes> {
        if input.is_empty() {
            return Err(Error::Invalid("the note is empty".into()));
        }
        Ok(Self::change(Op::NoteAdd {
            note: input.into_note(),
        }))
    }

    /// Change a note. `base` is the text the new text was written over.
    pub fn edit_note(&self, id: &str, patch: NotePatch, base: Option<String>) -> Result<Writes> {
        let shown = self.shown(id)?;
        let mut edit = Edit::from_patch(&shown.stored.note, patch, base);
        let mut w = Writes::default();
        // While a clash waits to be settled, our text goes on being kept here.
        if self.clashes.contains_key(id)
            && let Some(body) = edit.body.take()
        {
            w.clashes.push(Clash {
                id: id.to_string(),
                mine: body.text,
            });
        }
        if !edit.is_empty() {
            w.changes.push(Change::new(Op::NoteEdit {
                note_id: id.to_string(),
                edit,
            }));
        }
        Ok(w)
    }

    /// End a clash: keep the text written here, the server's, or both.
    pub fn settle(&self, id: &str, keep: Keep) -> Result<Writes> {
        let shown = self.shown(id)?;
        let mut w = Writes {
            settled: vec![id.to_string()],
            ..Writes::default()
        };
        let Some(theirs) = &shown.theirs else {
            return Ok(w);
        };
        let mine = &shown.stored.note.body;
        let text = match keep {
            Keep::Theirs => return Ok(w),
            Keep::Mine => mine.clone(),
            Keep::Both => format!("{theirs}\n\n---\n\n{mine}"),
        };
        w.changes.push(Change::new(Op::NoteEdit {
            note_id: id.to_string(),
            edit: Edit {
                body: Some(BodyEdit {
                    base: theirs.clone(),
                    text,
                }),
                ..Edit::default()
            },
        }));
        Ok(w)
    }

    /// Bring a note back in `days`, or by the schedule (3, 7, 21, 60 days).
    pub fn snooze(&self, id: &str, days: Option<i64>) -> Result<Writes> {
        let reviews = self.shown(id)?.stored.note.meta.reviews;
        let days = days
            .unwrap_or_else(|| review::next_interval(reviews))
            .max(1);
        Ok(Self::change(Op::NoteSnooze {
            note_id: id.to_string(),
            until: review::today() + Duration::days(days),
        }))
    }

    pub fn opened(&self, id: &str) -> Writes {
        Self::change(Op::NoteOpened { note_id: id.into() })
    }

    pub fn trash(&self, id: &str) -> Writes {
        Self::change(Op::NoteTrash { note_id: id.into() })
    }

    pub fn restore(&self, id: &str) -> Writes {
        Self::change(Op::NoteRestore { note_id: id.into() })
    }

    pub fn purge(&self, id: &str) -> Writes {
        Self::change(Op::NotePurge { note_id: id.into() })
    }

    pub fn empty_trash(&self) -> Writes {
        Writes {
            changes: self
                .notes
                .iter()
                .filter(|(_, n)| !n.live())
                .map(|(id, _)| {
                    Change::new(Op::NotePurge {
                        note_id: id.clone(),
                    })
                })
                .collect(),
            ..Writes::default()
        }
    }

    pub fn add_point(&self, new: NewPoint) -> Result<Writes> {
        let point = Point::create(new)
            .ok_or_else(|| Error::Invalid("write something, or highlight it first".into()))?;
        Ok(Self::change(Op::PointAdd { point }))
    }

    /// Put a removed point back as it was.
    pub fn put_back(&self, point: Point) -> Writes {
        Self::change(Op::PointAdd { point })
    }

    pub fn edit_point(&self, id: &str, edit: PointEdit) -> Writes {
        Self::change(Op::PointEdit {
            point_id: id.into(),
            edit,
        })
    }

    pub fn remove_point(&self, id: &str) -> Writes {
        Self::change(Op::PointRemove {
            point_id: id.into(),
        })
    }

    fn point(&self, id: &str) -> Result<&Point> {
        self.points
            .get(id)
            .ok_or_else(|| Error::Invalid("that point isn't here any more".into()))
    }

    /// "Not yet": back tomorrow, then after 3, 7 and 21 days.
    pub fn not_yet(&self, id: &str) -> Result<Writes> {
        let edit = self.point(id)?.not_yet(review::today());
        Ok(self.edit_point(id, edit))
    }

    /// Write the answer: a note titled with the point, under its subject. The
    /// point is finished and remembers the note.
    pub fn answer(&self, id: &str, answer: &str) -> Result<Writes> {
        let p = self.point(id)?;
        let mut body = answer.trim().to_string();
        if let Some(q) = &p.quote {
            let quoted: Vec<String> = q.lines().map(|l| format!("> {l}")).collect();
            body = format!("{}\n\n{body}", quoted.join("\n"));
        }
        // A long point is cut short in the title; say all of it in the text.
        if p.text.lines().count() > 1 || p.text.chars().count() > 80 {
            body = format!("{}\n\n{body}", p.text);
        }
        let mut input = NoteInput {
            body,
            title: Some(p.label()),
            kind: Some(note::Kind::Note),
            status: Some(Status::Active),
            tags: p.subject.iter().cloned().collect(),
            url: p.url.clone(),
            source_title: p.source.as_deref().map(points::clean_source),
            ..NoteInput::default()
        };
        if input.url.is_none() {
            input.source = Some(note::SourceType::Manual);
        }
        let note = input.into_note();
        let done = PointEdit {
            status: Some(PointStatus::Done),
            note_id: Some(note.meta.id.clone()),
            ..PointEdit::default()
        };
        let mut w = Self::change(Op::NoteAdd { note });
        w.changes.extend(self.edit_point(id, done).changes);
        Ok(w)
    }

    /// Put a point under another subject, or none (`""`). With `everywhere`, so are
    /// the other open points from the same place that had the same subject.
    pub fn refile(&self, id: &str, subject: &str, everywhere: bool) -> Result<Writes> {
        let p = self.point(id)?;
        let mut w = Writes::default();
        let ids = if everywhere {
            self.companions(p)
        } else {
            Vec::new()
        };
        for id in ids.iter().map(String::as_str).chain([id]) {
            let edit = PointEdit {
                subject: Some(subject.to_string()),
                ..PointEdit::default()
            };
            w.changes.extend(self.edit_point(id, edit).changes);
        }
        Ok(w)
    }

    /// Other open points from the same place, under the same subject.
    fn companions(&self, p: &Point) -> Vec<String> {
        let key = |p: &Point| points::source_key(p.source.as_deref(), p.url.as_deref());
        let Some(k) = key(p) else { return Vec::new() };
        let mut ids: Vec<String> = self
            .points
            .values()
            .filter(|o| {
                o.id != p.id
                    && o.status == PointStatus::Open
                    && o.subject == p.subject
                    && key(o).as_ref() == Some(&k)
            })
            .map(|o| o.id.clone())
            .collect();
        ids.sort();
        ids
    }

    // --------------------------------------------------------------- answering

    /// How many live notes link to each title.
    fn backlinks(&self) -> HashMap<&str, u32> {
        let mut out: HashMap<&str, u32> = HashMap::new();
        for n in self.notes.values().filter(|n| n.live()) {
            for l in n.links.iter().filter(|l| **l != n.title_lc) {
                *out.entry(l.as_str()).or_default() += 1;
            }
        }
        out
    }

    fn hit(
        &self,
        n: &Shown,
        backlinks: &HashMap<&str, u32>,
        relevance: f64,
        now: DateTime<Utc>,
    ) -> Hit {
        let m = &n.stored.note.meta;
        let backlinks = backlinks.get(n.title_lc.as_str()).copied().unwrap_or(0);
        Hit {
            id: m.id.clone(),
            short_id: short_id(&m.id),
            title: m.title.clone(),
            kind: m.kind,
            status: m.status,
            priority: m.priority,
            tags: n.all_tags.clone(),
            created: m.created,
            updated: m.updated,
            source_type: m.source.kind,
            source_url: m.source.url.clone(),
            source_domain: m.source.url.as_deref().and_then(domain_of),
            source_repo: m.source.repo.clone(),
            resurface: m.resurface,
            opens: n.stored.opens,
            backlinks,
            score: rank::score(&Signals {
                relevance,
                priority: m.priority,
                age_days: (now - m.updated).num_seconds() as f64 / 86_400.0,
                opens: n.stored.opens,
                backlinks,
            }),
            snippet: None,
            deleted_at: n.stored.deleted_at,
        }
    }

    /// Topics in the group written as `slug`.
    fn group_tags(&self, slug: &str) -> HashSet<&str> {
        self.groups
            .iter()
            .filter(|g| group_slug(&g.name) == slug)
            .flat_map(|g| g.tags.iter().map(String::as_str))
            .collect()
    }

    pub fn search(&self, q: &Query, order: Order, limit: usize) -> Vec<Hit> {
        let now = Utc::now();
        let words = Words::new(q);
        let group = q.group.as_deref().map(|g| self.group_tags(g));
        let backlinks = self.backlinks();
        let mut hits: Vec<Hit> = self
            .notes
            .values()
            .filter(|n| n.live() && passes(n, q, group.as_ref()))
            .filter_map(|n| {
                let relevance = match &words {
                    Some(w) => w.relevance(n)?,
                    None => 1.0,
                };
                Some(self.hit(n, &backlinks, relevance, now))
            })
            .collect();
        match order {
            Order::Recent => hits.sort_by(|a, b| (b.created, &b.id).cmp(&(a.created, &a.id))),
            Order::Score => {
                hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| b.id.cmp(&a.id)))
            }
        }
        hits.truncate(limit);
        if let Some(w) = &words {
            for h in &mut hits {
                h.snippet = self
                    .notes
                    .get(&h.id)
                    .map(|n| w.excerpt(&n.stored.note.body));
            }
        }
        hits
    }

    /// Notes due for review today, most important first.
    pub fn due(&self, limit: usize) -> Vec<Hit> {
        let q = Query {
            due: Some(review::today()),
            ..Query::default()
        };
        self.search(&q, Order::Score, limit)
    }

    /// Notes in the trash, most recently deleted first.
    pub fn trashed(&self) -> Vec<Hit> {
        let (now, none) = (Utc::now(), HashMap::new());
        let mut hits: Vec<Hit> = self
            .notes
            .values()
            .filter(|n| !n.live())
            .map(|n| self.hit(n, &none, 1.0, now))
            .collect();
        hits.sort_by(|a, b| (b.deleted_at, &b.id).cmp(&(a.deleted_at, &a.id)));
        hits
    }

    pub fn stats(&self) -> Stats {
        let today = review::today();
        let mut s = Stats::default();
        for n in self.notes.values() {
            if !n.live() {
                s.trash += 1;
                continue;
            }
            s.notes += 1;
            s.inbox += u64::from(n.status() == Status::Inbox);
            s.due += u64::from(n.due(today));
        }
        s.study = self.points.values().filter(|p| p.ready(today)).count() as u64;
        s
    }

    /// The note, unless it's in the trash or gone.
    pub fn get(&self, id: &str) -> Option<LocalNote> {
        let n = self.notes.get(id).filter(|n| n.live())?;
        let mut linked: Vec<&Shown> = self
            .notes
            .values()
            .filter(|o| o.live() && o.stored.note.meta.id != id && o.links.contains(&n.title_lc))
            .collect();
        linked.sort_by_key(|o| std::cmp::Reverse(o.stored.note.meta.created));
        let links = n
            .stored
            .note
            .links()
            .into_iter()
            .map(|target| {
                let title = target.to_lowercase();
                let id = self
                    .notes
                    .values()
                    .filter(|o| o.live() && o.title_lc == title)
                    .min_by_key(|o| (o.stored.note.meta.created, &o.stored.note.meta.id))
                    .map(|o| o.stored.note.meta.id.clone());
                Link { target, id }
            })
            .collect();
        Some(LocalNote {
            dto: NoteDto {
                id: id.to_string(),
                short_id: short_id(id),
                version: n.stored.version,
                meta: n.stored.note.meta.clone(),
                body: n.stored.note.body.clone(),
                backlinks: linked
                    .into_iter()
                    .map(|o| NoteRef {
                        id: o.stored.note.meta.id.clone(),
                        title: o.stored.note.meta.title.clone(),
                    })
                    .collect(),
                links,
            },
            pending: n.pending,
            theirs: n.theirs.clone(),
        })
    }

    /// Notes waiting for a choice between two texts.
    pub fn clashing(&self) -> Vec<NoteRef> {
        let mut out: Vec<NoteRef> = self
            .notes
            .values()
            .filter(|n| n.live() && n.theirs.is_some())
            .map(|n| NoteRef {
                id: n.stored.note.meta.id.clone(),
                title: n.stored.note.meta.title.clone(),
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Topics and #hashtags, most used first.
    pub fn tags(&self) -> Vec<TagCount> {
        let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
        for n in self.notes.values().filter(|n| n.current()) {
            for t in &n.all_tags {
                *counts.entry(t).or_default() += 1;
            }
        }
        for s in self.points.values().filter_map(|p| p.subject.as_deref()) {
            counts.entry(s).or_default();
        }
        by_count(counts)
    }

    /// Topics in their groups, ungrouped topics with a suggested group, and
    /// hashtags that aren't topics. A subject only points use is a topic too.
    pub fn topics(&self) -> Topics {
        let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
        let mut hashtags: BTreeMap<&str, u32> = BTreeMap::new();
        let mut used: HashSet<&str> = HashSet::new();
        for n in self.notes.values().filter(|n| n.live()) {
            used.extend(n.stored.note.meta.tags.iter().map(String::as_str));
        }
        for s in self.points.values().filter_map(|p| p.subject.as_deref()) {
            counts.entry(s).or_default();
            used.insert(s);
        }
        let group_of: HashMap<&str, &str> = self
            .groups
            .iter()
            .flat_map(|g| g.tags.iter().map(|t| (t.as_str(), g.name.as_str())))
            .collect();
        let mut in_group: HashMap<&str, u32> = HashMap::new();
        // For each ungrouped topic, how often its companions are in each group.
        let mut near: HashMap<&str, BTreeMap<&str, u32>> = HashMap::new();
        for n in self.notes.values().filter(|n| n.current()) {
            let tags = &n.stored.note.meta.tags;
            let groups: Vec<&str> = tags
                .iter()
                .filter_map(|t| group_of.get(t.as_str()).copied())
                .collect();
            for t in tags {
                *counts.entry(t).or_default() += 1;
                if !group_of.contains_key(t.as_str()) {
                    for g in &groups {
                        *near.entry(t).or_default().entry(g).or_default() += 1;
                    }
                }
            }
            for g in groups.iter().collect::<HashSet<_>>() {
                *in_group.entry(g).or_default() += 1;
            }
            for t in n.all_tags.iter().filter(|t| !used.contains(t.as_str())) {
                *hashtags.entry(t).or_default() += 1;
            }
        }
        let mut topics = Topics {
            groups: self
                .groups
                .iter()
                .map(|g| TopicGroup {
                    name: g.name.clone(),
                    count: in_group.get(g.name.as_str()).copied().unwrap_or(0),
                    tags: Vec::new(),
                })
                .collect(),
            ..Topics::default()
        };
        for t in by_count(counts) {
            let group = group_of
                .get(t.tag.as_str())
                .and_then(|name| topics.groups.iter_mut().find(|g| g.name == *name));
            match group {
                Some(g) => g.tags.push(t),
                None => topics.ungrouped.push(UngroupedTopic {
                    // The most frequent; the first by name if there are several.
                    suggest: near
                        .get(t.tag.as_str())
                        .and_then(|g| g.iter().rev().max_by_key(|(_, n)| **n))
                        .map(|(name, _)| name.to_string()),
                    tag: t.tag,
                    count: t.count,
                }),
            }
        }
        topics.hashtags = by_count(hashtags);
        topics.hashtags.truncate(50);
        topics
    }

    pub fn graph(&self) -> Graph {
        let mut notes: Vec<&Shown> = self.notes.values().filter(|n| n.current()).collect();
        notes.sort_by_key(|n| (n.stored.note.meta.created, &n.stored.note.meta.id));
        graph::build(
            notes
                .into_iter()
                .map(|n| {
                    let m = &n.stored.note.meta;
                    GraphInput {
                        id: m.id.clone(),
                        title: m.title.clone(),
                        kind: m.kind,
                        status: m.status,
                        priority: m.priority,
                        domain: m.source.url.as_deref().and_then(domain_of),
                        repo: m.source.repo.clone(),
                        tags: n.all_tags.clone(),
                        links: n.links.clone(),
                    }
                })
                .collect(),
        )
    }

    // ------------------------------------------------------------------ points

    /// Every point, newest first.
    pub fn points(&self) -> Vec<PointView> {
        let today = review::today();
        let mut out: Vec<PointView> = self
            .points
            .values()
            .map(|p| PointView::new(p.clone(), today))
            .collect();
        out.sort_by(|a, b| (b.point.created, &b.point.id).cmp(&(a.point.created, &a.point.id)));
        out
    }

    /// Points matching a search. Filters that only make sense for notes match none.
    pub fn find_points(&self, q: &Query, limit: usize) -> Vec<PointView> {
        if q.kind.is_some()
            || q.status.is_some()
            || q.min_priority.is_some()
            || q.repo.is_some()
            || q.due.is_some()
        {
            return Vec::new();
        }
        let words = Words::new(q);
        if words.is_none() && q.tags.is_empty() && q.group.is_none() {
            return Vec::new();
        }
        let group = q.group.as_deref().map(|g| self.group_tags(g));
        self.points()
            .into_iter()
            .filter(|v| {
                let p = &v.point;
                let subject = p.subject.as_deref();
                let day = local_day(p.created);
                let site = p.url.as_deref().and_then(domain_of).unwrap_or_default();
                q.tags.iter().all(|t| subject == Some(t))
                    && group
                        .as_ref()
                        .is_none_or(|g| subject.is_some_and(|s| g.contains(s)))
                    && q.before.is_none_or(|d| day < d)
                    && q.after.is_none_or(|d| day >= d)
                    && match &q.from {
                        Some(SourceFilter::Domain(d)) => site.contains(d.as_str()),
                        Some(SourceFilter::Type(_)) => false,
                        None => true,
                    }
                    && words.as_ref().is_none_or(|w| {
                        w.all_in(&format!(
                            "{} {} {} {}",
                            p.text,
                            p.quote.as_deref().unwrap_or(""),
                            subject.unwrap_or(""),
                            v.place.as_deref().unwrap_or("")
                        ))
                    })
            })
            .take(limit)
            .collect()
    }

    /// The subject a new point from here most likely has.
    pub fn guess_subject(&self, source: Option<&str>, url: Option<&str>) -> Option<String> {
        points::guess_subject(self.points.values(), source, url, Utc::now())
    }

    /// How many other open points from the same place share this one's subject.
    pub fn companion_count(&self, id: &str) -> usize {
        self.points.get(id).map_or(0, |p| self.companions(p).len())
    }
}

fn by_count(counts: BTreeMap<&str, u32>) -> Vec<TagCount> {
    let mut out: Vec<TagCount> = counts
        .into_iter()
        .map(|(tag, count)| TagCount {
            tag: tag.to_string(),
            count,
        })
        .collect();
    out.sort_by_key(|t| std::cmp::Reverse(t.count)); // stable: ties stay by name
    out
}

/// Every filter of the query except its words.
fn passes(n: &Shown, q: &Query, group: Option<&HashSet<&str>>) -> bool {
    let m = &n.stored.note.meta;
    let has = |field: &Option<String>, part: &str| {
        field
            .as_deref()
            .is_some_and(|f| f.to_lowercase().contains(&part.to_lowercase()))
    };
    q.kind.is_none_or(|k| m.kind == k)
        && match q.status {
            Some(s) => m.status == s,
            None => m.status != Status::Archived,
        }
        && q.due.is_none_or(|today| n.due(today))
        && q.tags.iter().all(|t| n.all_tags.contains(t))
        && group.is_none_or(|g| m.tags.iter().any(|t| g.contains(t.as_str())))
        && q.repo.as_deref().is_none_or(|r| has(&m.source.repo, r))
        && match &q.from {
            Some(SourceFilter::Type(t)) => m.source.kind == *t,
            Some(SourceFilter::Domain(d)) => has(&m.source.url.as_deref().and_then(domain_of), d),
            None => true,
        }
        && q.min_priority.is_none_or(|p| m.priority >= p)
        && q.before.is_none_or(|d| local_day(m.created) < d)
        && q.after.is_none_or(|d| local_day(m.created) >= d)
}

// ---------------------------------------------------------------- words

/// Words with where they are in the text.
fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(move |t| (t.as_ptr() as usize - text.as_ptr() as usize, t))
}

/// Drop a common English ending, so "running" also finds "run" and "lifetimes"
/// finds "lifetime". Rough on purpose: matching is by prefix, so a short stem
/// only finds more.
fn stem(word: &str) -> &str {
    for end in ["ing", "ed", "es", "s"] {
        if let Some(s) = word.strip_suffix(end)
            && s.chars().count() >= 3
            && !(end == "s" && s.ends_with('s'))
        {
            // "running" -> "runn" -> "run"
            let mut c = s.chars().rev();
            let (last, before) = (c.next(), c.next());
            if end != "s" && end != "es" && last == before && last.is_some_and(|l| l.is_ascii()) {
                return &s[..s.len() - 1];
            }
            return s;
        }
    }
    word
}

/// The words of a search, ready to compare.
struct Words {
    /// Each must start some word.
    starts: Vec<String>,
    /// Each must appear in this order.
    phrases: Vec<Vec<String>>,
    /// None may appear.
    not: Vec<String>,
}

impl Words {
    /// `None` if the query has no words to look for.
    fn new(q: &Query) -> Option<Words> {
        let split = |s: &str| -> Vec<String> {
            tokens(&s.to_lowercase())
                .map(|(_, t)| t.to_string())
                .collect()
        };
        let mut w = Words {
            starts: Vec::new(),
            phrases: Vec::new(),
            not: Vec::new(),
        };
        for term in &q.terms {
            match term {
                Term::Word(t) => w
                    .starts
                    .extend(split(t).iter().map(|t| stem(t).to_string())),
                Term::Phrase(p) => {
                    let p = split(p);
                    if !p.is_empty() {
                        w.phrases.push(p);
                    }
                }
                Term::Not(n) => w.not.extend(split(n)),
            }
        }
        (!w.starts.is_empty() || !w.phrases.is_empty()).then_some(w)
    }

    fn excluded(&self, token: &str) -> bool {
        self.not
            .iter()
            .any(|n| token == n || stem(token) == stem(n))
    }

    fn has_phrase(words: &[&str], phrase: &[String]) -> bool {
        words
            .windows(phrase.len())
            .any(|w| w.iter().zip(phrase).all(|(a, b)| a == b))
    }

    /// Whether plain text has all the words.
    fn all_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        let words: Vec<&str> = tokens(&text).map(|(_, t)| t).collect();
        self.starts
            .iter()
            .all(|s| words.iter().any(|w| w.starts_with(s.as_str())))
            && self.phrases.iter().all(|p| Self::has_phrase(&words, p))
            && !words.iter().any(|w| self.excluded(w))
    }

    /// How well a note matches: words in the title count most, then topics, then
    /// the text. `None` if it doesn't match.
    fn relevance(&self, n: &Shown) -> Option<f64> {
        let hay = n.haystack.as_str();
        let quick = self.starts.iter().all(|s| hay.contains(s.as_str()))
            && self.phrases.iter().all(|p| hay.contains(p[0].as_str()));
        if !quick || !self.all_in(hay) {
            return None;
        }
        let (title, rest) = hay.split_once('\n').unwrap_or((hay, ""));
        let (tags, body) = rest.split_once('\n').unwrap_or((rest, ""));
        let weigh = |text: &str, weight: f64, s: &str| {
            let n = tokens(text).filter(|(_, t)| t.starts_with(s)).count();
            if n == 0 {
                0.0
            } else {
                weight * (1.0 + (n as f64).ln())
            }
        };
        let firsts = self.phrases.iter().map(|p| &p[0]);
        Some(
            self.starts
                .iter()
                .chain(firsts)
                .map(|s| weigh(title, 10.0, s) + weigh(tags, 5.0, s) + weigh(body, 1.0, s))
                .sum(),
        )
    }

    /// About two dozen words around the first match, with the matches marked.
    fn excerpt(&self, body: &str) -> String {
        const BEFORE: usize = 8;
        const LENGTH: usize = 24;
        let words: Vec<(usize, &str)> = tokens(body).collect();
        let hit = |t: &str| {
            let t = t.to_lowercase();
            self.starts.iter().any(|s| t.starts_with(s.as_str()))
                || self.phrases.iter().any(|p| p.contains(&t))
        };
        let first = words.iter().position(|(_, t)| hit(t)).unwrap_or(0);
        let shown = &words[first.saturating_sub(BEFORE)..];
        let shown = &shown[..shown.len().min(LENGTH)];
        let Some(&(mut at, _)) = shown.first() else {
            return String::new();
        };
        let mut out = String::new();
        for &(i, t) in shown {
            out.push_str(&body[at..i]);
            if hit(t) {
                out.push(HIGHLIGHT_START);
                out.push_str(t);
                out.push(HIGHLIGHT_END);
            } else {
                out.push_str(t);
            }
            at = i + t.len();
        }
        out
    }
}

/// Somewhere to put text whose note is gone.
fn stored_blank(id: &str) -> StoredNote {
    let mut blank = stored(NewNote::default(), 0);
    blank.note.meta.id = id.to_string();
    blank
}

/// A note made here from its parts, for tests and importers.
pub fn stored(note: NewNote, seq: i64) -> StoredNote {
    StoredNote {
        note: Note::create(note),
        version: 1,
        opens: 0,
        deleted_at: None,
        seq,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::Applied;

    /// A server with just enough in it: applies changes and numbers them.
    #[derive(Default)]
    struct Server {
        seq: i64,
        notes: HashMap<String, StoredNote>,
        points: HashMap<String, StoredPoint>,
        gone: Vec<(i64, String)>,
        seen: HashMap<String, Outcome>,
    }

    impl Server {
        fn push(&mut self, changes: &[Change]) -> Vec<ChangeResult> {
            changes
                .iter()
                .map(|c| {
                    let outcome = match self.seen.get(&c.id) {
                        Some(o) => *o,
                        None => self.apply(c),
                    };
                    self.seen.insert(c.id.clone(), outcome);
                    ChangeResult {
                        id: c.id.clone(),
                        outcome,
                        message: None,
                    }
                })
                .collect()
        }

        fn apply(&mut self, c: &Change) -> Outcome {
            self.seq += 1;
            if let Some(id) = c.note_id() {
                let mut slot = self.notes.remove(id);
                let had = slot.is_some();
                let outcome = apply_to_note(&c.op, &mut slot, c.at);
                match slot {
                    Some(mut n) => {
                        n.seq = self.seq;
                        self.notes.insert(id.into(), n);
                    }
                    None if had => self.gone.push((self.seq, id.into())),
                    None => {}
                }
                return outcome;
            }
            if let Some(id) = c.point_id() {
                let mut slot = self.points.remove(id).map(|p| p.point);
                apply_to_point(&c.op, &mut slot, c.at);
                match slot {
                    Some(point) => {
                        self.points.insert(
                            id.into(),
                            StoredPoint {
                                point,
                                seq: self.seq,
                            },
                        );
                    }
                    None => self.gone.push((self.seq, id.into())),
                }
            }
            Outcome::Done
        }

        fn since(&self, seq: i64) -> Delta {
            Delta {
                seq: self.seq,
                notes: self
                    .notes
                    .values()
                    .filter(|n| n.seq > seq)
                    .cloned()
                    .collect(),
                points: self
                    .points
                    .values()
                    .filter(|p| p.seq > seq)
                    .cloned()
                    .collect(),
                gone: self
                    .gone
                    .iter()
                    .filter(|g| g.0 > seq)
                    .map(|g| g.1.clone())
                    .collect(),
                ..Delta::default()
            }
        }
    }

    /// Do something on a device.
    fn act(lib: &mut Library, w: Writes) {
        lib.absorb(w);
    }

    /// Send what's waiting and take in what's new.
    fn sync(lib: &mut Library, server: &mut Server) {
        let results = server.push(&lib.pending.clone());
        let w = lib.received(&results, Some(server.since(lib.seq())));
        lib.absorb(w);
    }

    fn input(body: &str) -> NoteInput {
        NoteInput {
            body: body.into(),
            ..NoteInput::default()
        }
    }

    fn patch_body(text: &str) -> NotePatch {
        NotePatch {
            body: Some(text.into()),
            ..NotePatch::default()
        }
    }

    fn only(lib: &Library) -> LocalNote {
        let hits = lib.search(&Query::default(), Order::Recent, 10);
        assert_eq!(hits.len(), 1, "{hits:?}");
        lib.get(&hits[0].id).unwrap()
    }

    /// Two devices with the same note.
    fn two_devices(body: &str) -> (Server, Library, Library, String) {
        let (mut server, mut pc, mut phone) =
            (Server::default(), Library::default(), Library::default());
        let w = pc.add_note(input(body)).unwrap();
        act(&mut pc, w);
        sync(&mut pc, &mut server);
        sync(&mut phone, &mut server);
        let id = only(&phone).dto.id;
        assert!(!only(&pc).pending);
        (server, pc, phone, id)
    }

    #[test]
    fn a_change_shows_before_it_is_sent() {
        let mut pc = Library::default();
        let w = pc.add_note(input("offline thought #rust")).unwrap();
        act(&mut pc, w);
        let n = only(&pc);
        assert!(n.pending);
        assert_eq!(pc.stats().inbox, 1);
        assert_eq!(
            pc.search(&Query::parse("#rust thou").unwrap(), Order::Score, 5)
                .len(),
            1
        );
    }

    #[test]
    fn sending_twice_does_not_duplicate() {
        let (mut server, mut pc) = (Server::default(), Library::default());
        let w = pc.add_note(input("once")).unwrap();
        act(&mut pc, w);
        // The first answer never arrives.
        server.push(&pc.pending.clone());
        sync(&mut pc, &mut server);
        assert_eq!(server.notes.len(), 1);
        assert!(pc.pending.is_empty());
        only(&pc);
    }

    #[test]
    fn edits_to_different_parts_are_combined() {
        let (mut server, mut pc, mut phone, id) = two_devices("one\n\ntwo\n\nthree");
        let w = pc
            .edit_note(&id, patch_body("ONE\n\ntwo\n\nthree"), None)
            .unwrap();
        act(&mut pc, w);
        let mut patch = patch_body("one\n\ntwo\n\nTHREE");
        patch.priority = Some(3);
        let w = phone.edit_note(&id, patch, None).unwrap();
        act(&mut phone, w);
        sync(&mut pc, &mut server);
        sync(&mut phone, &mut server);
        sync(&mut pc, &mut server);
        for lib in [&pc, &phone] {
            let n = only(lib);
            assert_eq!(n.dto.body, "ONE\n\ntwo\n\nTHREE");
            assert_eq!(n.dto.meta.priority, 3);
            assert!(n.theirs.is_none() && !n.pending);
        }
    }

    #[test]
    fn a_clash_keeps_both_texts_until_settled() {
        for (keep, want) in [
            (Keep::Mine, "from the phone, more"),
            (Keep::Theirs, "from the pc"),
            (Keep::Both, "from the pc\n\n---\n\nfrom the phone, more"),
        ] {
            let (mut server, mut pc, mut phone, id) = two_devices("words");
            let w = pc.edit_note(&id, patch_body("from the pc"), None).unwrap();
            act(&mut pc, w);
            let w = phone
                .edit_note(&id, patch_body("from the phone"), None)
                .unwrap();
            act(&mut phone, w);
            sync(&mut pc, &mut server);
            sync(&mut phone, &mut server);
            let n = only(&phone);
            assert_eq!(n.dto.body, "from the phone");
            assert_eq!(n.theirs.as_deref(), Some("from the pc"));
            assert_eq!(phone.clashing().len(), 1);

            // Writing on goes into ours, and nothing about the text is sent.
            let w = phone
                .edit_note(&id, patch_body("from the phone, more"), None)
                .unwrap();
            assert!(w.changes.is_empty());
            act(&mut phone, w);
            sync(&mut phone, &mut server);
            assert_eq!(server.notes[&id].note.body, "from the pc");

            let w = phone.settle(&id, keep).unwrap();
            act(&mut phone, w);
            sync(&mut phone, &mut server);
            sync(&mut pc, &mut server);
            assert_eq!(only(&phone).dto.body, want);
            assert_eq!(only(&pc).dto.body, want);
            assert!(phone.clashing().is_empty());
        }
    }

    #[test]
    fn writing_done_after_a_clash_was_sent_is_not_lost() {
        let (mut server, mut pc, mut phone, id) = two_devices("words");
        let w = pc.edit_note(&id, patch_body("pc"), None).unwrap();
        act(&mut pc, w);
        sync(&mut pc, &mut server);
        let w = phone.edit_note(&id, patch_body("phone"), None).unwrap();
        act(&mut phone, w);
        // Sent, and more is written before the answer comes.
        let results = server.push(&phone.pending.clone());
        let mut patch = patch_body("phone, longer");
        patch.priority = Some(1);
        let w = phone.edit_note(&id, patch, None).unwrap();
        act(&mut phone, w);
        let w = phone.received(&results, Some(server.since(phone.seq())));
        phone.absorb(w);
        let n = only(&phone);
        assert_eq!(
            (n.dto.body.as_str(), n.theirs.as_deref()),
            ("phone, longer", Some("pc"))
        );
        sync(&mut phone, &mut server);
        let on_server = &server.notes[&id];
        assert_eq!(
            (on_server.note.body.as_str(), on_server.note.meta.priority),
            ("pc", 1)
        );
    }

    /// Devices hear about each other's changes at any moment, also between writing
    /// something and the server's answer to it.
    #[test]
    fn news_before_the_answer_loses_nothing() {
        // Changed in the same place
        let (mut server, mut pc, mut phone, id) = two_devices("words");
        let w = pc.edit_note(&id, patch_body("pc"), None).unwrap();
        act(&mut pc, w);
        sync(&mut pc, &mut server);
        let w = phone.edit_note(&id, patch_body("phone"), None).unwrap();
        act(&mut phone, w);
        let news = phone.received(&[], Some(server.since(phone.seq())));
        phone.absorb(news);
        assert_eq!(only(&phone).dto.body, "phone");
        let w = phone
            .edit_note(&id, patch_body("phone, more"), Some("phone".into()))
            .unwrap();
        act(&mut phone, w);
        sync(&mut phone, &mut server);
        let n = only(&phone);
        assert_eq!(
            (n.dto.body.as_str(), n.theirs.as_deref()),
            ("phone, more", Some("pc"))
        );

        // Deleted for good, with the app started again in between or not
        for restart in [false, true] {
            let (mut server, mut pc, mut phone, id) = two_devices("words");
            for w in [pc.trash(&id), pc.purge(&id)] {
                act(&mut pc, w);
            }
            sync(&mut pc, &mut server);
            assert!(server.notes.is_empty());
            let w = phone.edit_note(&id, patch_body("phone"), None).unwrap();
            act(&mut phone, w);
            let news = phone.received(&[], Some(server.since(phone.seq())));
            phone.absorb(news);
            if restart {
                phone = Library::load(Stored {
                    seq: phone.seq(),
                    changes: phone.pending.clone(),
                    ..Stored::default()
                });
            }
            assert_eq!(only(&phone).dto.body, "phone");
            sync(&mut phone, &mut server); // hears it's gone, makes a new note
            sync(&mut phone, &mut server);
            assert_eq!(only(&phone).dto.body, "phone");
            assert_eq!(server.notes.len(), 1);
        }
    }

    #[test]
    fn an_edit_wins_over_a_delete() {
        let (mut server, mut pc, mut phone, id) = two_devices("words");
        let w = pc.trash(&id);
        act(&mut pc, w);
        sync(&mut pc, &mut server);
        assert!(pc.get(&id).is_none());
        assert_eq!(pc.trashed().len(), 1);
        let w = phone
            .edit_note(&id, patch_body("words, and more"), None)
            .unwrap();
        act(&mut phone, w);
        sync(&mut phone, &mut server);
        sync(&mut pc, &mut server);
        assert_eq!(only(&pc).dto.body, "words, and more");

        // Deleted for good: what was written becomes a new note.
        let w = pc.trash(&id);
        act(&mut pc, w);
        let w = pc.empty_trash();
        act(&mut pc, w);
        sync(&mut pc, &mut server);
        assert!(server.notes.is_empty());
        let w = phone
            .edit_note(&id, patch_body("still writing"), None)
            .unwrap();
        act(&mut phone, w);
        sync(&mut phone, &mut server);
        sync(&mut phone, &mut server);
        sync(&mut pc, &mut server);
        assert_eq!(only(&pc).dto.body, "still writing");
        assert_ne!(only(&pc).dto.id, id);
    }

    #[test]
    fn an_overtaken_answer_is_ignored() {
        let (mut server, mut pc, mut phone, id) = two_devices("words");
        let old = server.since(0);
        let w = phone
            .edit_note(&id, patch_body("newer words"), None)
            .unwrap();
        act(&mut phone, w);
        sync(&mut phone, &mut server);
        sync(&mut pc, &mut server);
        let w = pc.received(&[], Some(old));
        assert!(w.delta.is_none());
        pc.absorb(w);
        assert_eq!(only(&pc).dto.body, "newer words");
    }

    #[test]
    fn news_of_a_change_after_it_is_done_is_ignored() {
        let mut lib = Library::default();
        let w = lib.add_note(input("x")).unwrap();
        lib.absorb(Writes {
            done: vec![w.changes[0].id.clone()],
            ..Writes::default()
        });
        lib.absorb(w);
        assert!(lib.pending.is_empty());
    }

    #[test]
    fn reloading_from_storage_gives_the_same_library() {
        let (_, mut pc, _, id) = two_devices("words #tag");
        let w = pc.edit_note(&id, patch_body("other words"), None).unwrap();
        act(&mut pc, w);
        let again = Library::load(Stored {
            seq: pc.seq,
            notes: pc.base.values().cloned().collect(),
            changes: pc.pending.clone(),
            ..Stored::default()
        });
        assert_eq!(only(&again).dto.body, "other words");
        assert_eq!(again.seq(), pc.seq());
    }

    #[test]
    fn search_finds_ranks_and_marks() {
        let mut lib = Library::default();
        let mut add = |body: &str, title: &str, tags: &[&str]| {
            let w = lib
                .add_note(NoteInput {
                    title: Some(title.into()),
                    tags: tags.iter().map(|t| t.to_string()).collect(),
                    ..input(body)
                })
                .unwrap();
            lib.absorb(w);
        };
        add(
            "The borrow checker, explained at length",
            "Ownership",
            &["rust"],
        );
        add(
            "Something about running tests",
            "Borrow checker",
            &["rust", "cairn"],
        );
        add("Nothing to see", "Cooking", &[]);
        let titles = |q: &str| -> Vec<String> {
            lib.search(&Query::parse(q).unwrap(), Order::Score, 10)
                .into_iter()
                .map(|h| h.title)
                .collect()
        };
        assert_eq!(titles("borr check"), ["Borrow checker", "Ownership"]);
        assert_eq!(titles("\"borrow checker\" -explained"), ["Borrow checker"]);
        assert_eq!(titles("\"checker borrow\""), Vec::<String>::new());
        assert_eq!(titles("runs"), ["Borrow checker"]);
        assert_eq!(titles("tag:cairn"), ["Borrow checker"]);
        let hits = lib.search(&Query::parse("borrow explained").unwrap(), Order::Score, 10);
        assert_eq!(
            hits[0].snippet.as_deref(),
            Some("The \u{1}borrow\u{2} checker, \u{1}explained\u{2} at length")
        );
    }

    #[test]
    fn topics_match_the_groups() {
        let mut lib = Library {
            groups: vec![GroupTags {
                name: "Side projects".into(),
                tags: vec!["cairn".into()],
            }],
            ..Library::default()
        };
        for tags in [vec!["cairn", "rust"], vec!["cairn"]] {
            let w = lib
                .add_note(NoteInput {
                    tags: tags.into_iter().map(Into::into).collect(),
                    ..input("text #idea")
                })
                .unwrap();
            lib.absorb(w);
        }
        let w = lib
            .add_point(NewPoint {
                text: "why? #physics".into(),
                ..NewPoint::default()
            })
            .unwrap();
        lib.absorb(w);
        let t = lib.topics();
        assert_eq!((t.groups[0].count, t.groups[0].tags[0].count), (2, 2));
        let names: Vec<_> = t
            .ungrouped
            .iter()
            .map(|u| (u.tag.as_str(), u.suggest.as_deref()))
            .collect();
        assert_eq!(names, [("rust", Some("Side projects")), ("physics", None)]);
        assert_eq!(t.hashtags[0].tag, "idea");
        assert_eq!(
            lib.search(
                &Query::parse("group:side-projects").unwrap(),
                Order::Recent,
                9
            )
            .len(),
            2
        );
    }

    #[test]
    fn studying_points() {
        let mut lib = Library::default();
        let mut ids = Vec::new();
        for text in ["what is Pin #rust", "why Unpin"] {
            let source = Some("The Rust Book - Google Chrome".to_string());
            let w = lib
                .add_point(NewPoint {
                    text: text.into(),
                    subject: lib.guess_subject(source.as_deref(), None),
                    quote: Some("Pin<P> wraps a pointer".into()),
                    source,
                    ..NewPoint::default()
                })
                .unwrap();
            ids.push(w.changes[0].point_id().unwrap().to_string());
            lib.absorb(w);
        }
        assert!(
            lib.points()
                .iter()
                .all(|p| p.point.subject.as_deref() == Some("rust"))
        );
        assert_eq!(lib.stats().study, 2);
        assert_eq!(lib.companion_count(&ids[0]), 1);
        assert_eq!(
            lib.find_points(&Query::parse("pin wraps").unwrap(), 9)
                .len(),
            2
        );
        assert_eq!(
            lib.find_points(&Query::parse("pin kind:fix").unwrap(), 9)
                .len(),
            0
        );

        let w = lib.refile(&ids[0], "async", true).unwrap();
        lib.absorb(w);
        assert!(
            lib.points()
                .iter()
                .all(|p| p.point.subject.as_deref() == Some("async"))
        );

        let w = lib.not_yet(&ids[1]).unwrap();
        lib.absorb(w);
        assert_eq!(lib.stats().study, 1);

        let w = lib
            .answer(&ids[0], "So self-references stay valid.")
            .unwrap();
        lib.absorb(w);
        assert_eq!(lib.stats().study, 0);
        let n = only(&lib);
        assert_eq!(n.dto.meta.title, "what is Pin");
        assert_eq!(n.dto.meta.tags, ["async"]);
        assert_eq!(
            n.dto.body,
            "> Pin<P> wraps a pointer\n\nSo self-references stay valid."
        );
    }

    #[test]
    fn merging_reports_what_was_applied() {
        let mut n = stored(
            NewNote {
                body: "x".into(),
                ..NewNote::default()
            },
            1,
        )
        .note;
        let edit = Edit::from_patch(&n, patch_body("y"), None);
        assert_eq!(edit.apply(&mut n), Applied::Done);
    }
}
