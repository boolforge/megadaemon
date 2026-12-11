# REPORT — the web versions of the services (a Puppeteer for MegaDaemon)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the CDP web lane report.
> **Who should read it:** someone looking for what was true on 2026-12-05 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-05; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CONVERSACIONES.md](../CONVERSACIONES.md).
> **Nothing was deleted:** the full text is below, unchanged.

Date: **2026-12-04**. Base commit: **4dd0038d** (the `main` of the moment).
Branch of the lane: `lane/webvers` in the clone `/workspace/scratch/webvers/clone`.
Nothing was pushed, nothing was committed, `/workspace/md-root` was only READ.

---

## 0. The summary (one minute)

| | |
|---|---|
| **The port** | the crate `crates/webcdp` and the module `rust-core/src/sync/web_cdp.rs` are on the current `main` (`4dd0038d`), adapted to the store of the conversations (`peer_phone`), to `attachments.rs` and to the tools of `sync.rs`. |
| **The wiring** | the seven tools (`web_open`, `web_eval`, `web_send`, `web_login`, `web_flow`, `web_recipes`, `web_status`) and the seven routes (`/api/web/...`) are wired; the recipes are exactly the **eight** services that the owner named; the source `web_versions` of the hub reads the pages that the browser has open; the four knobs are declared and read; the CI compiles and tests the crate. |
| **The browser of the PHONE** | **MEASURED**: the phone HAS a Chromium (`org.chromium.thorium`, Chrome/156) and it publishes the abstract socket `@chrome_devtools_remote`; the daemon (root) opens it, the handshake at `/devtools/browser` answers `101`, `Target.getTargets` and `Browser.getVersion` answer over it. That is **exactly the path of the daemon**. |
| **The browser of the SANDBOX** | **MEASURED**: the whole client drives a real Chromium 159 (navigate, evaluate, query, click, write, key, picture, traffic, attachment, cookie) **and the module of the daemon itself** (`web_open` + `web_status`) opens a page of it and answers the title and the text. Two real defects came out of it and are fixed. |
| **What is NOT verified** | the selectors of the DOM of the eight services (nobody ran them against the real pages), the compilation of `rust-core` with the new dependency (the CI is the only compiler of it), the daemon against the browser of the phone (the daemon was never built) and the login of any service (no account was opened). |

---

## 1. What this lane did

The previous lane (`webauto`) built and tested the crate `crates/webcdp` and
the module `rust-core/src/sync/web_cdp.rs` on the base `e0381f33`: an old
`main`. Nothing was integrated and nothing was run against a real browser.

This lane:

1. **ported** the crate and the module to the current `main` (`4dd0038d`)
   and adapted them to what exists now (the store of the conversations with
   `peer_phone`, `attachments.rs`, the tools of `sync.rs`);
2. **wired** the tools and the routes (`web_open`, `web_eval`,
   `web_send`, `web_login`, `web_flow`, `web_recipes`, `web_status`
   and `/api/web/...`) and the recipes of the **eight** services that the
   owner named (claude, chatgpt, gemini, grok, deepseek, kimi, minimax,
   manus);
3. **measured** the browser: what is feasible on the phone, what is feasible
   in the sandbox, and what is verified and what is not;
4. **ran** the tests of the crate (its own) and the gates of the repository
   on the clone.

---

## 2. THE MEASUREMENTS (the important part)

### 2.1 The phone: the browser exists and the DevTools answers

MEASURED (2026-12-04, the phone, through the tunnel of the owner, **read
only** except for the browser that was opened once):

| What | Result |
|---|---|
| The browser of the phone | **`org.chromium.thorium` IS installed**: a Chromium build (`Chrome/156.0.8078.28`, the package announces itself as `Android-Package: org.chromium.thorium`). The owner believed that the phone had no Chromium: it has one. |
| The socket of the DevTools | **`@chrome_devtools_remote`** appears in `/proc/net/unix` (flags `00010000` = listening, type `SOCK_STREAM`) **while a Chromium runs**. It is **ABSENT** when no browser runs (measured twice: 21:18 and 22:05). So the socket appears and disappears with the lifecycle of the browser. |
| Who owns it | the **browser process** (`pid 21345 = org.chromium.thorium`), NOT a renderer: the daemon (uid 0) can open it. |
| The HTTP endpoint | **`GET /json/version` on the abstract socket ANSWERS `HTTP/1.1 200 OK`** with the JSON of the browser: `{"Android-Package": "org.chromium.thorium", "Browser": "Chrome/156.0.8078.28", "Protocol-Version": "1.3", "webSocketDebuggerUrl": "ws://localhost/devtools/browser"}`. **10 of 10 connections answered** (a fresh browser). |
| **The WebSocket upgrade** | **MEASURED: the handshake at the path `/devtools/browser` answers `HTTP/1.1 101 WebSocket Protocol Handshake`** and, over it, `Target.getTargets` answers (2 targets: the page of the owner and the extension) and `Browser.getVersion` answers `Chrome/156.0.8078.28`. **This is EXACTLY the path that the daemon uses**: the abstract socket, the flat mode and the JSON-RPC of the DevTools. |
| One connection at a time | **MEASURED**: the DevTools of the Chromium of Android serves **one** client at a time. After a WebSocket is opened, the next connections **time out** (35 s) or are **refused** (`ECONNREFUSED`) until the browser is restarted. |
| A Chromium in Termux | **there is none**: `/data/data/com.termux/files/usr/bin` has no `chromium`. |
| The other abstract sockets | the phone has 21 (`@jdwp-control`, `@chimera`, `@VND_Multiclient`, ...); the only one of the DevTools is `@chrome_devtools_remote`. |

**CONSEQUENCE FOR THE DESIGN (it is in the code)**

| The measurement | What the code does because of it |
|---|---|
| the server serves ONE client at a time | the work of the browser is **serialized** with a lock (`BROWSER_LOCK` in `rust-core/src/sync/web_cdp.rs`): two tools at the same time would hang. |
| the connection is REFUSED while the browser starts and while a previous connection is open | the connection is **tried three times** (`browser()`) before the answer `no_browser`: the daemon does not invent a browser. |
| the handshake can wait forever (the server does not answer) | the socket has a **timeout of 30 s for the handshake** (`HANDSHAKE_TIMEOUT` in the crate) and it is removed after it, so the thread that reads can wait for a page that takes its time. |
| the path of the endpoint of the phone is `/devtools/browser` | it is the **default path of the crate** (`DEFAULT_PATH`). The path of the TCP (the one of the PC) is different (it carries the id of the browser) and it is **discovered** with `/json/version`. |
| the daemon closes its connection when the call is done | the client is dropped at the end of every call, so the next call finds the socket free. |
| the daemon NEVER starts a browser and NEVER installs anything | if there is no socket, the answer is `no_browser` with the reason and nothing is invented. |

**WHAT WAS RUN ON THE PHONE** (nothing else, and nothing was written):

```
am start -n org.chromium.thorium/com.google.android.apps.chrome.Main   # the browser of the phone
am force-stop org.chromium.thorium                                     # once, to free the DevTools
grep chrome_devtools_remote /proc/net/unix                             # the socket
```

plus the probes of Termux (in `probes/` and in `TESTS.md` section 5) that open
the socket and speak the protocol.  **The daemon of the phone was NOT
restarted, nothing was written, no account was opened, no cookie was read
and no message was sent to any service.**

### 2.2 The sandbox: the whole client against a REAL browser

MEASURED (2026-12-04, the sandbox): **Google Chrome for Testing 159.0.8154.6**
is installed (`/usr/local/bin/chromium`). It was started and the crate
drove it:

```
chromium --headless=new --no-sandbox --disable-gpu \
  --user-data-dir=<dir> --remote-debugging-port=9222 about:blank
```

| What | Result |
|---|---|
| `/json/version` | answers with `webSocketDebuggerUrl: ws://127.0.0.1:9222/devtools/browser/1df57145-45bf-4922-81c1-c5e73b36c015` |
| **the path of the endpoint carries the id of the browser** | the handshake with a fixed path (`/devtools/browser/`) is REFUSED: the client asks `/json/version` for the path BEFORE the handshake (**new code in the crate**: `tcp_endpoint_path`) |
| the connection, the targets, the page, the navigation, the wait, the title, the query (3 elements), the click (the counter of the page went to 1), the writing (the box has the text), the key, the picture (a PNG of more than 1 KB), the traffic, the attachment (the PNG), the bytes of the attachment, the cookie (the value NEVER comes back) | **ALL PASS** (`crates/webcdp/tests/real_chromium.rs`) |

**A REAL DEFECT THAT ONLY A REAL BROWSER SHOWED**: the first read of the
traffic **emptied** the queue of the events (`events()` did a `drain`), so
the SECOND read of the traffic was empty and **the attachments of the page
were EMPTY**. It is fixed (`events()` returns a snapshot now) and there are
two tests that prove it: one against the fake (`the_traffic_of_the_page_can_be_read_twice`)
and one against the real browser.

**A SECOND REAL DEFECT**: without `Network.enable` the browser does not push
the events of the traffic, so the attachments of the page would be empty.
The daemon module now turns the three domains on in EVERY session
(`enable()`).

### 2.3 What was NOT verified

| What | Why |
|---|---|
| The **behavior of the daemon against the browser of the phone** | the daemon was never run against the browser of the phone: the *path* was measured with a probe of Termux that speaks the same protocol (the abstract socket, the handshake, `Target.getTargets` and `Browser.getVersion` all answered), but the **binary of the daemon** was not built and did not open that socket. |
| The **cookies of the page of the phone** | nobody read a cookie of the phone: the probe only asked for the targets (the URLs and the titles). |
| The **trailing slash of the path** (`/devtools/browser/`) | the path that answered is `/devtools/browser`; the one with the trailing slash was not measured cleanly (the server was busy). The default of the crate is the one that answered. |
| The **selectors of the DOM** of the eight services | nobody ran them against the real pages: the phone was never navigated and no account was opened. They say so in the table of the recipes. |
| The **endpoints of the API** of gemini, grok, minimax and manus | the research of the native interface does not document them (they are marked as NOT VERIFIED in the table of the recipes). |
| The **daemon module** against a real daemon | `cargo` does not compile `rust-core` in this sandbox (it runs out of memory). The module is type-checked in an ISOLATED crate with the stubs of the paths that it uses (`/workspace/scratch/webvers/verify`). |
| The **compilation of `rust-core` with the new dependency** | same reason: the CI is the only compiler of the big crate. The `Cargo.toml` and the `Cargo.lock` are patched by hand. |
| The **login** of any service | the daemon never types a password: the recipe stops at the step of the human. Nobody crossed a login (no account was opened). |

---

## 3. What the port changed (against the work of the previous lane)

| Area | What changed and why |
|---|---|
| **The recipes** | the table now has **exactly the eight services that the owner named** (claude, chatgpt, gemini, grok, deepseek, kimi, minimax, manus). The four that nobody named (perplexity, mistral, copilot, poe) are out, and the test of the crate says so. |
| **The cookies of the account** | the table of the identity cookies was cut to the eight services AND the flag was renamed in the documentation: it says whether the NAME of the cookie is **documented** (the code of the daemon or the research), not whether it was measured. Kimi (its token lives in the `localStorage`, not in a cookie), MiniMax and Manus are marked as NOT documented. |
| **The path of the endpoint over TCP** | **NEW**: `tcp_endpoint_path` asks `/json/version` for the path of the WebSocket. Without it, the client CANNOT talk to a Chromium over TCP (the path carries the id of the browser). |
| **The queue of the events** | **FIXED**: `events()` returns a snapshot instead of emptying the queue (the real browser showed the defect). |
| **The domains of the protocol** | **FIXED**: every session turns on `Page`, `Runtime` and `Network` (without `Network.enable` there are no events and there are no attachments). |
| **The lock of the browser** | **NEW**: the work of the browser is serialized (the DevTools of Android serves one client at a time: MEASURED). |
| **The timeout of the handshake** | **NEW**: the socket has a timeout of 30 s for the handshake (a browser that does not answer used to hang the daemon forever) and it is removed right after, so the thread that reads can wait for a page that takes its time. |
| **The retry of the connection** | **NEW**: the connection is tried three times before the answer `no_browser` (the socket is refused while the browser starts). |
| **The path of the endpoint** | the default of the crate is the one that answered on the phone (`/devtools/browser`); the path of the TCP is discovered. |
| **The host of a URL** | the `www.` is not part of it, so the page of `kimi.com` and the one of `www.kimi.com` are the same page of the same service. |
| **The page of the service** | `page_for()` looks for a page that ALREADY shows the service and opens a new one when there is none. The previous version took the FIRST page of the browser, whatever it was. |
| **The account of the conversation** | the id of the conversation of the hub is `<id of the account>@<id of the target>`: two accounts of the same service never merge. The document carries the account (service, kind, id, label). |
| **The attachments** | they are written with `util_fs::write_atomic` (the canonical writer of the crate) with the mode `0600`, and they carry the shape that the route of the attachments reads (`path` and `mime`). The hub carries them (`HubMessage.attachments`) so that `attachments.rs` serves them like the ones of a message of WhatsApp. |
| **The store of the conversations** | the documents of the web source carry `peer_phone` (empty: a web account has no phone), `origin`, `access`, `hub_source` and the account: the shape of the store of `sync.rs`. |
| **The knob of the endpoint** | `conversations.web_cdp_endpoint` wins over the discovery: `tcp:host:port` for the Chromium of the PC and the name of the abstract socket for the phone. |
| **The CI** | the crate is OUTSIDE the workspace of the daemon, so its tests never ran: there is a step now (`cargo test --manifest-path crates/webcdp/Cargo.toml --lib --tests`). |

---

## 4. The files

The full content of every file that is new or changed is in `files/` and the
wiring lines are in `PATCH.md`.

| File | State |
|---|---|
| `crates/webcdp/**` | new (ported from the previous lane and adapted) |
| `rust-core/src/sync/web_cdp.rs` | new (ported and adapted) |
| `rust-core/src/lib.rs` | changed (the module) |
| `rust-core/src/sync.rs` | changed (the tools) |
| `rust-core/src/sync/conversation_hub.rs` | changed (the source `web_versions`) |
| `rust-core/src/cockpit_server.rs` | changed (the routes) |
| `rust-core/src/effective_config.rs` | changed (four knobs) |
| `rust-core/Cargo.toml`, `rust-core/Cargo.lock` | changed (the dependency) |
| `.github/workflows/build.yml` | changed (the tests of the crate) |

---

## 5. The risks (the same ones of the previous lane, measured)

* **The anti-automation of every service**: the daemon drives the browser of
  the owner, with its session and its clearance. The risk of a ban is the
  one of the owner and it is HIS decision.
* **The account**: the id of an account is the fingerprint of its cookie and
  nothing is merged across accounts.
* **The disk of the phone**: the attachments of the pages are saved in the
  state of the instance and **nothing prunes them** (the cap is per page:
  `conversations.web_cdp_attachments_max`, 20 by default). The pruning is
  a TODO of the cycle of the caches.
* **The send**: it ALWAYS asks first. Nothing leaves the device without
  `confirm: true`.
* **The login**: the daemon NEVER types a password. The recipe stops at the
  step of the human and the tool answers `login_needs_a_human`.

---

## 6. The commands to reproduce it

```
# the crate (its own tests; the real browser is #[ignore])
cd /workspace/scratch/webvers/clone/crates/webcdp
CARGO_TARGET_DIR=/workspace/scratch/webvers/target-webcdp cargo test --offline --lib --tests

# the module of the daemon, type-checked in an isolated crate
cd /workspace/scratch/webvers/verify
CARGO_TARGET_DIR=/workspace/scratch/webvers/target-verify cargo test --offline

# the real browser
/usr/local/bin/chromium --headless=new --no-sandbox --disable-gpu \
  --user-data-dir=/workspace/scratch/webvers/chrome-profile \
  --remote-debugging-port=9222 about:blank &
cd /workspace/scratch/webvers/clone/crates/webcdp
MEGADAEMON_CDP_ADDRESS=127.0.0.1:9222 cargo test --offline --test real_chromium -- --ignored

# the gates of the repository
G=/workspace/scratch/gates-target/release/md-gates
cd /workspace/scratch/webvers/clone && $G sintaxis && $G higiene && $G modulos && $G knobs --medir && $G ui
```
