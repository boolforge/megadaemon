# Architecture


> **What this is:** What MegaDaemon is, which crates and modules exist, and how the daemon, the Web UI, the MCP surface and the phone fit together.
> **Who should read it:** an engineer who changes the daemon and needs to know what it will break.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> What MegaDaemon is, which crates and modules exist, how the daemon, the Web
> UI, the MCP surface and the phone deployment fit together, and how data
> flows between them.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) unless a line says otherwise.

---

## Index of this file

1. [What MegaDaemon is](#1-what-megadaemon-is)
2. [The crates](#2-the-crates)
3. [The daemon](#3-the-daemon)
4. [The Web UI](#4-the-web-ui)
5. [The MCP surface](#5-the-mcp-surface)
6. [The phone deployment](#6-the-phone-deployment)
7. [Data flows](#7-data-flows)
8. [What is missing](#8-what-is-missing)

---

## 1. What MegaDaemon is

MegaDaemon is a single **pure-Rust daemon** (`megadaemon-core`) that runs on
a rooted Android phone (aarch64, Samsung Exynos 2100) and also builds for
Linux. The crate manifest is `rust-core/Cargo.toml:1-3`:

| Field | Value |
|---|---|
| Package | `megadaemon-core` |
| Version | `13.4.0` |
| Edition | 2021 |
| Binary | `rust-core/src/main.rs` (`megadaemon-core`) |
| Source files | **329** `.rs` files in `rust-core/src/` (counted) |

The daemon is the hub for five capabilities that live in the same process:

- a **native HTTP server** (the cockpit) that also serves the Web UI;
- an **MCP server** (JSON-RPC 2.0) that Antigravity and other clients call;
- an **agentic loop** that drives LLMs, tools and a task queue;
- a **reverse-engineering workbench** (DiE/Binwalk, VRAM, Kaitai, CIRX/MBA,
  Frida/Rizin, Exynos NPU);
- a **conversation hub** that imports the chat history of the device.

The repository is public (`https://github.com/boolforge/megadaemon.git`,
from `git remote -v`), which is why the secret-handling and IP rules in
[`OPERATIVA.md`](OPERATIVA.md) and [`RE.md`](RE.md) exist.

## 2. The crates

There is no root `Cargo.toml`; `rust-core/` is the main crate and
`crates/` holds the satellites.

| Crate | Path | Purpose | Evidence |
|---|---|---|---|
| `megadaemon-core` | `rust-core/` | The daemon: everything below. | `rust-core/Cargo.toml:1` |
| `megadaemon-gates` | `crates/gates/` | The gates, as a **library plus a thin binary** (`md-gates`), with **zero dependencies** on purpose so it compiles in seconds before the big crate. | `crates/gates/Cargo.toml:1-30`, `crates/gates/src/main.rs` |
| `megadaemon-redact` | `crates/redact/` | The single source of credential redaction, shared by the daemon and the injected hooks payload. Zero dependencies. | `crates/redact/Cargo.toml` |
| `megadaemon-forense` | `crates/forense/` | The native forensics core (its own CI job). | `crates/forense/Cargo.toml` |
| `megadaemon-hooks-payload` | `crates/hooks-payload/` | The Frida gum payload injected into third-party apps. | `.github/workflows/build.yml` (job `build-hooks-payload-glibc`) |
| `megadaemon-injector-payload` | `crates/injector-payload/` | The injector-side payload. | referenced by `rust-core/src/inject.rs` |

The gates crate is the structural decision worth knowing: the same code runs
as the `md-gates` binary in CI and **in-process inside the daemon** at
`/api/v2/gates` (`crates/gates/src/main.rs:1-14`). One code base, two
builds.

## 3. The daemon

### 3.1 Module map

`rust-core/src/` holds 329 modules. The ones that carry the system:

| Area | Modules |
|---|---|
| HTTP / UI | `cockpit_server.rs`, `webui.rs`, `cockpit_doctor.rs`, `api_registry.rs` |
| MCP | `mcp_server.rs`, `mcp_ext.rs`, `mcp_control.rs`, `mcp_registry.rs`, `mcp_grant.rs` |
| Agent | `agent_loop.rs`, `efectos.rs`, `agent_core.rs`, `agent_motor.rs`, `agent_coding.rs`, `agent_debate.rs`, `agent_digest.rs`, `agent_mejora.rs`, `agent_ajustes.rs`, `agent_permission.rs`, `agent_gaps.rs`, `agent_voice.rs`, `agent_adapters.rs`, `agent_env.rs`, `subagentes.rs`, `meta_agent.rs` |
| Models | `providers.rs`, `providers/`, `smart_router.rs`, `provider_catalog.rs`, `provider_dialect.rs`, `provider_kind.rs`, `provider_retry.rs`, `llm_gateway.rs`, `model_catalog.rs`, `model_options.rs`, `seere_v11.rs` |
| Conversations | `sync.rs`, `sync_chats.rs`, `sync/`, `sync/conversation_hub.rs`, `whatsapp_extract.rs`, `antigravity_sessions.rs`, `messaging.rs`, `agent_digest.rs` |
| Configuration | `effective_config.rs`, `knobs.rs`, `auto_config.rs` |
| Orchestration | `task_scheduler.rs`, `job_queue.rs`, `task_lease.rs`, `task_sync.rs`, `delegate.rs`, `alerts.rs`, `service_bus.rs`, `mesh.rs`, `board.rs`, `board_schema.rs` |
| Device | `android.rs`, `adb_client.rs`, `adb_tool.rs`, `mobile/`, `pc/`, `sys.rs`, `sys/` |
| Storage / backup | `backup_*.rs` (14 modules), `drive_*.rs`, `secretos.rs`, `signing_vault.rs`, `store_manager.rs` |
| Reverse engineering | `re_*.rs` (14 modules), `binwalk_die.rs`, `tile_vram.rs`, `kaitai_imhex.rs`, `cirx_rtl.rs`, `frida_dbi.rs`, `gobook.rs`, `go_retool.rs`, `npu_*.rs` |

### 3.2 The HTTP server

`rust-core/src/cockpit_server.rs` is the single HTTP entry point. Static
reading of the file shows **118** occurrences of the string `"/api`, i.e.
roughly 118 route literals, plus the HTML/CSS/channel paths served without a
token:

```
/, /index.html, /v2, /ui, /legacy, /v1, /webui_v2.css, /agy, /antigravity, /channel.json
```
(`rust-core/src/cockpit_server.rs:442-451` and `:1981-1986`).

Everything else requires the API key **and** a session token
(`rust-core/src/cockpit_server.rs:468` for `/api/session/exchange`, and
`:2000` for the body-key rule).

### 3.3 The state directory

One source of truth: `rust-core/src/state_dir.rs:17` defines
`STATE_DIR = "/data/user/0/com.agy/files/megadaemon/state"` (the Antigravity
app's private directory on the phone) and `STATE_DIR_ESCRITORIO =
".local/share/megadaemon/state"` for desktop and CI. `MEGADAEMON_STATE_DIR`
overrides both. The extraction of this module into its own file is documented
in its own header: the binary `md-backup` was asking the compiler for
~2.2 GB and being killed by the OOM killer (6 SIGKILL) in a 3 GB container.

## 4. The Web UI

| File | Size | Role |
|---|---|---|
| `web/cockpit_v2.html` | 434,768 bytes / 8,412 lines | The current cockpit UI. Title: `MEGADAEMON v14 · Cockpit`. |
| `web/webui_v2.css` | 33,972 bytes | The stylesheet. |
| `web/cockpit_template.html` | 123,104 bytes | The older template, still shipped. |
| `web/cockpit_antigravity.html` | 40,464 bytes | The Antigravity-specific page. |
| `web/md_prompt_gen.js` | 17,510 bytes | Prompt generation helper. |

The UI has **21 views** (`data-view=` attributes in `web/cockpit_v2.html`):
`resumen`, `sistema`, `logs`, `api`, `nodos`, `chat`, `config`,
`conversations`, `delegacion`, `reparto`, `enjambre`, `tablero`, `alertas`,
`movil`, `re`, `npu`, `vram`, `inspect`, `antigravity`, `archivos`, `tools`.

Layout notes read straight from the markup: the page is `<html lang="es">`
(`web/cockpit_v2.html:2`) even though the visible strings are in English,
the stylesheet is loaded with **no CDN** (`:11`, "the phone is tight on data
and may be offline"), and there is a skip link to `#view-resumen`
(`:15`).

## 5. The MCP surface

`rust-core/src/mcp_ext.rs:15` defines `tool_definitions()`. The catalog
there declares **82 tool names** (counted at the 16-space indentation level).
Other modules declare their own registries:
`android.rs:1246`, `adb_tool.rs:49`, `agent_coding.rs:479`,
`agy_instrumentation.rs:1599`, `antigravity_env.rs:357`,
`antigravity_fake_so.rs:468`, `antigravity_model.rs:459`,
`brightness.rs:3031`, `data_spend.rs:391`, `mcp_control.rs:1086`.

The dispatcher at `rust-core/src/cockpit_server.rs:3717-3735` asks **three**
registries in order (`voice_runtime::despachar_tool`); before the fix it
asked only `mcp_ext`, so the Android tools answered `unknown_tool`.

A code comment states the catalog advertises **209 tools** (measured on the
phone, 2026-12-04, `rust-core/src/cockpit_server.rs:3724`). The exact total
across all registries is **NOT VERIFIED** by static reading.

Representative tool names declared in `mcp_ext.rs`:
`instrumentacion_agy`, `antigravity`, `drive_backup`, `channel_publish`,
`daad_harvester`, `coding_agent`, `go_retool`, `ast_analyze`,
`re_disasm`, `job_queue`, `tool_audit`, `drive_vfs`, `acp_transport`,
`acp_sesion`, `acp_permisos`, `drive_tubo`, `clipboard`, `doctor`,
`capabilities`, `env_introspect`, `alerts`, `agent`, `apk_inventory`,
`dex_decompile`, `app_intel`, `root_hide`, `store_manager`,
`root_detectors`, `root_consumers`, `repo_updates`, `profile`,
`messaging`, `bookmarks`, `battery_saver`, `automation`, `cron`,
`energy`, `brillo`, `comms`, `bridge`, `git_ops`, `identity_and_web`,
`root_stealth`, `ssh_remote`, `meta_route`, `service_bus`, `github`,
`delegate`, `api_keys`, `npu_vs4l_probe`.

Authentication on the MCP surface (memory topic `megadaemon-fleet-collab`):
`POST /mcp` requires the `X-Seere-Auth-Token` header, always — including
for `tools/list` — and the daemon validates the API key even when a valid
session token is presented.

## 6. The phone deployment

The phone runs the daemon under **Magisk `service.d`**, so it starts at
boot with PPID 1 and survives Termux being closed.

| Script | Install path | Role |
|---|---|---|
| `deploy/99-megadaemon.sh` | `/data/adb/service.d/99-megadaemon.sh` | Supervisor: starts the daemon detached, restarts it with backoff, rotates the log (10 MB x 5). |
| `deploy/97-megadaemon-keeper.sh` | `/data/adb/service.d/97-megadaemon-keeper.sh` | Guardian of the guardian: every 60 s it checks that the supervisor is alive. |
| `deploy/98-cloudflared.sh` | `/data/adb/service.d/98-cloudflared.sh` | The tunnel, independent of the daemon (so restarting the daemon does not rotate the hostname). |
| `deploy/tunnel-watchdog.sh` | phone only | Probes the tunnel and relaunches it when needed. |
| `deploy/megadaemon-oneliner.sh` | not installed | The one-liner: install, start, verify, publish, diagnose. 115,146 bytes. |

The supervisor reads its environment from `$PREFIX/megadaemon.env` and
exports the defaults **unconditionally** — the file header explains that
exporting only inside the `if` made the daemon fall back to the Android-app
state directory, which scattered the key, `tunnel.url`, `channel.json`,
`peers.json`, `audit.ndjson` and `board.sqlite` and produced a global 403
(`deploy/99-megadaemon.sh:38-56`).

See [`MOVIL.md`](MOVIL.md) for the tunnel, the relay, the update path and the
measured timings.

## 7. Data flows

### 7.1 A request through the cockpit

```
client ──HTTP──▶ cockpit_server (API key + session token)
                    ├── /api/v2/*        → data endpoints
                    ├── /api/tool/<name> → voice_runtime::despachar_tool
                    │                        → mcp_ext | android | adb registries
                    └── /api/v2/tools/<name> → the agentic tool chain
```

### 7.2 A request through MCP (what Antigravity does)

```
Antigravity ──JSON-RPC 2.0──▶ POST /mcp (X-Seere-Auth-Token + API key)
                                 ├── tools/list
                                 ├── tools/call ──▶ dispatch ──▶ module
                                 └── notifications/initialized
```

### 7.3 The LLM path

```
agent_loop (shell) ──▶ efectos::bucle
                         ├── reducir()            pure: state + effects, no I/O
                         ├── manejar_inferencia()  ──▶ providers / llm_gateway
                         ├── manejar_herramientas() ──▶ tool executors
                         └── manejar_tareas()      ──▶ task_scheduler
```

Details in [`AGENTE.md`](AGENTE.md).

### 7.4 The conversation path

```
device stores ──▶ sync / sync_chats / whatsapp_extract / antigravity_sessions
                        │
                        └──▶ sync::conversation_hub ──▶ TWO stores
                                ├── the store the SEARCH reads (search.conversations)
                                └── the store the DIGEST reads (conversations.digest)
```

Details in [`CONVERSACIONES.md`](CONVERSACIONES.md).

### 7.5 The configuration path

```
seccion_knobs! declaration ──▶ section fn + typed accessor + KNOBS metadata
                                        │
config.json (state dir) + env vars ──▶ effective_config (factory + file + env)
                                        │
                                        ├──▶ knobs::catalogo()        → API/UI
                                        ├──▶ knobs::validar_cambios() → range check
                                        └──▶ agent_ajustes           → self-tuning writes here
```

Details in [`KNOBS.md`](KNOBS.md).

## 8. What is missing

- **No architecture test.** Nothing in the tree asserts that the three
  registries asked by `/api/tool/<name>` agree with the catalog the UI
  shows. The 209-vs-82 discrepancy has no automated check.
- **`/api/v2/*` is only partially visible statically.** The route table is
  spread through a large `match` in `cockpit_server.rs`; the exact
  inventory of every route is **NOT VERIFIED** here.
- **The UI is not in the same language as its markup.** `<html lang="es">`
  with English visible strings is a real accessibility defect that no gate
  catches today.
- **The phone wiring is duplicated by design.** The four `service.d`
  scripts are installed on the phone only, and the one-liner does not copy
  extra files, so the shared code exists twice (memory topic
  `megadaemon-fleet-collab`). There is a drift check in the installer test
  bank (`caso_pf_05`), but the two copies can still drift between releases.
