//! Opening a file in the user's editor and waiting for it to close.

use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// `$CAIRN_EDITOR`, `$VISUAL`, `$EDITOR`, then VS Code if installed, then a platform default.
fn editor_command() -> String {
    for var in ["CAIRN_EDITOR", "VISUAL", "EDITOR"] {
        if let Ok(cmd) = env::var(var)
            && !cmd.trim().is_empty()
        {
            return cmd;
        }
    }
    if on_path("code") {
        "code --wait".into()
    } else if cfg!(windows) {
        "notepad".into()
    } else {
        "vi".into()
    }
}

fn on_path(program: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    env::split_paths(&paths).any(|dir| {
        exts.iter()
            .any(|ext| dir.join(format!("{program}{ext}")).is_file())
    })
}

/// Open `path` in the editor and block until it exits.
pub fn edit(path: &Path) -> Result<()> {
    let cmdline = editor_command();
    let mut parts = cmdline.split_whitespace();
    let program = parts.next().context("editor command is empty")?;

    // On Windows go through cmd so `code` (a .cmd script) resolves.
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(program);
        c
    } else {
        Command::new(program)
    };
    let status = cmd
        .args(parts)
        .arg(path)
        .status()
        .with_context(|| format!("could not start editor '{cmdline}' (set CAIRN_EDITOR)"))?;
    if !status.success() {
        bail!("editor '{cmdline}' exited with {status}");
    }
    Ok(())
}
