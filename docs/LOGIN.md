# DESIGN: the login of the native apps

# #What it is

The owner has a Google account for every app of the phone (Gemini, MiniMax,
Grok, ChatGPT, Kimi, Claude, Manus) and wants the login of the native apps
to be AUTOMATIC, with the session harvested afterwards by the mechanisms the
daemon already has (`harvest_sessions`, the WebView cookie stores,
`sync_web.rs`).

This is the design of that automation: a PURE CORE that decides and a THIN
EXECUTOR that moves.

# # The shape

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

# # The flow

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

# # The commands

The vocabulary is CLOSED (`plan::Command`): `uiautomator dump`, `monkey`,
`input tap`, `input text`, `input keyevent`, `screencap` and the harvest of
the daemon.  Each command knows its shell template and the values to
interpolate; the escaping is the one of the daemon (`android::sh_quote`), so
there is only ONE escaping in the repository.  A test checks that no
template runs a program that is not in the allowed list: there is no way to
smuggle a `curl` or a `rm` through the driver.

# # The recipes are data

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

# # The safety rules (in the code)

| Rule | Where | What it does |
||---|---|---|
| A password or a 2FA code is NEVER typed | `safety::is_secret_field`, `safety::can_write`, `driver::check_no_secrets` | The run stops with `stopped_for_secret` and reports the node.  A value that looks like a 2FA code (six digits or more) is refused too. |
| Nothing is sent to any service | `plan::ALLOWED_PROGRAMS` + the test of the vocabulary | The crate has no HTTP client and the commands are a closed list. |
| The account is the configured one, never a guessed one | `plan::verify_account`, `plan::resolve_selector` | The text of the row has to BE the configured email; if it is not, the run stops with `wrong_account` and the report lists the accounts that are on the screen (masked). |
| Every step is logged without secrets | `driver::log_line`, `safety::mask` | The codes (six digits or more) and the tokens (long runs with digits) are masked; the account is masked and identified with a fingerprint (16 hexadecimal characters of its SHA-256). |

The mask had a bug that the tests caught: the loop that walks the text did
not advance with a dot or a slash and the driver hung on the first log line
(`crates/login/src/safety.rs`, MEASURED 2026-12-04).

# # The account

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

# #The attachments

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

# # The tools and the routes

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

# # The account of the owner

The email comes from the argument of the call or from the file
`<state_dir>/login-account` (the owner writes it once; it is an email, not
a secret).  There is no knob for it on purpose: the knobs of the daemon have
a ratchet and a knob that nobody reads is a promise the system does not
keep.
