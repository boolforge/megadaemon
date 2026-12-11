> **UPDATE 2026-12-04 (lane login-v2, the verification on the phone).**
> The state of every recipe, the MEASURED packages and the two blockers of
> the phone (the dump of `uiautomator` does not work on this device and the
> screen is LOCKED with a password) are in **REPORT.md** (this directory).
> The summary: the package of six of the seven apps is MEASURED (MiniMax is
> `com.minimax.ai`, the app of Manus is NOT installed) and the TEXTS of the
> screens are still NOT measured, because the screen of the phone is locked.

# NO VERIFICADO: what is NOT verified, and what is blocked

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the not-verified list of the native-app login.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [LOGIN.md](../LOGIN.md).
> **Nothing was deleted:** the full text is below, unchanged.

Everything in this file is a claim that has NOT been measured.  The recipe
of the driver is marked as NOT VERIFIED in the code and in the data, and the
run stops LOUDLY when a selector is wrong.

## 1. The recipes have never run on the phone

NOT VERIFIED: the texts and the selectors of the seven recipes.

The texts of the buttons and of the account picker are the ones the
documentation of each app suggests.  They have not been compared with the
screen of the phone.

Why the phone could not be used: the tunnel of the instance is an
ephemeral URL of trycloudflare and the DNS of the two URLs that the
secrets had (`md-secrets/mcp.url` and `md-secrets/tunnel.url`) did not
answer from the sandbox.  There is no `adb` in the sandbox either.

What has to happen to verify them: run `login_app` with `dry_run=false` for
each app and read the log of the run.  The run says WHICH node was not
found (`node_not_found` with the selector) and the evidence of the step
(`01-<app>-start.png`, `02-<app>-session.png`) shows the screen.  The fix is
to edit `crates/login/data/recetas.json`.

## 2. The package of MiniMax and of Manus

NOT VERIFIED: the package id of the Android app of MiniMax and of Manus.

`rust-core/src/app_intel.rs` says the same ("I could not confirm the
package id") and its entries have an empty package.  The recipes of those
two apps have an empty package on purpose: `login_app` returns
`package_not_verified` until the package is given in the call or written in
the recipe.

## 3. The Grok app may not be installed

NOT VERIFIED: the app `ai.x.grok` is installed.  The package comes from
`rust-core/src/sync_chats.rs` (it is measured there), but the INSTALL flow is
prepared by another agent.  The driver does not install anything.

## 4. The 2FA and the password of the account

NOT VERIFIED (and NOT SOLVED ON PURPOSE): what happens when the system asks
for the password of the account or for a 2FA code.

The driver STOPS there (`stopped_for_secret`) and it reports it.  It never
types a password, never types a code and never asks the owner for one in
the phone.  If the account of the owner needs a second factor, the login of
that app has to be done by hand (or the second factor has to be removed
from the account).

## 5. The daemon crate has NOT been compiled

NOT VERIFIED: the changes of `rust-core` (the tools, the routes, the
harvest with the account and the module of the attachments) have NOT been
compiled.  The task forbids running cargo on the big crate (the sandbox
runs out of memory) and the gate of the types only checks a part of it.

What WAS checked: every new and every modified `.rs` file PARSES with
rustfmt (the same check the gate of the syntax does) and the gates of the
modules, of the hygiene, of the knobs, of the UI and of the types pass.

## 6. The attachments of the conversations of the AI apps

NOT DONE: the attachments of the conversations of Gemini, ChatGPT, Claude,
Kimi, Grok, MiniMax and Manus are NOT extracted.

Why: they are not on the disk.  The history of those apps lives in the web
of the service (the cookies of the WebView give the session, but the files
that the owner uploaded live in the account of the service and its API does
not expose them).  The extraction that IS implemented (`adjuntos`) works on
the exports that DO have the bytes on the device (Telegram), it measures
them there (sha256 and size), it copies them to
`<state_dir>/adjuntos/<service>/<account>/<conversation>/` and it writes the
manifest (Markdown and JSONL) with the account of every conversation.

## 7. The account of the conversations of the hub

NOT DONE: the account was added to the SESSIONS of the harvest (the vault,
the reports and the tools carry it) and to the attachments, but the
conversations that the hub of the conversations stores are NOT tagged with
the account yet.

Why: the model of the conversations (`sync_chats::Conversation`) is built in
27 places and the model of the hub (`conversation_hub::HubConversation`) in
seven more; changing them without being able to compile the crate is a
recipe for a broken daemon.  The place where it has to go is marked: the
hub writes the conversations of every service, and it has to take the
account from the registry of `sync_web::cuentas_registradas()` (the one
the login writes).

## 8. The screenshots and the evidence

NOT VERIFIED: the evidence directory is
`/data/local/tmp/megadaemon/login-evidence` and the screenshots are named
by the recipe (`01-<app>-start.png`, `02-<app>-session.png`).  The path was
NOT checked against the phone (it does not exist yet).

## 9. The clock of the waits

The waits of the recipes are 30 s (the Google button), 45 s (the picker and
the screen of the app) and the poll between two dumps is 800 ms.  These
numbers are a guess: they were NOT measured against the network of the
phone.
