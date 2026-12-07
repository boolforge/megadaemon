#!/usr/bin/env bash
# Synchronize the API key of the mobile with that of the PC (fleet).
#
# MEASURED 2026-11-22: the PC key and the mobile key were desynchronized
# (the supervisor restarted the daemon with an old key) and the fleet was
# I spent hours without being able to talk to my cell phone: /health was still responding
# 200 pero /mcp daba 403 "API key invalida".
#
# THIS SCRIPT IS RUN ON THE MOBILE (Termux or adb shell), NOT on the PC:
#   bash sincronizar-key.sh
#
# What are you doing:
# 1. search for the current key in the known state_dir of the mobile;
# 2. leaves it in /data/local/tmp/megadaemon/state/megadaemon_api.key and in
#      <state_dir de la app>/megadaemon_api.key (0600);
# 3. print the fingerprint fnv1a64 (NOT the key) so that the PC can
# Compare with yours.
set -uo pipefail

CANDIDATOS=(
  /data/local/tmp/megadaemon/state/megadaemon_api.key
  /data/user/0/com.agy/files/megadaemon/state/megadaemon_api.key
  /data/local/tmp/megadaemon/megadaemon_api.key
)
DST=(
  /data/local/tmp/megadaemon/state
  /data/user/0/com.agy/files/megadaemon/state
)

SRC=""
for f in "${CANDIDATOS[@]}"; do
  [ -s "$f" ] && { SRC="$f"; break; }
done
[ -n "$SRC" ] || { echo "NO encuentro ninguna key en el movil"; exit 1; }

KEY="$(head -1 "$SRC" | tr -d '\r\n')"
[ "${#KEY}" -ge 16 ] || { echo "la key de $SRC parece vacia"; exit 1; }

for d in "${DST[@]}"; do
  mkdir -p "$d" 2>/dev/null || continue
  printf '%s\n' "$KEY" > "$d/megadaemon_api.key" 2>/dev/null && chmod 600 "$d/megadaemon_api.key"
  printf '%s\n' "$KEY" > "$d/megadaemon_api.keys" 2>/dev/null && chmod 600 "$d/megadaemon_api.keys"
  echo "sincronizada -> $d"
done

# fnv1a64 (the same one used by api_key::fingerprint)
python3 - "$KEY" <<'PY' 2>/dev/null || echo "fp: (sin python)"
import sys
k = sys.argv[1].encode()
h = 0xcbf29ce484222325
for b in k:
    h ^= b
    h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
print("fp:", format(h, "016x"))
PY
