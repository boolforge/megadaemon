# COMANDOS: what would run on the phone

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the commands that would run on the phone for the native-app login.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [LOGIN.md](../LOGIN.md).
> **Nothing was deleted:** the full text is below, unchanged.

**NOT EXECUTED.**  Nothing in this file was run against the phone: the
phone was NOT reachable from the sandbox (the tunnel of the instance did not
answer: the DNS of the ephemeral URL failed), and the rule of the task is
that nothing is changed on the phone and no account is touched.

Every command below is the EXACT template of the driver (`crates/login/src/plan.rs`)
with the values interpolated and escaped by `android::sh_quote`.

## The commands of the driver (the vocabulary is closed)

| Command | The shell of the phone |
||---|
| Read the hierarchy | `mkdir -p /data/local/tmp/megadaemon && uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1 || cmd uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1; cat /data/local/tmp/megadaemon/login-ui.xml` |
| Open the app | `monkey -p com.google.android.apps.bard -c android.intent.category.LAUNCHER 1` |
| Tap | `input tap 540 960` |
| Write | `input text 'owner@example.com'` |
| Key | `input keyevent 'KEYCODE_ENTER'` |
| Evidence | `screencap -p /data/local/tmp/megadaemon/login-evidence/01-gemini-start.png` |
| Harvest | NOT a shell command: `crate::sync_web::harvest_sessions_for(account)` |

The harvest reads (it never writes on the phone):

```
su -mm -c 'python3 <extractor> --cookies'      # the cookies of the WebView, in clear
su -mm -c 'python3 <extractor> --harvest'       # the tokens of the apps
```

## The calls of the tools (the MCP of the phone)

```
# the state of the automation (it only reads)
crates/herramientas/target/release/md-phone-mcp login_estado '{}'

# the plan of the recipe WITHOUT touching the phone
crates/herramientas/target/release/md-phone-mcp login_app '{"app": "gemini", "email": "owner@example.com", "dry_run": true}'

# the login (it DRIVES the phone: it taps and it writes the evidence)
crates/herramientas/target/release/md-phone-mcp login_app '{"app": "gemini", "email": "owner@example.com"}'

# an app whose package is NOT VERIFIED (MiniMax, Manus)
crates/herramientas/target/release/md-phone-mcp login_app '{"app": "minimax", "package": "com.minimax.<the real one>", "email": "owner@example.com"}'

# the attachments
crates/herramientas/target/release/md-phone-mcp adjuntos '{"accion": "estado", "servicio": "telegram"}'
crates/herramientas/target/release/md-phone-mcp adjuntos '{"accion": "extraer", "servicio": "telegram", "ruta": "/sdcard/Telegram Desktop"}'
```

## The calls of the routes (the cockpit)

```
curl -s -X POST 'https://<the cockpit>/api/login' \
  -H 'X-Seere-Auth-Token: <the token>' \
  -H 'Content-Type: application/json' \
  -d '{"app": "gemini", "email": "owner@example.com"}'

curl -s 'https://<the cockpit>/api/login/estado' -H 'X-Seere-Auth-Token: <the token>'

curl -s -X POST 'https://<the cockpit>/api/adjuntos' \
  -H 'X-Seere-Auth-Token: <the token>' \
  -H 'Content-Type: application/json' \
  -d '{"servicio": "telegram", "ruta": "/sdcard/Telegram Desktop"}'
```

## What the driver does on a real screen (the order)

```
1  dump              the hierarchy of the app
2  monkey            open the app
3  dump              (the safety check)
4  screencap         01-<app>-start.png
5  dump              (the safety check)
6  input tap         the entry of the login of the app
7  dump              (the safety check)
8  input tap         the Google button
9  dump ... input tap   the account of the owner (${cuenta})
10 screencap         02-<app>-session.png
11 harvest           the sessions, with the account of each one
```

The dump of the step 9 is the account picker of the system.  If the screen
shows a password or a 2FA code, the driver STOPS there: the run returns
`stopped_for_secret` and nothing is typed.

## The account of the owner

The email comes from the argument or from the file (the owner writes it
once; it is an email, not a secret):

```
printf '%s' 'owner@example.com' > <state_dir>/login-account
```

## The check of the phone (read only, and NOT EXECUTED)

```
su -mm -c 'pm list packages | grep -E "bard|openai.chatgpt|anthropic.claude|kimichat|ai.x.grok|minimax|manus"'
su -mm -c 'uiautomator dump /data/local/tmp/megadaemon/login-ui.xml >/dev/null 2>&1; cat /data/local/tmp/megadaemon/login-ui.xml | head -c 200000'
```
