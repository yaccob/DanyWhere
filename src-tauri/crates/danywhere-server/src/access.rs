//! DanyWhere Server: who may open a session, and how many at once.
//!
//! A person has an access key, sent with the request that opens a session
//! (`Authorization: Bearer <key>`). The server knows only the key's
//! checksum and a name for its log; there are no accounts. How many sessions
//! a key has open is counted in memory alone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use sha2::{Digest, Sha256};

/// One person's access: a name for the log and the checksum of the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessKey {
    pub name: String,
    /// The SHA-256 of the key, as hexadecimal digits.
    pub key_sha256: String,
}

/// Why a request opens no session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// The request names no key (no `Authorization: Bearer …`).
    NoKey,
    /// The key isn't one of the server's.
    UnknownKey,
    /// The key has as many sessions open as it may have.
    TooManySessions,
}

/// The sessions each key has open, by its name.
type Open = Arc<Mutex<HashMap<String, u32>>>;

/// The server's access keys and the sessions they have open.
pub struct Access {
    keys: Vec<AccessKey>,
    /// How many sessions one key may have at once; 0 sets no limit.
    sessions_per_key: u32,
    open: Open,
}

/// One session that was let in. Dropping it frees its place.
pub struct Admission {
    name: String,
    open: Open,
}

impl Admission {
    /// The key's name, for the log.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for Admission {
    fn drop(&mut self) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.name) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                open.remove(&self.name);
            }
        }
    }
}

/// The key of an `Authorization` header: what follows `Bearer`.
fn bearer(header: &str) -> Option<&str> {
    let (scheme, key) = header.trim().split_once(' ')?;
    let key = key.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !key.is_empty()).then_some(key)
}

/// Whether two checksums are the same, in a time that doesn't tell where
/// they differ.
fn same(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |differing, (a, b)| differing | (a ^ b))
            == 0
}

impl Access {
    /// The access with `keys`, each allowed `sessions_per_key` sessions at
    /// once (0: any number).
    pub fn new(keys: Vec<AccessKey>, sessions_per_key: u32) -> Self {
        Self {
            keys,
            sessions_per_key,
            open: Open::default(),
        }
    }

    /// Whether the server has no key at all: then nobody gets in.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Lets a request in that carries a key of the server's in its
    /// `Authorization` header (`authorization`), unless the key has as many
    /// sessions open as it may have.
    pub fn admit(&self, authorization: Option<&str>) -> Result<Admission, Denied> {
        let key = authorization.and_then(bearer).ok_or(Denied::NoKey)?;
        let checksum = key_sha256(key);
        let found = self
            .keys
            .iter()
            .find(|entry| {
                let theirs = entry.key_sha256.trim().to_ascii_lowercase();
                same(theirs.as_bytes(), checksum.as_bytes())
            })
            .ok_or(Denied::UnknownKey)?;
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(found.name.clone()).or_insert(0);
        if self.sessions_per_key > 0 && *count >= self.sessions_per_key {
            return Err(Denied::TooManySessions);
        }
        *count += 1;
        Ok(Admission {
            name: found.name.clone(),
            open: Arc::clone(&self.open),
        })
    }
}

/// The checksum of `key` as the configuration holds it: its SHA-256 in
/// lowercase hexadecimal digits.
pub fn key_sha256(key: &str) -> String {
    Sha256::digest(key.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, secret: &str) -> AccessKey {
        AccessKey {
            name: name.to_string(),
            key_sha256: key_sha256(secret),
        }
    }

    fn access(sessions_per_key: u32) -> Access {
        Access::new(
            vec![key("anna", "annas-key"), key("ben", "bens-key")],
            sessions_per_key,
        )
    }

    /// Who a request with `authorization` is let in as.
    fn admitted(access: &Access, authorization: Option<&str>) -> Result<String, Denied> {
        access
            .admit(authorization)
            .map(|admission| admission.name().to_string())
    }

    #[test]
    fn the_checksum_is_the_keys_sha256_in_lowercase_hex() {
        assert_eq!(
            key_sha256("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_key_of_the_servers_is_let_in_under_its_name() {
        let access = access(2);
        assert_eq!(
            admitted(&access, Some("Bearer annas-key")),
            Ok("anna".to_string())
        );
        // The scheme's case and spaces around the key don't count.
        assert_eq!(
            admitted(&access, Some("bearer   bens-key ")),
            Ok("ben".to_string())
        );
        // Nor does the case of the checksum in the configuration.
        let shouting = Access::new(
            vec![AccessKey {
                name: "anna".to_string(),
                key_sha256: format!(" {} ", key_sha256("annas-key").to_uppercase()),
            }],
            2,
        );
        assert_eq!(
            admitted(&shouting, Some("Bearer annas-key")),
            Ok("anna".to_string())
        );
    }

    #[test]
    fn a_request_without_a_key_or_with_an_unknown_one_is_denied() {
        let access = access(2);
        for authorization in [
            None,
            Some(""),
            Some("annas-key"),
            Some("Basic annas-key"),
            Some("Bearer"),
            Some("Bearer   "),
        ] {
            assert_eq!(
                admitted(&access, authorization),
                Err(Denied::NoKey),
                "{authorization:?}"
            );
        }
        assert_eq!(
            admitted(&access, Some("Bearer carls-key")),
            Err(Denied::UnknownKey)
        );
        // What the configuration holds is no key.
        let checksum = format!("Bearer {}", key_sha256("annas-key"));
        assert_eq!(admitted(&access, Some(&checksum)), Err(Denied::UnknownKey));
    }

    #[test]
    fn a_key_has_only_so_many_sessions_at_once() {
        let access = access(2);
        let anna = Some("Bearer annas-key");
        let first = access.admit(anna);
        let second = access.admit(anna);
        assert!(first.is_ok() && second.is_ok());
        assert_eq!(access.admit(anna).err(), Some(Denied::TooManySessions));
        // Another key has its own.
        assert_eq!(
            admitted(&access, Some("Bearer bens-key")),
            Ok("ben".to_string())
        );
        // A session that ended makes room.
        drop(first);
        let third = access.admit(anna);
        assert!(third.is_ok());
        assert_eq!(access.admit(anna).err(), Some(Denied::TooManySessions));
        drop(second);
        drop(third);
        assert!(access.admit(anna).is_ok());
    }

    #[test]
    fn without_a_limit_a_key_has_any_number_of_sessions() {
        let access = access(0);
        let sessions: Vec<_> = (0..5)
            .map(|_| access.admit(Some("Bearer annas-key")))
            .collect();
        assert!(sessions.iter().all(Result::is_ok));
    }

    #[test]
    fn a_server_without_a_key_lets_nobody_in() {
        let nobody = Access::new(Vec::new(), 2);
        assert!(nobody.is_empty());
        assert!(!access(2).is_empty());
        assert_eq!(
            admitted(&nobody, Some("Bearer annas-key")),
            Err(Denied::UnknownKey)
        );
    }
}
