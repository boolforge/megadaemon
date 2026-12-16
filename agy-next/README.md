# `agy-next` — Clean-Room Open-Source Rust Android/ARM64 Host, Agent, PTY, MCP, pkg & Daemon

A zero-dependency, native ARM64 (Bionic/Linux) Rust workspace designed as a clean-room, open-source runtime, multi-provider agent loop, native PTY terminal, MCP server, `pkg`/`agy-daemon` replacement, and automated CI pipeline.

## Architecture
- `crates/agy-core`: Zero-dependency Rust core — JSON engine, Android/ARM64 telemetry, process runner, native POSIX PTY (`pty.rs`), fast `dpkg` `pkg` & task `daemon` (`ops.rs`), file watcher, and 4-way repo auditor.
- `crates/agy-mcp`: Clean-room native MCP (Model Context Protocol) JSON-RPC 2.0 stdio server (`sys_info`, `read_file`, `run_cmd`, `audit_dir`).
- `crates/agy-agent`: Clean-room multi-turn agent loop supporting both **Gemini API** and **OpenAI-compatible** endpoints, wired directly to `agy-mcp` tools.
- `crates/agy-cli`: Single-binary CLI (`agy-next`) with `status`, `audit`, `mcp`, `exec`, `pty`, `pkg`, `daemon`, `agent`, and `self-test`.
- `scripts/pipeline.sh` & `.github/workflows/ci.yml`: Fully automated 7-stage build, unit test, PTY, `pkg`, `daemon`, MCP, agent, and audit pipeline.

## Usage
```bash
bash scripts/pipeline.sh
./target/release/agy-next self-test
./target/release/agy-next pty "uname -a"
./target/release/agy-next pkg selftest
./target/release/agy-next daemon status
./target/release/agy-next agent --provider gemini --dry-run "check host"
```

## The test suite (MEASURED 2026-12-16)

| crate | what it proves | tests |
|---|---|---|
| `agy-core` | the properties of the JSON escaping and reader (15,300 generated cases) and the system (the shell, the audit, the watcher, the stores, the PTY) | 34 |
| `agy-mcp` | the conformance of the JSON-RPC 2.0 (the ids, the notifications, the parse errors, the sandbox, the confirmation) | 16 |
| `agy-agent` | the payload, the endpoint (the key is a header) and the detection of the call of a tool | 10 |
| `agy-cli` | the binary as a user runs it (the telemetry, the audit, the exec, the PTY, the MCP by the pipe, the task store) | 9 |
| `agy-testkit` | the harness of the properties: the PRNG, the generators, the shrinker and the strict JSON reader (a workspace member: no external crate) | the library |
| **total** | | **69** |

The crate had **six** tests and **not one of them was ever executed**: its own
workflow lived inside the crate, and GitHub only reads the workflows of the
root of the repository.  The job `agy-next` of `.github/workflows/build.yml`
builds the workspace, runs every test and lints it.  The suite found and
fixed **eleven real bugs** (the details: `docs/AGY_NEXT_TESTING.md`).

```bash
cargo test --offline --workspace
cargo clippy --offline --workspace --all-targets -- -D warnings
```
