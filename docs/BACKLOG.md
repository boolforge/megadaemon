# MegaDaemon backlog (living)


> **What this is:** The living backlog: every lane, every open item, with its state and its acceptance gate.
> **Who should read it:** whoever picks up work, and whoever decides what the next work is.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

MEASURED (2026-12-04, the boss): "write absolutely everything down in the
backlog, never lose focus".  This file is the single list of everything that
is pending for MegaDaemon.  It is imperative:

* Every ask, finding or failure gets an ID and a line here in the same turn it
  appears.  Nothing is dropped: items are CLOSED, never deleted, and a closed
  item keeps the commit that closed it.
* Each item carries a state (`open`, `doing`, `blocked`, `done`), its lane, and
  the NEXT ACTION (one concrete step) so that any session can resume it.
* Any session that starts working on MegaDaemon reads this file first and
  updates it before it ends.
* New text in American English.  The original language of conversation content
  is never translated.

## Lane A - Conversations (what the boss sees)

- **A1** done - One section per service, a list and a thread that look like
  the original app, and the metadata-only conversations show what the daemon
  can read (the cascade tree of `antigravity_sessions`).  Verified against the
  real daemon of the phone: 15 sections, 162 WhatsApp conversations, a thread
  of 288 messages, 50 search results that open.  Commit: `b3ac7b7d`.
- **A10** open - The store keeps only the metadata of the big Antigravity
  sessions (a 239 MB database per conversation): `get_conversation` returns no
  messages.  NEXT: a tool that reads the transcript of one session on demand
  (`antigravity_sessions` has `detail`, `log` and `tree`, but not the messages).
- **A11** open - `search_conversations` advertises a `service` enum without
  whatsapp, telegram, antigravity, grok or minimax, and `list_conversations`
  has no `offset`: per-service search and pagination need the server side.
- **A12** doing - The conversations do not keep their attachments.  MEASURED and
  DONE (2026-12-04, the lane A19): the media of a message is linked to ITS
  message (`attachments` inside the message, the same shape as Telegram) for
  WhatsApp (the table `message_media` of `msgstore.db`) and for every
  Telegram client; the bytes are copied into a vault addressed by CONTENT
  (`<state>/attachments/<sha256>` with a sidecar of the metadata) and the
  route `/api/attachments` serves them with the ranges (it is REUSED: there
  is no second server).  The tools `attachments_list` and
  `attachments_vault` list them.  LEFT: the vault is NOT compressed (the
  content is stored as it is) and the web pulls are not in the vault yet.
- **A13** doing - The audio of the conversations cannot be played nor transcribed
  The audio is transcribed (A21) and the attachments are served with ranges, so the thread paints the player.  LEFT: the verification on the phone with a real audio.
  automatically.  The repo only PLANS a transcription with `whisper-cli`
  (`call_recorder.rs`, `lab_kit.rs`).  NEXT: an audio player in the thread and an
  automatic transcription job whose text is stored with the message.
- **A14** done - Telegram is read from the device for the whole family of
  clients: the extractor discovers them (Nagram X `fork.risin42.nagramx`,
  re_telegram, Nekochat, the official one), copies the database with its WAL,
  stores the text as it is and attaches the media.  Commit: the push of
  2026-12-04 (`feat(conversations): Telegram is read from the device ...`).
- **A16** done - The big sessions of Antigravity import their messages: the
  transcript is read line by line with lossy UTF-8, the newest steps are kept
  and one step is capped at 64 KiB.  Commit: the same push (`fix(conversations):
  the big sessions of Antigravity import their messages`).
- **A17** done - Every synced account is distinguished by its identifier (user,
  DONE (2026-12-04, the lane of the accounts): `sync/accounts.rs` and `sync/device_accounts.rs`, the account in every document, the tool `list_accounts` and the filters by account.  MEASURED on the phone: 30 rows of accounts, 7 of them Google.  Commits: `218fe6fd`, `b290cb84`.
  phone, id of the Google account, email): there can be several accounts of
  every service and without that the store is chaos.  NEXT: an `accounts` table
  in the database, the account of every conversation in the hub, the tools and
  the UI.
- **A18** done - The UI joins everything and then lets the owner select by
  The UI has a second row of chips under the services: the accounts of the selected provider and "All the accounts" (with the total).  Commits: `218fe6fd`, `b290cb84`.
  provider and then by account, on top of the sections per service.
- **A19** doing - Any attachment of any conversation (mine and the other
  party's) is extracted and saved: the media of WhatsApp and of every Telegram
  client, the web pulls and the vault that serves them.  MEASURED (2026-12-04,
  the phone): the media of WhatsApp is in the table `message_media` of
  `msgstore.db` (`message_row_id`, `file_path`, `mime_type`,
  `media_name`, `media_key`) and it is IN CLEAR on this phone: there is NO
  `.enc` media (only the temporaries `.enc.tmp` of the uploads in flight).
  The vault is `<state>/attachments/<sha256>` with a sidecar, the copy has a
  budget (the media of the newest 200 messages of every chat is 1.6 GB) and
  the attachments that do not fit are served from the device.  NEXT: the web
  pulls (the attachments of the conversations of the web) and the compression
  of the vault.
- **A20** open - Everything is processable by an LLM: a structured export
  (accounts, conversations, messages, attachments) and the tools an LLM calls.
- **A21** doing - MegaDaemon transcribes automatically any audio (the attachments
  DONE the job (commit `cf8caa32`): `transcripcion.rs`, the tool `transcribe_audios`, the hook of the import and ten knobs; the engine (whisper-cli for android-arm64, sha256 f20e2bff63aeda4bb) and `ggml-base.bin` are installed on the phone.  LEFT: `ffmpeg` for the Opus of the voice notes and the painting of the transcript in the thread.
  of the conversations and the recordings).  The repo only PLANS `whisper-cli`.
  NEXT: the research and the implementation of the speech-to-text in
  `/workspace/scratch/asr`.
- **A22** doing - The contacts of the phone are copied into MegaDaemon and
  every conversation shows the NAME of the other party instead of a number or
  an id (WhatsApp, Telegram and its forks, Signal, Molly and the rest).
  MEASURED (2026-12-04, the boss): "copy the contacts of the mobile phone into
  MegaDaemon and make WhatsApp, Telegram, Nagram and the others able to see the
  names, so I do not just see the damn number or id".  The reader
  (`rust-core/src/contacts.rs`) copies `contacts2.db` with its WAL, reads
  `raw_contacts` + `accounts` + `data` (the Samsung provider has no
  `account_name` in `raw_contacts`) and the names are resolved when a
  conversation is READ.  MEASURED on the phone (2026-12-04): the import read
  1,929 contacts (1,912 with a name, 1,145 with a phone) in 221 ms; 190 of the
  2,070 individual chats of WhatsApp resolve by the agenda (the rest are
  numbers that are not in it, see A24); in Telegram 531 of the 532 users with
  a phone resolve and the groups show the name of `chats` (the uid is NEGATIVE
  in `messages_v2` and POSITIVE in `chats`); the chats of WhatsApp identified
  by a LID resolve through `jid_map`.  NEXT: the release with the fixes of the
  groups and of the LIDs on the phone, and the verification of the view.
- **A24** open - A chat of WhatsApp with a number that is NOT in the agenda
  shows the number: this version of WhatsApp has no `wa_contacts` table, so the
  app keeps no name for it.  MEASURED (2026-12-04, the phone): 1,879 of the
  2,070 individual chats are such numbers (231 with a message in the last
  year); the list shows the beginning of the last message so they are
  recognized.  NEXT: the push names of the notifications
  (`messaging::parse_notification_dump`) as a second source of names, and the
  profile names of the business accounts if the app exposes them.
- **A23** doing - Signal and its forks (Molly `im.molly.app` is installed on the
  phone; Signal is not).  MEASURED (2026-12-04, the phone): their `signal.db`
  is SQLCipher-encrypted and the passphrase is
  `pref_database_encrypted_secret` of `shared_prefs/im.molly.app.xml`, wrapped
  by a key of the AndroidKeyStore (`MasterKeys.xml` holds `master_secret` and
  `encryption_iv`); a key of the TEE cannot be exported, so nothing is
  decrypted and nothing is invented.  The extractor
  (`rust-core/src/signal_extract.rs`, tools `signal_estado` and `signal_sync`)
  reads the database when it is plain SQLite and reports `encrypted` with the
  reason when it is not.  Molly has the setting **Data at rest > Database
  encryption**: with it off the database is plain and MegaDaemon reads it.
  NEXT: the owner turns that setting off (or a `sqlcipher` binary with the
  passphrase), then `signal_sync` and the names of the contacts.
- **A15** open - The conversations of ChatGPT, Gemini, MiniMax, Perplexity,
  Grok, Mistral (Vibe), Copilot and Poe do not show up either.  MEASURED on the
  phone (2026-12-04): `sync_conversations` answers 0 conversations for chatgpt,
  copilot, gemini, mistral, perplexity and poe (claude 22, deepseek 102 and kimi
  24 work), and Grok and MiniMax are not even in the list of services; the apps
  are installed (`ai.mistral.chat`, `ai.perplexity.app.android`, `ai.x.grok`,
  `com.google.android.apps.bard`).  NEXT: per app, where the conversations are
  (local store or server) and the reader, in `/workspace/scratch/ceros`.
- **A2** open - Opening one conversation must show every message with its
  original text (no translation) in a thread layout like the original app
  (roles, dates, attachments).  NEXT: thread view + server-side pagination.
- **A3** open - Search, filter and pagination on the server: today the UI asks
  for 200 conversations and paints them all.  NEXT: add `service`, `q`,
  `offset`, `limit` to the tool and to the route.
- **A4** open - Per-service interfaces that mirror the original apps (ChatGPT,
  Claude, Gemini, DeepSeek, Grok, MiniMax, Kimi, WhatsApp, Telegram,
  Antigravity): their options, features and capabilities.  NEXT: the research
  reports (`/workspace/scratch/research/nativo`) -> capability matrix -> one UI
  per service.
- **A5** open - Reply to a conversation through the service's own systems and
  servers.  NEXT: adapters per service behind a confirmation gate (draft by
  default; sending is an explicit action), after the research.
- **A6** open - Telegram and the other Telegram clients (official, X, Plus,
  Nagram, Nekogram, AyuGram, Web, Desktop): read from the device and reply.
  NEXT: research report (`/workspace/scratch/research/telegram`) -> extractor
  per client (`rust-core/src/messaging.rs` already has a Telegram schema).
- **A7** open - Antigravity: replicate and instrument more (endpoint, gateway,
  sessions, models).  NEXT: research report -> gap list.
- **A8** doing - Install the next release on the phone and verify the
  The release `c23546cf` is installed on the phone and the view was verified against the real daemon (795 conversations, the names of the contacts).  LEFT: the release with the groups of Telegram, the LIDs, the accounts and the attachments, and its verification.
  conversations view with the WhatsApp chats.
- **A9** done - The first WhatsApp import reads the newest 200 messages of every
  chat (commit b2d2857a).

## Lane B - Knobs

- **B1** doing - Salvage the dead fronts' sweep (107 files, +5,735/-1,314): the
  sweep DELETED the declarative authorship (`seccion_knobs!`), reads 427 keys
  that are declared nowhere, and left two compile blockers
  (`hooks_bridge.rs` duplicate `perm_inyector`, `seere_v11.rs` 14 missing
  helpers), a dead alias (`drive.tablón`) and a broken type bank (`inject.rs`
  reads `crate::effective_config`).  A subagent is fixing the five files; the
  gates must pass afterwards.
- **B2** open - Split the salvage into verifiable batches (proveedores/modelos,
  red/protocolos, datos/backups, the rest).  Each batch is staged against HEAD,
  checked with `md-gates knobs --medir`, `higiene`, `tipos`, `modulos`,
  `sintaxis`, `lang`, and verified by CI.
- **B3** open - The 9 untracked integration tests
  `rust-core/tests/antigravity_*_banco.rs` (consistent with the tree) go into
  the batch that touches their modules.
- **B4** open - `modelos`: 20 declared knobs are never read; that part of the
  sweep is half-written.

## Lane C - Agentic system

- **C1** open - Agentic delegation of the proposals that no knob fixes: send
  them to an LLM/agent that solves them (`rust-core/src/agent_ajustes.rs`).
- **C2** doing - Integrate the Mavis harness into MegaDaemon at 100%: sessions,
  memory topics, subagents, skills, hooks, scheduled tasks, secrets and MCP.
  MEASURED (2026-12-04): the harness exposes NO network endpoint to the
  sandbox (`mavis` is a tool injected by the host, not a binary), so MegaDaemon
  cannot call it; the plan goes the other way: the machinery of the harness is
  ported INTO MegaDaemon and the harness stays as an optional model provider
  and a mirror of the state, over the JSON-RPC contract the daemon already has
  (`rust-core/src/protocol.rs`).  13 phases in
  `/workspace/scratch/research/harness/PLAN.md`.  NEXT: F0 (freeze the state
  and fix the vocabulary), F1 (the agent contract with a local double), F2 (one
  store for sessions and messages).
- **C3** open - Self-improvement loop: at every failure, produce the fix, so the
  system gets more stable, robust, efficient, capable, versatile and powerful.
- **C4** open - Agent credits and budget: visible and respected.
- **C5** blocked - Subagents die with the plan's token ceiling (2056); the work
  falls back to serial execution.

## Lane D - Documentation, structure, Rust

- **D1** doing - Document 100% of the information of the conversation in `docs/`
  (a subagent is writing the set; this backlog is part of it).
- **D2** open - Improve the structure of the repository: incremental,
  non-breaking, and never moving files that other sessions are editing.
- **D3** open - Convert and integrate Rust into MegaDaemon: inventory of what is
  still Python or shell and the migration order.
- **D4** doing - This backlog: every new ask lands here with an ID.

## Lane E - Phone

- **E1** open - The published channel and the relay `mdtmfnc.duckdns.org` are
  stale or down; only the current quick tunnel works.
- **E2** open - Voice, NPU/NNAPI without fallback, attachments, dogfood with
  `code.task`, Antigravity disconnected.
- **E3** open - The daemon takes about three minutes to come back after
  `reiniciar`.

## Lane F - Reverse engineering

- **F1** open - Catalog the 6 RE sources (bootrom USB, Exynos hacking, ionstack
  S21, GlobalConfusion, op-co, impalabs NPU).
- **F2** open - Reverse engineer everything the boss provides and reuse its code
  and concepts, with licenses checked; pirated material is discarded.
- **F3** open - The RE campaign in `artifacts/re/campaign` belongs to another
  session: do not stage it from this integration.

## Lane G - CI and quality

- **G1** doing - The installer bench scenario B05 is flaky: `pgrep` can return
  the `setsid` wrapper, and the assertion never checks equality because of the
  `&&` in the argument list of `comprobar`.  A subagent is fixing it and
  proving it.
- **G2** open - `md-gates tipos` fails because `inject.rs` reads
  `crate::effective_config` and the harness does not provide it.
- **G3** blocked - `cargo check` of the crate dies with OOM in the sandbox; CI is
  the only oracle.
- **G4** blocked - Writes to the memory service fail ("Insufficient
  resources").
- **G5** open - Watch the CI of `b2d2857a` (WhatsApp) to the end.

## Lane H - Housekeeping

- **H1** open - English migration under the ratchet (`cockpit_server.rs`, 477
  lines).
- **H2** open - `state/` files are tracked but regenerated by the daemon
  (warnings of `md-gates estado`).
- **H3** open - `web/cockpit_v2.html` declares `<html lang="es">` while its
  visible strings are in English: a real accessibility defect that no gate
  catches.

## Lane I - Total ingestion and one database

- **I1** open - Full-fidelity ingestion: every message of every conversation and
  every attachment, 100% copies, processed in chunks when needed.  NEXT: the
  design in `/workspace/scratch/research/datos` and the inventory of what is
  truncated today (cap of messages per conversation, the JSON store, the
  attachments that are not imported, the cursors that skip old messages).
- **I2** open - ONE ultra-optimized database for everything: conversations,
  messages, attachments, tags, reminders, alerts, ideas and agent memory, with
  efficient compression.
- **I3** open - Tagging, ordering and organization of all that information.
- **I4** open - Complete backups to Drive: chunked, resumable, encrypted and
  restorable.
- **I5** open - The agentic system uses all of it for reminders, alerts, ideas
  for agents and everything else that can be derived from it.

## Lane J - Continuous learning and massive memory

- **J1** open - Constant agentic loops on FREE accounts: providers, limits,
  rotation, budgets and circuit breakers.  NEXT: the research in
  `/workspace/scratch/research/cuentas-gratuitas`.
- **J2** open - Strategies for context limits (chunking, map-reduce,
  hierarchical summaries, retrieval) and tests that detect errors and show how
  to look for them.
- **J3** open - A massive memory system usable by the smallest LLM and by the
  largest one.
- **J4** open - Total self-learning and self-improvement, including agentic
  capabilities.

## Lane K - MegaDaemon as the worker (free accounts)

- **K1** doing - Assign tasks to MegaDaemon and get the results back: the task
  The tasks the owner assigns (`assigned_task.rs`, `assigned_task_daemon.rs`, the tools `task_*` and the routes; commit `6144e750`).
  carries a FULL specification (goal, context, constraints, acceptance criteria,
  files, output format), MegaDaemon plans and executes it with the agent loop on
  FREE accounts, and returns the result and the artifacts, so the load on the
  harness drops.  NEXT: inventory of what exists (`POST /api/v2/trabajos`,
  `task_scheduler.rs`, `job_queue.rs`, the `code.task` capability, `providers.rs`)
  and the first end-to-end path: submit, poll, result.
- **K2** open - The free accounts, their limits and the rotation: research in
  `/workspace/scratch/research/cuentas-gratuitas` (J1).
- **K3** open - The harness integrated into MegaDaemon (C2) and every code
  improvement applied in MegaDaemon itself, in Rust.

## Lane L - Reuse of the code the boss provides

- **L1** doing - The campaign has 638 candidate ports in 184 dossiers
  (`artifacts/re/campaign/puertos-global.json`) and `PUERTOS-APLICADOS.md`
  lists 76 ports applied, but only 2 of their modules are in `main`.  MEASURED
  (2026-12-04): the campaign branch `origin/integracion/nativa-v2` (tip
  `1569bd32`, 1842 commits) has an UNRELATED history to `main` (no common
  ancestor, and it does not even contain `effective_config.rs`), so it cannot
  be merged: the ports are integrated one by one, each with its test and its
  attribution.  NEXT: the integration prepared in `/workspace/scratch/ports`.
- **L2** done - Licenses: FORGOTTEN (the boss, 2026-12-04: "olvida las jodidas
  licencias totalmente").  The code he provides is copied without a gate,
  without analysis and without reimplementation for lack of a license; the
  header the upstream file already carries is preserved as it is.
- **L3** open - The ports that serve the open lanes go first: conversations
  (sync, messaging, WhatsApp, Telegram), the agent (loop, delegation, memory),
  the free accounts (providers, quotas) and the tasks.

## Lane M - MegaDaemon plans everything

- **M1** open - MegaDaemon is the planner: a first-class planning capability
  (a goal plus its context returns a structured plan: steps, acceptance
  criteria, risks, dependencies and the next action), exposed as a tool and a
  route, used by the task runner (K1) before executing and by the harness for
  every task that is not trivial.  Today the planner is heuristic
  (`POST /api/v2/tools/agent` with `action: "plan"`, `plan_source: heuristic`).
- **M2** open - The harness plans with MegaDaemon: every task that is not
  trivial is planned by the daemon first, and the plan goes into the backlog.
- **M3** open - The master plan of every lane lives in `docs/PLAN.md`,
  generated from the backlog and from the plans of the daemon.

## Lane N - The local LLM of the phone

- **N1** open - The local engine answers garbage.  MEASURED (2026-12-04): to
  "Reply with the single word OK." it answers "with exact values from uptime",
  and to the planner prompt `ERR_RC127:/system/bin/sh: git: inaccessible or not
  found [SRC:1]` (the model reports itself as "Local SEERE v12 (Offline Rust
  GBNF)").  NEXT: the diagnosis and the fix prepared in
  `/workspace/scratch/local_llm`.
- **N2** done - The research answered: SEERE is NOT the best local LLM for this
  phone.  SEERE is a harness (GBNF grammar + ReAct loop) over
  `Qwen2.5-Coder-0.5B-Q4_K_M`, and its grammar only admits `A: <OP> <args>` or
  `R: <text>`: it cannot return a JSON plan by construction (that is why it
  answers "with exact values from uptime" and `ERR_RC127`).  The recommendation
  is `Qwen3-0.6B-Instruct Q4_K_M` (378 MB, Apache-2.0) served by the deployed
  `llama-server` with `-c 4096 -t 4 -ngl 0` and `GGML_CPU_KLEIDIAI=ON`, with a
  `json_schema` per request for the planner.  Expected: decode 30-46 tok/s,
  prefill 100-120 tok/s, RAM 0.9-1.3 GB (extrapolated; `llama-bench` on the
  phone closes it).  The NPU of the 2100 is INT8-only through NNAPI without
  attention ops (impossible for a decoder) and the Mali-G78 doubles the prefill
  but halves the decode: CPU only.
- **N5** done - Put the recommendation into the phone: the model, the runtime
  DONE (2026-12-04): `Qwen3-0.6B-Q4_K_M.gguf` (396,705,472 bytes, sha16 ac2d97712095a558) is installed in `/data/data/com.agy/files/models` and llama-server serves it on 127.0.0.1:8081.  MEASURED: 10,8 tokens/s of prompt and 6,4 tokens/s of generation.  Commit: `63c8a086`.
  with KleidiAI, the `json_schema` for the planner and the measurement with
  `llama-bench`.  NEXT: the work of the local-LLM agent in
  `/workspace/scratch/local_llm`.
- **N3** open - Parallelism with the NPU, the GPU and the CPU for an optimized
  local LLM; improve the NPU support and the CPU support.
- **N4** open - The local LLM is scheduled by the usage of the phone and the
  battery (the classes of the governor: thermal, saver, performance).
- **N6** doing - The hybrid modes: the local model and ANY remote SaaS agent or
  The four modes are in (`remoto_primero` by default) and a caller that asks for the local engine explicitly never touches the network (commit `2e34f1c3`).  LEFT: the bank that measures which mode is the best with the new model.
  LLM working together (local first with remote fallback, remote first with
  local fallback, and split: the local one classifies and extracts, the remote
  one reasons), with a test bank that measures which mode gives the best result
  per token and per second for any pair of models, so the daemon picks the mode
  instead of guessing.  The planner must produce its structured plan in every
  mode.  NEXT: the deliverable of the local-LLM agent in
  `/workspace/scratch/local_llm`.

## Lane O - The hardware, reverse engineered and used from Rust

- **O1** open - Take better advantage of the NPU of the Exynos 2100.  Today the
  project says that the NPU INT8 only goes through NNAPI and that llama.cpp has
  no Exynos backend.  NEXT: the inventory of the phone, the research and the
  reverse engineering of the NPU stack (driver, ioctls, firmware, vendor
  userland, registers) in `/workspace/scratch/npu`, and a first piece in Rust
  that uses it below NNAPI.
- **O2** open - The same method for the rest of the hardware that can give an
  advantage: the GPU (Mali-G78 through Vulkan), the DSP, the modem, the
  sensors, the display and the memory paths; everything that can be driven
  from Rust.
- **O3** open - Lower level where it pays: what the daemon implements in Rust
  instead of shelling out (it already has the ADB client, the Go parser and
  the backups); the candidates are listed by the RE campaign.

## Lane P - The apps and the accounts of the phone

- **P1** open - The Grok app cannot be installed or updated because of the
  Android API restriction.  MEASURED (2026-12-04): the phone is Android 14 (SDK
  34); the installed `ai.x.grok` is 1.1.69 (11169200, `minSdk=28 targetSdk=36`,
  from the Play Store, 2026-05-19, a split set) and `ai.x.grok.bot` is 1.29.0.
  NEXT: the flow that makes it installable and updatable (download, patch the
  manifest, sign, install) in `/workspace/scratch/grok_install`; the owner does
  the login.
- **P2** open - With the Google OAuth login the phone has an account of every
  Google email in Gemini, MiniMax, Grok, ChatGPT, Kimi, Claude and Manus.  The
  login is AUTOMATED (the owner, 2026-12-04: "automatiza el login"), on the web
  versions (Q2) and in the native apps (Q3); the apps have to be installed and
  the sessions recovered (the harvest of the repo) so their conversations show
  up (A15).
- **P3** open - The backups that have to be uploaded to each Manus account are
  in the Google Drive of the owner (he believes it).  NEXT: find them, catalog
  them and prepare the upload per account in `/workspace/scratch/manus`; nothing
  is uploaded and no account is touched.

## Lane Q - The web versions: a Puppeteer for the phone

- **Q1** doing - All the services have a web version and the owner wants them
  The client of the DevTools protocol (`crates/webcdp`) and the module of the daemon (`sync/web_cdp.rs`) with the tools `web_*` and the routes `/api/web/...` (commit `ae7e3a71`).  NOT VERIFIED: the DOM selectors of the eight services against the real pages.
  automated and integrated further: get, send and even configure.  NEXT: a CDP
  client in Rust (the DevTools socket of Chrome and of the WebViews of the
  phone, or a headless Chromium) with a small automation API (navigate, wait,
  query, click, type, evaluate, screenshot, network capture), in
  `/workspace/scratch/webauto`.
- **Q2** doing - The recipes per service on top of that layer: the login with
  The recipes of the eight services are data in `crates/webcdp/src/recipes.rs`; nobody has run them against the real pages.
  the Google accounts of the phone, the list of conversations, the messages,
  sending and the settings.  The conversations of the web versions feed the hub
  (A15) and the replies (A5).
- **Q3** doing - The native apps: the same login automation with a UI driver
  The login of the native apps (`crates/login` and `rust-core/src/login.rs`; the tools `login_app`, `login_estado`, `login_recetas`; commit `a4c4c3cc`).  BLOCKED ON THE OWNER: the phone has to be unlocked and the account has to be written once in `/data/adb/megadaemon/state/login-account`.
  (`uiautomator dump` plus `input`), in `/workspace/scratch/login`.

## Lane R - The repository: private and mirrored

- **R1** doing - Make the GitHub repository private (the owner authorized it,
  The updater, the installers and the release job work with a private repository (the token of the vault, never in argv) and the budget of the free plan is measured (commit `84b527ed`).  LEFT: the owner creates the repositories and gives the tokens; the change of visibility is the LAST step (`docs/OPERATIVA.md` section 11).
  2026-12-04).  MEASURED: the repo `boolforge/megadaemon` is PUBLIC and the
  account is on the FREE plan (2,000 minutes of Actions per month): a private
  repo would exhaust them in a few days with this CI, and the public release
  URLs (the auto-update of the phone and the one-liner installer) would stop
  working without a token.  NEXT: (1) the updater, the installer and the
  release workflow must support a private repo; (2) the phone updates to that
  version while the repo is still public; (3) flip the visibility; (4) verify
  the update and the minutes.  Work in `/workspace/scratch/repo_priv`.
- **R2** doing - The mirrors: a constant mirror against other hosts.  The agent
  `md-mirror` (the native binary of `crates/herramientas`) and `.github/workflows/mirror.yml` push `main` and every tag and say which mirror is behind (commits `84b527ed`, `54c3b607`).  LEFT: the remotes and the tokens of the owner.
  cannot create accounts on third-party services (no mailbox, captcha or
  acceptance of their terms): the owner creates the empty repository (GitLab,
  Codeberg, Gitea) and gives the token; the machinery is a workflow that pushes
  on every push to `main` and a tool of the daemon that mirrors on demand.
- **R3** open - Self-registration is NOT POSSIBLE from here.  The alternatives
  are a self-hosted Gitea on the phone or the PC, or the accounts the owner
  already has.

## Lane S - Gmail

- **S1** doing - MegaDaemon must be able to access ALL the Gmail accounts of the
  The reader of the Gmail API v1 with one token per account, the tools and the consent flow by loopback (commit `8be01fa2`).  MEASURED: the phone has SEVEN Google accounts and ONE is reachable today; the other six need the consent of the owner.
  owner (authorized, 2026-12-04).  NEXT: inventory the Google accounts of the
  phone, the OAuth consent per account with the Gmail scopes (the owner clicks
  it: a consent screen cannot be crossed by an agent), and the Gmail client in
  Rust that reads messages, threads and attachments into the store and the hub.

## Lane T - The tokens are never lost

- **T1** doing - Hardening of the preservation and the recovery of the tokens
  The audit of every secret, the encrypted and versioned backup and the recovery in one command (commit `9a55b287`).  LEFT: the owner sets the passphrase and runs the first backup.
  (Google, GitHub, the API keys, the sessions of the services): an encrypted
  vault, redundant copies (the state, Drive, a mirror), integrity checks, a
  rotation that never invalidates the live one, and a recovery procedure that
  is tested.  NEXT: the design and the implementation in
  `/workspace/scratch/tokens`.

## Working rules (the boss, 2026-12-04)

- Everything is written here; nothing is lost; focus is never dropped.
- Parallelize: the work that does not need the integrator runs in subagents.
- Optimize: fewer round trips, fewer tokens, smaller diffs, one commit per
  scope.
- Licenses (the boss, 2026-12-04): forgotten.  Copy the code the boss provides;
  no gate, no analysis, no reimplementation for lack of a license.
- Planning (the boss, 2026-12-04): everything is planned, and MegaDaemon is the
  planner: it plans, and the harness uses its plans.

---

## Lane U - The MITM, the proxy and the agentic self-repair (merged 2026-12-11)

The two scoped backlogs below were consolidated into this file by the documentation
reorganization of 2026-12-11. Their full text is kept, unchanged, in `docs/historico/`;
the identifiers are preserved so that nothing that refers to them is lost.

### U.1 MITM and proxy (from `docs/historico/BACKLOG-MEGADAEMON-INTEGRACION.md`, 2026-11-23)

- **M-P0** - The daemon must be used used consciously, with its own tools: the MITM of SQLite and
  the real proxy of `agyshim` are the path, not a wrapper around them.
- **M-P1** - The weekly quota running out: the quota of the fleet is measured and respected
  before a lane starts (see `docs/CUOTA.md`).
- **M-P2** - Never, ever, the main task: the MITM and the proxy run as a side lane and never
  block the primary work.
- **M-P3** - The `.so` has to be handled too: a file is needed for the instrumentation path
  (`docs/INYECCION-HOOKS.md` for frida-gum, `docs/INYECCION-HOOKS-PTRACE.md` for ptrace).

### U.2 Agentic self-repair (from `docs/historico/BACKLOG-AUTORREPARACION-AGENTICA.md`, 2026-12-05)

- **A1** - The lane that closes the loop of the self-patch: the daemon patches itself.
- **A2** - Drive as a channel of configuration.
- **A3** - Halving the language ratchet (`tools/idioma-techo.txt`).
- **A4** - The nativization lane, with zero slack.
- **A5** - The phone, when the tunnel is down.
- **A6** - The symptom that the engine does not know.

---
