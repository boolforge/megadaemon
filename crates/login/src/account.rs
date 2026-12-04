//! The account of the owner: the email that the recipes use.
//!
//! THE RULE: the account is the one that the owner configured, NEVER one
//! that the driver picks.  A recipe writes the placeholder
//! `${cuenta}` and the driver replaces it with the configured email.  If
//! there is no configured account, the driver STOPS (`Error::NoAccount`):
//! it does not open the picker and it does not tap the first row.

use crate::error::Error;
use crate::safety;

/// The kind of the identifier of an account.
///
/// The kind matters: the same service can have several accounts and the
/// owner has to be able to tell them apart (an email is not a phone number
/// and it is not a user id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    /// The identifier is the email of the account.
    Email,
    /// The identifier is the phone number of the account.
    Phone,
    /// The identifier is the user id of the service.
    User,
    /// The identifier is the id of the Google account.
    GoogleAccount,
}

impl AccountKind {
    /// The name of the kind, as it travels in the reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountKind::Email => "email",
            AccountKind::Phone => "phone",
            AccountKind::User => "user",
            AccountKind::GoogleAccount => "google_account",
        }
    }
}

/// The identity of an account: the service, the identifier, the kind of the
/// identifier and the label that the owner sees.
///
/// This is what a session and a conversation carry: without it, two accounts
/// of the same service end up in the same place and the store becomes a
/// mess.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRef {
    /// The service of the account (`chatgpt`, `telegram`, ...).
    pub service: String,
    /// The identifier of the account (the email, the phone, the user id).
    pub id: String,
    /// The kind of the identifier.
    pub kind: AccountKind,
    /// The label that the owner sees (it may be masked).
    pub label: String,
}

impl AccountRef {
    /// An account identity.
    pub fn new(
        service: &str,
        id: &str,
        kind: AccountKind,
        label: &str,
    ) -> Self {
        AccountRef {
            service: service.to_string(),
            id: id.to_string(),
            kind,
            label: label.to_string(),
        }
    }

    /// The identity of an account that is identified by its email.
    pub fn from_email(service: &str, email: &str) -> Self {
        let canonical = email.trim().to_ascii_lowercase();
        AccountRef {
            service: service.to_string(),
            id: canonical.clone(),
            kind: AccountKind::Email,
            label: safety::mask_account(&canonical),
        }
    }

    /// The fingerprint of the identity (16 hexadecimal characters): it tells
    /// two accounts apart in the log without showing them.
    pub fn fingerprint(&self) -> String {
        crate::sha::sha16(&format!("{}/{}", self.service, self.id))
    }

    /// The key that keeps the accounts apart in the store.
    pub fn key(&self) -> String {
        format!("{}::{}", self.service, self.id)
    }
}

impl Account {
    /// The identity of the account in a service.
    pub fn reference(&self, service: &str) -> AccountRef {
        AccountRef::from_email(service, &self.canonical())
    }
}

/// The account of the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The email, exactly as it was configured.
    pub email: String,
}

impl Account {
    /// Validates the email and builds the account.
    ///
    /// The validation is deliberately strict: an email that is not an email
    /// is a configuration mistake, and a configuration mistake must stop the
    /// automation, not type something strange on the screen.
    pub fn new(email: &str) -> Result<Self, Error> {
        let clean = email.trim();
        if clean.is_empty() {
            return Err(Error::NoAccount);
        }
        if clean.chars().any(|c| c.is_whitespace()) {
            return Err(Error::Recipe(
                "the configured account has a space in it".to_string(),
            ));
        }
        let parts: Vec<&str> = clean.split('@').collect();
        if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
            return Err(Error::Recipe(
                "the configured account is not an email".to_string(),
            ));
        }
        if !parts[1].contains('.') {
            return Err(Error::Recipe(
                "the configured account has no domain".to_string(),
            ));
        }
        Ok(Account {
            email: clean.to_string(),
        })
    }

    /// The email in the form used to compare it (`lower`, without spaces).
    pub fn canonical(&self) -> String {
        self.email.trim().to_ascii_lowercase()
    }

    /// The account as it appears in the log: masked, never in clear.
    pub fn masked(&self) -> String {
        safety::mask_account(&self.email)
    }

    /// The fingerprint of the account (16 hexadecimal characters).
    pub fn fingerprint(&self) -> String {
        crate::sha::sha16(&self.canonical())
    }
}
