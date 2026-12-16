//! Context captured automatically with a note: git repo, URL domain.

use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitContext {
    /// Repository root, e.g. `F:/take-the-note`
    pub repo: String,
    /// Current branch; `None` on a detached HEAD
    pub branch: Option<String>,
}

/// The git repository containing `dir`, if any (and if git is installed).
pub fn git_context(dir: &Path) -> Option<GitContext> {
    let repo = git(dir, &["rev-parse", "--show-toplevel"])?;
    let branch = git(dir, &["branch", "--show-current"]);
    Some(GitContext { repo, branch })
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// `https://www.docs.rs/tokio/latest?x=1` -> `docs.rs`
pub fn domain_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host).to_lowercase();
    (host.contains('.') || host == "localhost").then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains() {
        assert_eq!(
            domain_of("https://www.docs.rs/tokio?x=1").as_deref(),
            Some("docs.rs")
        );
        assert_eq!(
            domain_of("http://localhost:3000/a").as_deref(),
            Some("localhost")
        );
        assert_eq!(domain_of("github.com/x/y").as_deref(), Some("github.com"));
        assert_eq!(domain_of("not a url"), None);
    }
}
