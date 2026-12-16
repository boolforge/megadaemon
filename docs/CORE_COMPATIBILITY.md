# The compatibility layer of `core/` (the Python core, preserved)

**What this is:** the Python core of the daemon (the `Snatcher MegaHarness`
line) and the four deployment scripts that came with it.  The daemon itself is
native: this document records what each piece was, what replaced it and what
is still pending.

**Status:** the Python is **preserved, not executed**.  The live replacements
are the modules of `rust-core/src/` and of `crates/`.

**Language:** English.

## Where it came from

`agent/merge-flota-pendiente` consolidated the pending work of the agents
into one branch, and that branch carried a `core/` directory.  The branch
**could not be pushed** to `origin`: GitHub push protection found a live
credential in its history (the exact finding is in
`artifacts/RECOVERY_LEDGER.md`).  Its content is therefore recovered here, in
the artifact tree, and the parts that have a native counterpart are ported
instead of copied.

## The Python core (14 files, 2,231 lines, preserved)

| file | lines | what it is |
|---|---|---|
| `megadaemon.py` | 671 | the orchestrator of the research cycle (angr, Ghidra, Unicorn, ScummVM, LLM enrichment, VLA) |
| `minidaemon.py` | 227 | the in-process daemon of the harness |
| `rust_bridge.py` | 209 | the optional Python FFI/CLI wrapper for the legacy offline batch tools |
| `dumper.py` | 195 | the memory dumper of the process |
| `snapshot_diff.py` | 76 | the diff of two snapshots of the memory |
| `pointers.py` | 134 | the pointer table of the process |
| `brain.py` | 119 | the decision core of the harness |
| `process_supervisor.py` | 125 | the supervisor of the child processes |
| `entropy.py` | 103 | the entropy measurement of the memory |
| `privileges.py` | 99 | the privileges of the process |
| `memory_freezer.py` | 113 | the 60 Hz freeze of the memory |
| `rom_locator.py` | 75 | the location of the ROM inside the image |
| `plugin_manager.py` | 62 | the plugins of the harness |
| `router.py` | 23 | the thin bridge that delegates to `megadaemon-core chat` |

The native counterpart of each one is the module of the same name in
`rust-core/src/` (`brain.rs`, `dumper.rs`, `entropy.rs`,
`memory_freezer.rs`, `modulos_vivos.rs`, `pointers.rs`,
`process_supervisor.rs`, `rom_locator.rs`, `snapshot_diff.rs`) plus
`rust-core/src/re_pipeline.rs` for the chain of the analysis.

## The four deployment scripts (preserved)

| file | lines | what it does | the native one |
|---|---|---|---|
| `artifacts/preserved/deploy/auto-update.sh` | 147 | downloads the release of GitHub, checks its sha256, swaps the binary atomically and rolls back if the new one does not start | `crates/oneliner` (the one-liner) and the auto-update of the supervisor |
| `artifacts/preserved/deploy/megadaemon-connect.sh` | 92 | connects an external agent to the instance (list, call, doctor) | the MCP endpoint of the daemon (`/mcp`) and `mcp_server.rs` |
| `artifacts/preserved/deploy/phone_push_arm64.sh` | 101 | pushes the ARM64 binary to the phone: sha256, push, chmod 755, restart, `/health` == 200 | `deploy/megadaemon-oneliner.sh` (the installer of the release) |
| `artifacts/preserved/deploy/relay-pc.sh` | 304 | the relay of the channel in the PC (DuckDNS -> router -> PC -> phone, TLS with DNS-01) | **PENDING**: there is no native relay yet.  It is the only piece of this branch with no equivalent in `main`, and it is the next one to port |

## What is pending, in order

1. **The PC relay in Rust.**  The script is the only unique piece: the phone
   is behind NAT and its quick tunnel rotates the hostname on every reboot,
   so the PC relays the stable name (`mdtmfnc.duckdns.org`) to the phone.
   The building blocks that already exist are `crates/tunnel-watchdog` and
   the tunnel module of the supervisor; the relay itself is still to be
   written (TLS with DNS-01, the LAN hop, the health check).
2. **The orchestrator of `megadaemon.py` in Rust.**  It drives external
   research tools (angr, Ghidra, Unicorn), so it is a product of the research
   lane and not of the daemon: it is preserved, not ported.

Every file of this page has one line in `artifacts/MANIFEST.ndjson`
(path, sha256, bytes, producer, timestamp, reason, forensic).
