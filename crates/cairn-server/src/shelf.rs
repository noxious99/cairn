//! The Shelf: links and bits of text in transit between your devices.
//!
//! Put something on it from one device, take it off on another. Items aren't
//! notes (no search, review or graph) and are dropped after [`KEEP_DAYS`] days.
//!
//! Devices keep their copy of the shelf current with a long poll:
//! `GET /api/shelf?rev=<n>&wait=<s>` answers at once if the shelf changed since
//! `rev`, else holds the request until it does or `wait` runs out. Waiting touches
//! only memory, so an idle database can go to sleep. The server is one process,
//! so this in-memory hub sees every change. A second hub does the same for notes
//! and points (`GET /api/sync`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::watch;

use crate::api::ShelfInput;
use crate::error::{ApiError, Result};

/// Items are dropped after this many days.
pub const KEEP_DAYS: i32 = 7;

/// At most this many items per person; the oldest go first.
pub const MAX_ITEMS: i64 = 100;

/// The longest a device may hold a request open.
pub const MAX_WAIT: Duration = Duration::from_secs(60);

/// Longest text an item may hold; anything bigger belongs in a note.
pub const MAX_TEXT: usize = 20_000;

/// Each person's change counter, which waiting devices watch.
pub struct Hub {
    revs: Mutex<HashMap<String, watch::Sender<u64>>>,
    /// Where counters start. Taken from the clock, so a device holding a counter
    /// from before a restart never mistakes it for a current one.
    base: u64,
    /// Set when the server is stopping, so waiting requests end at once.
    closing: watch::Sender<bool>,
}

impl Default for Hub {
    fn default() -> Self {
        let base = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_millis() as u64);
        Hub {
            revs: Mutex::new(HashMap::new()),
            base,
            closing: watch::Sender::new(false),
        }
    }
}

impl Hub {
    /// Watch this person's shelf.
    pub fn subscribe(&self, user_id: &str) -> watch::Receiver<u64> {
        let mut revs = self.revs.lock().expect("shelf hub lock");
        revs.entry(user_id.to_string())
            .or_insert_with(|| watch::Sender::new(self.base))
            .subscribe()
    }

    /// The shelf changed: wake every device waiting on it.
    pub fn changed(&self, user_id: &str) {
        let mut revs = self.revs.lock().expect("shelf hub lock");
        revs.entry(user_id.to_string())
            .or_insert_with(|| watch::Sender::new(self.base))
            .send_modify(|r| *r += 1);
    }

    /// Hold on until the counter differs from `rev`, for at most `wait` seconds.
    /// The counter to send next time, or `None` if nothing happened.
    pub async fn wait(&self, user_id: &str, rev: Option<u64>, wait: Option<u64>) -> Option<u64> {
        let mut rx = self.subscribe(user_id);
        let current = *rx.borrow_and_update();
        if rev == Some(current) {
            let wait = Duration::from_secs(wait.unwrap_or(0)).min(MAX_WAIT);
            tokio::select! {
                r = tokio::time::timeout(wait, rx.changed()) => r.ok()?.ok()?,
                () = self.closed() => return None,
            }
        }
        // Read before the data is: a change in between makes the next request
        // answer at once rather than being missed.
        Some(*rx.borrow_and_update())
    }

    /// End every waiting request (the server is shutting down).
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// Resolves once [`Hub::close`] has been called.
    pub async fn closed(&self) {
        let mut rx = self.closing.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }
}

/// Whether `url` is an http(s) link: the only kind devices will open.
pub fn is_web_link(url: &str) -> bool {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty()) && !url.chars().any(char::is_whitespace)
}

/// Trim, move a lone link out of the text, and refuse anything that isn't an
/// http(s) link or is too big.
pub fn clean_input(input: ShelfInput) -> Result<ShelfInput> {
    let tidy = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let mut url = tidy(input.url);
    let mut text = tidy(input.text);
    let title = tidy(input.title).map(|t| t.chars().take(300).collect());
    if url.is_none() && text.as_deref().is_some_and(is_web_link) {
        url = text.take();
    }
    if let Some(u) = &url
        && (!is_web_link(u) || u.len() > 4096)
    {
        return Err(ApiError::BadRequest(
            "only http and https links can go on the Shelf".into(),
        ));
    }
    if text.as_ref().is_some_and(|t| t.len() > MAX_TEXT) {
        return Err(ApiError::BadRequest(
            "that's too long for the Shelf; save it as a note instead".into(),
        ));
    }
    if url.is_none() && text.is_none() {
        return Err(ApiError::BadRequest("nothing to put on the Shelf".into()));
    }
    Ok(ShelfInput { url, title, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(url: Option<&str>, text: Option<&str>) -> ShelfInput {
        ShelfInput {
            url: url.map(Into::into),
            title: None,
            text: text.map(Into::into),
        }
    }

    #[test]
    fn input_is_tidied_and_checked() {
        let lone = clean_input(input(None, Some("  https://docs.rs/tokio \n"))).unwrap();
        assert_eq!(lone.url.as_deref(), Some("https://docs.rs/tokio"));
        assert_eq!(lone.text, None);

        let text = clean_input(input(Some(""), Some("call Sam at 5"))).unwrap();
        assert_eq!(
            (text.url, text.text.as_deref()),
            (None, Some("call Sam at 5"))
        );

        assert!(clean_input(input(Some("javascript:alert(1)"), None)).is_err());
        assert!(clean_input(input(None, Some("   "))).is_err());
        let huge = "x".repeat(MAX_TEXT + 1);
        assert!(clean_input(input(None, Some(&huge))).is_err());
    }

    #[tokio::test]
    async fn waiting_devices_wake_on_change() {
        let hub = Hub::default();
        let mut rx = hub.subscribe("alice");
        let start = *rx.borrow_and_update();
        let bob = hub.subscribe("bob");

        hub.changed("alice");
        tokio::time::timeout(Duration::from_secs(1), rx.changed())
            .await
            .expect("woken")
            .unwrap();
        assert_eq!(*rx.borrow(), start + 1);
        assert!(!bob.has_changed().unwrap());
    }

    #[tokio::test]
    async fn closing_ends_waits() {
        let hub = Hub::default();
        hub.close();
        tokio::time::timeout(Duration::from_secs(1), hub.closed())
            .await
            .expect("closed");
    }

    #[test]
    fn web_links() {
        assert!(is_web_link("https://docs.rs/tokio"));
        assert!(is_web_link(" HTTP://example.com "));
        assert!(!is_web_link("javascript:alert(1)"));
        assert!(!is_web_link("file:///C:/secret"));
        assert!(!is_web_link("https://a.com and more"));
        assert!(!is_web_link("https://"));
    }
}
