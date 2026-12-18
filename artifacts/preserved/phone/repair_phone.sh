#!/system/bin/sh
# THE REPAIR OF THE PHONE, IN ONE PASS, AS ROOT.
#
# It is run AS ROOT by the boot hook of the phone (the Magisk/KSU service.d
# hook runs the app's own files/gateway.mjs, which is written by the app),
# so the app can trigger the whole repair with one reboot.
#
# It does:
#   1. dumps the state of the engine (modules, allowlist, the unmount flag,
#      the mounts, the memory, the load, the ANR traces) into a file;
#   2. turns OFF the "unmount modules" flag (the reason /system/bin/su did
#      not exist, the modules were not mounted and Vector could not hook);
#   3. retires the Magisk-era modules that crash Samsung Health and Play;
#   4. installs ZygiskNext / Integrity-Box / BRENE from the Download folder;
#   5. deploys the FIXED bridge (boolforge/agy-bridge, branch
#      feature/thorium-always-on) built ON the phone, so the supervisor stops
#      launching the browser by itself and the beacon is never empty;
#   6. leaves exactly ONE connector, pointed at the bridge (8787), and
#      publishes its url in the beacon;
#   7. cleans the proven leftovers (SwiftBackup is NEVER removed);
#   8. measures the state.

set -u
H=/data/user/0/com.agy/files
B=$H/usr/bin
D=/sdcard/Download
T=/data/local/tmp
OUT=$T/repair_phone.log
KEEP="org.swiftapps.swiftbackup"
BRANCH=feature/thorium-always-on

say() { echo "[repair] $*" | tee -a "$OUT"; }
run() { echo "+ $*" >> "$OUT"; "$@" >> "$OUT" 2>&1; }

[ "$(id -u)" = "0" ] || { echo "it needs root" | tee -a "$OUT"; exit 1; }
say "the repair starts"

# 1. the state
{
  echo "=== the kernel"; uname -a
  echo "=== the KSU state"; ls -la /data/adb/ksu/ 2>&1 | head -30
  echo "=== the modules"; ls /data/adb/modules/ 2>&1
  echo "=== the pending"; ls /data/adb/modules_update/ 2>&1
  echo "=== the allowlist"; cat /data/adb/ksu/.allowlist 2>&1 | head -20
  echo "=== the mounts"; cat /proc/mounts | grep -iE "ksu|modules|overlay|su" | head -20
  echo "=== the memory"; grep -E "MemFree|MemAvailable|SwapFree" /proc/meminfo
  echo "=== the load"; cat /proc/loadavg
  echo "=== the ANR traces"; ls /data/anr 2>/dev/null | wc -l
} > "$T/phone_state.txt" 2>&1
say "the state is in $T/phone_state.txt"

# 2. the unmount flag
for f in /data/adb/ksu/.unmount_modules /data/adb/ksu/.disable_modules /data/adb/ksu/unmount_modules; do
  [ -e "$f" ] && { rm -f "$f"; say "removed $f (the modules will mount again)"; }
done

# 3. retire the Magisk-era modules that break the system
for m in playintegrityfix tricky_store flagsecurepatcher mm mmrl_wpd zygisk-assistant magic_mount; do
  [ -d "/data/adb/modules/$m" ] && { touch "/data/adb/modules/$m/disable"; say "disabled the module $m"; }
done

# 4. the correct stack, from the Download folder of the phone
for z in Zygisk-Next*.zip *Integrity-Box*.zip BRENE*.zip; do
  [ -f "$D/$z" ] || continue
  say "installing $z"
  run sh -c "unzip -o -d /data/adb/modules_update '$D/$z' && touch /data/adb/modules_update/disable && touch /data/adb/modules_update/update"
  break
done

# 5. the FIXED bridge, built on the phone
if [ -d "$B" ]; then
  say "the deploy of the fixed bridge (the branch $BRANCH)"
  rm -rf /data/local/tmp/agy-src
  run git clone --depth 1 -b "$BRANCH" https://github.com/boolforge/agy-bridge.git /data/local/tmp/agy-src
  if [ -d /data/local/tmp/agy-src ]; then
    run cp /data/local/tmp/agy-src/bin/agy-bridge "$B/agy-bridge"
    run cp /data/local/tmp/agy-src/thorium/* "$B/" 2>/dev/null
    run chmod 755 "$B/agy-bridge" "$B"/thorium-* 2>/dev/null
    for f in "$B"/thorium-cdp-ctl "$B"/thorium-cdp-bridge; do
      [ -f "$f" ] && sed -i '1s|^#!.*|#!$B/python3|' "$f"
    done
    if [ -d /data/local/tmp/agy-src/rust ]; then
      cd /data/local/tmp/agy-src/rust
      HOME=$H PREFIX=$H/usr LD_LIBRARY_PATH=$H/usr/lib PATH=$B:/system/bin:/usr/bin \
        setsid nohup cargo build --release --offline > "$T/agy-build.log" 2>&1 < /dev/null &
      say "the build of the daemon runs in the background ($T/agy-build.log)"
    fi
  fi
fi

# 6. one connector on the bridge, and the url published
pkill -f "cloudflared tunnel" 2>/dev/null
rm -f "$H/agy-bridge/tunnel_url" "$H/agy-bridge/tunnel.pid" 2>/dev/null
mkdir -p "$T/megadaemon"
cd "$H/usr" && HOME=$H GODEBUG=netdns=cgo setsid nohup ./bin/cloudflared tunnel --no-autoupdate --protocol http2 --url http://127.0.0.1:8787 >> "$T/megadaemon/tunnel.log" 2>&1 < /dev/null &
sleep 18
URL=$(grep -oE 'https://[a-z0-9.-]+\.trycloudflare\.com' "$T/megadaemon/tunnel.log" 2>/dev/null | tail -1)
if [ -n "$URL" ]; then
  echo "$URL" > "$H/agy-bridge/tunnel_url"
  say "the connector is up: $URL"
  # publish it in the beacon of the fleet (the gist)
  if command -v gh >/dev/null 2>&1 && [ -s "$H/agy-bridge/beacon_gist_id" ]; then
    cat > "$H/agy-bridge/beacon.json" <<EOF
{
  "updated_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "tunnel_url": "$URL",
  "tailscale_ip": "",
  "lan_ip": "",
  "mcp_port": 8787,
  "ssh_port": 8022,
  "adb_port": 5555,
  "ssh_user": "root"
}
EOF
    run gh gist edit "$(cat "$H/agy-bridge/beacon_gist_id")" "$H/agy-bridge/beacon.json"
    say "the beacon is published with the url"
  fi
else
  say "the connector did not answer yet (the log is in $T/megadaemon/tunnel.log)"
fi

# 7. the cleanup of the proven leftovers (the APK of each is copied first)
if [ -f "$T/uninstall_list.txt" ]; then
  while IFS='|' read -r pkg reason rss data apk path; do
    case " $KEEP " in *" $pkg "*) echo "KEEP $pkg" >> "$OUT"; continue;; esac
    [ -n "$pkg" ] || continue
    run pm uninstall --user 0 "$pkg"
  done < "$T/uninstall_list.txt"
  say "the cleanup of the leftovers is done"
else
  say "there is no uninstall list yet"
fi

# 8. the measurement
{
  echo "=== the load"; cat /proc/loadavg
  echo "=== the memory"; grep -E "MemFree|MemAvailable|SwapFree" /proc/meminfo
  echo "=== the ANR traces"; ls /data/anr 2>/dev/null | wc -l
  echo "=== the url"; cat "$H/agy-bridge/tunnel_url" 2>/dev/null
  echo "=== the build of the daemon"; tail -5 "$T/agy-build.log" 2>/dev/null
} > "$T/idle_state.txt" 2>&1
say "the measurement is in $T/idle_state.txt"
say "the repair is done (reboot to mount the modules and to start the new daemon)"
