//! Bringing in notes from elsewhere: Google Keep (a Takeout export) and stray
//! `note.md` / `todo.md` files scattered across repos.
//!
//! Both produce [`Candidate`]s; `Notebook::import` writes the ones not imported before
//! (each candidate has a stable `key`, stored in the note's `imported` field).

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::error::{Result, io_err};
use crate::note::{Kind, NewNote, Source, SourceType, Status, derive_title};

/// Something that can become a note.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Stable identity, e.g. `keep:Groceries.json` or `file:F:\repo\notes.md`.
    pub key: String,
    /// Where it was found, for display.
    pub origin: PathBuf,
    pub note: NewNote,
    pub updated: Option<DateTime<Utc>>,
    /// Files to copy into the vault's `assets/` and embed in the note.
    pub attachments: Vec<PathBuf>,
}

/// Files that looked importable but weren't: (path, reason).
pub type Skipped = Vec<(PathBuf, String)>;

// ---------------------------------------------------------------- Google Keep

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeepNote {
    #[serde(default)]
    title: String,
    #[serde(default)]
    text_content: String,
    #[serde(default)]
    list_content: Vec<KeepItem>,
    #[serde(default)]
    labels: Vec<KeepLabel>,
    #[serde(default)]
    annotations: Vec<KeepAnnotation>,
    #[serde(default)]
    attachments: Vec<KeepAttachment>,
    #[serde(default)]
    is_trashed: bool,
    #[serde(default)]
    is_pinned: bool,
    #[serde(default)]
    is_archived: bool,
    created_timestamp_usec: Option<i64>,
    user_edited_timestamp_usec: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeepItem {
    #[serde(default)]
    text: String,
    #[serde(default)]
    is_checked: bool,
}

#[derive(Deserialize)]
struct KeepLabel {
    name: String,
}

#[derive(Deserialize)]
struct KeepAnnotation {
    url: Option<String>,
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeepAttachment {
    file_path: String,
}

fn from_usec(usec: Option<i64>) -> Option<DateTime<Utc>> {
    usec.and_then(DateTime::from_timestamp_micros)
}

/// Find the folder with Keep's JSON files: accepts the Takeout folder, its parent,
/// or the `Keep` folder itself.
fn keep_dir(path: &Path) -> PathBuf {
    for candidate in [path.join("Takeout").join("Keep"), path.join("Keep")] {
        if candidate.is_dir() {
            return candidate;
        }
    }
    path.to_path_buf()
}

/// Read a Google Takeout export of Keep. Trashed and empty notes are skipped.
pub fn keep(path: &Path) -> Result<(Vec<Candidate>, Skipped)> {
    let dir = keep_dir(path);
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(io_err(&dir))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();

    for file in files {
        let text = fs::read_to_string(&file).map_err(io_err(&file))?;
        let keep: KeepNote = match serde_json::from_str(&text) {
            Ok(k) => k,
            Err(e) => {
                skipped.push((file, format!("not a Keep note: {e}")));
                continue;
            }
        };
        if keep.is_trashed {
            continue;
        }

        let mut body = keep.text_content.trim().to_string();
        if !keep.list_content.is_empty() {
            let items: Vec<String> = keep
                .list_content
                .iter()
                .filter(|i| !i.text.trim().is_empty())
                .map(|i| {
                    format!(
                        "- [{}] {}",
                        if i.is_checked { "x" } else { " " },
                        i.text.trim()
                    )
                })
                .collect();
            push_block(&mut body, &items.join("\n"));
        }
        let links: Vec<String> = keep
            .annotations
            .iter()
            .filter_map(|a| {
                let url = a.url.as_deref()?;
                let title = a.title.as_deref().filter(|t| !t.is_empty()).unwrap_or(url);
                Some(format!("- [{title}]({url})"))
            })
            .collect();
        push_block(&mut body, &links.join("\n"));

        let attachments: Vec<PathBuf> = keep
            .attachments
            .iter()
            .map(|a| dir.join(&a.file_path))
            .filter(|p| p.is_file())
            .collect();
        if body.is_empty() && keep.title.trim().is_empty() && attachments.is_empty() {
            continue;
        }

        let has_open_items = keep.list_content.iter().any(|i| !i.is_checked);
        let url = keep.annotations.iter().find_map(|a| a.url.clone());
        let kind = if has_open_items {
            Kind::Todo
        } else if url.is_some() && keep.text_content.trim().is_empty() {
            Kind::Snippet
        } else {
            Kind::Note
        };
        let mut tags: Vec<String> = keep.labels.iter().map(|l| l.name.clone()).collect();
        tags.push("keep".into());

        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        out.push(Candidate {
            key: format!("keep:{name}"),
            origin: file.clone(),
            note: NewNote {
                body,
                title: Some(keep.title).filter(|t| !t.trim().is_empty()),
                kind,
                status: if keep.is_archived {
                    Status::Archived
                } else {
                    Status::Active
                },
                priority: if keep.is_pinned { 2 } else { 0 },
                tags,
                source: Source {
                    kind: SourceType::Import,
                    url,
                    ..Source::default()
                },
                created: from_usec(keep.created_timestamp_usec),
                imported: Some(format!("keep:{name}")),
                ..NewNote::default()
            },
            updated: from_usec(keep.user_edited_timestamp_usec),
            attachments,
        });
    }
    Ok((out, skipped))
}

fn push_block(body: &mut String, block: &str) {
    if block.trim().is_empty() {
        return;
    }
    if !body.is_empty() {
        body.push_str("\n\n");
    }
    body.push_str(block);
}

// ---------------------------------------------------------------- stray files

/// File stems that count as "notes I left in a repo".
const NOTE_STEMS: &[&str] = &[
    "note",
    "notes",
    "todo",
    "todos",
    "idea",
    "ideas",
    "scratch",
    "scratchpad",
    "fixes",
    "later",
];
const NOTE_EXTS: &[&str] = &["md", "txt"];

/// Folders never worth descending into.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "venv",
    "__pycache__",
    "$recycle.bin",
    "system volume information",
    "appdata",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
];
const MAX_DEPTH: usize = 8;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn is_note_file(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    NOTE_STEMS.contains(&stem.as_str()) && NOTE_EXTS.contains(&ext.as_str())
}

/// The nearest ancestor folder that is a git repository.
fn repo_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Find stray note files under `root` (skipping `exclude`, normally the vault).
pub fn scan(root: &Path, exclude: &Path) -> Result<(Vec<Candidate>, Skipped)> {
    let mut files = Vec::new();
    walk(root, exclude, 0, &mut files);
    files.sort();

    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for file in files {
        let meta = fs::metadata(&file).map_err(io_err(&file))?;
        if meta.len() > MAX_FILE_BYTES {
            skipped.push((file, "larger than 2 MB".into()));
            continue;
        }
        let bytes = fs::read(&file).map_err(io_err(&file))?;
        let body = String::from_utf8_lossy(&bytes).trim().to_string();
        if body.is_empty() {
            continue;
        }
        let dir = file.parent().unwrap_or(root);
        let repo = repo_root(dir);
        let project = repo
            .as_deref()
            .unwrap_or(dir)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let file_name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let first_line = body.lines().next().unwrap_or("").trim();
        let title = if first_line.starts_with('#') {
            derive_title(&body)
        } else {
            format!("{project}: {file_name}")
        };
        let stem = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let created = meta.modified().ok().map(DateTime::<Utc>::from);
        let key = format!("file:{}", file.display());

        out.push(Candidate {
            key: key.clone(),
            origin: file.clone(),
            note: NewNote {
                body,
                title: Some(title),
                kind: if stem.starts_with("todo") {
                    Kind::Todo
                } else {
                    Kind::Note
                },
                status: Status::Inbox,
                tags: vec!["imported".into()],
                source: Source {
                    kind: SourceType::Import,
                    repo: repo.map(|r| r.display().to_string()),
                    title: Some(file.display().to_string()),
                    ..Source::default()
                },
                created,
                imported: Some(key),
                ..NewNote::default()
            },
            updated: created,
            attachments: Vec::new(),
        });
    }
    Ok((out, skipped))
}

fn walk(dir: &Path, exclude: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || dir.starts_with(exclude) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                walk(&path, exclude, depth + 1, out);
            }
        } else if file_type.is_file() && is_note_file(&path) {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_keep_takeout() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("Takeout").join("Keep");
        fs::create_dir_all(&keep).unwrap();
        fs::write(
            keep.join("Groceries.json"),
            r#"{"title":"Groceries","textContent":"","isPinned":true,"isTrashed":false,"isArchived":false,
                "listContent":[{"text":"milk","isChecked":false},{"text":"eggs","isChecked":true}],
                "labels":[{"name":"Home"}],"createdTimestampUsec":1700000000000000,
                "userEditedTimestampUsec":1700000500000000}"#,
        )
        .unwrap();
        fs::write(
            keep.join("Link.json"),
            r#"{"title":"","textContent":"","isTrashed":false,
                "annotations":[{"url":"https://docs.rs/tokio","title":"tokio docs","source":"WEBLINK"}]}"#,
        )
        .unwrap();
        fs::write(
            keep.join("Gone.json"),
            r#"{"title":"x","textContent":"y","isTrashed":true}"#,
        )
        .unwrap();
        fs::write(keep.join("Labels.json"), r#"[{"name":"Home"}]"#).unwrap();

        let (found, skipped) = super::keep(dir.path()).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(skipped.len(), 1);

        let groceries = &found[0].note;
        assert_eq!(groceries.kind, Kind::Todo);
        assert_eq!(groceries.priority, 2);
        assert_eq!(groceries.body, "- [ ] milk\n- [x] eggs");
        assert_eq!(groceries.tags, vec!["Home", "keep"]);
        assert!(groceries.created.is_some());

        let link = &found[1].note;
        assert_eq!(link.kind, Kind::Snippet);
        assert_eq!(link.source.url.as_deref(), Some("https://docs.rs/tokio"));
        assert_eq!(link.body, "- [tokio docs](https://docs.rs/tokio)");
    }

    #[test]
    fn scans_for_stray_note_files() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("my-api");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("node_modules").join("x")).unwrap();
        fs::write(repo.join("notes.md"), "remember to rotate keys").unwrap();
        fs::write(repo.join("TODO.md"), "# Launch list\n- [ ] docs").unwrap();
        fs::write(repo.join("README.md"), "not a note").unwrap();
        fs::write(
            repo.join("node_modules").join("x").join("notes.md"),
            "skip me",
        )
        .unwrap();
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("notes.md"), "inside the vault").unwrap();

        let (found, _) = scan(dir.path(), &vault).unwrap();
        let titles: Vec<_> = found
            .iter()
            .map(|c| c.note.title.clone().unwrap())
            .collect();
        assert_eq!(titles, vec!["Launch list", "my-api: notes.md"]);
        assert_eq!(found[0].note.kind, Kind::Todo);
        assert!(
            found[1]
                .note
                .source
                .repo
                .as_deref()
                .unwrap()
                .ends_with("my-api")
        );
    }
}
