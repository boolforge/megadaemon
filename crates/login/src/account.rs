// ! The accounts of the owner: the emails that the recipes use.
//!
// ! THE RULE: the account is the one that the owner configured, NEVER one
// ! that the driver picks.  A recipe writes the placeholder
//! `${cuenta}` and the driver replaces it with the configured email.  If
//! there is no configured account, the driver STOPS (`Error::NoAccount`):
// ! it does not open the picker and it does not tap the first row.
//!
//! SEVERAL ACCOUNTS
//! ----------------
// ! MEASURED (2026-12-04, the boss): the phone has SEVEN Google accounts and
// ! every AI app has its own.  The file of the accounts is therefore a LIST:
// ! ONE email per line.  The driver uses the account that the call asks for
// ! and NEVER taps a row that is not it.
//!
// ! The old format (ONE email in the file, without a newline) is still
// ! valid: it is the list of ONE account.  The empty lines and the lines
//! that start with `#` are ignored.

use crate::error::Error;
use crate::safety;

// / The kind of the identifier of an account.
///
// / The kind matters: the same service can have several accounts and the
// / owner has to be able to tell them apart (an email is not a phone number
// / and it is not a user id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    // / The identifier is the email of the account.
    Email,
    // / The identifier is the phone number of the account.
    Phone,
    // / The identifier is the user id of the service.
    User,
    // / The identifier is the id of the Google account.
    GoogleAccount,
}

impl AccountKind {
    // / The name of the kind, as it travels in the reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountKind::Email => "email",
            AccountKind::Phone => "phone",
            AccountKind::User => "user",
            AccountKind::GoogleAccount => "google_account",
        }
    }
}

// / The identity of an account: the service, the identifier, the kind of the
// / identifier and the label that the owner sees.
///
// / This is what a session and a conversation carry: without it, two accounts
// / of the same service end up in the same place and the store becomes a
/// mess.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRef {
    /// The service of the account (`chatgpt`, `telegram`, ...).
    pub service: String,
    // / The identifier of the account (the email, the phone, the user id).
    pub id: String,
    // / The kind of the identifier.
    pub kind: AccountKind,
    // / The label that the owner sees (it may be masked).
    pub label: String,
}

impl AccountRef {
    /// An account identity.
    pub fn new(service: &str, id: &str, kind: AccountKind, label: &str) -> Self {
        AccountRef {
            service: service.to_string(),
            id: id.to_string(),
            kind,
            label: label.to_string(),
        }
    }

    // / The identity of an account that is identified by its email.
    pub fn from_email(service: &str, email: &str) -> Self {
        let canonical = email.trim().to_ascii_lowercase();
        AccountRef {
            service: service.to_string(),
            id: canonical.clone(),
            kind: AccountKind::Email,
            label: safety::mask_account(&canonical),
        }
    }

    // / The fingerprint of the identity (16 hexadecimal characters): it tells
    // / two accounts apart in the log without showing them.
    pub fn fingerprint(&self) -> String {
        crate::sha::sha16(&format!("{}/{}", self.service, self.id))
    }

    // / The key that keeps the accounts apart in the store.
    pub fn key(&self) -> String {
        format!("{}::{}", self.service, self.id)
    }
}

impl Account {
    // / The identity of the account in a service.
    pub fn reference(&self, service: &str) -> AccountRef {
        AccountRef::from_email(service, &self.canonical())
    }
}

// / The account of the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    // / The email, exactly as it was configured.
    pub email: String,
}

impl Account {
    // / Validates the email and builds the account.
    ///
    // / The validation is deliberately strict: an email that is not an email
    // / is a configuration error, and a configuration error must stop the
    // / automation, don't something type strange on the screen.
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

    // / The account as it appears in the log: masked, never in clear.
    pub fn masked(&self) -> String {
        safety::mask_account(&self.email)
    }

    // / The fingerprint of the account (16 hexadecimal characters).
    pub fn fingerprint(&self) -> String {
        crate::sha::sha16(&self.canonical())
    }
}

// / THE LIST OF THE ACCOUNTS that the owner configured.
///
// / MEASURED (2026-12-04): the file of the accounts of the owner holds ONE
// / email per line.  The first line is the account that the driver uses when
// / the call does not name one; every line is an account that the driver is
// / allowed to use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accounts {
    entries: Vec<Account>,
}

impl Accounts {
    // / Parses the file of the accounts.
    ///
    // / It returns the accounts that are valid and the lines that were
    // / rejected (a line that is not an email is a configuration error and
    // / the owner has to know about it: it is never ignored in silence).
    pub fn parse(text: &str) -> (Accounts, Vec<String>) {
        let mut entries: Vec<Account> = vec![];
        let mut rejected: Vec<String> = vec![];
        for line in text.lines() {
            let clean = line.trim();
            if clean.is_empty() || clean.starts_with('#') {
                continue;
            }
            match Account::new(clean) {
                Ok(account) => {
                    // The same email twice is ONE account: the list has no
                    // duplicates.
                    if entries.iter().any(|a| a.canonical() == account.canonical()) {
                        continue;
                    }
                    entries.push(account);
                }
                Err(_) => rejected.push(clean.to_string()),
            }
        }
        (Accounts { entries }, rejected)
    }

    // / Every account of the list, in the order of the file.
    pub fn all(&self) -> &[Account] {
        &self.entries
    }

    // / The number of accounts of the list.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    // / Whether the list is empty (there is no configured account).
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // / The account that the driver uses when the call does not name one.
    ///
    // / It is the FIRST one of the file: the order of the file is the order
    // / of the preference of the owner.
    pub fn default_account(&self) -> Option<&Account> {
        self.entries.first()
    }

    // / The account with this email (the case does not matter).
    ///
    // / It also accepts the fingerprint of the account (16 hexadecimal
    // / characters): the owner can name the account without writing it.
    pub fn find(&self, wanted: &str) -> Option<&Account> {
        let wanted = wanted.trim();
        if wanted.is_empty() {
            return None;
        }
        if let Some(a) = self
            .entries
            .iter()
            .find(|a| a.canonical() == wanted.to_ascii_lowercase())
        {
            return Some(a);
        }
        self.entries
            .iter()
            .find(|a| a.fingerprint() == wanted.to_ascii_lowercase())
    }

    // / Whether the list allows this account.
    ///
    // / The rule of the driver: the account that is used is the one that the
    // /owner configured.  A list that is EMPTY does not allow anything (the
    /// driver stops with `no_account_configured`).
    pub fn allows(&self, wanted: &str) -> bool {
        self.find(wanted).is_some()
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn the_old_format_is_the_list_of_one_account() {
        let (accounts, rejected) = Accounts::parse("jfcarrb@gmail.com");
        assert_eq!(accounts.len(), 1);
        assert!(rejected.is_empty());
        assert_eq!(
            accounts.default_account().map(|a| a.email.clone()),
            Some("jfcarrb@gmail.com".to_string())
        );
    }

    # [test]
    fn the_list_holds_one_account_per_line() {
        let (accounts, rejected) = Accounts::parse(
            "jfcarrb@gmail.com\ntimofonic@gmail.com\ninesbenitezmendez@gmail.com\n",
        );
        assert_eq!(accounts.len(), 3);
        assert!(rejected.is_empty());
        assert_eq!(
            accounts.default_account().map(|a| a.email.clone()),
            Some("jfcarrb@gmail.com".to_string())
        );
        assert!(accounts.allows("timofonic@gmail.com"));
        assert!(accounts.allows("TIMOFONIC@GMAIL.COM"));
        assert!(!accounts.allows("darkataro@gmail.com"));
    }

    # [test]
    fn the_empty_lines_and_the_comments_are_ignored() {
        let (accounts, rejected) =
            Accounts::parse("\n# the accounts of the owner\njfcarrb@gmail.com\n\n");
        assert_eq!(accounts.len(), 1);
        assert!(rejected.is_empty());
    }

    # [test]
    fn a_line_that_is_not_an_email_is_reported_and_never_used() {
        let (accounts, rejected) = Accounts::parse("jfcarrb@gmail.com\nnot-an-email\n");
        assert_eq!(accounts.len(), 1);
        assert_eq!(rejected, vec!["not-an-email".to_string()]);
    }

    # [test]
    fn the_same_email_twice_is_one_account() {
        let (accounts, _) = Accounts::parse("jfcarrb@gmail.com\nJFCARRB@GMAIL.COM\n");
        assert_eq!(accounts.len(), 1);
    }

    # [test]
    fn the_account_can_be_named_by_its_fingerprint() {
        let (accounts, _) = Accounts::parse("jfcarrb@gmail.com\ntimofonic@gmail.com\n");
        let huella = accounts.all()[1].fingerprint();
        assert_eq!(huella.len(), 16);
        let found = accounts
            .find(&huella)
            .expect("the account by its fingerprint");
        assert_eq!(found.email, "timofonic@gmail.com");
        assert!(accounts.allows(&huella));
    }

    # [test]
    fn an_empty_list_allows_nothing() {
        let (accounts, _) = Accounts::parse("");
        assert!(accounts.is_empty());
        assert!(accounts.default_account().is_none());
        assert!(!accounts.allows("jfcarrb@gmail.com"));
    }

    # [test]
    fn two_accounts_of_the_same_service_never_mix() {
        let (accounts, _) = Accounts::parse("jfcarrb@gmail.com\ntimofonic@gmail.com\n");
        let a = accounts
            .find("jfcarrb@gmail.com")
            .unwrap()
            .reference("claude");
        let b = accounts
            .find("timofonic@gmail.com")
            .unwrap()
            .reference("claude");
        assert_eq!(a.service, b.service);
        assert_ne!(a.id, b.id);
        assert_ne!(a.key(), b.key());
        assert_ne!(a.fingerprint(), b.fingerprint());
    }
}
