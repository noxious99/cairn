//! The Shelf: links and bits of text in transit between your devices.
//!
//! Put something on it from one device, take it off on another. Items aren't
//! notes (no search, review or graph) and are dropped after [`KEEP_DAYS`] days.
//!
//! Devices keep their copy of the shelf current with a long poll:
//! `GET /api/shelf?rev=<n>&wait=<s>` answers at once if the shelf changed since
//! `rev`, else holds the request until it does or `wait` runs out. Waiting touches
//! only memory, so an idle database can go to sleep. The server is one process,
//! so this in-memory hub sees every change.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::watch;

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

#[cfg(test)]
mod tests {
    use super::*;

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
