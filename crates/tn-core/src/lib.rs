//! take-the-note core: a vault of Markdown notes plus a SQLite index for search.
//!
//! [`Notebook`] is the API every front end (CLI, MCP, server, desktop) uses.

pub mod context;
pub mod error;
pub mod index;
pub mod links;
pub mod note;
pub mod query;
pub mod rank;
pub mod vault;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, SubsecRound, Utc};

pub use error::{Error, Result};
pub use index::{Hit, Order, Stats};
pub use note::{Kind, NewNote, Note, Source, SourceType, Status};
pub use query::Query;

use index::Index;
use vault::{FileStamp, Vault};

/// What a refresh found on disk.
#[derive(Debug, Default)]
pub struct RefreshReport {
    pub indexed: usize,
    pub removed: usize,
    /// Plain Markdown files that were given frontmatter and an id.
    pub adopted: usize,
    /// Files that couldn't be read or parsed: (relative path, error).
    pub errors: Vec<(String, String)>,
}

pub struct Notebook {
    vault: Vault,
    index: Index,
}

impl Notebook {
    /// Open the vault at `root` and bring the index up to date with the files.
    pub fn open(root: impl Into<PathBuf>) -> Result<(Notebook, RefreshReport)> {
        let vault = Vault::open(root)?;
        let index = Index::open(&vault.index_path())?;
        let mut nb = Notebook { vault, index };
        let report = nb.refresh()?;
        Ok((nb, report))
    }

    pub fn root(&self) -> &Path {
        self.vault.root()
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.vault.notes_dir()
    }

    pub fn meta_dir(&self) -> PathBuf {
        self.vault.meta_dir()
    }

    pub fn stats(&self) -> Result<Stats> {
        self.index.stats()
    }

    /// Re-index files that changed on disk since the last run (edited in another
    /// app, added, deleted). Only files whose size or mtime changed are read.
    pub fn refresh(&mut self) -> Result<RefreshReport> {
        let mut report = RefreshReport::default();
        let known = self.index.stamps()?;
        let mut seen = HashSet::new();

        for (abs, stamp) in self.vault.scan()? {
            let rel = self.vault.rel(&abs);
            if known.get(&rel) != Some(&stamp) {
                match self.index_file(&abs, &rel) {
                    Ok(adopted) => {
                        report.indexed += 1;
                        report.adopted += usize::from(adopted);
                    }
                    Err(e) => report.errors.push((rel.clone(), e.to_string())),
                }
            }
            seen.insert(rel);
        }
        for rel in known.keys().filter(|rel| !seen.contains(*rel)) {
            self.index.remove_path(rel)?;
            report.removed += 1;
        }
        Ok(report)
    }

    /// Throw the index away and rebuild it from the files.
    pub fn reindex(&mut self) -> Result<RefreshReport> {
        self.index.clear()?;
        self.refresh()
    }

    /// Index one file. Files without an id (or with an id another file already
    /// uses, e.g. a copy) get a fresh id written into their frontmatter.
    /// Returns whether the file was rewritten.
    fn index_file(&mut self, abs: &Path, rel: &str) -> Result<bool> {
        let mut text = self.vault.read_text(abs)?;
        let mut note = Note::parse(&text)?;

        let duplicate = match self.index.path_of(&note.meta.id)? {
            Some(other) => other != rel && self.vault.abs(&other).exists(),
            None => false,
        };
        let adopt = note.meta.id.is_empty() || duplicate;
        if adopt {
            note.meta.id = note::new_id();
            if let Some(mtime) =
                DateTime::<Utc>::from_timestamp_millis(self.vault.stamp(abs)?.mtime_ms)
                && !duplicate
            {
                note.meta.created = mtime;
                note.meta.updated = mtime;
            }
            self.vault.write(abs, &note)?;
            text = note.to_markdown()?;
        }
        let stamp = self.vault.stamp(abs)?;
        // An edit in another app doesn't touch `updated` in the frontmatter, but it
        // should still count as recent for ranking.
        if let Some(mtime) = DateTime::<Utc>::from_timestamp_millis(stamp.mtime_ms) {
            note.meta.updated = note.meta.updated.max(mtime.trunc_subsecs(0));
        }
        self.store_in_index(rel, &note, stamp, &text)?;
        Ok(adopt)
    }

    fn store_in_index(
        &mut self,
        rel: &str,
        note: &Note,
        stamp: FileStamp,
        text: &str,
    ) -> Result<()> {
        let hash = blake3::hash(text.as_bytes()).to_hex();
        self.index.upsert(rel, note, stamp, hash.as_str())
    }

    /// Create a new note file and index it.
    pub fn add(&mut self, new: NewNote) -> Result<Note> {
        let note = Note::create(new);
        let abs = self.vault.create(&note)?;
        let rel = self.vault.rel(&abs);
        let stamp = self.vault.stamp(&abs)?;
        self.store_in_index(&rel, &note, stamp, &note.to_markdown()?)?;
        Ok(note)
    }

    /// Find a note by any part of its id (usually the 6-char short id) or, failing
    /// that, by part of its title. Errors if nothing or more than one note matches.
    pub fn resolve(&self, fragment: &str) -> Result<String> {
        let fragment = fragment.trim();
        if fragment.is_empty() {
            return Err(Error::NotFound(fragment.into()));
        }
        let found = self.index.find_by_fragment(fragment)?;
        match found.as_slice() {
            [] => Err(Error::NotFound(fragment.into())),
            [(id, _)] => Ok(id.clone()),
            many => {
                if let Some((id, _)) = many
                    .iter()
                    .find(|(id, _)| id.eq_ignore_ascii_case(fragment))
                {
                    return Ok(id.clone());
                }
                let candidates = many
                    .iter()
                    .map(|(id, title)| format!("  {}  {}", note::short_id(id), title))
                    .collect::<Vec<_>>()
                    .join("\n");
                Err(Error::Ambiguous {
                    query: fragment.into(),
                    candidates,
                })
            }
        }
    }

    pub fn path_of(&self, id: &str) -> Result<PathBuf> {
        let rel = self
            .index
            .path_of(id)?
            .ok_or_else(|| Error::NotFound(id.into()))?;
        Ok(self.vault.abs(&rel))
    }

    pub fn get(&self, id: &str) -> Result<Note> {
        let abs = self.path_of(id)?;
        Note::parse(&self.vault.read_text(&abs)?)
    }

    /// Change a note with `edit`. Saves (and bumps `updated`) only if something changed.
    pub fn update(&mut self, id: &str, edit: impl FnOnce(&mut Note)) -> Result<Note> {
        let abs = self.path_of(id)?;
        let mut note = Note::parse(&self.vault.read_text(&abs)?)?;
        let before = note.clone();
        edit(&mut note);
        note.meta.priority = note.meta.priority.min(note::MAX_PRIORITY);
        if note != before {
            note.meta.updated = note::now();
            self.vault.write(&abs, &note)?;
            let rel = self.vault.rel(&abs);
            let stamp = self.vault.stamp(&abs)?;
            self.store_in_index(&rel, &note, stamp, &note.to_markdown()?)?;
        }
        Ok(note)
    }

    /// Move a note to `.tn/trash/`.
    pub fn trash(&mut self, id: &str) -> Result<PathBuf> {
        let abs = self.path_of(id)?;
        let dest = self.vault.trash(&abs)?;
        self.index.remove(id)?;
        Ok(dest)
    }

    pub fn record_open(&self, id: &str) -> Result<()> {
        self.index.record_open(id)
    }

    pub fn search(&self, query: &Query, order: Order, limit: usize) -> Result<Vec<Hit>> {
        self.index.search(query, order, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn notebook() -> (tempfile::TempDir, Notebook) {
        let dir = tempfile::tempdir().unwrap();
        let (nb, _) = Notebook::open(dir.path()).unwrap();
        (dir, nb)
    }

    fn new(body: &str) -> NewNote {
        NewNote {
            body: body.into(),
            ..Default::default()
        }
    }

    #[test]
    fn add_then_find() {
        let (_dir, mut nb) = notebook();
        let fix = nb
            .add(NewNote {
                kind: Kind::Fix,
                tags: vec!["rust".into()],
                ..new("Borrow checker: split the struct borrows")
            })
            .unwrap();
        nb.add(new("Groceries: milk")).unwrap();

        let hits = nb
            .search(&Query::parse("borrow").unwrap(), Order::Score, 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, fix.meta.id);
        assert!(
            hits[0]
                .snippet
                .as_deref()
                .unwrap()
                .contains(index::HIGHLIGHT_START)
        );

        // prefix match and filters
        assert_eq!(
            nb.search(
                &Query::parse("borr kind:fix #rust").unwrap(),
                Order::Score,
                10
            )
            .unwrap()
            .len(),
            1
        );
        assert!(
            nb.search(&Query::parse("borrow kind:idea").unwrap(), Order::Score, 10)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            nb.search(&Query::default(), Order::Recent, 10)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn resolve_by_short_id_and_title() {
        let (_dir, mut nb) = notebook();
        let a = nb.add(new("Alpha note")).unwrap();
        nb.add(new("Beta note")).unwrap();
        assert_eq!(nb.resolve(&a.short_id()).unwrap(), a.meta.id);
        assert_eq!(nb.resolve("alpha").unwrap(), a.meta.id);
        assert!(matches!(nb.resolve("note"), Err(Error::Ambiguous { .. })));
        assert!(matches!(nb.resolve("zzz"), Err(Error::NotFound(_))));
    }

    #[test]
    fn update_changes_file_and_index() {
        let (_dir, mut nb) = notebook();
        let n = nb.add(new("Look at tauri plugins")).unwrap();
        nb.update(&n.meta.id, |n| {
            n.meta.status = Status::Done;
            n.meta.priority = 7;
        })
        .unwrap();
        let reread = nb.get(&n.meta.id).unwrap();
        assert_eq!(reread.meta.status, Status::Done);
        assert_eq!(reread.meta.priority, 3);
        let done = nb
            .search(&Query::parse("is:done").unwrap(), Order::Recent, 10)
            .unwrap();
        assert_eq!(done.len(), 1);
    }

    #[test]
    fn refresh_picks_up_external_changes() {
        let (dir, mut nb) = notebook();
        let notes = dir.path().join("notes");

        // A plain Markdown file dropped into the vault gets adopted.
        fs::write(
            notes.join("old.md"),
            "# From an old repo\n\nwasm-bindgen tip",
        )
        .unwrap();
        // A copy of an existing note gets a new id.
        let n = nb.add(new("Original")).unwrap();
        fs::copy(nb.path_of(&n.meta.id).unwrap(), notes.join("copy.md")).unwrap();

        let report = nb.refresh().unwrap();
        assert_eq!(report.adopted, 2);
        assert!(
            fs::read_to_string(notes.join("old.md"))
                .unwrap()
                .starts_with("---\nid: ")
        );
        assert_eq!(
            nb.search(&Query::parse("wasm").unwrap(), Order::Score, 10)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(nb.stats().unwrap().notes, 3);

        // Deleted files leave the index.
        fs::remove_file(notes.join("old.md")).unwrap();
        assert_eq!(nb.refresh().unwrap().removed, 1);
        assert_eq!(nb.stats().unwrap().notes, 2);

        // Nothing changed -> nothing re-read.
        assert_eq!(nb.refresh().unwrap().indexed, 0);
    }

    #[test]
    fn backlinks_raise_rank() {
        let (_dir, mut nb) = notebook();
        let hub = nb.add(new("Rust lifetimes\n\nlifetime notes")).unwrap();
        nb.add(new("Other lifetimes note")).unwrap();
        nb.add(new("See [[Rust lifetimes]]")).unwrap();
        let hits = nb
            .search(&Query::parse("lifetimes").unwrap(), Order::Score, 10)
            .unwrap();
        let hub_hit = hits.iter().find(|h| h.id == hub.meta.id).unwrap();
        assert_eq!(hub_hit.backlinks, 1);
    }

    #[test]
    fn reindex_rebuilds_from_files() {
        let (_dir, mut nb) = notebook();
        nb.add(new("one")).unwrap();
        nb.add(new("two")).unwrap();
        let report = nb.reindex().unwrap();
        assert_eq!(report.indexed, 2);
        assert_eq!(nb.stats().unwrap().notes, 2);
    }
}
