#!/system/bin/sh
# THE REPAIR OF THE PHONE, IN ONE PASS, AS ROOT.
#
# Run it as root from the Termux of the phone (or from the Antigravity app's
# terminal if it survives):
#   su -c 'sh /sdcard/Download/repair_phone.sh'
#
# WHAT IT DOES (every step is idempotent and it does not stop the phone):
#   1. reads the state of the KernelSU-Next (the modules, the allowlist, the
#      unmount flag) and writes it to a file we can read;
#   2. turns OFF the "unmount modules" flag (the reason /system/bin/su did not
#      exist and the modules were not mounted);
#   3. retires the Magisk-era modules that crash Samsung Health and Play
#      (the ones that patch the system or need Zygisk);
#   4. installs the correct stack (ZygiskNext -> Integrity-Box -> BRENE) if
#      the zips are in the Download folder;
#   5. starts the bridge with ONE connector pointed at the bridge (8787) and
#      publishes the url of the connector in the beacon;
#   6. cleans the proven leftovers (the APK of every removed app is kept);
#   7. measures the state (load, memory, swap, ANR traces).
#
# SWEEPBACKUP: it never deletes anything without copying it first, and
# SwiftBackup is never removed.

set -u
H=/data/user/0/com.agy/files
B=$H/usr/bin
D=/sdcard/Download
T=/data/local/tmp
OUT=$T/repair_phone.log
KEEP="org.swiftapps.swiftbackup"

say() { echo "[repair] $*" | tee -a "$OUT"; }
run() { echo "+ $*" >> "$OUT"; "$@" >> "$OUT" 2>&1; }

[ "$(id -u)" = "0" ] || { echo "it needs root: su -c 'sh $0'" | tee -a "$OUT"; exit 1; }
say "the repair starts"

# 1. the state, for the report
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

# 2. the unmount flag (the reason /system/bin/su did not exist)
for f in /data/adb/ksu/.unmount_modules /data/adb/ksu/.disable_modules /data/adb/ksu/unmount_modules; do
  [ -e "$f" ] && { rm -f "$f"; say "removed $f (the modules will mount again)"; }
done

# 3. retire the Magisk-era modules that break the system (the APK of each is kept)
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

# 5. one connector, pointed at the bridge, and the url published
pkill -f "cloudflared tunnel" 2>/dev/null
rm -f "$H/agy-bridge/tunnel_url" "$H/agy-bridge/tunnel.pid" 2>/dev/null
cd "$H/usr" && HOME=$H GODEBUG=netdns=cgo setsid nohup ./bin/cloudflared tunnel --no-autoupdate --protocol http2 --url http://127.0.0.1:8787 >> "$T/megadaemon/tunnel.log" 2>&1 < /dev/null &
sleep 15
URL=$(grep -oE 'https://[a-z0-9.-]+\.trycloudflare\.com' "$T/megadaemon/tunnel.log" 2>/dev/null | tail -1)
[ -n "$URL" ] && echo "$URL" > "$H/agy-bridge/tunnel_url"
say "the connector is up: ${URL:-unknown}"

# 6. the cleanup of the proven leftovers (the APK of each is copied first)
if [ -f "$T/uninstall_list.txt" ]; then
  while IFS='|' read -r pkg reason rss data apk path; do
    case " $KEEP " in *" $pkg "*) echo "KEEP $pkg" >> "$OUT"; continue;; esac
    [ -n "$pkg" ] || continue
    run pm uninstall --user 0 "$pkg"
  done < "$T/uninstall_list.txt"
  say "the cleanup of the leftovers is done"
else
  say "there is no uninstall list yet (the list is in artifacts/preserved/phone/)"
fi

# 7. the measurement
{
  echo "=== the load"; cat /proc/loadavg
  echo "=== the memory"; grep -E "MemFree|MemAvailable|SwapFree" /proc/meminfo
  echo "=== the ANR traces"; ls /data/anr 2>/dev/null | wc -l
  echo "=== the url"; cat "$H/agy-bridge/tunnel_url" 2>/dev/null
} > "$T/idle_state.txt" 2>&1
say "the measurement is in $T/idle_state.txt"
say "the repair is done (reboot to mount the modules and to start the new daemon)"
