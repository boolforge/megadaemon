#!/system/bin/sh
# =====================================================================
# cleanup_phone.sh - the CLEANING of the boss's Samsung SM-G998B
#
# Runs ON THE PHONE as root (su -c 'sh cleanup_phone.sh').
#   1. copies the APK of every package to be removed into the backup
#      folder (so it can be reinstalled with: pm install --user 0 <apk>)
#   2. uninstalls the 68 proven leftovers (the data is kept with -k)
#   3. writes the manifest of what was removed and how to put it back
#   4. measures the AFTER state
#
# It never touches: the system packages, WhatsApp, Thorium, Antigravity
# (com.agy), Termux, Magisk/KernelSU, LSPosed/LSPatch, ReTool.
# =====================================================================

BAK=/mnt/installer/0/emulated/phone_backup
APKS=$BAK/apks
LIST=/data/local/tmp/uninstall_list.txt
# THE PACKAGES THAT MUST NEVER BE REMOVED (the decision of the owner,
# 2026-12-18): SwiftBackup is the backup tool of the owner, it stays even
# though it holds 815 MB of RAM.  The script refuses to remove them, whatever
# the list says.
KEEP="org.swiftapps.swiftbackup"
MAN=$BAK/uninstall_manifest.tsv
BEFORE=$BAK/after_state.txt

mkdir -p $APKS
echo "=== cleanup started $(date '+%F %T') ==="

echo "--- BEFORE ---"
echo "packages_third_party=$(pm list packages -3 | wc -l)"
echo "packages_total=$(pm list packages | wc -l)"
echo "load=$(cut -d' ' -f1-3 /proc/loadavg)"
grep -E 'MemFree|MemAvailable|SwapFree' /proc/meminfo
echo "anr_count=$(ls /data/anr 2>/dev/null | wc -l)"

: > $MAN
REMOVED=0
FAILED=0
while IFS='|' read -r pkg reason rss data apk path; do
  case " $KEEP " in
    *" $pkg "*) echo "KEEP $pkg : the owner decided that it stays"; continue ;;
  esac
  [ -z "$pkg" ] && continue
  case "$pkg" in \#*) continue ;; esac
  mkdir -p "$APKS/$pkg"
  copied=0
  if [ -f "$path" ]; then
    cp -f "$path" "$APKS/$pkg/base.apk" 2>/dev/null && copied=1
  fi
  if [ "$copied" = "0" ]; then
    # the apk path may have rotated: ask the package manager
    p=$(pm path "$pkg" 2>/dev/null | head -1 | sed 's/^package://')
    if [ -n "$p" ] && [ -f "$p" ]; then
      cp -f "$p" "$APKS/$pkg/base.apk" 2>/dev/null && copied=1
      path=$p
    fi
  fi
  size=0
  [ -f "$APKS/$pkg/base.apk" ] && size=$(stat -c %s "$APKS/$pkg/base.apk")
  if [ "$copied" != "1" ] || [ "$size" -le 0 ]; then
    # SAFETY: if the APK could not be saved, the package is NOT removed
    # (an app without its APK could not be brought back).
    FAILED=$((FAILED+1))
    echo "SKIP $pkg : the APK could not be copied, NOT uninstalling"
    continue
  fi
  out=$(pm uninstall -k "$pkg" 2>&1)
  case "$out" in
    Success*)
      REMOVED=$((REMOVED+1))
      printf '%s|%s|%s|%s|%s\n' "$pkg" "$size" "$rss" "$data" "$reason" >> $MAN
      echo "removed $pkg (apk $size bytes kept)"
      ;;
    *)
      FAILED=$((FAILED+1))
      echo "FAILED $pkg : $out"
      ;;
  esac
done < $LIST

echo "--- removed=$REMOVED failed=$FAILED ---"

# the restore line for every removed package
{
  echo "# manifest of the packages removed on $(date '+%F %T')"
  echo "# package|apk_bytes|rss_mb|data_mb|reason"
  cat $MAN
  echo
  echo "# TO RESTORE ONE PACKAGE:"
  echo "#   pm install --user 0 $APKS/<package>/base.apk"
  echo "# TO RESTORE ALL OF THEM:"
  while IFS='|' read -r pkg size rss data reason; do
    [ -z "$pkg" ] && continue
    echo "pm install --user 0 $APKS/$pkg/base.apk"
  done < $MAN
} > $BAK/uninstall_restore.sh
chmod 755 $BAK/uninstall_restore.sh

echo "--- AFTER ---"
{
  echo "===== AFTER STATE $(date '+%F %T') ====="
  echo "packages_third_party=$(pm list packages -3 | wc -l)"
  echo "packages_total=$(pm list packages | wc -l)"
  echo "packages_system=$(pm list packages -s | wc -l)"
  echo "packages_disabled=$(pm list packages -d | wc -l)"
  echo "load=$(cut -d' ' -f1-3 /proc/loadavg)"
  uptime
  grep -E 'MemTotal|MemFree|MemAvailable|SwapTotal|SwapFree' /proc/meminfo
  echo "anr_count=$(ls /data/anr 2>/dev/null | wc -l)"
  echo "newest_anr=$(ls -1t /data/anr 2>/dev/null | head -1)"
  echo "tombstones=$(ls /data/tombstones 2>/dev/null | wc -l)"
  df -h / /data 2>/dev/null
  echo "backup_apks=$(du -sk $APKS 2>/dev/null | cut -f1) KB"
  echo "--- top 25 processes by RSS ---"
  dumpsys meminfo 2>/dev/null | sed -n '/Total RSS by process/,+26p'
} | tee $BEFORE
echo "=== cleanup finished $(date '+%F %T') ==="
