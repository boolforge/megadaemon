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
