//! The login of the native apps: the THIN EXECUTOR and the two tools.
//!
//! The core of the driver lives in the crate `megadaemon-login`: it is pure
//! (the plan of the commands, the recipes as data and the safety rules), so
//! it is testable without a phone.  This module is the only part that talks
//! to the phone: it renders the commands of the plan and runs them with
//! `root_exec`.
//!
//! THE RULES (they live in the crate, not here):
//!   * a password or a 2FA code is NEVER typed: the driver stops and says so;
//!   * nothing is sent to any service: the commands are a closed list;
//!   * the account is the one that is CONFIGURED, never a guessed one;
//!   * every step is logged without secrets (the driver masks them).
//!
//! THE ACCOUNT: every session that the harvest returns carries the identity
//! of the account it belongs to (the service, the id, the kind of the id and
//! the label that the owner sees), so two accounts of the same service never
//! end up in the same place.

use megadaemon_login::account::{Account, Accounts};
use megadaemon_login::driver::{context_for, Driver, Executor, RunState, SystemClock};
use megadaemon_login::error::Error;
use megadaemon_login::plan::{preview_step, Command};
use megadaemon_login::recipe::{builtin_recipes, Recipe};
use megadaemon_login::state::state_of_recipes;
use serde_json::{json, Value};

/// The script that reads the hierarchy of the views of ONE app.
///
/// MEASURED (2026-12-04, lane login): on the phone of the owner the dump of
/// `uiautomator` writes NOTHING: the ART runtime dies silently in the
/// shell that `su` opens (`app_process` starts `RuntimeInit` and exits
/// with 0, without running the class), so there is no XML to parse.  The
/// ActivityManager still prints the whole tree of the views: the class, the
/// flags, the bounds and the resource id of every view (but NOT its text).
///
/// The script only READS: it runs `dumpsys` and it prints.
const SCRIPT_VIEWS: &str = r#"#!/system/bin/sh
# md-login-views.sh: the hierarchy of the views of the task of ONE app.
# It is written by the daemon (rust-core/src/login.rs) and it only reads.
PKG="$1"
dumpsys activity top 2>/dev/null | awk -v pkg="$PKG" '
  /^TASK /{ keep = (index($0, pkg) > 0); in_views = 0 }
  keep && /View Hierarchy:/{ in_views = 1 }
  keep && in_views { print }
'
"#;

/// Where the script of the views is written.
fn ruta_script_vistas() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("login-view.sh")
}

/// Writes the script of the views (it is the fallback of the hierarchy).
///
/// The script is part of the code of the daemon: what it runs is only
/// `dumpsys`, and the driver never runs anything else.
fn escribe_script_vistas() -> Result<(), String> {
    let ruta = ruta_script_vistas();
    crate::util_fs::write_atomic(&ruta, SCRIPT_VIEWS.as_bytes(), 0o755)
}

/// The executor of the driver on the phone.
///
/// It is THIN on purpose: it renders the command that the pure core built
/// and it runs it.  It does not decide anything.
struct Telefono;

impl Executor for Telefono {
    fn execute(&mut self, command: &Command) -> Result<String, Error> {
        match command {
            // The harvest is NOT a shell command: it is the daemon reading
            // the sessions of the apps.
            Command::Harvest { account } => {
                let v = crate::sync_web::harvest_sessions_for(account.as_ref());
                Ok(serde_json::to_string(&v).unwrap_or_default())
            }
            Command::DumpViews { .. } => {
                // The fallback of the hierarchy: the script has to be there.
                escribe_script_vistas()
                    .map_err(|e| Error::Execution(format!("the script of the views: {}", e)))?;
                let Some((template, values)) = command.template() else {
                    return Err(Error::Execution(
                        "the command has no shell template".to_string(),
                    ));
                };
                let mut shell = template.to_string();
                for value in values {
                    shell = shell.replacen("{}", &crate::android::sh_quote(&value), 1);
                }
                let r = crate::android::root_exec(&shell, 90_000, 512 * 1024);
                Ok(r.stdout)
            }
            _ => {
                let Some((template, values)) = command.template() else {
                    return Err(Error::Execution(
                        "the command has no shell template".to_string(),
                    ));
                };
                // The escaping is the one of the daemon: there is only ONE
                // escaping in the repository.
                let mut shell = template.to_string();
                for value in values {
                    shell = shell.replacen("{}", &crate::android::sh_quote(&value), 1);
                }
                let timeout = if matches!(command, Command::Dump) {
                    60_000
                } else {
                    30_000
                };
                let r = crate::android::root_exec(&shell, timeout, 512 * 1024);
                if r.code != Some(0) && !matches!(command, Command::Dump) {
                    return Err(Error::Execution(r.combined()));
                }
                Ok(r.stdout)
            }
        }
    }

    fn log(&mut self, event: &str, detail: &str) {
        // The detail is already masked by the driver: the audit never has a
        // secret.
        crate::android::audit(&format!("login.{}", event), &json!({ "detail": detail }));
    }
}

/// The file of the state directory with the accounts of the owner.
///
/// The owner writes it once (it is a list of emails, not a secret) and every
/// call without an explicit account uses the first one.
fn ruta_cuenta() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("login-account")
}

/// THE ACCOUNTS that the owner configured (ONE email per line).
///
/// MEASURED (2026-12-04, the boss): the phone has SEVEN Google accounts and
/// every AI app has its own, so the file of the accounts is a LIST.  The
/// old format (ONE email, without a newline) is the list of ONE account:
/// nothing that existed before breaks.
fn cuentas_configuradas() -> (Accounts, Vec<String>) {
    let Ok(text) = std::fs::read_to_string(ruta_cuenta()) else {
        return (Accounts::default(), Vec::new());
    };
    Accounts::parse(&text)
}

/// The accounts that the owner configured, as JSON (masked).
fn cuentas_en_json(cuentas: &Accounts) -> Vec<Value> {
    cuentas
        .all()
        .iter()
        .map(|a| {
            json!({
                "id": a.email,
                "kind": "email",
                "label": a.masked(),
                "fingerprint": a.fingerprint(),
            })
        })
        .collect()
}

/// The apps whose package is installed on the phone.
fn apps_instaladas(recipes: &[Recipe]) -> Vec<String> {
    let r = crate::android::root_exec("pm list packages", 30_000, 256 * 1024);
    let salida = r.stdout;
    recipes
        .iter()
        .filter(|rc| !rc.package.is_empty() && salida.contains(rc.package.as_str()))
        .map(|rc| rc.app.clone())
        .collect()
}

/// The identity of the account, as it travels in the reports.
fn identidad(cuenta: Option<&Account>, servicio: &str) -> Value {
    match cuenta {
        Some(a) => {
            let reference = a.reference(servicio);
            json!({
                "service": reference.service,
                "id": reference.id,
                "kind": reference.kind.as_str(),
                "label": reference.label,
                "fingerprint": reference.fingerprint(),
            })
        }
        None => Value::Null,
    }
}

/// The recipes of the apps, as data, with the state of every one.
///
/// It is the answer of `login_recetas`: the caller sees the steps and
/// the selectors that the driver is going to use, and it sees what is
/// VERIFIED and what is not.
pub fn recetas() -> Value {
    let recipes = builtin_recipes().unwrap_or_default();
    let items: Vec<Value> = recipes
        .iter()
        .map(|rc| {
            json!({
                "app": rc.app,
                "label": rc.label,
                "package": rc.package,
                "package_verified": rc.package_verified,
                "verified": rc.verified,
                "note": rc.note,
                "steps": rc.steps.iter().map(|st| json!({
                    "type": st.kind(),
                    "description": st.description(),
                })).collect::<Vec<Value>>(),
            })
        })
        .collect();
    json!({ "ok": true, "apps": items })
}

/// The state of the login automation.
pub fn estado() -> Value {
    let recipes = builtin_recipes().unwrap_or_default();
    let (cuentas, rechazadas) = cuentas_configuradas();
    let instaladas = apps_instaladas(&recipes);
    // The state of every recipe, as JSON: the struct of the core does not
    // implement Serialize (the crate has NO dependencies) and it does not
    // have to.
    let apps: Vec<Value> = state_of_recipes(&recipes)
        .into_iter()
        .map(|a| {
            json!({
                "app": a.app,
                "label": a.label,
                "package": a.package,
                "package_verified": a.package_verified,
                "verified": a.verified,
                "steps": a.steps,
                "note": a.note,
            })
        })
        .collect();
    json!({
        "ok": true,
        "apps": apps,
        "installed": instaladas,
        "accounts": cuentas_en_json(&cuentas),
        "account": cuentas.default_account().map(|a| json!({
            "id": a.email,
            "kind": "email",
            "label": a.masked(),
            "fingerprint": a.fingerprint(),
        })),
        "accounts_rejected": rechazadas,
        "rules": [
            "a password or a 2FA code is NEVER typed: the automation stops and reports it",
            "nothing is sent to any service: the commands of the driver are a closed list",
            "the account is the one that is configured, never a guessed one",
            "every step is logged without secrets (the codes and the tokens are masked)",
            "the harvest keeps the accounts apart: every session carries its account",
            "the accounts are a LIST (one email per line in <state_dir>/login-account): the call names the account that is used and the driver never taps another one"
        ],
        "device": {
            "hierarchy": "MEASURED 2026-12-04: the dump of uiautomator does NOT work on this phone (the ART runtime dies silently in the shell that su opens): the driver falls back to the view hierarchy of the ActivityManager, which has the ids and the bounds of the views but NOT their text.",
            "lock": "MEASURED 2026-12-04: the screen of the phone is LOCKED with a password. The automation cannot open the apps until the owner unlocks it: the taps of the keyguard would go to the keypad of the password.",
            "package": "MEASURED 2026-12-04: the package of six of the seven apps answers to 'pm path' on the phone.",
            "sessions": "MEASURED 2026-12-04: the harvest of the daemon already reads the sessions of chatgpt and of kimi (and of deepseek): the vault of the sessions of the phone has them."
        },
        "note": "NOT VERIFIED: the texts and the selectors of the recipes have not been measured against the screen of the phone (the screen is locked). The packages ARE measured.",
    })
}

/// Logs in an app with the account of the owner and harvests the session.
///
/// With `dry_run` it returns the plan of the recipe and it touches NOTHING
/// on the phone.
pub fn login_app(app: &str, email: &str, package: &str, dry_run: bool) -> Value {
    let recipes = match builtin_recipes() {
        Ok(r) => r,
        Err(e) => {
            return json!({"ok": false, "error": e.code(), "detail": e.to_string()});
        }
    };
    let Some(base) = Recipe::for_app(&recipes, app) else {
        return json!({
            "ok": false,
            "error": "unknown_app",
            "detail": format!("there is no recipe for {}", app),
            "apps": megadaemon_login::state::apps(&recipes),
        });
    };
    let mut recipe = base.clone();
    // The package may come from the caller: the apps whose id is NOT
    // VERIFIED need it.
    if !package.trim().is_empty() {
        recipe.package = package.trim().to_string();
    }
    if recipe.package.is_empty() {
        return json!({
            "ok": false,
            "error": "package_not_verified",
            "app": recipe.app,
            "detail": "the package of the app is NOT VERIFIED: pass it in the call (package) or write it in the recipe",
        });
    }
    // THE ACCOUNT OF THE OWNER: the one of the call or the first one of
    // the list of the configured accounts.
    //
    // THE RULE (it does not change): the account that is used is one of
    // the CONFIGURED ones.  When the list is not empty, an account that is
    // not in it is REFUSED: the driver never taps a row that the owner did
    // not ask for.
    let (cuentas, _rechazadas) = cuentas_configuradas();
    let pedido = email.trim();
    let elegido = if !pedido.is_empty() {
        pedido.to_string()
    } else {
        cuentas
            .default_account()
            .map(|a| a.email.clone())
            .unwrap_or_default()
    };
    let mut efectiva = elegido.clone();
    if !cuentas.is_empty() {
        match cuentas.find(&elegido) {
            Some(a) => efectiva = a.email.clone(),
            None => {
                return json!({
                    "ok": false,
                    "error": "unknown_account",
                    "detail": format!(
                        "'{}' is not one of the accounts that the owner configured",
                        elegido
                    ),
                    "configured": cuentas_en_json(&cuentas),
                    "hint": "the accounts are the lines of <state_dir>/login-account (one email per line)",
                });
            }
        }
    }
    let account = match Account::new(&efectiva) {
        Ok(a) => Some(a),
        Err(e) => {
            return json!({
                "ok": false,
                "error": e.code(),
                "detail": e.to_string(),
                "hint": "write the email of the owner in <state_dir>/login-account or pass it in the call",
            });
        }
    };
    let ctx = context_for(&recipe, account.as_ref());

    if dry_run {
        let pasos: Vec<Value> = recipe
            .steps
            .iter()
            .map(|step| {
                json!({
                    "description": step.description(),
                    "commands": preview_step(step, &ctx),
                })
            })
            .collect();
        return json!({
            "ok": true,
            "dry_run": true,
            "app": recipe.app,
            "package": recipe.package,
            "verified": recipe.verified,
            "account": identidad(account.as_ref(), &recipe.app),
            "steps": pasos,
            "note": recipe.note,
        });
    }

    let mut driver = Driver::new(Telefono, SystemClock::new(), ctx);
    let report = driver.run(&recipe);
    let cosecha: Value = report
        .harvest
        .as_deref()
        .and_then(|h| serde_json::from_str(h).ok())
        .unwrap_or(Value::Null);
    let log: Vec<Value> = report
        .lines
        .iter()
        .map(|l| json!({"step": l.step, "event": l.event, "detail": l.detail}))
        .collect();
    json!({
        "ok": report.state == RunState::Ok,
        "app": report.app,
        "state": report.state.name(),
        "steps": report.steps,
        "error": report.error.as_ref().map(|e| json!({
            "code": e.code(),
            "detail": e.to_string(),
        })),
        "account": identidad(account.as_ref(), &recipe.app),
        "log": log,
        "harvest": cosecha,
    })
}
