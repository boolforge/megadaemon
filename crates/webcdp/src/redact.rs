// ! The rules that keep a secret out of a log and out of an error.
//!
// ! WHY
//! ---
// ! MEASURED (2026-12-04): the daemon writes a lot of logs and the cockpit
// ! shows a lot of things.  A browser holds the cookies of EVERY account of
// ! the owner, so the risk of printing one by accident is real.
//!
// ! THE RULES
//! ---------
// ! * A cookie comes back with its name, its size and its FINGERPRINT
//!   (`sha16`), never with its value.
// ! * A header whose value is a secret is shown as
//!   `[redacted sha16:....]`.
// ! * A text that contains a secret that the client KNOWS is scrubbed before
// !   it reaches an error or a log.

use sha2::{Digest, Sha256};

// / The headers whose value is a secret.
pub const SECRET_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "apikey",
    "x-auth-token",
    "x-access-token",
    "x-csrf-token",
    "x-xsrf-token",
    "x-ds-pow-response",
    "x-conduit-token",
    "openai-sentinel-chat-requirements-token",
    "openai-sentinel-proof-token",
    "anthropic-api-key",
    "x-amz-security-token",
];

/// `true` when the value of the header is a secret.
pub fn is_secret_header(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    SECRET_HEADERS.iter().any(|s| *s == n)
}

// / The fingerprint of a secret: the first 16 hexadecimal characters of its
// / SHA-256.
///
// / It is NOT a protection: it only tells one secret from another one, so a
// / log can say "the cookie changed" without saying what it is.
pub fn fingerprint(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    let digest = hasher.finalize();
    digest[..8].iter().map(|b| format!("{:02x}", b)).collect()
}

// / The text that is shown instead of a secret.
pub fn redacted(value: &str) -> String {
    format!("[redacted sha16:{}]", fingerprint(value))
}

// / The headers with the secrets already hidden.
pub fn describe_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            if is_secret_header(name) {
                (name.clone(), redacted(value))
            } else {
                (name.clone(), value.clone())
            }
        })
        .collect()
}

// / Hides the secrets that are known inside a text.
pub fn scrub(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        // A secret of 4 characters or less is not a secret: it would hide
        // half of the text.
        if secret.len() < 6 {
            continue;
        }
        if out.contains(secret.as_str()) {
            out = out.replace(secret.as_str(), "[redacted]");
        }
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn the_fingerprint_is_stable_and_short() {
        let a = fingerprint("cookie-value");
        assert_eq!(a.len(), 16);
        assert_eq!(a, fingerprint("cookie-value"));
        assert_ne!(a, fingerprint("other-value"));
    }

    # [test]
    fn the_secret_headers_are_hidden() {
        let headers = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Cookie".to_string(), "session=abcdef".to_string()),
            ("Authorization".to_string(), "Bearer secret".to_string()),
        ];
        let described = describe_headers(&headers);
        assert_eq!(described[0].1, "application/json");
        assert!(described[1].1.starts_with("[redacted sha16:"));
        assert!(described[2].1.starts_with("[redacted sha16:"));
        assert!(!described[1].1.contains("abcdef"));
    }

    # [test]
    fn the_scrub_hides_what_it_knows() {
        let secrets = vec!["s3cr3t-value".to_string()];
        let text = "the token s3cr3t-value was refused";
        let out = scrub(text, &secrets);
        assert!(!out.contains("s3cr3t-value"));
        assert!(out.contains("[redacted]"));
    }
}
