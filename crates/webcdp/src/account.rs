// ! The account of a session: WHO is signed in.
//!
// ! WHY
//! ---
// ! MEASURED (2026-12-04, the boss): "every synced account must be
// ! distinguished by its identifier (user, phone, id of the Google account,
// ! e-mail).  There can be several accounts of every service and without that
// ! the store is chaos.  The harvest keeps the accounts apart and nothing is
//! merged across accounts."
//!
// ! The web makes it worse: a browser holds the cookies of EVERY account at
// ! the same time, and the same service can be signed in with two accounts
// ! (two profiles, two devices, two sessions in the same browser).
//!
// ! WHAT AN ACCOUNT IS
//! -----------------
// ! * the SERVICE it belongs to,
// ! * the KIND of the identifier (so that two services never mix),
// ! * the ID: a FINGERPRINT of the session cookie of the service, never the
// !   cookie itself.  Two accounts of the same service have two different
// !   fingerprints and the secret never leaves the browser,
// ! * the LABEL that the owner sees: the email when the page shows it.

use crate::cdp::{CdpError, Session};
use crate::redact;

// / The account of a session.
#[derive(Clone, Debug, Default)]
pub struct AccountRef {
    // / The service of the account.
    pub service: String,
    /// The kind of the identifier (`google_session`, `session`, ...).
    pub kind: String,
    // / The id of the account (a fingerprint, never the secret).
    pub id: String,
    // / The label that the owner sees (the email when the page shows it).
    pub label: String,
}

impl AccountRef {
    // /The account as JSON.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "service": self.service,
            "kind": self.kind,
            "id": self.id,
            "label": self.label,
        })
    }

    // / A line that says who the account is (for the notes of the store).
    pub fn line(&self) -> String {
        format!(
            "account: {} ({} id={}, label={})",
            self.service, self.kind, self.id, self.label
        )
    }
}

// / The cookie that identifies the account of each service.
///
// / The flag says whether the NAME of the cookie is DOCUMENTED: it comes from
// / the code of the daemon or from the research of the native interface
/// (`/workspace/scratch/research/nativo`).  A name that is not documented
// / is a GUESS: nobody has run it against the real page.
///
/// * Gemini: `__Secure-1PSID` is named by the daemon itself
///   (`sync_web.rs`) and by the research (`gemini.md`).
/// * ChatGPT: `__Secure-next-auth.session-token` is named by the daemon
///   (`app_intel.rs`).
/// * Claude, DeepSeek and Grok: the research names them (`claude.md`,
///   `deepseek.md`, `grok.md`); the daemon harvests every cookie of those
// /WebViews but does not name them.
/// * Kimi: the research says that the token lives in the `localStorage`,
// / NOT in a cookie: the name of a cookie here is a guess.
// /* MiniMax and Manus: nothing documents them: the names are guesses.
pub const IDENTITY_COOKIES: &[(&str, &str, &str, bool)] = &[
    // (service, cookie, kind, documented)
    ("gemini", "__Secure-1PSID", "google_session", true),
    (
        "chatgpt",
        "__Secure-next-auth.session-token",
        "session",
        true,
    ),
    ("claude", "sessionKey", "session", true),
    ("deepseek", "sessionKey", "session", true),
    ("grok", "sso", "session", true),
    ("kimi", "kimi_access_token", "session", false),
    ("minimax", "sessionid", "session", false),
    ("manus", "manus_session", "session", false),
];

impl Session {
    // / The account of the page.
    ///
    // / The id of the account is the fingerprint of the cookie that
    // / identifies it, so two accounts of the same service NEVER share an id
    // / and nothing is merged across accounts.
    pub fn account(&self, service: &str) -> Result<AccountRef, CdpError> {
        let cookies = self.cookies()?;
        let mut result = AccountRef {
            service: service.to_string(),
            kind: "cookie_set".to_string(),
            id: String::new(),
            label: String::new(),
        };
        // The cookie of THIS service.  A service that is not in the
        // table falls back to the fingerprint of the whole set of cookies
        // (below): it is still an account and it is never a secret.
        let identity = IDENTITY_COOKIES.iter().find(|(svc, _, _, _)| *svc == service);
        if let Some((_, cookie, kind, _)) = identity {
            if let Some(found) = cookies.iter().find(|c| c.name == *cookie) {
                result.kind = kind.to_string();
                result.id = format!("{}:{}", kind, found.value_sha16);
            }
        }
        if result.id.is_empty() {
            // There is no identity cookie: the fingerprint of ALL the
            // cookies of the page identify the session well enough to keep
            // two accounts apart.
            let mut parts: Vec<String> = cookies
                .iter()
                .map(|c| format!("{}={}", c.name, c.value_sha16))
                .collect();
            parts.sort();
            result.kind = "cookie_set".to_string();
            result.id = format!("cookie_set:{}", redact::fingerprint(&parts.join(",")));
        }
        result.label = self.account_label().unwrap_or_default();
        Ok(result)
    }

    // / The label of the account: the email that the page shows.
    ///
    // / It is a best effort: the page may show the email of someone else
    // / (in a conversation).  When the page does not show any, the label is
    // / empty and the id is the only thing that tells the accounts apart.
    pub fn account_label(&self) -> Option<String> {
        let expression = "(function(){ var t = document.body ? (document.body.innerText || '') : ''; var m = t.match(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.[A-Za-z]{2,}/); return m ? m[0] : ''; })()";
        let value = self.evaluate(expression).ok()?;
        let email = value.as_str().unwrap_or("").trim().to_string();
        if email.is_empty() {
            None
        } else {
            Some(email)
        }
    }
}
