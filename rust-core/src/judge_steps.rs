// ! MegaDaemon v13.4 — Judge of steps: separates what is CONFIRMED from what is
//! merely DECLARED.
//!
// ! WHAT IT SOLVES
//!
// ! When an agent (or a delegation) marks a step as "done", that "done" is
// ! not the same as "verified". This module introduces a three state
// ! **judgment** for every finished step:
//!
//!   * `Confirmed` — the step names a check and the check passes;
//!   * `Declared` — the step has no check, its check is a reviewer, the
// !     checks are disabled, or its command is **rejected** by the policy;
//!   * `Mismatch` — the step is finished and its check fails.
//!
// ! And it decides **what is done** with the check of a step that has just
// ! finished: run it with a time limit, run it without a limit, do not run it
// ! because it is rejected, or do not run it because the checks are disabled.
//!
// ! WHY IT MATTERS IN MEGADAEMON
//!
//! The delegation engine (`delegate.rs`) needs to tell "delegated and
// ! verified" apart from "delegated and claimed". Without that distinction, a
// ! plan that declares itself complete inflates the measured quality of an
//! account (the EWMA of `delegate.rs` would rise with steps that were never
// ! verified) and the engine loses the ability to re-judge a step that was
//! left in mismatch.
//!
// ! HOW IT IS USED
//!
// ! The module does not depend on any concrete plan type: it defines the
//! trait `Step`, which can be fed from the delegation plan, the task plan
// ! or the skills. Everything is pure and testable without a network.
//!
//! ORIGIN
//!
//! Transplanted from `mateusz-szczyrzyca/team-agents`
//! (`crates/agent-core/src/plan/judge.rs`, MIT) and adapted: instead of
//! binding itself to the `Plan`/`Step`/`ItemId` types of that repo, the
//! module defines its own `Step`/`Check`/`StepState`. The logic of
// ! selecting the steps to judge and the logic of rejecting commands are
// ! the ones of the upstream.

use std::collections::HashMap;

// / State of a step inside a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepState {
    // / The step is not finished yet.
    Pending,
    // / The step is finished (not verified yet).
    Done,
}

// / The check the plan demands before accepting a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    // / A reviewer (human or agent) decides: there is no command to run.
    Reviewer,
    // / It is enough that something exists (a path, a glob, ...).
    Exists(String),
    // / A command that has to be run and whose result you decide.
    Command(String),
}

// / The judgment about a finished step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Judgment {
    // / The step names a check and the check passed.
    Confirmed,
    // / The step was not really verified: no check, a reviewer, the checks
    // /disabled or the command rejected.
    Declared,
    // / The step is finished and its check fails.
    Mismatch,
}

impl Judgment {
    /// The state as a short string (`confirmed`, `declared`, `mismatch`).
    # [must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Declared => "declared",
            Self::Mismatch => "mismatch",
        }
    }
}

// / What is done with the check of a step that you have just finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckExecution {
    // / The step is judged without a command: it has no check, its check is a
    /// reviewer, or it is an existence.
    Inline,
    // / The command is a rejected gate: the step is left declared and no
    /// command runs.
    Rejected,
    /// The checks are disabled (`seconds = 0`): the step is left declared
    // / and no command runs.
    Disabled,
    // / The command runs in the worktree with the time limit.
    Run(String),
}

// / Minimal view of a step, so the module is not tied to a plan type.
pub trait Step {
    // / Stable identifier of the step inside its plan.
    fn id(&self) -> &str;
    // / Current state of the step.
    fn state(&self) -> StepState;
    // / Fingerprint of the content of the step: if it changes, the step is
    // / judged again.
    fn fingerprint(&self) -> String;
    // / Check the plan demands for that step, if any.
    fn check(&self) -> Option<&Check>;
}

/// Whether `command` is **rejected** by one of the gate prefixes.
///
// / The comparison is by **whole words**, not by substring: the prefix
/// `git push` rejects `git push --force` but not `git pushx`.
# [must_use]
pub fn command_rejected(command: &str, rejected: &[String]) -> bool {
    rejected.iter().any(|prefix| {
        let mut words = command.split_whitespace();
        let mut pref = prefix.split_whitespace().peekable();
        pref.peek().is_some() && pref.all(|word| words.next() == Some(word))
    })
}

/// The steps of `current` that have to be judged.
///
// / A step is judged if it is finished **and** also:
///
// /* it was not in the previous plan, or
// /* it was but it was not finished, or
// /* it has no previous judgment, or
///   * its previous judgment was `Mismatch` (it is judged again), or
// /* its content changed with respect to the previous plan.
///
// / A step that is **not** finished is never judged.
# [must_use]
pub fn steps_to_judge<'a, P: Step>(
    current: &'a [P],
    previous: Option<&[P]>,
    previous_judgement: impl Fn(&str) -> Option<Judgment>,
) -> Vec<&'a P> {
    let previous_steps: HashMap<&str, &P> = match previous {
        Some(steps) => steps.iter().map(|s| (s.id(), s)).collect(),
        None => HashMap::new(),
    };
    let mut to_judge: Vec<&P> = Vec::new();
    for step in current {
        if step.state() != StepState::Done {
            continue;
        }
        let Some(previous_step) = previous_steps.get(step.id()).copied() else {
            to_judge.push(step);
            continue;
        };
        if previous_step.state() != StepState::Done {
            to_judge.push(step);
            continue;
        }
        match previous_judgement(step.id()) {
            None => to_judge.push(step),
            Some(Judgment::Mismatch) => to_judge.push(step),
            Some(_) => {
                if previous_step.fingerprint() != step.fingerprint() {
                    to_judge.push(step);
                }
            }
        }
    }
    to_judge
}

// / What is done with the check of a step that you have just finished.
# [must_use]
pub fn check_execution(check: Option<&Check>, seconds: u64, rejected: &[String]) -> CheckExecution {
    match check {
        None | Some(Check::Reviewer | Check::Exists(_)) => CheckExecution::Inline,
        Some(Check::Command(command)) => {
            if command_rejected(command, rejected) {
                CheckExecution::Rejected
            } else if seconds == 0 {
                CheckExecution::Disabled
            } else {
                CheckExecution::Run(command.clone())
            }
        }
    }
}

/// The steps of `current` that have to be judged at the end of a turn, in
// / the order of the plan, with what is done with the check of each one.
# [must_use]
pub fn steps_to_run<P: Step>(
    current: &[P],
    previous: Option<&[P]>,
    previous_judgement: impl Fn(&str) -> Option<Judgment>,
    seconds: u64,
    rejected: &[String],
) -> Vec<(String, CheckExecution)> {
    steps_to_judge(current, previous, previous_judgement)
        .into_iter()
        .map(|step| {
            (
                step.id().to_string(),
                check_execution(step.check(), seconds, rejected),
            )
        })
        .collect()
}

# [cfg(test)]
mod tests {
    use super::*;

    // /Test step.
    #[derive(Clone, Debug)]
    struct TestStep {
        id: String,
        state: StepState,
        fingerprint: String,
        check: Option<Check>,
    }

    impl TestStep {
        fn new(id: &str, state: StepState, fingerprint: &str) -> Self {
            Self {
                id: id.to_string(),
                state,
                fingerprint: fingerprint.to_string(),
                check: None,
            }
        }

        fn with_check(mut self, check: Check) -> Self {
            self.check = Some(check);
            self
        }
    }

    impl Step for TestStep {
        fn id(&self) -> &str {
            &self.id
        }
        fn state(&self) -> StepState {
            self.state
        }
        fn fingerprint(&self) -> String {
            self.fingerprint.clone()
        }
        fn check(&self) -> Option<&Check> {
            self.check.as_ref()
        }
    }

    # [test]
    fn a_pending_step_is_not_judged() {
        let current = vec![TestStep::new("a", StepState::Pending, "text")];
        let to_judge = steps_to_judge(&current, None, |_| None);
        assert!(to_judge.is_empty());
    }

    # [test]
    fn a_new_step_is_judged() {
        let current = vec![TestStep::new("a", StepState::Done, "text")];
        let to_judge = steps_to_judge(&current, None, |_| None);
        assert_eq!(to_judge.len(), 1);
        assert_eq!(to_judge[0].id(), "a");
    }

    # [test]
    fn the_same_step_already_judged_is_not_judged_again() {
        let previous = vec![TestStep::new("a", StepState::Done, "text")];
        let current = vec![TestStep::new("a", StepState::Done, "text")];
        let to_judge = steps_to_judge(&current, Some(&previous), |_| Some(Judgment::Confirmed));
        assert!(to_judge.is_empty());
    }

    # [test]
    fn a_step_whose_text_changed_is_judged() {
        let previous = vec![TestStep::new("a", StepState::Done, "old text")];
        let current = vec![TestStep::new("a", StepState::Done, "new text")];
        let to_judge = steps_to_judge(&current, Some(&previous), |_| Some(Judgment::Confirmed));
        assert_eq!(to_judge.len(), 1);
    }

    # [test]
    fn a_mismatch_is_judged_again() {
        let previous = vec![TestStep::new("a", StepState::Done, "text")];
        let current = vec![TestStep::new("a", StepState::Done, "text")];
        let to_judge = steps_to_judge(&current, Some(&previous), |_| Some(Judgment::Mismatch));
        assert_eq!(to_judge.len(), 1);
    }

    # [test]
    fn without_a_previous_judgement_the_step_is_judged() {
        let previous = vec![TestStep::new("a", StepState::Done, "text")];
        let current = vec![TestStep::new("a", StepState::Done, "text")];
        let to_judge = steps_to_judge(&current, Some(&previous), |_| None);
        assert_eq!(to_judge.len(), 1);
    }

    # [test]
    fn a_step_that_did_not_finish_before_is_judged() {
        let previous = vec![TestStep::new("a", StepState::Pending, "text")];
        let current = vec![TestStep::new("a", StepState::Done, "text")];
        let to_judge = steps_to_judge(&current, Some(&previous), |_| Some(Judgment::Confirmed));
        assert_eq!(to_judge.len(), 1);
    }

    # [test]
    fn the_rejected_prefix_is_by_whole_words() {
        let rejected = vec!["git push".to_string()];
        assert!(command_rejected("git push --force", &rejected));
        assert!(command_rejected("  git   push  ", &rejected));
        assert!(!command_rejected("git pushx", &rejected));
        assert!(!command_rejected("git status", &rejected));
    }

    # [test]
    fn without_prefixes_there_are_no_rejections() {
        assert!(!command_rejected("git push", &[]));
    }

    # [test]
    fn a_check_without_a_command_is_judged_inline() {
        assert_eq!(check_execution(None, 60, &[]), CheckExecution::Inline);
        assert_eq!(
            check_execution(Some(&Check::Reviewer), 60, &[]),
            CheckExecution::Inline
        );
        assert_eq!(
            check_execution(Some(&Check::Exists("out.txt".into())), 60, &[]),
            CheckExecution::Inline
        );
    }

    # [test]
    fn a_rejected_command_does_not_run() {
        let rejected = vec!["rm -rf".to_string()];
        let execution =
            check_execution(Some(&Check::Command("rm -rf /tmp/x".into())), 60, &rejected);
        assert_eq!(execution, CheckExecution::Rejected);
    }

    # [test]
    fn with_a_zero_limit_the_command_does_not_run() {
        let execution = check_execution(Some(&Check::Command("cargo test".into())), 0, &[]);
        assert_eq!(execution, CheckExecution::Disabled);
    }

    # [test]
    fn a_normal_command_runs_with_its_text() {
        let execution = check_execution(Some(&Check::Command("cargo test".into())), 60, &[]);
        assert_eq!(execution, CheckExecution::Run("cargo test".into()));
    }

    # [test]
    fn the_steps_to_run_follow_the_order_of_the_plan() {
        let current = vec![
            TestStep::new("a", StepState::Done, "t1")
                .with_check(Check::Command("cargo test".into())),
            TestStep::new("b", StepState::Pending, "t2"),
            TestStep::new("c", StepState::Done, "t3").with_check(Check::Reviewer),
        ];
        let output = steps_to_run(&current, None, |_| None, 60, &[]);
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].0, "a");
        assert_eq!(output[0].1, CheckExecution::Run("cargo test".into()));
        assert_eq!(output[1].0, "c");
        assert_eq!(output[1].1, CheckExecution::Inline);
    }

    # [test]
    fn the_judgement_has_a_short_name() {
        assert_eq!(Judgment::Confirmed.as_str(), "confirmed");
        assert_eq!(Judgment::Declared.as_str(), "declared");
        assert_eq!(Judgment::Mismatch.as_str(), "mismatch");
    }
}
