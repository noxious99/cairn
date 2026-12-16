//! Extracting graph edges from a note body: `[[wikilinks]]` and `#tags`.

use std::sync::LazyLock;

use regex::Regex;

/// `[[Target]]`, `[[Target|label]]`, `[[Target#heading]]` -> "Target"
static WIKILINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\[\]|#]+)(?:#[^\[\]|]*)?(?:\|[^\[\]]*)?\]\]").unwrap());

/// `#tag` at the start of a line or after whitespace. Must start with a letter,
/// so `# Heading`, `#123` and `url#anchor` are not tags.
static HASHTAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)#(\p{L}[\p{L}\p{N}_/-]*)").unwrap());

static INLINE_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`\n]*`").unwrap());

/// Remove fenced code blocks and inline code so `#include` or `[[x]]` inside code
/// don't become tags or links.
fn strip_code(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            out.push_str(&INLINE_CODE.replace_all(line, ""));
            out.push('\n');
        }
    }
    out
}

/// Link targets in order of first appearance, deduplicated case-insensitively.
pub fn wikilinks(body: &str) -> Vec<String> {
    let text = strip_code(body);
    let mut out: Vec<String> = Vec::new();
    for cap in WIKILINK.captures_iter(&text) {
        let target = cap[1].trim().to_string();
        if !target.is_empty() && !out.iter().any(|t| t.eq_ignore_ascii_case(&target)) {
            out.push(target);
        }
    }
    out
}

/// Inline `#tags`, normalized and deduplicated.
pub fn hashtags(body: &str) -> Vec<String> {
    let text = strip_code(body);
    let mut out: Vec<String> = Vec::new();
    for cap in HASHTAG.captures_iter(&text) {
        let tag = normalize_tag(&cap[1]);
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

/// `" #Rust Async "` -> `"rust-async"`
pub fn normalize_tag(tag: &str) -> String {
    tag.trim()
        .trim_start_matches('#')
        .trim_end_matches(['/', '-'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_wikilinks() {
        let body =
            "See [[Rust lifetimes]] and [[Tauri|the app]], also [[rust lifetimes#closures]].";
        assert_eq!(wikilinks(body), vec!["Rust lifetimes", "Tauri"]);
    }

    #[test]
    fn finds_hashtags_but_not_headings_urls_or_code() {
        let body = "# Heading\n#rust and #Async/tokio here\nhttps://x.dev/page#anchor #42\n\
                    `#notatag`\n```c\n#include <stdio.h>\n```\n";
        assert_eq!(hashtags(body), vec!["rust", "async/tokio"]);
    }

    #[test]
    fn ignores_links_in_code() {
        assert!(wikilinks("`[[not a link]]`").is_empty());
    }

    #[test]
    fn normalizes_tags() {
        assert_eq!(normalize_tag(" #Rust Async "), "rust-async");
    }
}
