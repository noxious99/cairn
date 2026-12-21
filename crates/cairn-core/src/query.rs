//! Search query syntax.
//!
//! ```text
//! borrow checker "exact phrase" -excluded
//! kind:fix  status:inbox  is:done  is:due  tag:rust  #rust  group:languages  repo:my-project
//! from:claude  from:docs.rs  p:2  before:2026-11-01  after:2026-10-01
//! ```
//! Unknown `key:value` words are searched as text.

use chrono::NaiveDate;

use crate::error::{Error, Result};
use crate::note::{Kind, SourceType, Status};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    Word(String),
    Phrase(String),
    Not(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceFilter {
    Type(SourceType),
    Domain(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub terms: Vec<Term>,
    pub kind: Option<Kind>,
    pub status: Option<Status>,
    pub tags: Vec<String>,
    pub repo: Option<String>,
    pub from: Option<SourceFilter>,
    pub min_priority: Option<u8>,
    pub before: Option<NaiveDate>,
    pub after: Option<NaiveDate>,
    /// Only notes due for review on this day (`is:due`).
    pub due: Option<NaiveDate>,
    /// Only notes with a topic in this group (`group:side-projects`), as a slug:
    /// lower case, spaces as `-`.
    pub group: Option<String>,
}

struct Token {
    text: String,
    quoted: bool,
    negated: bool,
}

fn tokenize(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut negated = false;
        if c == '-' {
            chars.next();
            negated = true;
        }
        let mut text = String::new();
        let quoted = chars.peek() == Some(&'"');
        if quoted {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                text.push(c);
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                text.push(c);
                chars.next();
            }
        }
        if negated && text.is_empty() && !quoted {
            continue; // a lone "-"
        }
        tokens.push(Token {
            text,
            quoted,
            negated,
        });
    }
    tokens
}

fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| Error::Invalid(format!("bad date '{s}', expected YYYY-MM-DD")))
}

impl Query {
    pub fn parse(input: &str) -> Result<Query> {
        let mut q = Query::default();
        for tok in tokenize(input) {
            if tok.quoted {
                if !tok.text.trim().is_empty() {
                    q.terms.push(if tok.negated {
                        Term::Not(tok.text)
                    } else {
                        Term::Phrase(tok.text)
                    });
                }
                continue;
            }
            if !tok.negated {
                if let Some(tag) = tok.text.strip_prefix('#').filter(|t| !t.is_empty()) {
                    q.tags.push(crate::links::normalize_tag(tag));
                    continue;
                }
                if let Some((key, value)) = tok.text.split_once(':')
                    && !value.is_empty()
                    && q.apply_filter(&key.to_lowercase(), value)?
                {
                    continue;
                }
            }
            q.terms.push(if tok.negated {
                Term::Not(tok.text)
            } else {
                Term::Word(tok.text)
            });
        }
        Ok(q)
    }

    /// Returns false if `key` isn't a known filter.
    fn apply_filter(&mut self, key: &str, value: &str) -> Result<bool> {
        match key {
            "kind" | "k" => self.kind = Some(value.parse()?),
            "is" if value.eq_ignore_ascii_case("due") => self.due = Some(crate::review::today()),
            "status" | "is" | "s" => self.status = Some(value.parse()?),
            "tag" | "t" => self.tags.push(crate::links::normalize_tag(value)),
            "repo" => self.repo = Some(value.to_string()),
            "group" | "g" => self.group = Some(group_slug(value)),
            "from" => {
                self.from = Some(match value.parse::<SourceType>() {
                    Ok(t) => SourceFilter::Type(t),
                    Err(_) => SourceFilter::Domain(value.to_lowercase()),
                })
            }
            "p" | "priority" => {
                let p = value
                    .parse::<u8>()
                    .map_err(|_| Error::Invalid(format!("bad priority '{value}', expected 0-3")))?;
                self.min_priority = Some(p);
            }
            "before" => self.before = Some(parse_date(value)?),
            "after" => self.after = Some(parse_date(value)?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn has_text(&self) -> bool {
        self.fts_expr().is_some()
    }

    /// The SQLite FTS5 MATCH expression, or `None` if there's no positive text.
    /// Every user term is quoted, so FTS5 operators in the input can't break the query.
    pub fn fts_expr(&self) -> Option<String> {
        fn quote(s: &str) -> String {
            format!("\"{}\"", s.replace('"', "\"\""))
        }
        let searchable = |s: &str| s.chars().any(char::is_alphanumeric);

        let mut positive = Vec::new();
        let mut negative = Vec::new();
        for term in &self.terms {
            match term {
                Term::Word(w) if searchable(w) => positive.push(format!("{}*", quote(w))),
                Term::Phrase(p) if searchable(p) => positive.push(quote(p)),
                Term::Not(n) if searchable(n) => negative.push(quote(n)),
                _ => {}
            }
        }
        if positive.is_empty() {
            return None;
        }
        let mut expr = positive.join(" ");
        for n in negative {
            expr.push_str(" NOT ");
            expr.push_str(&n);
        }
        Some(expr)
    }
}

/// How a group name is written in `group:` searches: "Side projects" is `side-projects`.
pub fn group_slug(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_filters_and_terms() {
        let q = Query::parse(
            r#"borrow "two words" -unsafe kind:fix #Rust repo:cairn from:docs.rs p:2 error:foo"#,
        )
        .unwrap();
        assert_eq!(q.kind, Some(Kind::Fix));
        assert_eq!(q.tags, vec!["rust"]);
        assert_eq!(q.repo.as_deref(), Some("cairn"));
        assert_eq!(q.from, Some(SourceFilter::Domain("docs.rs".into())));
        assert_eq!(q.min_priority, Some(2));
        assert_eq!(
            q.fts_expr().unwrap(),
            r#""borrow"* "two words" "error:foo"* NOT "unsafe""#
        );
    }

    #[test]
    fn group_filter_takes_a_slug() {
        let q = Query::parse("group:Side-Projects borrow").unwrap();
        assert_eq!(q.group.as_deref(), Some("side-projects"));
        assert_eq!(group_slug("  Side   projects "), "side-projects");
        assert!(q.has_text());
    }

    #[test]
    fn source_type_filter() {
        let q = Query::parse("from:claude").unwrap();
        assert_eq!(q.from, Some(SourceFilter::Type(SourceType::Claude)));
        assert!(!q.has_text());
    }

    #[test]
    fn only_negations_or_punctuation_is_not_text() {
        assert_eq!(Query::parse("-foo --- *").unwrap().fts_expr(), None);
    }

    #[test]
    fn bad_filter_values_error() {
        assert!(Query::parse("kind:banana").is_err());
        assert!(Query::parse("before:yesterday").is_err());
    }
}
