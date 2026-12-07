#!/usr/bin/env bash
# LOCAL wrapper of the MITM helper (the one that is installed on the mobile).
#
# The implementation lives in ONE place:
#   deploy/magisk-mitm-sqlite/mitm-sqlite.sh
# and this script is its equivalent in the repo (same arguments, same
# JSON output).  On mobile, the Magisk module uses the copy that is on
#   /data/adb/modules/megadaemon_mitm_sqlite/mitm-sqlite.sh
#
# USO: tools/mitm-sqlite.sh activar|desactivar|estado [opciones]
set -uo pipefail
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
IMPL="$RAIZ/deploy/magisk-mitm-sqlite/mitm-sqlite.sh"
if [ ! -x "$IMPL" ]; then
  echo '{"ok":false,"error":"no encuentro el helper: '"$IMPL"'"}' >&2
  exit 1
fi
exec sh "$IMPL" "$@"
