# The CI


> **What this is:** The workflows and jobs, what each gate does, the known reds and flakes, the sandbox limits and how a change is verified.
> **Who should read it:** whoever changes a file and has to know how the change is verified.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> The workflows and jobs, what each gate does, the known flakes, the sandbox
> limits, and how a change is verified.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) and the agent memory topics.

---

## Index of this file

1. [The workflows](#1-the-workflows)
2. [The jobs](#2-the-jobs)
3. [The gates](#3-the-gates)
4. [The known reds](#4-the-known-reds)
5. [The known flakes](#5-the-known-flakes)
6. [Sandbox limits](#6-sandbox-limits)
7. [How a change is verified](#7-how-a-change-is-verified)
8. [What is missing](#8-what-is-missing)
9. [The budget of the CI](#9-the-budget-of-the-ci)
10. [A private repository](#10-a-private-repository)
11. [The mirrors](#11-the-mirrors)

---

## 1. The workflows

| File | Name | Trigger | Size |
|---|---|---|---|
| `.github/workflows/build.yml` | `megadaemon-build` | push, pull_request, workflow_dispatch | 64,679 bytes |
| `.github/workflows/bots.yml` | `bots` | pull_request, schedule, workflow_dispatch | advisory external reviewers |
| `.github/workflows/analisis.yml` | `analisis (CodeQL + Semgrep + Trivy)` | push, pull_request, schedule, workflow_dispatch | security reports |
| `.github/workflows/canal.yml` | `canal` | workflow_dispatch + `schedule` every 20 minutes | 3,700 bytes |

`analisis.yml` now also runs on same-repository pull requests to `main`.
Fork pull requests skip the SARIF-upload jobs because their `GITHUB_TOKEN`
cannot write security events. The analysis reports are advisory; the existing
`build.yml` remains the project CI. Its stable **`megadaemon-build / quality
required`** job fails unless syntax/in-repo gates, the focused quality job, and
the full Rust-core suite all succeed. Main stays unprotected, as required by
the documented direct-push agent workflow; maintainers can make this aggregate
required if they later enable branch protection.

`build.yml` sets a concurrency group (`:25-26`):
`megadaemon-${{ github.event.pull_request.number || github.ref }}` with
`cancel-in-progress` **only for pull requests** — a push to `main` is never
canceled by a newer push.

`canal.yml` answers "where is the phone?". Its header (`:1-15`) explains
that the quick tunnel rotates the hostname on every cloudflared restart, so
the sandbox goes blind. The job probes **three sources** from an unfiltered
network (the runner):

1. the canonical relay (`https://mdtmfnc.duckdns.org/channel.json`);
2. the **Contents API** of the repo — explicitly **not** `raw`, which caches
   in a CDN;
3. the `quick` URL published by the daemon itself.

The job runs with `set -u` but **not** `set -e`, with a measured reason:
the runner uses `bash -e` and a `head` over a missing file aborted the whole
step on the first HTTP 000 (`canal.yml:36-40`).

## 2. The jobs

| Job | Name | What it does | Blocks? |
|---|---|---|---|
| `sintaxis` | sintaxis (rustfmt, sin compilar) | builds the gates and runs every static gate | yes |
| `forense` | forense nativo (crates/forense) | compiles and tests the forensics core | yes |
| `quality` | calidad (fmt + clippy + tests) | the whole quality check as ONE binary (`md-calidad`): the format, the clippy, the tests, the suite, the gates and the verdict | yes (except fmt/clippy) |
| `build-android` | build ARM64 (Android / NDK) | the ARM64 build (the **master** instance), the payload, the binary size | yes |
| `build-linux` | build Linux (`matrix.target`) | the Linux builds | yes |
| `ui-chromium` | UI (Chromium against the real daemon) | starts the daemon and drives the UI with Playwright, and uploads the screenshots | yes |
| `openrouter` | OpenRouter (the key works in the build) | checks the key from the CI secret against the real provider | yes |
| `hooks-payload-test` | tests del payload (host) | the Frida payload tests on the host | yes |
| `build-hooks-payload-glibc` | payload de hooks para GLIBC (aarch64) | the cross-compiled payload | yes |
| `release` | release (auto-actualización de las instancias) | verifies the assets (the ARM64 is **mandatory**: it is the master instance), builds the meta bundle, publishes the manifest and the release | yes |
| `re-pipeline` | el pipeline de RE (md-re-pipeline) | builds `md-re-pipeline`, detects a DEX, writes the report and the manifest line, and (with the credential of the owner) uploads the report to Google Drive | yes |
| `quality-suite` | quality-suite (the whole suite of rust-core) | runs EVERY test binary of `rust-core`; the binaries listed in `tools/ci-known-red.txt` are tolerated (they are adversarial audits that stay red while the defect exists), any other red fails the job | yes |

Line numbers of the job declarations in `.github/workflows/build.yml`
(MEASURED 2026-12-04, the quality lane, on the file with the new steps):
`sintaxis` :48, `forense` :217, `quality` :234, `build-android` :291,
`build-linux` :495, `ui-chromium` :604, `openrouter` :708,
`hooks-payload-test` :806, `build-hooks-payload-glibc` :834, `release` :920.

### 2.1 The credential of Google Drive (the pipeline of RE)

The upload of the reports of the pipeline of reverse engineering is the last
stage of `md-re-pipeline --publicar`.  It reads the credential of the owner
from the state directory (`gdrive_credentials.json`), never from the tree.

**In the CI**, the credential comes from a repository secret:

| secret | what it is |
|---|---|
| `MEGADAEMON_GDRIVE_CREDENTIAL` | the credential of `authorized_user` (the `application_default_credentials.json` of the owner) in **base64** |

Without the secret the job still proves the report and the manifest line, and
the upload is skipped: **the pipeline never fails for a missing credential**.
With it, the report of the run lands in `MegaDaemon/re` of Google Drive.

MEASURED (2026-12-16): the secret is **set** (the credential of the owner,
sealed with the public key of the repository; nothing of it lives in the tree).
It was checked against the real Drive: the refresh works, the scope is
`drive`, the root `MegaDaemon` is reachable and the folder of the publish
stage, `MegaDaemon/re`, exists with it (id `1xqpjmeMa_bpcodiNC0LQBxpS4n5TdzDr`):
the pipeline finds it instead of creating it, and the report of every run lands
there.

## 3. The gates

### 3.1 The gates crate

All the gates are **Rust** (`crates/gates/), with **zero dependencies** on
purpose: they compile in about 15 seconds and catch the mistakes the big
build would only show 15–20 minutes later (`.github/workflows/build.yml:41-48`).

`crates/gates/src/lib.rs:65-125` lists the subcommands:

| Command | What it checks |
|---|---|
| `lang` | the language: CJK characters, mojibake, the i18n catalogs, the keys the code uses |
| `estado` | the inventory and the rules of the tree (`state`, `reference`) |
| `ui-textos` | the texts the user reads must be English |
| `python` | the ratchet of Python |
| `modulos` | every module declaration resolves |
| `higiene` | nothing declared twice, nothing undeclared |
| `knobs` | how many documented knobs are really read (`KNOBS.md`) |
| `unsafe` | the ratchet of the `unsafe` |
| `nativo` | the meter and the gate of the nativization |
| `arnes` | no harness copies a module of the library |
| `tipos` | the type bank of the frontier |
| `propietario` | "document yes, copy no" (`RE.md`) |
| `ui` | the static checks of the cockpit UI |
| `sintaxis` | every `.rs` is parsed with rustfmt |
| `yaml` | the linter of the workflows |
| `lex` | what is CODE and what is TEXT |
| `self-test` | the gate tests itself |
| `medir` / `riesgo` | the meters (they do not block) |

### 3.2 The `sintaxis` job (the cheapest and the most useful)

| Step | Line | What it runs |
|---|---|---|
| build the gates | `:46-48` | `cargo build --release --offline --manifest-path crates/gates/Cargo.toml` |
| the linter of the workflows (megalint) | `:113-116` | `cargo build --release --manifest-path crates/megalint/Cargo.toml` (it needs the network: truss-core comes from crates.io) and `md-megalint .github/workflows/` — **it blocks** |
| parse every `.rs` | `:49-50` | `md-gates sintaxis` |
| the ratchets | `:56-81` | `md-gates` `tipos`, `unsafe`, `nativo`, `python`, `modulos rust-core/src`, `knobs`, `self-test` |
| the test banks | `:81-96` | `python3 tools/test_bus_orden.py`, `python3 tests/test_bootstrap_canal.py`, `md-gates propietario` |
| the language gate | `:96-111` | `md-gates ui-textos --self-test`, then `ui-textos`, then a **negative control**: a file with Spanish text must make the gate fail, or the job aborts with "the language gate does NOT detect Spanish: it is useless" |
| the meters | `:111-126` | `md-gates medir` and `md-gates riesgo` — `continue-on-error: true`, they **do not block** |
| no harness copies a module | `:126-128` | `md-gates arnes` |
| the ENNC parser tests | `:128-138` | `python3 -m unittest discover -s tests -p 'test_nnc_parse.py'` |
| the static checks of the UI v2 | `:138-145` | (see the workflow) |
| the forensics bank (C) | `:145-163` | (see the workflow) |
| the installer bank and the energy policy | `:163-173` | `tools/test-oneliner*.sh`, `tools/test-energia.sh` |
| the Drive token renewal bank | job `drive-oauth` | `cargo test` in `crates/drive-oauth` (fake Google on localhost, no network) |
| the rescue command bank | `:183-189` | `tools/test-md-rescate.sh` (fake phone and fake curl, no network) |
| the Drive tube bank | `:189-206` | `tools/drive_stream_acceptance.sh` (fake server, no network) |

Two of those steps exist because the gates themselves had to be proven to
work. The `ui-textos` negative control is the clearest example; the same
principle is stated for the `ui-chromium` job, which was once green without
validating anything (`.github/workflows/build.yml:96-99`).

### 3.3 The `quality` job

MEASURED (2026-12-04, the quality lane): the job was a SHELL orchestration
(eight steps of `run:` blocks) and now it is ONE binary: `crates/calidad`,
`md-calidad`.  The checks, the order and the blocking are the same; the
verdict and the exit code are one.

| Step | Line | Blocks? |
|---|---|---|
| build the gates (`md-gates`) | `:284-285` | — (it is the binary of the gates) |
| build the quality binary (`md-calidad`) | `:286-287` | — |
| the quality check | `:288-289` | yes (except the format and the clippy) |
| the tests of the quality binary itself | `:290-292` | yes |

What `md-calidad all` runs, in this order:

| # | Check | Command | Blocks? |
|---|---|---|---|
| 1 | the format | `cargo fmt --check` (in `rust-core/`) | **no** — "warning only" |
| 2 | the clippy | `cargo clippy --release --all-targets -- -D warnings` (in `rust-core/`) | **no** — "warning only" |
| 3 | the tests of `crates/redact` | `cargo test --manifest-path crates/redact/Cargo.toml --lib` | yes |
| 4 | the tests of `crates/webcdp` | `cargo test --manifest-path crates/webcdp/Cargo.toml --lib --tests` | yes |
| 5 | the tests of `crates/herramientas` (the native tools of the flow) | `cargo test --manifest-path crates/herramientas/Cargo.toml` | yes |
| 6 | the bank of the emergency tool of the phone (`crates/oneliner`) | `cargo test --manifest-path crates/oneliner/Cargo.toml --test banco` | yes |
| 7 | the bank of the linter of the workflows (`crates/megalint`) | `cargo test --manifest-path crates/megalint/Cargo.toml --test banco` | yes |
| 8 | the whole suite | `cargo test --release --lib --tests --no-fail-fast` (in `rust-core/`) | yes (the known reds do not) |
| 9 | the auth gate | `cargo test --release --lib api_key::` and `--test harness_policy` (clean environment) | yes |
| 10 | the hygiene gate | `md-gates` `higiene`, `yaml`, `lang --catalogo` | yes |
| 11 | the inventory | `md-gates` `estado state` and `estado reference` | yes |

The binary STOPS at the first blocking failure (the shell stopped too,
because every check was a step of the job) and it publishes the red test
binaries, the known ones and the unexpected ones.  `--no-fail-fast` runs
every check and reports all the failures.

The `quality` job carries the release overrides that fixed the OOM
(`:227-240`):

```
CARGO_PROFILE_RELEASE_LTO: "false"
CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "16"
CARGO_PROFILE_RELEASE_DEBUG: "0"
CARGO_TERM_COLOR: "never"
```

`CARGO_TERM_COLOR` matters more than it looks: with `CARGO_TERM_COLOR=always`
the log carried ANSI escapes, so the gate's `grep '^error'` and
`awk '/^test result: FAILED/'` **never matched** and the gate was useless
(memory topic `megadaemon-estado-2026-11-22`).

The clippy step is deliberately non-blocking (it is a `WARNING` in the
verdict of `md-calidad`); the same is true of `cargo fmt`.

### 3.4 The test suite

`tools/ci-suite.sh` exists because the CI used to run
`cargo test --all-targets` with `continue-on-error: true`, so **any** broken
test went unnoticed — three `agent_loop` tests had been red for a long time
contradicting the implementation, and nobody knew because the job came out
green.

MEASURED (2026-12-04, the quality lane): the script was 183 lines of shell
with a `sed`, an `awk` and a `grep`, and the parsing of the log of cargo
lived in it, where it could not be tested.  It is now a **thin wrapper**
over the Rust binary (`crates/calidad`): the parsing is in
`crates/calidad/src/cargo_log.rs` and `crates/calidad/src/suite.rs`, with
tests for every case, and the script only calls `md-calidad suite`.

The suite runs the whole suite and fails if any test binary is red **and**
is not in `tools/ci-known-red.txt`. It uses `--lib --tests` and not
`--all-targets` (the examples are not tests, and compiling them as test
harnesses only adds risk), and it runs with a **clean environment**: an
exported API key or token on the runner makes the authentication tests fail
**for the environment**, not for the code.

`CI_RELEASE=0` selects the debug profile, because the release profile takes
very long and in a 3 GB box can die of OOM.  `CI_KNOWN_RED` points at
another file with the list of the known reds.

### 3.5 The quality binary (`crates/calidad`)

The quality check is a crate of its own (`crates/calidad`, the binary
`md-calidad`), with **zero dependencies**: it builds in seconds, it needs
no network and it works on a checkout where `rust-core` has never been
compiled (the CI is the only compiler of the big crate).

| Module | What it does |
|---|---|
| `cargo_log.rs` | the parsing of the log of cargo: the ANSI escapes, the red binaries, the errors of cargo, the output of one binary |
| `known_red.rs` | the list of the known reds (`tools/ci-known-red.txt`) and the comparison |
| `runner.rs` | the runner of the commands (stdout and stderr in ONE stream: the order matters) |
| `steps.rs` | the list of the checks: the command, the directory and whether it blocks |
| `suite.rs` | the suite: the known reds, the unexpected ones and the diagnostics of a failure without an identifiable binary |
| `verdict.rs` | the verdict and the exit code |
| `check.rs` | the orchestration |

The gates are **not** a dependency and they are **not** copied: the binary
`md-gates` is invoked exactly as the CI invokes it today.  One
implementation, one set of checks, no second version to keep in sync.

| Command | What it does |
|---|---|
| `md-calidad all` | the whole quality check (the default) |
| `md-calidad suite [dir]` | only the suite of `rust-core` (what `tools/ci-suite.sh` runs) |
| `md-calidad steps` | prints the checks and their commands, without running anything |

Run it locally:

```
cargo build --release --offline --manifest-path crates/calidad/Cargo.toml
crates/calidad/target/release/md-calidad all
```

## 4. The known reds

`tools/ci-known-red.txt` lists the test binaries that are **intentionally**
red. The format is one test binary per line; anything not on the list that
fails, fails the job.

| Entry | Why it is red | When to remove it |
|---|---|---|
| `audit_adversarial_v15` | an adversarial audit: it fails while the defect it watches still exists | when the defect is fixed |
| `audit_scout_ui` | same | same |
| `audit_scout_hw` | same (includes `hw02_memory_freeze`) | same |
| `antigravity_bridge_smoke` | the unit test `parsea_las_conversaciones` of that branch fails; the comment says the fix belongs to the agent that wrote the branch | when that test passes |
| `word_fusion_lint` | comments brought by the MITM and Antigravity branches; the **executable** lint (`tools/word-fusion-lint`) is green on the repo | after a cleanup pass over those comments |

The file also records the history of the reds that were **fixed in the code**
rather than hidden (`tools/ci-known-red.txt:20-60`): the three backup reds
(`backup_profile`, `backup_raw`, `backup_stream` — including a real
production bug where `FileSink::finish()` always returned `bytes: 0` and
`chunks: 0`), and `cert_android_smoke` (the certificate deduplication was
by `id`, so the same certificate in three sources counted as three; now it
deduplicates by the SHA-256 of the DER).

## 5. The known flakes

| Flake | What happens | Handling |
|---|---|---|
| The `audit_scout_voice` suite | two reds (voice03, voice05) were consequences of the owner's decision (everything except restarting). voice03 audited the old allow-list and voice05 carried a **hand copy** of it that went stale (11 tools that do not exist). Now the real list is read from the code (`vr::allowed_tools`). | **Already fixed**: the suite is green again and is the voice's gate (`tools/ci-known-red.txt:16-20`) |
| The ANSI-colored log | `grep '^error'` never matched, so the "suite failed" verdict was never produced | fixed with `CARGO_TERM_COLOR=never` plus the removal of the ANSI in `crates/calidad/src/cargo_log.rs` (the shell used a `sed`) |
| The dirty shared index | the CI is not affected, but a **local** run of the suite can pick up another agent's staged files | the suite runs in the crate directory and reads the tree as it is |
| The clippy warnings | they never block | accepted on purpose |
| The network-dependent steps | `openrouter` and the release verification need the network | they fail loudly; there is no fake-server substitute for the OpenRouter job (unlike the Drive tube bank, which has one) |

## 6. Sandbox limits

This is the constraint that shapes every rule in
[`OPERATIVA.md`](OPERATIVA.md).

| Limit | Value | Source |
|---|---|---|
| CPU | **2** | memory topic `megadaemon-directiva-unsafe-calidad` |
| RAM | **3 GB, no swap** | same |
| `cargo check` / `build` / `test` against `rust-core` | **OOM** — rustc is killed while loading the crate | memory topics `megadaemon-directiva-unsafe-calidad` and `megadaemon-fleet-collab` |
| `cargo check` against the **gates** crate | fine: zero dependencies, about 15 s | `.github/workflows/build.yml:41-48` |
| The registry cache | all the crates are cached in `~/.cargo/registry`, so `--offline` works | memory topic `megadaemon-fleet-collab` |
| Two cargo runs at once | **never**: the lock is mandatory | same |

The measured consequence: `cargo check` against `rust-core` is not a
"slow" operation, it is a **fatal** one. The rule that follows is to
validate a new module in an **isolated crate** that includes the real file
with `#[path]`, under a global lock:

```
flock /tmp/cargo.lock -c 'CARGO_TARGET_DIR=/tmp/md-iso-target GOCACHE=/tmp/gocache-local TMPDIR=/tmp cargo test --offline --lib'
```

plus `rustfmt --edition 2021 --check <file>` for the syntax. And the honest
conclusion, stated in the memory topic: the **root has to compile the real
crate**; a sub-agent that only validated an isolated crate cannot claim
"it compiles".

## 7. How a change is verified

The order the repository itself teaches, from cheap to expensive:

1. **Syntax.** `rustfmt --edition 2021 --check <file>` — zero errors means
   the file parses. (Do **not** run `cargo fmt`: it rewrites other agents'
   files.)
2. **The static gates** (no cargo, no network, about 4 s each):
   `md-gates sintaxis`, `tipos`, `unsafe`, `nativo`, `python`,
   `modulos rust-core/src`, `knobs`, `higiene`, `arnes`, `ui-textos`,
   `propietario`, `yaml`, `self-test`.
3. **The isolated crate**: a crate in `/tmp` (or `/workspace/<something>`,
   outside the repo, so a foreign `git clean` does not delete it) with
   `#[path = "/workspace/md-root/rust-core/src/<file>.rs"]` and the same
   dependency versions as the real crate, run under `flock` with
   `--offline`.
4. **The mutation proof**: mutate the code in a **copy** and check that the
   tests fall. "A test that never fails does not count" (memory topic
   `megadaemon-campana-re-dossiers`). A mutation that breaks the
   **compilation** is a false negative: count "could not compile" as a
   failure, and mutate **values**, not names.
5. **The commit discipline**: exact paths, one commit per scope, and the
   assertion pair — every `pub mod` in the new tree has its `.rs`, and the
   diff against HEAD touches only your paths (see
   [`OPERATIVA.md`](OPERATIVA.md)).
6. **The CI verdict**: push and read the job summary. The gates publish
   their numbers in `GITHUB_STEP_SUMMARY` so nobody has to open the logs.

### 7.1 Reading the CI verdict

| Signal | Meaning |
|---|---|
| The `sintaxis` job is red | a static gate failed: the message names the gate and the file |
| The `quality` job is red on `md-calidad` | a test binary is red and is **not** in `tools/ci-known-red.txt` (the verdict says which one) |
| The `quality` job is green but `fmt`/`clippy` printed warnings | expected: those two do not block |
| The `build-android` job is red | the ARM64 (the master instance) did not build |
| The `release` job is red | no release was published: the instances will not update |

## 8. What is missing

| Gap | Detail |
|---|---|
| **Clippy does not block** | the step is a warning in the verdict of `md-calidad` (`WARNING`, it does not block), so a clippy warning never fails the job. The measured census of `unwrap` in production is a **meter**, not a gate. |
| **`cargo fmt --check` does not block** | same shape. |
| **No coverage measurement** | nothing reports how much of the daemon the suite reaches. |
| **The meters are not compared over time** | `md-gates medir` and `riesgo` publish a snapshot in the job summary; there is no trend. |
| **The isolated-crate validation is not automated** | it is a recipe in the memory, not a script in `tools/`. |
| **The `ui-chromium` job was once green without validating anything** | the fix is the negative-control pattern; the job's current assertions are **NOT VERIFIED** here. |
| **No job compiles the isolated crates** | only `rust-core` and `crates/forense` are built by the CI. |

## 9. The budget of the CI

MEASURED (2026-12-04, the private-repository lane) with the GitHub API over
the **38 last completed runs** of `megadaemon-build` (29 of them with all
the 11 jobs).  The number of billable minutes of a job is its runtime
**rounded UP to the next whole minute** (that is what GitHub charges).

| Job | billable minutes per run (mean) |
|---|---|
| `build Linux (aarch64-unknown-linux-gnu)` | 12.07 |
| `build Linux (x86_64-unknown-linux-gnu)` | 10.34 |
| `build ARM64 (Android / NDK)` | 9.55 |
| `calidad (fmt + clippy + tests)` | 8.55 |
| `sintaxis (rustfmt, sin compilar)` | 5.93 |
| `payload de hooks para GLIBC (aarch64)` | 2.03 |
| `tests del payload (host)` | 1.83 |
| `UI (Chromium contra el daemon real)` | 1.79 |
| `forense nativo (crates/forense)` | 1.00 |
| `release (auto-actualizacion de las instancias)` | 0.72 |
| `OpenRouter (la key funciona en el build)` | 0.72 |
| **a complete run** | **54.53** |

The rhythm (the same API, 800 runs): **53.33 runs a day** (15-day mean; 36
a day in the last 7 days), the median gap between two pushes to `main` is
**5.5 minutes** and the wall clock of a run is **13.7 minutes** ⇒ **71.8 %**
of the runs are **superseded** before they finish.

The free plan of a personal account (measured in the GitHub docs):

| Magnitude | Value |
|---|---|
| Minutes a month (a PRIVATE repository) | 2,000 |
| Minutes a month (a PUBLIC repository) | free |
| Concurrent jobs | 20 (public) / **2 (private)** |
| Artifact storage | 500 MB |

### 9.1 What a private repository would cost today

| Magnitude | Measured | Against the free plan |
|---|---|---|
| Minutes a month | 87,243 | **43.6x** |
| Time to exhaust the allowance | 16.5 hours | - |
| Artifact storage | 9.17 GiB (600 files) | **18.3x** |
| Wall clock of a run | 13.7 min | ~27 min (only 2 concurrent jobs) |

### 9.2 The decision table

| # | Scenario | min/run | runs/day | min/month | vs the free plan |
|---|---|---|---|---|---|
| S0 | today (the repository is public, the minutes are free) | 54.53 | 53.33 | 87,243 | 43.6x |
| S1 | `MEGADAEMON_CANCELAR_PUSHES=true` (the superseded pushes are canceled) | 54.53 | 15.04 | 24,602 | 12.3x |
| S2 | S1 + `MEGADAEMON_BUILDER` (the 3 heavy jobs on a self-hosted runner: 40.51 of the 54.53) | 14.02 | 15.04 | 6,325 | 3.2x |
| S3 | S2 + a nightly build and the PRs (4 runs a day) | 14.02 | 4.00 | 1,682 | **0.8x (it fits)** |
| S4 | everything on a self-hosted runner | 0 | 53.33 | 0 | free |

Without a self-hosted runner the free plan affords **1.2 complete runs a
day** (37 a month).  With the heavy jobs moved it affords **4.8 runs a day**.

### 9.3 The levers (all of them are repository variables)

| Variable | Effect | Where |
|---|---|---|
| `MEGADAEMON_CANCELAR_PUSHES` | `true` cancels the superseded pushes (71.8 % of them) | `.github/workflows/build.yml` (`concurrency`) |
| `MEGADAEMON_BUILDER` | `["self-hosted","linux","x64"]`: the 3 heavy jobs run on the runner of the owner and cost **0** billed minutes | `.github/workflows/build.yml` (`runs-on`) |
| `MEGADAEMON_ARTEFACTOS_DIAS` | the retention of the artifacts (they are only needed inside the run) | `.github/workflows/build.yml` (`retention-days`) |

### 9.4 The gate that watches the budget

`.github/workflows/presupuesto.yml` measures the **real** cost every night
(it asks the API for the last runs and for the storage) and **fails** when
the projection of 30 days is over the allowance of the free plan or the
storage is over 500 MB.  It builds nothing: it is one job of one minute a
day (30 minutes a month).

## 10. A private repository

MEASURED (2026-12-04, the private-repository lane): a private repository does
not serve the public URL of its releases: `releases/latest/download/*`
answers 404 to anybody without a token.  That breaks **two** things:

1. the phone, which downloads `latest.json` and the assets without a
   credential;
2. the installer, which downloads the bundle from the same place.

### 10.1 What the daemon does now

* the **vault** already carries the GitHub token (`<state_dir>/.gh_token`,
  0600, planted and verified against the API by `credenciales::github_token`);
* `credenciales::github_token_valor()` **reads** it (it was write-only);
* `self_update.rs` asks the API for the release, downloads the assets
  **with the `Authorization` header** (`Accept: application/octet-stream`,
  the API serves the assets by id) and **falls back to the public URL** when
  there is no token (a public repository keeps working with no credential);
* the token never travels in the URL, never goes to the argv and is never
  logged: the only thing that is printed about it is its `sha16`.

The same rule is in the installer (`deploy/megadaemon-oneliner.sh` and
`tools/megadaemon-movil.sh`): the token of the vault goes to a 0600 file
that `curl` reads with `-K` and `wget` with `WGETRC`, so it is never in
the argv of a process.

### 10.2 The release job

`.github/workflows/build.yml` detects the visibility of the repository and,
when it is **private**, publishes the release **through the API** (the same
API the phone uses) instead of the action.

## 11. The mirrors

`.github/workflows/mirror.yml` pushes `main` and every tag to the mirrors
the owner declares (GitLab, Codeberg, Gitea) and, every day, says which
mirror is **behind** (or **diverged**).  The token of each mirror is a
secret of the repository; it goes to a 0600 file and it is read by an
askpass script: it is never in the argv of a process nor in a log.

| Piece | What it is |
|---|---|
| `md-mirror` (in `crates/herramientas`) | the push and the check (`--push` / `--check`); it FAILS when a mirror is behind |
| `.github/workflows/mirror.yml` | the job that runs it (push on every push to `main`, on a tag and on a release; check every day) |
| the secrets | `MIRROR_GITLAB_TOKEN`, `MIRROR_CODEBERG_TOKEN`, `MIRROR_GITEA_TOKEN` |
| the variables | `MIRROR_GITLAB_URL`, `MIRROR_CODEBERG_URL`, `MIRROR_GITEA_URL` (no credential in the URL) |
