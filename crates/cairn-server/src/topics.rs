//! Topics and their groups.
//!
//! A topic is a tag added to a note as a chip (the note's `tags` field). Topics
//! go into groups (Projects, Languages, …), which the app shows as a tree, and a
//! note shows under every group one of its topics is in. `#words` written in a
//! note's text are hashtags: searchable, but not topics until made into one.

use std::collections::HashMap;

use cairn_core::TagCount;
use cairn_core::links::normalize_tag;
use cairn_core::query::group_slug;
use sqlx::Row;

use crate::api::{Changed, TopicGroup, Topics, UngroupedTopic};
use crate::db::{Db, NOTE_COLUMNS, note_from_row, save};
use crate::error::{ApiError, Result};

/// Longest group name.
const MAX_GROUP_NAME: usize = 40;

/// A group name with its spaces tidied, or an error saying what's wrong.
pub fn clean_group_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(ApiError::BadRequest("give the group a name".into()));
    }
    if name.chars().count() > MAX_GROUP_NAME {
        return Err(ApiError::BadRequest(format!(
            "group names are at most {MAX_GROUP_NAME} characters"
        )));
    }
    Ok(name)
}

/// A topic as stored, or an error if nothing is left after tidying.
pub fn clean_topic(tag: &str) -> Result<String> {
    let tag = normalize_tag(tag);
    if tag.is_empty() {
        return Err(ApiError::BadRequest("that isn't a topic".into()));
    }
    Ok(tag)
}

fn counts(rows: &[sqlx::postgres::PgRow]) -> Vec<TagCount> {
    rows.iter()
        .map(|r| TagCount {
            tag: r.get(0),
            count: r.get::<i64, _>(1).max(0) as u32,
        })
        .collect()
}

impl Db {
    /// Topics in their groups, ungrouped topics with a suggested group, and the
    /// hashtags that aren't topics.
    pub async fn topics(&self, user_id: &str) -> Result<Topics> {
        let live = "n.user_id = $1 AND n.deleted_at IS NULL AND n.status <> 'archived'";
        let topic_counts = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT t, count(*) FROM notes n, unnest(n.tags) AS t WHERE {live}
             GROUP BY t ORDER BY 2 DESC, 1"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        let topic_counts = counts(&topic_counts);

        let groups = sqlx::query(
            "SELECT name FROM tag_groups WHERE user_id = $1 ORDER BY position, lower(name)",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        let members: HashMap<String, String> =
            sqlx::query("SELECT tag, group_name FROM tag_group_members WHERE user_id = $1")
                .bind(user_id)
                .fetch_all(&self.pool)
                .await?
                .iter()
                .map(|r| (r.get(0), r.get(1)))
                .collect();
        let group_counts: HashMap<String, u32> = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT m.group_name, count(DISTINCT n.id) FROM notes n, unnest(n.tags) AS t
             JOIN tag_group_members m ON m.tag = t
             WHERE {live} AND m.user_id = $1 GROUP BY m.group_name"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|r| (r.get(0), r.get::<i64, _>(1).max(0) as u32))
        .collect();

        // For each ungrouped topic, the group its companions are most often in.
        let mut suggest: HashMap<String, (String, i64)> = HashMap::new();
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT u, m.group_name, count(*) FROM notes n, unnest(n.tags) AS u, unnest(n.tags) AS o
             JOIN tag_group_members m ON m.tag = o
             WHERE {live} AND m.user_id = $1 AND u <> o
               AND NOT EXISTS (SELECT 1 FROM tag_group_members x WHERE x.user_id = $1 AND x.tag = u)
             GROUP BY u, m.group_name"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        for r in &rows {
            let (tag, group, n): (String, String, i64) = (r.get(0), r.get(1), r.get(2));
            let best = suggest.entry(tag).or_insert((group.clone(), 0));
            if n > best.1 || (n == best.1 && group < best.0) {
                *best = (group, n);
            }
        }

        let mut topics = Topics {
            groups: groups
                .iter()
                .map(|r| {
                    let name: String = r.get(0);
                    TopicGroup {
                        count: group_counts.get(&name).copied().unwrap_or(0),
                        tags: Vec::new(),
                        name,
                    }
                })
                .collect(),
            ..Topics::default()
        };
        for t in topic_counts {
            let group = members
                .get(&t.tag)
                .and_then(|g| topics.groups.iter_mut().find(|x| &x.name == g));
            match group {
                Some(g) => g.tags.push(t),
                None => topics.ungrouped.push(UngroupedTopic {
                    suggest: suggest.remove(&t.tag).map(|(g, _)| g),
                    tag: t.tag,
                    count: t.count,
                }),
            }
        }

        let hashtags = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT t, count(*) FROM notes n, unnest(n.all_tags) AS t
             WHERE {live} AND NOT t = ANY(n.tags)
               AND NOT EXISTS (SELECT 1 FROM notes o, unnest(o.tags) AS ot
                               WHERE o.user_id = $1 AND o.deleted_at IS NULL AND ot = t)
             GROUP BY t ORDER BY 2 DESC, 1 LIMIT 50"
        )))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        topics.hashtags = counts(&hashtags);
        Ok(topics)
    }

    /// Error if another group already has a name that searches the same way.
    async fn check_group_free(
        &self,
        user_id: &str,
        name: &str,
        except: Option<&str>,
    ) -> Result<()> {
        let names: Vec<String> =
            sqlx::query_scalar("SELECT name FROM tag_groups WHERE user_id = $1")
                .bind(user_id)
                .fetch_all(&self.pool)
                .await?;
        let slug = group_slug(name);
        if names
            .iter()
            .any(|n| Some(n.as_str()) != except && group_slug(n) == slug)
        {
            return Err(ApiError::Conflict(format!(
                "there's already a group called {name}"
            )));
        }
        Ok(())
    }

    pub async fn create_group(&self, user_id: &str, name: &str) -> Result<()> {
        let name = clean_group_name(name)?;
        self.check_group_free(user_id, &name, None).await?;
        sqlx::query(
            "INSERT INTO tag_groups (user_id, name, position)
             SELECT $1, $2, coalesce(max(position) + 1, 0) FROM tag_groups WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(&name)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Rename a group; its topics go with it.
    pub async fn rename_group(&self, user_id: &str, from: &str, to: &str) -> Result<()> {
        let to = clean_group_name(to)?;
        self.check_group_free(user_id, &to, Some(from)).await?;
        let done = sqlx::query("UPDATE tag_groups SET name = $3 WHERE user_id = $1 AND name = $2")
            .bind(user_id)
            .bind(from)
            .bind(&to)
            .execute(&self.pool)
            .await?;
        if done.rows_affected() == 0 {
            return Err(ApiError::NotFound(format!("group {from}")));
        }
        Ok(())
    }

    /// Delete a group. Its topics stay on their notes, ungrouped.
    pub async fn delete_group(&self, user_id: &str, name: &str) -> Result<()> {
        sqlx::query("DELETE FROM tag_groups WHERE user_id = $1 AND name = $2")
            .bind(user_id)
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Put the groups in this order; any not named keep their place after them.
    pub async fn order_groups(&self, user_id: &str, names: &[String]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for (i, name) in names.iter().enumerate() {
            sqlx::query("UPDATE tag_groups SET position = $3 WHERE user_id = $1 AND name = $2")
                .bind(user_id)
                .bind(name)
                .bind(i as i32)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Put a topic in a group, or take it out of its group (`None`).
    pub async fn place_topic(&self, user_id: &str, tag: &str, group: Option<&str>) -> Result<()> {
        let tag = clean_topic(tag)?;
        match group {
            None => {
                sqlx::query("DELETE FROM tag_group_members WHERE user_id = $1 AND tag = $2")
                    .bind(user_id)
                    .bind(&tag)
                    .execute(&self.pool)
                    .await?;
            }
            Some(group) => {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM tag_groups WHERE user_id = $1 AND name = $2)",
                )
                .bind(user_id)
                .bind(group)
                .fetch_one(&self.pool)
                .await?;
                if !exists {
                    return Err(ApiError::NotFound(format!("group {group}")));
                }
                sqlx::query(
                    "INSERT INTO tag_group_members (user_id, tag, group_name) VALUES ($1, $2, $3)
                     ON CONFLICT (user_id, tag) DO UPDATE SET group_name = EXCLUDED.group_name",
                )
                .bind(user_id)
                .bind(&tag)
                .bind(group)
                .execute(&self.pool)
                .await?;
            }
        }
        Ok(())
    }

    /// Change the topics of every note matching `filter` (an SQL condition on
    /// `n`, with the user as `$1` and `tag` as `$2`), one note at a time through
    /// the note model so `all_tags` and versions stay right.
    async fn retag(
        &self,
        user_id: &str,
        tag: &str,
        filter: &str,
        edit: impl Fn(&mut Vec<String>),
    ) -> Result<u64> {
        let mut tx = self.begin_for(user_id).await?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTE_COLUMNS} FROM notes n
             WHERE n.user_id = $1 AND n.deleted_at IS NULL AND {filter} FOR UPDATE"
        )))
        .bind(user_id)
        .bind(tag)
        .fetch_all(&mut *tx)
        .await?;
        let mut changed = 0;
        for row in &rows {
            let (mut note, version) = note_from_row(row);
            let before = note.meta.tags.clone();
            edit(&mut note.meta.tags);
            let mut seen = std::collections::HashSet::new();
            note.meta.tags.retain(|t| seen.insert(t.clone()));
            if note.meta.tags != before {
                save(&mut *tx, user_id, &note, version + 1).await?;
                changed += 1;
            }
        }
        tx.commit().await?;
        Ok(changed)
    }

    /// Put the points studied under one subject under another, or none.
    async fn move_subject(&self, user_id: &str, from: &str, to: Option<&str>) -> Result<()> {
        let mut tx = self.begin_for(user_id).await?;
        sqlx::query("UPDATE points SET subject = $3 WHERE user_id = $1 AND subject = $2")
            .bind(user_id)
            .bind(from)
            .bind(to)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Rename a topic on every note. Renaming to a topic that exists merges the
    /// two. The group goes with it unless the new name already has one.
    pub async fn rename_topic(&self, user_id: &str, from: &str, to: &str) -> Result<Changed> {
        let (from, to) = (clean_topic(from)?, clean_topic(to)?);
        if from == to {
            return Ok(Changed::default());
        }
        let notes = self
            .retag(user_id, &from, "$2 = ANY(n.tags)", |tags| {
                for t in tags.iter_mut() {
                    if *t == from {
                        *t = to.clone();
                    }
                }
            })
            .await?;
        self.move_subject(user_id, &from, Some(&to)).await?;
        sqlx::query(
            "UPDATE tag_group_members SET tag = $3 WHERE user_id = $1 AND tag = $2
               AND NOT EXISTS (SELECT 1 FROM tag_group_members WHERE user_id = $1 AND tag = $3)",
        )
        .bind(user_id)
        .bind(&from)
        .bind(&to)
        .execute(&self.pool)
        .await?;
        sqlx::query("DELETE FROM tag_group_members WHERE user_id = $1 AND tag = $2")
            .bind(user_id)
            .bind(&from)
            .execute(&self.pool)
            .await?;
        Ok(Changed { notes })
    }

    /// Take a topic off every note (hashtags in the text stay) and out of its group.
    pub async fn delete_topic(&self, user_id: &str, tag: &str) -> Result<Changed> {
        let tag = clean_topic(tag)?;
        let notes = self
            .retag(user_id, &tag, "$2 = ANY(n.tags)", |tags| {
                tags.retain(|t| *t != tag)
            })
            .await?;
        self.move_subject(user_id, &tag, None).await?;
        sqlx::query("DELETE FROM tag_group_members WHERE user_id = $1 AND tag = $2")
            .bind(user_id)
            .bind(&tag)
            .execute(&self.pool)
            .await?;
        Ok(Changed { notes })
    }

    /// Make a hashtag a topic: every note with `#tag` in its text gets it as a topic.
    pub async fn adopt_hashtag(&self, user_id: &str, tag: &str) -> Result<Changed> {
        let tag = clean_topic(tag)?;
        let notes = self
            .retag(
                user_id,
                &tag,
                "$2 = ANY(n.all_tags) AND NOT $2 = ANY(n.tags)",
                |tags| tags.push(tag.clone()),
            )
            .await?;
        Ok(Changed { notes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_names_are_tidied_and_checked() {
        assert_eq!(
            clean_group_name("  Side   projects ").unwrap(),
            "Side projects"
        );
        assert!(clean_group_name("   ").is_err());
        assert!(clean_group_name(&"x".repeat(41)).is_err());
        assert_eq!(clean_topic("#Rust ").unwrap(), "rust");
        assert!(clean_topic("#").is_err());
    }
}
