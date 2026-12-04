//! MegaDaemon v13.4 — Review findings: what blocks an approval.
//!
//! WHAT IT SOLVES
//!
//! The self-improvement loop of the daemon (`agent_mejora.rs`) learns from
//! the reviews it receives, but a real finding is not a loose piece of text:
//! it has an **importance** and a **rule** it breaks. This module provides
//! that model:
//!
//!   * `Blocker` (BLOCKER): broken logic, compilation or a gate;
//!   * `Major` (MAJOR): an unexplained deviation from a specification;
//!   * `Minor` (MINOR): advice that never blocks an approval.
//!
//! And two rules the upstream learned the hard way:
//!
//!   1. **Only minor findings allow an approval.** An approval verdict with
//!      an open blocker or major finding is a contradiction, and the daemon
//!      must detect it instead of trusting the verdict.
//!   2. **An accepted explanation protects until the file changes.** If a
//!      reviewer accepted the explanation of a finding, that finding stops
//!      blocking while its file does not change; as soon as the file
//!      changes, the explanation stops being valid and the finding counts
//!      again.
//!
//! WHY IT MATTERS IN MEGADAEMON
//!
//! `agent_mejora.rs` decides which proposal is applied and which is
//! discarded. With this model it can **count on the truth**: it is not
//! enough that the model says "approved", the open findings have to be
//! checked, and it has to be known that an old approval stops being valid
//! when the code that justified it changes.
//!
//! ORIGIN
//!
//! Transplanted from `mateusz-szczyrzyca/team-agents`
//! (`crates/agent-core/src/review_findings.rs`, MIT). What is taken from
//! the upstream is the decision core (the importance scale, the approval rule
//! and the protection of the accepted explanation); the text protocol parser
//! of the report (`parse_report`) is not ported yet: it is a lexer for one
//! concrete format of its own repo, and here the daemon receives the
//! findings already structured.

/// The importance of a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Broken logic, compilation or a gate.
    Blocker,
    /// An unexplained deviation from a specification.
    Major,
    /// Advice that never blocks an approval.
    Minor,
}

impl Severity {
    /// The word used in the reports and in the state.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Blocker => "BLOCKER",
            Self::Major => "MAJOR",
            Self::Minor => "MINOR",
        }
    }

    /// Whether an open finding of this importance prevents an approval.
    #[must_use]
    pub const fn blocks(&self) -> bool {
        !matches!(self, Self::Minor)
    }

    /// Reads the keyword of a report (`BLOCKER`, `MAJOR`, `MINOR`).
    #[must_use]
    pub fn from_keyword(keyword: &str) -> Option<Self> {
        match keyword.trim() {
            "BLOCKER" => Some(Self::Blocker),
            "MAJOR" => Some(Self::Major),
            "MINOR" => Some(Self::Minor),
            _ => None,
        }
    }
}

/// A review finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Its importance.
    pub severity: Severity,
    /// The rule of the specification that is broken, kept apart from the
    /// importance.
    pub rule: String,
    /// File and line, or any other concrete location.
    pub location: String,
    /// What happens and how it is fixed.
    pub text: String,
    /// How it is checked that it is fixed.
    pub check: String,
    /// Whether a reviewer accepted the explanation of this finding.
    pub accepted: bool,
}

impl Finding {
    /// A finding with no accepted explanation.
    #[must_use]
    pub fn new(severity: Severity, rule: &str, location: &str, text: &str, check: &str) -> Self {
        Self {
            severity,
            rule: rule.to_string(),
            location: location.to_string(),
            text: text.to_string(),
            check: check.to_string(),
            accepted: false,
        }
    }

    /// A finding whose explanation a reviewer already accepted.
    #[must_use]
    pub fn with_accepted_explanation(mut self) -> Self {
        self.accepted = true;
        self
    }

    /// The importance this finding counts **now** with.
    ///
    /// An accepted explanation leaves the finding at `Minor` while its file
    /// does not change: as soon as the file changes, the explanation stops
    /// being valid and the finding goes back to its original importance.
    #[must_use]
    pub fn effective_severity(&self, location_changed: bool) -> Severity {
        if self.accepted && !location_changed {
            Severity::Minor
        } else {
            self.severity
        }
    }
}

/// The verdict of a review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The work is approved.
    Approve,
    /// Changes are requested.
    RequestChanges,
}

impl Verdict {
    /// The keyword of the verdict.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
        }
    }
}

/// The findings that prevent an approval, counting the protection of the
/// accepted explanations.
///
/// `changed_locations` are the files that changed since the last review:
/// there the accepted explanation stops being valid.
#[must_use]
pub fn blocking<'a>(findings: &'a [Finding], changed_locations: &[&str]) -> Vec<&'a Finding> {
    findings
        .iter()
        .filter(|f| {
            let changed = changed_locations.iter().any(|c| c == &f.location);
            f.effective_severity(changed).blocks()
        })
        .collect()
}

/// Whether the verdict is consistent with the findings.
///
/// Approving requires that there is no blocking finding; requesting changes
/// requires at least one. A verdict that does not meet that is a
/// contradiction and cannot be used.
#[must_use]
pub fn verdict_is_consistent(
    verdict: Verdict,
    findings: &[Finding],
    changed_locations: &[&str],
) -> bool {
    let has_blockers = !blocking(findings, changed_locations).is_empty();
    match verdict {
        Verdict::Approve => !has_blockers,
        Verdict::RequestChanges => has_blockers,
    }
}

/// A one line summary for the self-improvement journal.
#[must_use]
pub fn summary(findings: &[Finding]) -> String {
    let blockers = findings
        .iter()
        .filter(|f| f.severity == Severity::Blocker)
        .count();
    let majors = findings
        .iter()
        .filter(|f| f.severity == Severity::Major)
        .count();
    let minors = findings
        .iter()
        .filter(|f| f.severity == Severity::Minor)
        .count();
    format!("{blockers} BLOCKER, {majors} MAJOR, {minors} MINOR")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocker() -> Finding {
        Finding::new(
            Severity::Blocker,
            "R-1",
            "src/a.rs:10",
            "broken logic",
            "cargo test",
        )
    }

    fn major() -> Finding {
        Finding::new(Severity::Major, "R-2", "src/b.rs:3", "deviation", "review")
    }

    fn minor() -> Finding {
        Finding::new(Severity::Minor, "R-3", "src/c.rs:1", "advice", "none")
    }

    #[test]
    fn the_keywords_are_the_ones_of_the_protocol() {
        assert_eq!(Severity::Blocker.keyword(), "BLOCKER");
        assert_eq!(Severity::Major.keyword(), "MAJOR");
        assert_eq!(Severity::Minor.keyword(), "MINOR");
        assert_eq!(Severity::from_keyword("MAJOR"), Some(Severity::Major));
        assert_eq!(Severity::from_keyword("maj"), None);
    }

    #[test]
    fn only_the_minor_does_not_block() {
        assert!(Severity::Blocker.blocks());
        assert!(Severity::Major.blocks());
        assert!(!Severity::Minor.blocks());
    }

    #[test]
    fn approving_without_blockers_is_consistent() {
        let findings = vec![minor()];
        assert!(verdict_is_consistent(Verdict::Approve, &findings, &[]));
        assert!(!verdict_is_consistent(
            Verdict::RequestChanges,
            &findings,
            &[]
        ));
    }

    #[test]
    fn a_verdict_that_contradicts_the_findings_is_not_consistent() {
        let findings = vec![blocker()];
        assert!(!verdict_is_consistent(Verdict::Approve, &findings, &[]));
        assert!(verdict_is_consistent(
            Verdict::RequestChanges,
            &findings,
            &[]
        ));
    }

    #[test]
    fn a_major_also_prevents_approving() {
        let findings = vec![major()];
        assert!(!verdict_is_consistent(Verdict::Approve, &findings, &[]));
    }

    #[test]
    fn an_accepted_explanation_does_not_block_until_the_file_changes() {
        let finding = major().with_accepted_explanation();
        assert_eq!(finding.effective_severity(false), Severity::Minor);
        assert_eq!(finding.effective_severity(true), Severity::Major);
    }

    #[test]
    fn the_accepted_explanation_only_protects_its_own_file() {
        let finding = major().with_accepted_explanation();
        let findings = vec![finding];
        assert!(blocking(&findings, &[]).is_empty());
        assert_eq!(blocking(&findings, &["other.rs"]).len(), 0);
        assert_eq!(blocking(&findings, &["src/b.rs:3"]).len(), 1);
    }

    #[test]
    fn the_summary_counts_by_importance() {
        let findings = vec![blocker(), major(), minor(), minor()];
        assert_eq!(summary(&findings), "1 BLOCKER, 1 MAJOR, 2 MINOR");
    }

    #[test]
    fn without_findings_there_are_no_blockers() {
        assert!(blocking(&[], &[]).is_empty());
        assert!(verdict_is_consistent(Verdict::Approve, &[], &[]));
    }
}
