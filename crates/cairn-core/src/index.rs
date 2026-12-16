//! SQLite index over the vault: metadata, tags, links and full-text search (FTS5).
//! Everything here can be rebuilt from the files, except `usage` (open counts),
//! which survives a reindex.

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Transaction, params, params_from_iter};
use serde::Serialize;

use crate::context::domain_of;
use crate::error::Result;
use crate::note::{Kind, Note, SourceType, Status, short_id};
use crate::query::{Query, SourceFilter};
use crate::rank::{self, Signals};
use crate::vault::FileStamp;

/// Bump when the schema changes; the derived tables are then rebuilt.
const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS notes (
    id            TEXT PRIMARY KEY,
    path          TEXT NOT NULL UNIQUE,
    title         TEXT NOT NULL,
    kind          TEXT NOT NULL,
    status        TEXT NOT NULL,
    priority      INTEGER NOT NULL,
    created       TEXT NOT NULL,
    updated       TEXT NOT NULL,
    resurface     TEXT,
    source_type   TEXT NOT NULL,
    source_url    TEXT,
    source_domain TEXT,
    source_repo   TEXT,
    hash          TEXT NOT NULL,
    mtime_ms      INTEGER NOT NULL,
    size          INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS tags (
    note_id TEXT NOT NULL,
    tag     TEXT NOT NULL,
    PRIMARY KEY (note_id, tag)
);
CREATE INDEX IF NOT EXISTS tags_by_tag ON tags(tag);
CREATE TABLE IF NOT EXISTS links (
    src    TEXT NOT NULL,
    target TEXT NOT NULL,   -- lowercased title of the linked note
    PRIMARY KEY (src, target)
);
CREATE INDEX IF NOT EXISTS links_by_target ON links(target);
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
    id UNINDEXED, title, body, tags,
    tokenize = 'porter unicode61 remove_diacritics 2'
);
CREATE TABLE IF NOT EXISTS usage (
    id          TEXT PRIMARY KEY,
    opens       INTEGER NOT NULL DEFAULT 0,
    last_opened TEXT
);
"#;

/// Markers around matched words in `Hit::snippet`.
pub const HIGHLIGHT_START: char = '\u{1}';
pub const HIGHLIGHT_END: char = '\u{2}';

/// One search or list result.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub id: String,
    pub short_id: String,
    pub path: String,
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub priority: u8,
    pub tags: Vec<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    pub source_type: SourceType,
    pub source_domain: Option<String>,
    pub source_repo: Option<String>,
    pub opens: u32,
    pub backlinks: u32,
    pub score: f64,
    /// Matching excerpt for text searches, with highlight markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Newest first.
    Recent,
    /// By `rank::score` (text relevance + your signals).
    Score,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Stats {
    pub notes: u64,
    pub inbox: u64,
}

pub struct Index {
    conn: Connection,
}

fn ts(t: &DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn parse_ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).map_or_else(|_| Utc::now(), |t| t.with_timezone(&Utc))
}

impl Index {
    pub fn open(path: &Path) -> Result<Index> {
        let conn = Connection::open(path)?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Index> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Index> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != SCHEMA_VERSION {
            conn.execute_batch(
                "DROP TABLE IF EXISTS notes; DROP TABLE IF EXISTS tags;
                 DROP TABLE IF EXISTS links; DROP TABLE IF EXISTS notes_fts;",
            )?;
        }
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Index { conn })
    }

    /// Insert or replace a note. `rel_path` is relative to the vault root.
    pub fn upsert(
        &mut self,
        rel_path: &str,
        note: &Note,
        stamp: FileStamp,
        hash: &str,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        // A different note may have lived at this path before (file replaced).
        let previous: Option<String> = tx
            .query_row("SELECT id FROM notes WHERE path = ?1", [rel_path], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(prev) = previous {
            delete_note(&tx, &prev)?;
        }
        delete_note(&tx, &note.meta.id)?;

        let m = &note.meta;
        tx.execute(
            "INSERT INTO notes (id, path, title, kind, status, priority, created, updated, resurface,
                                source_type, source_url, source_domain, source_repo, hash, mtime_ms, size)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                m.id,
                rel_path,
                m.title,
                m.kind.as_str(),
                m.status.as_str(),
                m.priority,
                ts(&m.created),
                ts(&m.updated),
                m.resurface.map(|d| d.to_string()),
                m.source.kind.as_str(),
                m.source.url,
                m.source.url.as_deref().and_then(domain_of),
                m.source.repo,
                hash,
                stamp.mtime_ms,
                stamp.size,
            ],
        )?;
        let tags = note.all_tags();
        for tag in &tags {
            tx.execute(
                "INSERT OR IGNORE INTO tags (note_id, tag) VALUES (?1, ?2)",
                params![m.id, tag],
            )?;
        }
        for target in note.links() {
            tx.execute(
                "INSERT OR IGNORE INTO links (src, target) VALUES (?1, ?2)",
                params![m.id, target.to_lowercase()],
            )?;
        }
        tx.execute(
            "INSERT INTO notes_fts (id, title, body, tags) VALUES (?1, ?2, ?3, ?4)",
            params![m.id, m.title, note.body, tags.join(" ")],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        delete_note(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_path(&mut self, rel_path: &str) -> Result<()> {
        if let Some(id) = self.id_at(rel_path)? {
            self.remove(&id)?;
        }
        Ok(())
    }

    /// Drop all derived data (keeps usage counts).
    pub fn clear(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM notes; DELETE FROM tags; DELETE FROM links; DELETE FROM notes_fts;",
        )?;
        Ok(())
    }

    /// path -> stamp for every indexed file, to detect changes on disk.
    pub fn stamps(&self) -> Result<HashMap<String, FileStamp>> {
        let mut stmt = self
            .conn
            .prepare("SELECT path, mtime_ms, size FROM notes")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                FileStamp {
                    mtime_ms: r.get(1)?,
                    size: r.get(2)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn path_of(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT path FROM notes WHERE id = ?1", [id], |r| r.get(0))
            .optional()?)
    }

    pub fn id_at(&self, rel_path: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT id FROM notes WHERE path = ?1", [rel_path], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Notes whose id contains `fragment` (case-insensitive); if none, whose title does.
    /// Returns (id, title) pairs, at most 10.
    pub fn find_by_fragment(&self, fragment: &str) -> Result<Vec<(String, String)>> {
        let like = format!("%{}%", fragment.replace(['%', '_'], ""));
        for column in ["id", "title"] {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT id, title FROM notes WHERE {column} LIKE ?1 ORDER BY created DESC LIMIT 10"
            ))?;
            let found = stmt
                .query_map([&like], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !found.is_empty() {
                return Ok(found);
            }
        }
        Ok(Vec::new())
    }

    pub fn record_open(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO usage (id, opens, last_opened) VALUES (?1, 1, ?2)
             ON CONFLICT(id) DO UPDATE SET opens = opens + 1, last_opened = excluded.last_opened",
            params![id, ts(&Utc::now())],
        )?;
        Ok(())
    }

    pub fn stats(&self) -> Result<Stats> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(status = 'inbox'), 0) FROM notes",
            [],
            |r| {
                Ok(Stats {
                    notes: r.get::<_, i64>(0)? as u64,
                    inbox: r.get::<_, i64>(1)? as u64,
                })
            },
        )?)
    }

    /// Run a query. Archived notes are hidden unless the query asks for a status.
    pub fn search(&self, q: &Query, order: Order, limit: usize) -> Result<Vec<Hit>> {
        let fts = q.fts_expr();
        let mut sql = String::from(
            "SELECT n.id, n.path, n.title, n.kind, n.status, n.priority, n.created, n.updated,
                    n.source_type, n.source_domain, n.source_repo,
                    COALESCE(u.opens, 0),
                    (SELECT COUNT(*) FROM links l WHERE l.target = lower(n.title)),
                    (SELECT group_concat(t.tag, ' ') FROM tags t WHERE t.note_id = n.id),",
        );
        if fts.is_some() {
            // Column weights: id (unindexed), title, body, tags.
            sql.push_str(&format!(
                " -bm25(notes_fts, 0.0, 10.0, 1.0, 5.0),
                  snippet(notes_fts, 2, '{HIGHLIGHT_START}', '{HIGHLIGHT_END}', '…', 16)
                 FROM notes_fts f JOIN notes n ON n.id = f.id"
            ));
        } else {
            sql.push_str(" 1.0, NULL FROM notes n");
        }
        sql.push_str(" LEFT JOIN usage u ON u.id = n.id WHERE 1 = 1");

        let mut args: Vec<Value> = Vec::new();
        let mut and = |clause: &str, value: Value| {
            sql.push_str(" AND ");
            sql.push_str(clause);
            args.push(value);
        };
        if let Some(expr) = fts {
            and("notes_fts MATCH ?", Value::Text(expr));
        }
        if let Some(kind) = q.kind {
            and("n.kind = ?", Value::Text(kind.as_str().into()));
        }
        match q.status {
            Some(status) => and("n.status = ?", Value::Text(status.as_str().into())),
            None => and(
                "n.status != ?",
                Value::Text(Status::Archived.as_str().into()),
            ),
        }
        for tag in &q.tags {
            and(
                "EXISTS (SELECT 1 FROM tags t WHERE t.note_id = n.id AND t.tag = ?)",
                Value::Text(tag.clone()),
            );
        }
        if let Some(repo) = &q.repo {
            and("n.source_repo LIKE ?", Value::Text(format!("%{repo}%")));
        }
        match &q.from {
            Some(SourceFilter::Type(t)) => and("n.source_type = ?", Value::Text(t.as_str().into())),
            Some(SourceFilter::Domain(d)) => {
                and("n.source_domain LIKE ?", Value::Text(format!("%{d}%")))
            }
            None => {}
        }
        if let Some(p) = q.min_priority {
            and("n.priority >= ?", Value::Integer(p.into()));
        }
        if let Some(d) = q.before {
            and("n.created < ?", Value::Text(d.to_string()));
        }
        if let Some(d) = q.after {
            and("n.created >= ?", Value::Text(d.to_string()));
        }

        // For score ordering, take a generous candidate set (best text matches first)
        // and re-rank in Rust.
        let (order_by, candidates) = match (order, q.has_text()) {
            (Order::Score, true) => (
                " ORDER BY bm25(notes_fts, 0.0, 10.0, 1.0, 5.0)",
                limit.max(500),
            ),
            (Order::Score, false) => (" ORDER BY n.created DESC, n.id DESC", limit.max(500)),
            (Order::Recent, _) => (" ORDER BY n.created DESC, n.id DESC", limit),
        };
        sql.push_str(order_by);
        sql.push_str(" LIMIT ?");
        args.push(Value::Integer(candidates as i64));

        let now = Utc::now();
        let mut stmt = self.conn.prepare(&sql)?;
        let mut hits = stmt
            .query_map(params_from_iter(args), |r| {
                let id: String = r.get(0)?;
                let updated = parse_ts(&r.get::<_, String>(7)?);
                let tags: Option<String> = r.get(13)?;
                let mut hit = Hit {
                    short_id: short_id(&id),
                    id,
                    path: r.get(1)?,
                    title: r.get(2)?,
                    kind: r.get::<_, String>(3)?.parse().unwrap_or_default(),
                    status: r.get::<_, String>(4)?.parse().unwrap_or_default(),
                    priority: r.get(5)?,
                    created: parse_ts(&r.get::<_, String>(6)?),
                    updated,
                    source_type: r.get::<_, String>(8)?.parse().unwrap_or_default(),
                    source_domain: r.get(9)?,
                    source_repo: r.get(10)?,
                    opens: r.get(11)?,
                    backlinks: r.get(12)?,
                    tags: tags
                        .map(|t| t.split(' ').map(String::from).collect())
                        .unwrap_or_default(),
                    score: 0.0,
                    snippet: r.get(15)?,
                };
                hit.score = rank::score(&Signals {
                    relevance: r.get(14)?,
                    priority: hit.priority,
                    age_days: (now - updated).num_seconds() as f64 / 86_400.0,
                    opens: hit.opens,
                    backlinks: hit.backlinks,
                });
                Ok(hit)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        if order == Order::Score {
            hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        }
        hits.truncate(limit);
        Ok(hits)
    }
}

fn delete_note(tx: &Transaction<'_>, id: &str) -> Result<()> {
    tx.execute("DELETE FROM notes WHERE id = ?1", [id])?;
    tx.execute("DELETE FROM tags WHERE note_id = ?1", [id])?;
    tx.execute("DELETE FROM links WHERE src = ?1", [id])?;
    tx.execute("DELETE FROM notes_fts WHERE id = ?1", [id])?;
    Ok(())
}
