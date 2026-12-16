//! `tn`: capture and find notes from the terminal.

mod editor;
mod output;

use std::fs;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;

use anstream::{eprintln, println};
use anyhow::{Context, Result, bail};
use cairn_core::{Hit, Kind, NewNote, Note, Notebook, Order, Query, Source, SourceType, Status};
use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(name = "tn", version, about = "Cairn: capture, link and find notes")]
struct Cli {
    /// Vault folder [default: ~/cairn]
    #[arg(long, env = "CAIRN_VAULT", global = true)]
    vault: Option<PathBuf>,

    /// Print JSON instead of text
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Save a new note (text, "-" for stdin, or nothing to open your editor)
    #[command(visible_alias = "a")]
    Add(AddArgs),
    /// Search notes, best match first
    #[command(visible_alias = "f", after_help = QUERY_HELP)]
    Find {
        /// Words and filters, e.g. borrow checker kind:fix #rust
        query: Vec<String>,
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// List recent notes
    #[command(visible_alias = "ls")]
    List(ListArgs),
    /// List notes waiting in the inbox
    Inbox {
        #[arg(short = 'n', long, default_value_t = 50)]
        limit: usize,
    },
    /// Print a note
    Show { id: String },
    /// Open a note in your editor
    #[command(visible_alias = "edit")]
    Open { id: String },
    /// Change a note's status, priority, kind, title or tags
    Set(SetArgs),
    /// Mark a note as done
    Done { id: String },
    /// Move a note to the trash (.cairn/trash)
    Rm { id: String },
    /// Go through notes due for review: done, snooze, keep, archive or open
    Review {
        #[arg(short = 'n', long, default_value_t = 10)]
        limit: usize,
    },
    /// Push a note's next review out (default: by the schedule, 3/7/21/60 days)
    Snooze { id: String, days: Option<i64> },
    /// Bring in notes from Google Keep or stray note files (dry run unless --apply)
    #[command(subcommand)]
    Import(ImportSource),
    /// List tags and how many notes use them
    Tags,
    /// Rebuild the search index from the files
    Reindex,
    /// Show where the vault is and how many notes it has
    Where,
}

const QUERY_HELP: &str = "\
Query syntax:
  borrow checker       words (prefix match: \"borr\" finds \"borrow\")
  \"exact phrase\"       phrase
  -word                exclude
  kind:fix             note | snippet | idea | fix | todo
  is:inbox             inbox | active | done | archived (archived hidden otherwise)
  #rust  tag:rust      tag
  repo:my-project      captured inside that git repo
  from:claude          manual | terminal | web | claude | phone, or a domain like from:docs.rs
  p:2                  priority 2 or higher
  after:2026-11-01  before:2026-12-01";

#[derive(Args)]
struct AddArgs {
    /// Note text. Use "-" to read stdin; leave out to write in your editor.
    text: Vec<String>,
    /// Tags, comma-separated or repeated
    #[arg(short, long, value_delimiter = ',')]
    tag: Vec<String>,
    /// note | snippet | idea | fix | todo [default: snippet with --url, else note]
    #[arg(short, long, value_parser = parse::<Kind>)]
    kind: Option<Kind>,
    /// Your rank, 0-3
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=3))]
    priority: Option<u8>,
    /// Title [default: first line of the text]
    #[arg(long)]
    title: Option<String>,
    /// Where it came from
    #[arg(short, long)]
    url: Option<String>,
    /// How it was captured
    #[arg(long, value_parser = parse::<SourceType>, default_value = "terminal")]
    from: SourceType,
    /// Don't record the current git repo and branch
    #[arg(long)]
    no_context: bool,
    /// Open the note in your editor after saving
    #[arg(short, long)]
    edit: bool,
}

#[derive(Subcommand)]
enum ImportSource {
    /// Google Keep, from a Google Takeout export (the Takeout or Keep folder, unzipped)
    Keep {
        path: PathBuf,
        /// Actually import (otherwise just show what would be imported)
        #[arg(long)]
        apply: bool,
    },
    /// Stray note.md / notes.md / todo.md / ideas.md files under a folder, e.g. F:\
    Scan {
        root: PathBuf,
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Args)]
struct ListArgs {
    #[arg(short = 'n', long, default_value_t = 20)]
    limit: usize,
    #[arg(short, long, value_parser = parse::<Status>)]
    status: Option<Status>,
    #[arg(short, long, value_parser = parse::<Kind>)]
    kind: Option<Kind>,
    /// Only notes with this tag
    #[arg(short, long)]
    tag: Option<String>,
}

#[derive(Args)]
struct SetArgs {
    id: String,
    #[arg(short, long, value_parser = parse::<Status>)]
    status: Option<Status>,
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=3))]
    priority: Option<u8>,
    #[arg(short, long, value_parser = parse::<Kind>)]
    kind: Option<Kind>,
    #[arg(long)]
    title: Option<String>,
    /// Add tags
    #[arg(short, long, value_delimiter = ',')]
    tag: Vec<String>,
    /// Remove tags
    #[arg(long, value_delimiter = ',')]
    untag: Vec<String>,
    #[arg(short, long)]
    url: Option<String>,
}

/// clap value parser for the core's string enums.
fn parse<T: FromStr<Err = cairn_core::Error>>(s: &str) -> Result<T, String> {
    s.parse().map_err(|e: cairn_core::Error| e.to_string())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let red = anstyle::AnsiColor::Red.on_default().bold();
            eprintln!("{red}error{red:#}: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let root = cli
        .vault
        .clone()
        .unwrap_or_else(cairn_core::vault::Vault::default_root);
    let (mut nb, report) = Notebook::open(&root)
        .with_context(|| format!("could not open vault at {}", root.display()))?;
    for (path, err) in &report.errors {
        eprintln!("warning: skipped {path}: {err}");
    }
    if report.adopted > 0 && !cli.json {
        output::dim(&format!(
            "adopted {} file(s) without frontmatter",
            report.adopted
        ));
    }
    let json = cli.json;

    match cli.command {
        Command::Add(args) => add(&mut nb, args, json),
        Command::Find { query, limit } => {
            let q = Query::parse(&query.join(" "))?;
            let hits = nb.search(&q, Order::Score, limit)?;
            print_hits(&hits, json, true)
        }
        Command::List(args) => {
            let q = Query {
                status: args.status,
                kind: args.kind,
                tags: args
                    .tag
                    .map(|t| cairn_core::links::normalize_tag(&t))
                    .into_iter()
                    .collect(),
                ..Query::default()
            };
            print_hits(&nb.search(&q, Order::Recent, args.limit)?, json, false)
        }
        Command::Inbox { limit } => {
            let q = Query {
                status: Some(Status::Inbox),
                ..Query::default()
            };
            let hits = nb.search(&q, Order::Recent, limit)?;
            if hits.is_empty() && !json {
                output::dim("inbox is empty");
                return Ok(());
            }
            print_hits(&hits, json, false)
        }
        Command::Show { id } => {
            let id = nb.resolve(&id)?;
            let path = nb.path_of(&id)?;
            nb.record_open(&id)?;
            if json {
                print_note_json(&nb.get(&id)?, &path)
            } else {
                output::note_file(&fs::read_to_string(&path)?);
                Ok(())
            }
        }
        Command::Open { id } => {
            let id = nb.resolve(&id)?;
            let path = nb.path_of(&id)?;
            nb.record_open(&id)?;
            editor::edit(&path)?;
            if nb.refresh()?.indexed > 0 {
                let note = nb.get(&id)?;
                output::saved("updated", &note.short_id(), &note.meta.title);
            }
            Ok(())
        }
        Command::Set(args) => set(&mut nb, args, json),
        Command::Done { id } => {
            let id = nb.resolve(&id)?;
            let note = nb.update(&id, |n| n.set_status(Status::Done))?;
            finish(&nb, &note, "done", json)
        }
        Command::Rm { id } => {
            let id = nb.resolve(&id)?;
            let note = nb.get(&id)?;
            let dest = nb.trash(&id)?;
            if json {
                println!("{}", serde_json::json!({ "id": id, "trashed_to": dest }));
            } else {
                output::saved("trashed", &note.short_id(), &note.meta.title);
            }
            Ok(())
        }
        Command::Reindex => {
            let r = nb.reindex()?;
            for (path, err) in &r.errors {
                eprintln!("warning: skipped {path}: {err}");
            }
            println!(
                "indexed {} notes ({} adopted, {} errors)",
                r.indexed,
                r.adopted,
                r.errors.len()
            );
            Ok(())
        }
        Command::Where => {
            let stats = nb.stats()?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "vault": nb.root(), "notes": stats.notes, "inbox": stats.inbox, "due": stats.due })
                );
            } else {
                println!("vault  {}", nb.root().display());
                println!(
                    "notes  {} ({} in inbox, {} due for review)",
                    stats.notes, stats.inbox, stats.due
                );
            }
            Ok(())
        }
        Command::Review { limit } => review(&mut nb, limit, json),
        Command::Snooze { id, days } => {
            let id = nb.resolve(&id)?;
            let note = nb.snooze(&id, days)?;
            let verb = format!(
                "until {}",
                note.meta
                    .resurface
                    .map(|d| d.to_string())
                    .unwrap_or_default()
            );
            if json {
                return print_note_json(&note, &nb.path_of(&id)?);
            }
            output::saved("snoozed", &note.short_id(), &note.meta.title);
            output::dim(&format!("         {verb}"));
            Ok(())
        }
        Command::Import(source) => import(&mut nb, source, json),
        Command::Tags => {
            let tags = nb.tags()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&tags)?);
            } else if tags.is_empty() {
                output::dim("no tags yet");
            } else {
                for t in tags {
                    println!("{:>5}  #{}", t.count, t.tag);
                }
            }
            Ok(())
        }
    }
}

fn add(nb: &mut Notebook, args: AddArgs, json: bool) -> Result<()> {
    let stdin = std::io::stdin();
    let body = if args.text == ["-"] || (args.text.is_empty() && !stdin.is_terminal()) {
        let mut buf = String::new();
        stdin
            .lock()
            .read_to_string(&mut buf)
            .context("reading stdin")?;
        buf
    } else if args.text.is_empty() {
        write_in_editor(nb)?
    } else {
        args.text.join(" ")
    };
    if body.trim().is_empty() {
        bail!("nothing to save: the note is empty");
    }

    let mut source = Source {
        kind: args.from,
        url: args.url.clone(),
        ..Source::default()
    };
    if !args.no_context
        && let Some(git) = std::env::current_dir()
            .ok()
            .and_then(|d| cairn_core::context::git_context(&d))
    {
        source.repo = Some(git.repo);
        source.branch = git.branch;
    }
    let kind = args.kind.unwrap_or(if args.url.is_some() {
        Kind::Snippet
    } else {
        Kind::Note
    });
    let note = nb.add(NewNote {
        body,
        title: args.title,
        kind,
        priority: args.priority.unwrap_or(0),
        tags: args.tag,
        source,
        ..NewNote::default()
    })?;

    let note = if args.edit {
        editor::edit(&nb.path_of(&note.meta.id)?)?;
        nb.refresh()?;
        nb.get(&note.meta.id)?
    } else {
        note
    };
    finish(nb, &note, "saved", json)
}

/// Write a new note in the editor, using a draft file that survives if something fails.
fn write_in_editor(nb: &Notebook) -> Result<String> {
    let draft = nb.meta_dir().join("draft.md");
    if !draft.exists() {
        fs::write(&draft, "")?;
    }
    editor::edit(&draft)?;
    let text = fs::read_to_string(&draft)?;
    fs::remove_file(&draft)?;
    Ok(text)
}

fn set(nb: &mut Notebook, args: SetArgs, json: bool) -> Result<()> {
    let nothing = args.status.is_none()
        && args.priority.is_none()
        && args.kind.is_none()
        && args.title.is_none()
        && args.tag.is_empty()
        && args.untag.is_empty()
        && args.url.is_none();
    if nothing {
        bail!("nothing to change (see `tn set --help`)");
    }
    let id = nb.resolve(&args.id)?;
    let note = nb.update(&id, |n| {
        if let Some(s) = args.status {
            n.set_status(s);
        }
        let m = &mut n.meta;
        if let Some(p) = args.priority {
            m.priority = p;
        }
        if let Some(k) = args.kind {
            m.kind = k;
        }
        if let Some(t) = args.title {
            m.title = t;
        }
        if let Some(u) = args.url {
            m.source.url = Some(u);
        }
        for t in args.tag.iter().map(|t| cairn_core::links::normalize_tag(t)) {
            if !t.is_empty() && !m.tags.contains(&t) {
                m.tags.push(t);
            }
        }
        let remove: Vec<String> = args
            .untag
            .iter()
            .map(|t| cairn_core::links::normalize_tag(t))
            .collect();
        m.tags.retain(|t| !remove.contains(t));
    })?;
    finish(nb, &note, "updated", json)
}

fn finish(nb: &Notebook, note: &Note, verb: &str, json: bool) -> Result<()> {
    let path = nb.path_of(&note.meta.id)?;
    if json {
        return print_note_json(note, &path);
    }
    output::saved(verb, &note.short_id(), &note.meta.title);
    output::dim(&format!("         {}", path.display()));
    Ok(())
}

fn print_note_json(note: &Note, path: &std::path::Path) -> Result<()> {
    let value = serde_json::json!({
        "id": note.meta.id,
        "short_id": note.short_id(),
        "path": path,
        "meta": note.meta,
        "body": note.body,
    });
    println!("{}", serde_json::to_string_pretty(&value)?);
    Ok(())
}

fn print_hits(hits: &[Hit], json: bool, with_snippets: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(hits)?);
        return Ok(());
    }
    if hits.is_empty() {
        output::dim("no notes found");
    }
    for hit in hits {
        output::hit_line(hit);
        if with_snippets && let Some(s) = hit.snippet.as_deref().filter(|s| !s.trim().is_empty()) {
            output::snippet_line(s);
        }
    }
    Ok(())
}

/// Walk through due notes one at a time. Without a terminal, just list them.
fn review(nb: &mut Notebook, limit: usize, json: bool) -> Result<()> {
    let due = nb.due(limit)?;
    if json || !std::io::stdin().is_terminal() {
        return print_hits(&due, json, false);
    }
    if due.is_empty() {
        output::dim("nothing due for review");
        return Ok(());
    }
    let total = due.len();
    for (i, hit) in due.into_iter().enumerate() {
        println!();
        output::dim(&format!("{}/{}", i + 1, total));
        output::hit_line(&hit);
        let note = nb.get(&hit.id)?;
        let stale_days = (chrono::Utc::now() - hit.updated).num_days();
        if hit.status == Status::Inbox && stale_days >= cairn_core::review::STALE_DAYS {
            output::dim(&format!(
                "        untouched for {stale_days} days: archive it, or act on it"
            ));
        }
        for line in note.body.lines().take(8) {
            println!("        {line}");
        }
        if note.body.lines().count() > 8 {
            output::dim("        …");
        }

        loop {
            let answer =
                prompt("[d]one  [s]nooze  [k]eep  [a]rchive  [o]pen  [enter] skip  [q]uit > ")?;
            let id = hit.id.as_str();
            match answer.as_str() {
                "d" => {
                    nb.update(id, |n| n.set_status(Status::Done))?;
                    output::dim("        done");
                }
                "s" => {
                    let n = nb.snooze(id, None)?;
                    output::dim(&format!(
                        "        back on {}",
                        n.meta.resurface.map(|d| d.to_string()).unwrap_or_default()
                    ));
                }
                "k" => {
                    // Keep: out of the inbox, but check on it again later.
                    nb.update(id, |n| {
                        n.set_status(Status::Active);
                        cairn_core::review::snooze(n, None);
                    })?;
                    output::dim("        kept (active)");
                }
                "a" => {
                    nb.update(id, |n| n.set_status(Status::Archived))?;
                    output::dim("        archived");
                }
                "o" => {
                    editor::edit(&nb.path_of(id)?)?;
                    nb.refresh()?;
                    continue;
                }
                "q" => return Ok(()),
                "" => {}
                _ => continue,
            }
            break;
        }
    }
    Ok(())
}

fn prompt(text: &str) -> Result<String> {
    use std::io::Write;
    anstream::print!("{text}");
    anstream::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_lowercase())
}

fn import(nb: &mut Notebook, source: ImportSource, json: bool) -> Result<()> {
    let (found, skipped, apply) = match source {
        ImportSource::Keep { path, apply } => {
            let (found, skipped) = cairn_core::import::keep(&path)
                .with_context(|| format!("reading Keep export at {}", path.display()))?;
            (found, skipped, apply)
        }
        ImportSource::Scan { root, apply } => {
            let (found, skipped) = cairn_core::import::scan(&root, nb.root())?;
            (found, skipped, apply)
        }
    };
    for (path, why) in &skipped {
        eprintln!("warning: skipped {}: {why}", path.display());
    }
    let (fresh, already) = nb.new_candidates(found)?;

    if !apply {
        if json {
            let list: Vec<_> = fresh
                .iter()
                .map(|c| serde_json::json!({ "key": c.key, "title": c.note.title, "origin": c.origin }))
                .collect();
            println!("{}", serde_json::to_string_pretty(&list)?);
            return Ok(());
        }
        for c in &fresh {
            println!(
                "  {}  {}",
                c.note.title.as_deref().unwrap_or("(untitled)"),
                c.origin.display()
            );
        }
        println!(
            "{} to import, {} already imported. Run again with --apply to import.",
            fresh.len(),
            already
        );
        return Ok(());
    }

    let notes = nb.import(fresh)?;
    if json {
        let ids: Vec<_> = notes.iter().map(|n| &n.meta.id).collect();
        println!(
            "{}",
            serde_json::json!({ "imported": ids, "already": already })
        );
    } else {
        for n in &notes {
            output::saved("imported", &n.short_id(), &n.meta.title);
        }
        println!("{} imported, {} already there", notes.len(), already);
    }
    Ok(())
}
