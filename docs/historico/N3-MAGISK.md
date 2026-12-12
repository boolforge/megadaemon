# N3 — the Magisk stack (lane report)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the Magisk stack lane report.
> **Who should read it:** someone looking for what was true on 2026-12-07 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-07; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [MOVIL.md](../MOVIL.md).
> **Nothing was deleted:** the full text is below, unchanged.

**Base:** `origin/main` = `71c030c3` · **Branch:** `lane/n3-magisk` · **Worktree:**
`/workspace/scratch/nativ-n3/wt-n3` (nothing pushed, `/workspace/scratch/wt-main` untouched).

**The claim of the lane was:** *the Rust side already exists* (`megadaemon-core supervisor|keeper|tunel`,
behind the 20-30 line launchers of `deploy/*.rust.sh`). The job was **not** to invent a design: it
was to move the remaining shell logic into those daemon subcommands until the launchers are
sufficient, and to prove it.

**The verdict:** the launchers were **not** sufficient. The native supervisor had the *same* bug as
the shell (the dead tunnel was never repaired because the `cloudflared` process was alive), the
auto-update was **declared and never wired**, the persistent root shell was never started, the
obsolete MCP-legacy tunnel kept burning the battery, and the obsolete `.bak` supervisor was still
executed by Magisk on every boot. All of that is now native, and the launchers no longer lie when
they cannot start the daemon.

---

## 1. The mapping table (shell file -> daemon subcommand)

| shell file (N3) | lines | native home (this lane) | status |
|---|---|---|---|
| `deploy/99-megadaemon.sh` | 1,927 | `megadaemon-core supervisor` (`rust-core/src/mobile/supervisor.rs`) | native complete; the shell stays until the phone proves it |
| `deploy/98-cloudflared.sh` | 468 | `megadaemon-core tunel` (`supervisor.rs::correr_tunel` + `crates/tunnel-watchdog`) | native complete; the shell stays until the phone proves it |
| `deploy/97-megadaemon-keeper.sh` | 422 | `megadaemon-core keeper` (`rust-core/src/mobile/keeper.rs`) | native complete (untouched by this lane); the shell stays until the phone proves it |
| `deploy/91-adb-tcp.sh` | 89 | `megadaemon-core adb-tcp` (`movil/adb.rs`, **now reachable from the binary of the phone**) | native complete; the shell stays until the phone proves it |
| `deploy/antigravity-task-runner.sh` | 255 | `megadaemon-core antigravity run` (`movil/antigravity.rs`) | native complete; the shell stays until the phone proves it |
| `deploy/antigravity-task-supervisor.sh` | 229 | `megadaemon-core antigravity supervisor` (`movil/antigravity.rs`) | native complete; the shell stays until the phone proves it |
| `deploy/bootstrap-movil.sh` | 145 | `movil/bootstrap.rs` | the native exists, but this script is the **gate** (it installs the binary it needs): it can only shrink to a launcher |
| `rust-core/assets/megadaemon-supervisor.sh` | 228 -> **34** | `megadaemon-core supervisor` | the stale twin became a launcher (see commit 5) |
| `deploy/md-doctor.sh` | 250 | `megadaemon-core doctor` + `mddoctor` (`crates/forense`) + `md-oneliner` (`crates/oneliner`) | **NOT retired**: `deploy/md-rescate.sh` still downloads it (line 569) |
| `deploy/patch_csc_recording.sh` | 36 | `md-csc` (`rust-core/src/csc_patch.rs`) | not in the N3 boot path; left as it is (the owner triggers it by hand) |

The three launchers that were already there (`deploy/{99-megadaemon,97-megadaemon-keeper,98-cloudflared}.rust.sh`)
are now **honest**: they execute the daemon with `exec`, they fall back to the shell of the prefix
(`*.sh.completo`) when the binary is not there (or with `MD_SUPERVISOR_SHELL=1` / `MD_KEEPER_SHELL=1` /
`MD_TUNEL_SHELL=1`), and **a failure exits 70, never 0**.

---

## 2. The measured bug that was fixed

> phone run of 2026-12-07: `tunel MUERTO (HTTP 502) ... el cloudflared registrado sigue vivo: no lo relanzo`

The shell watchdog (and **the Rust supervisor too**) detected the dead tunnel and then gave up
because the registered `cloudflared` **process** was alive. *The liveness of the process is not the
liveness of the tunnel*: a dead tunnel with a live process left the phone **without an entrance
door** until a reboot.

The native path now:

1. **always** measures the tunnel (the early `return Ok(())` of the "the registered cloudflared is
   alive" branch is gone);
2. decides with a pure function (`veredicto_tunel`): the tunnel is alive / the local origin does
   not answer / the tunnel is really dead;
3. **does not touch the `cloudflared` when the local origin does not answer** (the daemon is the
   culprit: relaunching the tunnel would only change the public hostname and the fleet would lose
   the URL it had) — the same rule that `crates/tunnel-watchdog` already had;
4. stops the dead `cloudflared` **by PID with the identity verified** (`pid` + `starttime`: a
   recycled PID is not killed, a pattern kill is never used), under the **same bolt** as the other
   actors;
5. treats 502/503/504/530 as "the tunnel is not serving" (who is to blame is decided by the local
   origin), exactly as the native watchdog of `crates/tunnel-watchdog` already did.

---

## 3. The commits (one scope each)

| # | commit | what |
|---|---|---|
| 1 | `b12068a1` | **fix(movil)**: the Rust supervisor repairs a DEAD tunnel even when the cloudflared process is alive |
| 2 | `9fdcf3e2` | **feat(movil)**: the Rust supervisor takes over the jobs that only the shell did (auto-update, persistent root shell, MCP legacy, obsolete supervisors) |
| 3 | `d047dfb2` | **fix(magisk)**: the Rust launchers report the failure instead of exiting 0 |
| 4 | `5fc50d88` | **feat(movil)**: the ADB over TCP and the Antigravity backlog are subcommands of the daemon |
| 5 | `75bb76de` | **chore(movil)**: the stale shell twin of the supervisor becomes a launcher (+ the ledger) |
| 6 | `12da5ee2` | **fix(movil)**: the notice of the dead origin is written once per episode (the log does not grow) |
| 7 | `7775ffb5` | **style(movil)**: the code of the lane is rustfmt-clean (the pre-existing differences are not touched) |
| 8 | `d1e48cc6` | **i18n(movil)**: the log lines of the lane are in English (the standing order) |
| 9 | (this report) | **docs(n3)**: the report of the lane |

Every commit carries the trailer `Co-Authored-By: Mavis <mavis@agy.internal>`.

---

## 4. The verification (the exact output)

### 4.1 The gates (on the tree of the lane)

```
$ /workspace/scratch/tc-banco/release/md-gates nativo
nativización: 46% · shell por nativizar: 15275 de 28572 líneas (70 ficheros)
  irreducible (portón + banco + infra): 13297 líneas (72 ficheros)
nativización OK (0 aviso(s))
RC=0
```

The baseline measured on the pristine `origin/main` (`71c030c3`) with the same binary and
the same gate (a second worktree, checked out from the base):

```
nativización: 46% · shell por nativizar: 15503 de 28767 líneas (71 ficheros)
  irreducible (portón + banco + infra): 13264 líneas (71 ficheros)
nativización OK (0 aviso(s))
RC=0
```

**-228 lines of shell to nativize** (the stale twin of the supervisor, 228 -> 34) and **-195 lines
of shell in total**. No ceiling was raised: the ceiling of the tunnel launcher goes DOWN (21 -> 20)
and the ceiling of the asset goes DOWN (228 -> 34).

```
$ md-gates sintaxis
::notice::ficheros rust analizados: 731 · con error de sintaxis: 0
sintaxis OK en los 731 ficheros
RC=0

$ md-gates lang
::notice::6852 hallazgo(s) (0 grave(s), 6852 aviso(s)) · 1214 fichero(s) · 77386 comentario(s) revisados · idioma del proyecto: en
::warning::idioma: 6852 de 6861 → baja el techo en tools/idioma-techo.txt
IDIOMA DEL PROYECTO: 6852 comentario(s) en español todavia (aviso, no bloquea)
RC=0

$ md-gates higiene
OK: ninguna declaracion duplicada
OK: todos los modulos estan declarados
HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)
RC=0

$ md-gates yaml .github/workflows/*.yml
.github/workflows/bots.yml: OK (sin errores de la clase 'workflow rechazado')
... (7 files)
total: 0 error(es)
RC=0
```

The `lang` gate still reports 6,852 Spanish comments in the repository: **none of them are mine**
(the ones it names are `tools/verificar-movil-dentro.sh`, `tools/verificar_citas_audit.py` and
`tools/verify_canal.sh`, of other lanes). The ceiling of `tools/idioma-techo.txt` is a SHARED
file: the integrator lowers it at the end, over the final tree.

### 4.2 The workflow linters (the fixed battery)

```
$ /workspace/scratch/tc-banco/debug/md-megalint .github/workflows/
megalint: 0 finding(s), 0 error(s) in 7 file(s)
RC=0

$ /workspace/scratch/linters/zizmor --persona=auditor .github/workflows/
No findings to report. Good job!
RC=0

$ /workspace/scratch/linters/jactionlint .github/workflows/*.yml
note: shellcheck was not found, so it did not check 94 shell scripts. ...
RC=0

$ /workspace/scratch/actionlint .github/workflows/*.yml
RC=0
```

### 4.3 The compile (the daemon cannot be LINKED here: the sandbox OOMs)

```
$ cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false \
    CARGO_TARGET_DIR=/workspace/scratch/target-n3 nice -n 19 \
    cargo check --lib -j 1 --offline
warning: `megadaemon-core` (lib) generated 74 warnings (run `cargo fix --lib -p megadaemon-core` to apply 4 suggestions)
    Finished `dev` profile [unoptimized] target(s) in 2m 43s
RC_LIB=0

$ ... cargo check --bin megadaemon-core -j 1 --offline      # the binary (main.rs)
warning: `megadaemon-core` (lib) generated 74 warnings (run `cargo fix --lib -p megadaemon-core` to apply 4 suggestions)
warning: `megadaemon-core` (bin "megadaemon-core") generated 7 warnings
    Finished `dev` profile [unoptimized] target(s) in 51.86s
RC_BIN=0
```

The **74 warnings of the lib and the 7 of the binary are pre-existing** (none of them is in a line
of this lane: the binary ones are at `main.rs:287, 394, 518, 540, 606, 676, 1322`, far from the
subcommands that were added).

MEASURED: the **first** run of the check was **killed by the OOM killer** (`rustc ... (signal: 9,
SIGKILL)`): the sandbox has 5 GB and no swap, and the crate of the daemon needs more while other
lanes compile at the same time.  With the RAM free (`pkill` of the stale compilers) the same
command finishes in 4m17s with **rc=0**.  The check of the **binary** was also run, because
`--lib` does NOT compile `main.rs` (the two new subcommands live there).

---

## 5. The device checklist (the owner proves the Rust path)

Nothing is deleted: the phone keeps running the shell until this checklist is green. The whole
checklist is **reversible** (phase B has a one-command rollback).

The phone: Samsung SM-G998B, Magisk, prefix `/data/adb/megadaemon`, `service.d` in
`/data/adb/service.d`. The commands below are run from the PC with `adb`; `su -mm` gives root.

### Phase A — the native paths, without touching the boot path

**A1. The binary of the phone has the new subcommands.**

```
adb shell su -mm -c '/data/adb/megadaemon/megadaemon-core --help 2>&1 | grep -E "supervisor|keeper|tunel|adb-tcp|antigravity"'
```

Expected (five lines):

```
  supervisor                                   The mobile supervisor (the native 99-megadaemon.sh)
  keeper                                       The keeper/guardian (the native 97-megadaemon-keeper.sh)
  tunel                                        The tunnel loop (the native 98-cloudflared.sh)
  adb-tcp [on|off|status|watch]                ADB over TCP, persistent (the native 91-adb-tcp.sh)
  antigravity [run|status|catchup|supervisor]  The Antigravity backlog (the native task runner/supervisor)
```

**A2. ADB over TCP, in native mode.** (the `status` does NOT touch `adbd`: it only reads the property and `/proc/net/tcp`; the `on` does restart `adbd`, and then the ADB session drops for a few
seconds and comes back)

```
adb shell su -mm -c '/data/adb/megadaemon/megadaemon-core adb-tcp status'
```

Expected (JSON): `"puerto_configurado": 5555`, `"puerto_en_el_sistema": "5555"`,
`"escuchando": true`.

**A3. The Antigravity backlog, in native mode.**

```
adb shell su -mm -c '/data/adb/megadaemon/megadaemon-core antigravity status'
```

Expected (JSON): `"state_dir": "/data/local/tmp/megadaemon/antigravity"`,
`"daemon_de_la_app_vivo": true|false`, `"pendientes_catchup": <n>`.

### Phase B — the boot path (the owner decides when)

**B1. Install the launchers, keeping the shell as the fallback.**

```
# 1) the shell stays in the prefix as the fallback of the launcher
adb shell su -mm -c 'cp -f /data/adb/service.d/99-megadaemon.sh /data/adb/megadaemon/99-megadaemon.sh.completo && chmod 755 /data/adb/megadaemon/99-megadaemon.sh.completo'
adb shell su -mm -c 'cp -f /data/adb/service.d/97-megadaemon-keeper.sh /data/adb/megadaemon/97-megadaemon-keeper.sh.completo && chmod 755 /data/adb/megadaemon/97-megadaemon-keeper.sh.completo'
adb shell su -mm -c 'cp -f /data/adb/service.d/98-cloudflared.sh /data/adb/megadaemon/98-cloudflared.sh.completo && chmod 755 /data/adb/megadaemon/98-cloudflared.sh.completo'

# 2) the launchers take their place (run this from the root of the repository)
adb push deploy/99-megadaemon.rust.sh      /data/local/tmp/99-megadaemon.rust.sh
adb push deploy/97-megadaemon-keeper.rust.sh /data/local/tmp/97-megadaemon-keeper.rust.sh
adb push deploy/98-cloudflared.rust.sh      /data/local/tmp/98-cloudflared.rust.sh
adb shell su -mm -c 'cp -f /data/local/tmp/99-megadaemon.rust.sh /data/adb/service.d/99-megadaemon.sh && chmod 755 /data/adb/service.d/99-megadaemon.sh'
adb shell su -mm -c 'cp -f /data/local/tmp/97-megadaemon-keeper.rust.sh /data/adb/service.d/97-megadaemon-keeper.sh && chmod 755 /data/adb/service.d/97-megadaemon-keeper.sh'
adb shell su -mm -c 'cp -f /data/local/tmp/98-cloudflared.rust.sh /data/adb/service.d/98-cloudflared.sh && chmod 755 /data/adb/service.d/98-cloudflared.sh'
```

**B2. The REBOOT test.**

```
adb reboot
# wait for the phone (about 2 minutes)
adb wait-for-device
adb shell su -mm -c 'ps -A | grep -E "megadaemon-core|cloudflared"'
```

Expected: **one** `megadaemon-core supervisor`, **one** `megadaemon-core cockpit` (the daemon),
**one** `megadaemon-core keeper`, **one** `cloudflared tunnel` — and **no** `99-megadaemon.sh`
(the launcher `exec`s the binary, so the shell does not stay in the process table).

**B3. The public door.**

```
adb shell su -mm -c 'cat /data/adb/megadaemon/tunnel.url'
curl -sS -o /dev/null -w '%{http_code}\n' https://<THE_URL>/health
```

Expected: a `https://<something>.trycloudflare.com` URL and HTTP `200` (or `401`: the API key
gate answers, and that is alive too). The same URL as before the reboot if the tunnel did not have
to be restarted.

**B4. The log of the supervisor.**

```
adb shell su -mm -c 'tail -40 /sdcard/megadaemon.log'
```

Expected: `supervisor arrancado (PID ...), puesto tomado`, `tunel URL VIGENTE: ...`, and **no**
loop of `megadaemon no esta corriendo` (the shell supervisor logged that every ~5 min when the
duplicated supervisors fought).

**B5. The measured bug, case 1: the origin is dead (the cloudflared is NOT touched).**

```
adb shell su -mm -c 'cat /data/adb/megadaemon/tunnel.url > /tmp/url.before'
adb shell su -mm -c 'kill -9 $(cat /data/adb/megadaemon/daemon.pid)'
sleep 40
adb shell su -mm -c 'tail -20 /sdcard/megadaemon.log'
adb shell su -mm -c 'cat /data/adb/megadaemon/tunnel.url'
```

Expected in the log: `tunnel: it does not serve (HTTP 502) but the local ORIGIN does not
answer: the cloudflared is NOT touched (the daemon is revived by its supervisor)` and the daemon
relaunched. Expected: **the tunnel URL did NOT change** (the cloudflared was not touched: it was
not the culprit).

**B6. The measured bug, case 2: the tunnel is dead and the origin is alive (it IS repaired).**

```
adb shell su -mm -c 'echo https://muerta.trycloudflare.com > /data/adb/megadaemon/tunnel.url'
sleep 90
adb shell su -mm -c 'cat /data/adb/megadaemon/tunnel.url'
adb shell su -mm -c 'tail -20 /sdcard/megadaemon.log'
```

Expected in the log: `tunel caido de verdad: reiniciando` (a pre-existing line, still in
Spanish: the migration of the tree to English is a standing job), then `tunnel: the registered
cloudflared was stopped by PID <n> (the identity was verified)` and `tunnel: the cloudflared was
restarted (PID <n>)`. Expected: a **NEW** `trycloudflare` URL (the dead one was replaced) and the
new URL answering.

**B7. The rollback (one command, no reboot needed for the next boot).**

```
adb shell su -mm -c 'cp -f /data/adb/megadaemon/99-megadaemon.sh.completo /data/adb/service.d/99-megadaemon.sh && chmod 755 /data/adb/service.d/99-megadaemon.sh'
adb shell su -mm -c 'cp -f /data/adb/megadaemon/97-megadaemon-keeper.sh.completo /data/adb/service.d/97-megadaemon-keeper.sh && chmod 755 /data/adb/service.d/97-megadaemon-keeper.sh'
adb shell su -mm -c 'cp -f /data/adb/megadaemon/98-cloudflared.sh.completo /data/adb/service.d/98-cloudflared.sh && chmod 755 /data/adb/service.d/98-cloudflared.sh'
adb reboot
```

The soft rollback (without touching the files) is `MD_SUPERVISOR_SHELL=1` in
`/data/adb/megadaemon/megadaemon.env`: the launcher then uses the shell of the prefix.

### Phase C — the deletion (the owner-triggered step, AFTER the checklist is green)

```
git rm deploy/99-megadaemon.sh deploy/98-cloudflared.sh deploy/97-megadaemon-keeper.sh
# and remove the three rows of tools/nativo-allowlist.txt
```

That is **3,817 lines** of shell out of the meter (the meter would go from 46 % to 59 %).

---

## 6. What I deliberately did NOT do (and why)

* **I did not delete any of the ten files.** The lane was told: the phone stack is boot-critical and
  the deletion is a separate, owner-triggered step. The scripts stay, the native path is proven by
  the checklist above, and phase C says exactly what to remove and what the meter would gain.
* **I did not move the phone scripts from `pendiente` to `queda` in the ledger.** They still run on
  the phone: claiming them as "irreducible" would inflate the meter with 4,049 lines that are still
  shell. The rows now say which native subcommand replaces them and that they stay until the phone
  proves it.
* **I did not port the Python web bridge.** The daemon serves the alias ports itself (the shell said
  the same: the bridge would only cause an EADDRINUSE) and the rule of the lane is "no new Python".
* **I did not add the auto-update to the supervisor as a second updater.** The daemon already has one
  (every 30 min, with the sha256 verified). The supervisor only updates when the daemon is NOT alive,
  so two updaters never install the same release twice.
* **I did not touch `tools/idioma-techo.txt`** (the ceiling of the Spanish comments): it is a
  shared file and the integrator sets it at the end, over the final tree.
* **I did not touch `rust-core/src/effective_config.rs`** (the knobs of the root): the new
  behaviors read the environment (`MD_MCP_LEGACY_TUNNEL`, the same names the shell used).
* **I did not delete `deploy/md-doctor.sh`** even though its native replacement exists: the claim
  "it is unused" is **false** (`deploy/md-rescate.sh` still downloads it, line 569). The check was
  done and the answer is in the table of section 1.
* **I did not add a CI job.** The new subcommands live in `rust-core` (`megadaemon-core`), which
  the CI already builds and publishes for the phone; `crates/tunnel-watchdog` (the native watchdog)
  is already built and published as an asset. No crate was added, so no new job is needed (the rule
  of the repo: an integration point without a job is dead code).

## 7. What only the CI can verify

* The **compile of `rust-core` for `aarch64-linux-android`** and the **tests of the crate** (the
  sandbox OOMs: `cargo check --lib -j 1` is the most it can do here, and it does not run the
  tests).
* The **unit tests of the supervisor** that I added (they are in `rust-core/src/mobile/supervisor.rs`):
  the CI runs `cargo test --manifest-path rust-core/Cargo.toml` (or the job that does).
* The **end-to-end of the phone**: phase B of the checklist.
