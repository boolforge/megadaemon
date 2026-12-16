#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "=== [1/7] Cargo Unit & Integration Tests ==="
cargo test --workspace

echo "=== [2/7] Release Build (Native ARM64 Bionic) ==="
cargo build --release --workspace
BIN="$ROOT/target/release/agy-next"
ls -lh "$BIN"

echo "=== [3/7] Self-Test (MCP + Exec + Native PTY + Agent) ==="
"$BIN" self-test

echo "=== [4/7] Native PTY E2E Test ==="
PTY_OUT="$("$BIN" pty "echo pty_verified_ok")"
echo "$PTY_OUT" | grep -q "pty_verified_ok"

echo "=== [5/7] Native pkg & daemon E2E Test ==="
"$BIN" pkg selftest
"$BIN" daemon status
"$BIN" daemon add ci_probe "@manual" "echo daemon_task_ok"
"$BIN" daemon run-now ci_probe | grep -q "daemon_task_ok"
"$BIN" daemon remove ci_probe

echo "=== [6/7] Agent Loop Dry-Run (Gemini + OpenAI) ==="
"$BIN" agent --provider gemini --dry-run "check host"
"$BIN" agent --provider openai --dry-run "check host"

echo "=== [7/7] Automated 4-Way Audit ==="
mkdir -p "$ROOT/reports"
"$BIN" audit "$ROOT/refs" > "$ROOT/reports/audit.json"
echo "=== ALL 7 PIPELINE STAGES PASSED ==="
