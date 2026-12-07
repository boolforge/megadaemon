// ! The decision: what to do with the binary that was downloaded.
//!
// ! THE THREE VERDICTS
//! -------------------
//!   * [Decision::Install] — the checksum matched AND the test passed: the
// !     new binary can go to the installation directory.
//!   * [Decision::Rollback] — the checksum matched but the test failed (or
// !     could not be run): the binary in service is NOT touched and the
// !     previous one stays.
//!   * [Decision::Abort] — the checksum did not match: NOTHING is
// !     installed, not even a file.
//!
//! The rule of the repo: **inconclusive => nothing is touched**.  A test
// ! that could not be run is a failed test, so it rolls back.

// / How the checksum of the download went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verification {
    // / The download matches the published checksum.
    Ok {
        // / The SHA-256 of the download.
        sha256: String,
    },
    // / The download does NOT match the published checksum.
    Mismatch {
        // / The published SHA-256.
        expected: String,
        // / The SHA-256 of the download.
        actual: String,
    },
}

// / How the test of the downloaded binary went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Smoke {
    /// The downloaded binary answered `/health` with the expected hash.
    Ok {
        // / The SHA-256 that the binary published.
        sha256: String,
    },
    // / The test failed: the reason is for the human.
    Failed {
        // / Why the test failed.
        reason: String,
    },
    // / The test could not be run at all.
    NotRun {
        // / Why the test could not be run.
        reason: String,
    },
}

// / What the rescue has to do with the binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    // / The new binary can be installed.
    Install,
    // / The new binary is faulty: the binary in service is left alone.
    Rollback,
    // / The download is not trustworthy: nothing is installed.
    Abort,
}

impl Decision {
    // / The name of the verdict (for the journal and for the JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            Decision::Install => "install",
            Decision::Rollback => "rollback",
            Decision::Abort => "abort",
        }
    }
}

// / You decide what to do with the downloaded binary.
pub fn decide(verification: &Verification, smoke: &Smoke) -> Decision {
    match verification {
        Verification::Mismatch { .. } => Decision::Abort,
        Verification::Ok { .. } => match smoke {
            Smoke::Ok { .. } => Decision::Install,
            Smoke::Failed { .. } | Smoke::NotRun { .. } => Decision::Rollback,
        },
    }
}

// / The reason for the decision, in one sentence.
pub fn explain(verification: &Verification, smoke: &Smoke) -> String {
    match decide(verification, smoke) {
        Decision::Abort => match verification {
            Verification::Mismatch { expected, actual } => format!(
                "the sha256 of the download ({}) is not the published one ({expected}): nothing is installed",
                &actual.chars().take(16).collect::<String>()
            ),
            _ => "the download cannot be verified: nothing is installed".to_string(),
        },
        Decision::Rollback => match smoke {
            Smoke::Failed { reason } => {
                format!("the downloaded binary did not pass the test ({reason}): the binary in service is left alone")
            }
            Smoke::NotRun { reason } => {
                format!("the downloaded binary could not be tested ({reason}): the binary in service is left alone")
            }
            Smoke::Ok { .. } => "the test failed for an unknown reason".to_string(),
        },
        Decision::Install => match smoke {
            Smoke::Ok { sha256 } => format!(
                "the downloaded binary passed the test (sha256 {})",
                &sha256.chars().take(16).collect::<String>()
            ),
            _ => "the downloaded binary is verified".to_string(),
        },
    }
}
