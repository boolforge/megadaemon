#!/usr/bin/env bash
# Build/test de MegaDaemon con LOCK y GUARDIÁN: un solo actor compila a la vez.
#
# WHY (2026-11-22/23): The sandbox has ~3 GB of RAM.  The crate has
# ~700 own lines and ~200 dependencies; the LINKED lib or the
# tests se come >1,5 GB y muere por SIGKILL (OOM).  Con 3 actores compilando
# At the same time, all three die, compete for the same code and LEAVE DEAD
# Ghidra's workers (measured: 3 OOM in dmesg, all 3 killing a rustc of
# 2,8 GB).
#
# RULE: ONLY root (the main session) compiles, tests and pushes.
# Agents deliver CODE (branch + commit + note on the bus) and DO NOT compile:
# para comprobar sintaxis usan `md-gates sintaxis` (instantaneo, sin
# RAM) y `tools/guardia-compilacion.sh` les dice si pueden.
#
# USO:
#   tools/build.sh cargo test --lib          # con candado + guardian
#   tools/build.sh --libre                   # libera el candado
#   tools/build.sh --estado                  # veredicto del guardian
set -uo pipefail

RAIZ="$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)"
GUARDIA="$RAIZ/tools/guardia-compilacion.sh"
LOCK="${MD_BUILD_LOCK:-/workspace/.build-lock}"
LOG="${MD_BUILD_LOG:-/workspace/.build.log}"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/workspace/md-target-rescate}"
export CARGO_TARGET_DIR
# LIGHT profile: no debug info, a single codegen unit, low optimization.
# The link is the part that eats up the RAM.
# LIGHTWEIGHT and LOW MEMORY profile (measured on 2026-11-23: with
# CODEGEN_UNITS=1 y el paralelismo por defecto, un `rustc` de este crate llega
# a 2,0 GB de RSS y el OOM killer lo mata en un sandbox de 3 GB => 4 OOM
# medidos).  Con 16 unidades y `-j 1` cada `rustc` se queda en ~800 MB.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_CODEGEN_UNITS=16 CARGO_PROFILE_DEV_OPT_LEVEL=1
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_TEST_CODEGEN_UNITS=16 CARGO_PROFILE_TEST_OPT_LEVEL=1
export CARGO_INCREMENTAL=0
# Un solo `rustc` a la vez: el limite real es la RAM, no la CPU.
export CARGO_BUILD_JOBS=1

if [ "${1:-}" = "--libre" ]; then rmdir "$LOCK" 2>/dev/null && echo "lock liberado"; exit 0; fi
if [ "${1:-}" = "--estado" ]; then exec "$GUARDIA"; fi

# --- guardian (RAM + actors) BEFORE taking the padlock ----------------------
# OJO: se consulta con MD_BUILD_IGNORE_LOCK=1 porque todavia no hemos cogido
# the padlock; If consulted later, the guardian would see HIS OWN lock and
# I would always veto (bug measured on 2026-11-23).
if ! MD_BUILD_IGNORE_LOCK=1 "$GUARDIA"; then
  echo "[build] NO se compila: el guardian lo veta (ver arriba)."
  exit 1
fi

# --- candado (un solo actor) ------------------------------------------------
t=0
while ! mkdir "$LOCK" 2>/dev/null; do
  t=$((t+1))
  if [ "$t" -gt 180 ]; then echo "timeout esperando el lock de build ($LOCK)"; exit 1; fi
  sleep 2
done
trap 'rmdir "$LOCK" 2>/dev/null' EXIT

# --- second check: another actor may have started while we were waiting --
if ! MD_BUILD_IGNORE_LOCK=1 "$GUARDIA"; then
  echo "[build] NO se compila: aparecio otro actor mientras esperaba el candado."
  exit 1
fi

echo "[build] $(date +%T) $* -> $LOG"
{ echo "=== $(date +%T) $* ==="; "$@"; echo "=== rc=$? $(date +%T) ==="; } >> "$LOG" 2>&1
rc=$?
tail -30 "$LOG"
exit $rc
