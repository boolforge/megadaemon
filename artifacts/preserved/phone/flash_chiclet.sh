#!/system/bin/sh
# THE FLASH OF CHICLET v7.1 ON THE PHONE, AUTOMATED (no PC, no Odin).
#
# It needs: root (su), python3 (the repaired userland has it), and the zip of
# the kernel in the Download folder of the phone.
#
# WHAT IT DOES, IN THIS ORDER, AND IT STOPS AT THE FIRST PROBLEM:
#   1. checks the root, the battery and the Android version (the kernel
#      declares the Android version it supports: a mismatch is REFUSED,
#      because a kernel built for another Android is where the "hiccups"
#      come from);
#   2. verifies the sha256 of the zip;
#   3. BACKS UP the three partitions it is going to write (the way back);
#   4. writes exactly the images that the AnyKernel3 script of the kernel
#      writes: boot, vendor_boot and dtbo;
#   5. reboots.
#
# USAGE (from the Termux of the phone):
#   su -c 'sh /sdcard/Download/flash_chiclet.sh'
#
# THE ROLLBACK (from the Termux, without a PC):
#   su -c 'sh /sdcard/Download/flash_chiclet.sh --restore'

set -u
ZIP_URL="https://github.com/xfwdrev/android_kernel_samsung_ex2100/releases/download/v7.1/ChicletKernel-v7.1_p3s_KSUN_SUSFS_OFFICIAL_16-11-2026_02-13-23.zip"
ZIP_SHA="4372ae3c0591c749bab1c4611b2a34997b06bc1feb50c4dbf3e631e9aaf54327"
ZIP=/sdcard/Download/chiclet-v7.1-p3s-ksun-susfs.zip
WORK=/data/local/tmp/chiclet
BAK=/sdcard/Download/chiclet-backup
SUPPORTED_ANDROID=16

say() { echo "[chiclet] $*"; }
die() { echo "[chiclet] ABORTED: $*"; exit 1; }

restore() {
  say "the rollback"
  for p in boot vendor_boot dtbo; do
    img=$BAK/$p.img
    [ -s "$img" ] || die "the backup of $p is missing ($img)"
    say "writing $img into /dev/block/by-name/$p"
    dd if="$img" of=/dev/block/by-name/$p bs=4M conv=fsync || die "the write of $p failed"
  done
  say "the partitions are back; rebooting"
  reboot
  exit 0
}

[ "$(id -u)" = "0" ] || die "it needs root (run it with su -c)"
[ -x /system/bin/python3 ] || [ -x /data/user/0/com.agy/files/usr/bin/python3 ] || \
  [ -n "$(command -v python3 || true)" ] || die "there is no python3 on the phone"

if [ "${1:-}" = "--restore" ]; then restore; fi

# 1. the state of the phone
BAT=$(cat /sys/class/power_supply/battery/capacity 2>/dev/null || echo 0)
SDK=$(getprop ro.build.version.sdk)
say "the battery is at $BAT % and the Android is SDK $SDK"
[ "$BAT" -ge 30 ] || die "the battery is at $BAT %: charge it above 30 % before a flash"
case "$SDK" in
  $SUPPORTED_ANDROID) ;;
  *) die "this kernel declares supported.versions=$SUPPORTED_ANDROID and this phone is SDK $SDK.
       The AnyKernel3 flasher would refuse it and forcing it is a gamble: the
       kernel is built against the vendor of another Android.  The safe order is
       to flash the Android 16 system first (the LineageOS 23.2 for the S21
       Exynos, the OEM is unlocked) and then this kernel." ;;
esac

# 2. the zip and its hash
mkdir -p "$WORK" || die "cannot create $WORK"
if [ ! -s "$ZIP" ]; then
  say "downloading the kernel"
  python3 - "$ZIP_URL" "$ZIP" <<'PY' || die "the download failed"
import sys, urllib.request
url, dest = sys.argv[1], sys.argv[2]
req = urllib.request.Request(url, headers={'User-Agent': 'megadaemon'})
with urllib.request.urlopen(req, timeout=600) as r, open(dest, 'wb') as fh:
    while True:
        chunk = r.read(1 << 20)
        if not chunk:
            break
        fh.write(chunk)
PY
fi
HASH=$(sha256sum "$ZIP" 2>/dev/null | cut -d' ' -f1)
[ "$HASH" = "$ZIP_SHA" ] || die "the hash of the zip is $HASH and not $ZIP_SHA"
say "the zip is verified"

# 3. the unpack and the backup
cd "$WORK" || die "cannot enter $WORK"
python3 - "$ZIP" "$WORK" <<'PY' || die "the extraction failed"
import sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
z.extractall(sys.argv[2])
PY
[ -s "$WORK/boot.img" ] || die "the zip has no boot.img"
mkdir -p "$BAK" || die "cannot create $BAK"
for p in boot vendor_boot dtbo; do
  if [ -b "/dev/block/by-name/$p" ]; then
    say "the backup of $p"
    dd if=/dev/block/by-name/$p of="$BAK/$p.img" bs=4M || die "the backup of $p failed"
  fi
done
say "the way back is in $BAK"

# 4. the flash (exactly what the AnyKernel3 script of the kernel writes)
for pair in "boot:boot.img" "vendor_boot:vendor_boot.img" "dtbo:dtbo.img"; do
  p=${pair%%:*}
  img=${pair##*:}
  [ -b "/dev/block/by-name/$p" ] || { say "skipping $p (no such block)"; continue; }
  [ -s "$WORK/$img" ] || { say "skipping $p (no $img in the zip)"; continue; }
  say "writing $img into /dev/block/by-name/$p"
  dd if="$WORK/$img" of=/dev/block/by-name/$p bs=4M conv=fsync || die "the write of $p failed"
  sync
done
say "the three partitions are written; rebooting"
reboot
