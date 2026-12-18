# Resilience of the phone: the memory pressure and the tunnel


> **What this is:** The resilience of the phone: the memory pressure and the tunnel, the five tactics, the knobs and what is broken right now.
> **Who should read it:** whoever has to install, update, recover or reach the Galaxy S21 Ultra.
> **Measured vs claimed:** MEASURED: every figure it carries was measured on the device or in the sandbox when it was written. It was not re-measured afterwards.
> **Status:** CURRENT · **Language:** English

**State of this document:** 2026-12-07.  Everything below is MEASURED or has a
`file:line` in the code.  Two builds are in play and they are **not** the same:

| Build | What it is | Where the lines of this document come from |
|---|---|---|
| `ba66dc78` | `origin/main` (the trunk, with the five fronts integrated) | every `file:line` of this document |
| `46ca044` | **the build the phone is actually running** (11 commits behind main) | every measurement of the phone |

The gap matters: the fixes of the supervisor (P0) are in `main` and **not** in the phone.

---

## 0. The state of the phone, measured

Measured on the device on 2026-12-07 (build `46ca044`, `/health` answered, root via MCP):

| What | Measured |
|---|---|
| load average | **23.86 / 26.59 / 25.93** on 8 cores; `10/6183` (running/tasks) in `/proc/loadavg` |
| `MemAvailable` | **3 530 924 kB** (3,4 GB free) — the RAM is NOT the problem |
| swap | **3 821 MB used of 4 095 MB (93,3 %)**, **274 MB free** |
| pressure level | **`critico`** — `presion_estado`: *"the swap has 280720 kB free (the minimum is 1200000 kB): the OOM killer is next"* |
| zombies | **824**, and **all of them have the same parent**: PID 22694 = `megadaemon-core supervisor` |
| daemon RSS | **433 808 kB** (`VmRSS` = `VmHWM`, 35 threads) — the peak measured before was 679 MB |
| `state/` | **8 197 754 kB** (7,8 GB), of which `attachments/` = **6 675 382 kB (6,4 GB)** in **19 738** files |
| the flapping | **4 × HTTP 502 in 95 s** through the tunnel (04:17:32, 04:17:54, 04:18:22, 04:18:51 UTC), always the same build |
| the biggest consumer | **`app.morphe.android.youtube`**: 181 threads, 537 MB RSS |
| `top` | `Tasks: 1650 total, 7 running, 824 zombie` · `800%cpu 715%user 589%sys` |

Two of these numbers contradict what was believed before the measurement:

* **The pressure is `critico` because of the SWAP, not because of the load.** The load
  (24,06) is above `carga_aviso` (12) but below `carga_critico` (30); the swap, with
  274 MB free, is below the floor the phone itself carries
  (`movil.presion_swap_minimo_kb = 1200000` in the device's own `config.json`, against the
  factory default of 300 000).
* **The local engine is not "blocked by a knob" on this phone: it is deliberately
  disabled**: `config.json` sets `movil.motor_local_binarios =
  ["/data/adb/megadaemon/sin-motor-local"]`, a path that does not exist.

---

## 1. The five tactics: what is really there

| # | Tactic | Where | Real state (evidence) |
|---|---|---|---|
| 1 | **Protect the control plane** | `presion::proteger_control_plano` (`rust-core/src/presion.rs`) | IMPLEMENTED, but it **leaks**: the protected list returned by `presion_estado` on the phone is full of **zombies** (PIDs 439, 531, 539, 586, 612, 614, 648, 742, 748, 772, 971, 1026, 1086, 1093, 1095…), because the match is by `comm` and a zombie keeps the `comm` of its parent. The control plane is being protected, task by task, on corpses. |
| 2 | **Measure and classify the pressure** | `presion::medir` / `clasificar` (`presion.rs:111`) | WORKS. Measured on the phone: level `critico`, motive **the swap**, with the thresholds of the device (see §2). The classification is pure and has tests. |
| 3 | **Relieve the pressure** | `presion::aliviar` | INEFFECTIVE **on this phone**: it kills `llama-server`/`llama-bench`/`whisper-cli`, and there is **no engine running** (`ps -A`: none) and the engine is disabled by configuration. There is nothing to relieve, while the load is 24 and the swap is at 93 %. |
| 4 | **Never lose the way in** | `presion::tunel` + the watchdog of the tunnel | **STILL OPEN, and now measured**: the channel of the repository was **silent from 2026-12-06 22:39:20Z to 2026-12-07 04:09:14Z (5 h 30 min)**; the quick URL changed (`borough-passes-…` → `opposed-cst-…`); `duckdns` is `null` (no stable relay). And the mechanism that should have brought the tunnel back **refuses to**: `deploy/tunnel-watchdog.sh:24` still has `MAX_LOAD="${MAX_LOAD:-8}"` and the measured load is 24 ⇒ *"movil SATURADO (load1=24 >= 8): no relanzo"*. The native watchdog exists (`crates/tunnel-watchdog`, CI job and asset in `51189d73`) but **the keeper does not use it**: `git grep tunnel_watchdog ba66dc78 -- rust-core/src` → **0 hits**. It is published, not wired. |
| 5 | **One heavy job at a time** | `presion::trabajo_pesado` (`presion.rs:715`) and the guard of `root_exec` | The lock EXISTS and is **free right now** (`presion_estado`: `candado: null`, `vigente: false`), so the rule is not being broken at this moment. But it only binds the jobs that take it, and the measurement shows work that is NOT in the lock: 824 zombies, 13 running threads and an app with 181 threads. |

---

## 2. The knobs: the factory values and what the phone really has

Factory = `rust-core/src/effective_config.rs` at `ba66dc78`. Device = the phone's own
`<state_dir>/config.json`.

| Knob | Factory | Section | Device | What it does |
|---|---|---|---|---|
| `movil.presion_enabled` | `true` | `movil` | — | The guardian runs. |
| `movil.presion_aviso_kb` | `1500000` | `movil` | — | Free RAM under which the pressure is `aviso`. |
| `movil.presion_critico_kb` | `700000` | `movil` | — | Free RAM under which it is `critico`. |
| `movil.presion_swap_minimo_kb` | `300000` | `movil` | **1200000** | Free swap under which it is `critico`. **The phone raised it**: with 274 MB free it is `critico` today. |
| `movil.presion_swap_usado_aviso_pct` | `60` | `movil` | — | Swap in use that is already a warning. |
| `movil.presion_swap_usado_critico_pct` | `85` | `movil` | — | Swap in use that is critical. |
| `movil.presion_parar_motor` | `true` | `movil` | — | Stop the engine and the benchmarks at `critico`. |
| `movil.presion_parar_motor_aviso` | `true` | `movil` | — | Also stop it at `aviso` (read at `presion.rs:807`). |
| `movil.presion_carga_aviso` | `12` | `movil` | — | Load from which it is `aviso`. |
| `movil.presion_carga_critico` | `30` | `movil` | — | Load from which it is `critico`. |
| `movil.presion_histeresis_s` | `120` | `movil` | — | How long `aviso` is kept (kills the ping-pong of the engine). Read at `presion.rs:302`. |
| `movil.presion_tunel_vigilar` | `true` | `movil` | — | Watch the tunnel and relaunch its watchdog. |
| `movil.presion_tunel_forzar_ciclos` | `2` | `movil` | — | Cycles with the tunnel dead before replacing the watchdog. |
| `movil.trabajo_pesado_max_min` | `45` | `movil` | — | Minutes after which the lock of the heavy jobs is stale (`effective_config.rs:1035`). |
| `movil.motor_local_binarios` | 3 candidates | `movil` | **one, non-existent** | The engine is **disabled on this phone**. |
| `red.supervisor_fallos_sin_respuesta` | `12` | `red` | — | Failures of `/health` before the supervisor kills the daemon. |
| `red.supervisor_gracia_arranque_s` | `60` | `red` | — | Grace after the daemon starts. |
| `red.supervisor_espera_sigterm_s` | `5` | `red` | — | Wait between SIGTERM and SIGKILL. |
| `red.supervisor_sonda_read_timeout_s` | `25` | `red` | — | Read timeout of the health probe **only**. |
| `movil.keeper_intervalo_tunel_s` | **30** | `movil` | — | How often the keeper watches the tunnel (was 120). |
| `movil.keeper_fallos_tunel` | **2** | `movil` | — | Failures before relaunching it (was 3). |
| `movil.keeper_timeout_tunel_s` | `10` | `movil` | — | Timeout of the probe of the public tunnel. |
| `movil.tunel_binario` | **`/data/adb/megadaemon/cloudflared`** | `movil` | — | The binary of the tunnel: **the prefix**, not Termux (the old default did not exist on the phone ⇒ `{"ok":false,"error":"no_binario"}` ⇒ nobody could relaunch the tunnel). |
| `boveda.max_bytes` | `8589934592` (8 GiB) | `boveda` | — | Global ceiling of the vault. **Declared but unread** (§7). |
| `boveda.poda_dias` | `90` | `boveda` | — | Age of the contents to prune. Read by `attachments_vault.rs`. |
| `boveda.poda_maximo` | `500` | `boveda` | — | Contents pruned per pass. Read by `attachments_vault.rs`. |
| `boveda.poda_segundos` | `30` | `boveda` | — | Time budget of one prune. Read by `attachments_vault.rs`. |
| `sistema.audit_max_bytes` | `10485760` | `sistema` | — | Size of `audit.ndjson` before rotating. Read by `android.rs`. |
| `sistema.audit_ficheros` | `5` | `sistema` | — | Rotated audit files kept. Read by `android.rs`. |
| `sistema.audit_dias` | `30` | `sistema` | — | Age of a rotated audit file. Read by `android.rs`. |

---

## 3. What the P0 of the supervisor closed (and the phone does not have yet)

All of this is in `main` (`ba66dc78`) and **none of it is in the build the phone runs**
(`46ca044`, 11 commits behind). **This is why the phone still flaps.**

| What | Where (main) | Effect |
|---|---|---|
| The threshold of the health probe | `rust-core/src/mobile/supervisor.rs:464-466` (`fallos_sin_respuesta()`, default **12**) | The supervisor no longer kills a daemon that is slow but alive: the period of the loop goes from ~15 s to ~6-7 min. |
| The grace after the start | `supervisor.rs:474-476` + applied at `:2059-2062` | During the start `/health` does not answer: that is not a failure. |
| The read timeout of the probe | `supervisor.rs:487-489` (25 s), **only** for that probe | With load 24, a `/health` of 10 s is normal, not a failure. |
| The zombies of the daemon | `supervisor.rs:186-197`: the `Child` is waited for in a thread (`hijo.wait()`) | The supervisor stops leaving a corpse per start. Same in `keeper.rs:393,420`. |
| SIGTERM before SIGKILL | `supervisor.rs:2303` (`espera_sigterm_s()`) | The daemon can close cleanly and the "Address already in use" race disappears. |
| The tunnel is ensured every turn | `supervisor.rs:1977,1991,2133` | The tunnel does not stay down while the daemon is dead. |

**On the phone, none of this exists yet**: the build is 11 commits behind and the
supervisor still leaves a zombie per start (824 measured) and still kills the daemon when
`/health` is slow.

---

## 4. The tools (with the measured answer of the phone)

| Tool | Measured on the phone |
|---|---|
| `presion_estado` | `nivel: "critico"`, `motivo: "the swap has 280720 kB free (the minimum is 1200000 kB): the OOM killer is next"`, `swap_usado 93,3 %`, `carga_1m 24,06`, `disponible_kb 3578768`, `permite_pesado false`, `candado null`, and a `control_plano` list **full of zombies**. |
| `trabajo_pesado` | `candado: null`, `vigente: false` ⇒ nobody holds the lock of the heavy jobs. |
| `root_exec` | Under `critico` it refuses the commands that start heavy work unless `forzar=true`; reading the state of the phone is always allowed (that is how the measurements of this document were taken). |

---

## 5. When the phone does not answer

1. **The URL changes**: the quick tunnel of Cloudflare has a new hostname on every restart.
   The truth is in the repository: `state/channel.json` (field `quick`).
   Measured: the channel was **silent for 5 h 30 min** (2026-12-06 22:39:20Z →
   2026-12-07 04:09:14Z) and the URL changed when it came back.
2. **Read the code of the answer**: `HTTP 502` from the tunnel means the **origin** (the
   cockpit on 127.0.0.1:9090) is down; `530` means `cloudflared` is not connected.
   Measured 04:17-04:18: the tunnel answered `200` and `502` in turn, four times in 95 s.
3. **The relay of the PC** (`duckdns` in the same file) is the second way in: **it is
   `null` today** ⇒ there is no second way in.
4. **On the phone**: the keeper restarts the daemon and the watchdog relaunches the tunnel.
   **Both are defeated today**: the shell watchdog refuses because `MAX_LOAD=8` and the load
   is 24, and the daemon is killed by the supervisor when it is slow (until the P0 of §3 is
   deployed).
5. **The rescue** (5 commands, by PID, never `pkill -f`): `/workspace/scratch/review-r2/RESCATE.md`.
   Last resort: a reboot (and the one-liner to reinstall the stack).

---

## 6. What is NOT solved

* **The URL is not stable.** MEASURED: the quick tunnel changed its hostname and the channel
  was silent for 5 h 30 min; `duckdns` is `null`, so the PC relay is not configured either.
  The definitive fix is a **named** Cloudflare tunnel (a stable hostname), and that needs
  **the account and the token of the owner** — they are not in the repository, so this cannot
  be closed from here. Until then, the publication in `state/channel.json` is what makes the
  phone discoverable.
* **The watchdog of the tunnel is still shell.** `deploy/tunnel-watchdog.sh:24` still has
  `MAX_LOAD="${MAX_LOAD:-8}"`, and the measured load is 24 ⇒ it refuses to relaunch the
  tunnel exactly when it is needed. The native replacement exists
  (`crates/tunnel-watchdog`, with its CI job and its asset in `51189d73`) but **the keeper
  does not call it** (`git grep tunnel_watchdog ba66dc78 -- rust-core/src` → 0 hits): the
  crate is published and **not wired**. Closing this lane means: wire the keeper to the crate
  and retire the shell watchdog.
* **The lanes must take the lock.** `presion::trabajo_pesado` (`presion.rs:715`) refuses a
  second heavy job, and `root_exec` refuses the heavy commands under pressure — but a job
  that does not take the lock cannot be stopped by any of it, and the measurement shows work
  that is not in the lock (824 zombies, 13 running threads). The lock file is
  `presion-candado.json` (`presion.rs:695`), stale after `trabajo_pesado_max_min` = 45
  minutes (`effective_config.rs:1035`). **The rule for every agent that works on the phone:
  take the lock before a benchmark, a download of models or the engine with a big model, and
  release it after.**
* **And what the measurement added**: the swap of the phone is at **93,3 %** with the floor
  that the device itself carries (1,2 GB). Until somebody frees that swap (or lowers the
  floor), the guardian will keep the phone in `critico` and forbid all heavy work —
  **whatever the code does**.

---

## 7. What is BROKEN in `main` right now (blockers, measured on the tree)

1. **`main` does not compile.** `rust-core/src/attachments_vault.rs:645` calls
   `hay_hueco(bytes)` and `:672` calls `motivo_sin_hueco(bytes)`, and **neither function
   exists anywhere in `ba66dc78`** (`git grep -rn "fn hay_hueco" ba66dc78` → empty). The
   vault landed half-way: the call is there, the implementation is not.
2. **The vault is not pruned**: the four `boveda.*` knobs are declared
   (`effective_config.rs:1077-1087`) and **no code reads them** (`git grep "boveda." → only
   the declarations`). Measured on the phone: the vault is at **6,4 GB and 19 738 files**, up
   from the 5,8 GB of the incident.
3. **The audit does not rotate**: `rust-core/src/android.rs:303` writes `audit.ndjson` with
   no rotation, and the three `sistema.audit_*` knobs (`effective_config.rs:1132-1136`) are
   declared and unread.
4. **The store of conversations still clones**: no `STORE_CACHE`/`with_store`/`store_fingerprint`
   in `rust-core/src/sync.rs` at `ba66dc78` ⇒ the whole store is materialised at least
   four times per import cycle (the 679 MB of RSS).
5. **The phone runs an old build**: `46ca044`, **11 commits behind** `ba66dc78`. Until the
   one-liner deploys the trunk, none of §3 is in the device.


---

## Merged into this document (2026-12-11)

`historico/RESILIENCE.md` ("how to find your mobile again") covered the channel ladder and the
one-command recovery. Its full text is kept, unchanged, in `docs/historico/`; the facts
that are still true are carried here.

### 8. The four channels, and which one is in charge when

The design goal is that the loss of one channel does not blind the swarm. Each channel has
a different requirement and they do not overlap:

| # | Channel | Route | Needs internet | Needs a third party | For what |
|---|---|---|---|---|---|
| 1 | LAN direct | `http://<phone-IP>:9090` | No | No | the real one: phone and PC on the same network (the daemon already listens on `0.0.0.0`) |
| 2 | Quick tunnel | `https://<something>.trycloudflare.com` | Yes | Cloudflare | when you are away from home (phone on data) |
| 3 | Canonical DuckDNS | `https://mdtmfnc.duckdns.org/channel.json` | Yes | DuckDNS | the stable URL, the one that is published and remembered |
| 4 | Fallback: paste + repo | `raw.githubusercontent.com` / paste | Yes | GitHub | last resort, when the official reader falls back |

**Degradation rule**: if the canonical channel answers `200` but the official reader falls
back to the reserve, that is a FAILURE, not a notice — `tools/verify_canal.sh` marks it
`FAIL`. "CANAL OK" really means the swarm finds the phone.

### 8.1 The LAN channel (the one that really solves it)

The daemon emits a **broadcast UDP beacon** (`rust-core/src/lan.rs`): port `9099` (UDP),
every 15 s, with the content
`{"kind":"megadaemon-beacon/v1","id":...,"ips":[...],"ip":...,"port":9090,"url":"http://192.168.1.124:9090","ts":...}`.
It carries **no secrets** (neither the API key nor the session token; the test is
`el_beacon_no_lleva_ningun_secreto`), and it is also written to `state/lan.json`.

The PC side: `python3 tools/lan_discover.py --probe` or
`megadaemon-core-bin md-lan-listen --probe`.

Honest limit: UDP broadcast **does not cross routers**. It works on the same subnet (at
home). To leave home you need channel 2 or 3.

### 8.2 The three that repair themselves

| Component | What it does | Who restarts it |
|---|---|---|
| `99-megadaemon.sh` (Magisk `service.d`) | supervises the daemon: if `/health` fails twice it restarts it; if the new binary does not start it does an **auto-rollback** to the `.prev` | itself (the loop) and Magisk at boot |
| `98-cloudflared.sh` (Magisk `service.d`) | raises **one** `cloudflared` with `setsid nohup`, independent of the daemon: restarting the daemon does not drop the tunnel | Magisk at boot; the watchdog if it dies |
| `tunnel-watchdog.sh` | polls the tunnel. HTTP semantics: `530/000/502/503/504` = dead, so relaunch; `401/403` = **alive** (the daemon demands a credential), so it touches nothing. It does not relaunch when `load1 >= 8` (the phone is already tight on RAM) | itself |
| `channel-publish` | publishes `state/channel.json` with the live `quick` URL | `98-cloudflared.sh` when the tunnel comes up |

All four live in `/data/adb/service.d/`, so they **survive a reboot of the phone** with no
manual intervention.

### 8.3 Recovery in one command

```
su -mm -c 'sh /data/local/tmp/megadaemon/phone-recover.sh'
```

`deploy/phone-recover.sh` is **idempotent** and **conservative**: it does NOT reboot the
phone; it does NOT restart the daemon if it is alive and healthy; it does NOT touch the API
key, the token or any secret (it only creates what is missing); it does NOT touch the
binary unless `--install <path>` is passed; it never kills the daemon when it relaunches the
tunnel (it only kills `cloudflared`).

---


---

## 9. The native tunnel guardian: a merge that is PENDING (measured 2026-12-18)

The branch `origin/feat/watchdog-tunel-v2` (commits `2f889c9d` and `8d148f62`)
replaces the **528-line shell watchdog** of the tunnel with the native crate
(`crates/tunnel-watchdog`), and it is the right direction: the shell is the
fallback of a native tool, never the tool.

It is **not merged yet**, and the reason is measured, not guessed:

```
$ git cherry-pick 2f889c9d 8d148f62
CONFLICT (content): Merge conflict in crates/tunnel-watchdog/src/lib.rs
CONFLICT (content): Merge conflict in deploy/98-cloudflared.sh
CONFLICT (content): Merge conflict in deploy/instalador-megadaemon.sh
CONFLICT (content): Merge conflict in deploy/tunnel-watchdog.sh   (the deletion)
CONFLICT (content): Merge conflict in rust-core/src/stack.rs
CONFLICT (content): Merge conflict in tools/nativo-allowlist.txt
```

The branch is from 2026-11-30 and `main` moved three weeks after it, so the
conflicts are in the wiring (the stack, the installer and the allowlist of the
shell).  The resolution has to decide ONE thing: which script the phone runs
now.  The answer is measured on the phone (2026-12-18): the megadaemon stack
is **retired** on this device (`/data/adb/service.d/99-megadaemon.sh` is
`99-megadaemon.sh.completo`) and the live stack is the **bridge**
(`99-agy-bridge.sh` + the connector of `agy-bridge`).  So the merge has to
wire the native guardian to the tunnel of the BRIDGE, not to the retired
supervisor.

The tree was left clean on purpose: a half-resolved merge is worse than a
recorded task.
