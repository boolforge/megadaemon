# Resilience of the phone: the memory pressure and the tunnel

MEASURED (2026-12-05, the incident): two lanes measured models on the phone at
the same time (a `llama-bench` with 8 threads, a download of 13 GB and two
`llama-server`).  `MemAvailable` fell to 148 MB, the swap to 35 MB of 4 GB, the
load average went to 41-53 with 8 cores and the OOM killer took `cloudflared`
(the tunnel) and the daemon.  The quick tunnel of Cloudflare **changes its URL
when it restarts**, so the phone was left without a way in; and the watchdog of
the tunnel **refuses to relaunch it while the load is >= 8** (`MAX_LOAD`), so
the recovery did not happen by itself.

This document says what MegaDaemon does now so that it does not happen again.

# # 1. The five tactics

| # | Tactic | Where | What it does |
|---|---|---|---|
| 1 | **Protect the control plane** | `presion::proteger_control_plano`, at the start of the daemon and in every cycle | The daemon, the tunnel, its watchdog and the keeper get `oom_score_adj = -1000` (the OOM killer never takes them); the local engine and the benchmarks get `+1000` (they are the first to die and they can be started again). |
| 2 | **Measure and classify the pressure** | `presion::medir` / `clasificar` | The free RAM, the free swap and the load: `normal`, `aviso` (no new heavy work) or `critico` (the engine is stopped).  The classification is PURE and has tests. |
| 3 | **Relieve the pressure** | `presion::aliviar` | With `critico` the local engine and the benchmarks are killed: the load falls, so the watchdog of the tunnel can relaunch `cloudflared` and publish the new URL. |
| 4 | **Never lose the way in** | `presion::tunel` | If the watchdog of the tunnel is not there, the daemon relaunches it (it is the one that knows how to start `cloudflared` and how to publish the URL in `state/channel.json` of the repository).  If the tunnel is STILL dead after `presion_tunel_forzar_ciclos` cycles, the guardian replaces the watchdog with one that does not refuse because of the load. |
| 5 | **One heavy job at a time** | `presion::trabajo_pesado` (tool `trabajo_pesado`) and the guard of `root_exec` | A benchmark, a download of models or the engine with a big model takes a LOCK; the second one is refused with the name of the first.  With the pressure in `aviso` or `critico`, `root_exec` refuses the commands that start heavy work unless `forzar=true` (reading the state of the phone is always allowed). |

## 2. The knobs (all in the `movil` section)

| Knob | Type | Default | What it does |
|---|---|---|---|
| `presion_enabled` | bool | `true` | The guardian runs. |
| `presion_aviso_kb` | u64 | `1500000` | Free RAM under which the pressure is `aviso`: no NEW heavy work. |
| `presion_critico_kb` | u64 | `700000` | Free RAM under which the pressure is `critico`: the engine and the benchmarks are stopped. |
| `presion_swap_minimo_kb` | u64 | `300000` | Free swap under which the pressure is `critico` (the OOM killer is next). |
| `presion_parar_motor` | bool | `true` | Stop the engine and the benchmarks when `critico`. |
| `presion_oom_inmune` | bool | `true` | Protect the control plane (`oom_score_adj`). |
| `presion_root_exec_guardia` | bool | `true` | `root_exec` refuses heavy commands under pressure. |
| `presion_tunel_vigilar` | bool | `true` | Watch the tunnel and relaunch its watchdog. |
| `presion_tunel_forzar_ciclos` | u64 | `2` | Cycles with the tunnel dead after which the guardian replaces the watchdog with one that does not refuse because of the load. |
| `trabajo_pesado_max_min` | u64 | `45` | Minutes after which the lock of the heavy jobs is stale (the job died without releasing it). |

# #3.The tools

| Tool | What it answers |
|---|---|
| `presion_estado` | The level of the pressure and why, the thresholds, what the guardian protects, the state of the tunnel and the lock of the heavy jobs. |
| `trabajo_pesado` | `accion: tomar \| soltar \| estado` and `nombre`: the lock of the heavy jobs. |
| `root_exec` | Now with `forzar`: under pressure the commands that start heavy work are refused with the numbers unless `forzar=true`. |

# # 4. What to do when the phone does not answer

1. **Do not start anything heavy**: the pressure may be the cause.  Read
   `presion_estado` if the phone answers at all.
2. **Look for the new URL**: the watchdog publishes it in
   `state/channel.json` of the repository:
   `https://raw.githubusercontent.com/boolforge/megadaemon/main/state/channel.json`
   (field `quick`).  A quick tunnel changes its URL on every restart.
3. **The relay of the PC** (`duckdns` in the same file) is the second way in.
4. **On the phone**: the keeper restarts the daemon and the watchdog relaunches
   the tunnel; with the pressure in `critico` the engine is stopped first, so
   the load falls and the watchdog can work.  If the phone is stuck, a reboot
   is the last resort.

# # 5. What is NOT solved

* **The URL is not stable**: a quick tunnel changes it on every restart.  The
  definitive fix is a **named** Cloudflare tunnel (a stable hostname), which
  needs the account and the token of the owner.  Until then, the publication in
  `state/channel.json` is what makes the phone discoverable.
* **The watchdog is shell** (`deploy/tunnel-watchdog.sh`, 528 lines): it is
  product shell pending nativization; the guardian of the daemon covers its
  failure modes (it relaunches it and relieves the pressure so it can work).
* **The lanes must use the lock**: `trabajo_pesado` refuses a second heavy job,
  but a job that does not take the lock cannot be stopped by it.  The rule for
  every agent that works on the phone: **take the lock before a benchmark, a
  download of models or the engine with a big model, and release it after**.
