//! Accounts and sessions.
//!
//! A user picks a username and password. Passwords are stored as Argon2id hashes.
//! Signing in creates a session: a random token the device keeps and sends as
//! `Authorization: Bearer <token>`. The database stores only the token's hash.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::header;
use axum::http::request::Parts;

use crate::api::User;
use crate::error::{ApiError, Result};
use crate::routes::AppState;

pub const MIN_PASSWORD: usize = 8;
const MAX_PASSWORD: usize = 256;

/// `3-32` characters of `a-z 0-9 . _ -`, starting with a letter or digit.
/// Usernames are case-insensitive (stored lowercase).
pub fn normalize_username(raw: &str) -> Option<String> {
    let name = raw.trim().to_lowercase();
    let ok_len = (3..=32).contains(&name.chars().count());
    let ok_chars = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    let ok_start = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    (ok_len && ok_chars && ok_start).then_some(name)
}

pub fn check_password(password: &str) -> Result<()> {
    let n = password.chars().count();
    if n < MIN_PASSWORD {
        return Err(ApiError::BadRequest(format!(
            "password must be at least {MIN_PASSWORD} characters"
        )));
    }
    if n > MAX_PASSWORD {
        return Err(ApiError::BadRequest("password is too long".into()));
    }
    Ok(())
}

/// Hash a password (slow on purpose; run off the async threads).
pub async fn hash_password(password: String) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|h| h.to_string())
            .map_err(|e| ApiError::Internal(format!("hashing password: {e}")))
    })
    .await?
}

pub async fn verify_password(password: String, hash: String) -> Result<bool> {
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&hash)
            .map_err(|e| ApiError::Internal(format!("stored hash unreadable: {e}")))?;
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok())
    })
    .await?
}

/// A new session token: 32 random bytes as hex.
pub fn new_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| ApiError::Internal(format!("random: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// What the database stores instead of the token itself.
pub fn token_hash(token: &str) -> String {
    blake3::hash(token.as_bytes()).to_hex().to_string()
}

/// Limits failed sign-ins per username, to slow down password guessing.
#[derive(Default)]
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, (u32, Instant)>>,
}

const MAX_FAILURES: u32 = 10;
const WINDOW: Duration = Duration::from_secs(15 * 60);

impl LoginLimiter {
    pub fn check(&self, username: &str) -> Result<()> {
        let map = self.failures.lock().expect("limiter lock");
        match map.get(username) {
            Some((n, since)) if *n >= MAX_FAILURES && since.elapsed() < WINDOW => {
                Err(ApiError::TooManyAttempts)
            }
            _ => Ok(()),
        }
    }

    pub fn failed(&self, username: &str) {
        let mut map = self.failures.lock().expect("limiter lock");
        let entry = map
            .entry(username.to_string())
            .or_insert((0, Instant::now()));
        if entry.1.elapsed() >= WINDOW {
            *entry = (0, Instant::now());
        }
        entry.0 += 1;
    }

    pub fn succeeded(&self, username: &str) {
        self.failures.lock().expect("limiter lock").remove(username);
    }
}

/// The signed-in user, taken from the request's bearer token.
/// Add it as a handler argument to require sign-in.
pub struct AuthUser {
    pub user: User,
    pub token_hash: String,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or(ApiError::Unauthorized)?;
        let token_hash = token_hash(token);
        let user = state
            .db
            .session_user(&token_hash)
            .await?
            .ok_or(ApiError::Unauthorized)?;
        Ok(AuthUser { user, token_hash })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert_eq!(normalize_username(" Noxious ").as_deref(), Some("noxious"));
        assert_eq!(
            normalize_username("rafi.r_s-1").as_deref(),
            Some("rafi.r_s-1")
        );
        assert_eq!(normalize_username("ab"), None);
        assert_eq!(normalize_username("_hidden"), None);
        assert_eq!(normalize_username("has space"), None);
        assert_eq!(normalize_username("ünï"), None);
    }

    #[tokio::test]
    async fn passwords_hash_and_verify() {
        let hash = hash_password("correct horse".into()).await.unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(
            verify_password("correct horse".into(), hash.clone())
                .await
                .unwrap()
        );
        assert!(!verify_password("wrong horse".into(), hash).await.unwrap());
        assert!(check_password("short").is_err());
    }

    #[test]
    fn limiter_blocks_after_repeated_failures() {
        let l = LoginLimiter::default();
        for _ in 0..MAX_FAILURES {
            assert!(l.check("x").is_ok());
            l.failed("x");
        }
        assert!(matches!(l.check("x"), Err(ApiError::TooManyAttempts)));
        l.succeeded("x");
        assert!(l.check("x").is_ok());
    }

    #[test]
    fn tokens_are_random_hex() {
        let a = new_token().unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, new_token().unwrap());
        assert_eq!(token_hash(&a).len(), 64);
    }
}
