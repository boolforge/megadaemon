// ! The contacts of the phone, inside MegaDaemon: every conversation of
// ! WhatsApp, Telegram (and its forks), Signal, Molly and the rest of the
// ! services shows the NAME of the other party instead of a number or an id.
//!
// ! MEASURED (2026-12-04, the boss): "copy the contacts of the mobile phone
// ! into MegaDaemon and make WhatsApp, Telegram, Nagram and the others able
// ! to see the names, so I do not just see the damn number or id".
//!
// ! WHERE THEY COME FROM
//! --------------------
// ! The provider of the contacts of Android keeps ONE SQLite database
//! (`contacts2.db`, with its `-wal` and its `-shm`).  The AOSP provider
//! (`com.android.providers.contacts`) and the Samsung one
//! (`com.samsung.android.providers.contacts`, the one of this phone) write
// ! the same schema:
//!
//!   * `raw_contacts`: one row per contact, with its display name, its
//!     `account_id` (the account it belongs to: Google, Samsung, the SIM,
// !     the phone itself) and its flags;
//!   * `accounts`: `_id`, `account_name`, `account_type`;
//!   * `data`: one row per datum; the `mimetype` says what it is
//!     (`vnd.android.cursor.item/name`, `.../phone_v2`, `.../email_v2`,
//!     `.../nickname`, `.../organization`).
//!
// ! MEASURED (2026-12-04, the phone): this Samsung provider has NO
//! `account_name`/`account_type` columns in `raw_contacts` (the account
//! lives in `accounts` and is joined by `account_id`), so the reader
// ! introspects the real columns instead of assuming the AOSP ones.
//!
// ! HOW THE NAMES REACH THE CONVERSATIONS
//! -------------------------------------
//! The index is consulted when a conversation is READ (`list_conversations`,
//! `get_conversation`, the search), not when it is imported: a contact that
// ! is added to the phone shows its name at once, without importing again.
// ! Nothing is translated and nothing is invented: a handle that is not in
// ! the contacts keeps its raw value, and the UI shows it as the handle.
//!
// ! THE KEYS OF A HANDLE
//! --------------------
// ! A phone is matched by its digits: the whole number and its last
//! `conversations.contacts_match_digits` digits (9 by default), so a number
//! stored without the country code (`600000000`) still matches the JID of
//! WhatsApp (`34600000000@s.whatsapp.net`).  An email is matched in lower
// ! case.  A numeric id that is not a phone (the uid of Telegram) is NOT
// ! matched by itself: the extractor stores the phone of the peer in
//! `peer_phone` when the app knows it.
//!
// ! MEASURED (2026-12-04, the phone, the agenda of the owner): 1,181 rows of
// ! phone, 561 different numbers and 12 of them are CLAIMED BY TWO CONTACTS
//! WITH DIFFERENT NAMES (the same number saved in two accounts, `Gabriel
//! Camacho` in Google and `Gabriel Lat` in WhatsApp).  The old index took
// ! the FIRST one, so the conversation showed a name that was not always the
// ! right one.  Now a key that two different people claim is NOT used (the
// ! conversation keeps its handle) and the contact of the account of the app
//! wins when there is one (`conversations.contacts_prefer_account`).
//!
// ! MEASURED (2026-12-04, the phone): the agenda also stores the number with
//! its extension (`+34 600 000 000 ext. 12`) and with the international
//! prefix (`003460000000`); the digits of the extension were part of the
// ! key and the contact was lost.  The variants of a number (the number
// ! itself, the number without the extension and the number without the
//! `00`) are the keys now.  When the main key does not match, the last
//! `conversations.contacts_match_digits_min` digits (8 by default) are
// ! tried, and only if that key is not ambiguous.

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

// / The providers of contacts of Android (they all write the same schema).
pub const PROVIDERS: &[&str] = &[
    "com.android.providers.contacts",
    "com.samsung.android.providers.contacts",
    "com.google.android.providers.contacts",
];

// / The minimum number of digits of a handle that is looked up (a short
// /service number is never a contact).
const MIN_DIGITS: usize = 6;

// / One contact of the phone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    // / The identifier of the raw contact in the provider.
    pub id: String,
    // / The display name (empty when the phone has none).
    pub name: String,
    // / The given name.
    pub given: String,
    // / The family name.
    pub family: String,
    // / The nickname.
    pub nickname: String,
    // / The organization.
    pub organization: String,
    // / The phone numbers, as the phone stores them.
    pub phones: Vec<String>,
    // / The email addresses.
    pub emails: Vec<String>,
    /// The accounts it belongs to (`type:name`).
    pub accounts: Vec<String>,
    /// Whether it is a favorite.
    pub starred: bool,
}

impl Contact {
    // / The name that is shown: the display name, then the given and family
    // / names, then the nickname, then the organization.
    pub fn display(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_string();
        }
        let full = format!("{} {}", self.given.trim(), self.family.trim());
        let full = full.trim();
        if !full.is_empty() {
            return full.to_string();
        }
        let nick = self.nickname.trim();
        if !nick.is_empty() {
            return nick.to_string();
        }
        self.organization.trim().to_string()
    }

    // / The document of the store.
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.display(),
            "given": self.given,
            "family": self.family,
            "nickname": self.nickname,
            "organization": self.organization,
            "phones": self.phones,
            "emails": self.emails,
            "accounts": self.accounts,
            "starred": self.starred,
        })
    }

    // / The contact of a document of the store.
    fn from_json(v: &Value) -> Contact {
        let lista = |k: &str| -> Vec<String> {
            v.get(k)
                .and_then(|x| x.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let texto =
            |k: &str| -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string() };
        Contact {
            id: texto("id"),
            name: texto("name"),
            given: texto("given"),
            family: texto("family"),
            nickname: texto("nickname"),
            organization: texto("organization"),
            phones: lista("phones"),
            emails: lista("emails"),
            accounts: lista("accounts"),
            starred: v.get("starred").and_then(|x| x.as_bool()).unwrap_or(false),
        }
    }
}

/// The digits of a phone number: `+34 600 000 000` -> `34600000000`.
pub fn digits(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit()).collect()
}

// / How many trailing digits identify a phone number.
fn match_digits() -> usize {
    crate::effective_config::u64_de("conversations.contacts_match_digits", 9) as usize
}

// / How many trailing digits identify a phone number when the main key does
// / not match (the key of reserve).
fn match_digits_min() -> usize {
    crate::effective_config::u64_de("conversations.contacts_match_digits_min", 8) as usize
}

// / Whether the contact of the account of the app wins when the same
// / number is in two contacts with different names.
fn prefer_account() -> bool {
    crate::effective_config::bool_de("conversations.contacts_prefer_account", true)
}

// / Whether a key that two different people claim is not used.
///
// / MEASURED (2026-12-04, the phone): 5 chats (1 of WhatsApp and 4 of
// / Telegram) had a number that is in two contacts with the names of two
// / different people (a shared line of an organization): the old index
// / showed the name of the first one, which was not always the right one.
fn strict() -> bool {
    crate::effective_config::bool_de("conversations.contacts_strict", true)
}

// / The markers of an extension in the raw value of a phone number.
const EXTENSION_MARKERS: &[&str] = &["ext", "extension", "anexo", "poste"];

// / The part of a raw value that IS the number (without the extension).
///
// / MEASURED (2026-12-04, the phone): the agenda of the owner stores the
/// extension after the number (`+34 600 000 000 ext. 12`); the digits of
// / the extension were part of the key and the contact was lost.
fn without_extension(raw: &str) -> &str {
    let t = raw.trim();
    let lower = t.to_ascii_lowercase();
    let mut cut: Option<usize> = None;
    for marker in EXTENSION_MARKERS {
        let mut from = 0usize;
        while let Some(pos) = lower[from..].find(marker) {
            let start = from + pos;
            let end = start + marker.len();
            let before = t[..start].chars().last();
            let after = t[end..].trim();
            let only_digits = !after.is_empty()
                && after
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == ' ');
            if only_digits
                && before
                    .map(|c| c.is_whitespace() || c == '-' || c == '(')
                    .unwrap_or(false)
            {
                cut = Some(cut.map_or(start, |c: usize| c.min(start)));
            }
            from = end;
        }
    }
    match cut {
        Some(c) => t[..c].trim_end(),
        None => t,
    }
}

// / The variants of a phone number that are looked up: the number itself,
// / the number without its extension and the number without the
/// international prefix (`003460000000`).
fn phone_variants(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let raw_digits = digits(raw);
    if !raw_digits.is_empty() {
        out.push(raw_digits);
    }
    let clean = digits(without_extension(raw));
    if !clean.is_empty() && !out.contains(&clean) {
        out.push(clean);
    }
    let mut i = 0;
    while i < out.len() {
        let v = out[i].clone();
        if v.starts_with("00") && v.len() > 2 {
            let without_country = v[2..].to_string();
            if !out.contains(&without_country) {
                out.push(without_country);
            }
        }
        i += 1;
    }
    out
}

/// The keys of a number: the whole number and its last `n` digits.
fn variant_keys(v: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    if v.len() < MIN_DIGITS {
        return out;
    }
    out.push(format!("tel:{}", v));
    if v.len() >= n {
        out.push(format!("tel:{}", &v[v.len() - n..]));
    }
    out
}

/// The key of RESERVE of a number: its last `n2` digits.  It is used
// / only when the main keys do not match.
fn fallback_key(v: &str, n2: usize) -> Option<String> {
    if n2 == 0 || v.len() < n2 || v.len() < MIN_DIGITS {
        return None;
    }
    Some(format!("tel:{}", &v[v.len() - n2..]))
}

// / The keys of a phone number (the main ones).
pub fn phone_keys(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in phone_variants(raw) {
        for k in variant_keys(&v, match_digits()) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

// / The keys of RESERVE of a phone number (the shorter tail).
pub fn fallback_keys(raw: &str) -> Vec<String> {
    let n2 = match_digits_min();
    let mut out: Vec<String> = Vec::new();
    for v in phone_variants(raw) {
        if let Some(k) = fallback_key(&v, n2) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

// / The keys a raw handle can be looked up with (a JID, a phone, an email).
///
// / MEASURED (2026-12-04, the isolated test bank): the first version took
/// every `local@domain.with.dots` as an email, and the JID of WhatsApp
/// (`34600000001@s.whatsapp.net`) has dots in its domain: it was never
// /resolved.  A handle is an email when its local part has letters; to
// / numeric local part is a phone ONLY on the phone servers of WhatsApp
/// (`s.whatsapp.net`, `c.us`) or when there is no `@` at all.  The ids of
/// the apps (`telegram:chat_123456789`, `...@lid`) are never phones.
pub fn keys_of(raw: &str) -> Vec<String> {
    handle_keys(raw, false)
}

// / The keys of RESERVE of a raw handle (the shorter tail).
///
// / MEASURED (2026-12-04, the phone): a number of the agenda with less
/// than `conversations.contacts_match_digits` digits did not match the
/// JID of its chat (`6011222` against `346011227@s.whatsapp.net`).  The
// / key of reserve is tried only when the main keys do not match, and only
// / when it is not ambiguous.
pub fn keys_of_fallback(raw: &str) -> Vec<String> {
    handle_keys(raw, true)
}

// / The keys of a handle: the main ones or the ones of reserve.
fn handle_keys(raw: &str, reserva: bool) -> Vec<String> {
    let t = raw.trim();
    if t.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut local = t;
    if let Some((user, domain)) = t.split_once('@') {
        local = user;
        if !user.is_empty() && domain.contains('.') && !domain.contains(' ') {
            out.push(format!("mail:{}", t.to_lowercase()));
            if user.chars().any(|c| c.is_alphabetic()) {
                return out;
            }
        }
        // The groups, the newsletters and the internal ids are not phones.
        if domain != "s.whatsapp.net" && domain != "c.us" {
            return out;
        }
        // The device suffix of a JID (`34600000001:12@s.whatsapp.net`) is not
        // part of the phone.
        local = local.split(':').next().unwrap_or(local);
    }
    // A phone has no letters: an id with letters is never looked up.
    if local.chars().any(|c| c.is_alphabetic()) {
        return out;
    }
    if reserva {
        for v in phone_variants(local) {
            if let Some(k) = fallback_key(&v, match_digits_min()) {
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
    } else {
        for v in phone_variants(local) {
            for k in variant_keys(&v, match_digits()) {
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
    }
    out
}

// / The root of the data of the apps of the device.
///
// / The environment variable exists so the tests can point the reader at a
// / temporary tree instead of the real device.
fn data_root() -> String {
    std::env::var("MD_CONTACTS_DATA_ROOT").unwrap_or_else(|_| "/data/data".to_string())
}

// / The directory of the contacts of the instance.
fn dir() -> PathBuf {
    let d = PathBuf::from(crate::cockpit_server::state_dir()).join("contacts");
    let _ = std::fs::create_dir_all(&d);
    d
}

// / The store of the contacts (one JSON document, 0600).
fn store_path() -> PathBuf {
    dir().join("contacts.json")
}

/// `(mtime, bytes)` of a file.
fn mark_of(path: &Path) -> (u64, u64) {
    match std::fs::metadata(path) {
        Ok(m) => (
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            m.len(),
        ),
        Err(_) => (0, 0),
    }
}

// / The index of the contacts in memory (reloaded when the store changes).
struct Index {
    mtime: u64,
    bytes: u64,
    contacts: Vec<Contact>,
    // / Every key and the contacts that claim it.
    by_key: HashMap<String, Vec<usize>>,
    // / The keys of reserve and the contacts that claim them.
    by_fallback: HashMap<String, Vec<usize>>,
}

impl Index {
    // / Reads the store and builds the index.
    fn load(path: &Path, mtime: u64, bytes: u64) -> Option<Index> {
        let text = std::fs::read_to_string(path).ok()?;
        let doc: Value = serde_json::from_str(&text).ok()?;
        let contacts: Vec<Contact> = doc
            .get("contacts")
            .and_then(|c| c.as_array())
            .map(|a| a.iter().map(Contact::from_json).collect())
            .unwrap_or_default();
        let (by_key, by_fallback) = index_of_contacts(&contacts);
        Some(Index {
            mtime,
            bytes,
            contacts,
            by_key,
            by_fallback,
        })
    }

    // / The contact of a key.
    ///
    // / A key that two DIFFERENT people claim (the same number saved in two
    // / accounts with different names) is NOT used: the conversation keeps
    // / its handle instead of a name that may be the wrong one.  When the
    // / account of the app has that number, its contact wins.
    fn contact_of_key(&self, key: &str, accounts: &[&str]) -> Option<usize> {
        let list = self.by_key.get(key)?;
        self.choose(list, accounts)
    }

    // / The contact of a key of reserve (the shorter tail).
    fn contact_of_fallback(&self, key: &str, accounts: &[&str]) -> Option<usize> {
        let list = self.by_fallback.get(key)?;
        self.choose(list, accounts)
    }

    // / The contact to use among the claimants of a key.
    fn choose(&self, list: &[usize], accounts: &[&str]) -> Option<usize> {
        let claimants: Vec<(String, Vec<String>)> = list
            .iter()
            .map(|i| {
                (
                    self.contacts[*i].display(),
                    self.contacts[*i].accounts.clone(),
                )
            })
            .collect();
        let elegido = choose_claimant(&claimants, accounts, strict())?;
        list.get(elegido).copied()
    }
}

// / The keys of a list of contacts: every key and the contacts that claim
// / it, and the same for the keys of reserve.
///
// / The keys of the phones are the digits of the raw value (the letters do
// / not hide a number), with the variants of the number (without the
// / extension and without the international prefix).  The emails are keyed
// / by their address in lower case.
pub fn index_of_contacts(
    contacts: &[Contact],
) -> (HashMap<String, Vec<usize>>, HashMap<String, Vec<usize>>) {
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_fallback: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, c) in contacts.iter().enumerate() {
        if c.display().is_empty() {
            continue;
        }
        for p in &c.phones {
            for k in phone_keys(p) {
                let list = by_key.entry(k).or_default();
                if !list.contains(&i) {
                    list.push(i);
                }
            }
            for k in fallback_keys(p) {
                let list = by_fallback.entry(k).or_default();
                if !list.contains(&i) {
                    list.push(i);
                }
            }
        }
        for e in &c.emails {
            for k in keys_of(e) {
                if k.starts_with("mail:") {
                    let list = by_key.entry(k).or_default();
                    if !list.contains(&i) {
                        list.push(i);
                    }
                }
            }
        }
    }
    (by_key, by_fallback)
}

// / The name of a contact, normalized: the letters and the digits only.
///
// / MEASURED (2026-12-04, the phone): the same contact is saved in several
// / accounts and the name is not always written the same way
/// (`juanjomel2@gmail.com` and `juanjomel2@gmail com`).  The names are
// / compared with that normalization.
pub fn normalized_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

// / The first word of a name (the given name).
fn first_word(name: &str) -> String {
    name.split_whitespace().next().unwrap_or("").to_lowercase()
}

// / Whether two names are the same person.
///
// / MEASURED (2026-12-04, the phone): the same number is in two contacts
/// whose names are the same one truncated (`Marina Trans` and `Marina
/// Asociacion Trans`): the name is not always complete in every account.
pub fn same_person(a: &str, b: &str) -> bool {
    if normalized_name(a) == normalized_name(b) {
        return true;
    }
    let pa = first_word(a);
    !pa.is_empty() && pa == first_word(b)
}

// / The claimant of a key that must be used.
///
// / MEASURED (2026-12-04, the phone): the same number was in two contacts
/// with different names (`Gabriel Camacho` in Google and `Gabriel Lat` in
// / WhatsApp) and the old index took the first one, so the conversation
// / showed a name that was not always the right one.
///
// /* A key that two DIFFERENT people claim is NOT used: the conversation
// / keeps its handle and nothing is invented.
// /* A key that ONE person claims (the same number saved in two
// / accounts) is used: the contact of the account of the app wins (it
// / is the name the owner sees in the app) and, when there is none, the
// / most complete name wins.
pub fn choose_claimant(
    claimants: &[(String, Vec<String>)],
    accounts: &[&str],
    estricto: bool,
) -> Option<usize> {
    if claimants.is_empty() {
        return None;
    }
    if !estricto {
        // The old behavior: the first claimant wins.
        return Some(0);
    }
    for (i, (a, _)) in claimants.iter().enumerate() {
        for (j, (b, _)) in claimants.iter().enumerate() {
            if i != j && !same_person(a, b) {
                // Two different people claim the key.
                return None;
            }
        }
    }
    // The contact of the account of the app wins: it is the name the owner
    // see in the app.
    for (i, (_, contact_accounts)) in claimants.iter().enumerate() {
        if accounts.iter().any(|c| {
            contact_accounts
                .iter()
                .any(|a| a.split(':').next() == Some(*c))
        }) {
            return Some(i);
        }
    }
    // The most complete name.
    let mut elegido = 0;
    for (i, (n, _)) in claimants.iter().enumerate() {
        if n.trim().chars().count() > claimants[elegido].0.trim().chars().count() {
            elegido = i;
        }
    }
    Some(elegido)
}

// / The accounts of the apps: the contact of the account of the app wins
// / when the same number is in two contacts with different names.
///
// / MEASURED (2026-12-04, the phone): the agenda of the owner has the
// / contacts of Google, of WhatsApp, of Telegram, of Nagram and of Meet.
pub fn accounts_of_service(servicio: &str) -> &'static [&'static str] {
    match servicio {
        "whatsapp" => &["com.whatsapp"],
        "telegram" => &["org.telegram.messenger", "fork.risin42.nagramx"],
        "signal" => &["org.thoughtcrime.securesms"],
        "molly" => &["im.molly.app"],
        _ => &[],
    }
}

// / The index of the contacts (lazily loaded, reloaded when the store
/// changes on disk).
static INDEX: OnceLock<RwLock<Option<Index>>> = OnceLock::new();

/// Runs `f` with the index of the contacts (`None` when there is no store).
fn with_index<T>(f: impl FnOnce(&Index) -> T) -> Option<T> {
    let path = store_path();
    let (mtime, bytes) = mark_of(&path);
    if mtime == 0 || bytes == 0 {
        return None;
    }
    let cell = INDEX.get_or_init(|| RwLock::new(None));
    {
        let guard = cell.read().ok()?;
        if let Some(idx) = guard.as_ref() {
            if idx.mtime == mtime && idx.bytes == bytes {
                return Some(f(idx));
            }
        }
    }
    let loaded = Index::load(&path, mtime, bytes)?;
    let mut guard = cell.write().ok()?;
    *guard = Some(loaded);
    let idx = guard.as_ref()?;
    Some(f(idx))
}

// / Whether the names of the contacts are resolved when a conversation is
/// read.
pub fn enabled() -> bool {
    crate::effective_config::bool_de("conversations.contacts_enabled", true)
}

// / The contact of a raw handle (a phone, a JID, an email).
pub fn contact_for(raw: &str) -> Option<Contact> {
    contact_for_service(raw, "")
}

// / The contact of a raw handle, with the accounts of the service of the
/// conversation.
///
// / The contact of the account of the app wins when the same number is in
/// two contacts with different names (`conversations.contacts_prefer_account`).
pub fn contact_for_service(raw: &str, servicio: &str) -> Option<Contact> {
    let keys = keys_of(raw);
    if keys.is_empty() {
        return None;
    }
    let accounts: &[&str] = if prefer_account() {
        accounts_of_service(servicio)
    } else {
        &[]
    };
    with_index(|idx| {
        for k in &keys {
            if let Some(i) = idx.contact_of_key(k, accounts) {
                return idx.contacts.get(i).cloned();
            }
        }
        // The keys of reserve: only when the main keys do not match.
        for k in keys_of_fallback(raw) {
            if let Some(i) = idx.contact_of_fallback(&k, accounts) {
                return idx.contacts.get(i).cloned();
            }
        }
        None
    })
    .flatten()
}

/// The NAME of the contact of a raw handle (`None` when it is not a contact).
pub fn name_for(raw: &str) -> Option<String> {
    contact_for(raw)
        .map(|c| c.display())
        .filter(|n| !n.is_empty())
}

// / The NAME of the contact of a raw handle, with the accounts of the
// /service of the conversation.
pub fn name_for_service(raw: &str, servicio: &str) -> Option<String> {
    contact_for_service(raw, servicio)
        .map(|c| c.display())
        .filter(|n| !n.is_empty())
}

// / Whether a stored title is really a handle (a number, a JID, an id) and
// /not a name.
fn looks_like_identifier(title: &str, id: &str) -> bool {
    let t = title.trim();
    if t.is_empty() || t == id {
        return true;
    }
    // The raw name of Telegram (`first;;;last`) and the JIDs of WhatsApp.
    if t.contains(";;;") || t.contains('@') {
        return true;
    }
    // The masked phone of a LID of WhatsApp (`+34∙∙∙∙∙∙∙22`) is a handle too.
    t.chars().all(|c| {
        c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | '(' | ')' | ' ' | '/' | ':' | '∙')
    })
}

// / Applies the names of the contacts to a conversation document (the one
// / the UI reads).
///
// / The title becomes the NAME when the stored title is a number or an id;
/// the raw handle is always kept in `handle` and the contact in `contact`,
// / so the UI can show the name and, small, the number it came from.
pub fn decorate(conv: &mut Value) {
    if !enabled() || !conv.is_object() {
        return;
    }
    let id = conv
        .get("id")
        .or_else(|| conv.get("conversation_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let title = conv
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let peer = conv
        .get("peer_phone")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let servicio = conv
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut handle = String::new();
    let mut found: Option<Contact> = None;
    for cand in [peer.as_str(), id.as_str(), title.as_str()] {
        if cand.trim().is_empty() {
            continue;
        }
        if let Some(c) = contact_for_service(cand, &servicio) {
            if !c.display().is_empty() {
                handle = cand.to_string();
                found = Some(c);
                break;
            }
        }
    }
    let Some(c) = found else {
        if !peer.is_empty() {
            conv["handle"] = json!(peer);
        }
        return;
    };
    let raw = if handle.is_empty() {
        id.clone()
    } else {
        handle
    };
    conv["handle"] = json!(raw);
    conv["contact"] = json!({
        "name": c.display(),
        "phones": c.phones,
        "emails": c.emails,
        "accounts": c.accounts,
        "starred": c.starred,
    });
    if looks_like_identifier(&title, &id) {
        conv["title"] = json!(c.display());
        conv["title_resolved"] = json!(true);
    }
}

// / What the device has and what the store holds (no secrets).
pub fn status() -> Value {
    let path = store_path();
    let (mtime, bytes) = mark_of(&path);
    let (contacts, keys) =
        with_index(|idx| (idx.contacts.len(), idx.by_key.len())).unwrap_or((0, 0));
    let root = data_root();
    let mut device: Vec<Value> = Vec::new();
    for p in PROVIDERS {
        let db = PathBuf::from(format!("{root}/{p}/databases/contacts2.db"));
        if db.is_file() {
            device.push(json!({
                "provider": p,
                "path": db.display().to_string(),
                "bytes": std::fs::metadata(&db).map(|m| m.len()).unwrap_or(0),
                "wal": PathBuf::from(format!("{}-wal", db.display())).is_file(),
            }));
        }
    }
    json!({
        "ok": true,
        "enabled": enabled(),
        "store": path.display().to_string(),
        "store_bytes": bytes,
        "imported_at": mtime,
        "contacts": contacts,
        "keys": keys,
        "device": device,
        "match_digits": match_digits(),
        "match_digits_min": match_digits_min(),
        "prefer_account": prefer_account(),
        "strict": strict(),
    })
}

// / Searches the contacts by name, phone or email.
pub fn search(query: &str, limit: usize) -> Value {
    let q = query.trim().to_lowercase();
    let dq = digits(query);
    let limit = limit.clamp(1, 500);
    let hits: Vec<Value> = with_index(|idx| {
        let mut out: Vec<Value> = Vec::new();
        for c in &idx.contacts {
            let name = c.display().to_lowercase();
            let por_nombre = !q.is_empty() && name.contains(&q);
            let por_telefono = dq.len() >= 3 && c.phones.iter().any(|p| digits(p).contains(&dq));
            let por_correo =
                !q.is_empty() && c.emails.iter().any(|e| e.to_lowercase().contains(&q));
            if por_nombre || por_telefono || por_correo {
                out.push(c.to_json());
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    })
    .unwrap_or_default();
    json!({
        "ok": true,
        "query": query,
        "returned": hits.len(),
        "contacts": hits,
    })
}

// --------------------------------------------------------------------------- //
// Reading the database of the provider
// --------------------------------------------------------------------------- //

/// An identifier of SQL, quoted.
fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

// / The tables of a database.
fn tables(conn: &rusqlite::Connection) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'") else {
        return out;
    };
    if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
        for t in rows.flatten() {
            out.push(t);
        }
    }
    out
}

// / The columns of a table.
fn columns(conn: &rusqlite::Connection, table: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({})", ident(table))) else {
        return out;
    };
    if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) {
        for c in rows.flatten() {
            out.push(c);
        }
    }
    out
}

/// The first column of `candidates` that the table has.
fn first(cols: &[String], candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .find(|c| cols.iter().any(|x| x == *c))
        .map(|c| c.to_string())
}

// / A value of SQLite as text (empty when it is not text or a number).
fn text_of(v: &rusqlite::types::Value) -> String {
    match v {
        rusqlite::types::Value::Text(t) => t.clone(),
        rusqlite::types::Value::Integer(n) => n.to_string(),
        rusqlite::types::Value::Real(f) => f.to_string(),
        _ => String::new(),
    }
}

// / READS the contacts of an open database of the provider.
///
// / The schema is introspected (the AOSP and the Samsung providers do not
// / have the same columns) and nothing is assumed: a table that is not there
// / is an error, never a panic and never invented data.
pub fn read_contacts(conn: &rusqlite::Connection, max: usize) -> Result<Vec<Contact>, String> {
    let tablas = tables(conn);
    let tiene = |t: &str| tablas.iter().any(|x| x == t);
    if !tiene("raw_contacts") || !tiene("data") {
        return Err(
            "the database has no raw_contacts/data tables (it is not the contacts provider)"
                .to_string(),
        );
    }
    let raw_cols = columns(conn, "raw_contacts");
    let data_cols = columns(conn, "data");
    let id_col = first(&raw_cols, &["_id", "id"])
        .ok_or_else(|| "raw_contacts has no identifier column".to_string())?;
    let name_col = first(&raw_cols, &["display_name", "name"]);
    let account_col = first(&raw_cols, &["account_id"]);
    let starred_col = first(&raw_cols, &["starred"]);
    let deleted_col = first(&raw_cols, &["deleted"]);

    // The accounts (`type:name`), when the provider keeps them apart.
    let mut accounts: BTreeMap<i64, String> = BTreeMap::new();
    if tiene("accounts") {
        let cols = columns(conn, "accounts");
        if let (Some(aid), Some(aname), Some(atype)) = (
            first(&cols, &["_id", "id"]),
            first(&cols, &["account_name", "name"]),
            first(&cols, &["account_type", "type"]),
        ) {
            let sql = format!(
                "SELECT {}, {}, {} FROM accounts",
                ident(&aid),
                ident(&aname),
                ident(&atype)
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, rusqlite::types::Value>(1)?,
                        row.get::<_, rusqlite::types::Value>(2)?,
                    ))
                }) {
                    for (id, name, kind) in rows.flatten() {
                        let name = text_of(&name);
                        let kind = text_of(&kind);
                        if !name.is_empty() || !kind.is_empty() {
                            accounts.insert(id, format!("{kind}:{name}"));
                        }
                    }
                }
            }
        }
    }

    // The raw contacts.
    let mut por_id: BTreeMap<i64, Contact> = BTreeMap::new();
    {
        let name_expr = name_col
            .as_ref()
            .map(|c| ident(c))
            .unwrap_or_else(|| "NULL".to_string());
        let account_expr = account_col
            .as_ref()
            .map(|c| ident(c))
            .unwrap_or_else(|| "NULL".to_string());
        let starred_expr = starred_col
            .as_ref()
            .map(|c| ident(c))
            .unwrap_or_else(|| "0".to_string());
        let where_deleted = deleted_col
            .as_ref()
            .map(|c| format!(" WHERE {} = 0", ident(c)))
            .unwrap_or_default();
        let sql = format!(
            "SELECT {}, {}, {}, {} FROM raw_contacts{}",
            ident(&id_col),
            name_expr,
            account_expr,
            starred_expr,
            where_deleted
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, rusqlite::types::Value>(1)?,
                    row.get::<_, rusqlite::types::Value>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (id, name, account, starred) in rows.flatten() {
            let mut c = Contact {
                id: id.to_string(),
                name: text_of(&name),
                starred: starred != 0,
                ..Contact::default()
            };
            if let rusqlite::types::Value::Integer(a) = account {
                if let Some(cuenta) = accounts.get(&a) {
                    c.accounts.push(cuenta.clone());
                }
            }
            por_id.insert(id, c);
        }
    }

    // The data: the name, the phones, the emails, the nickname, the
    // organization.  The mimetype is a text column or a foreign key to
    // `mimetypes`, depending on the provider.
    let (mime_expr, join) = if data_cols.iter().any(|c| c == "mimetype") {
        ("d.\"mimetype\"".to_string(), String::new())
    } else if data_cols.iter().any(|c| c == "mimetype_id") && tiene("mimetypes") {
        let mc = columns(conn, "mimetypes");
        let mid = first(&mc, &["_id", "id"])
            .ok_or_else(|| "mimetypes has no identifier column".to_string())?;
        let mname = first(&mc, &["mimetype", "name"])
            .ok_or_else(|| "mimetypes has no mimetype column".to_string())?;
        (
            format!("m.{}", ident(&mname)),
            format!(
                " LEFT JOIN mimetypes m ON d.\"mimetype_id\" = m.{}",
                ident(&mid)
            ),
        )
    } else {
        return Err(
            "the table data has no mimetype (neither the column nor mimetypes)".to_string(),
        );
    };
    let raw_ref = first(&data_cols, &["raw_contact_id", "contact_id"])
        .ok_or_else(|| "the table data has no raw_contact_id column".to_string())?;
    let d1 = data_cols
        .iter()
        .any(|c| c == "data1")
        .then(|| "d.\"data1\"".to_string())
        .unwrap_or_else(|| "NULL".to_string());
    let d2 = data_cols
        .iter()
        .any(|c| c == "data2")
        .then(|| "d.\"data2\"".to_string())
        .unwrap_or_else(|| "NULL".to_string());
    let d3 = data_cols
        .iter()
        .any(|c| c == "data3")
        .then(|| "d.\"data3\"".to_string())
        .unwrap_or_else(|| "NULL".to_string());
    let sql = format!(
        "SELECT d.{raw}, {mime_expr}, {d1}, {d2}, {d3} FROM data d{join}",
        raw = ident(&raw_ref)
    );
    {
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, rusqlite::types::Value>(1)?,
                    row.get::<_, rusqlite::types::Value>(2)?,
                    row.get::<_, rusqlite::types::Value>(3)?,
                    row.get::<_, rusqlite::types::Value>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (rid, mime, v1, v2, v3) in rows.flatten() {
            let Some(c) = por_id.get_mut(&rid) else {
                continue;
            };
            let mime = text_of(&mime).to_lowercase();
            let a = text_of(&v1);
            let b = text_of(&v2);
            let d = text_of(&v3);
            if mime.ends_with("/name") {
                if c.name.trim().is_empty() {
                    c.name = a.clone();
                }
                c.given = b;
                c.family = d;
            } else if mime.ends_with("/phone_v2") || mime.ends_with("/phone") {
                let a = a.trim();
                if !a.is_empty() && !c.phones.iter().any(|p| p == a) {
                    c.phones.push(a.to_string());
                }
            } else if mime.ends_with("/email_v2") || mime.ends_with("/email") {
                let a = a.trim();
                if !a.is_empty() && !c.emails.iter().any(|e| e == a) {
                    c.emails.push(a.to_string());
                }
            } else if mime.ends_with("/nickname") {
                c.nickname = a;
            } else if mime.ends_with("/organization") {
                c.organization = a;
            }
        }
    }

    let mut out: Vec<Contact> = por_id.into_values().collect();
    out.truncate(max.max(1));
    Ok(out)
}

// --------------------------------------------------------------------------- //
// The import
// --------------------------------------------------------------------------- //

/// Copies a file (0600).
fn copy_file(src: &Path, dst: &Path) -> Result<u64, String> {
    let data = std::fs::read(src).map_err(|e| format!("{}: {}", src.display(), e))?;
    std::fs::write(dst, &data).map_err(|e| format!("{}: {}", dst.display(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o600));
    }
    Ok(data.len() as u64)
}

// / Copies a database WITH its WAL and its SHM.
///
// / The WAL is not optional: the newest contacts live there until the
// / checkpoint, so a copy without it loses them.
fn copy_with_wal(src: &Path, dst: &Path) -> Result<u64, String> {
    let bytes = match copy_file(src, dst) {
        Ok(b) => b,
        Err(e) => {
            // The daemon without permissions on the data of the provider:
            // the root shell of the device copies it (only on the device: on
            // a laptop or in the CI there is no `su` and nothing to copy).
            if cfg!(target_os = "android") {
                let script = format!(
                    "cat {} > {} 2>/dev/null",
                    crate::android::sh_quote(&src.display().to_string()),
                    crate::android::sh_quote(&dst.display().to_string())
                );
                let _ = crate::android::root_exec(&script, 300_000, 200_000);
            }
            let bytes = std::fs::metadata(dst).map(|m| m.len()).unwrap_or(0);
            if bytes == 0 {
                return Err(e);
            }
            bytes
        }
    };
    for suffix in ["-wal", "-shm"] {
        let s = PathBuf::from(format!("{}{}", src.display(), suffix));
        if s.is_file() {
            let _ = copy_file(&s, &PathBuf::from(format!("{}{}", dst.display(), suffix)));
        }
    }
    Ok(bytes)
}

// / IMPORTS the contacts of the phone into the store of the instance.
///
// / The first provider that has a database is read (they all write the same
// / schema), the copy is read and the store is written atomically.
pub fn import() -> Value {
    let started = std::time::Instant::now();
    let root = data_root();
    let mut encontrado: Option<(String, PathBuf)> = None;
    for p in PROVIDERS {
        let db = PathBuf::from(format!("{root}/{p}/databases/contacts2.db"));
        if db.is_file() {
            encontrado = Some((p.to_string(), db));
            break;
        }
    }
    let Some((provider, db)) = encontrado else {
        return json!({
            "ok": false,
            "error": "no_contacts_provider",
            "reason": "no contacts2.db was found in the providers of the device",
            "providers": PROVIDERS,
        });
    };
    let copy = dir().join("contacts2.db");
    let bytes = match copy_with_wal(&db, &copy) {
        Ok(b) => b,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "copy_failed",
                "reason": e,
                "provider": provider,
                "source": db.display().to_string(),
            })
        }
    };
    let conn = match rusqlite::Connection::open_with_flags(
        &copy,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "open_failed",
                "reason": e.to_string(),
                "provider": provider,
                "source": db.display().to_string(),
            })
        }
    };
    let max = crate::effective_config::u64_de("conversations.contacts_max", 20000) as usize;
    let contacts = match read_contacts(&conn, max) {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "read_failed",
                "reason": e,
                "provider": provider,
                "source": db.display().to_string(),
            })
        }
    };
    drop(conn);
    let con_nombre = contacts.iter().filter(|c| !c.display().is_empty()).count();
    let con_telefono = contacts.iter().filter(|c| !c.phones.is_empty()).count();
    let doc = json!({
        "version": 1,
        "imported_at": crate::messaging::now_epoch(),
        "iso": crate::mesh::now_iso(),
        "provider": provider,
        "source": db.display().to_string(),
        "count": contacts.len(),
        "contacts": contacts.iter().map(|c| c.to_json()).collect::<Vec<Value>>(),
    });
    let path = store_path();
    let text = serde_json::to_string(&doc).unwrap_or_default();
    if let Err(e) = crate::util_fs::write_atomic(&path, text.as_bytes(), 0o600) {
        return json!({
            "ok": false,
            "error": "store_failed",
            "reason": e,
            "store": path.display().to_string(),
        });
    }
    // The index is rebuilt on the next read.
    if let Some(cell) = INDEX.get() {
        if let Ok(mut guard) = cell.write() {
            *guard = None;
        }
    }
    // The copy of the database is not needed once the store is written.
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", copy.display(), suffix));
    }
    json!({
        "ok": true,
        "provider": provider,
        "source": db.display().to_string(),
        "copied_bytes": bytes,
        "contacts": contacts.len(),
        "with_name": con_nombre,
        "with_phone": con_telefono,
        "store": path.display().to_string(),
        "store_bytes": text.len(),
        "duration_ms": started.elapsed().as_millis() as u64,
    })
}

# [cfg(test)]
mod tests {
    use super::*;

    // / A database of the provider with the schema of the Samsung phone
    /// (the account lives in `accounts`) and one contact of the AOSP one.
    fn sample_db(path: &Path) -> rusqlite::Connection {
        let conn = rusqlite::Connection::open(path).expect("the database is created");
        conn.execute_batch(
            "CREATE TABLE accounts (_id INTEGER PRIMARY KEY, account_name TEXT, account_type TEXT);
             INSERT INTO accounts VALUES (3, 'owner@gmail.com', 'com.google');
             INSERT INTO accounts VALUES (98, 'WhatsApp', 'com.whatsapp');
             CREATE TABLE mimetypes (_id INTEGER PRIMARY KEY, mimetype TEXT);
             INSERT INTO mimetypes VALUES (1, 'vnd.android.cursor.item/name');
             INSERT INTO mimetypes VALUES (2, 'vnd.android.cursor.item/phone_v2');
             INSERT INTO mimetypes VALUES (3, 'vnd.android.cursor.item/email_v2');
             INSERT INTO mimetypes VALUES (4, 'vnd.android.cursor.item/nickname');
             CREATE TABLE raw_contacts (_id INTEGER PRIMARY KEY, account_id INTEGER, display_name TEXT, starred INTEGER, deleted INTEGER);
             INSERT INTO raw_contacts VALUES (1, 3, 'Ada Lovelace', 1, 0);
             INSERT INTO raw_contacts VALUES (2, 98, 'Grace Hopper', 0, 0);
             INSERT INTO raw_contacts VALUES (3, 3, 'Deleted Person', 0, 1);
             CREATE TABLE data (_id INTEGER PRIMARY KEY, mimetype_id INTEGER, raw_contact_id INTEGER, data1 TEXT, data2 TEXT, data3 TEXT);
             INSERT INTO data VALUES (1, 1, 1, 'Ada Lovelace', 'Ada', 'Lovelace');
             INSERT INTO data VALUES (2, 2, 1, '+34 600 000 001', '2', NULL);
             INSERT INTO data VALUES (3, 2, 1, '600000002', '1', NULL);
             INSERT INTO data VALUES (4, 3, 1, 'ada@example.com', '1', NULL);
             INSERT INTO data VALUES (5, 4, 1, 'The Countess', NULL, NULL);
             INSERT INTO data VALUES (6, 1, 2, 'Grace Hopper', 'Grace', 'Hopper');
             INSERT INTO data VALUES (7, 2, 2, '34600000003', '1', NULL);
             INSERT INTO data VALUES (8, 1, 3, 'Deleted Person', 'Deleted', 'Person');",
        )
        .expect("the schema is written");
        conn
    }

    # [test]
    fn the_digits_of_a_number_are_its_key() {
        assert_eq!(digits("+34 600 000 001"), "34600000001");
        assert_eq!(digits("34600000001@s.whatsapp.net"), "34600000001");
        assert_eq!(digits(""), "");
    }

    # [test]
    fn the_keys_of_a_handle_are_the_number_and_its_tail() {
        let keys = keys_of("34600000001@s.whatsapp.net");
        assert!(keys.contains(&"tel:34600000001".to_string()));
        assert!(keys.contains(&"tel:600000001".to_string()));
        // An email is its own key.
        assert_eq!(keys_of("Ada@Example.com"), vec!["mail:ada@example.com"]);
        // A short service number and an empty handle are never looked up.
        assert!(keys_of("112").is_empty());
        assert!(keys_of("   ").is_empty());
        // The ids of the apps are not phones.
        assert!(keys_of("telegram:chat_123456789").is_empty());
        assert!(keys_of("10003079553200.1:0@lid").is_empty());
        // The JID of a group carries a `mail:` key (its domain has a dot) but
        // never a phone: the group is resolved by its own title.
        assert!(!keys_of("1234567890-1234567890@g.us")
            .iter()
            .any(|k| k.starts_with("tel:")));
        // The device suffix of a JID is not part of the phone.
        assert!(keys_of("34600000001:12@s.whatsapp.net").contains(&"tel:34600000001".to_string()));
    }

    # [test]
    fn the_contacts_are_read_from_the_schema_of_the_provider() {
        let dir = std::env::temp_dir().join(format!("md-contacts-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("contacts2.db");
        let conn = sample_db(&path);
        let contacts = read_contacts(&conn, 100).expect("the contacts are read");
        assert_eq!(contacts.len(), 2, "the deleted contact must not be read");
        let ada = contacts
            .iter()
            .find(|c| c.name == "Ada Lovelace")
            .expect("Ada");
        assert_eq!(ada.given, "Ada");
        assert_eq!(ada.family, "Lovelace");
        assert_eq!(ada.nickname, "The Countess");
        assert_eq!(ada.phones, vec!["+34 600 000 001", "600000002"]);
        assert_eq!(ada.emails, vec!["ada@example.com"]);
        assert_eq!(ada.accounts, vec!["com.google:owner@gmail.com"]);
        assert!(ada.starred);
        let grace = contacts
            .iter()
            .find(|c| c.name == "Grace Hopper")
            .expect("Grace");
        assert_eq!(grace.accounts, vec!["com.whatsapp:WhatsApp"]);
        assert!(!grace.starred);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_database_that_is_not_the_provider_is_an_error() {
        let conn = rusqlite::Connection::open_in_memory().expect("in memory");
        conn.execute_batch("CREATE TABLE something (id INTEGER);")
            .expect("the table");
        let r = read_contacts(&conn, 10);
        assert!(
            r.is_err(),
            "a database without raw_contacts/data is not the provider"
        );
    }

    # [test]
    fn the_name_of_a_contact_is_the_display_one() {
        let c = Contact {
            name: "  ".to_string(),
            given: "Alan".to_string(),
            family: "Turing".to_string(),
            ..Contact::default()
        };
        assert_eq!(c.display(), "Alan Turing");
        let c = Contact {
            nickname: "The Prof".to_string(),
            ..Contact::default()
        };
        assert_eq!(c.display(), "The Prof");
    }

    // / A contact of the test bank.
    fn contact_of(name: &str, phones: &[&str], accounts: &[&str]) -> Contact {
        Contact {
            id: name.to_string(),
            name: name.to_string(),
            phones: phones.iter().map(|s| s.to_string()).collect(),
            accounts: accounts.iter().map(|s| s.to_string()).collect(),
            ..Contact::default()
        }
    }

    # [test]
    fn the_extension_is_not_part_of_the_number() {
        assert_eq!(
            without_extension("+34 600 000 000 ext. 12"),
            "+34 600 000 000"
        );
        assert_eq!(without_extension("+34 600 000 000"), "+34 600 000 000");
        assert_eq!(
            without_extension("+34 600 000 000 anexo 3"),
            "+34 600 000 000"
        );
        // The keys of a number with an extension include the number alone.
        let keys = phone_keys("+34 600 000 000 ext. 12");
        assert!(keys.contains(&"tel:34600000000".to_string()));
        assert!(keys.contains(&"tel:600000000".to_string()));
        assert!(
            keys.contains(&"tel:3460000000012".to_string()),
            "the digits of the raw value stay a key of their own"
        );
    }

    # [test]
    fn the_international_prefix_is_not_part_of_the_number() {
        let keys = phone_keys("0034600000000");
        assert!(keys.contains(&"tel:34600000000".to_string()));
        assert!(keys.contains(&"tel:600000000".to_string()));
        assert!(keys.contains(&"tel:0034600000000".to_string()));
        // The number of the chat is the one without the prefix.
        assert!(
            phone_keys("34600000000").iter().any(|k| keys.contains(k)),
            "the chat and the agenda share a key"
        );
    }

    # [test]
    fn the_letters_of_a_number_do_not_hide_it() {
        let keys = phone_keys("600 000 000 (Ana)");
        assert!(keys.contains(&"tel:600000000".to_string()));
        assert!(
            !keys.iter().any(|k| k.contains("Ana")),
            "the letters are not part of a key"
        );
        // The same number without the letters has the same keys.
        assert_eq!(keys, phone_keys("600000000"));
    }

    # [test]
    fn the_key_of_reserve_is_the_shorter_tail() {
        // The main key of the chat does not match the number of the agenda.
        let keys = phone_keys("34601234567");
        assert!(!keys.contains(&"tel:01234567".to_string()));
        assert_eq!(
            fallback_keys("34601234567"),
            vec!["tel:01234567".to_string()]
        );
        // A number with less than 8 digits has no key of reserve.
        assert!(fallback_keys("600000").is_empty());
    }

    # [test]
    fn a_key_of_two_different_people_is_not_used() {
        let dos = vec![
            (
                "Ana Ruiz".to_string(),
                vec!["com.google:uno@gmail.com".to_string()],
            ),
            (
                "Bruno Diaz".to_string(),
                vec!["com.whatsapp:WhatsApp".to_string()],
            ),
        ];
        assert_eq!(
            choose_claimant(&dos, &[], true),
            None,
            "the key is ambiguous and nothing is invented"
        );
        assert_eq!(
            choose_claimant(&dos, &["com.whatsapp"], true),
            None,
            "the account of the app does not invent a name either"
        );
        assert_eq!(
            choose_claimant(&dos, &[], false),
            Some(0),
            "without the strict mode the first claimant wins"
        );
    }

    # [test]
    fn the_contact_of_the_account_of_the_app_wins() {
        // The same number in two contacts of the same person: the name is
        // truncated in one of the accounts.
        let dos = vec![
            (
                "Marina Trans".to_string(),
                vec!["com.google:uno@gmail.com".to_string()],
            ),
            (
                "Marina Asociacion Trans".to_string(),
                vec!["com.whatsapp:WhatsApp".to_string()],
            ),
        ];
        assert_eq!(
            choose_claimant(&dos, &["com.whatsapp"], true),
            Some(1),
            "the contact of the account of the app wins"
        );
        assert_eq!(
            choose_claimant(&dos, &[], true),
            Some(1),
            "without the account of the app the most complete name wins"
        );
        assert!(same_person("Marina Trans", "Marina Asociacion Trans"));
        assert!(same_person("juanjomel2@gmail.com", "juanjomel2@gmail com"));
        assert!(!same_person("Ana Ruiz", "Bruno Diaz"));
    }

    # [test]
    fn the_same_person_in_two_accounts_is_one_contact() {
        let dos = vec![
            (
                "Albanil Fontanero".to_string(),
                vec!["com.google:uno@gmail.com".to_string()],
            ),
            (
                "  albanil fontanero ".to_string(),
                vec!["com.whatsapp:WhatsApp".to_string()],
            ),
        ];
        assert_eq!(
            choose_claimant(&dos, &[], true),
            Some(0),
            "the same name in two accounts is the same person"
        );
    }

    # [test]
    fn the_index_collects_every_claimant_of_a_key() {
        let contacts = vec![
            contact_of("Ana", &["34600111222"], &["com.google:uno@gmail.com"]),
            contact_of("Ana B", &["600111222"], &["com.whatsapp:WhatsApp"]),
        ];
        let (by_key, by_fallback) = index_of_contacts(&contacts);
        assert_eq!(
            by_key.get("tel:600111222").map(|v| v.len()),
            Some(2),
            "the tail of the two numbers is the same key"
        );
        assert_eq!(by_key.get("tel:34600111222").map(|v| v.len()), Some(1));
        assert_eq!(
            by_fallback.get("tel:00111222").map(|v| v.len()),
            Some(2),
            "the key of reserve is ambiguous too"
        );
    }

    # [test]
    fn the_accounts_of_the_apps_are_known() {
        assert_eq!(accounts_of_service("whatsapp"), &["com.whatsapp"]);
        assert!(accounts_of_service("telegram").contains(&"org.telegram.messenger"));
        assert!(accounts_of_service("signal").contains(&"org.thoughtcrime.securesms"));
        assert!(accounts_of_service("otro").is_empty());
    }

    # [test]
    fn a_handle_is_recognized_as_an_identifier() {
        assert!(looks_like_identifier("34600000001@s.whatsapp.net", "x"));
        assert!(looks_like_identifier("34600000001", "x"));
        assert!(looks_like_identifier("+34 600 000 001", "x"));
        assert!(looks_like_identifier("javi;;;javipalanca", "x"));
        assert!(looks_like_identifier("+34∙∙∙∙∙∙∙22", "x"));
        assert!(looks_like_identifier("", "x"));
        assert!(!looks_like_identifier("Ada Lovelace", "x"));
        assert!(!looks_like_identifier("killbits podcast", "x"));
    }
}
