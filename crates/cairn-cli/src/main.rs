//! `tn` ("take note"): capture and find notes from the terminal.
//! Talks to your Cairn server; run `tn login` first.

mod client;
mod editor;
mod output;

use std::collections::BTreeMap;
use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;

use anstream::{eprintln, println};
use anyhow::{Context, Result, bail};
use cairn_core::import::Candidate;
use cairn_core::library::{Library, PointView, Stored, Writes};
use cairn_core::points::{NewPoint, PointEdit, PointStatus};
use cairn_core::sync::{Outcome, Push, PushReply, StoredPoint};
use cairn_core::{Hit, Kind, Note, NotePatch, SourceType, Stats, Status, TagCount};
use cairn_server::api::{
    ChangePassword, CheckUsername, Credentials, ImportResult, NoteDto, NoteInput, Session,
    SnoozeBody, UpdateNote, User, UsernameStatus,
};
use clap::{Args, Parser, Subcommand};

use client::{Api, Config, Queued, encode};

#[derive(Parser)]
#[command(name = "tn", version, about = "Cairn: capture, link and find notes")]
struct Cli {
    /// Print JSON instead of text
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sign in, or create an account
    Login {
        /// Server address, e.g. https://cairn.onrender.com
        #[arg(long)]
        server: Option<String>,
    },
    /// Sign out on this computer
    Logout,
    /// Change your password
    Passwd,
    /// Save a new note (text, "-" for stdin, or nothing to open your editor)
    #[command(visible_alias = "a")]
    Add(AddArgs),
    /// Save one line to study later, apart from your notes
    #[command(visible_alias = "p")]
    Point(PointArgs),
    /// Go through your study points: got it, not yet, or write the answer
    Study {
        /// Only this subject
        subject: Option<String>,
        /// List them instead, with the ones coming back later
        #[arg(short, long)]
        list: bool,
    },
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
    /// Edit a note in your editor
    #[command(visible_alias = "edit")]
    Open { id: String },
    /// Change a note's status, priority, kind, title or tags
    Set(SetArgs),
    /// Mark a note as done
    Done { id: String },
    /// Move a note to the trash (kept 30 days; see `tn trash`)
    Rm { id: String },
    /// List the trash, or restore, delete or empty it
    Trash {
        #[command(subcommand)]
        action: Option<TrashAction>,
    },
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
    /// Save every note as a Markdown file in a folder
    Export { dir: PathBuf },
    /// List tags and how many notes use them
    Tags,
    /// Show the server, who you're signed in as, and your note counts
    #[command(visible_alias = "where")]
    Status,
}

const QUERY_HELP: &str = "\
Query syntax:
  borrow checker       words (prefix match: \"borr\" finds \"borrow\")
  \"exact phrase\"       phrase
  -word                exclude
  kind:fix             note | snippet | idea | fix | todo
  is:inbox             inbox | active | done | archived (archived hidden otherwise)
  is:due               due for review
  #rust  tag:rust      tag
  repo:my-project      captured inside that git repo
  from:claude          manual | terminal | web | claude | phone | import, or a domain like from:docs.rs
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
}

#[derive(Args)]
struct PointArgs {
    /// What to look at again; a #subject in it is where it goes. "-" reads stdin.
    #[arg(required = true)]
    text: Vec<String>,
    /// The topic to study it under [default: the one this source had last, or the
    /// last one used in the past two hours]
    #[arg(short, long)]
    subject: Option<String>,
    /// The book, page or lecture it's from
    #[arg(short, long)]
    from: Option<String>,
    #[arg(short, long)]
    url: Option<String>,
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

#[derive(Subcommand)]
enum TrashAction {
    /// Take a note back out of the trash
    Restore { id: String },
    /// Delete a note in the trash for good
    Delete { id: String },
    /// Delete everything in the trash for good
    Empty {
        /// Don't ask first
        #[arg(long)]
        yes: bool,
    },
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
    let json = cli.json;
    let mut config = Config::load()?;
    match cli.command {
        Command::Login { server } => return login(&mut config, server),
        Command::Logout => return logout(&mut config),
        _ => {}
    }

    let api = Api::from_config(&config)?;
    if let Ok(sent) = client::flush_queue(&api)
        && sent > 0
        && !json
    {
        output::dim(&format!("sent {sent} saved earlier"));
    }

    match cli.command {
        Command::Login { .. } | Command::Logout => unreachable!(),
        Command::Passwd => passwd(&api),
        Command::Add(args) => add(&api, args, json),
        Command::Point(args) => point(&api, args, json),
        Command::Study { subject, list } => study(&api, subject, list, json),
        Command::Find { query, limit } => {
            let hits: Vec<Hit> = api.get(&format!(
                "/api/notes?order=score&limit={limit}&q={}",
                encode(&query.join(" "))
            ))?;
            print_hits(&hits, json, true)
        }
        Command::List(args) => {
            let mut q = Vec::new();
            if let Some(s) = args.status {
                q.push(format!("is:{s}"));
            }
            if let Some(k) = args.kind {
                q.push(format!("kind:{k}"));
            }
            if let Some(t) = args.tag {
                q.push(format!("tag:{t}"));
            }
            let hits: Vec<Hit> = api.get(&format!(
                "/api/notes?order=recent&limit={}&q={}",
                args.limit,
                encode(&q.join(" "))
            ))?;
            print_hits(&hits, json, false)
        }
        Command::Inbox { limit } => {
            let hits: Vec<Hit> =
                api.get(&format!("/api/notes?order=recent&limit={limit}&q=is:inbox"))?;
            if hits.is_empty() && !json {
                output::dim("inbox is empty");
                return Ok(());
            }
            print_hits(&hits, json, false)
        }
        Command::Show { id } => {
            let note = resolve(&api, &id)?;
            api.post::<_, Option<()>>(&format!("/api/notes/{}/open", note.id), &())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&note)?);
                return Ok(());
            }
            let backlinks = note.backlinks.clone();
            output::note_file(&note.into_note().to_markdown()?);
            if !backlinks.is_empty() {
                println!();
                output::dim("linked from:");
                for b in backlinks {
                    output::dim(&format!(
                        "  {}  {}",
                        cairn_core::note::short_id(&b.id),
                        b.title
                    ));
                }
            }
            Ok(())
        }
        Command::Open { id } => open(&api, &id, json),
        Command::Set(args) => set(&api, args, json),
        Command::Done { id } => {
            let note = resolve(&api, &id)?;
            let note = patch(
                &api,
                &note,
                NotePatch {
                    status: Some(Status::Done),
                    ..NotePatch::default()
                },
            )?;
            finish(&note, "done", json)
        }
        Command::Rm { id } => {
            let note = resolve(&api, &id)?;
            api.delete(&format!("/api/notes/{}", note.id))?;
            if json {
                println!("{}", serde_json::json!({ "id": note.id, "trashed": true }));
            } else {
                output::saved("trashed", &note.short_id, &note.meta.title);
            }
            Ok(())
        }
        Command::Trash { action } => trash(&api, action, json),
        Command::Review { limit } => review(&api, limit, json),
        Command::Snooze { id, days } => {
            let note = resolve(&api, &id)?;
            let note: NoteDto = api.post(
                &format!("/api/notes/{}/snooze", note.id),
                &SnoozeBody { days },
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&note)?);
                return Ok(());
            }
            output::saved("snoozed", &note.short_id, &note.meta.title);
            if let Some(d) = note.meta.resurface {
                output::dim(&format!("         until {d}"));
            }
            Ok(())
        }
        Command::Import(source) => import(&api, source, json),
        Command::Export { dir } => export(&api, &dir, json),
        Command::Tags => {
            let tags: Vec<TagCount> = api.get("/api/tags")?;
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
        Command::Status => {
            let user: User = api.get("/api/auth/me")?;
            let stats: Stats = api.get("/api/stats")?;
            let queued = client::queued()?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "server": api.base, "user": user, "stats": stats, "queued": queued })
                );
            } else {
                println!("server  {}", api.base);
                println!("user    {}", user.username);
                println!(
                    "notes   {} ({} in inbox, {} due for review)",
                    stats.notes, stats.inbox, stats.due
                );
                if stats.study > 0 {
                    println!("study   {} point(s) (`tn study`)", stats.study);
                }
                if stats.trash > 0 {
                    println!("trash   {} (`tn trash`)", stats.trash);
                }
                if queued > 0 {
                    println!("queued  {queued} not sent yet");
                }
            }
            Ok(())
        }
    }
}

// --------------------------------------------------------------------- account

fn prompt(text: &str) -> Result<String> {
    anstream::print!("{text}");
    anstream::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

fn device_name() -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "computer".into());
    format!("tn on {host}")
}

fn login(config: &mut Config, server: Option<String>) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        bail!("`tn login` needs a terminal");
    }
    let default_server = server
        .clone()
        .or(config.server.clone())
        .unwrap_or_else(|| "http://127.0.0.1:8080".into());
    let server = match server {
        Some(s) => s,
        None => {
            let answer = prompt(&format!("Server [{default_server}]: "))?;
            if answer.is_empty() {
                default_server
            } else {
                answer
            }
        }
    };
    let api = Api::new(&server, None)?;

    let username = loop {
        let name = prompt("Username: ")?;
        let status: UsernameStatus = api.post(
            "/api/auth/check",
            &CheckUsername {
                username: name.clone(),
            },
        )?;
        if !status.valid {
            println!("Usernames are 3-32 characters: a-z, 0-9, '.', '_' or '-'.");
            continue;
        }
        if status.exists {
            println!("Welcome back, {}.", name.to_lowercase());
            break (name, false);
        }
        if !status.signup_open {
            println!("There's no account '{name}', and this server isn't taking new ones.");
            continue;
        }
        let answer = prompt(&format!(
            "There's no account '{}'. Create it? [Y/n] ",
            name.to_lowercase()
        ))?;
        if answer.is_empty() || answer.eq_ignore_ascii_case("y") {
            break (name, true);
        }
    };

    let (name, create) = username;
    let session: Session = if create {
        let password = loop {
            let p = rpassword::prompt_password("Choose a password (8+ characters): ")?;
            if p.chars().count() < cairn_server::auth::MIN_PASSWORD {
                println!("Too short.");
                continue;
            }
            if rpassword::prompt_password("Type it again: ")? != p {
                println!("They don't match.");
                continue;
            }
            break p;
        };
        api.post(
            "/api/auth/register",
            &Credentials {
                username: name,
                password,
                device: Some(device_name()),
            },
        )?
    } else {
        let password = rpassword::prompt_password("Password: ")?;
        api.post(
            "/api/auth/login",
            &Credentials {
                username: name,
                password,
                device: Some(device_name()),
            },
        )?
    };

    config.server = Some(api.base.clone());
    config.token = Some(session.token);
    config.username = Some(session.user.username.clone());
    config.save()?;
    output::saved(
        if create { "created" } else { "signed in" },
        "",
        &format!("as {} on {}", session.user.username, api.base),
    );
    Ok(())
}

fn logout(config: &mut Config) -> Result<()> {
    if let Ok(api) = Api::from_config(config) {
        let _ = api.post::<_, Option<()>>("/api/auth/logout", &());
    }
    config.token = None;
    config.save()?;
    println!("signed out");
    Ok(())
}

fn passwd(api: &Api) -> Result<()> {
    let current = rpassword::prompt_password("Current password: ")?;
    let new = rpassword::prompt_password("New password (8+ characters): ")?;
    if rpassword::prompt_password("Type it again: ")? != new {
        bail!("they don't match");
    }
    api.post::<_, Option<()>>("/api/auth/password", &ChangePassword { current, new })?;
    println!("password changed; other devices were signed out");
    Ok(())
}

// ----------------------------------------------------------------------- notes

fn resolve(api: &Api, id: &str) -> Result<NoteDto> {
    api.get(&format!("/api/resolve/{}", encode(id.trim())))
}

fn patch(api: &Api, note: &NoteDto, patch: NotePatch) -> Result<NoteDto> {
    api.patch(
        &format!("/api/notes/{}", note.id),
        &UpdateNote {
            patch,
            version: Some(note.version),
        },
    )
}

fn add(api: &Api, args: AddArgs, json: bool) -> Result<()> {
    let stdin = std::io::stdin();
    let body = if args.text == ["-"] || (args.text.is_empty() && !stdin.is_terminal()) {
        let mut buf = String::new();
        stdin
            .lock()
            .read_to_string(&mut buf)
            .context("reading stdin")?;
        buf
    } else if args.text.is_empty() {
        write_in_editor()?
    } else {
        args.text.join(" ")
    };
    if body.trim().is_empty() {
        bail!("nothing to save: the note is empty");
    }

    let mut input = NoteInput {
        body,
        title: args.title,
        kind: args.kind,
        priority: args.priority,
        tags: args.tag,
        url: args.url,
        source: Some(args.from),
        ..NoteInput::default()
    };
    if !args.no_context
        && let Some(git) = std::env::current_dir()
            .ok()
            .and_then(|d| cairn_core::context::git_context(&d))
    {
        input.repo = Some(git.repo);
        input.branch = git.branch;
    }

    match client::save::<NoteDto>(api, Queued::Note(input))? {
        Some(note) => finish(&note, "saved", json),
        None => kept(json),
    }
}

/// Said when the server didn't answer.
fn kept(json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::json!({ "queued": true }));
    } else {
        output::saved(
            "queued",
            "",
            "the server didn't answer; it'll be sent next time",
        );
    }
    Ok(())
}

// ---------------------------------------------------------------- study points

fn point(api: &Api, args: PointArgs, json: bool) -> Result<()> {
    let text = if args.text == ["-"] {
        std::io::read_to_string(std::io::stdin()).context("reading stdin")?
    } else {
        args.text.join(" ")
    };
    let new = NewPoint {
        text,
        subject: args.subject,
        source: args.from,
        url: args.url,
        ..NewPoint::default()
    };
    match client::save::<PointView>(api, Queued::Point(new))? {
        None => kept(json),
        Some(p) if json => {
            println!("{}", serde_json::to_string_pretty(&p)?);
            Ok(())
        }
        Some(p) => {
            let subject = p.point.subject.as_deref();
            output::saved(
                "to study",
                "",
                &format!(
                    "{}  {}",
                    p.label,
                    subject.map_or("(no subject)".into(), |s| format!("#{s}"))
                ),
            );
            Ok(())
        }
    }
}

/// Send what a [`Library`] made of a decision.
fn push(api: &Api, w: Writes) -> Result<()> {
    let reply: PushReply = api.post(
        "/api/changes",
        &Push {
            since: None,
            changes: w.changes,
        },
    )?;
    for r in reply.results {
        if r.outcome == Outcome::Refused {
            bail!("{}", r.message.unwrap_or_else(|| "not accepted".into()));
        }
    }
    Ok(())
}

fn study(api: &Api, subject: Option<String>, list: bool, json: bool) -> Result<()> {
    let subject = subject.map(|s| cairn_core::links::normalize_tag(&s));
    let mut points: Vec<PointView> = api.get("/api/points")?;
    points.retain(|p| {
        p.point.status == PointStatus::Open
            && (list || p.ready)
            && (subject.is_none() || p.point.subject == subject)
    });
    if json {
        println!("{}", serde_json::to_string_pretty(&points)?);
        return Ok(());
    }
    if points.is_empty() {
        output::dim("nothing to study now");
        return Ok(());
    }
    if list || !std::io::stdin().is_terminal() {
        for p in &points {
            output::point_line(p);
        }
        return Ok(());
    }
    // The same rules as in the app, over just these points.
    let library = Library::load(Stored {
        points: points
            .iter()
            .map(|p| StoredPoint {
                point: p.point.clone(),
                seq: 0,
            })
            .collect(),
        ..Stored::default()
    });
    let total = points.len();
    for (i, p) in points.iter().enumerate() {
        println!();
        output::dim(&format!("{}/{}", i + 1, total));
        output::point_line(p);
        if !p.point.text.is_empty()
            && let Some(quote) = &p.point.quote
        {
            for line in quote.lines().take(8) {
                output::dim(&format!("  > {line}"));
            }
        }
        if let Some(url) = &p.point.url {
            output::dim(&format!("  {url}"));
        }
        let id = p.point.id.as_str();
        loop {
            let answer =
                prompt("[g]ot it  [n]ot yet  [w]rite the answer  [enter] skip  [q]uit > ")?
                    .to_lowercase();
            match answer.as_str() {
                "g" => {
                    let done = PointEdit {
                        status: Some(PointStatus::Done),
                        ..PointEdit::default()
                    };
                    push(api, library.edit_point(id, done))?;
                }
                "n" => {
                    let w = library.not_yet(id)?;
                    push(api, w)?;
                    output::dim("  back tomorrow, or later if you've put it off before");
                }
                "w" => {
                    let text = write_in_editor()?;
                    if text.trim().is_empty() {
                        output::dim("  nothing written");
                        continue;
                    }
                    push(api, library.answer(id, &text)?)
                        .with_context(|| format!("your answer wasn't saved:\n{text}\n"))?;
                    output::dim("  saved as a note");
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

/// Write a new note in the editor, using a draft file that survives if something fails.
fn write_in_editor() -> Result<String> {
    let draft = client::config_dir()?.join("draft.md");
    if !draft.exists() {
        fs::write(&draft, "")?;
    }
    editor::edit(&draft)?;
    let text = fs::read_to_string(&draft)?;
    fs::remove_file(&draft)?;
    Ok(text)
}

/// Edit the whole note (frontmatter and body) as a Markdown file.
fn open(api: &Api, id: &str, json: bool) -> Result<()> {
    let note = resolve(api, id)?;
    let _ = api.post::<_, Option<()>>(&format!("/api/notes/{}/open", note.id), &());
    let path = client::config_dir()?.join(format!("edit-{}.md", note.short_id));
    let original = note.clone().into_note().to_markdown()?;
    fs::write(&path, &original)?;
    editor::edit(&path)?;
    let edited = fs::read_to_string(&path)?;
    if edited == original {
        fs::remove_file(&path)?;
        output::dim("no changes");
        return Ok(());
    }
    let parsed = Note::parse(&edited).context("couldn't read the edited note")?;
    let changes = NotePatch {
        title: Some(parsed.meta.title),
        body: Some(parsed.body),
        kind: Some(parsed.meta.kind),
        status: Some(parsed.meta.status),
        priority: Some(parsed.meta.priority),
        tags: Some(parsed.meta.tags),
        url: Some(parsed.meta.source.url.unwrap_or_default()),
    };
    match patch(api, &note, changes) {
        Ok(updated) => {
            fs::remove_file(&path)?;
            finish(&updated, "updated", json)
        }
        Err(e) => Err(e.context(format!("your edit is saved in {}", path.display()))),
    }
}

fn set(api: &Api, args: SetArgs, json: bool) -> Result<()> {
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
    let note = resolve(api, &args.id)?;
    let tags = if args.tag.is_empty() && args.untag.is_empty() {
        None
    } else {
        let remove: Vec<String> = args
            .untag
            .iter()
            .map(|t| cairn_core::links::normalize_tag(t))
            .collect();
        let mut tags: Vec<String> = note
            .meta
            .tags
            .iter()
            .filter(|t| !remove.contains(t))
            .cloned()
            .collect();
        tags.extend(args.tag);
        Some(tags)
    };
    let updated = patch(
        api,
        &note,
        NotePatch {
            title: args.title,
            kind: args.kind,
            status: args.status,
            priority: args.priority,
            tags,
            url: args.url,
            body: None,
        },
    )?;
    finish(&updated, "updated", json)
}

fn finish(note: &NoteDto, verb: &str, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(note)?);
    } else {
        output::saved(verb, &note.short_id, &note.meta.title);
    }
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
fn review(api: &Api, limit: usize, json: bool) -> Result<()> {
    let due: Vec<Hit> = api.get(&format!("/api/review?limit={limit}"))?;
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
        let mut note: NoteDto = api.get(&format!("/api/notes/{}", hit.id))?;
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
                prompt("[d]one  [s]nooze  [k]eep  [a]rchive  [o]pen  [enter] skip  [q]uit > ")?
                    .to_lowercase();
            let set_status = |note: &NoteDto, status| {
                patch(
                    api,
                    note,
                    NotePatch {
                        status: Some(status),
                        ..NotePatch::default()
                    },
                )
            };
            match answer.as_str() {
                "d" => {
                    set_status(&note, Status::Done)?;
                    output::dim("        done");
                }
                "s" => {
                    let n: NoteDto = api.post(
                        &format!("/api/notes/{}/snooze", note.id),
                        &SnoozeBody::default(),
                    )?;
                    output::dim(&format!(
                        "        back on {}",
                        n.meta.resurface.map(|d| d.to_string()).unwrap_or_default()
                    ));
                }
                "k" => {
                    // Keep: out of the inbox, but check on it again later.
                    set_status(&note, Status::Active)?;
                    api.post::<_, NoteDto>(
                        &format!("/api/notes/{}/snooze", note.id),
                        &SnoozeBody::default(),
                    )?;
                    output::dim("        kept (active)");
                }
                "a" => {
                    set_status(&note, Status::Archived)?;
                    output::dim("        archived");
                }
                "o" => {
                    open(api, &note.id, false)?;
                    note = api.get(&format!("/api/notes/{}", note.id))?;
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

// ----------------------------------------------------------------------- trash

/// A trashed note by the end of its id (the 6-character short id) or part of its title.
fn find_trashed(trashed: &[Hit], fragment: &str) -> Result<Hit> {
    let upper = fragment.trim().to_uppercase();
    let lower = fragment.trim().to_lowercase();
    let mut found: Vec<&Hit> = trashed.iter().filter(|h| h.id.ends_with(&upper)).collect();
    if found.is_empty() {
        found = trashed
            .iter()
            .filter(|h| h.title.to_lowercase().contains(&lower))
            .collect();
    }
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => bail!("nothing in the trash matches '{fragment}'"),
        _ => bail!("'{fragment}' matches several notes in the trash; use the id"),
    }
}

fn trash(api: &Api, action: Option<TrashAction>, json: bool) -> Result<()> {
    let trashed: Vec<Hit> = api.get("/api/trash")?;
    match action {
        None => {
            if json {
                println!("{}", serde_json::to_string_pretty(&trashed)?);
            } else if trashed.is_empty() {
                output::dim("trash is empty");
            } else {
                for hit in &trashed {
                    output::hit_line(hit);
                }
                output::dim("notes are deleted for good 30 days after they were trashed");
            }
            Ok(())
        }
        Some(TrashAction::Restore { id }) => {
            let hit = find_trashed(&trashed, &id)?;
            let note: NoteDto = api.post(&format!("/api/notes/{}/restore", hit.id), &())?;
            finish(&note, "restored", json)
        }
        Some(TrashAction::Delete { id }) => {
            let hit = find_trashed(&trashed, &id)?;
            api.delete(&format!("/api/trash/{}", hit.id))?;
            if json {
                println!("{}", serde_json::json!({ "id": hit.id, "deleted": true }));
            } else {
                output::saved(
                    "deleted",
                    &hit.short_id,
                    &format!("{} (for good)", hit.title),
                );
            }
            Ok(())
        }
        Some(TrashAction::Empty { yes }) => {
            if trashed.is_empty() {
                output::dim("trash is already empty");
                return Ok(());
            }
            if !yes {
                if !std::io::stdin().is_terminal() {
                    bail!("add --yes to empty the trash without asking");
                }
                let answer = prompt(&format!(
                    "Delete {} note(s) in the trash for good? [y/N] ",
                    trashed.len()
                ))?;
                if !answer.eq_ignore_ascii_case("y") {
                    println!("kept");
                    return Ok(());
                }
            }
            let result: serde_json::Value = api.send_delete_json("/api/trash")?;
            if json {
                println!("{result}");
            } else {
                println!("trash emptied: {} deleted for good", result["deleted"]);
            }
            Ok(())
        }
    }
}

// ------------------------------------------------------------- import / export

fn to_input(c: Candidate) -> NoteInput {
    let n = c.note;
    NoteInput {
        id: None,
        body: n.body,
        title: n.title,
        kind: Some(n.kind),
        status: Some(n.status),
        priority: Some(n.priority),
        tags: n.tags,
        url: n.source.url,
        source: Some(n.source.kind),
        source_title: n.source.title,
        repo: n.source.repo,
        branch: n.source.branch,
        created: n.created,
        updated: c.updated,
        imported: n.imported,
    }
}

fn import(api: &Api, source: ImportSource, json: bool) -> Result<()> {
    let (found, skipped, apply) = match source {
        ImportSource::Keep { path, apply } => {
            let (found, skipped) = cairn_core::import::keep(&path)
                .with_context(|| format!("reading Keep export at {}", path.display()))?;
            (found, skipped, apply)
        }
        ImportSource::Scan { root, apply } => {
            let exclude = client::config_dir()?;
            let (found, skipped) = cairn_core::import::scan(&root, &exclude)?;
            (found, skipped, apply)
        }
    };
    for (path, why) in &skipped {
        eprintln!("warning: skipped {}: {why}", path.display());
    }
    let attachments: usize = found.iter().map(|c| c.attachments.len()).sum();

    if !apply {
        if json {
            let list: Vec<_> = found
                .iter()
                .map(|c| serde_json::json!({ "key": c.key, "title": c.note.title, "origin": c.origin }))
                .collect();
            println!("{}", serde_json::to_string_pretty(&list)?);
            return Ok(());
        }
        for c in &found {
            println!(
                "  {}  {}",
                c.note.title.as_deref().unwrap_or("(untitled)"),
                c.origin.display()
            );
        }
        println!(
            "{} found. Run again with --apply to import; ones imported before are skipped.",
            found.len()
        );
        if attachments > 0 {
            println!(
                "{attachments} attachment(s) (images) aren't imported: Cairn stores text only."
            );
        }
        return Ok(());
    }

    let inputs: Vec<NoteInput> = found.into_iter().map(to_input).collect();
    let mut total = ImportResult {
        imported: 0,
        skipped: 0,
    };
    for chunk in inputs.chunks(500) {
        let r: ImportResult = api.post("/api/import", &chunk)?;
        total.imported += r.imported;
        total.skipped += r.skipped;
    }
    if json {
        println!("{}", serde_json::to_string(&total)?);
    } else {
        println!(
            "{} imported, {} already there",
            total.imported, total.skipped
        );
    }
    Ok(())
}

fn export(api: &Api, dir: &std::path::Path, json: bool) -> Result<()> {
    let notes: Vec<NoteDto> = api.get("/api/export")?;
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    for dto in &notes {
        let note = dto.clone().into_note();
        let path = dir.join(note.file_name());
        fs::write(&path, note.to_markdown()?)
            .with_context(|| format!("writing {}", path.display()))?;
    }
    let points: Vec<PointView> = api.get("/api/points")?;
    if !points.is_empty() {
        let path = dir.join("study-points.md");
        fs::write(&path, points_markdown(&points))
            .with_context(|| format!("writing {}", path.display()))?;
    }
    if json {
        println!(
            "{}",
            serde_json::json!({ "exported": notes.len(), "points": points.len(), "dir": dir })
        );
    } else {
        println!(
            "exported {} notes and {} study points to {}",
            notes.len(),
            points.len(),
            dir.display()
        );
    }
    Ok(())
}

/// Study points as one Markdown checklist, under their subjects.
fn points_markdown(points: &[PointView]) -> String {
    let mut by_subject: BTreeMap<&str, Vec<&PointView>> = BTreeMap::new();
    for p in points {
        by_subject
            .entry(p.point.subject.as_deref().unwrap_or("No subject"))
            .or_default()
            .push(p);
    }
    let mut out = String::from("# Study points\n");
    for (subject, points) in by_subject {
        out.push_str(&format!("\n## {subject}\n\n"));
        for p in points {
            let tick = if p.point.status == PointStatus::Done {
                'x'
            } else {
                ' '
            };
            let text = if p.point.text.is_empty() {
                &p.label
            } else {
                &p.point.text
            };
            out.push_str(&format!("- [{tick}] {}", text.replace('\n', "\n  ")));
            match (&p.place, &p.point.url) {
                (Some(place), Some(url)) => out.push_str(&format!(" ([{place}]({url}))")),
                (Some(place), None) => out.push_str(&format!(" ({place})")),
                _ => {}
            }
            out.push('\n');
            // Without words of its own, the quote is already the text.
            let quote = p.point.quote.as_deref().filter(|q| *q != text);
            for line in quote.iter().flat_map(|q| q.lines()) {
                out.push_str(&format!("  > {line}\n"));
            }
        }
    }
    out
}
