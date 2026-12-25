//! Terminal output. `anstream` strips colors when piped and enables them on Windows consoles.

use anstream::println;
use anstyle::{AnsiColor, Style};
use cairn_core::library::PointView;
use cairn_core::model::{HIGHLIGHT_END, HIGHLIGHT_START};
use cairn_core::{Hit, Kind};
use chrono::{DateTime, Utc};

const DIM: Style = Style::new().dimmed();
const BOLD: Style = Style::new().bold();
const ID: Style = AnsiColor::Cyan.on_default();
const STAR: Style = AnsiColor::Yellow.on_default();
const MATCH: Style = AnsiColor::Yellow.on_default().bold();

fn kind_style(kind: Kind) -> Style {
    match kind {
        Kind::Fix => AnsiColor::Green.on_default(),
        Kind::Idea => AnsiColor::Magenta.on_default(),
        Kind::Snippet => AnsiColor::Blue.on_default(),
        Kind::Todo => AnsiColor::Red.on_default(),
        Kind::Note => Style::new(),
    }
}

/// "3m", "5h", "2d", "3w", or a date for anything older than ~3 months.
pub fn age(t: DateTime<Utc>) -> String {
    let secs = (Utc::now() - t).num_seconds().max(0);
    match secs {
        s if s < 60 => "now".into(),
        s if s < 3_600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3_600),
        s if s < 14 * 86_400 => format!("{}d", s / 86_400),
        s if s < 90 * 86_400 => format!("{}w", s / (7 * 86_400)),
        _ => t.format("%Y-%m-%d").to_string(),
    }
}

fn stars(priority: u8) -> String {
    format!("{:<3}", "★".repeat(priority.into()))
}

/// One line per note: `a1b2c3  fix      ★★  Title  #tag #tag  · docs.rs · 2d`
pub fn hit_line(hit: &Hit) {
    let mut extra = Vec::new();
    if !hit.tags.is_empty() {
        extra.push(
            hit.tags
                .iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    if let Some(d) = &hit.source_domain {
        extra.push(d.clone());
    } else if let Some(r) = &hit.source_repo {
        extra.push(r.rsplit(['/', '\\']).next().unwrap_or(r).to_string());
    }
    extra.push(age(hit.created));
    let ks = kind_style(hit.kind);
    println!(
        "{ID}{}{ID:#}  {ks}{:<7}{ks:#}  {STAR}{}{STAR:#} {BOLD}{}{BOLD:#}  {DIM}{}{DIM:#}",
        hit.short_id,
        hit.kind.as_str(),
        stars(hit.priority),
        hit.title,
        extra.join(" · "),
    );
}

/// One line per study point: `what is entropy?  #physics · thermo.pdf · 2d`
pub fn point_line(p: &PointView) {
    let mut extra = Vec::new();
    if let Some(s) = &p.point.subject {
        extra.push(format!("#{s}"));
    }
    extra.extend(p.place.clone());
    extra.push(age(p.point.created));
    if let Some(due) = p.point.due.filter(|_| !p.ready) {
        extra.push(format!("back {due}"));
    }
    println!(
        "{BOLD}{}{BOLD:#}  {DIM}{}{DIM:#}",
        p.label,
        extra.join(" · ")
    );
}

/// The matching excerpt under a search result, with matched words highlighted.
pub fn snippet_line(snippet: &str) {
    let flat = snippet
        .replace("[[", "")
        .replace("]]", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let styled = flat
        .replace(HIGHLIGHT_START, &MATCH.render().to_string())
        .replace(
            HIGHLIGHT_END,
            &format!("{}{}", MATCH.render_reset(), DIM.render()),
        );
    println!("        {DIM}{styled}{DIM:#}");
}

pub fn dim(text: &str) {
    println!("{DIM}{text}{DIM:#}");
}

pub fn saved(verb: &str, short_id: &str, title: &str) {
    let ok = AnsiColor::Green.on_default().bold();
    println!("{ok}{verb:>7}{ok:#}  {ID}{short_id}{ID:#}  {title}");
}

/// Print a note file: frontmatter dimmed, body plain.
pub fn note_file(text: &str) {
    let mut in_frontmatter = text.starts_with("---");
    for (i, line) in text.lines().enumerate() {
        if in_frontmatter {
            println!("{DIM}{line}{DIM:#}");
            if i > 0 && line.trim_end() == "---" {
                in_frontmatter = false;
            }
        } else {
            println!("{line}");
        }
    }
}
