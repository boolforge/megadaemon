#!/bin/sh
# Limpieza de emergencia del "pastel" del movil (MEASURED 2026-11-28).
# Which runs AS ROOT: su -mm -c '...'
# What it does: 1) kill the keepers (which relaunch the supervisor in a loop),
# 2) kill the NON-canonical supervisors (the one from the canonical route stays).
# NOT included: cloudflared, watchdog or daemon (the one-liner does that).
set -u
SVC=/data/adb/service.d
CANON="$SVC/99-megadaemon.sh"

argv_de() {
  # El argv del proceso, elemento a elemento (NUL -> saltos de linea).
  cat "/proc/$1/cmdline" 2>/dev/null | tr '\000' '\n'
}

# --- 1) the keepers out (they are the ones who relaunch the supervisor) ------------
for p in /proc/[0-9]*; do
  pid=${p##*/}
  argv_de "$pid" | grep -qx '97-megadaemon-keeper.sh' || continue
  kill -9 "$pid" 2>/dev/null && echo "keeper $pid muerto"
done

# --- 2) los supervisores NO canonicos fuera -------------------------------
# Canonical = your argv contains EXACTLY the canonical path (element to
# element): the copy ".bak-50k" has the canonical path as PREFIX and NOT
# cuenta (si contara, se quedaria el malo).
for p in /proc/[0-9]*; do
  pid=${p##*/}
  argv_de "$pid" | grep -qx '99-megadaemon.sh' || continue
  argv_de "$pid" | grep -qx "$CANON" && continue
  kill -9 "$pid" 2>/dev/null && echo "supervisor NO canonico $pid muerto"
done

echo "--- quedan vivos (los que deben quedar: 1 supervisor) ---"
for p in /proc/[0-9]*; do
  pid=${p##*/}
  a=$(argv_de "$pid" | tr '\n' ' ')
  case "$a" in
    *99-megadaemon.sh*|*97-megadaemon-keeper.sh*|*tunnel-watchdog.sh*|*cloudflared*|*megadaemon-core*)
      echo "$pid $a" ;;
  esac
done
