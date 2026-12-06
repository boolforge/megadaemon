// ! The SAFETY RULES of the driver.  They are code, not a habit.
//!
// ! THE THREE RULES
//! ---------------
// ! 1. A password or a 2FA code is NEVER typed.  When one is on the screen
//!    the automation STOPS and reports it (`Error::Stopped`).  It does not
// !    try to fill it, it does not ask the owner for it and it does not leave
// !    it in the log.
// ! 2. NOTHING IS SENT TO ANY SERVICE.  The driver only drives the screen of
//!    the phone: the commands it can build are a CLOSED list (`uiautomator
//!    dump`, `input tap`, `input text`, `input keyevent`, `screencap`,
//!    `monkey` and the harvest of the daemon).  There is no HTTP client in
// !    this crate and no command of the list opens a socket.
// ! 3. The account is the one that the owner CONFIGURED, never one that the
//!    driver picks: the recipe carries the placeholder `${cuenta}` and the
// !    driver refuses to tap a row whose text is a different account.

use crate::error::Error;
use crate::hier::Node;

// / The tokens that mark a field as a secret.
const SECRET_TOKENS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "pass",
    "secret",
    "pin",
    "otp",
    "totp",
    "mfa",
    "2fa",
    "verification",
    "verificacion",
    "authenticator",
    "one-time",
    "onetime",
];

// / The phrases that announce a 2FA code (in English and in Spanish).
const CODE_PHRASES: &[&str] = &[
    "verification code",
    "security code",
    "authentication code",
    "one-time code",
    "one time code",
    "2-step",
    "two-step",
    "two-factor",
    "codigo de verificacion",
    "codigo de seguridad",
    "codigo de autenticacion",
];

// / Is this node a field where a secret is typed?
///
/// The answer is YES for the `password` attribute of the system (the
// / accessibility attribute that marks a masked field) and for an editable
// / widget whose name says so.  The check is conservative on purpose: a false
// / positive only stops the automation (the owner sees it and decides), and
// / a false negative would type a password.
pub fn is_secret_field(node: &Node) -> bool {
    if node.password {
        return true;
    }
    if !is_editable(node) {
        return false;
    }
    let tokens = tokens(&format!(
        "{} {} {}",
        node.resource_id, node.content_desc, node.class
    ));
    if tokens.iter().any(|t| SECRET_TOKENS.contains(&t.as_str())) {
        return true;
    }
    // "code" only counts when the name is not about a country or a language.
    if tokens.iter().any(|t| t == "code")
        && !tokens
            .iter()
            .any(|t| t == "country" || t == "language" || t == "countrycode")
    {
        return true;
    }
    let phrases = format!(
        "{} {}",
        node.content_desc.to_ascii_lowercase(),
        node.text.to_ascii_lowercase()
    );
    CODE_PHRASES.iter().any(|f| phrases.contains(f))
}

// / Why the automation stops, in plain words.
pub fn stop_reason(node: &Node) -> Option<String> {
    if !is_secret_field(node) {
        return None;
    }
    let lowered = format!("{} {}", node.resource_id, node.content_desc).to_ascii_lowercase();
    if lowered.contains("otp")
        || lowered.contains("2fa")
        || lowered.contains("totp")
        || lowered.contains("verification")
        || lowered.contains("verificacion")
        || lowered.contains("code")
    {
        return Some("a 2FA code field is on the screen".to_string());
    }
    Some("a password field is on the screen".to_string())
}

// / Can this value be typed in this node?
///
// / The rule is the same one that stops the automation: a secret is never
// / typed, neither the one of the screen nor one that looks like a 2FA code.
pub fn can_write(node: &Node, value: &str) -> Result<(), Error> {
    if let Some(reason) = stop_reason(node) {
        return Err(Error::Stopped {
            reason,
            node: node.label(),
        });
    }
    if looks_like_code(value) {
        return Err(Error::Stopped {
            reason: "the value to type looks like a 2FA code".to_string(),
            node: node.label(),
        });
    }
    Ok(())
}

// / Does this value look like a 2FA code (only digits, six or more)?
pub fn looks_like_code(value: &str) -> bool {
    let digits = value.trim();
    if digits.len() < 6 {
        return false;
    }
    digits.chars().all(|c| c.is_ascii_digit())
}

// / Is this widget one where a text is typed?
fn is_editable(node: &Node) -> bool {
    let class = node.class.to_ascii_lowercase();
    class.contains("edittext")
        || class.contains("autocompletetextview")
        || class.contains("textinputedittext")
}

/// The words of a name: `com.app:id/verify_email` gives
/// `["com", "app", "id", "verify", "email"]`.
fn tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous: char = ' ';
    for c in text.chars() {
        if c.is_alphanumeric() {
            // The camel case also separates: `verifyEmail` is two words.
            if previous.is_uppercase() && c.is_lowercase() && !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.push(c.to_ascii_lowercase());
        } else if !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        previous = c;
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

// / Masks a text so that it can go into the log.
///
// / What is masked: the runs of six digits or more (a 2FA code) and the long
// / runs of letters and digits (a token, a cookie, a key).  What is NOT
// / masked: the words of a sentence, because the log has to be readable.
pub fn mask(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
                i += 1;
            }
            if i - start >= 6 {
                out.push_str("******");
            } else {
                out.push_str(&text[start..i]);
            }
            continue;
        }
        // The "=" is NOT part of the word: the name of a cookie stays
        // visible in the log and only its value is masked.
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            let start = i;
            // MEASURED (2026-12-04): this loop has to consume AT LEAST one
            // character: with a dot or a slash in the text it consumed none
            // and the mask never ended.
            while i < bytes.len() {
                let d = bytes[i] as char;
                if d.is_ascii_alphanumeric() || d == '_' || d == '-' {
                    i += 1;
                } else {
                    break;
                }
            }
            let piece = &text[start..i];
            if piece.len() >= 20 && piece.chars().any(|x| x.is_ascii_digit()) {
                out.push_str("***");
            } else {
                out.push_str(piece);
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

// / Masks an email: the first and the last character of the name and the
// / domain, so that the log says which account without saying the account.
pub fn mask_account(email: &str) -> String {
    let clean = email.trim();
    let Some((name, domain)) = clean.split_once('@') else {
        return mask(clean);
    };
    if name.is_empty() {
        return format!("***@{}", mask(domain));
    }
    let first: String = name.chars().next().unwrap_or('*').to_string();
    let last: String = name.chars().last().unwrap_or('*').to_string();
    format!("{}***{}@{}", first, last, mask(domain))
}
