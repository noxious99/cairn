//! The vault: a folder of Markdown files. The files are the source of truth.
//!
//! ```text
//! vault/
//!   notes/*.md        one file per note (flat; subfolders are read too)
//!   assets/           images and attachments
//!   .cairn/index.db      derived search index, safe to delete
//!   .cairn/trash/        removed notes
//! ```

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::{Result, io_err};
use crate::note::Note;

/// Cheap change detection: if neither changed, the file wasn't edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub mtime_ms: i64,
    pub size: i64,
}

#[derive(Debug, Clone)]
pub struct Vault {
    root: PathBuf,
}

impl Vault {
    /// Open (and create if needed) a vault at `root`.
    pub fn open(root: impl Into<PathBuf>) -> Result<Vault> {
        let vault = Vault { root: root.into() };
        for dir in [vault.notes_dir(), vault.assets_dir(), vault.meta_dir()] {
            fs::create_dir_all(&dir).map_err(io_err(&dir))?;
        }
        Ok(vault)
    }

    /// `$CAIRN_VAULT`, or `~/cairn`.
    pub fn default_root() -> PathBuf {
        if let Some(p) = std::env::var_os("CAIRN_VAULT").filter(|p| !p.is_empty()) {
            return PathBuf::from(p);
        }
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("cairn")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.root.join("notes")
    }

    /// Images and attachments referenced from notes.
    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn meta_dir(&self) -> PathBuf {
        self.root.join(".cairn")
    }

    pub fn index_path(&self) -> PathBuf {
        self.meta_dir().join("index.db")
    }

    /// Path relative to the vault root, with `/` separators, as stored in the index.
    pub fn rel(&self, abs: &Path) -> String {
        let rel = abs.strip_prefix(&self.root).unwrap_or(abs);
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }

    pub fn abs(&self, rel: &str) -> PathBuf {
        rel.split('/')
            .fold(self.root.clone(), |path, part| path.join(part))
    }

    /// Write a brand-new note. Never overwrites an existing file.
    pub fn create(&self, note: &Note) -> Result<PathBuf> {
        let path = self.notes_dir().join(note.file_name());
        let text = note.to_markdown()?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io_err(&path))?;
        file.write_all(text.as_bytes()).map_err(io_err(&path))?;
        Ok(path)
    }

    /// Replace a note's file atomically (write a temp file, then rename over it),
    /// so a crash never leaves a half-written note.
    pub fn write(&self, path: &Path, note: &Note) -> Result<()> {
        let text = note.to_markdown()?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let tmp = path.with_file_name(format!(".{name}.tmp"));
        fs::write(&tmp, text).map_err(io_err(&tmp))?;
        fs::rename(&tmp, path).map_err(io_err(path))?;
        Ok(())
    }

    pub fn read_text(&self, path: &Path) -> Result<String> {
        fs::read_to_string(path).map_err(io_err(path))
    }

    pub fn stamp(&self, path: &Path) -> Result<FileStamp> {
        let meta = fs::metadata(path).map_err(io_err(path))?;
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as i64);
        Ok(FileStamp {
            mtime_ms,
            size: meta.len() as i64,
        })
    }

    /// Every `.md` file under `notes/`, skipping dot-files and dot-folders.
    pub fn scan(&self) -> Result<Vec<(PathBuf, FileStamp)>> {
        let mut out = Vec::new();
        self.scan_dir(&self.notes_dir(), &mut out)?;
        Ok(out)
    }

    fn scan_dir(&self, dir: &Path, out: &mut Vec<(PathBuf, FileStamp)>) -> Result<()> {
        for entry in fs::read_dir(dir).map_err(io_err(dir))? {
            let entry = entry.map_err(io_err(dir))?;
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let file_type = entry.file_type().map_err(io_err(&path))?;
            if file_type.is_dir() {
                self.scan_dir(&path, out)?;
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                let stamp = self.stamp(&path)?;
                out.push((path, stamp));
            }
        }
        Ok(())
    }

    /// Move a note into `.cairn/trash/` instead of deleting it.
    pub fn trash(&self, path: &Path) -> Result<PathBuf> {
        let trash = self.meta_dir().join("trash");
        fs::create_dir_all(&trash).map_err(io_err(&trash))?;
        let dest = trash.join(path.file_name().unwrap_or_default());
        fs::rename(path, &dest).map_err(io_err(path))?;
        Ok(dest)
    }
}
