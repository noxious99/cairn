//! SQLite index over the vault: metadata, tags, links and full-text search (FTS5).
//! Everything here can be rebuilt from the files, except `usage` (open counts),
//! which survives a reindex.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Duration, NaiveDate, SecondsFormat, Utc};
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
const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS notes (
    id            TEXT PRIMARY KEY,
    path          TEXT NOT NULL UNIQUE,
    title         TEXT NOT NULL,
    title_lc      TEXT NOT NULL,  -- for matching [[links]]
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
    imported      TEXT,
    hash          TEXT NOT NULL,
    mtime_ms      INTEGER NOT NULL,
    size          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS notes_by_title ON notes(title_lc);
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
    pub source_url: Option<String>,
    pub source_domain: Option<String>,
    pub source_repo: Option<String>,
    pub resurface: Option<NaiveDate>,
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
    /// Due for review today.
    pub due: u64,
}

/// A node in the note graph: a note, or something notes connect through.
#[derive(Debug, Clone, Serialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    /// `note`, `tag`, `site`, `repo`, or `missing` (a [[link]] to a note that doesn't exist yet)
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    pub priority: u8,
    /// Number of edges touching this node.
    pub degree: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    /// `link`, `tag`, `site` or `repo`
    pub kind: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

/// A note referenced from another note.
#[derive(Debug, Clone, Serialize)]
pub struct NoteRef {
    pub id: String,
    pub title: String,
}

/// An outgoing [[link]] and the note it points to, if that note exists.
#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub target: String,
    pub id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
}

/// Builds `WHERE ... AND ...` with positional parameters.
struct Where {
    sql: String,
    args: Vec<Value>,
}

impl Where {
    fn and(&mut self, clause: &str, args: impl IntoIterator<Item = Value>) {
        self.sql.push_str(" AND ");
        self.sql.push_str(clause);
        self.args.extend(args);
    }
}

fn text(s: impl Into<String>) -> Value {
    Value::Text(s.into())
}

/// Inbox/active notes whose review date has come, or old undated inbox notes.
const DUE_CLAUSE: &str = "(n.status IN ('inbox', 'active') AND \
    ((n.resurface IS NOT NULL AND n.resurface <= ?) OR \
     (n.resurface IS NULL AND n.status = 'inbox' AND n.created < ?)))";

fn due_args(today: NaiveDate) -> [Value; 2] {
    let cutoff = today - Duration::days(crate::review::INTERVALS[0] - 1);
    [text(today.to_string()), text(cutoff.to_string())]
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
            "INSERT INTO notes (id, path, title, title_lc, kind, status, priority, created, updated, resurface,
                                source_type, source_url, source_domain, source_repo, imported, hash, mtime_ms, size)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                m.id,
                rel_path,
                m.title,
                m.title.to_lowercase(),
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
                m.imported,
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
            &format!(
                "SELECT COUNT(*), COALESCE(SUM(n.status = 'inbox'), 0),
                        COALESCE(SUM({DUE_CLAUSE}), 0)
                 FROM notes n"
            ),
            params_from_iter(due_args(crate::review::today())),
            |r| {
                Ok(Stats {
                    notes: r.get::<_, i64>(0)? as u64,
                    inbox: r.get::<_, i64>(1)? as u64,
                    due: r.get::<_, i64>(2)? as u64,
                })
            },
        )?)
    }

    /// `imported` keys of every note, to skip things already imported.
    pub fn imported_keys(&self) -> Result<HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT imported FROM notes WHERE imported IS NOT NULL")?;
        let keys = stmt.query_map([], |r| r.get(0))?;
        Ok(keys.collect::<rusqlite::Result<_>>()?)
    }

    /// Notes that [[link]] to this one.
    pub fn backlinks(&self, id: &str) -> Result<Vec<NoteRef>> {
        let mut stmt = self.conn.prepare(
            "SELECT n.id, n.title FROM links l JOIN notes n ON n.id = l.src
             WHERE l.target = (SELECT title_lc FROM notes WHERE id = ?1) AND n.id != ?1
             ORDER BY n.created DESC",
        )?;
        let refs = stmt.query_map([id], |r| {
            Ok(NoteRef {
                id: r.get(0)?,
                title: r.get(1)?,
            })
        })?;
        Ok(refs.collect::<rusqlite::Result<_>>()?)
    }

    /// Resolve [[link]] targets to note ids by title (case-insensitive).
    pub fn resolve_links(&self, targets: &[String]) -> Result<Vec<Link>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM notes WHERE title_lc = ?1 ORDER BY created LIMIT 1")?;
        targets
            .iter()
            .map(|t| {
                let id = stmt
                    .query_row([t.to_lowercase()], |r| r.get(0))
                    .optional()?;
                Ok(Link {
                    target: t.clone(),
                    id,
                })
            })
            .collect()
    }

    /// Tags with how many (non-archived) notes use them, most used first.
    pub fn tags(&self) -> Result<Vec<TagCount>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.tag, COUNT(*) FROM tags t JOIN notes n ON n.id = t.note_id
             WHERE n.status != 'archived' GROUP BY t.tag ORDER BY 2 DESC, 1",
        )?;
        let tags = stmt.query_map([], |r| {
            Ok(TagCount {
                tag: r.get(0)?,
                count: r.get(1)?,
            })
        })?;
        Ok(tags.collect::<rusqlite::Result<_>>()?)
    }

    /// The graph of non-archived notes: notes, the tags/sites/repos they share,
    /// [[links]] between them, and links to notes that don't exist yet.
    pub fn graph(&self) -> Result<Graph> {
        let mut nodes: Vec<GraphNode> = Vec::new();
        let mut edges: Vec<GraphEdge> = Vec::new();
        let mut by_title: HashMap<String, String> = HashMap::new();
        let mut hubs: HashMap<String, GraphNode> = HashMap::new();
        let mut hub = |id: &str, label: &str, kind: &'static str| {
            hubs.entry(id.to_string()).or_insert_with(|| GraphNode {
                id: id.to_string(),
                label: label.to_string(),
                kind,
                note_kind: None,
                status: None,
                priority: 0,
                degree: 0,
            });
        };

        let mut stmt = self.conn.prepare(
            "SELECT id, title, title_lc, kind, status, priority, source_domain, source_repo
             FROM notes WHERE status != 'archived' ORDER BY created",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            by_title.entry(r.get(2)?).or_insert_with(|| id.clone());
            if let Some(domain) = r.get::<_, Option<String>>(6)? {
                let node = format!("site:{domain}");
                hub(&node, &domain, "site");
                edges.push(GraphEdge {
                    source: id.clone(),
                    target: node,
                    kind: "site",
                });
            }
            if let Some(repo) = r.get::<_, Option<String>>(7)? {
                let name = repo.rsplit(['/', '\\']).next().unwrap_or(&repo).to_string();
                let node = format!("repo:{name}");
                hub(&node, &name, "repo");
                edges.push(GraphEdge {
                    source: id.clone(),
                    target: node,
                    kind: "repo",
                });
            }
            nodes.push(GraphNode {
                label: r.get(1)?,
                kind: "note",
                note_kind: r.get::<_, String>(3)?.parse().ok(),
                status: r.get::<_, String>(4)?.parse().ok(),
                priority: r.get(5)?,
                degree: 0,
                id,
            });
        }
        let visible: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();

        let mut stmt = self.conn.prepare("SELECT note_id, tag FROM tags")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (note, tag): (String, String) = (r.get(0)?, r.get(1)?);
            if visible.contains(&note) {
                let node = format!("tag:{tag}");
                hub(&node, &format!("#{tag}"), "tag");
                edges.push(GraphEdge {
                    source: note,
                    target: node,
                    kind: "tag",
                });
            }
        }

        let mut stmt = self.conn.prepare("SELECT src, target FROM links")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (src, target): (String, String) = (r.get(0)?, r.get(1)?);
            if !visible.contains(&src) {
                continue;
            }
            let dest = match by_title.get(&target) {
                Some(id) => id.clone(),
                None => {
                    let node = format!("missing:{target}");
                    hub(&node, &target, "missing");
                    node
                }
            };
            if dest != src {
                edges.push(GraphEdge {
                    source: src,
                    target: dest,
                    kind: "link",
                });
            }
        }

        nodes.extend(hubs.into_values());
        let mut degree: HashMap<String, u32> = HashMap::new();
        for e in &edges {
            *degree.entry(e.source.clone()).or_default() += 1;
            *degree.entry(e.target.clone()).or_default() += 1;
        }
        for node in &mut nodes {
            node.degree = degree.get(&node.id).copied().unwrap_or(0);
        }
        Ok(Graph { nodes, edges })
    }

    /// Run a query. Archived notes are hidden unless the query asks for a status.
    pub fn search(&self, q: &Query, order: Order, limit: usize) -> Result<Vec<Hit>> {
        let fts = q.fts_expr();
        let mut select = String::from(
            "SELECT n.id, n.path, n.title, n.kind, n.status, n.priority, n.created, n.updated,
                    n.source_type, n.source_domain, n.source_repo,
                    COALESCE(u.opens, 0),
                    (SELECT COUNT(*) FROM links l WHERE l.target = n.title_lc AND l.src != n.id),
                    (SELECT group_concat(t.tag, ' ') FROM tags t WHERE t.note_id = n.id),",
        );
        if fts.is_some() {
            // Column weights: id (unindexed), title, body, tags.
            select.push_str(&format!(
                " -bm25(notes_fts, 0.0, 10.0, 1.0, 5.0),
                  snippet(notes_fts, 2, '{HIGHLIGHT_START}', '{HIGHLIGHT_END}', '…', 16),
                  n.source_url, n.resurface
                 FROM notes_fts f JOIN notes n ON n.id = f.id"
            ));
        } else {
            select.push_str(" 1.0, NULL, n.source_url, n.resurface FROM notes n");
        }
        select.push_str(" LEFT JOIN usage u ON u.id = n.id WHERE 1 = 1");

        let mut w = Where {
            sql: select,
            args: Vec::new(),
        };
        if let Some(expr) = fts {
            w.and("notes_fts MATCH ?", [text(expr)]);
        }
        if let Some(kind) = q.kind {
            w.and("n.kind = ?", [text(kind.as_str())]);
        }
        match q.status {
            Some(status) => w.and("n.status = ?", [text(status.as_str())]),
            None => w.and("n.status != ?", [text(Status::Archived.as_str())]),
        }
        if let Some(today) = q.due {
            w.and(DUE_CLAUSE, due_args(today));
        }
        for tag in &q.tags {
            w.and(
                "EXISTS (SELECT 1 FROM tags t WHERE t.note_id = n.id AND t.tag = ?)",
                [text(tag.clone())],
            );
        }
        if let Some(repo) = &q.repo {
            w.and("n.source_repo LIKE ?", [text(format!("%{repo}%"))]);
        }
        match &q.from {
            Some(SourceFilter::Type(t)) => w.and("n.source_type = ?", [text(t.as_str())]),
            Some(SourceFilter::Domain(d)) => {
                w.and("n.source_domain LIKE ?", [text(format!("%{d}%"))])
            }
            None => {}
        }
        if let Some(p) = q.min_priority {
            w.and("n.priority >= ?", [Value::Integer(p.into())]);
        }
        if let Some(d) = q.before {
            w.and("n.created < ?", [text(d.to_string())]);
        }
        if let Some(d) = q.after {
            w.and("n.created >= ?", [text(d.to_string())]);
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
        w.sql.push_str(order_by);
        w.sql.push_str(" LIMIT ?");
        w.args.push(Value::Integer(candidates as i64));

        let now = Utc::now();
        let mut stmt = self.conn.prepare(&w.sql)?;
        let mut hits = stmt
            .query_map(params_from_iter(w.args), |r| {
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
                    source_url: r.get(16)?,
                    source_domain: r.get(9)?,
                    source_repo: r.get(10)?,
                    resurface: r.get::<_, Option<String>>(17)?.and_then(|d| d.parse().ok()),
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
