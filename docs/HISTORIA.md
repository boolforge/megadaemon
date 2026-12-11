# History


> **What this is:** The chronology of the work: what was measured and fixed, with dates and commit hashes where they can be verified.
> **Who should read it:** someone who wants to know why the tree looks the way it does.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> The chronology of the work: what was measured and fixed, with dates and
> commit hashes where they can be verified.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`), the
> dated `MEASURED (...)` notes inside the code, and the agent memory topics.

---

## Index of this file

1. [How to read the dates](#1-how-to-read-the-dates)
2. [2026-11-20 — the channel to the phone](#2-2026-11-20--the-channel-to-the-phone)
3. [2026-11-21 — the four red jobs and the broken main](#3-2026-11-21--the-four-red-jobs-and-the-broken-main)
4. [2026-11-22 — the state directory and the gateway](#4-2026-11-22--the-state-directory-and-the-gateway)
5. [2026-11-23 — Antigravity, the MITM and the supervisor that killed itself](#5-2026-11-23--antigravity-the-mitm-and-the-supervisor-that-killed-itself)
6. [2026-11-24 — everyone pushes to main](#6-2026-11-24--everyone-pushes-to-main)
7. [2026-11-25 to 2026-11-28 — the phone saturates](#7-2026-11-25-to-2026-11-28--the-phone-saturates)
8. [2026-11-30 — the unsafe directive and the gates](#8-2026-11-30--the-unsafe-directive-and-the-gates)
9. [2026-12-01 to 2026-12-03 — the gates become Rust](#9-2026-12-01-to-2026-12-03--the-gates-become-rust)
10. [2026-12-04 — 150 commits](#10-2026-12-04--150-commits)
11. [The landmark commits](#11-the-landmark-commits)
12. [What is missing](#12-what-is-missing)

---

## 1. How to read the dates

**The branch history was rewritten.** `git log` on
`integracion/nativa-v2` contains **150 commits and every one of them is
dated 2026-12-04** (both the author date and the commit date). The work of
November is therefore **not** recoverable from `git log` on this branch.

What *is* recoverable, and is what this document uses:

1. the **dated notes inside the code and the documents** — the repository
   writes "MEASURED (2026-11-2x)" at the point where the fact was
   established, and those notes are the primary record;
2. the **memory topics**, which carry the dated measurements of the shared
   work;
3. the **150 commits of 2026-12-04**, which are real and verifiable with
   `git show <sha>`.

Where a hash comes from a memory topic rather than from `git log`, it is
marked as such: those commits belong to branches that were merged or
rewritten away.

## 2. 2026-11-20 — the channel to the phone

Measured on the Samsung S21 (memory topic `megadaemon-fleet-collab`):

- the **source of truth for the URL** is `/workspace/md-secrets/instance.env`
  (`MEGADAEMON_MCP`, `MEGADAEMON_URL`); the trycloudflare URLs are
  ephemeral;
- the phone's **LAN is unreachable from the sandbox**: 192.168.1.124:5555
  (adb) and :9090 accept the SYN and close it (`recv=b''`) — it is the
  outbound proxy, not the credentials. The only way in is the **MCP over the
  tunnel**;
- the same day, at 07:30, the diagnosis of a 403 was corrected: the tunnel
  and the phone were fine, only the **credential** had expired. A
  "refresh" of `instance.env` that copies the local file brings the **old**
  key back, so an exchange must be tested before the key is believed.

## 3. 2026-11-21 — the four red jobs and the broken main

The measured state of 2026-11-21 15:00 → 2026-11-22 01:00 (memory topic
`megadaemon-estado-2026-11-22`):

`main` **did not compile** from 14:51 on the 21st ⇒ the four CI jobs were
red and **no ARM64 was published**:

| Breakage | Fix |
|---|---|
| `pub mod backup_ab` x2 and `pub mod peers` x3 duplicated (the fleet merges concatenated text) | `8a29b80` |
| `pub mod store_manager` never declared (a 1,233-line module and its MCP tool existed) ⇒ E0433 | `eec5ecb` |
| `fn parse_apk_paths` lost with its call sites ⇒ E0425 | `299d55e` |
| E0061 in `backup_crypto.rs:1460` (`seal_chunk` with 4 arguments, signature of 3 in `:444`) ⇒ the **test target did not compile** ⇒ `cargo test` returned rc=101 **without running a single test** ⇒ the "quality" job died with no identifiable binary | `20a37b4` |
| a second layer: binaries and harnesses **copied** library modules with `#[path = "../src/x.rs"]` ⇒ inside a binary `crate::` is that crate's root ⇒ E0432 / E0433 | the 22 harnesses now use `use megadaemon_core::...` |

And the gate itself was useless: the `quality` job was the only one without
the release overrides, so it compiled the suite with LTO and **rustc was
killed by the OOM** (signal 9) on the runner; the log also carried **ANSI**
(`CARGO_TERM_COLOR=always`), so the gate's `grep '^error'` and
`awk '/^test result: FAILED/'` **never matched**. Fixed in `867e871`
(overrides at the job level + `CARGO_TERM_COLOR=never` + a `sed` that
strips the ANSI in `tools/ci-suite.sh`).

Also on the 21st:

- `tools/ci-suite.sh` was created, because the CI ran `cargo test
  --all-targets` with `continue-on-error: true`: three `agent_loop` tests
  had been red for a long time and nobody knew, because the job came out
  green;
- the rule "**main has a single writer**" was established: the churn of
  pushes (~10/min) plus `concurrency: cancel-in-progress` produced
  `canceled` runs and **phantom releases**;
- the rule "**never `git reset --hard origin/main` before committing**" was
  written down after a commit that had not been pushed **disappeared from
  the history**;
- the mismatch between the daemon's state directory and the scripts' was
  found: `98-cloudflared.sh` wrote the tunnel URL in `/data/local/tmp/…`
  and the daemon read it in `…/state/` ⇒ the `quick` never reached
  `channel.json` ⇒ the relay could not give the live URL and the swarm went
  blind **even with the tunnel working**. The rule: one source of truth.

## 4. 2026-11-22 — the state directory and the gateway

- `rust-core/src/state_dir.rs:5-16` records the reason the module was
  extracted: the ARM64 binary `md-backup` asked the compiler for **~2.2 GB**
  and the OOM killer killed it (**6 SIGKILL**) in a 3 GB container.
- `rust-core/src/providers.rs:47-58` records that the BYOK key file was
  always in the app's private directory, which is **not** in the phone's
  backup zone ⇒ the user's keys were not being backed up.
- `rust-core/src/llm_gateway.rs:1-45` records the decision of the owner
  (2026-11-22): the client always speaks to **one** model, `megadaemon`,
  and MegaDaemon routes, falls back and returns the trace. The measured
  result on the S21 Ultra (build v13.1):
  `megadaemon-core chat minimax-m3.1-flash "..."` returned
  `{"vendor":"MiniMax","latency_ms":1232,"fallback_used":false,…}`.

## 5. 2026-11-23 — Antigravity, the MITM and the supervisor that killed itself

### 5.1 Antigravity assimilated (memory topic `antigravity-asimilacion-movil`)

Found on the 22nd, in the phone:
`/data/user/0/com.agy/files/antigravity-add-model` (the upstream project
`vahapogut/antigravity-add-model`, Apache-2.0). **What was assimilated was
its mechanism, not its proxy** — the proxy is MegaDaemon's canonical
gateway, so there is no third engine.

The three levers it uses, and that are valid on Android:

| Lever | The measured fact |
|---|---|
| Endpoint | `liblanguage_server.so` (ELF aarch64, 181,358,800 B) contains the string `https://daily-cloudcode-pa.googleapis.com` **once** (42 B, offset 71,497,897). The substitution keeps the **length** (`http://127.0.0.1:<port>/v1internal/<x's>`, 42 B) so the ELF layout does not change. |
| The GUI gate | `web/generated/main.js` contains `osName==="linux"&&k.isGoogleInternal` ⇒ on Android the custom models are marked `disabled=true` ⇒ **the GUI does not offer them even when the BYOM is registered**. That is the answer to "why does megadaemon not show up". |
| The catalog | the LS asks the endpoint for the catalog (`POST /v1internal:fetchAvailableModels`, `GET /v1beta/models`); in gateway mode it **replaces** the native catalog. |

Also on the 23rd: the gateway stopped **lying** to Antigravity — it used to
return the **requested** model in `model`/`modelVersion`; now it returns the
model that really answered, and the request goes to
`megadaemon.requested_model` with `megadaemon.substituted`.

Branch `agent/antigravity-asimilacion`, delivery `e8c8b6c` (code
`13c9445`). The phone was **down**, so the patch (D) and the capture (E)
are **NOT VERIFIED**.

### 5.2 The MITM branch (memory topic `mitm-proxy-2026-11-23`)

Base `d57cae5`; nine commits: `43ba571` (the real MITM of the Antigravity
DB: bind-mount, WAL, re-merge, plus the Magisk module
`deploy/magisk-mitm-sqlite/`), `ebedeb17` (`agyshim` as a real proxy plus
the model trace), `2a7ce7cd` (`antigravity_model::integrar()`), `e9f8b04`
(docs), `cb2e1a41` (the shim serves the catalog by GET), `ef650896` (the
second redaction pass → `rust-core/src/redact_forma.rs`), `f3c18105` (the
instrumented `.so` with a **fake file**), `61f3b91` and `d78e9f4` (the
deliveries in `COORDINATION.md`).

The conflict with `main`: another agent had moved the redaction policy to
the `crates/redact/` crate, so the second pass could not be put there
without an add/add conflict; it stayed in `redact_forma.rs` (pure, no
dependencies) and **cannot be lost silently** when merging.

### 5.3 The supervisor that killed itself

`deploy/99-megadaemon.sh` had **two autofunnels** against its own daemon:
a **fixed 200 MB RSS ceiling** (`:892`) and three failed `/health` probes
(`:686-692`). With the Google IDE alive (load 19.85, 3.9 GB free, language
server 251 MB) the daemon grazed the ceiling and the supervisor killed it;
the relaunch did not take because the phone was saturated ⇒ **a dead origin
with a live cloudflared = a permanent 502**.

The fix (`fea8a41`, branch `rama/mitm-proxy-2026-11-23`, **not in this
branch**): the RSS ceiling becomes adaptive (1/8 of `MemAvailable`, clamped
to [200 MB, 512 MB]), overridable with `MEGADAEMON_DAEMON_RSS_MAX_KB`.

And the guardian that was supposed to prevent this
(`deploy/97-megadaemon-keeper.sh`) documents the same incident: "1644
restarts … and then the supervisor died leaving **NOBODY** to resurrect it".

### 5.4 The owner's request (memory topic `integracion-agente-en-megadaemon`)

2026-11-23: "you do not use the MegaDaemon system and you do not integrate
yourself consciously inside my software so that I can use you through the
API, through MegaDaemon connected to a GUI or web interface". The topic
records the request, the parts of the repository that could support it
(`mcp_server.rs`, `mcp_ext.rs`, `cockpit_server.rs` + `webui.rs`,
`agent_loop.rs`, `service_bus.rs`, `antigravity_bridge.rs`) and the state:
**nothing implemented**.

## 6. 2026-11-24 — everyone pushes to main

- The owner's literal order (memory topic `megadaemon-fleet-collab`):
  "that you and all the agents and subagents commit **and** push to the main
  remote GitHub once and for all. Everything, everything, everything." It
  **overrides** the earlier rule of `docs/PROTOCOLO_FOCKA.md`.
- `git merge --no-ff -X ours <branch>` resolved the fleet's conflicts
  winning `main`: 30 of 30 branches merged with no unresolvable conflict.
- **GH013** blocked two branches because a complete Highnote key was in
  `docs/CONNECT_PRIMARY_SAMSUNG.md` (commit `93e0503`). A clean history was
  created: `fix/mobile-web-bridge-limpia` at `5c3648e` (the same commit
  with the file redacted: same parent, author, committer, date and message).
  Measured: the exposed key returns 403 against the tunnel node, and **none**
  of the local credentials authenticates against that tunnel ⇒ the tunnel
  points at a node whose key is not in `/workspace/md-secrets` ⇒ the
  authoritative check is the one on the phone, not the one in the sandbox.
- **P0 left open**: `main` has unresolved conflict markers and
  `state/mesh_board.json` **does not parse as JSON** (also in the published
  `origin/main`) ⇒ the coordination bus does not start. Named culprits:
  `d148c95` (`merge(flota)`) and `d902a7e` (`docs=theirs, codigo=ours`).

## 7. 2026-11-25 to 2026-11-28 — the phone saturates

| Date | What happened |
|---|---|
| 2026-11-25 | The merge of the 7 branches left real reds in the backups and the certificates. They were **fixed in the code**, not hidden (`tools/ci-known-red.txt:20-60`): `backup_profile` (the `TarPusher` pushed variable pieces while the pipeline split by 256 KiB chunks; the specs carried a trailing slash), `backup_raw` (the fixture wrote the F2fs magic before the filler), `backup_stream` (`FileSink::finish()` always returned `bytes: 0` and `chunks: 0` — a **real production bug**), `cert_android_smoke` (the certificate deduplication was by `id`; now it is by the SHA-256 of the DER), `declared_modules` (the harnesses copied 6 modules of the library). |
| 2026-11-26 | The one-liner's `.sha256` carried the **job path**, so it never matched and **no release was published**. The tunnel's `quick` hostname regenerates on every cloudflared restart (the reason `canal.yml` exists). |
| 2026-11-27 | **The root cause of the duplicated stack**: everything used `pgrep -f` to know whether a process was alive, and `pgrep -f` **does not exist in toybox** (the Android shell). The phone ended with 6 supervisors, 6 daemons, 6 cloudflared and 5 watchdogs ⇒ load1=58 ⇒ the tunnel could not start. The portable replacement (reading `/proc`, discarding the `sh -c` wrappers, accepting several substrings, with `PROC_DIR` overridable) went to `main` in `3ff6b79`. |
| 2026-11-28 | **The "pastel"**: running the one-liner twice without restarting converged on the **same** equilibrium both times (different PIDs): 4 supervisors, 4 watchdogs, 5 cloudflared, 6 daemons, load1=58, and the watchdog wrote "movil SATURADO (load1=58 >= 8): no relanzo" and "tunel MUERTO (HTTP 0)". The cause was in `97-megadaemon-keeper.sh`: liveness was decided by **reading `/proc/<pid>/cmdline`**, which SELinux forbids ⇒ the process was dropped silently ⇒ the guardian thought the supervisor was dead and launched another one behind the live one. The fix (commit `8430c71`, **not pushed**) uses PID files with the start time (field 22 of `/proc/<pid>/stat`, to tell a recycled PID apart), locks created atomically (`set -C`), `kill -0`, and the golden rule: **if the check is inconclusive, nothing is relaunched**. Two durable lessons: the four stack scripts exist **only on the phone** and the installer copies no extra files, so the shared code is **duplicated** (there is a drift check in the bank, `caso_pf_05`); and `tools/test-oneliner.sh` allows testing the logic that depends on `/proc` with a **synthetic** `/proc` (`PROC_DIR` is a knob), which is how the "unreadable cmdline" case is reproduced. |

Also in this window: the two rules about the working tree that later proved
expensive — the worktree `/workspace/md-root` is used by other agents too
(so a commit can be signed with somebody else's identity), and the
`/workspace/scratch-*` directory that **disappeared** while an agent was
editing in it, losing 500 lines.

## 8. 2026-11-30 — the unsafe directive and the gates

From the memory topic `megadaemon-directiva-unsafe-calidad` (the owner's
directive of that date):

| Item | Measured |
|---|---|
| `unsafe` blocks/functions in the repository | **183** in **21** files (top: `npu_nnapi.rs` 35, `signing.rs` 32, `inject.rs` 13, `zstd.rs` 9, `brillo_events.rs` 9) |
| `# Safety` comments in the whole repository | **1** (in the new `sys.rs`) ⇒ the legacy `unsafe` was **undocumented** |
| crate-level lints | none, except `#![recursion_limit = "4096"]` |
| clippy in the CI | `-D warnings` **followed by** `|| echo "::warning::..."` ⇒ the warnings **do not break** the CI |
| panics | `rust-core/src/main.rs:79` installs a hook that always prints the panic and the backtrace; a panic in a background thread **kills the process** (the "134" of the phone) ⇒ in a library, a panic is the death of the daemon |

The rule that came out of it: confine every `unsafe` in a boundary module
(`rust-core/src/sys.rs`: `Inotify`, `crear_fifo`, `esperar_legible` with
`poll` and a time limit, `inet_pton`, `c_str`), a safe API above it, and
`#![deny(unsafe_op_in_unsafe_fn)]` plus `#![warn(missing_docs)]`.

The hardened SQLite pattern was applied to `acp_sesion_store.rs`:
`NOFOLLOW` + `NO_MUTEX` (without `SQLITE_OPEN_URI`, so a `file:…` path is
a literal name), the file created first with `O_CREAT|O_EXCL` and mode 0600,
writes in `TransactionBehavior::Immediate` (with `DEFERRED` the upgrade to
write can return `SQLITE_BUSY` **without waiting**), and a `busy_timeout`
that bounds every wait.

### 8.1 The gate that was lying

On the second pass the same day, the measured census turned out to be
**false**: the `strip_comments` of `tools/unsafe_gate.py` and
`tools/measure_unsafe.py` used `re.compile(r"//.*$")` **without `re.M`**,
so **no line comment was ever stripped** and every `unsafe` mentioned in a
comment counted as code.

Measured before → after on the same tree: files with `unsafe` **18 → 14**,
outside the boundary **11 → 7**, points outside **42 → 31**, and the
ratchet went from **red to green**. Five files reached **zero real
`unsafe`**. The production `unwrap` count fell **297 → 126**: the test-region
detector had seen **1** line in `signing.rs` (where there are 420) and
**1** in `llm_gateway.rs` (where there are 516).

The correct scanner (`tools/lex_rust.py`, about 270 lines, pure Python) is a
state machine over the whole text: nested block comments, raw strings
(`r"…"`, `r#"…"#` — comparing character by character makes the string never
close and the scanner swallows the rest of the file), line-continuing
strings, lifetimes versus character literals, escapes. Its invariant: after
the cleaning, a Rust file that compiles has a **brace balance of 0** —
measured **351/351** files comply.

### 8.2 The protocol change of that date

**No `cargo build`/`check`/`test` by the agents**: the root compiles
(60 worktrees, 14 cargo processes in 3 GB ⇒ OOM risk). The sanctioned local
verifier is `tools/check-sintaxis.sh` (rustfmt parses each `.rs`), plus
`rustfmt --edition 2021 --check <file>`, plus the isolated crate with
`#[path]` under `flock`. And: `/tmp` is cleaned every few minutes, so what
must survive goes to `/workspace/<something>`.

Also on the 30th: the front 3 delivered the phone module as a **submodule**
(`rust-core/src/movil.rs` → `rust-core/src/movil/instalador.rs` → its
children with `#[path]`), with the measured detail that a `#[path]` in a
file that is **not** `mod.rs` resolves **relative to the directory of the
file**, and that `movil.rs` and `movil/mod.rs` cannot coexist (E0761).

## 9. 2026-12-01 to 2026-12-03 — the gates become Rust

| Date | Change |
|---|---|
| 2026-12-01 | The language gate moved to Rust (`crates/gates`): the same checks (CJK, mojibake, the i18n catalogs, the keys the code uses) in a binary with **no dependencies** that compiles in seconds. It replaced `tools/check-textos-ui.py` (180 lines) that the Python ratchet was already refusing to let grow, and it also sees the **multiline** strings the Python regex could not. |
| 2026-12-01 | The UI v2 was reorganized: it had **19 tabs** (and one duplicated) in a horizontal bar — on a 6-inch phone that is a mess. Now the bottom bar has **5 sections** and the sub-navigation shows the views of the active section. |
| 2026-12-01 | Three pure test banks that were **not** in the CI (nobody ran them, so nobody saw their failures) were added: the bus bank (`tools/test_bus_orden.py`) uncovered **two real bugs** in the control channel (everybody's letters were uploaded to Drive, and the merged ones were lost when `sincronizar()` returned), and `tests/test_bootstrap_canal.py` (26 tests) and `tools/check-propietario.py` were also running for the first time. |
| 2026-12-01 | The Cockpit UI is now published in `web/cockpit_v2.html` with **no CDN** (the phone is tight on data and may be offline). |
| 2026-12-03 | **All the gates became Rust** with zero dependencies; they compile in ~15 s and catch what the big build would only show 15–20 minutes later. |
| 2026-12-03 | The gates crate became a **library plus a thin binary** (`crates/gates/src/main.rs`): the same code serves the CI and MegaDaemon itself, in-process at `/api/v2/gates`. |
| 2026-12-03 | The knobs gate measured the first truth about the knobs: **70 documented, 28 read** — 52 were **decoration** (the UI showed them and changing them did nothing). The ceiling started at 51 (72 documented, 21 read) and could only go down. |
| 2026-12-03 | `campaign/RUST-CORE-MODULOS.md` was regenerated from the real tree (326 modules of `rust-core/src`, 81 of its submodules and the 50 `.rs` of the 5 crates), because the previous list was missing 58 real entries. |
| 2026-12-03 | Round 7 of the RE campaign closed: 42 repositories, 0 "NOT REACHED", 42 dossiers. |

## 10. 2026-12-04 — 150 commits

All 150 commits of this branch are dated 2026-12-04. They fall into six
groups.

### 10.1 The knobs (from decoration to a single declaration)

| Commit | What |
|---|---|
| `875456b6` | refactor: one function per section and a knobs gate that reads them (the base for thousands of knobs) |
| `7c6494e5` | the 36 orphan knobs are wired, the orphan ratchet goes to 0, and the two `include!` hacks become real modules |
| `0a3d2d68` | 125 knobs of the agent, the queue and the delegation are wired (**214 documented, 214 read, 0 orphans**) |
| `c8331415` | perf: the factory is built once and the effective configuration is cached (**41x faster** per knob read) |
| `82a0cd99` | fix: four reads had a default that was not the factory default |
| `36571e66` | feat: every knob is declared **ONCE** (type, value, range, description, author) and the section, the typed accessor, the validation and the catalog come from it |
| `53b90477` | feat: the candidate generator is a **meter of the gate** and runs inside MegaDaemon |
| `73bbaa39` | feat(gates): the knobs gate checks the type and the default, survives rustfmt and writes the audit catalog |
| `2f0c7af7` | fix: the loose ends of the RE knobs (the manual apply, the precedence of the state directory, the port of the MCP, the `JAVA_HOME`) |
| `0f2752a9` | feat(agente): the improvement adjustments are **applied by the agent itself**, bounded and reversible |
| `cdb2f34f` | feat(ui): the self-tuning panel: what the agent would adjust, what it did, revert and veto |
| `61a7500a` | fix: the real interval of the auto-updater is 30 min |

### 10.2 The conversations

| Commit | What |
|---|---|
| `9d469204` | feat(agente): the conversation hub imports **EVERY** source and the digest finally reads them |
| `186f1d62` | feat(ui): the conversations can be **seen** (list, search and open with every message) |
| `5dc5fa1e` | feat(conversaciones): WhatsApp enters the hub (in clear or decrypting the copy) and the text is never translated |
| `b2d2857a` | feat(whatsapp): the first import reads the **newest** messages of every chat |
| `de4df122` | fix(tools): the conversations hub was not in the chain of `POST /api/v2/tools/<name>` |
| `afe1173b` | fix(mcp): `get_conversation` was declared twice in the catalog |

### 10.3 The agent and the chat

| Commit | What |
|---|---|
| `db973a5a` | feat(agente): the hybrid mode is chosen by model + chat and agent are **one** view |
| `c001f7a3` | feat(chat): the agentic chat executes the tools the model writes as text |
| `5af6318c` | feat(chat): the suggestions **execute** real actions (they do not send text) |
| `61d88e8d` | feat(agente): the ignored tasks come back, the model is routed by the task, one chat thread |
| `4b66c0e0` | fix(agente): the tools also travel in the system prompt + a whole-word keyword |
| `42d3a0a4` | fix(agente): the battery looks its run up by id and the run ids are unique |
| `9f6a959b` | fix(agente): the planner tries the **cascade** before falling back to the heuristic |
| `6e30f16f` | fix(agente): the planner understands the model (it does not always fall to the heuristic) |
| `fd86d2e8` | feat(agente): the planner does not give up, the coding agent installs dependencies, the runs table fits the phone |
| `cb1293f3` | feat(agente): the agent installs what it needs and **learns** how it did it (pacman, AUR, makepkg, and every family) |
| `4d2cfb14` | test(agente): the EXTREME battery of agentic tests (20 tests) |
| `992f1c07` | fix: the critical battery vetoed nothing and the planner lost the reason (two reds of the CI) |

### 10.4 The language migration

| Commit | What |
|---|---|
| `e937d5dc` | fix(idioma): 68 Britishisms to American English (and the gate gets its teeth back) |
| `27079a32` | chore(idioma): **3,045 comment lines** to American English (8 files) and the ratchet goes down |
| `f1773f6f` | fix(idioma): 138 Britishisms to American English |
| `b420196d` | chore(idioma): the ratchet ceiling is adjusted to the real measured value |
| `cb8fa7f7` | fix(idioma): three Spanish comment lines of the knobs batch |
| `3d5b0dfb`, `5e74ea08`, `c714ab0f`, `e0af5539`, `d6f96df8`, `62db342b` | the **user-visible** error texts moved to English |

### 10.5 The API, the UI and the phone

| Commit | What |
|---|---|
| `18eb62d4` | feat(api): **one** API (everything under `/api/v2`) and one map of protocols |
| `7f1a644e` | fix(auth): the session never expires and the UI stops deciding (it calls and receives) |
| `9a71447c` | fix(ui): the cockpit reads the fresh session token from the page and retries |
| `85f0c6e7` | fix(ui): the cockpit recovers from a 403 without a key + the API reaches the Android tools + a router fixture |
| `58d538e7` | feat(movil): the supervisor, the keeper and the tunnel move to **Rust** (with a shell fallback) |
| `11173139` | feat(movil): restart the daemon **from the UI**, without downloading anything |
| `6dfa4f4e` | fix(movil): the panel will no longer say that the binary "is NOT installed" |
| `f33e044a` | fix(rescate): the rescue is installed by itself if it is missing |

### 10.6 The reverse-engineering campaign

| Commit | What |
|---|---|
| `57ef12fb` | feat(pi): the **open source** code can be reused if it can be (the gate distinguishes it) |
| `83682f71` | fix(pi): the **parked** ports are not versioned (third-party code) |
| `6df0c4ec` | the canonical list of destinations is regenerated from the real tree |
| `1248b6f3` | fix(lib.rs): wire and version the 4 modules that were loose (their `.rs` were on disk, 2 unversioned, and 3 had their `pub mod` only in the working tree) |
| `1ac3274a` | fix(campana): re-include the commit `4c0bc6a1` that a concurrent commit left out of the branch |
| `9778e58d`, `998b93b8` | two ports are **parked** (translated, not wired) until the CI is green |
| `3cbec57f` | the durable turn log enters `rust-core` (13 tests, 7/7 mutations detected) |

## 11. The landmark commits

The commits that changed the shape of the system, in order:

| Commit | Landmark |
|---|---|
| `20a37b4` (2026-11-21) | the test target compiles again |
| `867e871` (2026-11-21) | the CI gate stops lying (release overrides + no ANSI) |
| `3ff6b79` (2026-11-27) | the phone scripts stop using `pgrep -f` |
| `5c3648e` (2026-11-24) | the clean history for the branch that carried the Highnote key |
| `b146986` / `d73ca33` (2026-11-30, memory topic) | the `unsafe` boundary and `inject.rs` down to zero |
| `875456b6` (2026-12-04) | one function per configuration section |
| `0a3d2d68` (2026-12-04) | 214 knobs documented, 214 read, 0 orphans |
| `36571e66` (2026-12-04) | every knob declared once |
| `9d469204` (2026-12-04) | the conversation hub imports every source |
| `18eb62d4` (2026-12-04) | one API under `/api/v2` |

## 12. What is missing

| Gap | Detail |
|---|---|
| **The November history is not in `git log`** | the branch was rewritten; the November chronology here comes from the dated notes in the code and from the memory topics. The hashes quoted from the memory topics (`8430c71`, `fea8a41`, `abe756c`, `b146986`, `d73ca33`, `e8c8b6c`, `13c9445`, `43ba571` and the rest of the MITM list) belong to branches that are not in this branch's history and were **not** verified here. |
| **The P0 of 2026-11-24 is not confirmed closed** | `state/mesh_board.json` does not parse as JSON. It is **still modified and uncommitted** in the working tree (`git status` lists it), so whether it parses now is **NOT VERIFIED**. |
| **The 2026-12-04 phone work is not verified on a device** | `58d538e7` (the Rust supervisor, keeper and tunnel) and `11173139` (restart from the UI) are commits, not measurements. |
| **The knob sweep is unfinished** | see [`KNOBS.md`](KNOBS.md#8-the-uncommitted-sweep). |
| **The uncommitted work has no owner** | 399 dirty entries, 278 of them untracked. Nothing in the tree records who wrote them or what was supposed to happen next. |
| **Some documented measurements are from a single run** | for example the `load1=58` figures and the `472.1 s` regeneration time are single measurements with their context, not averages. |
| **The commit messages are in Spanish** | they are the record of the work as it happened and are **not** translated by this set. |
