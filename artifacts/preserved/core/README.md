# MegaDaemon Core Compatibility Layer (`core/`)

In **MegaDaemon v13.0 Zenith**, all hot-path runtime logic (Cockpit HTTP Server, Multi-LLM Parasitic Swarm Router, SEERE v12 Harness, DiE/Binwalk, Tile Molester VRAM, Kaitai/MBA, CIRX v3.4 SSA, Rizin/Frida, Exynos NPU/CV, Entropy, AOB Pattern, Pointers, Snapshot Diff, ROM Locator, and 60 Hz Memory Freezer) runs natively in pure Rust (`rust-core/target/release/megadaemon-core`).

- `router.py`: Thin 22-line bridge delegating directly to `megadaemon-core chat`.
- `rust_bridge.py`: Optional Python FFI/CLI wrapper for legacy offline batch tools.


## PORTED TO RUST (2026-12-07)

**THIS PYTHON IS PRESERVED ON PURPOSE. DO NOT DELETE IT.**

This directory is the prototype that the Rust core of `rust-core/` came from.
The owner asked (2026-12-07) to port it to Rust, integrate it into the daemon
and make it "extremely useful and a lot better than the original code"; the
Python is kept as the **provenance** of the port (the experiments, the
ScummVM prototype and the measurements that are quoted in the Rust comments).

Nothing in the repository referenced `core/` as a path: it was dead code
that had drifted away from the daemon. The port keeps the files and adds the
provenance.

### WHERE EVERY FILE WENT

| Python (here) | Rust (in `rust-core/src/`) | Subcommand of `megadaemon-core` |
|---|---|---|
| `entropy.py` | `core_entropy.rs` | `core entropy <file> [block_size]` |
| `pointers.py` | `core_pointers.rs` | `core pointers <file> [16|32] [le|be] [plat]` |
| `snapshot_diff.py` | `core_snapshot.rs` | `core diff <file_a> <file_b> [base] [max]` |
| `dumper.py` | `core_dump.rs` | `core dump <auto|pc88|msx2|pce> <file> [dir]` |
| `privileges.py` | `core_privileges.rs` | `core privileges`, `core optimize` |
| `process_supervisor.py` | `core_processes.rs` | `core proc-spawn|proc-list|proc-stop` |
| `brain.py` | `core_llm.rs` | `core llm-health|llm-chat|llm-models` |
| `megadaemon.py` (phases 1, 6, 7) | `core_audit.rs` | `core audit`, `core font`, `core headers` |
| `minidaemon.py` | `core_audit.rs` | `core thermal`, `core micro-test` |
| (every file) | `core_error.rs` | the structured error: no silent failure |
| (every file) | `core_cli.rs` | the dispatcher of the subcommands |

`router.py` and `rust_bridge.py` were **not** ported: they are
wrappers of `megadaemon-core` itself (the `chat` subcommand and the
existing modules), so porting them would have been a duplicate. `plugin_manager.py`
was **not** ported either: the dynamic loading of Python plugins has no meaning
in a Rust daemon, where the extension point is the MCP tool registry
(`rust-core/src/mcp_registry.rs`) and the sandbox of scripts
(`rust-core/src/script_sandbox.rs`).

The full report (the classification of every file, the measured speedups and
the duplication findings) is in `REPORT.md` of the branch of the port.
