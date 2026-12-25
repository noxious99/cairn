//! Talking to the Cairn server: config, HTTP calls, and the offline queue.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use cairn_core::note;
use cairn_core::points::NewPoint;
use cairn_server::api::NoteInput;
use reqwest::StatusCode;
use reqwest::blocking::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Saved in `<config dir>/cairn/config.json` (on Windows: `%APPDATA%\cairn`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub server: Option<String>,
    pub token: Option<String>,
    pub username: Option<String>,
}

pub fn config_dir() -> Result<PathBuf> {
    let dir = dirs::config_dir()
        .context("can't find a config folder")?
        .join("cairn");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

impl Config {
    pub fn load() -> Result<Config> {
        let path = config_dir()?.join("config.json");
        let mut config: Config = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("reading {}", path.display()))?,
            Err(_) => Config::default(),
        };
        if let Ok(server) = std::env::var("CAIRN_SERVER") {
            config.server = Some(server);
        }
        if let Ok(token) = std::env::var("CAIRN_TOKEN") {
            config.token = Some(token);
        }
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        let path = config_dir()?.join("config.json");
        fs::write(&path, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))
    }
}

pub struct Api {
    pub base: String,
    token: Option<String>,
    http: Client,
}

/// How long to wait before giving up. The server may be waking from sleep
/// (Render's free plan takes up to a minute), so reads wait long; new notes
/// give up sooner and go to the offline queue instead.
pub const READ_TIMEOUT: Duration = Duration::from_secs(90);
pub const SAVE_TIMEOUT: Duration = Duration::from_secs(15);

/// The server couldn't be reached, or is still starting: worth trying again.
#[derive(Debug)]
pub struct NoAnswer(String);
/// The server looked at it and won't have it: trying again won't help.
#[derive(Debug)]
pub struct Refused(String);

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for NoAnswer {}
impl std::error::Error for Refused {}

#[derive(Deserialize)]
struct ErrorBody {
    error: String,
}

impl Api {
    pub fn new(base: &str, token: Option<String>) -> Result<Api> {
        let http = Client::builder()
            .timeout(READ_TIMEOUT)
            .user_agent(concat!("tn/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Api {
            base: base.trim_end_matches('/').to_string(),
            token,
            http,
        })
    }

    /// Signed-in client from the saved config.
    pub fn from_config(config: &Config) -> Result<Api> {
        let server = config
            .server
            .as_deref()
            .ok_or_else(|| anyhow!("not signed in: run `tn login`"))?;
        if config.token.is_none() {
            bail!("not signed in: run `tn login`");
        }
        Api::new(server, config.token.clone())
    }

    fn request(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        let req = self.http.request(method, format!("{}{path}", self.base));
        match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        }
    }

    fn send<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T> {
        let resp = req.send().map_err(|e| {
            if e.is_timeout() {
                anyhow!(NoAnswer(format!(
                    "the server at {} didn't answer in time",
                    self.base
                )))
            } else if e.is_connect() {
                anyhow!(NoAnswer(format!("can't reach the server at {}", self.base)))
            } else {
                anyhow!(e)
            }
        })?;
        let status = resp.status();
        if status.is_success() {
            if status == StatusCode::NO_CONTENT {
                return Ok(serde_json::from_str("null")?);
            }
            return resp.json().context("unexpected reply from the server");
        }
        let message = resp
            .json::<ErrorBody>()
            .map(|b| b.error)
            .unwrap_or_else(|_| status.to_string());
        if status == StatusCode::UNAUTHORIZED && self.token.is_some() && message == "sign in first"
        {
            bail!("your session ended: run `tn login`");
        }
        Err(match status.as_u16() {
            400 | 413 | 422 => anyhow!(Refused(message)),
            429 | 500.. => anyhow!(NoAnswer(message)),
            _ => anyhow!(message),
        })
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.send(self.request(reqwest::Method::GET, path))
    }

    pub fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        self.send(self.request(reqwest::Method::POST, path).json(body))
    }

    pub fn patch<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        self.send(self.request(reqwest::Method::PATCH, path).json(body))
    }

    /// DELETE that returns a JSON body.
    pub fn send_delete_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.send(self.request(reqwest::Method::DELETE, path))
    }

    pub fn delete(&self, path: &str) -> Result<()> {
        self.send::<Option<()>>(self.request(reqwest::Method::DELETE, path))?;
        Ok(())
    }

    /// Save something new, giving up early since it's in the queue anyway.
    fn save<B: Serialize>(&self, path: &str, body: &B) -> Result<serde_json::Value> {
        self.send(
            self.request(reqwest::Method::POST, path)
                .timeout(SAVE_TIMEOUT)
                .json(body),
        )
    }
}

/// URL-encode a query-string value.
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// --------------------------------------------------------------- offline queue
//
// Whatever is saved goes into `queue.jsonl` before it's sent, and out of it once
// the server has it, so a crash or a lost answer loses nothing. Sending something
// twice is harmless: the server knows it by its id.

/// Something saved but not confirmed by the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Queued {
    Note(NoteInput),
    Point(NewPoint),
}

impl Queued {
    fn id(&self) -> Option<&str> {
        match self {
            Queued::Note(n) => n.id.as_deref(),
            Queued::Point(p) => p.id.as_deref(),
        }
    }

    /// Give it an id and the time it was saved, unless it has them.
    fn stamp(&mut self) {
        let (id, created) = match self {
            Queued::Note(n) => (&mut n.id, &mut n.created),
            Queued::Point(p) => (&mut p.id, &mut p.created),
        };
        id.get_or_insert_with(note::new_id);
        created.get_or_insert_with(note::now);
    }

    /// The words in it, for telling what wasn't accepted.
    fn text(&self) -> &str {
        match self {
            Queued::Note(n) => &n.body,
            Queued::Point(p) => &p.text,
        }
    }
}

fn read_line(line: &str) -> Option<Queued> {
    serde_json::from_str(line)
        .ok()
        // Before points there were only notes, written without saying so.
        .or_else(|| serde_json::from_str(line).ok().map(Queued::Note))
}

/// The queue's file, locked against other `tn`s until this is dropped.
struct Queue {
    path: PathBuf,
    _lock: fs::File,
}

impl Queue {
    fn open(dir: &Path) -> Result<Queue> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("queue.lock"))?;
        lock.lock().context("locking the queue")?;
        Ok(Queue {
            path: dir.join("queue.jsonl"),
            _lock: lock,
        })
    }

    /// What's waiting, oldest first, and lines that can't be read.
    fn read(&self) -> Result<(Vec<Queued>, Vec<String>)> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e).context("reading the queue"),
        };
        let mut items = Vec::new();
        let mut unread = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            match read_line(line) {
                Some(item) => items.push(item),
                None => unread.push(line.to_string()),
            }
        }
        Ok((items, unread))
    }

    /// Change what's waiting. The new file replaces the old in one step.
    fn update(&self, change: impl FnOnce(&mut Vec<Queued>)) -> Result<()> {
        let (mut items, unread) = self.read()?;
        change(&mut items);
        let mut text = String::new();
        for line in unread {
            text.push_str(&line);
            text.push('\n');
        }
        for item in &items {
            text.push_str(&serde_json::to_string(item)?);
            text.push('\n');
        }
        let new = self.path.with_extension("new");
        let mut file = fs::File::create(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&new, &self.path).context("writing the queue")
    }
}

/// Take something off the queue.
fn finished(dir: &Path, id: &str) -> Result<()> {
    Queue::open(dir)?.update(|items| items.retain(|i| i.id() != Some(id)))
}

fn send_one(api: &Api, item: &Queued) -> Result<serde_json::Value> {
    match item {
        Queued::Note(n) => api.save("/api/notes", n),
        Queued::Point(p) => api.save("/api/points", p),
    }
}

/// Keep it on this computer, then send it. `None`: the server didn't answer, so
/// it goes out with a later command.
pub fn save<T: DeserializeOwned>(api: &Api, mut item: Queued) -> Result<Option<T>> {
    let dir = config_dir()?;
    item.stamp();
    let id = item.id().unwrap_or_default().to_string();
    Queue::open(&dir)?.update(|items| items.push(item.clone()))?;
    match send_one(api, &item) {
        Ok(reply) => {
            finished(&dir, &id)?;
            Ok(Some(serde_json::from_value(reply)?))
        }
        Err(e) if e.is::<Refused>() => {
            finished(&dir, &id)?;
            Err(e)
        }
        Err(e) if e.is::<NoAnswer>() => Ok(None),
        Err(e) => Err(e.context("saved on this computer, but not sent")),
    }
}

pub fn queued() -> Result<usize> {
    Ok(Queue::open(&config_dir()?)?.read()?.0.len())
}

/// Send what's waiting. Returns how many went out; the rest stay queued.
pub fn flush_queue(api: &Api) -> Result<usize> {
    let dir = config_dir()?;
    if !dir.join("queue.jsonl").exists() {
        return Ok(0);
    }
    let waiting = {
        let queue = Queue::open(&dir)?;
        let (mut items, _) = queue.read()?;
        if items.iter().any(|i| i.id().is_none()) {
            items.iter_mut().for_each(Queued::stamp);
            queue.update(|all| *all = items.clone())?;
        }
        items
        // Unlocked here, so other commands needn't wait for the network.
    };
    let mut sent = 0;
    for item in waiting {
        let id = item.id().unwrap_or_default();
        match send_one(api, &item) {
            Ok(_) => sent += 1,
            Err(e) if e.is::<Refused>() => {
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("refused.jsonl"))?;
                writeln!(file, "{}", serde_json::to_string(&item)?)?;
                let start: String = item.text().chars().take(60).collect();
                anstream::eprintln!(
                    "warning: the server didn't accept \"{start}\" ({e}); it's in {}",
                    dir.join("refused.jsonl").display()
                );
            }
            Err(e) if sent == 0 => return Err(e),
            Err(_) => break,
        }
        finished(&dir, id)?;
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tn-{name}-{}", note::new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_queues_from_before_points() {
        let old = r#"{"body":"kept offline","tags":["rust"]}"#;
        let Some(Queued::Note(n)) = read_line(old) else {
            panic!("not a note")
        };
        assert_eq!(n.body, "kept offline");
        let point = Queued::Point(NewPoint {
            text: "why?".into(),
            ..NewPoint::default()
        });
        let line = serde_json::to_string(&point).unwrap();
        assert!(matches!(read_line(&line), Some(Queued::Point(p)) if p.text == "why?"));
    }

    #[test]
    fn several_at_once_lose_nothing() {
        let dir = folder("queue");
        fs::write(dir.join("queue.jsonl"), "not json\n").unwrap();
        std::thread::scope(|s| {
            for t in 0..4 {
                let dir = &dir;
                s.spawn(move || {
                    for i in 0..10 {
                        let mut item = Queued::Point(NewPoint {
                            text: format!("{t}-{i}"),
                            ..NewPoint::default()
                        });
                        item.stamp();
                        let id = item.id().unwrap().to_string();
                        Queue::open(dir).unwrap().update(|q| q.push(item)).unwrap();
                        if i % 2 == 0 {
                            finished(dir, &id).unwrap();
                        }
                    }
                });
            }
        });
        let (left, unread) = Queue::open(&dir).unwrap().read().unwrap();
        assert_eq!(left.len(), 20);
        assert_eq!(unread, ["not json"]); // kept for you to look at
        fs::remove_dir_all(&dir).unwrap();
    }
}
