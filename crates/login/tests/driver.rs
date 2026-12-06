// ! The driver with the fakes: no phone, no sleep, no network.

use megadaemon_login::account::AccountRef;
use megadaemon_login::driver::{Clock, Driver, Executor, RunState};
use megadaemon_login::error::Error;
use megadaemon_login::plan::{Command, Context};
use megadaemon_login::recipe::{Recipe, Step};
use megadaemon_login::selector::Selector;

const APP: &str = include_str!("fixtures/app_screen.xml");
const PICKER: &str = include_str!("fixtures/account_picker.xml");
const PASSWORD: &str = include_str!("fixtures/password_prompt.xml");
const TWO_FACTOR: &str = include_str!("fixtures/two_factor_prompt.xml");

// / A clock that advances without sleeping.
struct FakeClock {
    now: u64,
}

impl FakeClock {
    fn new() -> Self {
        FakeClock { now: 0 }
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now
    }

    fn sleep(&mut self, ms: u64) {
        self.now += ms;
    }
}

// / A phone that answers with the screens of the test.
struct FakePhone {
    screens: Vec<String>,
    index: usize,
    commands: Vec<Command>,
    log: Vec<String>,
    // / What the phone responds when the dump of uiautomator writes nothing
    // / and the driver asks for the views of the ActivityManager.
    views: String,
    // / The dump of uiautomator writes nothing (MEASURED 2026-12-04).
    dump_empty: bool,
}

impl FakePhone {
    fn new(screens: &[&str]) -> Self {
        FakePhone {
            screens: screens.iter().map(|s| s.to_string()).collect(),
            index: 0,
            commands: Vec::new(),
            log: Vec::new(),
            views: String::new(),
            dump_empty: false,
        }
    }

    // / A phone whose dump of uiautomator is EMPTY (it is what this phone
    // / does: MEASURED 2026-12-04) and whose views of the ActivityManager
    // / are the given ones.
    fn with_views(views: &str) -> Self {
        FakePhone {
            views: views.to_string(),
            dump_empty: true,
            ..FakePhone::new(&[])
        }
    }
}

impl Executor for FakePhone {
    fn execute(&mut self, command: &Command) -> Result<String, Error> {
        self.commands.push(command.clone());
        match command {
            Command::Dump => {
                if self.dump_empty {
                    // MEASURED (2026-12-04): on this phone the dump of
                    // uiautomator writes NOTHING.
                    return Ok(String::new());
                }
                // The screens of the flow, one by one; the last one repeats.
                let screen = self
                    .screens
                    .get(self.index)
                    .cloned()
                    .unwrap_or_else(|| self.screens.last().cloned().unwrap_or_default());
                if self.index + 1 < self.screens.len() {
                    self.index += 1;
                }
                Ok(screen)
            }
            Command::DumpViews { .. } => Ok(self.views.clone()),
            Command::Harvest { .. } => {
                Ok("{\"sessions\":[{\"service\":\"gemini\"}]}".to_string())
            }
            _ => Ok(String::new()),
        }
    }

    fn log(&mut self, event: &str, detail: &str) {
        self.log.push(format!("{}: {}", event, detail));
    }
}

// / The context of the tests: the account of the owner.
fn ctx() -> Context {
    Context::with_account(
        "com.google.android.apps.bard",
        "gemini",
        Some(AccountRef::from_email("gemini", "owner@example.com")),
    )
}

// / The context of the tests WITHOUT an account.
fn ctx_sin_cuenta() -> Context {
    Context::new("com.google.android.apps.bard")
}

fn recipe() -> Recipe {
    Recipe {
        app: "gemini".to_string(),
        label: "Google Gemini".to_string(),
        package: "com.google.android.apps.bard".to_string(),
        package_verified: true,
        verified: false,
        note: "NOT VERIFIED: the texts were not measured".to_string(),
        steps: vec![
            Step::Launch,
            Step::Screenshot {
                name: "01-start".to_string(),
                note: "the screen before the login".to_string(),
            },
            Step::Tap {
                selector: Selector::by_text(&["Sign in with Google"]),
                note: "the Google button".to_string(),
            },
            Step::Wait {
                selector: Selector::by_text(&["Choose an account"]),
                timeout_ms: 45_000,
                note: "the picker".to_string(),
            },
            Step::Tap {
                selector: Selector::by_text(&["${cuenta}"]),
                note: "the account of the owner".to_string(),
            },
            Step::Harvest {
                note: "the cookies".to_string(),
            },
        ],
    }
}

# [test]
fn the_driver_walks_the_recipe() {
    let phone = FakePhone::new(&[APP, APP, APP, APP, PICKER]);
    let mut driver = Driver::new(
        phone,
        FakeClock::new(),
        ctx(),
    );
    let report = driver.run(&recipe());
    assert_eq!(report.state, RunState::Ok, "the run went well");
    assert_eq!(report.steps, 6);
    assert!(report.harvest.is_some(), "the session was harvested");

    let commands = &driver.executor().commands;
    // The driver reads the hierarchy BEFORE every step: that is how it
    // checks that there is no secret on the screen.
    assert_eq!(commands[0], Command::Dump);
    assert_eq!(
        commands[1],
        Command::Launch {
            package: "com.google.android.apps.bard".to_string()
        }
    );
    assert_eq!(commands[2], Command::Dump);
    assert_eq!(
        commands[3],
        Command::Screenshot {
            path: "/data/local/tmp/megadaemon/login-evidence/01-start.png".to_string()
        }
    );
    assert_eq!(commands[5], Command::Tap { x: 540, y: 960 });
    // The tap of the account is the row of owner@example.com.
    assert!(commands.contains(&Command::Tap { x: 540, y: 460 }));
    // The harvest carries the account: the sessions of two accounts of the
    // same service never ends up in the same place.
    assert!(commands.contains(&Command::Harvest {
        account: Some(AccountRef::from_email("gemini", "owner@example.com")),
    }));
}

# [test]
fn the_driver_stops_when_a_password_is_on_the_screen() {
    let phone = FakePhone::new(&[PASSWORD]);
    let mut driver = Driver::new(
        phone,
        FakeClock::new(),
        ctx(),
    );
    let report = driver.run(&recipe());
    assert_eq!(report.state, RunState::Stopped, "the automation stopped");
    let error = report.error.expect("there is an error");
    assert_eq!(error.code(), "stopped_for_secret");
    // The password was never written.
    assert!(
        !driver
            .executor()
            .commands
            .iter()
            .any(|c| matches!(c, Command::Write { .. })),
        "nothing was typed"
    );
}

# [test]
fn the_driver_stops_when_a_two_factor_code_is_on_the_screen() {
    let phone = FakePhone::new(&[TWO_FACTOR]);
    let mut driver = Driver::new(
        phone,
        FakeClock::new(),
        ctx(),
    );
    let report = driver.run(&recipe());
    assert_eq!(report.state, RunState::Stopped, "the automation stopped");
    assert_eq!(
        report.error.expect("there is an error").code(),
        "stopped_for_secret"
    );
}

# [test]
fn the_driver_does_not_guess_the_account() {
    let phone = FakePhone::new(&[APP, APP, APP, APP, PICKER]);
    let mut driver = Driver::new(
        phone,
        FakeClock::new(),
        ctx_sin_cuenta(),
    );
    let report = driver.run(&recipe());
    assert_eq!(report.state, RunState::Error);
    assert_eq!(
        report.error.expect("there is an error").code(),
        "no_account_configured"
    );
}

# [test]
fn the_log_has_no_secret() {
    let phone = FakePhone::new(&[APP, APP, APP, APP, PICKER]);
    let mut driver = Driver::new(
        phone,
        FakeClock::new(),
        ctx(),
    );
    driver.run(&recipe());
    for line in &driver.executor().log {
        assert!(
            !line.contains("owner@example.com"),
            "the log does not show the account in clear: {}",
            line
        );
    }
}

# [test]
fn the_wait_ends_when_the_time_is_over() {
    let phone = FakePhone::new(&[APP]);
    let mut driver = Driver::new(
        phone,
        FakeClock::new(),
        ctx(),
    );
    let mut recipe = recipe();
    recipe.steps = vec![Step::Wait {
        selector: Selector::by_text(&["Choose an account"]),
        timeout_ms: 5_000,
        note: "the picker".to_string(),
    }];
    let report = driver.run(&recipe);
    assert_eq!(report.state, RunState::Error);
    assert_eq!(report.error.expect("there is an error").code(), "timeout");
}

// / The hierarchy of the ActivityManager of the phone (MEASURED).
const VIEWS: &str = include_str!("fixtures/dumpsys_chatgpt.xml");

# [test]
fn the_driver_falls_back_to_the_views_when_the_dump_writes_nothing() {
    // MEASURED (2026-12-04, lane login): on this phone the dump of
    // uiautomator writes NOTHING, so the driver asks for the views of the
    // ActivityManager.
    let phone = FakePhone::with_views(VIEWS);
    let mut driver = Driver::new(phone, FakeClock::new(), ctx());
    let mut recipe = recipe();
    // The step that picks the account: with the second source the row of
    // the account cannot be CHECKED (it has no text), so the driver stops
    // and says what the owner has to tap.
    recipe.steps = vec![Step::Tap {
        selector: Selector::by_text(&["${cuenta}"]),
        note: "the account of the owner".to_string(),
    }];
    let report = driver.run(&recipe);
    assert_eq!(report.state, RunState::Error);
    assert_eq!(
        report.error.expect("there is an error").code(),
        "account_not_verifiable"
    );
    let commands = &driver.executor().commands;
    assert!(
        commands.contains(&Command::DumpViews {
            package: "com.google.android.apps.bard".to_string()
        }),
        "the driver asked for the views: {:?}",
        commands
    );
    // The row of the account was NEVER tapped.
    assert!(
        !commands.iter().any(|c| matches!(c, Command::Tap { .. })),
        "nothing was tapped: the account could not be verified"
    );
}

# [test]
fn a_text_selector_does_not_resolve_with_the_second_source() {
    // The views of the ActivityManager do not have the text of the views:
    // the step that taps the Google button cannot be resolved with them.
    let phone = FakePhone::with_views(VIEWS);
    let mut driver = Driver::new(phone, FakeClock::new(), ctx());
    let report = driver.run(&recipe());
    assert_eq!(report.state, RunState::Error);
    assert_eq!(
        report.error.expect("there is an error").code(),
        "node_not_found"
    );
}

# [test]
fn the_driver_never_types_with_the_second_source_either() {
    let phone = FakePhone::with_views(VIEWS);
    let mut driver = Driver::new(phone, FakeClock::new(), ctx());
    driver.run(&recipe());
    assert!(
        !driver
            .executor()
            .commands
            .iter()
            .any(|c| matches!(c, Command::Write { .. })),
        "nothing was typed"
    );
}
