//! Postgres (Neon): users, sessions, each user's notes, their topic groups, the
//! day's sorting and reviewing, and their Shelf.
//!
//! Every note query is scoped by `user_id`; a user can never see another's notes.
//! Deleting a note moves it to the trash (`deleted_at`); trashed notes are purged
//! after 30 days.

use std::time::Duration;

use cairn_core::graph::{self, GraphInput};
use cairn_core::links::wikilinks;
use cairn_core::model::{HIGHLIGHT_END, HIGHLIGHT_START};
use cairn_core::note::{Frontmatter, short_id};
use cairn_core::query::{SourceFilter, Term};
use cairn_core::rank::{self, Signals};
use cairn_core::{
    Graph, Hit, Link, Note, NotePatch, NoteRef, Order, Query, Source, Stats, TagCount,
    context::domain_of, review,
};
use chrono::{DateTime, Duration as Days, NaiveDate, Utc};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgRow};
use sqlx::{PgExecutor, PgPool, Postgres, QueryBuilder, Row};

use crate::api::{ImportResult, NoteDto, NoteInput, ShelfInput, ShelfItem, Today, User};
use crate::error::{ApiError, Result};
use crate::{shelf, sync};

/// Held while the tables are set up. Any number, as long as it stays the same.
const SCHEMA_LOCK: i64 = 0x0063_6169_726e;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
    id            TEXT PRIMARY KEY,
    username      TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    device     TEXT,
    created    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions (user_id);
CREATE TABLE IF NOT EXISTS notes (
    id            TEXT PRIMARY KEY,
    user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    version       INTEGER NOT NULL DEFAULT 1,
    title         TEXT NOT NULL,
    title_lc      TEXT NOT NULL,
    body          TEXT NOT NULL,
    kind          TEXT NOT NULL,
    status        TEXT NOT NULL,
    priority      SMALLINT NOT NULL DEFAULT 0,
    tags          TEXT[] NOT NULL DEFAULT '{}',   -- written in the note's tags field
    all_tags      TEXT[] NOT NULL DEFAULT '{}',   -- plus #tags in the body; used for search
    links         TEXT[] NOT NULL DEFAULT '{}',   -- lowercased [[link]] targets
    created       TIMESTAMPTZ NOT NULL,
    updated       TIMESTAMPTZ NOT NULL,
    resurface     DATE,
    reviews       SMALLINT NOT NULL DEFAULT 0,
    source_type   TEXT NOT NULL,
    source_url    TEXT,
    source_title  TEXT,
    source_domain TEXT,
    source_repo   TEXT,
    source_branch TEXT,
    imported      TEXT,
    opens         INTEGER NOT NULL DEFAULT 0,
    deleted_at    TIMESTAMPTZ,
    search        TSVECTOR GENERATED ALWAYS AS (
        setweight(to_tsvector('english', title), 'A') ||
        setweight(to_tsvector('english', array_to_string_immutable(all_tags)), 'B') ||
        setweight(to_tsvector('english', body), 'C')
    ) STORED
);
CREATE INDEX IF NOT EXISTS notes_user_created ON notes (user_id, created DESC);
CREATE INDEX IF NOT EXISTS notes_user_title ON notes (user_id, title_lc);
CREATE INDEX IF NOT EXISTS notes_search ON notes USING GIN (search);
CREATE INDEX IF NOT EXISTS notes_links ON notes USING GIN (links);
CREATE INDEX IF NOT EXISTS notes_all_tags ON notes USING GIN (all_tags);
CREATE UNIQUE INDEX IF NOT EXISTS notes_user_imported ON notes (user_id, imported)
    WHERE imported IS NOT NULL;
CREATE TABLE IF NOT EXISTS shelf (
    id           TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    url          TEXT,
    title        TEXT,
    body         TEXT NOT NULL DEFAULT '',
    from_session TEXT,                     -- token hash of the device that added it
    from_device  TEXT,
    created      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS shelf_user ON shelf (user_id, created DESC);
CREATE TABLE IF NOT EXISTS activity (                -- one row per stone on today's cairn
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    what    TEXT NOT NULL                            -- sorted | reviewed
);
CREATE INDEX IF NOT EXISTS activity_user ON activity (user_id, at);
CREATE TABLE IF NOT EXISTS tag_groups (
    user_id  TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name     TEXT NOT NULL,
    position INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, name)
);
CREATE TABLE IF NOT EXISTS tag_group_members (       -- a topic is in at most one group
    user_id    TEXT NOT NULL,
    tag        TEXT NOT NULL,
    group_name TEXT NOT NULL,
    PRIMARY KEY (user_id, tag),
    FOREIGN KEY (user_id, group_name) REFERENCES tag_groups (user_id, name)
        ON DELETE CASCADE ON UPDATE CASCADE
);
"#;

/// `array_to_string` isn't marked immutable, so it can't feed a generated column.
/// This wrapper is (it only joins text).
const IMMUTABLE_JOIN: &str = r#"
CREATE OR REPLACE FUNCTION array_to_string_immutable(text[]) RETURNS text
    LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$ SELECT array_to_string($1, ' ') $$;
"#;

/// Columns of `notes` needed to rebuild a [`Note`].
pub(crate) const NOTE_COLUMNS: &str =
    "n.id, n.version, n.title, n.body, n.kind, n.status, n.priority,
    n.tags, n.created, n.updated, n.resurface, n.reviews, n.source_type, n.source_url,
    n.source_title, n.source_repo, n.source_branch, n.imported";

/// Columns for a search/list [`Hit`].
const HIT_COLUMNS: &str = "n.id, n.title, n.kind, n.status, n.priority, n.created, n.updated,
    n.source_type, n.source_url, n.source_domain, n.source_repo, n.resurface, n.opens, n.all_tags,
    (SELECT count(*) FROM notes o
     WHERE o.user_id = n.user_id AND o.deleted_at IS NULL
       AND n.title_lc = ANY(o.links) AND o.id <> n.id) AS backlinks";

pub struct Db {
    pub(crate) pool: PgPool,
}

fn parse_or_default<T: std::str::FromStr + Default>(s: String) -> T {
    s.parse().unwrap_or_default()
}

pub(crate) fn note_from_row(r: &PgRow) -> (Note, i32) {
    let meta = Frontmatter {
        id: r.get("id"),
        title: r.get("title"),
        kind: parse_or_default(r.get("kind")),
        status: parse_or_default(r.get("status")),
        priority: r.get::<i16, _>("priority").clamp(0, 3) as u8,
        tags: r.get("tags"),
        source: Source {
            kind: parse_or_default(r.get("source_type")),
            url: r.get("source_url"),
            title: r.get("source_title"),
            repo: r.get("source_repo"),
            branch: r.get("source_branch"),
        },
        created: r.get("created"),
        updated: r.get("updated"),
        resurface: r.get("resurface"),
        reviews: r.get::<i16, _>("reviews").clamp(0, 255) as u8,
        imported: r.get("imported"),
        extra: Default::default(),
    };
    let body = r.get("body");
    (Note { meta, body }, r.get("version"))
}

fn hit_from_row(r: &PgRow, now: DateTime<Utc>) -> Hit {
    let id: String = r.get("id");
    let updated: DateTime<Utc> = r.get("updated");
    let mut hit = Hit {
        short_id: short_id(&id),
        id,
        title: r.get("title"),
        kind: parse_or_default(r.get("kind")),
        status: parse_or_default(r.get("status")),
        priority: r.get::<i16, _>("priority").clamp(0, 3) as u8,
        tags: r.get("all_tags"),
        created: r.get("created"),
        updated,
        source_type: parse_or_default(r.get("source_type")),
        source_url: r.get("source_url"),
        source_domain: r.get("source_domain"),
        source_repo: r.get("source_repo"),
        resurface: r.get("resurface"),
        opens: r.get::<i32, _>("opens").max(0) as u32,
        backlinks: r.get::<i64, _>("backlinks").max(0) as u32,
        score: 0.0,
        snippet: r.try_get("snippet").ok().flatten(),
        deleted_at: r.try_get("deleted_at").ok().flatten(),
    };
    let relevance: f32 = r.try_get("relevance").unwrap_or(1.0);
    hit.score = rank::score(&Signals {
        relevance: f64::from(relevance),
        priority: hit.priority,
        age_days: (now - updated).num_seconds() as f64 / 86_400.0,
        opens: hit.opens,
        backlinks: hit.backlinks,
    });
    hit
}

/// Turn the query's text into a Postgres `to_tsquery` expression. Words match by
/// prefix. Only letters and digits get through, so input can't break the syntax.
fn tsquery(q: &Query) -> Option<String> {
    fn tokens(s: &str) -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(str::to_lowercase)
            .collect()
    }
    let mut positive = Vec::new();
    let mut negative = Vec::new();
    for term in &q.terms {
        match term {
            Term::Word(w) => positive.extend(tokens(w).into_iter().map(|t| format!("{t}:*"))),
            Term::Phrase(p) => {
                let t = tokens(p);
                if !t.is_empty() {
                    positive.push(format!("({})", t.join(" <-> ")));
                }
            }
            Term::Not(n) => negative.extend(tokens(n).into_iter().map(|t| format!("!{t}"))),
        }
    }
    if positive.is_empty() {
        return None;
    }
    positive.extend(negative);
    Some(positive.join(" & "))
}

fn due_cutoff(today: NaiveDate) -> NaiveDate {
    today - Days::days(review::INTERVALS[0] - 1)
}

/// Write every column of a note (insert, or full update of the same user's note).
pub(crate) async fn save<'e>(
    exec: impl PgExecutor<'e>,
    user_id: &str,
    note: &Note,
    version: i32,
) -> Result<()> {
    let m = &note.meta;
    let all_tags = note.all_tags();
    let links: Vec<String> = wikilinks(&note.body)
        .iter()
        .map(|l| l.to_lowercase())
        .collect();
    let done = sqlx::query(
        "INSERT INTO notes (id, user_id, version, title, title_lc, body, kind, status, priority,
                            tags, all_tags, links, created, updated, resurface, reviews,
                            source_type, source_url, source_title, source_domain, source_repo,
                            source_branch, imported)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                 $17, $18, $19, $20, $21, $22, $23)
         ON CONFLICT (id) DO UPDATE SET
            version = EXCLUDED.version, title = EXCLUDED.title, title_lc = EXCLUDED.title_lc,
            body = EXCLUDED.body, kind = EXCLUDED.kind, status = EXCLUDED.status,
            priority = EXCLUDED.priority, tags = EXCLUDED.tags, all_tags = EXCLUDED.all_tags,
            links = EXCLUDED.links, updated = EXCLUDED.updated, resurface = EXCLUDED.resurface,
            reviews = EXCLUDED.reviews, source_type = EXCLUDED.source_type,
            source_url = EXCLUDED.source_url, source_title = EXCLUDED.source_title,
            source_domain = EXCLUDED.source_domain, source_repo = EXCLUDED.source_repo,
            source_branch = EXCLUDED.source_branch
         WHERE notes.user_id = EXCLUDED.user_id",
    )
    .bind(&m.id)
    .bind(user_id)
    .bind(version)
    .bind(&m.title)
    .bind(m.title.to_lowercase())
    .bind(&note.body)
    .bind(m.kind.as_str())
    .bind(m.status.as_str())
    .bind(i16::from(m.priority))
    .bind(&m.tags)
    .bind(&all_tags)
    .bind(&links)
    .bind(m.created)
    .bind(m.updated)
    .bind(m.resurface)
    .bind(i16::from(m.reviews))
    .bind(m.source.kind.as_str())
    .bind(&m.source.url)
    .bind(&m.source.title)
    .bind(m.source.url.as_deref().and_then(domain_of))
    .bind(&m.source.repo)
    .bind(&m.source.branch)
    .bind(&m.imported)
    .execute(exec)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::Conflict("that note id is taken".into()));
    }
    Ok(())
}

/// Neon's pooled endpoint (`…-pooler.…`) runs in transaction mode, which mixes up
/// concurrent queries' prepared statements. Use the direct endpoint instead: the
/// same host without `-pooler`.
pub fn direct_url(url: &str) -> String {
    match url.find("-pooler.") {
        Some(_) if url.contains(".neon.tech") => {
            tracing::info!("using Neon's direct endpoint instead of the pooled one");
            url.replacen("-pooler.", ".", 1)
        }
        _ => url.to_string(),
    }
}

impl Db {
    /// Connect and create or update the schema. A Neon pooled URL is switched to
    /// the direct endpoint (see [`direct_url`]).
    pub async fn connect(url: &str) -> Result<Db> {
        let url = direct_url(url);
        let options: PgConnectOptions = url
            .parse()
            .map_err(|e| ApiError::Internal(format!("bad DATABASE_URL: {e}")))?;
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(30))
            .connect_with(options.statement_cache_capacity(0))
            .await?;
        // One server at a time: Postgres refuses to redefine the same function twice
        // at once, and two can start together during a deploy. All or nothing, too.
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(SCHEMA_LOCK)
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql(IMMUTABLE_JOIN).execute(&mut *tx).await?;
        sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
        sqlx::raw_sql(sync::SCHEMA).execute(&mut *tx).await?;
        tx.commit().await?;
        let db = Db { pool };
        db.cleanup().await?;
        Ok(db)
    }

    /// Purge notes trashed over 30 days ago, sessions unused for 180 days,
    /// Shelf items older than a week and the day counts from before yesterday.
    pub async fn cleanup(&self) -> Result<()> {
        sqlx::query("DELETE FROM activity WHERE at < now() - interval '3 days'")
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM shelf WHERE created < now() - make_interval(days => $1)")
            .bind(shelf::KEEP_DAYS)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM applied_changes WHERE at < now() - make_interval(days => $1)")
            .bind(sync::REMEMBER_DAYS)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM notes WHERE deleted_at < now() - interval '30 days'")
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM sessions WHERE last_used < now() - interval '180 days'")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // ------------------------------------------------------------ accounts

    pub async fn user_exists(&self, username: &str) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE username = $1)")
                .bind(username)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub async fn create_user(&self, username: &str, password_hash: &str) -> Result<User> {
        let id = ulid::Ulid::generate().to_string();
        let done = sqlx::query(
            "INSERT INTO users (id, username, password_hash) VALUES ($1, $2, $3)
             ON CONFLICT (username) DO NOTHING",
        )
        .bind(&id)
        .bind(username)
        .bind(password_hash)
        .execute(&self.pool)
        .await?;
        if done.rows_affected() == 0 {
            return Err(ApiError::Conflict(format!("'{username}' is already taken")));
        }
        Ok(User {
            id,
            username: username.to_string(),
        })
    }

    /// The user and their password hash.
    pub async fn find_user(&self, username: &str) -> Result<Option<(User, String)>> {
        let row = sqlx::query("SELECT id, username, password_hash FROM users WHERE username = $1")
            .bind(username)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| {
            (
                User {
                    id: r.get(0),
                    username: r.get(1),
                },
                r.get(2),
            )
        }))
    }

    pub async fn password_hash(&self, user_id: &str) -> Result<String> {
        Ok(
            sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub async fn set_password(&self, user_id: &str, password_hash: &str) -> Result<()> {
        sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
            .bind(user_id)
            .bind(password_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Delete a user and everything they own.
    pub async fn delete_user(&self, user_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn create_session(
        &self,
        user_id: &str,
        token_hash: &str,
        device: Option<&str>,
    ) -> Result<()> {
        sqlx::query("INSERT INTO sessions (token_hash, user_id, device) VALUES ($1, $2, $3)")
            .bind(token_hash)
            .bind(user_id)
            .bind(device.map(|d| d.chars().take(100).collect::<String>()))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The user a session token belongs to and the device it was made on,
    /// refreshing `last_used` now and then.
    pub async fn session_user(&self, token_hash: &str) -> Result<Option<(User, Option<String>)>> {
        let row = sqlx::query(
            "WITH touched AS (
                 UPDATE sessions SET last_used = now()
                 WHERE token_hash = $1 AND last_used < now() - interval '10 minutes'
             )
             SELECT u.id, u.username, s.device FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| {
            let user = User {
                id: r.get(0),
                username: r.get(1),
            };
            (user, r.get(2))
        }))
    }

    pub async fn delete_session(&self, token_hash: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(token_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Sign out every device except the current one (after a password change).
    pub async fn delete_other_sessions(&self, user_id: &str, keep_hash: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
            .bind(user_id)
            .bind(keep_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // --------------------------------------------------------------- notes

    async fn dto(&self, user_id: &str, note: Note, version: i32) -> Result<NoteDto> {
        let backlinks = sqlx::query(
            "SELECT id, title FROM notes
             WHERE user_id = $1 AND deleted_at IS NULL AND $2 = ANY(links) AND id <> $3
             ORDER BY created DESC",
        )
        .bind(user_id)
        .bind(note.meta.title.to_lowercase())
        .bind(&note.meta.id)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| NoteRef {
            id: r.get(0),
            title: r.get(1),
        })
        .collect();
        let mut links = Vec::new();
        for target in note.links() {
            let id: Option<String> = sqlx::query_scalar(
                "SELECT id FROM notes WHERE user_id = $1 AND deleted_at IS NULL AND title_lc = $2
                 ORDER BY created LIMIT 1",
            )
            .bind(user_id)
            .bind(target.to_lowercase())
            .fetch_optional(&self.pool)
            .await?;
            links.push(Link { target, id });
        }
        Ok(NoteDto {
            id: note.meta.id.clone(),
            short_id: note.short_id(),
            version,
            meta: note.meta,
            body: note.body,
            backlinks,
            links,
        })
    }

    pub async fn get(&self, user_id: &str, id: &str) -> Result<NoteDto> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTE_COLUMNS} FROM notes n
             WHERE n.user_id = $1 AND n.id = $2 AND n.deleted_at IS NULL"
        )))
        .bind(user_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| ApiError::NotFound(id.to_string()))?;
        let (note, version) = note_from_row(&row);
        self.dto(user_id, note, version).await
    }

    /// Find a note by the end of its id (the 6-character short id) or its full id.
    pub async fn resolve(&self, user_id: &str, fragment: &str) -> Result<String> {
        let fragment = fragment.trim().to_uppercase();
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM notes WHERE user_id = $1 AND deleted_at IS NULL
               AND (id = $2 OR id LIKE '%' || $2) LIMIT 2",
        )
        .bind(user_id)
        .bind(&fragment)
        .fetch_all(&self.pool)
        .await?;
        match ids.as_slice() {
            [id] => Ok(id.clone()),
            [] => Err(ApiError::NotFound(fragment.to_lowercase())),
            _ => Err(ApiError::BadRequest(format!(
                "'{}' matches several notes; use more of the id",
                fragment.to_lowercase()
            ))),
        }
    }

    pub async fn create(&self, user_id: &str, input: NoteInput) -> Result<NoteDto> {
        let given = input.id.clone();
        let note = input.into_note();
        let mut tx = self.begin_for(user_id).await?;
        // Sent before, and only the answer got lost: it's saved already.
        if given.as_deref() == Some(note.meta.id.as_str()) {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT {NOTE_COLUMNS} FROM notes n WHERE n.user_id = $1 AND n.id = $2"
            )))
            .bind(user_id)
            .bind(&note.meta.id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(row) = row {
                drop(tx);
                let (note, version) = note_from_row(&row);
                return self.dto(user_id, note, version).await;
            }
        }
        save(&mut *tx, user_id, &note, 1).await?;
        tx.commit().await?;
        self.dto(user_id, note, 1).await
    }

    /// Store many notes at once; ones whose `imported` key is already there are skipped.
    pub async fn import(&self, user_id: &str, inputs: Vec<NoteInput>) -> Result<ImportResult> {
        let mut tx = self.begin_for(user_id).await?;
        let (mut imported, mut skipped) = (0, 0);
        for input in inputs {
            if input.is_empty() {
                continue;
            }
            if let Some(key) = &input.imported {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM notes WHERE user_id = $1 AND imported = $2)",
                )
                .bind(user_id)
                .bind(key)
                .fetch_one(&mut *tx)
                .await?;
                if exists {
                    skipped += 1;
                    continue;
                }
            }
            save(&mut *tx, user_id, &input.into_note(), 1).await?;
            imported += 1;
        }
        tx.commit().await?;
        Ok(ImportResult { imported, skipped })
    }

    /// Load, change and save a note in one transaction. With `expected_version`,
    /// refuses if someone changed the note in the meantime.
    pub async fn modify(
        &self,
        user_id: &str,
        id: &str,
        expected_version: Option<i32>,
        edit: impl FnOnce(&mut Note) + Send,
    ) -> Result<NoteDto> {
        let mut tx = self.begin_for(user_id).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTE_COLUMNS} FROM notes n
             WHERE n.user_id = $1 AND n.id = $2 AND n.deleted_at IS NULL FOR UPDATE"
        )))
        .bind(user_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ApiError::NotFound(id.to_string()))?;
        let (mut note, version) = note_from_row(&row);
        if expected_version.is_some_and(|v| v != version) {
            return Err(ApiError::Conflict(
                "this note was changed somewhere else; reload it first".into(),
            ));
        }
        let before = note.clone();
        edit(&mut note);
        let mut version = version;
        if note != before {
            note.meta.updated = cairn_core::note::now();
            version += 1;
            save(&mut *tx, user_id, &note, version).await?;
            if let Some(stone) = review::stone(&before, &note, review::today()) {
                sqlx::query("INSERT INTO activity (user_id, what) VALUES ($1, $2)")
                    .bind(user_id)
                    .bind(stone.as_str())
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        self.dto(user_id, note, version).await
    }

    pub async fn update(
        &self,
        user_id: &str,
        id: &str,
        patch: NotePatch,
        version: Option<i32>,
    ) -> Result<NoteDto> {
        self.modify(user_id, id, version, move |n| patch.apply(n))
            .await
    }

    pub async fn snooze(&self, user_id: &str, id: &str, days: Option<i64>) -> Result<NoteDto> {
        self.modify(user_id, id, None, move |n| review::snooze(n, days))
            .await
    }

    /// Move to the trash.
    pub async fn trash(&self, user_id: &str, id: &str) -> Result<()> {
        let mut tx = self.begin_for(user_id).await?;
        let done = sqlx::query(
            "UPDATE notes SET deleted_at = now() WHERE user_id = $1 AND id = $2 AND deleted_at IS NULL",
        )
        .bind(user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if done.rows_affected() == 0 {
            return Err(ApiError::NotFound(id.to_string()));
        }
        Ok(())
    }

    /// Take a note back out of the trash.
    pub async fn restore(&self, user_id: &str, id: &str) -> Result<NoteDto> {
        let mut tx = self.begin_for(user_id).await?;
        let done = sqlx::query(
            "UPDATE notes SET deleted_at = NULL WHERE user_id = $1 AND id = $2 AND deleted_at IS NOT NULL",
        )
        .bind(user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if done.rows_affected() == 0 {
            return Err(ApiError::NotFound(id.to_string()));
        }
        self.get(user_id, id).await
    }

    /// Notes in the trash, most recently deleted first.
    pub async fn trashed(&self, user_id: &str) -> Result<Vec<Hit>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {HIT_COLUMNS}, n.deleted_at FROM notes n
             WHERE n.user_id = $1 AND n.deleted_at IS NOT NULL
             ORDER BY n.deleted_at DESC LIMIT 1000"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        let now = Utc::now();
        Ok(rows.iter().map(|r| hit_from_row(r, now)).collect())
    }

    /// Delete a note in the trash for good.
    pub async fn purge(&self, user_id: &str, id: &str) -> Result<()> {
        let mut tx = self.begin_for(user_id).await?;
        let done = sqlx::query(
            "DELETE FROM notes WHERE user_id = $1 AND id = $2 AND deleted_at IS NOT NULL",
        )
        .bind(user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if done.rows_affected() == 0 {
            return Err(ApiError::NotFound(id.to_string()));
        }
        Ok(())
    }

    /// Delete everything in the trash for good. Returns how many notes went.
    pub async fn empty_trash(&self, user_id: &str) -> Result<u64> {
        let mut tx = self.begin_for(user_id).await?;
        let done = sqlx::query("DELETE FROM notes WHERE user_id = $1 AND deleted_at IS NOT NULL")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(done.rows_affected())
    }

    pub async fn record_open(&self, user_id: &str, id: &str) -> Result<()> {
        let mut tx = self.begin_for(user_id).await?;
        sqlx::query("UPDATE notes SET opens = opens + 1 WHERE user_id = $1 AND id = $2")
            .bind(user_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn search(
        &self,
        user_id: &str,
        q: Query,
        order: Order,
        limit: usize,
    ) -> Result<Vec<Hit>> {
        let ts = tsquery(&q);
        let mut b: QueryBuilder<Postgres> = QueryBuilder::new("SELECT ");
        b.push(HIT_COLUMNS);
        if let Some(ts) = &ts {
            b.push(", ts_rank_cd(n.search, to_tsquery('english', ")
                .push_bind(ts.clone())
                .push(")) * 10 AS relevance, ts_headline('english', n.body, to_tsquery('english', ")
                .push_bind(ts.clone())
                .push("), ")
                .push_bind(format!(
                    "StartSel={HIGHLIGHT_START}, StopSel={HIGHLIGHT_END}, MaxWords=24, MinWords=10, MaxFragments=1"
                ))
                .push(") AS snippet");
        }
        b.push(" FROM notes n WHERE n.deleted_at IS NULL AND n.user_id = ")
            .push_bind(user_id.to_string());
        if let Some(ts) = &ts {
            b.push(" AND n.search @@ to_tsquery('english', ")
                .push_bind(ts.clone())
                .push(")");
        }
        if let Some(kind) = q.kind {
            b.push(" AND n.kind = ").push_bind(kind.as_str());
        }
        match q.status {
            Some(s) => b.push(" AND n.status = ").push_bind(s.as_str()),
            None => b.push(" AND n.status <> 'archived'"),
        };
        if let Some(today) = q.due {
            b.push(" AND n.status IN ('inbox', 'active') AND ((n.resurface IS NOT NULL AND n.resurface <= ")
                .push_bind(today)
                .push(") OR (n.resurface IS NULL AND n.status = 'inbox' AND n.created < ")
                .push_bind(due_cutoff(today))
                .push("))");
        }
        for tag in &q.tags {
            b.push(" AND ")
                .push_bind(tag.clone())
                .push(" = ANY(n.all_tags)");
        }
        if let Some(slug) = &q.group {
            b.push(
                " AND n.tags && ARRAY(SELECT m.tag FROM tag_group_members m
                   WHERE m.user_id = n.user_id
                     AND lower(regexp_replace(trim(m.group_name), '\\s+', '-', 'g')) = ",
            )
            .push_bind(slug.clone())
            .push(")");
        }
        if let Some(repo) = &q.repo {
            b.push(" AND n.source_repo ILIKE ")
                .push_bind(format!("%{repo}%"));
        }
        match &q.from {
            Some(SourceFilter::Type(t)) => {
                b.push(" AND n.source_type = ").push_bind(t.as_str());
            }
            Some(SourceFilter::Domain(d)) => {
                b.push(" AND n.source_domain ILIKE ")
                    .push_bind(format!("%{d}%"));
            }
            None => {}
        }
        if let Some(p) = q.min_priority {
            b.push(" AND n.priority >= ").push_bind(i16::from(p));
        }
        if let Some(d) = q.before {
            b.push(" AND n.created < ").push_bind(d);
        }
        if let Some(d) = q.after {
            b.push(" AND n.created >= ").push_bind(d);
        }
        let candidates = match order {
            Order::Recent => limit,
            Order::Score => limit.max(500),
        };
        if ts.is_some() && order == Order::Score {
            b.push(" ORDER BY relevance DESC");
        } else {
            b.push(" ORDER BY n.created DESC, n.id DESC");
        }
        b.push(" LIMIT ").push_bind(candidates as i64);

        let now = Utc::now();
        let rows = b.build().fetch_all(&self.pool).await?;
        let mut hits: Vec<Hit> = rows.iter().map(|r| hit_from_row(r, now)).collect();
        if order == Order::Score {
            hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        }
        hits.truncate(limit);
        Ok(hits)
    }

    /// Notes due for review today, most important first.
    pub async fn due(&self, user_id: &str, limit: usize) -> Result<Vec<Hit>> {
        let q = Query {
            due: Some(review::today()),
            ..Query::default()
        };
        self.search(user_id, q, Order::Score, limit).await
    }

    pub async fn graph(&self, user_id: &str) -> Result<Graph> {
        let rows = sqlx::query(
            "SELECT id, title, kind, status, priority, source_domain, source_repo, all_tags, links
             FROM notes WHERE user_id = $1 AND deleted_at IS NULL AND status <> 'archived'
             ORDER BY created, id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        let inputs = rows
            .iter()
            .map(|r| GraphInput {
                id: r.get("id"),
                title: r.get("title"),
                kind: parse_or_default(r.get("kind")),
                status: parse_or_default(r.get("status")),
                priority: r.get::<i16, _>("priority").clamp(0, 3) as u8,
                domain: r.get("source_domain"),
                repo: r.get("source_repo"),
                tags: r.get("all_tags"),
                links: r.get("links"),
            })
            .collect();
        Ok(graph::build(inputs))
    }

    pub async fn tags(&self, user_id: &str) -> Result<Vec<TagCount>> {
        let rows = sqlx::query(
            "SELECT t, count(*)::int FROM notes, unnest(all_tags) AS t
             WHERE user_id = $1 AND deleted_at IS NULL AND status <> 'archived'
             GROUP BY t ORDER BY 2 DESC, 1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| TagCount {
                tag: r.get(0),
                count: r.get::<i32, _>(1).max(0) as u32,
            })
            .collect())
    }

    /// Notes sorted and reviewed since midnight where the person is.
    /// `utc_offset_min`: minutes to add to UTC for their local time (UTC+6 is 360).
    pub async fn today(&self, user_id: &str, utc_offset_min: i32) -> Result<Today> {
        let r = sqlx::query(
            "SELECT count(*) FILTER (WHERE what = 'sorted'),
                    count(*) FILTER (WHERE what = 'reviewed')
             FROM activity
             WHERE user_id = $1 AND at >= (
                 date_trunc('day', (now() AT TIME ZONE 'UTC') + make_interval(mins => $2))
                 - make_interval(mins => $2)) AT TIME ZONE 'UTC'",
        )
        .bind(user_id)
        .bind(utc_offset_min)
        .fetch_one(&self.pool)
        .await?;
        Ok(Today {
            sorted: r.get::<i64, _>(0) as u64,
            reviewed: r.get::<i64, _>(1) as u64,
        })
    }

    pub async fn stats(&self, user_id: &str) -> Result<Stats> {
        let today = review::today();
        let r = sqlx::query(
            "SELECT count(*) FILTER (WHERE deleted_at IS NULL),
                    count(*) FILTER (WHERE deleted_at IS NULL AND status = 'inbox'),
                    count(*) FILTER (WHERE deleted_at IS NULL AND status IN ('inbox', 'active') AND (
                        (resurface IS NOT NULL AND resurface <= $2) OR
                        (resurface IS NULL AND status = 'inbox' AND created < $3))),
                    count(*) FILTER (WHERE deleted_at IS NOT NULL)
             FROM notes WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(today)
        .bind(due_cutoff(today))
        .fetch_one(&self.pool)
        .await?;
        let study: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM points
             WHERE user_id = $1 AND status = 'open' AND (due IS NULL OR due <= $2)",
        )
        .bind(user_id)
        .bind(today)
        .fetch_one(&self.pool)
        .await?;
        Ok(Stats {
            study: study as u64,
            notes: r.get::<i64, _>(0) as u64,
            inbox: r.get::<i64, _>(1) as u64,
            due: r.get::<i64, _>(2) as u64,
            trash: r.get::<i64, _>(3) as u64,
        })
    }

    // --------------------------------------------------------------- shelf

    /// Put an item on the user's Shelf. Already checked by the caller.
    pub async fn shelve(
        &self,
        user_id: &str,
        input: ShelfInput,
        session: &str,
        device: Option<&str>,
    ) -> Result<ShelfItem> {
        let id = ulid::Ulid::generate().to_string();
        let mut tx = self.begin_for(user_id).await?;
        let item = shelve(&mut tx, user_id, &id, input, session, device).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// The user's Shelf, newest first. `session` marks the items added from it.
    pub async fn shelf(&self, user_id: &str, session: &str) -> Result<Vec<ShelfItem>> {
        let rows = sqlx::query(
            "SELECT id, url, title, body, from_device, from_session = $2 AS mine, created
             FROM shelf
             WHERE user_id = $1 AND created > now() - make_interval(days => $3)
             ORDER BY created DESC",
        )
        .bind(user_id)
        .bind(session)
        .bind(shelf::KEEP_DAYS)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(shelf_item_from_row).collect())
    }

    /// Take an item off the Shelf. Returns whether it was still there.
    pub async fn unshelve(&self, user_id: &str, id: &str) -> Result<bool> {
        let done = sqlx::query("DELETE FROM shelf WHERE user_id = $1 AND id = $2")
            .bind(user_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Every note (including archived), for export.
    pub async fn export(&self, user_id: &str) -> Result<Vec<NoteDto>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTE_COLUMNS} FROM notes n WHERE n.user_id = $1 AND n.deleted_at IS NULL
             ORDER BY n.created"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| {
                let (note, version) = note_from_row(r);
                NoteDto {
                    id: note.meta.id.clone(),
                    short_id: note.short_id(),
                    version,
                    meta: note.meta,
                    body: note.body,
                    backlinks: Vec::new(),
                    links: Vec::new(),
                }
            })
            .collect())
    }
}

/// Put an item on the Shelf under the given id. One already there stays as it is.
pub(crate) async fn shelve(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    user_id: &str,
    id: &str,
    input: ShelfInput,
    session: &str,
    device: Option<&str>,
) -> Result<ShelfItem> {
    let row = sqlx::query(
        "INSERT INTO shelf (id, user_id, url, title, body, from_session, from_device)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (id) DO UPDATE SET id = shelf.id WHERE shelf.user_id = EXCLUDED.user_id
         RETURNING id, url, title, body, from_device, true AS mine, created",
    )
    .bind(id)
    .bind(user_id)
    .bind(input.url)
    .bind(input.title)
    .bind(input.text.unwrap_or_default())
    .bind(session)
    .bind(device)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| ApiError::Conflict("that id is taken".into()))?;
    sqlx::query(
        "DELETE FROM shelf WHERE user_id = $1 AND id NOT IN (
             SELECT id FROM shelf WHERE user_id = $1 ORDER BY created DESC LIMIT $2)",
    )
    .bind(user_id)
    .bind(shelf::MAX_ITEMS)
    .execute(&mut **tx)
    .await?;
    Ok(shelf_item_from_row(&row))
}

fn shelf_item_from_row(r: &PgRow) -> ShelfItem {
    ShelfItem {
        id: r.get("id"),
        url: r.get("url"),
        title: r.get("title"),
        text: r.get("body"),
        from: r.get("from_device"),
        mine: r.get::<Option<bool>, _>("mine").unwrap_or(false),
        created: r.get("created"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neon_pooled_url_becomes_direct() {
        assert_eq!(
            direct_url(
                "postgresql://u:p@ep-x-123-pooler.eu-central-1.aws.neon.tech/db?sslmode=require"
            ),
            "postgresql://u:p@ep-x-123.eu-central-1.aws.neon.tech/db?sslmode=require"
        );
        assert_eq!(
            direct_url("postgres://localhost/db"),
            "postgres://localhost/db"
        );
    }

    #[test]
    fn tsquery_is_safe_and_prefixed() {
        let q = Query::parse(r#"borr check "two words" -unsafe it's:x & | ! ("#).unwrap();
        assert_eq!(
            tsquery(&q).unwrap(),
            "borr:* & check:* & (two <-> words) & it:* & s:* & x:* & !unsafe"
        );
        assert_eq!(tsquery(&Query::parse("-only").unwrap()), None);
    }
}
