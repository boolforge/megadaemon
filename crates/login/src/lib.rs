// ! The login driver of the native apps.
//!
// ! WHAT IT IS
//! ----------
// ! The owner has a Google account for every app of the phone (Gemini,
// ! MiniMax, Grok, ChatGPT, Kimi, Claude, Manus) and wants the login of the
// ! native apps to be AUTOMATIC, with the session harvested afterwards by
//! the mechanisms that the daemon already has (`harvest_sessions`, the
//! WebView cookie stores, `sync_web.rs`).
//!
// ! THE SHAPE: a PURE CORE and a THIN EXECUTOR.
//!
//! * The CORE (`hier`, `selector`, `plan`, `recipe`, `safety`) reads
// !   a hierarchy and a recipe and returns the COMMANDS: it never touches
// !   the phone, so it is testable without one.
//! * The EXECUTOR (`driver::Executor`) is the only part that knows the
//!   phone: the daemon implements it with `root_exec` and the tests
// !   implement it with a fake.
//!
// ! THE RULES (in code, not in a comment):
//!
// ! 1. A password or a 2FA code is NEVER typed: the automation stops and
//!    reports it (`safety`, `Error::Stopped`).
// ! 2. NOTHING is sent to any service: the commands of the driver are a
// !    closed list and there is no HTTP client in this crate
//!    (`plan::ALLOWED_PROGRAMS`).
// ! 3. The account is the one that the owner CONFIGURED, never one that the
//!    driver picks: the recipes carry the placeholder `${cuenta}` and the
//!    driver refuses to tap a row of another account (`account`, `plan`).
// ! 4. Every step is logged WITHOUT secrets: the log masks the codes and the
// !    tokens and it identifies the account with a fingerprint
//!    (`safety`, `sha`).
//!
//! THE RECIPES ARE DATA (`data/recetas.json`): the texts of the buttons
// ! change with the version of the app and with the language of the phone,
// ! and changing them is a matter of editing a JSON document.
//!
// ! NOT VERIFIED: every recipe of the built-in table is marked as NOT
// ! VERIFIED, because the texts and the selectors have not been measured
// ! against the screen of the phone yet.  The package of the apps that the
// ! repository already knows is taken from there; the ones that it does not
// ! know (MiniMax, Manus) are empty on purpose.

pub mod account;
pub mod adjuntos;
pub mod driver;
pub mod error;
pub mod hier;
pub mod json;
pub mod plan;
pub mod recipe;
pub mod safety;
pub mod selector;
pub mod sha;
pub mod state;

pub use account::{Account, AccountKind, AccountRef};
pub use adjuntos::{Attachment, manifest, manifest_jsonl};
pub use driver::{Driver, Executor, Report, RunState, RunLine, Clock, SystemClock};
pub use error::Error;
pub use hier::{Node, Rect, Source};
pub use plan::{Command, Context};
pub use recipe::{load_recipes, Recipe, Step};
pub use safety::{is_secret_field, mask};
pub use selector::Selector;
pub use sha::sha16;
pub use state::AppState;
