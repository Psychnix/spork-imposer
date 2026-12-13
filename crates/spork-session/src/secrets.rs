// SPDX-License-Identifier: GPL-3.0-or-later

//! Passwords of protected sources (plan 4.9, panels spec PC3).
//!
//! A password lives only in memory: with the session (`SecretRef::Session`) or in the key
//! store of the operating system (`SecretRef::Keyring`). The job names where it is kept and
//! never holds it. Nothing here writes a password into a file, a log or an event; [`Secret`]
//! hides its text from `Debug`.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spork_model::job::SecretRef;

/// Service name of the key store entries of the program.
pub const KEYRING_SERVICE: &str = "spork-imposer";

/// A password. `Debug` shows `Secret(***)`; the text is read with [`Secret::expose`] where a
/// worker needs it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// A secret from its text.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// A stand-in for a secret that is written down: a recording, a log, a report. It opens
    /// nothing, and every secret of the same request looks the same.
    #[must_use]
    pub fn redacted() -> Self {
        Self("***".to_owned())
    }

    /// The text. Use it only to hand it to a worker; never log it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// Where the session keeps a password it was given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Remember {
    /// Until the document is closed; the job names `SecretRef::Session`.
    #[default]
    Session,
    /// In the key store of the operating system; the job names `SecretRef::Keyring`. Needs a
    /// [`SecretStore`] (`Session::with_secret_store`).
    Keyring,
}

impl Remember {
    /// Whether this is the default, for `skip_serializing_if`.
    #[must_use]
    pub fn is_session(&self) -> bool {
        *self == Self::Session
    }
}

/// A key store failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SecretError(pub String);

/// The key store of the operating system. The app gives one; tests give their own.
pub trait SecretStore: Send + Sync {
    /// The secret of an entry, if there is one.
    ///
    /// # Errors
    /// The key store cannot be reached.
    fn get(&self, service: &str, account: &str) -> Result<Option<Secret>, SecretError>;

    /// Stores a secret, replacing the entry.
    ///
    /// # Errors
    /// The key store cannot be reached or refuses the entry.
    fn set(&self, service: &str, account: &str, secret: &Secret) -> Result<(), SecretError>;
}

/// The key store entry of a source: the account is the content hash of the file, so the same
/// file opens in every job once its password is stored.
#[must_use]
pub fn keyring_ref(sha256: &str) -> SecretRef {
    SecretRef::Keyring {
        service: KEYRING_SERVICE.to_owned(),
        account: format!("source:{sha256}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_hides_its_text_from_debug_and_shows_it_to_serde() {
        let secret = Secret::new("hunter2");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(
            format!("{:#?}", Some(&secret)),
            "Some(\n    Secret(***),\n)"
        );
        // It is input: a request carries the text, as a plain string.
        assert_eq!(serde_json::to_string(&secret).unwrap(), "\"hunter2\"");
        let back: Secret = serde_json::from_str("\"hunter2\"").unwrap();
        assert_eq!(back.expose(), "hunter2");
    }

    #[test]
    fn the_key_store_entry_of_a_source_follows_its_content() {
        let SecretRef::Keyring { service, account } = keyring_ref("abc") else {
            panic!("not a key store entry");
        };
        assert_eq!(service, KEYRING_SERVICE);
        assert_eq!(account, "source:abc");
    }
}
