# The phone


> **What this is:** The phone: the one-liner installer, the tunnel and the relay, updating, restarting, verifying and the measured timings.
> **Who should read it:** whoever has to install, update, recover or reach the Galaxy S21 Ultra.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> The one-liner installer, the tunnel and the relay, updating, restarting,
> verifying, the tools available on the device, and the measured timings.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) and the agent memory topics. **The phone was not reachable
> during this session**: every measurement below is historical.

---

## Index of this file

1. [The one-liner](#1-the-one-liner)
2. [The install layout](#2-the-install-layout)
3. [The tunnel](#3-the-tunnel)
4. [The relay](#4-the-relay)
5. [The stack scripts](#5-the-stack-scripts)
6. [Updating](#6-updating)
7. [Restarting](#7-restarting)
8. [Verifying](#8-verifying)
9. [The tools available on the device](#9-the-tools-available-on-the-device)
10. [The measured timings](#10-the-measured-timings)
11. [What is missing](#11-what-is-missing)

---

## 1. The one-liner

`deploy/megadaemon-oneliner.sh` (115,146 bytes) is the whole installation.
Its header (`:1-52`) documents ten automatic steps:

| # | Step | What it does |
|---|---|---|
| 1 | **Detect the environment** | phone (Android/Termux/Magisk)? PC? root? architecture? network? It asks nothing. |
| 2 | **Resolve the real release** | the tags are `v<sha>`, there is no "latest"; stable URL → manifest → API, three fallbacks. |
| 3 | **Download the meta bundle** | `megadaemon-movil.tar.gz` plus its `.sha256`, verified **by value** (the measured failure of 2026-11-26 was that the `.sha256` carried the job path, so it never matched and **no release was published**). |
| 4 | **Install atomically** | extract to a new directory, put the binary in `.new` and rename it (atomic), verify it is executable and that the daemon **starts**; on failure, roll back to the previous binary. |
| 5 | **Start the whole stack** | daemon + cloudflared + watchdog, with the right environment (`LOG_DIR`, `DAEMON_BIN`, `MEGADAEMON_STATE_DIR`…), as a Magisk `service.d` entry (PPID 1) so it survives a reboot and Termux dying. |
| 6 | **Wait until it is really ready** | a real health check at two levels (`/health` locally plus the public tunnel probe), with backoff. |
| 7 | **Publish the channel in 4 places** | the repo (the Contents API, **not** `raw`, which caches in a CDN), a paste, **Google Drive** and the canonical relay. |
| 8 | **Telemetry** | upload to Drive the node status, the connection data and an **installation report** (what was installed, with which sha256, how long it took, what failed) — so the root knows without opening ADB. |
| 9 | **Real diagnostics** | `--diagnostico` audits the daemon, the local `/health`, the tunnel, the watchdog, the keeper, cloudflared, the channel, the credentials, the disk space, the binary in service versus on disk and the freshness of the process, and publishes the report in Drive. |
| 10 | **Be idempotent** | if it is already installed and the tunnel answers, **nothing is touched** — killing the daemon or relaunching cloudflared would change the hostname and leave the fleet blind. |

The two invocations (`:7-19`):

```
sh -c 'curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh | sh'

sh -c 'curl -fsSL --retry 3 https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh -o /data/local/tmp/mdo.sh && sh /data/local/tmp/mdo.sh'

sh deploy/megadaemon-oneliner.sh --pc
```

## 2. The install layout

From the header of the one-liner (`:71-90`):

| Variable | Value |
|---|---|
| `PREFIX` | `/data/adb/megadaemon` (persistent; Magisk uses it) |
| `STATE` | `$PREFIX/state` |
| `LOGDIR` | `$PREFIX/state` |
| `BUNDLE_ASSET` | `megadaemon-movil.tar.gz` |
| `PUBLISH_ASSET` | `channel-publish-arm64` |
| `DAEMON` | `$PREFIX/megadaemon-core` |
| `ENV_FILE` | `$PREFIX/megadaemon.env` |
| `PORT` | 9090 |
| `REPO_SLUG` | `boolforge/megadaemon` |

`MEGADAEMON_PREFIX`, `MEGADAEMON_STATE_DIR` and `MEGADAEMON_BIN` are
exported by the one-liner, and the comment explains why: without them the
daemon reads and writes its state in
`/data/user/0/com.agy/files/megadaemon/state` (the Antigravity app's
directory, `rust-core/src/state_dir.rs:17`) and **not** in the daemon's own
⇒ the channel stays empty and the telemetry reaches Drive without the tunnel
URL.

`/data/local/tmp` is **volatile** — it disappears on reboot. The supervisor
header (`deploy/99-megadaemon.sh:23-26`) records that this caused the
supervisor to relaunch a binary that no longer existed.

## 3. The tunnel

`deploy/98-cloudflared.sh` is installed as `/data/adb/service.d/98-cloudflared.sh`
and is **independent of the daemon**. Its header (`:1-20`) gives the reason:

- a **quick tunnel regenerates the hostname on every restart**, so if
  cloudflared were a child of the daemon, restarting the daemon would kill
  the tunnel **and change the URL**, leaving the sandbox blind;
- there were **two** cloudflared processes fighting (pids 1934 and 7358), so
  the one that won the edge was random and nobody knew which URL was good.

What the script does: it kills every cloudflared and leaves **exactly one**,
launched with `setsid nohup` (so it is not a child of the daemon or the
supervisor), reads the URL from the log and writes it to
`state/tunnel.url`, and launches `tunnel-watchdog.sh`.

Two measured corrections are in the header (`:22-30`): the tunnel used to
write its log and URL in `/data/local/tmp/megadaemon` (volatile) while the
one-liner looked in `/data/adb/megadaemon/state` (persistent), so the phone
appeared to have no tunnel URL and the watchdog restarted the tunnel every
60 s for no reason; and the tunnel must not depend on Termux, because Termux
is an app the user can close.

### 3.1 How to read a tunnel failure

From the memory topic `mitm-proxy-2026-11-23`:

| Symptom | Meaning |
|---|---|
| **HTTP 502** | the tunnel is **connected** and the **origin is down**: the phone is ON, only the daemon (`127.0.0.1:9090`, the `CFT_TARGET` of `98-cloudflared.sh`) is dead |
| **HTTP 530 / error 1033** | the tunnel is **not** connected (cloudflared died, or the phone is off) |
| **404 with a Cloudflare body** | the hostname no longer exists |

The consequence is important: a 502 is a **proof of life** for the phone.
The hostname does not change (cloudflared did not restart), so the fleet's
URL works again as soon as the daemon comes up — and **restarting the phone
is the wrong fix**, because restarting kills cloudflared and rotates the
hostname, forcing the channel to be republished.

## 4. The relay

`deploy/relay-pc.sh` is the canonical channel on the user's PC. Its header
(`:1-40`) explains the topology:

```
DuckDNS ──▶ router (443) ──▶ PC (this relay) ──▶ phone (LAN:3000)
```

so that `mdtmfnc.duckdns.org` is **stable** and has valid TLS (Let's Encrypt
via DNS-01, which is what DuckDNS allows), independently of whether the
quick tunnel is alive.

| Flag | What it does |
|---|---|
| `--instalar` | writes the Caddyfile (or the nginx config), starts the proxy, and verifies `https://<domain>/channel.json` and `/health` |
| `--diagnostico` | checks the phone, DNS, the tools and the token. Touches nothing. |

| Variable | Default |
|---|---|
| `MEGADAEMON_PHONE_IP` | 192.168.1.124 |
| `MEGADAEMON_PHONE_PORT` | 3000 |
| `MEGADAEMON_DOMAIN` | mdtmfnc.duckdns.org |
| `DUCKDNS_TOKEN` | read from `~/.mavis/duckdns.token` if not in the environment |

The relay needs `caddy` (recommended, automatic TLS with the DuckDNS DNS
module) or `nginx + socat`; ADB is optional (`adb reverse tcp:3000 tcp:3000`
when the phone is not on the same LAN).

The phone emits a UDP beacon on the broadcast port 9099 with its IP, which
the relay uses to discover the phone (`deploy/relay-pc.sh:53-56`).

## 5. The stack scripts

| Script | Role | Measured lesson it encodes |
|---|---|---|
| `deploy/99-megadaemon.sh` | supervisor: starts the daemon detached, restarts it with backoff, rotates the log (10 MB x 5) | the environment must be exported **unconditionally** (`:38-56`), otherwise the daemon falls back to the app state directory and the fleet gets a global 403 |
| `deploy/97-megadaemon-keeper.sh` | guardian of the guardian: every 60 s checks that the supervisor is alive | it must not decide liveness by **reading `/proc/<pid>/cmdline`**: under SELinux that read fails, the process is silently dropped, and the guardian believes the supervisor is dead and launches a second one ⇒ N supervisors ⇒ N cloudflared ⇒ N daemons ⇒ load1=58 on the phone. The fix uses PID **files** with the start time and locks; when the check is **inconclusive nothing is relaunched** (`:22-40`) |
| `deploy/98-cloudflared.sh` | one tunnel, independent of the daemon | see section 3 |
| `deploy/tunnel-watchdog.sh` | probes and relaunches the tunnel | must not restart the tunnel when the phone is saturated (`MAX_LOAD`, default 8) |

**Never use `pgrep -f` in the phone scripts.** From the memory topic
`megadaemon-main-trunk-y-push-protection`: `pgrep -f` does not exist in
toybox (the Android shell), so the duplication cleanup killed nothing and
the phone ended with 6 supervisors, 6 daemons, 6 cloudflared and 5 watchdogs
(load1=58, the tunnel could not start). The portable replacement reads
`/proc` directly, discards the `sh -c` wrappers and accepts several
substrings.

## 6. Updating

| Piece | Where |
|---|---|
| The daemon's own updater | `rust-core/src/self_update.rs`, `rust-core/src/mobile/auto_update.rs` |
| The release manifest | published by the CI job `release` (`.github/workflows/build.yml:952-1179`): "publish the state of the release (a manifest with ONLY the assets that exist)" |
| The manifest artifact | `megadaemon-latest-manifest` |
| The token renewal | `tools/sincronizar-key.sh`, run **on the phone** |

Two measured defects that are now fixed in the code:

- The auto-updater could not find the binary because the daemon took its
  path from a hardcoded constant pointing at the volatile
  `/data/local/tmp`; the supervisor now exports `MEGADAEMON_BIN` so the
  supervisor, the daemon, the updater and the environment repairer all share
  one source of truth (`deploy/99-megadaemon.sh:52-58`).
- The real interval of the auto-updater is 30 minutes
  (commit `61a7500a`, 2026-12-04).

## 7. Restarting

| Way | How |
|---|---|
| From the UI | commit `11173139` (2026-12-04): "restart the daemon from the UI, without downloading anything" |
| From the shell | the supervisor `deploy/99-megadaemon.sh` restarts it with backoff when it dies |
| From the guardian | `deploy/97-megadaemon-keeper.sh` restarts the **supervisor** (not the daemon) when the supervisor is gone |
| The one-liner | `--diagnostico` and the install path are idempotent: if it is already installed and the tunnel answers, nothing is touched |

The adaptive RSS ceiling of the supervisor is worth knowing: it used to be a
fixed 200 MB, and with the Antigravity IDE alive (load 19.85, 3.9 GB free,
language server 251 MB) the daemon grazed that limit and the supervisor killed
it; and because the phone was saturated the relaunch did not take, leaving a
dead origin and a live cloudflared ⇒ a permanent 502. The fix makes the
ceiling adaptive (1/8 of `MemAvailable`, clamped to [200 MB, 512 MB]) and
overridable with `MEGADAEMON_DAEMON_RSS_MAX_KB`. The commit is
`fea8a41` on branch `rama/mitm-proxy-2026-11-23` — **not in this branch's
history**, so it is **NOT VERIFIED** here.

## 8. Verifying

| Tool | Where | What it answers |
|---|---|---|
| `tools/estado-movil.sh` | phone (Termux) | the real tunnel URL, whether the daemon answers and with which build, whether the supervisor and the keeper are installed and alive, the state of the auto-updater |
| `tools/diagnostico-movil.sh` | phone | publishes the full diagnostic to Drive (`MegaDaemon/diagnostico/<node>/`) using the daemon's own binary, so it works even when the daemon is not running; the root reads it with `tools/leer-diagnostico.py` |
| `tools/md_mcp.sh` | any node | the MCP client for the phone: `tools/md_mcp.sh list`, `tools/md_mcp.sh <tool> '<json>'`, `tools/md_mcp.sh raw <path>` |
| `crates/herramientas/target/release/md-verificar-movil`, `tools/verificar-movil-dentro.sh` | node | the phone reachability checks || `md-mcp` (was `tools/md_mcp.sh`) | any node | the MCP client for the phone: `md-mcp list`, `md-mcp <tool> '<json>'`, `md-mcp raw <path>` |
| `tools/verificar-movil.sh`, `tools/verificar-movil-dentro.sh` | node | the phone reachability checks |
| `tools/ver-tunel.py`, `tools/verify_canal.sh` | node | the tunnel and the channel |
| `tools/test-oneliner.sh` + `tools/test-oneliner-casos-{0,a,b,c,d,e,h}.sh` | node | the installer test bank: **119 scenarios** in a false laboratory (no network, no real processes) (memory topic `megadaemon-main-trunk-y-push-protection`) |

`md-mcp` (the native client, was `tools/md_mcp.sh`) also **recovers the URL by
itself**: the quick-tunnel hostname changes on every phone reboot, so the
stored URL goes stale and the fleet believes the phone is down; it reads
`state/channel.json` from the repo and probes the candidate URLs in order.

## 9. The tools available on the device

From the header of `tools/md_mcp.sh:1-20`, measured on 2026-11-21:

| Fact | Value |
|---|---|
| `POST /mcp` `tools/list` | **26 tools** |
| `root_exec` identity | `uid=0(root) context=u:r:magisk:s0` |
| Transport | the tunnel (JSON-RPC 2.0), with `X-API-Key` + `X-Seere-Auth-Token` |

The useful tools for an inventory (memory topic `md-mcp-phone-measurement`):
`root_exec`, `fs_read`, `fs_write`, `app_control`, `system_overview`,
`props_and_settings`, `kernel_and_blocks`, `find_duplicates`.

The daemon's own catalog is much larger — see
[`ARQUITECTURA.md`](ARQUITECTURA.md#5-the-mcp-surface).

### 9.1 The three limits of `root_exec`

| Limit | Value | Consequence |
|---|---|---|
| output cap | **1,024 characters** unless `max_chars` is passed (the daemon accepts up to 524,288) | always pass `{"command":"…","max_chars":200000}` for a large output |
| time cap | **~30 seconds**, although the schema admits `timeout_ms` up to 300,000 | a `du` over a big tree or an unbounded `find` aborts and returns nothing |
| `dd` | **blocked** on the phone (empty stdout) | use other tools to move data |
| `split -d` | not in toybox | chunk with `head -c` / `tail -c +N | head -c` |

`fs_read` caps the answer at about **384 KB**, so a transfer goes in chunks
and the **sha256 of the artifact on the phone** is compared with the
reassembled one (memory topic `megadaemon-fleet-collab`).

## 10. The measured timings

All of these come from the memory topics and the dated code comments; none
was re-measured in this session.

| Measurement | Value | Source |
|---|---|---|
| `du -sk` per package | 0.07–0.4 s | `md-mcp-phone-measurement` |
| A full sweep of 1,721 packages | must run in the background, not in the foreground | `md-mcp-phone-measurement` |
| A short, fresh read of one file | 27 ms | `regeneracion-go-antigravity` |
| Indexing 11,000 pseudocode files by **path** (a `scandir`, no file opened) | **72 s** | `regeneracion-go-antigravity` |
| The same index done by opening each file and reading 4 KiB | **~0.8 files/s ⇒ ~3.7 hours** | `regeneracion-go-antigravity` |
| The Go regeneration, full run | **472.1 s** (1,527.7 s with the NAS saturated) | `regeneracion-go-antigravity` |
| The phone under the Antigravity IDE | load 19.85, 3.9 GB free, language server 251 MB | `mitm-proxy-2026-11-23` |
| The phone saturated by the duplicated stack | load1=58, 4 supervisors, 5 cloudflared, 6 daemons | `megadaemon-estado-2026-11-22` |
| The daemon's own measured latency to MiniMax | 1,232 ms | `rust-core/src/llm_gateway.rs:27-30` |
| The auto-updater interval | 30 minutes | commit `61a7500a` |

The pattern behind the numbers: **the phone is a NAS-class storage with a
phone-class CPU**. Anything that opens many small files, or that runs in the
foreground, must be moved to a background process on the device and the
result brought back in one block
(`tar` → `base64` → `cat` with a large `max_chars`).

## 11. What is missing

| Gap | Detail |
|---|---|
| **The phone was not reachable in this session** | no measurement here is current. The last dated phone evidence in the tree is 2026-11-28; the commits of 2026-12-04 that touch the phone (`58d538e7` "the supervisor, the keeper and the tunnel move to RUST (with a shell fallback)", `11173139`, `6dfa4f4e`) are **NOT VERIFIED** on a device. |
| **The Rust supervisors are new** | `deploy/97-megadaemon-keeper.rust.sh`, `98-cloudflared.rust.sh` and `99-megadaemon.rust.sh` are wrappers (`:1-20` of each) next to the shell versions; which one is installed on the phone is **NOT VERIFIED**. |
| **The tunnel URL is still ephemeral** | the quick tunnel rotates the hostname; only the PC relay gives a stable domain, and it requires the PC to be on. |
| **The LAN of the phone is unreachable from the sandbox** | 192.168.1.124:5555 (adb) and :9090 accept the SYN and close it (`recv=b''`) — it is the outbound proxy, not a credential problem (memory topic `megadaemon-fleet-collab`). |
| **The stack scripts are duplicated** | the four `service.d` scripts exist on the phone only and the one-liner copies no extra files, so the shared code is in the repository and on the phone. There is a drift check in the installer bank (`caso_pf_05`), but nothing compares the two copies at release time. |
| **The install report is not read by a gate** | the one-liner uploads the report to Drive; nobody asserts its contents. |
