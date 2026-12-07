// ! The PLAN: the commands that a step of a recipe means.
//!
// ! The plan is the PURE CORE of the driver: given a hierarchy and a step it
// ! returns the commands to run, and it never touches the phone.  That is
// ! what makes the driver testable without a phone: the tests give it a
// ! synthetic hierarchy and check the commands it would run.
//!
//! THE VOCABULARY IS CLOSED: a `Command` knows how to render itself as a
// ! shell command and it only renders the seven commands below.  There is no
//! way to smuggle a `curl` or a `rm` through the driver: the tests check
// ! the list of the programs that the templates may use.

use crate::account::AccountRef;
use crate::error::Error;
use crate::hier::Node;
use crate::recipe::{Recipe, Step};
use crate::safety;
use crate::selector::Selector;

// / The programs that the commands of the driver may run.
///
// / The rule of the driver is that it does not talk to any service: it only
// / drives the screen of the phone and takes the evidence.
pub const ALLOWED_PROGRAMS: &[&str] = &[
    "uiautomator",
    "cmd uiautomator",
    "input",
    "screencap",
    "monkey",
    "mkdir",
    "cat",
    // The fallback of the hierarchy: the script of the daemon that reads the
    // view hierarchy of the ActivityManager.  It is a FILE OF THE REPO
    // (`rust-core/src/login.rs` writes it), not a program of the phone:
    // the only thing it runs is `dumpsys`.
    "sh",
];

// / Where the dump of the hierarchy is written on the phone.
pub const DUMP_PATH: &str = "/data/local/tmp/megadaemon/login-ui.xml";

// / What a step means for the phone.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    // / Read the hierarchy of the screen.
    Dump,
    // / Read the hierarchy of the screen with the ActivityManager.
    ///
    /// MEASURED (2026-12-04, lane login): on this phone `uiautomator
    /// dump` does NOT work (the ART runtime dies silently in the shell
    /// that `su` opens), so the driver falls back to the view hierarchy
    /// of `dumpsys activity top`.  That source has the ids and the
    // / bounds of the views, but NOT their text.
    DumpViews {
        // /The package of the app whose task is read.
        package: String,
    },
    // /Open the app.
    Launch {
        // /The package of the app.
        package: String,
    },
    // / Tap a point on the screen.
    Tap {
        // / The horizontal position.
        x: i32,
        // / The vertical position.
        y: i32,
    },
    // /Write a text in the focused field.
    Write {
        // / The text to write.
        value: String,
    },
    // /Send a key event.
    Key {
        // /The key code.
        code: String,
    },
    // /Take a screenshot.
    Screenshot {
        // /Where the file is written.
        path: String,
    },
    // / Wait until a node matches the selector.
    Wait {
        // / The node to wait for.
        selector: Selector,
        // / How long to wait, in milliseconds.
        timeout_ms: u64,
        // / A wait that may end without the node (and go on).
        optional: bool,
    },
    // / Harvest the session of the apps.
    Harvest {
        // / The account the session belongs to (the harvest keeps the
        /// accounts apart).
        account: Option<AccountRef>,
    },
}

impl Command {
    // /The shell template of the command and the values ​​to interpolate.
    ///
    // / The values ​​are NOT quoted here: the caller quotes them with the
    // / escaping of the daemon, so that there is only ONE escaping in the
    /// repository.  `None` means that the command does not run on the
    // / shell: the driver does it itself.
    pub fn template(&self) -> Option<(&'static str, Vec<String>)> {
        match self {
            Command::Dump => Some((
                "mkdir -p /data/local/tmp/megadaemon && uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1 || cmd uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1; cat /data/local/tmp/megadaemon/login-ui.xml",
                vec![],
            )),
            Command::Launch { package } => Some((
                "monkey -p {} -c android.intent.category.LAUNCHER 1",
                vec![package.clone()],
            )),
            Command::DumpViews { package } => Some((
                "sh /data/adb/megadaemon/state/login-view.sh {}",
                vec![package.clone()],
            )),
            Command::Tap { x, y } => Some(("input tap {} {}", vec![x.to_string(), y.to_string()])),
            Command::Write { value } => Some(("input text {}", vec![value.clone()])),
            Command::Key { code } => Some(("input keyevent {}", vec![code.clone()])),
            Command::Screenshot { path } => Some(("screencap -p {}", vec![path.clone()])),
            Command::Harvest { .. } | Command::Wait { .. } => None,
        }
    }

    // / A short description of the command, for the log.
    pub fn description(&self) -> String {
        match self {
            Command::Dump => "read the hierarchy".to_string(),
            Command::DumpViews { package } => {
                format!("read the hierarchy of {} (the ActivityManager)", package)
            }
            Command::Launch { package } => format!("open {}", package),
            Command::Tap { x, y } => format!("tap {} {}", x, y),
            Command::Write { value } => format!("write {:?}", safety::mask(value)),
            Command::Key { code } => format!("key {}", code),
            Command::Screenshot { path } => format!("screenshot {}", path),
            Command::Wait {
                selector,
                timeout_ms,
                optional,
            } => format!(
                "wait up to {} ms for {}{}",
                timeout_ms,
                selector.description(),
                if *optional { " (optional)" } else { "" }
            ),
            Command::Harvest { account } => match account {
                Some(a) => format!("harvest the session of {}", a.label),
                None => "harvest the session".to_string(),
            },
        }
    }
}

// / What the driver needs to know besides the hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct Context {
    // / The package of the app of the recipe.
    pub package: String,
    /// The key of the app (`gemini`, `chatgpt`, ...).
    pub service: String,
    // / The identity of the account of the owner (never guessed).
    pub account: Option<AccountRef>,
    // / Where the screenshots are written.
    pub evidence_dir: String,
}

impl Context {
    // / A context with the package of the recipe and no account.
    pub fn new(package: &str) -> Self {
        Context {
            package: package.to_string(),
            service: String::new(),
            account: None,
            evidence_dir: "/data/local/tmp/megadaemon/login-evidence".to_string(),
        }
    }

    // / The context with the identity of the account of the owner.
    pub fn with_account(
        package: &str,
        service: &str,
        account: Option<AccountRef>,
    ) -> Self {
        Context {
            package: package.to_string(),
            service: service.to_string(),
            account,
            evidence_dir: "/data/local/tmp/megadaemon/login-evidence".to_string(),
        }
    }
}

// / The commands of a step, given the hierarchy of the screen.
///
// / This function is PURE: it reads the hierarchy and it returns the commands.
// / It never writes and it never asks anything to the phone.
pub fn plan_step(step: &Step, hierarchy: &Node, ctx: &Context) -> Result<Vec<Command>, Error> {
    match step {
        Step::Launch => Ok(vec![Command::Launch {
            package: ctx.package.clone(),
        }]),
        Step::Screenshot { name, .. } => Ok(vec![Command::Screenshot {
            path: format!(
                "{}/{}.png",
                ctx.evidence_dir.trim_end_matches('/'),
                name
            ),
        }]),
        Step::Tap { selector, .. } => {
            let node = resolve_node(selector, hierarchy, ctx)?;
            Ok(vec![tap(&node)])
        }
        Step::TapIfThere { selector, .. } => {
            let node = resolve_node_optional(selector, hierarchy, ctx)?;
            Ok(match node {
                Some(n) => vec![tap(&n)],
                None => vec![],
            })
        }
        Step::Write {
            selector, value, ..
        } => {
            let node = resolve_node(selector, hierarchy, ctx)?;
            safety::can_write(&node, value)?;
            Ok(vec![Command::Write {
                value: value.clone(),
            }])
        }
        Step::Key { code, .. } => Ok(vec![Command::Key {
            code: code.clone(),
        }]),
        Step::Wait {
            selector,
            timeout_ms,
            ..
        } => {
            let resolved = resolve_selector(selector, ctx)?;
            Ok(vec![Command::Wait {
                selector: resolved,
                timeout_ms: *timeout_ms,
                optional: false,
            }])
        }
        Step::WaitIfThere {
            selector,
            timeout_ms,
            ..
        } => {
            let resolved = resolve_selector(selector, ctx)?;
            Ok(vec![Command::Wait {
                selector: resolved,
                timeout_ms: *timeout_ms,
                optional: true,
            }])
        }
        Step::Sleep { .. } => Ok(vec![]),
        Step::Harvest { .. } => Ok(vec![Command::Harvest {
            account: ctx.account.clone(),
        }]),
    }
}


// / The commands that a step WOULD run, without a phone: the dry run.
///
// / The coordinates are not known yet (they come from the hierarchy of the
// / screen), so the tap is shown with a placeholder.  This is what
/// `login_app` with `dry_run` returns: the plan of the recipe, with
// / nothing touched on the phone.
pub fn preview_step(step: &Step, ctx: &Context) -> Vec<String> {
    match step {
        Step::Launch => preview(&Command::Launch {
            package: ctx.package.clone(),
        }),
        Step::Screenshot { name, .. } => preview(&Command::Screenshot {
            path: format!(
                "{}/{}.png",
                ctx.evidence_dir.trim_end_matches('/'),
                name
            ),
        }),
        Step::Tap { selector, .. } | Step::TapIfThere { selector, .. } => {
            let mut out = vec!["input tap <x> <y>".to_string()];
            out.push(format!("  the center of {}", selector.description()));
            if selector.uses_account() {
                out.push(match ctx.account.as_ref() {
                    Some(a) => format!("  the account of the owner: {} ({})", a.label, a.id),
                    None => "  the account of the owner: NOT CONFIGURED".to_string(),
                });
            }
            out
        }
        Step::Write {
            selector, value, ..
        } => vec![format!(
            "input text {}   # in {}",
            safety::mask(value),
            selector.description()
        )],
        Step::Key { code, .. } => preview(&Command::Key {
            code: code.clone(),
        }),
        Step::Wait {
            selector,
            timeout_ms,
            ..
        }
        | Step::WaitIfThere {
            selector,
            timeout_ms,
            ..
        } => vec![format!(
            "wait up to {} ms for {}",
            timeout_ms,
            selector.description()
        )],
        Step::Sleep { ms, .. } => vec![format!("sleep {} ms", ms)],
        Step::Harvest { .. } => vec!["harvest_sessions".to_string()],
    }
}

// / The shell command of a command, with its values.
fn preview(command: &Command) -> Vec<String> {
    match command.template() {
        Some((template, values)) => {
            let mut out = template.to_string();
            for value in values {
                out = out.replacen("{}", &value, 1);
            }
            vec![out]
        }
        None => vec![command.description()],
    }
}

// / The commands of the WHOLE recipe, given ONE hierarchy.
///
// / It is the plan of the recipe in a single screen: it is what the tests
/// use and what the dry run of `login_app` shows.
pub fn plan_recipe(
    recipe: &Recipe,
    hierarchy: &Node,
    ctx: &Context,
) -> Result<Vec<Command>, Error> {
    let mut out = Vec::new();
    for step in &recipe.steps {
        out.extend(plan_step(step, hierarchy, ctx)?);
    }
    Ok(out)
}

// / The command that taps the center of the node.
fn tap(node: &Node) -> Command {
    let (x, y) = node.bounds.center();
    Command::Tap { x, y }
}

// / Resolves the selector with the account of the owner.
pub fn resolve_selector(selector: &Selector, ctx: &Context) -> Result<Selector, Error> {
    if !selector.uses_account() {
        return Ok(selector.clone());
    }
    let Some(account) = ctx.account.as_ref() else {
        return Err(Error::NoAccount);
    };
    Ok(selector.resolve(&account.id))
}

// / Finds the node of a step, applying the rules of the account.
fn resolve_node(selector: &Selector, hierarchy: &Node, ctx: &Context) -> Result<Node, Error> {
    let text_available = hierarchy.has_text();
    if selector.uses_account() && !text_available {
        // MEASURED (2026-12-04, lane login): the hierarchy of the
        // ActivityManager does not print the text of the views, but the row
        // of the account cannot be CHECKED.  The driver does not tap a row
        // that it cannot verify: it stops and says what the owner has to
        // tap.  (It is NOT a "wrong account": nobody was seen.)
        let label = ctx
            .account
            .as_ref()
            .map(|a| a.label.clone())
            .unwrap_or_default();
        return Err(Error::AccountNotVerifiable {
            detail: format!(
                "the hierarchy of the phone does not give the text of the views: the owner has to tap the row of {} himself",
                label
            ),
        });
    }
    let node = match resolve_node_optional(selector, hierarchy, ctx)? {
        Some(node) => node,
        None => {
            if selector.uses_account() {
                // The account of the owner is not on the screen: the driver
                // does NOT tap the other one.
                return Err(Error::WrongAccount {
                    expected: ctx
                        .account
                        .as_ref()
                        .map(|a| a.label.clone())
                        .unwrap_or_default(),
                    found: cuentas_de_la_pantalla(hierarchy),
                });
            }
            return Err(Error::NotFound {
                description: selector.description(),
            });
        }
    };
    if selector.uses_account() {
        verify_account(&node, ctx, hierarchy.has_text())?;
    }
    Ok(node)
}

// / The accounts that the screen shows, masked (for the report of an error).
fn cuentas_de_la_pantalla(hierarchy: &Node) -> String {
    let cuentas: Vec<String> = hierarchy
        .all()
        .into_iter()
        .filter(|n| n.text.contains('@'))
        .map(|n| safety::mask_account(n.text.trim()))
        .collect();
    if cuentas.is_empty() {
        return "no account on the screen".to_string();
    }
    cuentas.join(", ")
}

/// Finds the node of a step, or `None` when it is not there.
fn resolve_node_optional(
    selector: &Selector,
    hierarchy: &Node,
    ctx: &Context,
) -> Result<Option<Node>, Error> {
    let resolved = resolve_selector(selector, ctx)?;
    let found = hierarchy.find_all_with(&resolved, hierarchy.has_text());
    if found.is_empty() {
        return Ok(None);
    }
    if selector.uses_account() {
        // The account row: two DIFFERENT rows would be a guess.
        let first = found[0].text.clone();
        let different = found.iter().filter(|n| n.text != first).count();
        if different > 0 {
            return Err(Error::Ambiguous {
                description: selector.description(),
                found: found.len(),
            });
        }
    }
    let index = resolved.index.min(found.len() - 1);
    Ok(Some(found[index].clone()))
}

// / The account of the screen has to be the account of the owner.
///
// / The rule is strict: the text of the node (or its label) has to BE the
// / configured email.  If the screen shows another account, the automation
// / stops: it never taps an account that the owner did not ask for.
fn verify_account(node: &Node, ctx: &Context, text_available: bool) -> Result<(), Error> {
    let Some(account) = ctx.account.as_ref() else {
        return Err(Error::NoAccount);
    };
    if !text_available {
        // MEASURED (2026-12-04, lane login): the hierarchy of the
        // ActivityManager does not print the text of the views, but the row
        // of the account cannot be CHECKED.  The driver does not tap a row
        // that it cannot verify: it stops and says what the owner has to
        // tap.
        return Err(Error::AccountNotVerifiable {
            detail: format!(
                "the hierarchy of the phone does not give the text of the views: the owner has to tap the row of {} himself",
                account.label
            ),
        });
    }
    let expected = account.id.trim().to_ascii_lowercase();
    let candidates = [
        node.text.clone(),
        node.content_desc.clone(),
        node.combined_text(),
    ];
    let matches = candidates
        .iter()
        .any(|c| c.trim().to_ascii_lowercase() == expected);
    if matches {
        return Ok(());
    }
    Err(Error::WrongAccount {
        expected: account.label.clone(),
        found: safety::mask_account(candidates[0].trim()),
    })
}
