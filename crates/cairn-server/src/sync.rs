//! Keeping devices' copies the same as the database.
//!
//! Every write to a note or a point gets the next number for its owner, set by a
//! database trigger, so no code path can forget it. The number lives in the
//! owner's `users` row; taking it locks that row until the transaction ends, so
//! numbers become visible in order and "everything after N" never skips one.
//! For the same reason every transaction that writes notes or points locks that
//! row first ([`Db::begin_for`]): two of them can wait for each other but never
//! deadlock.

use cairn_core::changes::{Change, Op};
use cairn_core::library::PointView;
use cairn_core::note::{self, is_id};
use cairn_core::points::{NewPoint, Point, PointStatus, guess_subject};
use cairn_core::review;
use cairn_core::sync::{
    ChangeResult, Delta, GroupTags, Outcome, StoredNote, StoredPoint, apply_to_note, apply_to_point,
};
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgExecutor, Postgres, Row, Transaction};

use crate::api::ShelfInput;
use crate::db::{Db, NOTE_COLUMNS, note_from_row, save};
use crate::error::{ApiError, Result};
use crate::shelf;

/// Added to the schema in `db.rs`; safe to run on every start.
pub(crate) const SCHEMA: &str = r#"
ALTER TABLE users ADD COLUMN IF NOT EXISTS seq BIGINT NOT NULL DEFAULT 0;
ALTER TABLE notes ADD COLUMN IF NOT EXISTS seq BIGINT NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS notes_user_seq ON notes (user_id, seq);
CREATE TABLE IF NOT EXISTS points (                  -- things to study later
    id           TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body         TEXT NOT NULL DEFAULT '',
    quote        TEXT,
    subject      TEXT,
    source_title TEXT,
    source_url   TEXT,
    status       TEXT NOT NULL DEFAULT 'open',       -- open | done
    due          DATE,
    reviews      SMALLINT NOT NULL DEFAULT 0,
    note_id      TEXT,                               -- the note with its answer
    created      TIMESTAMPTZ NOT NULL,
    updated      TIMESTAMPTZ NOT NULL,
    seq          BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS points_user_seq ON points (user_id, seq);
CREATE TABLE IF NOT EXISTS gone (                    -- notes and points deleted for good
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    id      TEXT NOT NULL,
    seq     BIGINT NOT NULL,
    PRIMARY KEY (user_id, id)
);
CREATE TABLE IF NOT EXISTS applied_changes (         -- so a change sent twice counts once
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    id      TEXT NOT NULL,
    outcome TEXT NOT NULL,
    at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, id)
);
CREATE OR REPLACE FUNCTION cairn_number() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE users SET seq = seq + 1 WHERE id = NEW.user_id RETURNING seq INTO NEW.seq;
    RETURN NEW;
END $$;
CREATE OR REPLACE FUNCTION cairn_gone() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE n BIGINT;
BEGIN
    UPDATE users SET seq = seq + 1 WHERE id = OLD.user_id RETURNING seq INTO n;
    IF n IS NOT NULL THEN  -- NULL when the whole account is being deleted
        INSERT INTO gone (user_id, id, seq) VALUES (OLD.user_id, OLD.id, n)
        ON CONFLICT (user_id, id) DO UPDATE SET seq = EXCLUDED.seq;
    END IF;
    RETURN NULL;
END $$;
CREATE OR REPLACE TRIGGER notes_number BEFORE INSERT OR UPDATE ON notes
    FOR EACH ROW EXECUTE FUNCTION cairn_number();
CREATE OR REPLACE TRIGGER notes_gone AFTER DELETE ON notes
    FOR EACH ROW EXECUTE FUNCTION cairn_gone();
CREATE OR REPLACE TRIGGER points_number BEFORE INSERT OR UPDATE ON points
    FOR EACH ROW EXECUTE FUNCTION cairn_number();
CREATE OR REPLACE TRIGGER points_gone AFTER DELETE ON points
    FOR EACH ROW EXECUTE FUNCTION cairn_gone();
"#;

/// How long a change's id is remembered. A device would have to send a change, miss
/// the answer, and stay offline this long before it could count twice.
pub(crate) const REMEMBER_DAYS: i32 = 90;

/// At most this many changes per request.
pub const MAX_CHANGES: usize = 500;

const POINT_COLUMNS: &str = "id, body, quote, subject, source_title, source_url, status, due,
    reviews, note_id, created, updated, seq";

fn point_from_row(r: &PgRow) -> StoredPoint {
    StoredPoint {
        point: Point {
            id: r.get("id"),
            text: r.get("body"),
            quote: r.get("quote"),
            subject: r.get("subject"),
            source: r.get("source_title"),
            url: r.get("source_url"),
            status: PointStatus::from_text(r.get("status")),
            due: r.get("due"),
            reviews: r.get::<i16, _>("reviews").clamp(0, 255) as u8,
            note_id: r.get("note_id"),
            created: r.get("created"),
            updated: r.get("updated"),
        },
        seq: r.get("seq"),
    }
}

fn stored_from_row(r: &PgRow) -> StoredNote {
    let (note, version) = note_from_row(r);
    StoredNote {
        note,
        version,
        opens: r.get::<i32, _>("opens").max(0) as u32,
        deleted_at: r.get("deleted_at"),
        seq: r.get("seq"),
    }
}

fn outcome_text(o: Outcome) -> &'static str {
    match o {
        Outcome::Done => "done",
        Outcome::Clash => "clash",
        Outcome::Gone => "gone",
        Outcome::Refused => "refused",
    }
}

fn outcome_from(s: &str) -> Outcome {
    match s {
        "clash" => Outcome::Clash,
        "gone" => Outcome::Gone,
        "refused" => Outcome::Refused,
        _ => Outcome::Done,
    }
}

/// Whether the database turned the data itself down (say, a character it can't
/// store), so sending it again can't help.
fn is_bad_data(e: &ApiError) -> bool {
    let ApiError::Database(sqlx::Error::Database(e)) = e else {
        return false;
    };
    e.code()
        .is_some_and(|c| c.starts_with("22") || c.starts_with("23"))
}

async fn count_stone(
    exec: impl PgExecutor<'_>,
    user_id: &str,
    what: review::Stone,
    at: DateTime<Utc>,
) -> Result<()> {
    sqlx::query("INSERT INTO activity (user_id, what, at) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind(what.as_str())
        .bind(at)
        .execute(exec)
        .await?;
    Ok(())
}

impl Db {
    /// Start a transaction that will write this person's notes or points.
    pub(crate) async fn begin_for(&self, user_id: &str) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// Everything that changed after number `since`, or everything there is.
    pub async fn changes_since(&self, user_id: &str, since: Option<i64>) -> Result<Delta> {
        // The number first: anything written while the rest is read has a higher one
        // and comes (again) next time.
        let seq: i64 = sqlx::query_scalar("SELECT seq FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&self.pool)
            .await?;
        // A device ahead of the server has another database's numbers.
        let since = since.filter(|s| *s <= seq);
        let after = since.unwrap_or(-1);
        let notes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTE_COLUMNS}, n.opens, n.deleted_at, n.seq FROM notes n
             WHERE n.user_id = $1 AND n.seq > $2"
        )))
        .bind(user_id)
        .bind(after)
        .fetch_all(&self.pool)
        .await?;
        let points = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {POINT_COLUMNS} FROM points WHERE user_id = $1 AND seq > $2"
        )))
        .bind(user_id)
        .bind(after)
        .fetch_all(&self.pool)
        .await?;
        let gone = match since {
            None => Vec::new(),
            Some(s) => {
                sqlx::query_scalar("SELECT id FROM gone WHERE user_id = $1 AND seq > $2")
                    .bind(user_id)
                    .bind(s)
                    .fetch_all(&self.pool)
                    .await?
            }
        };
        Ok(Delta {
            seq,
            rev: 0,
            full: since.is_none(),
            notes: notes.iter().map(stored_from_row).collect(),
            points: points.iter().map(point_from_row).collect(),
            gone,
            groups: self.group_tags(user_id).await?,
        })
    }

    /// The topic groups, in order, with the topics in each.
    async fn group_tags(&self, user_id: &str) -> Result<Vec<GroupTags>> {
        let rows = sqlx::query(
            "SELECT g.name, coalesce(array_agg(m.tag ORDER BY m.tag)
                                     FILTER (WHERE m.tag IS NOT NULL), '{}') AS tags
             FROM tag_groups g
             LEFT JOIN tag_group_members m ON m.user_id = g.user_id AND m.group_name = g.name
             WHERE g.user_id = $1
             GROUP BY g.name, g.position ORDER BY g.position, lower(g.name)",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| GroupTags {
                name: r.get(0),
                tags: r.get(1),
            })
            .collect())
    }

    /// This person's points, newest first (for `tn study` and the export).
    pub async fn points(&self, user_id: &str) -> Result<Vec<StoredPoint>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {POINT_COLUMNS} FROM points WHERE user_id = $1 ORDER BY created DESC, id DESC"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(point_from_row).collect())
    }

    /// Save a point from somewhere that keeps no copy of the others (`tn`, the
    /// browser extension): without a subject, it gets the one it most likely has.
    pub async fn add_point(
        &self,
        user_id: &str,
        new: NewPoint,
        session: &str,
        device: Option<&str>,
    ) -> Result<PointView> {
        let mut point =
            Point::create(new).ok_or_else(|| ApiError::BadRequest("the point is empty".into()))?;
        let today = review::today();
        let known = self.points(user_id).await?;
        if let Some(same) = known.iter().find(|p| p.point.id == point.id) {
            return Ok(PointView::new(same.point.clone(), today)); // sent before
        }
        if point.subject.is_none() {
            point.subject = guess_subject(
                known.iter().map(|p| &p.point),
                point.source.as_deref(),
                point.url.as_deref(),
                point.created,
            );
        }
        let change = Change {
            id: point.id.clone(),
            at: note::now(),
            op: Op::PointAdd {
                point: point.clone(),
            },
        };
        let results = self
            .apply_changes(user_id, &[change], session, device)
            .await?;
        match results.into_iter().next() {
            Some(ChangeResult {
                outcome: Outcome::Refused,
                message,
                ..
            }) => Err(ApiError::BadRequest(message.unwrap_or_default())),
            _ => Ok(PointView::new(point, today)),
        }
    }

    /// Apply changes made on a device, in order, all or nothing. One already applied
    /// is answered as it was the first time. A change the server can't accept is
    /// refused on its own, without holding up the others.
    pub async fn apply_changes(
        &self,
        user_id: &str,
        changes: &[Change],
        session: &str,
        device: Option<&str>,
    ) -> Result<Vec<ChangeResult>> {
        let mut tx = self.begin_for(user_id).await?;
        let ids: Vec<&str> = changes.iter().map(|c| c.id.as_str()).collect();
        let mut seen: std::collections::HashMap<String, Outcome> = sqlx::query(
            "SELECT id, outcome FROM applied_changes WHERE user_id = $1 AND id = ANY($2)",
        )
        .bind(user_id)
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|r| (r.get(0), outcome_from(r.get(1))))
        .collect();
        let mut results = Vec::with_capacity(changes.len());
        for change in changes {
            if let Some(outcome) = seen.get(&change.id) {
                results.push(ChangeResult {
                    id: change.id.clone(),
                    outcome: *outcome,
                    message: None,
                });
                continue;
            }
            let mut part = sqlx::Acquire::begin(&mut *tx).await?;
            let (outcome, message) =
                match apply_one(&mut part, user_id, change, session, device).await {
                    Ok(outcome) => {
                        sqlx::query(
                        "INSERT INTO applied_changes (user_id, id, outcome) VALUES ($1, $2, $3)",
                    )
                    .bind(user_id)
                    .bind(&change.id)
                    .bind(outcome_text(outcome))
                    .execute(&mut *part)
                    .await?;
                        part.commit().await?;
                        seen.insert(change.id.clone(), outcome);
                        (outcome, None)
                    }
                    Err(e @ (ApiError::BadRequest(_) | ApiError::Conflict(_))) => {
                        part.rollback().await?;
                        (Outcome::Refused, Some(e.to_string()))
                    }
                    Err(e) if is_bad_data(&e) => {
                        tracing::warn!("refused a change: {e}");
                        part.rollback().await?;
                        let why = "the server can't store this text".to_string();
                        (Outcome::Refused, Some(why))
                    }
                    Err(e) => return Err(e),
                };
            results.push(ChangeResult {
                id: change.id.clone(),
                outcome,
                message,
            });
        }
        tx.commit().await?;
        Ok(results)
    }
}

async fn apply_one(
    tx: &mut Transaction<'_, Postgres>,
    user_id: &str,
    change: &Change,
    session: &str,
    device: Option<&str>,
) -> Result<Outcome> {
    let bad = |what: &str| ApiError::BadRequest(what.to_string());
    if change.id.is_empty() || change.id.len() > 64 {
        return Err(bad("that change has no id"));
    }
    // A device's clock can be wrong, but nothing was done in the future.
    let at = change.at.min(note::now());

    if let Op::ShelfAdd { item } = &change.op {
        if !is_id(&item.id) {
            return Err(bad("that isn't an id"));
        }
        let input = shelf::clean_input(ShelfInput {
            url: item.url.clone(),
            title: item.title.clone(),
            text: item.text.clone(),
        })?;
        crate::db::shelve(tx, user_id, &item.id, input, session, device).await?;
        return Ok(Outcome::Done);
    }

    if let Some(id) = change.point_id() {
        if !is_id(id) {
            return Err(bad("that isn't an id"));
        }
        if matches!(&change.op, Op::PointAdd { point } if point.is_empty()) {
            return Err(bad("the point is empty"));
        }
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {POINT_COLUMNS} FROM points WHERE user_id = $1 AND id = $2 FOR UPDATE"
        )))
        .bind(user_id)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
        let before = row.as_ref().map(|r| point_from_row(r).point);
        let mut after = before.clone();
        apply_to_point(&change.op, &mut after, at);
        if after == before {
            return Ok(Outcome::Done);
        }
        match &after {
            None => {
                sqlx::query("DELETE FROM points WHERE user_id = $1 AND id = $2")
                    .bind(user_id)
                    .bind(id)
                    .execute(&mut **tx)
                    .await?;
            }
            Some(p) => save_point(&mut **tx, user_id, p).await?,
        }
        if let (Op::PointEdit { edit, .. }, Some(b)) = (&change.op, &before)
            && edit.is_study()
            && b.status == PointStatus::Open
        {
            count_stone(&mut **tx, user_id, review::Stone::Reviewed, at).await?;
        }
        return Ok(Outcome::Done);
    }

    let id = change.note_id().ok_or_else(|| bad("nothing to change"))?;
    if let Op::NoteAdd { note } = &change.op {
        if !is_id(id) {
            return Err(bad("that isn't an id"));
        }
        if note.body.trim().is_empty() && note.meta.title.trim().is_empty() {
            return Err(bad("the note is empty"));
        }
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {NOTE_COLUMNS}, n.opens, n.deleted_at, n.seq FROM notes n
         WHERE n.user_id = $1 AND n.id = $2 FOR UPDATE"
    )))
    .bind(user_id)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let before = row.as_ref().map(stored_from_row);
    let mut after = before.clone();
    let outcome = apply_to_note(&change.op, &mut after, at);
    match (&before, &after) {
        (Some(_), None) => {
            sqlx::query("DELETE FROM notes WHERE user_id = $1 AND id = $2")
                .bind(user_id)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        (_, Some(a)) => {
            if before.as_ref().is_none_or(|b| b.note != a.note) {
                save(&mut **tx, user_id, &a.note, a.version).await?;
            }
            if before
                .as_ref()
                .is_some_and(|b| (b.opens, b.deleted_at) != (a.opens, a.deleted_at))
            {
                sqlx::query(
                    "UPDATE notes SET opens = $3, deleted_at = $4 WHERE user_id = $1 AND id = $2",
                )
                .bind(user_id)
                .bind(id)
                .bind(a.opens as i32)
                .bind(a.deleted_at)
                .execute(&mut **tx)
                .await?;
            }
            if let Some(b) = &before
                && let Some(stone) = review::stone(&b.note, &a.note, review::today())
            {
                count_stone(&mut **tx, user_id, stone, at).await?;
            }
        }
        (None, None) => {}
    }
    Ok(outcome)
}

async fn save_point(exec: impl PgExecutor<'_>, user_id: &str, p: &Point) -> Result<()> {
    let done = sqlx::query(
        "INSERT INTO points (id, user_id, body, quote, subject, source_title, source_url, status,
                             due, reviews, note_id, created, updated)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (id) DO UPDATE SET
            body = EXCLUDED.body, quote = EXCLUDED.quote, subject = EXCLUDED.subject,
            status = EXCLUDED.status, due = EXCLUDED.due, reviews = EXCLUDED.reviews,
            note_id = EXCLUDED.note_id, updated = EXCLUDED.updated
         WHERE points.user_id = EXCLUDED.user_id",
    )
    .bind(&p.id)
    .bind(user_id)
    .bind(&p.text)
    .bind(&p.quote)
    .bind(&p.subject)
    .bind(&p.source)
    .bind(&p.url)
    .bind(p.status.as_str())
    .bind(p.due)
    .bind(i16::from(p.reviews))
    .bind(&p.note_id)
    .bind(p.created)
    .bind(p.updated)
    .execute(exec)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::Conflict("that point id is taken".into()));
    }
    Ok(())
}
