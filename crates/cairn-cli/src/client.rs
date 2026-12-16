//! Talking to the Cairn server: config, HTTP calls, and the offline queue.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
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
                anyhow!("the server at {} didn't answer in time", self.base)
            } else if e.is_connect() {
                anyhow!("can't reach the server at {}", self.base)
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
        bail!("{message}")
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

    /// Save a new note, failing fast so the caller can queue it.
    pub fn create_quick<T: DeserializeOwned>(&self, note: &NoteInput) -> Result<T> {
        self.send(
            self.request(reqwest::Method::POST, "/api/notes")
                .timeout(SAVE_TIMEOUT)
                .json(note),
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

fn queue_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("queue.jsonl"))
}

/// Keep a note that couldn't be sent; it goes out with the next command.
pub fn enqueue(note: &NoteInput) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(queue_path()?)?;
    writeln!(file, "{}", serde_json::to_string(note)?)?;
    Ok(())
}

pub fn queued() -> Result<Vec<NoteInput>> {
    let Ok(text) = fs::read_to_string(queue_path()?) else {
        return Ok(Vec::new());
    };
    Ok(text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect())
}

/// Send queued notes. Returns how many went out; the rest stay queued.
pub fn flush_queue(api: &Api) -> Result<usize> {
    let pending = queued()?;
    if pending.is_empty() {
        return Ok(0);
    }
    let mut sent = 0;
    let mut left = Vec::new();
    for note in pending {
        if left.is_empty() && api.create_quick::<serde_json::Value>(&note).is_ok() {
            sent += 1;
        } else {
            left.push(note);
        }
    }
    let text: String = left
        .iter()
        .filter_map(|n| serde_json::to_string(n).ok())
        .map(|l| l + "\n")
        .collect();
    fs::write(queue_path()?, text)?;
    Ok(sent)
}
