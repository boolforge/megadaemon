//! The accounts of the services: one entry per (service, account).
//!
//! WHY
//! ---
//! MEASURED (2026-12-04, the boss): "every synced account is distinguished by
//! its identifier (user, phone, id of the Google account, email) and the
//! owner selects by provider and then by account".  There can be SEVERAL
//! accounts of every service and the store of the conversations was keyed by
//! \`service::id\` alone: the conversations of two accounts of the same
//! service were mixed and there was no way to tell them apart.
//!
//! WHAT IS STORED
//! --------------
//! * the KIND of the identifier (\`user\`, \`phone\`, \`google_id\`, \`email\`);
//! * the HASH of the identifier (the first 16 hex chars of its sha256): the
//!   raw value is never written to the disk and it is forgotten as soon as
//!   the hash is computed;
//! * a MASKED label, so the owner can tell two accounts apart without the
//!   identifier having to be readable;
//! * where it was read from and when it was seen for the last time;
//! * WHAT THE DAEMON CAN DO WITH IT TODAY (\`availability\`) and WHAT IS
//!   MISSING for it to be usable (\`missing\`).
//!
//! THE AVAILABILITY (MEASURED 2026-12-04, the phone)
//! --------------------------------------------------
//! An account that exists is not an account that the daemon can use.  The
//! inventory of the device found accounts of three different states:
//!
//! | state | what it means | an example of this phone |
//! |---|---|---|
//! | \`token\` | a live credential: the daemon can call the service | the credential of Drive (\`jfcarrb@gmail.com\`) and the token of GitHub |
//! | \`session\` | a session of the app (a cookie, a session key): the daemon can read the store of the app | the session of DeepSeek (\`app_user_info.token\`) |
//! | \`nothing\` | the identifier was read but there is NO usable credential | the account of WhatsApp (the identifier is a placeholder) |
//!
//! THE ACCOUNT OF A CONVERSATION
//! -----------------------------
//! Every document of the store carries its \`account\` (the \`id\`, the \`kind\`
//! and the \`label\`), so the key of the store is
//! \`service::account::conversation_id\`: a conversation of one account is
//! never merged with a conversation of another one.
//!
//! The merge NEVER loses the account: when the incoming document has none,
//! the account of the stored one is kept (see [merge_ref]).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The number of hex chars of the hash that identifies an account.
pub const HASH_CHARS: usize = 16;

/// The value that is hashed when the identifier of an account could not be
/// read (it is a word, not a secret: it says "there is no identifier").
pub const UNREAD: &str = "unread";

/// The label of an account whose identifier could not be read.
pub const UNREAD_LABEL: &str = "not read";

/// The kind of identifier that identifies an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An opaque id of the user inside the service.
    User,
    /// The phone number of the account.
    Phone,
    /// The id of a Google account.
    GoogleId,
    /// The email of the account.
    Email,
}

impl Kind {
    /// Every kind, in the order the UI shows them.
    pub const ALL: [Kind; 4] = [Kind::User, Kind::Phone, Kind::GoogleId, Kind::Email];

    /// The name of the kind (the one of the store and of the tools).
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::User => "user",
            Kind::Phone => "phone",
            Kind::GoogleId => "google_id",
            Kind::Email => "email",
        }
    }

    /// The kind of a name (\`None\` when the name is unknown).
    pub fn parse(s: &str) -> Option<Kind> {
        match s.trim() {
            "user" => Some(Kind::User),
            "phone" => Some(Kind::Phone),
            "google_id" => Some(Kind::GoogleId),
            "email" => Some(Kind::Email),
            _ => None,
        }
    }
}

/// WHAT THE DAEMON CAN DO WITH AN ACCOUNT TODAY.
///
/// MEASURED (2026-12-04, the phone): an account that EXISTS is not an
/// account that the daemon can USE.  The inventory of the device found
/// accounts of the three states below and the store keeps the truth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    /// NOTHING: the daemon cannot use this account.
    Nothing,
    /// A SESSION of the app (a cookie, a session key): the daemon can read
    /// the store of the app and its conversations.
    Session,
    /// A LIVE CREDENTIAL: the daemon can call the service right now.
    Token,
}

impl Availability {
    /// Every state, from the best to the worst.
    pub const ALL: [Availability; 3] = [
        Availability::Token,
        Availability::Session,
        Availability::Nothing,
    ];

    /// The name of the state (the one of the store and of the tools).
    pub fn as_str(&self) -> &'static str {
        match self {
            Availability::Token => "token",
            Availability::Session => "session",
            Availability::Nothing => "nothing",
        }
    }

    /// The state of a name (\`None\` when the name is unknown).
    pub fn parse(s: &str) -> Option<Availability> {
        match s.trim() {
            "token" => Some(Availability::Token),
            "session" => Some(Availability::Session),
            "nothing" => Some(Availability::Nothing),
            _ => None,
        }
    }
}

/// WHAT IS MISSING for the daemon to use an account.
///
/// The order is the order of the work of the owner: the consent comes
/// before the login and the login before the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    /// NOTHING IS MISSING: the account is usable.
    Nothing,
    /// The owner has to ACCEPT THE CONSENT SCREEN of the service.  Nobody
    /// can cross it for him: the daemon never types a password.
    Consent,
    /// The owner has to LOG IN.  The driver opens the app and STOPS: it
    /// never types a password and never types a 2FA code.
    Login,
    /// A TOKEN has to be obtained (the harvest found nothing usable).
    Token,
}

impl Missing {
    /// Every kind of what is missing, in the order of the work.
    pub const ALL: [Missing; 4] = [
        Missing::Nothing,
        Missing::Consent,
        Missing::Login,
        Missing::Token,
    ];

    /// The name of what is missing (the one of the store and of the tools).
    pub fn as_str(&self) -> &'static str {
        match self {
            Missing::Nothing => "nothing",
            Missing::Consent => "consent",
            Missing::Login => "login",
            Missing::Token => "token",
        }
    }

    /// The kind of what is missing (\`None\` when the name is unknown).
    pub fn parse(s: &str) -> Option<Missing> {
        match s.trim() {
            "nothing" => Some(Missing::Nothing),
            "consent" => Some(Missing::Consent),
            "login" => Some(Missing::Login),
            "token" => Some(Missing::Token),
            _ => None,
        }
    }
}

/// The hash of an identifier: the first 16 hex chars of its sha256.
///
/// MEASURED (2026-12-04): the reports of the daemon may show a prefix of 16
/// hex chars of a sha256.  The identifier itself is never stored.
pub fn hash16(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    let d = h.finalize();
    d.iter()
        .take(HASH_CHARS / 2)
        .map(|b| format!("{:02x}", b))
        .collect()
}

/// The masked label of an identifier.
///
/// The raw value is NEVER shown: the owner has to tell two accounts of the
/// same service apart, but the identifier does not have to be readable.
pub fn mask(kind: Kind, raw: &str) -> String {
    let value = raw.trim();
    if value.is_empty() {
        return String::new();
    }
    match kind {
        Kind::Email => mask_email(value),
        Kind::Phone => mask_phone(value),
        Kind::User | Kind::GoogleId => mask_opaque(value),
    }
}

/// \`jc***@***.com\`: the first two chars of the name and the extension of
/// the domain, nothing else.
fn mask_email(value: &str) -> String {
    let Some((local, domain)) = value.rsplit_once('@') else {
        return mask_opaque(value);
    };
    let head: String = local.chars().take(2).collect();
    let tld = domain.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    if tld.is_empty() {
        format!("{}***@***", head)
    } else {
        format!("{}***@***.{}", head, tld)
    }
}

/// \`+34***1122\`: the first two digits and the last four.
fn mask_phone(value: &str) -> String {
    let trimmed = value.trim();
    let plus = trimmed.starts_with('+');
    let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 7 {
        let stars = "*".repeat(digits.len().max(1));
        return if plus { format!("+{}", stars) } else { stars };
    }
    let head: String = digits.chars().take(2).collect();
    let tail: String = digits.chars().skip(digits.len() - 4).collect();
    format!("{}{}***{}", if plus { "+" } else { "" }, head, tail)
}

/// \`2391***8278\`: the first four characters and the last four.
fn mask_opaque(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}***{}", head, tail)
}

/// The id of an account: \`service::kind::hash\`.
pub fn id_of(service: &str, kind: Kind, hash: &str) -> String {
    format!("{}::{}::{}", service, kind.as_str(), hash)
}

/// One account of one service.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// The service the account belongs to.
    pub service: String,
    /// The kind of the identifier.
    pub kind: Kind,
    /// The first 16 hex chars of the sha256 of the identifier.
    pub hash: String,
    /// The masked label of the identifier.
    pub label: String,
    /// Where the identifier was read from.
    pub source: String,
    /// When the account was seen for the last time (epoch).
    pub last_seen: i64,
    /// What the daemon can do with this account today.
    pub availability: Availability,
    /// What is missing for the daemon to use it.
    pub missing: Missing,
}

impl Account {
    /// The id of the account (\`service::kind::hash\`).
    pub fn id(&self) -> String {
        id_of(&self.service, self.kind, &self.hash)
    }

    /// \`true\` when the daemon can use the account right now.
    pub fn is_usable(&self) -> bool {
        self.availability != Availability::Nothing
    }

    /// The account as the JSON of the tools.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id(),
            "service": self.service,
            "kind": self.kind.as_str(),
            "hash": self.hash,
            "label": self.label,
            "source": self.source,
            "last_seen": self.last_seen,
            "availability": self.availability.as_str(),
            "missing": self.missing.as_str(),
            "usable": self.is_usable(),
        })
    }
}

/// One account that is going to be registered (with its state).
///
/// MEASURED (2026-12-04): the inventory of the device finds FORTY
/// accounts and the hub reads it on every cycle: the store has to be
/// written ONCE, not once per account.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The service of the account.
    pub service: String,
    /// The kind of the identifier.
    pub kind: Kind,
    /// The identifier, exactly as it was read.
    pub identifier: String,
    /// Where it was read from.
    pub source: String,
    /// What the daemon can do with it today.
    pub availability: Availability,
    /// What is missing for it to be usable.
    pub missing: Missing,
}

/// Records SEVERAL accounts and writes the store ONCE.
///
/// It is the same rule of [register_full] (the identifier is hashed and
/// forgotten) but the store is read and written one time, not one time per
/// account.
pub fn register_all(entries: &[Entry]) -> Vec<Ref> {
    let mut store = load();
    let mut refs: Vec<Ref> = vec![];
    for e in entries {
        let raw = e.identifier.trim();
        let (hash, label) = if raw.is_empty() {
            (hash16(UNREAD), UNREAD_LABEL.to_string())
        } else {
            (hash16(raw), mask(e.kind, raw))
        };
        let id = id_of(&e.service, e.kind, &hash);
        let account = Account {
            service: e.service.clone(),
            kind: e.kind,
            hash: hash.clone(),
            label: label.clone(),
            source: e.source.clone(),
            last_seen: now_epoch(),
            availability: e.availability,
            missing: e.missing,
        };
        let mut saved = store.get(&id).cloned().unwrap_or(account);
        saved.last_seen = now_epoch();
        if saved.source.trim().is_empty() {
            saved.source = e.source.clone();
        }
        // The state is refreshed ONLY when the new one is better: a session
        // found today does not erase the token of yesterday.
        if e.availability > saved.availability {
            saved.availability = e.availability;
        }
        if e.missing != Missing::Nothing {
            saved.missing = e.missing;
        }
        if saved.availability != Availability::Nothing {
            saved.missing = Missing::Nothing;
        }
        store.insert(id.clone(), saved);
        refs.push(Ref {
            id,
            kind: e.kind.as_str().to_string(),
            label,
        });
    }
    let _ = save(&store);
    refs
}

/// The account of a conversation: what every document carries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ref {
    /// The id of the account (\`service::kind::hash\`).
    pub id: String,
    /// The kind of the identifier.
    pub kind: String,
    /// The masked label.
    pub label: String,
}

impl Ref {
    /// \`true\` when the document carries no account.
    pub fn is_empty(&self) -> bool {
        self.id.trim().is_empty()
    }

    /// The account as the JSON the documents carry.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "label": self.label,
        })
    }

    /// The account of a document.
    ///
    /// It accepts the plain string of a document imported before the accounts
    /// existed (the id of the account) and the object of the current ones.
    pub fn from_json(v: &Value) -> Ref {
        match v {
            Value::String(s) => Ref {
                id: s.trim().to_string(),
                kind: String::new(),
                label: String::new(),
            },
            Value::Object(_) => Ref {
                id: v
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                kind: v
                    .get("kind")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                label: v
                    .get("label")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            },
            _ => Ref::default(),
        }
    }
}

/// The account of a conversation after a merge.
///
/// The merge NEVER loses the account: the incoming one wins when it has an
/// account and the stored one is kept when the incoming one has none.
pub fn merge_ref(incoming: &Ref, stored: &Ref) -> Ref {
    if !incoming.is_empty() {
        return incoming.clone();
    }
    stored.clone()
}

/// Whether a conversation belongs to the account of the filter.
///
/// An empty filter means "every account" (the list of the services shows
/// every conversation of every account).
pub fn matches(account: &Ref, filter: Option<&str>) -> bool {
    let Some(f) = filter else {
        return true;
    };
    let f = f.trim();
    if f.is_empty() {
        return true;
    }
    if account.id == f {
        return true;
    }
    !account.label.is_empty() && account.label == f
}

/// Now (Unix seconds).
fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The file with the accounts of the store.
pub fn store_path() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("accounts.json")
}

/// Every account of the store, by id.
pub fn load() -> BTreeMap<String, Account> {
    let mut out: BTreeMap<String, Account> = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(store_path()) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return out;
    };
    let Some(map) = v.get("accounts").and_then(|m| m.as_object()) else {
        return out;
    };
    for (id, a) in map {
        let Some(account) = account_from_json(a) else {
            continue;
        };
        out.insert(id.clone(), account);
    }
    out
}

/// Writes the accounts of the store (0600: it holds no secret, but it holds
/// the accounts of the owner).
pub fn save(accounts: &BTreeMap<String, Account>) -> Result<(), String> {
    let mut map = serde_json::Map::new();
    for (id, a) in accounts {
        map.insert(id.clone(), a.to_json());
    }
    let text = serde_json::to_string_pretty(&json!({ "accounts": Value::Object(map) }))
        .unwrap_or_default();
    crate::util_fs::write_atomic(&store_path(), text.as_bytes(), 0o600)
}

/// The account of a JSON document of the store.
fn account_from_json(v: &Value) -> Option<Account> {
    let service = v.get("service")?.as_str()?.trim().to_string();
    if service.is_empty() {
        return None;
    }
    let kind =
        Kind::parse(v.get("kind").and_then(|x| x.as_str()).unwrap_or("")).unwrap_or(Kind::User);
    let hash = v
        .get("hash")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    // The state of an account that was stored before the availability
    // existed is UNKNOWN: it is recorded as "nothing usable" and the
    // inventory of the device sets the truth the next time it runs.
    let availability =
        Availability::parse(v.get("availability").and_then(|x| x.as_str()).unwrap_or(""))
            .unwrap_or(Availability::Nothing);
    let missing = Missing::parse(v.get("missing").and_then(|x| x.as_str()).unwrap_or(""))
        .unwrap_or(if availability == Availability::Nothing {
            Missing::Token
        } else {
            Missing::Nothing
        });
    Some(Account {
        service,
        kind,
        hash,
        label: v
            .get("label")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        source: v
            .get("source")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        last_seen: v.get("last_seen").and_then(|x| x.as_i64()).unwrap_or(0),
        availability,
        missing,
    })
}

/// Records an account of a service.
///
/// The raw identifier is hashed and forgotten: what the store keeps is the
/// hash, the masked label, the source and the date.  When the identifier
/// could not be read the account is recorded as "not read" (see [unread]).
pub fn register(service: &str, kind: Kind, raw: &str, source: &str) -> Ref {
    register_full(
        service,
        kind,
        raw,
        source,
        Availability::Session,
        Missing::Nothing,
    )
}

/// Records an account of a service WITH its state.
///
/// MEASURED (2026-12-04, the phone): the account of an app is often NOT
/// usable (there is no credential for it), so the state travels with the
/// account: what the daemon can do with it today and what is missing.
pub fn register_full(
    service: &str,
    kind: Kind,
    raw: &str,
    source: &str,
    availability: Availability,
    missing: Missing,
) -> Ref {
    let raw = raw.trim();
    if raw.is_empty() {
        return unread_full(service, kind, source, availability, missing);
    }
    let hash = hash16(raw);
    let label = mask(kind, raw);
    let account = Account {
        service: service.to_string(),
        kind,
        hash: hash.clone(),
        label: label.clone(),
        source: source.to_string(),
        last_seen: now_epoch(),
        availability,
        missing,
    };
    let id = account.id();
    let mut store = load();
    let mut saved = store.get(&id).cloned().unwrap_or(account);
    saved.last_seen = now_epoch();
    if saved.source.trim().is_empty() {
        saved.source = source.to_string();
    }
    // The state is refreshed ONLY when the new one is better: a session
    // found today does not erase the token of yesterday.
    if availability > saved.availability {
        saved.availability = availability;
    }
    if missing != Missing::Nothing {
        saved.missing = missing;
    }
    // An account that IS usable has nothing missing.
    if saved.availability != Availability::Nothing {
        saved.missing = Missing::Nothing;
    }
    store.insert(id.clone(), saved);
    let _ = save(&store);
    Ref {
        id,
        kind: kind.as_str().to_string(),
        label,
    }
}

/// The account of a service whose identifier could NOT be read.
///
/// The entry says so: the hash is the one of the word [UNREAD] and the
/// label says that the identifier was not read.  Nothing is invented.
pub fn unread(service: &str, kind: Kind, source: &str) -> Ref {
    unread_full(service, kind, source, Availability::Nothing, Missing::Login)
}

/// The account of a service whose identifier could NOT be read, with its
/// state.
pub fn unread_full(
    service: &str,
    kind: Kind,
    source: &str,
    availability: Availability,
    missing: Missing,
) -> Ref {
    let account = Account {
        service: service.to_string(),
        kind,
        hash: hash16(UNREAD),
        label: UNREAD_LABEL.to_string(),
        source: source.to_string(),
        last_seen: now_epoch(),
        availability,
        missing,
    };
    let id = account.id();
    let mut store = load();
    let mut saved = store.get(&id).cloned().unwrap_or(account);
    saved.last_seen = now_epoch();
    if saved.source.trim().is_empty() {
        saved.source = source.to_string();
    }
    store.insert(id.clone(), saved);
    let _ = save(&store);
    Ref {
        id,
        kind: kind.as_str().to_string(),
        label: UNREAD_LABEL.to_string(),
    }
}

/// The accounts of the store (the ones of a service when it is named).
pub fn list(service: Option<&str>) -> Value {
    let store = load();
    let mut items: Vec<Value> = store
        .values()
        .filter(|a| match service {
            Some(s) => a.service == s,
            None => true,
        })
        .map(|a| a.to_json())
        .collect();
    items.sort_by(|a, b| {
        let sa = a["service"].as_str().unwrap_or("");
        let sb = b["service"].as_str().unwrap_or("");
        sa.cmp(sb)
            .then_with(|| {
                a["label"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["label"].as_str().unwrap_or(""))
            })
            .then_with(|| {
                a["id"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["id"].as_str().unwrap_or(""))
            })
    });
    json!({
        "ok": true,
        "total": items.len(),
        "accounts": items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_sixteen_hex_chars_and_it_is_stable() {
        let h = hash16("jfcarrb@gmail.com");
        assert_eq!(h.len(), HASH_CHARS);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(h, hash16("jfcarrb@gmail.com"));
        assert_ne!(h, hash16("timofonic@gmail.com"));
    }

    #[test]
    fn the_mask_never_shows_the_identifier() {
        assert_eq!(mask(Kind::Email, "jfcarrb@gmail.com"), "jf***@***.com");
        assert_eq!(mask(Kind::Phone, "+34600111222"), "+34***1222");
        assert_eq!(mask(Kind::User, "239135356887278"), "2391***7278");
        assert_eq!(mask(Kind::GoogleId, "123456789012"), "1234***9012");
        // A short value is masked entirely.
        assert_eq!(mask(Kind::User, "abc"), "***");
        // The mask of an email never keeps the domain.
        let m = mask(Kind::Email, "owner@corp.example.com");
        assert!(!m.contains("corp"));
        assert!(!m.contains("owner"));
    }

    #[test]
    fn the_kind_of_a_name_is_known() {
        assert_eq!(Kind::parse("email"), Some(Kind::Email));
        assert_eq!(Kind::parse(" google_id "), Some(Kind::GoogleId));
        assert_eq!(Kind::parse("nope"), None);
        assert_eq!(Kind::Phone.as_str(), "phone");
    }

    #[test]
    fn the_state_and_the_missing_are_known_names() {
        assert_eq!(Availability::parse("token"), Some(Availability::Token));
        assert_eq!(Availability::parse("session"), Some(Availability::Session));
        assert_eq!(Availability::parse("nothing"), Some(Availability::Nothing));
        assert_eq!(Availability::parse("nope"), None);
        assert_eq!(Missing::parse("consent"), Some(Missing::Consent));
        assert_eq!(Missing::parse("login"), Some(Missing::Login));
        assert_eq!(Missing::parse("token"), Some(Missing::Token));
        assert_eq!(Missing::parse("nothing"), Some(Missing::Nothing));
        assert_eq!(Missing::parse("nope"), None);
    }

    #[test]
    fn the_state_is_ordered_from_the_best_to_the_worst() {
        // A token is better than a session and a session is better than
        // nothing: the comparison of the store relies on it.
        assert!(Availability::Token > Availability::Session);
        assert!(Availability::Session > Availability::Nothing);
        assert!(Availability::Token > Availability::Nothing);
        assert!(Availability::ALL[0] == Availability::Token);
    }

    #[test]
    fn the_merge_keeps_the_account() {
        let con = Ref {
            id: "claude::email::0123456789abcdef".to_string(),
            kind: "email".to_string(),
            label: "ow***@***.com".to_string(),
        };
        let sin = Ref::default();
        // The incoming one wins.
        assert_eq!(merge_ref(&con, &sin), con);
        // The stored one is kept when the incoming one has no account.
        assert_eq!(merge_ref(&sin, &con), con);
    }

    #[test]
    fn the_filter_only_keeps_the_account_that_is_asked_for() {
        let a = Ref {
            id: "claude::email::0123456789abcdef".to_string(),
            kind: "email".to_string(),
            label: "ow***@***.com".to_string(),
        };
        let b = Ref {
            id: "claude::email::fedcba9876543210".to_string(),
            kind: "email".to_string(),
            label: "ot***@***.com".to_string(),
        };
        assert!(matches(&a, None));
        assert!(matches(&a, Some("")));
        assert!(matches(&a, Some("claude::email::0123456789abcdef")));
        assert!(!matches(&b, Some("claude::email::0123456789abcdef")));
        // The label is also a filter.
        assert!(matches(&a, Some("ow***@***.com")));
    }
}
