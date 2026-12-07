#!/usr/bin/env bash
# =====================================================================
# tools/build-queue.sh — COLA DE BUILDS de MegaDaemon (v14)
# =====================================================================
# WHY IT EXISTS (measured, not opinions):
#   En una sesión con 24 agentes se llegaron a contar 52 procesos `cargo`
# on a shared NAS. Result: FALSE errors
#   ("failed to copy bitcode to object file", "rust-lld: cannot open
# ...rcgu.o", "database is locked") which were NOT bugs in the code, and
# builds of minutes that were waiting for the lock.
#
# QUÉ HACE:
#   1. SERIALIZA los builds con `flock`: como máximo N slots a la vez
# (3 by default). No one else compiles in parallel → the FS is not
#      satura y desaparecen los errores falsos.
#   2. CACHE COMPARTIDA: todos usan el MISMO `CARGO_TARGET_DIR`
# (/workspace/md-build). Since the working tree is the same, load
# reuses the artifacts: the second build is incremental
#      verdad (segundos, no minutos).
#   3. `CARGO_INCREMENTAL=0` y `-j 2`: el incremental sobre NAS es la
# cause of "failed to copy bitcode"; With 2 jobs you do not saturate the I/O.
#
# USO:
#   tools/build-queue.sh build --release
#   tools/build-queue.sh test --release
#   tools/build-queue.sh check
#   CARGO_TARGET_DIR_PER_AGENT=1 tools/build-queue.sh build --release
#
# EXIT: the charge one. Blocks (does not fail) if there is no slot: that is correct.
# =====================================================================
set -uo pipefail

SLOTS="${MD_BUILD_SLOTS:-2}"
# v14-bis (AUDIT-OPS-02): /workspace is mounted by NFS (nolock, hard, TCP).
# Measured: a build with CARGO_HOME/CARGO_TARGET_DIR on NFS takes 8+ MINUTES
# (o falla con "failed to open object file ...rcgu.o" y "database is locked",
# which are NOT code bugs); the SAME build with the paths on local disk takes
# 33 SECONDS.  By default the queue uses LOCAL disk.
SHARED_TARGET="${MD_BUILD_TARGET:-/run/agent-runtime/md/build}"
LOCKDIR="${MD_BUILD_LOCKDIR:-/run/agent-runtime/md/slots}"
PER_AGENT="${CARGO_TARGET_DIR_PER_AGENT:-0}"
AGENT="${MD_AGENT_NAME:-$(basename "${PWD}")}"

# Directorio del repo (raíz del workspace de MegaDaemon).
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATE_DIR="${REPO_ROOT}/rust-core"

mkdir -p "$LOCKDIR" 2>/dev/null || true
chmod 700 "$LOCKDIR" 2>/dev/null || true

# --- Target dir ------------------------------------------------------------
if [ "$PER_AGENT" = "1" ]; then
  TARGET_DIR="${SHARED_TARGET}-${AGENT}"
else
  TARGET_DIR="$SHARED_TARGET"
fi
mkdir -p "$TARGET_DIR" 2>/dev/null || true

# --- Semáforo de slots ----------------------------------------------------
acquire_slot() {
  local i fd
  for i in $(seq 1 "$SLOTS"); do
    exec {fd}>"${LOCKDIR}/slot.${i}" || continue
    if flock -n "$fd"; then
      echo "$fd"
      return 0
    fi
    exec {fd}>&-
  done
  # All busy: wait (this is the correct thing to do, not a bug).
  echo "⏳ cola de builds: esperando slot (SLOTS=$SLOTS)" >&2
  exec {fd}>"${LOCKDIR}/slot.1"
  flock "$fd"
  echo "$fd"
}

SLOT_FD="$(acquire_slot)"
# The fd remains open during the life of the script → it maintains the lock.

# --- Guardia de memoria ----------------------------------------------------
# The environment has 3 GB of RAM: with 15+ concurrent builds there was OOM
# (load 31). If the free memory drops below the threshold, this build
# wait to be released instead of pushing the machine to the limit.
MIN_FREE_MB="${MD_BUILD_MIN_FREE_MB:-512}"
free_mb() {
  local kb
  kb="$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo 2>/dev/null)"
  [ -n "$kb" ] && echo $((kb / 1024)) || echo 999999
}
while :; do
  avail="$(free_mb)"
  [ "$avail" -ge "$MIN_FREE_MB" ] && break
  echo "⏳ memoria baja (${avail} MB libres < ${MIN_FREE_MB} MB): esperando" >&2
  sleep 20
done

cd "$CRATE_DIR" || exit 1

export CARGO_TARGET_DIR="$TARGET_DIR"
# v14-bis: the cargo crate index is also a SQLite: in NFS it gives
# "database is locked".  Se mueve a disco local por defecto.
export CARGO_HOME="${MD_BUILD_CARGO_HOME:-/run/agent-runtime/md/cargo}"
mkdir -p "$CARGO_HOME" 2>/dev/null || true
export CARGO_INCREMENTAL=0
export CARGO_TERM_COLOR=never

CMD="${1:-build}"
shift || true

echo "🔨 $CMD $* | target=$TARGET_DIR | slot=${SLOT_FD##* } | $(date +%H:%M:%S)" >&2

case "$CMD" in
  test)   exec cargo test -j 2 "$@" ;;
  check)  exec cargo check -j 2 "$@" ;;
  clippy) exec cargo clippy -j 2 "$@" ;;
  build)  exec cargo build -j 2 "$@" ;;
  *)      exec cargo "$CMD" -j 2 "$@" ;;
esac
