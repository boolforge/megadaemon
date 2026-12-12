# DISENO: the login of the native apps


> **What this is:** The login of the native apps: the design, the shape, the commands that would run on the phone, the recipes and what is not verified.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

## What it is

The owner has a Google account for every app of the phone (Gemini, MiniMax,
Grok, ChatGPT, Kimi, Claude, Manus) and wants the login of the native apps
to be AUTOMATIC, with the session harvested afterwards by the mechanisms the
daemon already has (`harvest_sessions`, the WebView cookie stores,
`sync_web.rs`).

This is the design of that automation: a PURE CORE that decides and a THIN
EXECUTOR that moves.

## The shape

```
crates/login/                     the pure core (megadaemon-login, ZERO deps)
  data/recetas.json               THE RECIPES: one per app, as data
  src/hier.rs                     the model of the hierarchy + the XML parser
  src/selector.rs                 how to find a node (text / resource-id / desc)
  src/plan.rs                     the PURE CORE: a step + a hierarchy -> commands
  src/driver.rs                   the driver: walks the steps, runs the commands
  src/executor (trait)            the THIN EXECUTOR: the only thing that knows
                                  the phone
  src/safety.rs                   THE SAFETY RULES (code, not a habit)
  src/account.rs                  the identity of the account
  src/adjuntos.rs                 the attachments and the manifest for an LLM
  src/recipe.rs                   the recipe model + the reader of the JSON
  src/sha.rs                      SHA-256 (for the fingerprints)
  src/json.rs                     a minimal JSON reader (zero dependencies)
rust-core/src/login.rs            the executor of the daemon (root_exec)
rust-core/src/adjuntos.rs         the attachments of the daemon (bytes + manifest)
rust-core/src/sync_web.rs         the harvest, with the account of every session
```

Why a separate crate (and not a module of `rust-core`): the same reason as
`megadaemon-gates`.  The part that decides what to tap and what is a secret
has to build in seconds, to have no dependencies and to be testable without
a phone.  `rust-core` is a 200-module crate: a `cargo test` of it takes
minutes and 2 GB of RAM.

## The flow

```
recipe (data)  ->  driver  ->  hierarchy (pure)  ->  plan (pure)  ->  executor
                       ^                                                          |
                       |----------------------------------------------------------|
                       the safety rules run on the hierarchy, BEFORE every step
```

1. The driver walks the steps of the recipe.
2. For a step that touches the screen it reads the hierarchy of the phone
   (`uiautomator dump`) and parses it (`hier::parse`).
3. The PURE CORE resolves the selector against that hierarchy and returns
   the commands (`plan::plan_step`).  Pure: no phone, no clock, no I/O.
4. The executor runs the commands (`root_exec`) and the harvest at the end.

The driver reads the hierarchy BEFORE every step, and that is where the
safety rule lives: if a secret field is on the screen, the run stops there
and it never types.

## The commands

The vocabulary is CLOSED (`plan::Command`): `uiautomator dump`, `monkey`,
`input tap`, `input text`, `input keyevent`, `screencap` and the harvest of
the daemon.  Each command knows its shell template and the values to
interpolate; the escaping is the one of the daemon (`android::sh_quote`), so
there is only ONE escaping in the repository.  A test checks that no
template runs a program that is not in the allowed list: there is no way to
smuggle a `curl` or a `rm` through the driver.

## The recipes are data

`crates/login/data/recetas.json` holds one recipe per app: the package, the
steps and the selectors.  The texts of the buttons change with the version
of the app and with the language of the phone: when that happens the answer
is to edit the JSON, not to edit the driver and to rebuild it.  The file is
embedded in the binary with `include_str!`, so there is nothing to install.

The account is NEVER in the recipe: the steps that pick the account carry
the placeholder `${cuenta}` and the driver replaces it with the account that
the owner configured.  If there is no configured account, the run stops
(`no_account_configured`): the driver never guesses an account and never
taps the first row of the picker.

## The safety rules (in the code)

| Rule | Where | What it does |
||---|---|---|
| A password or a 2FA code is NEVER typed | `safety::is_secret_field`, `safety::can_write`, `driver::check_no_secrets` | The run stops with `stopped_for_secret` and reports the node.  A value that looks like a 2FA code (six digits or more) is refused too. |
| Nothing is sent to any service | `plan::ALLOWED_PROGRAMS` + the test of the vocabulary | The crate has no HTTP client and the commands are a closed list. |
| The account is the configured one, never a guessed one | `plan::verify_account`, `plan::resolve_selector` | The text of the row has to BE the configured email; if it is not, the run stops with `wrong_account` and the report lists the accounts that are on the screen (masked). |
| Every step is logged without secrets | `driver::log_line`, `safety::mask` | The codes (six digits or more) and the tokens (long runs with digits) are masked; the account is masked and identified with a fingerprint (16 hexadecimal characters of its SHA-256). |

The mask had a bug that the tests caught: the loop that walks the text did
not advance with a dot or a slash and the driver hung on the first log line
(`crates/login/src/safety.rs`, MEASURED 2026-12-04).

## The account

MEASURED (2026-12-04, the boss): "every synced account has to be
distinguished by its identifier".  The identity of an account is:

- the service (`gemini`, `chatgpt`, `telegram`, ...),
- the id (the email, the phone, the user id, the id of the Google account),
- the kind of the identifier (`email`, `phone`, `user`, `google_account`),
- the label that the owner sees.

The login registers the account that it used (`sync_web::registra_cuenta`)
and the harvest tags EVERY session with the account of ITS service.  Two
accounts of the same service never end up in the same place: the vault, the
reports and the tools carry the account of every session.

## The attachments

MEASURED (2026-12-04, the boss): "every attachment of every conversation
(his and the other party's) has to be extracted and saved, and everything
has to be processable by an LLM".

The part that decides WHAT an attachment is and what the manifest says is
pure (`crates/login/src/adjuntos.rs`): it reads the JSON of an export, it
tells the attachments of the owner from the ones of the other party (with
the `personal_information.user_id` of the export) and it writes the
manifest (Markdown for the LLM and JSONL for the code).  The daemon only
moves the bytes: it measures every file on the device (sha256 and size), it
copies it to `<state_dir>/adjuntos/<service>/<account>/<conversation>/` and
it writes the manifest with the account of every conversation.

The attachments of the conversations of the AI apps are NOT extracted: they
are not on the disk (see NO-VERIFICADO.md).

## The tools and the routes

| Where | Name | What it does |
||---|---|---|
| MCP tool | `login_app` | Logs in an app with the account of the owner and harvests the session.  `dry_run` returns the plan without touching the phone. |
| MCP tool | `login_estado` | The recipes, which ones are VERIFIED, which apps are installed, the configured account (masked) and the rules. |
| MCP tool | `adjuntos` | The state of the attachments and the extraction of an export. |
| HTTP route | `POST /api/login` | The same as `login_app` from the cockpit. |
| HTTP route | `GET /api/login/estado` | The same as `login_estado`. |
| HTTP route | `GET/POST /api/adjuntos` | The state and the extraction of the attachments. |

The routes are NOT in the public list of `requires_auth`: they demand the
token like the rest of the API (they drive the phone: they are not a read).

## The account of the owner

The email comes from the argument of the call or from the file
`<state_dir>/login-account` (the owner writes it once; it is an email, not
a secret).  There is no knob for it on purpose: the knobs of the daemon have
a ratchet and a knob that nobody reads is a promise the system does not
keep.


---

## Merged into this document (2026-12-11)

Three documents that covered this same ground were consolidated into this one by
the documentation reorganization. Their full text is kept, unchanged, in
`docs/historico/`; the facts that are still true are carried here.

### The commands that would run on the phone

(merged from `docs/historico/LOGIN_COMANDOS.md`, measured 2026-12-04)

**NOT EXECUTED.** Nothing below was run against the phone: the phone was not
reachable from the sandbox, and the rule of the task is that nothing is changed on
the phone and no account is touched. Every command is the exact template of the
driver (`crates/login/src/plan.rs`) with the values interpolated by
`android::sh_quote`.

| Command | The shell of the phone |
|---|---|
| Read the hierarchy | `mkdir -p /data/local/tmp/megadaemon && uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1 || cmd uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1; cat /data/local/tmp/megadaemon/login-ui.xml` |
| Open the app | `monkey -p com.google.android.apps.bard -c android.intent.category.LAUNCHER 1` |
| Tap | `input tap 540 960` |
| Write | `input text 'owner@example.com'` |
| Key | `input keyevent 'KEYCODE_ENTER'` |
| Evidence | `screencap -p /data/local/tmp/megadaemon/login-evidence/01-gemini-start.png` |
| Harvest | not a shell command: `crate::sync_web::harvest_sessions_for(account)` |

The harvest only reads (it never writes on the phone):
`su -mm -c 'python3 <extractor> --cookies'` and
`su -mm -c 'python3 <extractor> --harvest'`.

The tool calls on the phone (`md-phone-mcp`): `login_estado '{}'`;
`login_app '{"app":"gemini","email":"...","dry_run":true}'` (the plan, without touching
the phone); `login_app '{"app":"gemini","email":"..."}'` (this one drives the phone:
it taps and it writes the evidence); `login_app '{"app":"minimax","package":"...","email":"..."}'`
for an app whose package is NOT VERIFIED; and `adjuntos '{"accion":"estado","servicio":"telegram"}'`.

The cockpit routes: `POST /api/login` with the header `X-Seere-Auth-Token` and a body
`{"app":"gemini","email":"..."}`, and `GET /api/login/estado` with the same header.

### The recipes, one per app

(merged from `docs/historico/LOGIN_RECETAS.md`, measured 2026-12-04)

| App | Package | Verified | The recipe is |
|---|---|---|---|
| Google Gemini | `com.google.android.apps.bard` | package: YES (`rust-core/src/sync_web.rs`) | selectors: NOT VERIFIED |
| ChatGPT | `com.openai.chatgpt` | package: YES (`sync_web.rs`, `app_intel.rs`) | selectors: NOT VERIFIED |
| Claude | `com.anthropic.claude` | package: YES (`sync_web.rs`, `app_intel.rs`) | selectors: NOT VERIFIED |
| Kimi | `com.moonshot.kimichat` | package: YES (`sync_web.rs`) | selectors: NOT VERIFIED |
| Grok | `ai.x.grok` | package: YES (`rust-core/src/sync_chats.rs`) | selectors: NOT VERIFIED |
| MiniMax | (empty) | package: NO (`app_intel.rs` says the same) | selectors: NOT VERIFIED |
| Manus | (empty) | package: NO (`app_intel.rs` says the same) | selectors: NOT VERIFIED |

Every recipe has the same eleven steps, with the texts of the app: `launch` (open the
app with `monkey`), `screenshot 01-<app>-start` (the evidence before the login),
`tap_if_there` (the login entry: "Log in", "Sign in", "Sign up"), `wait_if_there` (the
Google button: "Continue with Google", "Sign in with Google"), `tap`, `wait` (the system
account picker: "Choose an account", "Select an account", "Elige una cuenta" — this one is
not optional), and the rest of the flow. The recipes are data:
`crates/login/data/recetas.json`.

### What is NOT verified

(merged from `docs/historico/LOGIN_NO_VERIFICADO.md`, 2026-12-04)

Everything in this list is a claim that has NOT been measured. The recipe of the driver
is marked NOT VERIFIED in the code and in the data, and the run stops LOUDLY when a
selector is wrong.

1. **The recipes have never run on the phone.** The texts and the selectors are the ones
   each app's own documentation suggests. To verify them: run `login_app` with
   `dry_run=false` for each app and read the log of the run — it says WHICH node was not
   found (`node_not_found` with the selector) and the evidence of the step
   (`01-<app>-start.png`, `02-<app>-session.png`) shows the screen.
2. **The package id of MiniMax and of Manus is not verified.** Those two recipes have an
   empty package on purpose; `login_app` returns `package_not_verified` until the package
   is given in the call or written in the recipe.
3. **The Grok app may not be installed.** The package is measured
   (`rust-core/src/sync_chats.rs`), but the install flow is prepared elsewhere; the driver
   installs nothing.
4. **The 2FA and the password of the account are not solved on purpose.**
5. **The attachments of the conversations of the AI apps**, the account of the
   conversations of the hub, the screenshots and the evidence, and the clock of the waits
   are also not verified.

---

