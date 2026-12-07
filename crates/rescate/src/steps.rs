// ! The state of each step of the rescue.
//!
// ! The rescue is a sequence of steps and each one of them ends in one of
// ! these states.  The worst state of the whole run is the state of the
// ! rescue: that is what the exit code is built from.

// / A step of the rescue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    // / Read-only diagnosis of the phone.
    Diagnose,
    // / Download of the release.
    Download,
    // /Verification of the SHA-256.
    Verify,
    // / Test of the downloaded binary in a sandbox.
    Test,
    // / Installation of the new binary.
    Install,
    /// Restart of the daemon (only with `--restart`).
    Restart,
    // /Rollback to the previous binary.
    Rollback,
}

impl Step {
    // / The name of the step (for the journal and for the terminal).
    pub fn as_str(&self) -> &'static str {
        match self {
            Step::Diagnose => "diagnose",
            Step::Download => "download",
            Step::Verify => "verify",
            Step::Test => "test",
            Step::Install => "install",
            Step::Restart => "restart",
            Step::Rollback => "rollback",
        }
    }
}

// / How a step ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// It worked.
    Ok,
    // / It worked but something is not perfect (the daemon was down, the
    // / tunnel does not answer...).  The rescue can still continue.
    Warning,
    // /It failed.  The rescue stops.
    Failed,
    // / It could not be judged (inconclusive): nothing is touched.
    Inconclusive,
    // / It was not needed.
    Skipped,
}

impl StepStatus {
    // / The name of the state.
    pub fn as_str(&self) -> &'static str {
        match self {
            StepStatus::Ok => "ok",
            StepStatus::Warning => "warning",
            StepStatus::Failed => "failed",
            StepStatus::Inconclusive => "inconclusive",
            StepStatus::Skipped => "skipped",
        }
    }

    // / Whether the state is good enough to continue.
    pub fn is_ok(&self) -> bool {
        matches!(
            self,
            StepStatus::Ok | StepStatus::Warning | StepStatus::Skipped
        )
    }

    // / Whether the state means that something is wrong.
    pub fn is_failure(&self) -> bool {
        matches!(self, StepStatus::Failed | StepStatus::Inconclusive)
    }

    // / The severity of the state (the bigger, the worse).
    pub fn severity(&self) -> u8 {
        match self {
            StepStatus::Ok => 0,
            StepStatus::Skipped => 1,
            StepStatus::Warning => 2,
            StepStatus::Inconclusive => 3,
            StepStatus::Failed => 4,
        }
    }
}

// / What happened in one step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepEntry {
    // / The step.
    pub step: Step,
    // / How it ended.
    pub status: StepStatus,
    // / The detail, for the human.
    pub detail: String,
}

// / The log of the steps of one run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepLog {
    entries: Vec<StepEntry>,
}

impl StepLog {
    /// A log without steps.
    pub fn new() -> StepLog {
        StepLog::default()
    }

    // / Writes the result of a step.
    pub fn record(&mut self, step: Step, status: StepStatus, detail: impl Into<String>) {
        self.entries.push(StepEntry {
            step,
            status,
            detail: detail.into(),
        });
    }

    // / Every step of the run, in order.
    pub fn entries(&self) -> &[StepEntry] {
        &self.entries
    }

    // / The state of one step.
    pub fn status_of(&self, step: Step) -> Option<StepStatus> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.step == step)
            .map(|e| e.status)
    }

    // / The detail of one step.
    pub fn detail_of(&self, step: Step) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.step == step)
            .map(|e| e.detail.as_str())
    }

    // / The worst state of the run.
    pub fn worst(&self) -> StepStatus {
        self.entries
            .iter()
            .map(|e| e.status)
            .max_by_key(|s| s.severity())
            .unwrap_or(StepStatus::Ok)
    }

    // / Whether some step failed.
    pub fn has_failure(&self) -> bool {
        self.entries.iter().any(|e| e.status.is_failure())
    }
}
