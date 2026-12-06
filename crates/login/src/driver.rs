// ! The DRIVER: it walks the steps of a recipe and it runs the commands.
//!
// ! The driver is the only part that knows about the phone and it knows it
//! through the `Executor`: a trait with two methods.  That is the THIN
//! EXECUTOR: the daemon implements it with `root_exec` and the tests
// ! implement it with a fake that records what it was asked to do.
//!
//! The clock is a trait too (`Clock`): the tests advance it without
// ! sleeping, so a wait of thirty seconds is free in a test.

use std::time::{Duration, Instant};

use crate::account::Account;
use crate::error::Error;
use crate::hier;
use crate::plan::{plan_step, resolve_selector, Command, Context};
use crate::recipe::{Recipe, Step};
use crate::safety;
use crate::selector::Selector;

// / How long the driver waits between two dumps of the hierarchy.
pub const POLL_INTERVAL_MS: u64 = 800;

// / What the driver needs from the phone.
pub trait Executor {
    // / Runs a command and returns what the phone printed.
    fn execute(&mut self, command: &Command) -> Result<String, Error>;

    // / Writes a line in the log.  The detail NEVER has a secret: the driver
    // /masks it before it gets here.
    fn log(&mut self, event: &str, detail: &str);
}

// / The clock of the driver.
pub trait Clock {
    // / The milliseconds since the driver started.
    fn now_ms(&self) -> u64;

    /// Waits.
    fn sleep(&mut self, ms: u64);
}

// / The clock of the world.
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    // / A new clock.
    pub fn new() -> Self {
        SystemClock {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        SystemClock::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn sleep(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

// / How the run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    // / Every step ran.
    Ok,
    // / The automation stopped on purpose (a secret on the screen).
    Stopped,
    // /Something failed.
    Error,
}

impl RunState {
    // / The name of the state.
    pub fn name(&self) -> &'static str {
        match self {
            RunState::Ok => "ok",
            RunState::Stopped => "stopped",
            RunState::Error => "error",
        }
    }
}

// / A line of the log of the run.
#[derive(Clone, Debug, PartialEq)]
pub struct RunLine {
    // / The number of the step (1 is the first one).
    pub step: usize,
    // / What happened.
    pub event: String,
    // / The detail, already masked.
    pub detail: String,
}

// / What the run did.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    // / The app of the recipe.
    pub app: String,
    // / How it ended.
    pub state: RunState,
    // / The steps that ran.
    pub steps: usize,
    // / The log of the run.
    pub lines: Vec<RunLine>,
    // / The error, when there was one.
    pub error: Option<Error>,
    // / What the harvest returned.
    pub harvest: Option<String>,
}

// / The driver of the recipes.
pub struct Driver<E: Executor, C: Clock> {
    executor: E,
    clock: C,
    ctx: Context,
    lines: Vec<RunLine>,
}

impl<E: Executor, C: Clock> Driver<E, C> {
    // / A driver with its executor, its clock and its context.
    pub fn new(executor: E, clock: C, ctx: Context) -> Self {
        Driver {
            executor,
            clock,
            ctx,
            lines: Vec::new(),
        }
    }

    // / The context of the driver.
    pub fn context(&self) -> &Context {
        &self.ctx
    }

    // / The executor of the driver.
    pub fn executor(&self) -> &E {
        &self.executor
    }

    // / Runs a recipe and returns what it did.
    pub fn run(&mut self, recipe: &Recipe) -> Report {
        let total = recipe.steps.len();
        let mut harvest: Option<String> = None;
        for (index, step) in recipe.steps.iter().enumerate() {
            self.log_line(index + 1, "step", &step.description());
            match self.run_step(step) {
                Ok(result) => {
                    if let Some(h) = result {
                        harvest = Some(h);
                    }
                }
                Err(e) => {
                    self.log_line(index + 1, "error", &e.to_string());
                    let state = if e.is_stop() {
                        RunState::Stopped
                    } else {
                        RunState::Error
                    };
                    return Report {
                        app: recipe.app.clone(),
                        state,
                        steps: index + 1,
                        lines: self.lines.clone(),
                        error: Some(e),
                        harvest,
                    };
                }
            }
        }
        Report {
            app: recipe.app.clone(),
            state: RunState::Ok,
            steps: total,
            lines: self.lines.clone(),
            error: None,
            harvest,
        }
    }

    // / Runs one step.
    fn run_step(&mut self, step: &Step) -> Result<Option<String>, Error> {
        match step {
            Step::Sleep { ms, .. } => {
                self.clock.sleep(*ms);
                Ok(None)
            }
            Step::Wait {
                selector,
                timeout_ms,
                ..
            } => {
                let resolved = resolve_selector(selector, &self.ctx)?;
                self.wait_for(&resolved, *timeout_ms, false)?;
                Ok(None)
            }
            Step::WaitIfThere {
                selector,
                timeout_ms,
                ..
            } => {
                let resolved = resolve_selector(selector, &self.ctx)?;
                self.wait_for(&resolved, *timeout_ms, true)?;
                Ok(None)
            }
            Step::Harvest { .. } => {
                let output = self.executor.execute(&Command::Harvest {
                    account: self.ctx.account.clone(),
                })?;
                Ok(Some(output))
            }
            _ => {
                let hierarchy = self.hierarchy()?;
                self.check_no_secrets(&hierarchy)?;
                let plan = plan_step(step, &hierarchy, &self.ctx)?;
                for command in plan {
                    self.log_line(0, "command", &command.description());
                    self.executor.execute(&command)?;
                }
                Ok(None)
            }
        }
    }

    // / Reads the hierarchy of the screen.
    ///
    /// The first source is the dump of `uiautomator`.  MEASURED
    // / (2026-12-04, lane login): on this phone that dump writes NOTHING
    /// (the ART runtime dies silently in the shell that `su` opens), so
    // / the driver falls back to the view hierarchy of the ActivityManager.
    // / That source has the class, the bounds and the resource id of the
    // / views, but NOT their text: the account of the owner cannot be
    // / verified with it and the driver stops (it never taps a row that it
    // / cannot check).
    fn hierarchy(&mut self) -> Result<hier::Node, Error> {
        let dump = self.executor.execute(&Command::Dump)?;
        if !dump.trim().is_empty() {
            return hier::parse(&dump);
        }
        let views = self.executor.execute(&Command::DumpViews {
            package: self.ctx.package.clone(),
        })?;
        hier::parse(&views)
    }

    // / The safety rule: a secret on the screen stops the automation.
    fn check_no_secrets(&self, hierarchy: &hier::Node) -> Result<(), Error> {
        let node = hierarchy
            .all()
            .into_iter()
            .find(|n| n.visible && n.enabled && safety::is_secret_field(n));
        let Some(node) = node else {
            return Ok(());
        };
        let reason = safety::stop_reason(node)
            .unwrap_or_else(|| "a secret field is on the screen".to_string());
        Err(Error::Stopped {
            reason,
            node: node.label(),
        })
    }

    // / Waits until a node matches the selector.
    fn wait_for(
        &mut self,
        selector: &Selector,
        timeout_ms: u64,
        optional: bool,
    ) -> Result<(), Error> {
        let deadline = self.clock.now_ms() + timeout_ms;
        loop {
            let hierarchy = self.hierarchy()?;
            self.check_no_secrets(&hierarchy)?;
            if hierarchy
                .find_with(selector, hierarchy.has_text())
                .is_some()
            {
                return Ok(());
            }
            if self.clock.now_ms() >= deadline {
                if optional {
                    return Ok(());
                }
                return Err(Error::Timeout {
                    description: selector.description(),
                    timeout_ms,
                });
            }
            self.clock.sleep(POLL_INTERVAL_MS);
        }
    }

    // / Writes a line of the log.
    fn log_line(&mut self, step: usize, event: &str, detail: &str) {
        let line = RunLine {
            step,
            event: event.to_string(),
            detail: safety::mask(detail),
        };
        self.executor.log(&line.event, &line.detail);
        self.lines.push(line);
    }
}

// / The context of a recipe and of an account.
///
/// The identity of the account carries the SERVICE (`gemini`,
/// `chatgpt`, ...): two accounts of the same service are two accounts, and
// / the harvest has to keep them apart.
pub fn context_for(recipe: &Recipe, account: Option<&Account>) -> Context {
    let identity = account.map(|a| a.reference(&recipe.app));
    Context::with_account(&recipe.package, &recipe.app, identity)
}
