//! Extracting graph edges from a note body: `[[wikilinks]]` and `#tags`.

// Written by hand rather than with regular expressions: this also runs in the
// browser, where a regex engine would be most of the download.

/// Remove `code` spans from a line. A backtick with no partner stays.
fn strip_inline_code(line: &str, out: &mut String) {
    let mut rest = line;
    while let Some(open) = rest.find('`')
        && let Some(len) = rest[open + 1..].find('`')
    {
        out.push_str(&rest[..open]);
        rest = &rest[open + 1 + len + 1..];
    }
    out.push_str(rest);
}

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
            strip_inline_code(line, &mut out);
            out.push('\n');
        }
    }
    out
}

/// `[[Target]]`, `[[Target|label]]`, `[[Target#heading]]` -> "Target". `text` is
/// what's between the brackets.
fn link_target(text: &str) -> Option<&str> {
    let target = text.split(['|', '#']).next()?.trim();
    (!target.is_empty()).then_some(target)
}

/// Link targets in order of first appearance, deduplicated case-insensitively.
pub fn wikilinks(body: &str) -> Vec<String> {
    let text = strip_code(body);
    let mut out: Vec<String> = Vec::new();
    // Each "[[" up to the next bracket of either kind, which has to be "]]".
    let mut rest = text.as_str();
    while let Some(open) = rest.find("[[") {
        rest = rest[open..].trim_start_matches('[');
        let Some(end) = rest.find(['[', ']']) else {
            break;
        };
        if rest[end..].starts_with("]]")
            && let Some(target) = link_target(&rest[..end])
            && !out.iter().any(|t| t.eq_ignore_ascii_case(target))
        {
            out.push(target.to_string());
        }
        rest = &rest[end..];
    }
    out
}

/// Inline `#tags`, normalized and deduplicated. A tag is at the start of a line or
/// after whitespace and starts with a letter, so `# Heading`, `#123` and
/// `url#anchor` are not tags.
pub fn hashtags(body: &str) -> Vec<String> {
    let text = strip_code(body);
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let Some(tag) = word.strip_prefix('#') else {
            continue;
        };
        if !tag.starts_with(char::is_alphabetic) {
            continue;
        }
        let end = tag
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '/' | '-')))
            .unwrap_or(tag.len());
        let tag = normalize_tag(&tag[..end]);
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
        assert_eq!(
            wikilinks("a[[[x]] [[ ]] [[a]b]] [[open [[y]] [[z"),
            vec!["x", "y"]
        );
    }

    #[test]
    fn finds_hashtags_but_not_headings_urls_or_code() {
        let body = "# Heading\n#rust and #Async/tokio here\nhttps://x.dev/page#anchor #42\n\
                    `#notatag`\n```c\n#include <stdio.h>\n```\n";
        assert_eq!(hashtags(body), vec!["rust", "async/tokio"]);
        assert_eq!(
            hashtags("(#no) #yes, #বাংলা! `#a` #b `"),
            vec!["yes", "বাংলা", "b"]
        );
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
