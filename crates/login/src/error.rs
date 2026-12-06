// ! The errors of the driver.
//!
// ! Every error carries a STABLE code: the callers (the MCP tools, the HTTP
// ! routes, the tests) match on the code, never on the message.

use std::fmt;

// /What stopped the driver.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    // / The hierarchy XML could not be parsed.
    Xml(String),
    // / The recipe data could not be read.
    Recipe(String),
    // / The node of a step was not in the hierarchy.
    NotFound {
        // / What was being looked for.
        description: String,
    },
    // / The node of a step was found more than once and the recipe did not
    // / say which one to take.
    Ambiguous {
        // / What was being looked for.
        description: String,
        // / How many mismatches.
        found: usize,
    },
    // / The automation stopped ON PURPOSE: a password or a 2FA code is on
    // / the screen and this driver never types one.
    Stopped {
        // / Why it stopped, in plain words.
        reason: String,
        // / The node that triggered it, already masked.
        node: String,
    },
    // / The account on the screen is NOT the account of the owner.
    WrongAccount {
        // / The configured account, masked.
        expected: String,
        // / The account on the screen, masked.
        found: String,
    },
    // / No account was configured: the driver NEVER guesses one.
    NoAccount,
    // / The account of the owner CANNOT be verified with the hierarchy that
    // / the phone gave (it has no text), so the driver did NOT tap the row:
    // / it stops and says what the owner has to tap.
    AccountNotVerifiable {
        // / What the owner has to do.
        detail: String,
    },
    // / The wait for a node ran out.
    Timeout {
        // / What was being waited for.
        description: String,
        // / How long it waited.
        timeout_ms: u64,
    },
    // / The executor failed (the phone did not answer).
    Execution(String),
}

impl Error {
    // / The stable code of the error.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Xml(_) => "xml_invalid",
            Error::Recipe(_) => "recipe_invalid",
            Error::NotFound { .. } => "node_not_found",
            Error::Ambiguous { .. } => "node_ambiguous",
            Error::Stopped { .. } => "stopped_for_secret",
            Error::WrongAccount { .. } => "wrong_account",
            Error::NoAccount => "no_account_configured",
            Error::AccountNotVerifiable { .. } => "account_not_verifiable",
            Error::Timeout { .. } => "timeout",
            Error::Execution(_) => "execution_failed",
        }
    }

    // / True when the automation stopped on purpose (a secret on the screen).
    pub fn is_stop(&self) -> bool {
        matches!(self, Error::Stopped { .. })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Xml(d) => write!(f, "the hierarchy XML is not readable: {}", d),
            Error::Recipe(d) => write!(f, "the recipe is not readable: {}", d),
            Error::NotFound { description } => {
                write!(f, "the node was not found: {}", description)
            }
            Error::Ambiguous {
                description,
                found,
            } => write!(f, "the node is ambiguous ({} matches): {}", found, description),
            Error::Stopped { reason, node } => {
                write!(f, "the automation stopped: {} ({})", reason, node)
            }
            Error::WrongAccount { expected, found } => write!(
                f,
                "the account on the screen is not the configured one: {} != {}",
                found, expected
            ),
            Error::NoAccount => write!(
                f,
                "there is no configured account: the driver never guesses one"
            ),
            Error::AccountNotVerifiable { detail } => write!(
                f,
                "the account could not be verified: {}",
                detail
            ),
            Error::Timeout {
                description,
                timeout_ms,
            } => write!(f, "the wait ran out after {} ms: {}", timeout_ms, description),
            Error::Execution(d) => write!(f, "the execution failed: {}", d),
        }
    }
}

impl std::error::Error for Error {}
