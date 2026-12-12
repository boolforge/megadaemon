> **UPDATE 2026-12-04 (lane login-v2, the verification on the phone).**
> The state of every recipe, the MEASURED packages and the two blockers of
> the phone (the dump of `uiautomator` does not work on this device and the
> screen is LOCKED with a password) are in **REPORT.md** (this directory).
> The summary: the package of six of the seven apps is MEASURED (MiniMax is
> `com.minimax.ai`, the app of Manus is NOT installed) and the TEXTS of the
> screens are still NOT measured, because the screen of the phone is locked.

# RECETAS: one per app, and what is verified

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the per-app login recipes.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [LOGIN.md](../LOGIN.md).
> **Nothing was deleted:** the full text is below, unchanged.

## The state of every recipe

| App | Package | Verified | The recipe is |
||---|---|---|---|
| Google Gemini | `com.google.android.apps.bard` | the package: YES (from `rust-core/src/sync_web.rs`) | the selectors: NOT VERIFIED |
| ChatGPT | `com.openai.chatgpt` | the package: YES (`sync_web.rs`, `app_intel.rs`) | the selectors: NOT VERIFIED |
| Claude | `com.anthropic.claude` | the package: YES (`sync_web.rs`, `app_intel.rs`) | the selectors: NOT VERIFIED |
| Kimi | `com.moonshot.kimichat` | the package: YES (`sync_web.rs`) | the selectors: NOT VERIFIED |
| Grok | `ai.x.grok` | the package: YES (`rust-core/src/sync_chats.rs`) | the selectors: NOT VERIFIED |
| MiniMax | (empty) | the package: NO (`app_intel.rs` says the same) | the selectors: NOT VERIFIED |
| Manus | (empty) | the package: NO (`app_intel.rs` says the same) | the selectors: NOT VERIFIED |

**NOT VERIFIED** means: the texts and the selectors of the steps have NOT
been measured against the screen of the phone.  They are the ones the
documentation of each app suggests.  Until they run on the phone, they are
a guess that fails LOUDLY (the run stops with `node_not_found`) and never
silently.

The two apps with an empty package (MiniMax, Manus) need the package in the
call (`login_app` with `package`) or in the recipe file when it is known.
The Grok app may not be installed yet: another agent prepares the install
flow.

## The shape of every recipe

The same eleven steps, with the texts of the app:

1. `launch`  - open the app (`monkey -p <package> -c LAUNCHER 1`).
2. `screenshot` 01-<app>-start  - the evidence before the login.
3. `tap_if_there` the entry of the login of the app ("Log in", "Sign in",
   "Sign up").
4. `wait_if_there` the Google button ("Continue with Google", "Sign in
   with Google", ...).
5. `tap` the Google button.
6. `wait` the account picker of the system ("Choose an account", "Select
   an account", "Elige una cuenta", ...).  This one is NOT optional: without
   the picker there is no login.
7. `tap` the row of the account: the selector is `${cuenta}`, the account of
   the owner.  The driver checks that the row IS that account.
8. `tap_if_there` the confirm of the picker ("Next", "Continue", ...).
9. `wait_if_there` the screen of the app with the session (the texts of each
   app).
10. `sleep` 2000 ms  - let the session settle.
11. `screenshot` 02-<app>-session  - the evidence after the login.
12. `cosechar`  - the harvest: the cookies of the WebView, the tokens of
    the apps and the account of cada session.

## The texts of each app

| App | Entry of the app | Google button | Screen with the session |
||---|---|---|
| Gemini | Log in / Sign in / Sign up | Sign in with Google / Continue with Google / Log in with Google / Sign up with Google | Ask Gemini / New chat / Pregunta a Gemini |
| ChatGPT | Log in / Sign in / Sign up | Continue with Google / Log in with Google / Sign up with Google | Message ChatGPT / Ask anything / What can I help with |
| Claude | Log in / Sign in / Sign up | Continue with Google / Log in with Google / Sign up with Google | How can I help you / Message Claude / Ask Claude |
| Kimi | Log in / Sign in / Sign up | Continue with Google / Sign in with Google / Log in with Google | What can I help with / Ask anything / Message Kimi |
| Grok | Log in / Sign in / Sign up | Continue with Google / Sign in with Google / Log in with Google / Sign up with Google | Ask anything / What can I help with / Message Grok |
| MiniMax | Log in / Sign in / Sign up | Continue with Google / Sign in with Google / Log in with Google | Ask anything / What can I help with / Message MiniMax |
| Manus | Log in / Sign in / Sign up | Continue with Google / Sign in with Google / Log in with Google | Ask Manus / What can I help with / Message Manus |

The texts of the picker are the same in all of them: "Choose an account",
"Select an account", "Choose account", "Elige una cuenta", "Elegir una
cuenta".

## How to change a recipe

`crates/login/data/recetas.json`.  The steps are declarative:

```json
{ "type": "tap", "selector": { "texts": ["Continue with Google"],
  "contains": true }, "note": "the Google button" }
```

The keys of a selector: `texts`, `resource_ids`, `content_descs`, `classes`
(each one is a list of alternatives), `contains` (substring instead of exact)
and `index` (which match to take when there are several).  A criterion that
is empty does not filter anything: the criteria are a conjunction and the
alternatives of each one are a disjunction.

The types of a step: `launch`, `screenshot`, `tap`, `tap_if_there`, `write`,
`key`, `wait`, `wait_if_there`, `sleep`, `harvest`.

## What happens when a recipe is wrong

| The screen does not have the node | `node_not_found` | The run stops and says which node was missing. |
| The screen has two different nodes that match | `node_ambiguous` | The run stops (only the account is strict; the rest takes the first one). |
| The account of the owner is not on the screen | `wrong_account` | The run stops and the report lists the accounts that ARE there (masked). |
| There is no account configured | `no_account_configured` | The run stops before the picker. |
| A password or a 2FA code is on the screen | `stopped_for_secret` | The run stops.  Nothing is typed. |
| The node does not arrive in the time | `timeout` | The run stops and says how long it waited. |
