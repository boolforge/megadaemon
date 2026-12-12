# Inventory: `deploy/`, `dist/`, `re_pipeline/`, `plugins/`, `lto-decomp/`


> **What this is:** The inventory of deploy/, dist/, re_pipeline/, plugins/ and lto-decomp/, with every number counted.
> **Who should read it:** an engineer who changes the daemon and needs to know what it will break.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

MEASURED 2026-12-01 (on `integracion/nativa-v2` @ `1596898`).  Every number
below is counted, not estimated.

## 0) The short version

* The conversion of `deploy/` to Rust is **already planned and tracked** in
  this repo: `tools/nativo-allowlist.txt` is the ledger (117 entries) and
  `tools/check-nativo.sh` is the ratchet that does not let the shell grow
  (it is wired into the CI).  **74 entries are "pendiente"** (product: they
  have to become native) and **43 are "queda"** (irreducible: port gates,
  Magisk modules, test banks, CI infrastructure).
* **The Magisk scripts must STAY shell.**  Magisk runs them at boot with
  `ash`, in `post-fs-data`/`service`, *before* the daemon or any binary of
  ours exists: there is nothing to execute and no reliable place to build
  one.  The ledger already says so ("MODULO MAGISK: Magisk ejecuta estos
  guiones en el boot (irreducible); su logica se nativiza DENTRO"), and this
  audit agrees with it.  What is nativized is the logic *behind* them (the
  daemon), and the script becomes a thin launcher.
* **Most of the Rust counterparts already exist** (`rust-core/src/mobile/*`,
  `rescate.rs`, `doctor.rs`, `cockpit_doctor.rs`, ...).  The missing step is
  not "write it in Rust" but "**retire the shell**": delete the `.sh` and
  drop its line from the allowlist, so the ratchet moves.
* `plugins/` and `re_pipeline/` are **Python that is already called by the
  daemon** (`app_intel.rs`, `plugin_data.rs`, `mcp_ext.rs`,
  `re_decompilers.rs`, `cockpit_server.rs`, `movil/antigravity.rs`): they
  are NOT orphaned, but they are the biggest Python surface left outside
  `tools/`.

## 1) `deploy/` (48 tracked files, ~12.000 lines of shell)

The heaviest ones (lines):

| file | lines | state |
|---|---|---|
| `megadaemon-oneliner.sh` | 2606 | pendiente (not in the ledger yet: it is the "one-liner" the boss runs) |
| `99-megadaemon.sh` | 1927 | pendiente (Magisk `service.d`: it starts the daemon) |
| `md-rescate.sh` | 1580 | pendiente (Rust counterpart: `rust-core/src/rescate.rs`) |
| `instalador-megadaemon.sh` | 802 | pendiente (Rust: `movil/instalador.rs`, `movil/instalar.rs`) |
| `tunnel-watchdog.sh` | 528 | pendiente |
| `phone-recover.sh` | 497 | pendiente |
| `98-cloudflared.sh` | 460 | pendiente (Magisk `service.d`) |
| `97-megadaemon-keeper.sh` | 422 | pendiente (Rust: `movil/keeper.rs`) |
| `fix-movil.sh` | 403 | pendiente (Rust: `movil/fix.rs`, `movil/repair_environment.rs`) |
| `install-phone.sh` | 379 | pendiente |
| `relay-pc.sh` | 304 | pendiente |
| `phone-recover-from-pc.sh` | 291 | pendiente |
| `phone_finalize.sh` | 261 | pendiente |
| `antigravity-task-runner.sh` | 255 | pendiente |
| `md-doctor.sh` | 250 | pendiente (Rust: `doctor.rs`, `cockpit_doctor.rs`) |
| `bootstrap_megadaemon.sh` | 239 | pendiente (Rust: `movil/bootstrap.rs`) |
| `antigravity-task-supervisor.sh` | 229 | pendiente |
| `backup_phone.sh` | 192 | pendiente |
| `migrate_to_un1ca.sh` | 190 | pendiente |
| `mdo.sh` | 185 | pendiente |
| `auto-update.sh` | 169 | pendiente (Rust: `movil/auto_update.rs`) |
| `bootstrap-movil.sh` | 145 | pendiente (Rust: `movil/bootstrap.rs`) |
| `rom_migrate.sh` | 329 | pendiente |
| `megadaemon-connect.sh` | 92 | pendiente |
| `91-adb-tcp.sh` | 89 | pendiente (Rust: `movil/adb.rs`) |
| `install_pending_arm64.sh` | 77 | pendiente |
| `deploy-arm64.sh` | 112 | pendiente |
| `drive_stream_acceptance.sh` | 105 | pendiente |
| `phone_push_arm64.sh` | 101 | pendiente |
| `build-arm64.sh` | 44 | pendiente |
| `patch_csc_recording.sh` | 36 | pendiente |
| `repatch_csc_disclaimer.sh` | 11 | pendiente |
| `fix-entorno.sh` | 13 | pendiente |
| `magisk-mitm-sqlite/*.sh` (5) | 480 | **queda**: Magisk module |
| `magisk_csc_recording/post-fs-data.sh` | 44 | **queda**: Magisk module |
| `96-megadaemon-cuidado.sh` | 180 | **queda**: Magisk `service.d` + HTTPS (curl) |
| `web_bridge.py`, `antigravity-tasks.py`, `patch_csc_value.py` | 699 | Python (ceiling `deploy|699`) |

**The rule for the Magisk ones** (the boss asked for "perfect" here):
`customize.sh`, `post-fs-data.sh`, `service.sh` and `uninstall.sh` are
executed by **Magisk itself**, in the boot, with `ash`, as root, before
anything of ours runs.  A Rust binary cannot be there (it is not built yet
and it cannot be built in the boot path).  Therefore:
* they stay POSIX `sh`, and they are **catalogued and justified** in the
  allowlist (that is what "queda" means);
* their logic is nativized INSIDE the daemon (the Rust side is
  `rust-core/src/mobile/*` and `magisk_module.rs`), and the shell shrinks to
  a launcher that calls the daemon;
* they must keep the contract Magisk needs: `#!/system/bin/sh`, exit code 0,
  no `set -u` that breaks on an unset variable of the environment, and a
  `log()` that writes to `/data/adb/magisk` (Magisk reads it).

## 2) `dist/` (7 files; 5 tracked)

| file | size | what it is |
|---|---|---|
| `megadaemon-core-arm64` | 10.531.152 B | the ARM64 daemon (the published artifact) |
| `megadaemon-core-arm64.sha256` | 101 B | its checksum |
| `megadaemon-core-android-arm64.sha256` | 101 B | the checksum of the Android build |
| `adbonly-arm64` | 879.656 B | the "ADB only" build (a smaller daemon) |
| `adbonly-arm64.sha256` | 65 B | its checksum |
| `mddoctor` | 43.224 B | **untracked**: a build output that is in the folder but not in git |
| `mddoctor.xz` | 18.520 B | **untracked**: the compressed copy of the same |

So `dist/` is the **publication folder** (binaries + checksums), not code.
Two problems worth fixing:
1. `mddoctor` and `mddoctor.xz` are build outputs sitting in a tracked
   folder: they should be either tracked on purpose (with their checksum) or
   ignored.  Right now they are in neither state.
2. The checksums are there but **nothing verifies them**: a gate that
   recomputes the sha256 of every binary in `dist/` and compares it with its
   `.sha256` would catch a corrupted or half-uploaded artifact before it is
   published.  That is a 30-line Rust binary (`crates/gates` can host it).

## 3) `re_pipeline/` (35 files, ~7.900 lines)

Python/JS/Java of the "Snatcher" pipeline.  It is NOT dead code: it is
called from `rust-core/src/cockpit_server.rs`, `movil/antigravity.rs`,
`providers.rs`, `unifier.rs` and from two integration tests.

| file | lines | what it is |
|---|---|---|
| `parasite_llm_router.py` | 1370 | the router of the parasitic LLM swarm (the biggest Python left) |
| `snatcher_vla_agent.py` | 699 | the vision-language agent |
| `snatcher_megadaemon.py` | 671 | the bridge to the daemon |
| `snatcher_mega_harness.py` | 517 | the harness |
| `snatcher_decompiler.py` | 390 | the decompiler driver |
| `snatcher_retro_instrumenter.py` | 347 | the retro instrumentation |
| `snatcher_cockpit.py` | 344 | the cockpit of the pipeline |
| `snatcher_retro_hooker.py` | 338 | the hooker |
| `snatcher_headless_driver.py` | 299 | the headless driver |
| `snatcher_weaponized_debugger.py` | 298 | the debugger |
| `snatcher_universal_symbolic_tracer.py` | 282 | the symbolic tracer |
| `generate_vla_playtest_video.py` | 275 | the video generator |
| `snatcher_minidaemon.py` | 227 | the legacy mini daemon |
| `snatcher_llm_bridge.py` | 226 | the LLM bridge |
| `snatcher_visual_agent.py` | 225 | the visual agent |
| `snatcher_headless_multiplatform_harness.py` | 209 | the multiplatform harness |
| `snatcher_heterogeneous_bench.py` | 146 | the benchmark |
| `SnatcherGhidraExtractor.java` + `SnatcherGhidraPreScript.java` | 102 | the Ghidra scripts (they are JAVA by nature: they run inside Ghidra) |
| `snatcher_frida_tracer.js` | 35 | the Frida tracer (JS by nature: Frida injects JS) |
| `snatcher_angr_analyzer.py`, `snatcher_unicorn_debugger.py`, `snatcher_re_harness.py` | 176 | small analyzers |

**What can and cannot become Rust**:
* the Python that DRIVES the daemon (bridges, harnesses, routers, agents) →
  Rust, as modules of `rust-core` (they are product code with tests);
* the `.java` of Ghidra and the `.js` of Frida → **they stay**: they run
  INSIDE another engine (Ghidra's JVM, Frida's JS VM) and that is their
  contract.  The Rust part is the driver, not the payload.

## 4) `plugins/` (3 files, 166 lines)

| file | lines | called from |
|---|---|---|
| `saturn_palette_inspector.py` | 73 | `app_intel.rs`, `plugin_data.rs`, `mcp_ext.rs`, `re_decompilers.rs` |
| `msx2_font_extractor.py` | 64 | the same |
| `scummvm_savegame_parser.py` | 29 | the same |

They are the plugins of the reverse-engineering catalog: a plugin = "here
is how you read this format".  The Rust side already has the framework
(`plugin_data.rs`, `app_intel.rs`); these three are **the last Python
plugins** and each one is small enough to port as a unit with its tests.

## 5) `lto-decomp/` (30 tracked files)

* `src/cirx_micro_rtl_v2.rs` (742) — **already Rust**.
* `tools/` — 5 Python tools (468 lines): `lint_spec.py` (251),
  `conformal.py` (48), `badges.py` (34), `overlap.py` (23), `polarity.py`
  (21), plus `run_checks.sh` (57).  These are the **tools of the analyst's
  PC**, not of the product: they check the specification of the CIRX
  decompiler.  The ceiling says `lto-decomp|409|IRREDUCIBLE: utillaje de
  descompilacion (PC del analista)`.
* `docs/`, `spec/`, `llm-kit/`, `schemas/`, `verify/` — documentation,
  the formal specification, the LLM kit and the JSON schemas.

**Recommendation**: the tools of the PC of the analyst are NOT product code
and NOT shipped on the phone; rewriting them in Rust buys nothing for the
daemon (they run on the analyst's machine, where Python is free).  The
valuable part is the SPEC (`spec/LTO-Decomp-Architecture-Specification-v3.4.md`)
and the Rust RTL (`src/cirx_micro_rtl_v2.rs`), which is already native.
If the boss wants them native anyway, the order is `lint_spec.py` (the big
one, it has the most logic) then the four small ones.

## 6) The plan (phases, each one with a commit of exact paths)

1. **Phase A (safe, mechanical)** — the scripts whose Rust counterpart
   EXISTS and is wired: verify it, delete the `.sh`, drop its line from
   `tools/nativo-allowlist.txt`.  Candidates: `md-doctor.sh`,
   `auto-update.sh`, `fix-entorno.sh`, `91-adb-tcp.sh`, `bootstrap-movil.sh`,
   `fix-movil.sh`.  The ratchet goes down with each one.
2. **Phase B (the Magisk ones, carefully)** — `96/97/98/99` shrink to a
   launcher that calls the daemon (`movil/keeper.rs`, `movil/supervisor.rs`,
   `movil/auto_update.rs`); the shell keeps the contract of Magisk.  The
   Python inside them goes away first (the shell only starts a binary).
3. **Phase C (the products)** — `instalador-megadaemon.sh` (802),
   `99-megadaemon.sh` (1927), `md-rescate.sh` (1580),
   `megadaemon-oneliner.sh` (2606): the logic goes to `rust-core/src/mobile/*`
   and the shell disappears.
4. **Phase D (the pipeline)** — `plugins/` (3 files, 166 lines) and the
   Python of `re_pipeline/` that drives the daemon.  The `.java` of Ghidra
   and the `.js` of Frida stay (they run inside their engine).
5. **Phase E (the publication)** — `dist/`: a gate that verifies the
   sha256 of every published binary, and a decision about `mddoctor`
   (tracked with its checksum, or ignored).

**RULES for every phase** (they are the rules of the repo):
* the Magisk scripts are NOT touched without the Magisk contract being
  respected (shebang, exit code, `log()` to `/data/adb/magisk`, no `set -u`);
* every conversion lands with its tests, in the SAME commit as the `pub mod`
  that declares it;
* the shell that is retired is DELETED and its line is dropped from
  `tools/nativo-allowlist.txt`: the ledger is the truth and it must not
  accumulate dead entries;
* the Python ceilings (`tools|29628`, `core|2231`, `deploy|699`,
  `plugins|166`, `lto-decomp|409`) only go DOWN.

## 7) What is in `/dist` (answered)

`/dist` is the **publication folder** of the repo: the ARM64 daemon
(10.5 MB), the "ADB only" build (880 KB), the doctor (43 KB) and the
sha256 of each.  It is NOT code and it is NOT the analyzer's corpus: it is
what gets published (CI → release → auto-update on the phone).  The only
thing missing there is a verification step (the checksums are written but
never checked).

## 8) The corpus of `core/` (Python, 14 files, 2.231 lines)

Not part of this inventory but measured in the same pass, because it is the
same question: the Rust counterparts EXIST and are declared in `lib.rs`
(`entropy`, `freezer`, `pointers`, `rom_locator`, `snapshot`, `supervisor`,
`plugin_data`), but the `.py` twins do NOT delegate to them (`usa-rust=0`):
they are parallel reimplementations and nothing in `deploy/`, `tools/` or the
CI calls them ⇒ **dead code under the `core|2231` ceiling**.
`core/megadaemon.py` (671) and `core/minidaemon.py` are the legacy Python
daemon, already superseded by the Rust one.
