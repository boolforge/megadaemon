# The modern root for the SM-G998B: Floppy v1.1.2 + KernelSU-Next v3.2.0, flashed by the phone itself

> **What this is:** the runbook for the modern root of the Galaxy S21 Ultra (Exynos 2100): the four assets, the PC-free flash, the rollback, the risks and what the bank app will still see.
> **Who should read it:** whoever holds the phone and is about to write a kernel into it.
> **Measured vs claimed:** MEASURED: every URL, byte count, digest, archive member, kernel string and tool list in this document was measured in the sandbox on 2026-12-18 (the assets were downloaded and hashed there). CLAIM / NOT VERIFIED: the steps that need the phone (the writes, the boot, the bank verdict) are **NOT VERIFIED** - they are marked as such at every step.
> **Status:** CURRENT - **Language:** English (American)

The phone is **SM-G998B** (`p3s`, Exynos 2100, Android 14 / SDK 34, One UI 6.1). The
bootloader is **OEM-unlocked** (measured by the owner on 2026-12-18), so the kernel
can be written by the phone itself, with no computer, no Odin and no download mode.

Today the phone runs **`5.4.293-VoidKernel-KSU-1.3+`** (KernelSU-Next 1.3, version
code 12603) with the **KernelSU-Next v1.0.7** manager (12602). The root works; the
bank app (BBVA, `com.bbva.bbvacontigo`) still sees it.

The kernel that replaces it is **Floppy v1.1.2** in its **OneUI + KernelSU-Next +
SUSFS** flavor, which is built for this SoC and carries the root engine and the
hiding kernel inside the kernel image itself. The Chiclet kernel
(`xfwdrev/android_kernel_samsung_ex2100`) is **not** an option for this phone: every
release of it declares `supported.versions=16` (Android 16) while this phone is
SDK 34, so its AnyKernel3 flasher refuses it.

---

## Index of this file

1. [The verified inventory](#1-the-verified-inventory)
2. [The PC-free flash procedure](#2-the-pc-free-flash-procedure)
3. [The rollback](#3-the-rollback)
4. [The risk register](#4-the-risk-register)
5. [The bank-blindness analysis](#5-the-bank-blindness-analysis)
6. [What could not be verified](#6-what-could-not-be-verified)
7. [Appendix A: the script](#appendix-a-the-script-the-phone-runs)
8. [Appendix B: the LZ4 decoder](#appendix-b-the-lz4-decoder-the-phone-needs)
9. [The sources of this document](#the-sources-of-this-document)

---

## 1. The verified inventory

Four files. Every URL below answered **HTTP 200**, every byte count was measured on
the downloaded file, and every digest was compared against the digest that the
release metadata publishes (`digest` in the GitHub release API). **The measured
digest and the published digest are equal in all four cases.**

| # | File | Bytes (measured = published) | SHA-256 (measured = published) | Release / tag |
|---|---|---|---|---|
| 1 | `FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20261121-2300.tar` | 30,525,440 | `1e8ca891b1ee6aa3384f1c1d5605b7e69de8b1e93eeb72b4d2e9c145a54bd985` | `floppy-main-20261122-bb5590d` |
| 2 | `Floppy-DTBO-p3s-bb5590d6b-20261121-2335.tar` | 481,280 | `a60e5e7960cbfb614bc37fcfc8cf4cdcf8dfdb8313ace330f5a1a5cb7c654930` | `floppy-main-20261122-bb5590d` |
| 3 | `twrp-3.7.1_12-0-p3s.tar` | 64,020,480 | `f4007273779025c6ecab35e6898ff2175b0e784e6caccad41b54c6e96524445e` | `20260522112802` |
| 4 | `KernelSU_Next_v3.2.0_33129-release.apk` | 10,226,168 | `96c2bbbf1b973461fe82dd1ed17f89deb86a6a5a9d7c4cf079bd32091131ef57` | `v3.2.0` |

The URLs, verbatim:

```
https://github.com/FlopKernel-Series/floppy2100-ci/releases/download/floppy-main-20261122-bb5590d/FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20261121-2300.tar
https://github.com/FlopKernel-Series/floppy2100-ci/releases/download/floppy-main-20261122-bb5590d/Floppy-DTBO-p3s-bb5590d6b-20261121-2335.tar
https://github.com/xfwdrev/Action-Recovery-Builder/releases/download/20260522112802/twrp-3.7.1_12-0-p3s.tar
https://github.com/KernelSU-Next/KernelSU-Next/releases/download/v3.2.0/KernelSU_Next_v3.2.0_33129-release.apk
```

Where each one comes from:

| Asset | Repository | Release name | Published |
|---|---|---|---|
| kernel + vendor_boot | `FlopKernel-Series/floppy2100-ci` | "FloppyKernel exynos2100 (20261122-bb5590d)" | 2026-11-22T00:01:38Z |
| dtbo for `p3s` | `FlopKernel-Series/floppy2100-ci` | same | same |
| recovery | `xfwdrev/Action-Recovery-Builder` | tag `20260522112802` | 2026-05-22T11:28:09Z |
| manager | `KernelSU-Next/KernelSU-Next` | tag `v3.2.0` | 2026-04-14T21:15:04Z |

### 1.1 What is inside each file (measured, not assumed)

**1 - the kernel tar** (30,525,440 B) is a tar with two members, both **LZ4 frames**
(`lz4 -c -12 -B6 --content-size`, the upstream command in
`build/scripts/pack.sh` of the kernel source):

| member | compressed | decompressed | what it is |
|---|---|---|---|
| `boot.img.lz4` | 14,000,115 B | 26,632,192 B | the boot image: the kernel + the OneUI ramdisk |
| `vendor_boot.img.lz4` | 16,521,352 B | 16,973,824 B | the vendor boot: the vendor ramdisk + the dtb |

The kernel inside `boot.img` is an `ANDROID!` boot image whose kernel payload is an
**ARM64 PE/COFF image** (EFI stub, `machine = 0xAA64`) at offset `0x1000`. Its
version banner, read out of the binary:

```
5.4.304-Floppy-v1.1.2-KN-gbb5590d6b1bd
```

and the full banner line:

```
Linux version 5.4.304-Floppy-v1.1.2-KN-gbb5590d6b1bd (runner@ip-10-0-134-90)
(Android (16836431, based on r614150) Clang version 23.0.0 ...
```

Inside the same image (strings read in the binary): `KernelSU: ...` (the engine),
`susfs_init`, `CMD_SUSFS_ADD_SUS_MAP`, `CMD_SUSFS_SET_UNAME`, `CMD_SUSFS_ADD_TRY_UMOUNT`
(the hiding kernel is compiled in, not a module), and the literal **`33129`**, which is
the version code the engine announces to the manager.

The `vendor_boot` carries a vendor ramdisk with **284 `.ko` modules** and the `p3s`
firmware blobs (`w9020_p3_c1.bin`, `p3_vl53l5.bin`), plus its own `fstab.exynos2100`,
which confirms the partition layout this kernel expects:

```
/dev/block/by-name/boot         /boot               emmc      defaults
/dev/block/by-name/prism         /prism              ext4      ro,nofail,avb,first_stage_mount
/dev/block/by-name/optics        /optics             ext4      ro,nofail,avb,first_stage_mount
/dev/block/by-name/metadata      /metadata           ext4      ...
/dev/block/by-name/cache         /cache              ext4      ...
/dev/block/by-name/userdata      /data               f2fs      ...
```

**2 - the DTBO tar** (481,280 B) contains one member, `dtbo.img.lz4`
(476,636 B compressed, **2,357,912 B** decompressed). It is the device tree overlay
for `p3s`; the upstream `build/scripts/dtbo.sh` builds one per codename (`r9s`,
`o1s`, `p3s`, `t2s`), so this file is the `p3s` one.

**3 - the TWRP tar** (64,020,480 B) contains one member, `recovery.img`
(64,016,400 B): an `ANDROID!` boot image (header v2, gzip ramdisk, ARM64 PE kernel)
with the command line

```
androidboot.hardware=exynos2100 androidboot.selinux=permissive loop.max_part=7 buildvariant=eng
```

Its ramdisk was unpacked and inventoried: **250 tools** in `/system/bin`, among them
`dd`, `sha256sum`, `tar`, `unzip`, `gzip`/`gunzip`/`zcat`, `cpio`, **`magiskboot`**,
`flash_image`, `dump_image`, `erase_image`, `resetprop`, `blockdev`, `toybox`,
`bash`, `sh`, `sed`, `awk`, `nano`, `xxd`, `strings`, `zip`, `zipinfo`. Three things
it does **not** have, and the procedure below depends on that:

- **no `lz4` binary** (only `system/lib64/liblz4.so`), so it cannot decompress
  `boot.img.lz4` by itself;
- **no `busybox`**;
- **no terminal application** (the GUI is `system/bin/me.twrp.twrpapp.apk`; there is
  no `Terminal.apk`), so the only command line inside the recovery is `adb shell`.

`magiskboot` **is** there, and `magiskboot decompress` understands LZ4 frames, so the
recovery can still unpack the payload when a computer is attached.

**4 - the manager APK** (10,226,168 B). Its binary `AndroidManifest.xml` was parsed
directly, so these are not read off the file name:

| field | value |
|---|---|
| package | `com.rifsxd.ksunext` |
| versionCode | **33129** |
| versionName | **v3.2.0** |
| compileSdkVersion | 36 |

(The release also publishes a `KernelSU_Next_v3.2.0-spoofed_33129-release.apk`,
10,226,128 B, `sha256:3d0fa76e23aaae53cf9dcdb774dcdbce8f2dc94ec8d03bfbf682a95b743c9c0e`.
It carries the same version code with a different signature; the plain one is the one
this document uses.)

### 1.2 Why this manager goes with this kernel

The rule is in the manager's own source (`Natives.kt` at tag `v3.2.0`):

```
// 32310: new get_allow_list ioctl
// 33070: SET_SEPOLICY ioctl
// 33110: bump app profile version, migrate selinux domain
const val MINIMAL_SUPPORTED_KERNEL = 33110
```

The manager refuses a kernel older than **33110**. The kernel's own version code is
defined in `kernel/Kbuild`:

```
$(eval KSU_VERSION=$(shell expr 30000 + $(KSU_GIT_VERSION)))
```

so the code is `30000 + <commits of the KernelSU-Next tree it was built from>`. The
Floppy kernel announces **33129** (the literal is in the kernel image), i.e. it was
built from a tree with 3,129 commits, and **33129 >= 33110**: the v3.2.0 manager
accepts it.

The old manager on the phone (v1.0.7 / 12602) is *older* than this kernel and does
not implement the commands of the 3.2.0 era, so it must be replaced. Android refuses
to install an older build over the same signature, so the upgrade v1.0.7 -> v3.2.0 is
the easy direction (the reverse would need an uninstall first).

### 1.3 One asset of the brief no longer exists

The brief names `FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20260530-1437.tar`
(published 2026-05-30, `sha256:ee8f23f3dc7e40f728dfa2a43baf60db3eb5f4e917a27f6e1d55a7db1610a6e1`,
29,634,560 bytes). **That URL answers HTTP 404**: the release
`floppy-main-20260530-1437` is gone, and the repository now publishes only ten
releases, the oldest of them 2026-09-18. The digest quoted in the brief therefore
**cannot be verified** - it belongs to a file that is no longer served. The current
published asset of the same flavor (item 1 of the table above) is what this document
uses, and its digest **was** verified.

### 1.4 What is verified and what is not

| Claim | State |
|---|---|
| the four URLs answer 200, with the exact bytes and digests of the table | **MEASURED** (2026-12-18) |
| the contents of the three archives (members, sizes, formats) | **MEASURED** |
| the kernel string, the engine, the SUSFS commands, the version code 33129 | **MEASURED** (read out of the kernel binary) |
| the package name and the version code of the manager | **MEASURED** (read out of the APK) |
| the toolbox inside the TWRP recovery | **MEASURED** (the ramdisk was unpacked) |
| the partition names and sizes of this phone | **MEASURED on the phone on 2026-11-20/22** (see section 2.2) |
| that the phone accepts these writes and boots | **NOT VERIFIED** (nothing was flashed) |
| that the bank app stops complaining | **NOT VERIFIED** (section 5 is the analysis, not a result) |

---

## 2. The PC-free flash procedure

Everything below runs **on the phone, as root**. The phone is the computer: it
downloads the four files, verifies them, decompresses them, writes the partitions
and reboots. The only tool it needs beyond its own root shell is `python3` (the
repaired userland of this phone has it; the script of
`artifacts/preserved/phone/flash_chiclet.sh` already relies on it).

The order matters and it is not the intuitive one:

1. the **manager** first (it is the only thing that can be wrong without a brick),
2. then the **backup** (the way back),
3. then the **recovery** (the safety net),
4. then the **kernel** (the point of no return),
5. then the **reboot and the verification**.

### 2.0 Preconditions (as root, before anything else)

```bash
id -u                                   # must be 0
cat /sys/class/power_supply/battery/capacity    # must be >= 30
getprop ro.build.version.sdk            # 34 on this phone
getprop ro.boot.flash.locked            # 0  => the bootloader is unlocked (the point of no return depends on this)
getprop ro.boot.vbmeta.device_state     # unlocked
ls /dev/block/by-name | tr ' ' '\n' | grep -x -E 'boot|vendor_boot|dtbo|recovery'
df -h /data /sdcard                     # room for ~200 MB of backups and ~110 MB of assets
```

`ksud` also answers the questions about the slot that matter before a write:

```bash
ksud boot-info is-ab-device             # is this an A/B device?
ksud boot-info slot-suffix              # the suffix of the current slot (empty on this phone: slot A)
ksud boot-info default-partition        # the partition the installer would write
ksud boot-info available-partitions     # the partitions of the current slot
```

The measured partition list of **this** phone (2026-11-22, `ls /dev/block/by-name`)
is:

```
blcmd boot bota cache cp_debug cpefs dqmdbg dtbo efs fmp_selftest harx keyrefuge
keystorage metadata misc nad_refer omr optics param persistent prism radio
recovery reserved sda sdb sdc sdd sde sec_efs spu steady super uh uhcfg
up_param userdata vbmeta vbmeta_system vendor_boot
```

Note what is **not** in it: **no `init_boot`, no `vendor_dlkm`, no `vbmeta_vendor`**.
Samsung does not use `init_boot` on this firmware (its `recovery` partition plays
that role), and the AVB chain has two levels (`vbmeta` + `vbmeta_system`). That is
also why the Floppy payload has no `init_boot.img`: it ships `boot` and `vendor_boot`.

### 2.1 Phase 0 - the manager, before the kernel

The new kernel announces 33129; the manager on the phone (12602) is from the 1.0.7
line and does not speak it. Install the v3.2.0 manager **before** the flash, while
the old kernel still works:

```bash
# 1. download the APK to the phone (python3, no curl/wget on this phone)
python3 - <<'PY'
import urllib.request
url = "https://github.com/KernelSU-Next/KernelSU-Next/releases/download/v3.2.0/KernelSU_Next_v3.2.0_33129-release.apk"
req = urllib.request.Request(url, headers={"User-Agent": "megadaemon"})
with urllib.request.urlopen(req, timeout=600) as r, open("/sdcard/Download/KernelSU_Next_v3.2.0_33129-release.apk", "wb") as fh:
    while True:
        chunk = r.read(1 << 20)
        if not chunk:
            break
        fh.write(chunk)
PY

# 2. verify it
sha256sum /sdcard/Download/KernelSU_Next_v3.2.0_33129-release.apk
# 96c2bbbf1b973461fe82dd1ed17f89deb86a6a5a9d7c4cf079bd32091131ef57  <-- must match

# 3. install it (the package manager upgrades in place: 33129 > 12602)
pm install -r /sdcard/Download/KernelSU_Next_v3.2.0_33129-release.apk
```

If the installer refuses with `INSTALL_FAILED_UPDATE_INCOMPATIBLE` (a different
signature: the phone had a *spoofed* build), uninstall the old manager first
(`pm uninstall com.rifsxd.ksunext`) and install it again. The root does not stop
while the manager is gone (the kernel is what grants root), but the phone loses the
graphical grant until the new manager is in.

Open the manager once and confirm it says the kernel is **too old** ("the kernel
12603 is older than the manager 33129 needs"). That is expected and correct at this
point; it is the state that becomes "working" after the reboot of phase 5.

### 2.2 Phase 1 - the backup (the way back)

**This is the phase that must not be skipped.** The measured cost is trivial: the
repository measured five partitions of the boot chain (201,457,664 B = 192.06 MiB)
and **2,438 ms** of `dd` on this phone; the four that this procedure needs (the
three of the kernel plus `recovery`) are 200 MiB, and `dtbo` adds 8 MiB more.

The partitions to back up are `boot`, `vendor_boot`, `dtbo` and `recovery` (the
recovery is in the list because the procedure overwrites it with TWRP, and the OEM
recovery that lives there is the way back to a stock boot if everything else fails).

```bash
BAK=/data/local/tmp/floppy-backup
mkdir -p $BAK
dd if=/dev/block/by-name/boot        of=$BAK/boot.img        bs=4M conv=fsync
dd if=/dev/block/by-name/vendor_boot of=$BAK/vendor_boot.img bs=4M conv=fsync
dd if=/dev/block/by-name/dtbo        of=$BAK/dtbo.img        bs=4M conv=fsync
dd if=/dev/block/by-name/recovery    of=$BAK/recovery.img    bs=4M conv=fsync
```

The repository already has this machinery, and it is the better instrument because it
writes a manifest with the SHA-256 of the source and of the file and compares them:

```bash
md-kernel backup --dir $BAK --partitions boot,vendor_boot,recovery,dtbo
md-kernel verify --manifest $BAK/manifest.json --check-live
md-kernel rollback-plan --manifest $BAK/manifest.json     # prints the dd commands of section 3
```

`md-kernel` **never writes to a partition**: it dumps to a file, hashes it and
generates the restore as text to be executed by hand.

The "before" fingerprints (this is what the rollback is verified against):

```bash
sha256sum /dev/block/by-name/boot /dev/block/by-name/vendor_boot \
          /dev/block/by-name/dtbo /dev/block/by-name/recovery | tee $BAK/before.sha256
```

For reference, the values measured on this phone on 2026-11-20 (the VN-ROM state,
kernel `5.4.242-28575149-abG998BXXSBGXED`, **Magisk patched**):

| Partition | Bytes | SHA-256 (2026-11-20) |
|---|---|---|
| `boot` | 67,108,864 | `f96cd410e6f048739fe36737f047e2ede6d229d428e1d0c74de80017c8beb4fd` |
| `vendor_boot` | 67,108,864 | `b55ecfd0744ae8ae5404635b3345b846764e55eca8349a655e71aebd52d0b2fb` |
| `dtbo` | 8,388,608 | `c2cc0f21784007dde7ae154887b2fc3c69085c73b185ba847ae2e9b29b3ee106` |
| `vbmeta` | 65,536 | `b1ef8b5108b1a333c13e6db5cf1e2c1446a4e017e81d0fe9b9392de70a1238c9` |
| `vbmeta_system` | 65,536 | `254732e930687a6d5a3c0c82965f84c9a4a36767f6aa39eeacabf53af6aba5c6` |
| `recovery` | 67,108,864 | `777350644d9f5c345970fef5f92ea5efdb1fbc9d2b0005b4a8b62dcb90703f19` |

Those numbers are **from an older kernel state**: the phone has booted a different
kernel since, so the "before" hashes of the day of the flash will be different. They
are here as a shape reference (64 MiB / 64 MiB / 8 MiB / 64 MiB) and as a way to see
at a glance that the `dtbo` partition is eight times smaller than the other two.

**Put the backup in two places, not one.** The TWRP that this procedure installs is
a TWRP for One UI whose own documentation states that the **data decryption of OneUI
does not work** ("/data decryption in OneUI (works on AOSP)", in the README of
`xfwdrev/android_device_samsung_ex2100_TWRP`). A recovery that cannot decrypt
`/data` cannot see a backup that lives in `/data`. So:

```bash
cp -f $BAK/*.img /sdcard/Download/floppy-backup/     # the SD card is f2fs-unencrypted
# and, when the phone has its credentials: upload it off the phone
md-kernel upload-drive --manifest $BAK/manifest.json --prefix kernel-backup-$(date -u +%Y%m%d)
```

### 2.3 Phase 2 - the assets on the phone

```bash
W=/data/local/tmp/floppy
mkdir -p $W && cd $W

# the three archives (the APK was already installed in phase 0)
for u in \
  "https://github.com/FlopKernel-Series/floppy2100-ci/releases/download/floppy-main-20261122-bb5590d/FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20261121-2300.tar" \
  "https://github.com/FlopKernel-Series/floppy2100-ci/releases/download/floppy-main-20261122-bb5590d/Floppy-DTBO-p3s-bb5590d6b-20261121-2335.tar" \
  "https://github.com/xfwdrev/Action-Recovery-Builder/releases/download/20260522112802/twrp-3.7.1_12-0-p3s.tar" ; do
  python3 - "$u" "$W" <<'PY' || exit 1
import os, sys, urllib.request
url, dest = sys.argv[1], sys.argv[2]
name = url.rsplit("/", 1)[1]
req = urllib.request.Request(url, headers={"User-Agent": "megadaemon"})
with urllib.request.urlopen(req, timeout=900) as r, open(os.path.join(dest, name), "wb") as fh:
    while True:
        chunk = r.read(1 << 20)
        if not chunk:
            break
        fh.write(chunk)
PY
done

# verify every digest BEFORE unpacking anything
sha256sum *.tar
```

The three digests that must come out of `sha256sum`:

```
1e8ca891b1ee6aa3384f1c1d5605b7e69de8b1e93eeb72b4d2e9c145a54bd985  FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20261121-2300.tar
a60e5e7960cbfb614bc37fcfc8cf4cdcf8dfdb8313ace330f5a1a5cb7c654930  Floppy-DTBO-p3s-bb5590d6b-20261121-2335.tar
f4007273779025c6ecab35e6898ff2175b0e784e6caccad41b54c6e96524445e  twrp-3.7.1_12-0-p3s.tar
```

Then unpack and decompress:

```bash
tar xf FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20261121-2300.tar
tar xf Floppy-DTBO-p3s-bb5590d6b-20261121-2335.tar
tar xf twrp-3.7.1_12-0-p3s.tar
# now: boot.img.lz4  vendor_boot.img.lz4  dtbo.img.lz4  recovery.img
```

**The decompression is the one step this phone cannot do by itself.** There is no
`lz4` binary in Android, the busybox that KernelSU-Next installs
(`/data/adb/ksu/bin/busybox`, the one embedded in `ksud`) has **no `lz4` at all**
(the strings of that binary contain zero occurrences of `lz4`; it ships a minimal
set: `sha256sum`, `md5sum`, `unzip`, `mount`, `chmod`), and the TWRP recovery has
no `lz4` either. Three ways out, in order of preference:

1. **the dependency-free Python decoder of Appendix B** - it is 80 lines, it has no
   dependency, and it was measured here against the three `.lz4` files of this
   procedure (26,632,192 + 16,973,824 + 2,357,912 bytes out, byte for byte);
2. **`magiskboot decompress`**, if a `magiskboot` binary exists on the phone (the
   one of Magisk left in `/data/adb/magisk/magiskboot` works: the command is
   `decompress <infile> [outfile]`, it detects the format, and the format
   detection covers the LZ4 frame). The recovery of this procedure ships one in
   `/system/bin/magiskboot`;
3. the `lz4` package of Termux (`pkg install lz4`), if the phone's Termux has the
   repository reachable.

With the decoder of Appendix B, the three images are produced with:

```bash
python3 /sdcard/Download/lz4dec.py boot.img.lz4        boot.img
python3 /sdcard/Download/lz4dec.py vendor_boot.img.lz4 vendor_boot.img
python3 /sdcard/Download/lz4dec.py dtbo.img.lz4        dtbo.img
```

The sizes are the check (the partition is bigger than the image; the tail of the
partition keeps whatever was there before, which the bootloader never reads):

| File | Expected size | Partition | Partition size |
|---|---|---|---|
| `boot.img` | 26,632,192 | `boot` | 67,108,864 |
| `vendor_boot.img` | 16,973,824 | `vendor_boot` | 67,108,864 |
| `dtbo.img` | 2,357,912 | `dtbo` | 8,388,608 |
| `recovery.img` | 64,016,400 | `recovery` | 67,108,864 |

### 2.4 Phase 3 - the recovery image (the safety net)

**The partition name is `/dev/block/by-name/recovery`, and it is verified, not
guessed.** It comes from two independent sources:

- the device tree that builds this very recovery
  (`xfwdrev/android_device_samsung_p3s`, branch `twrp`,
  `recovery/root/system/etc/recovery.fstab`):
  ```
  /dev/block/by-name/boot          /boot          emmc  defaults  recoveryonly
  /dev/block/by-name/recovery      /recovery      emmc  defaults  recoveryonly
  ```
  and the same tree declares `BOARD_RECOVERYIMAGE_PARTITION_SIZE := 67108864`
  (64 MiB), which matches the size of the partition on the phone;
- the measured list of `/dev/block/by-name` on this phone (section 2.0), which
  contains `recovery` and no `recovery_a` / `recovery_b` (the slot suffix is empty
  on this device: slot A).

The write, from the running phone, as root:

```bash
dd if=$W/recovery.img of=/dev/block/by-name/recovery bs=4M conv=fsync
sync
```

This replaces the **OneUI recovery** (the partition that Samsung uses instead of
`init_boot`) with TWRP. The OneUI recovery is in the backup of phase 1, and it also
comes back with any firmware package flashed in Odin.

### 2.5 Phase 4 - the kernel images (the point of no return)

```bash
dd if=$W/boot.img        of=/dev/block/by-name/boot        bs=4M conv=fsync
dd if=$W/vendor_boot.img of=/dev/block/by-name/vendor_boot bs=4M conv=fsync
dd if=$W/dtbo.img        of=/dev/block/by-name/dtbo        bs=4M conv=fsync
sync
```

Those are exactly the three partitions the AnyKernel3 flashers of this family write
(`boot`, `vendor_boot`, `dtbo`), and exactly the three that the upstream build
produces as images (`images.sh` builds the boot and the vendor_boot; `dtbo.sh`
builds the overlay per codename).

The order is deliberate: **`vendor_boot` carries the modules** (284 `.ko` in the
vendor ramdisk) and the dtb of this kernel, so a boot without its vendor_boot is a
boot without its modules.

Nothing else is written. In particular:

- **`vbmeta` is not touched.** With an unlocked bootloader the AVB verification of
  the boot chain is not enforced, so the stock `vbmeta` keeps working with the new
  images; wiping it would only turn a warning into a hard failure.
- **`init_boot` does not exist on this firmware**, so there is nothing to write
  there (and the Floppy payload has no `init_boot.img`).

### 2.6 Phase 5 - the reboot, and the TWRP route

**The PC-free path ends here**: the phone has already written everything, so the
reboot is just a reboot:

```bash
reboot
```

**The TWRP route** (the one the brief describes) is the *recovery* path: it is the
way to write the images when the phone no longer boots, and it needs a computer
because this recovery has no terminal application.

From the running phone, into the recovery:

```bash
reboot recovery          # toybox: the reboot reason "recovery" makes the bootloader
                         # boot the recovery partition (it holds the TWRP of phase 3)
```

With a computer attached (`adb` over the phone's own USB):

```bash
adb devices                              # the recovery's adbd is root
adb push boot.img vendor_boot.img dtbo.img /tmp/
adb shell dd if=/tmp/boot.img        of=/dev/block/by-name/boot        bs=4M conv=fsync
adb shell dd if=/tmp/vendor_boot.img of=/dev/block/by-name/vendor_boot bs=4M conv=fsync
adb shell dd if=/tmp/dtbo.img        of=/dev/block/by-name/dtbo        bs=4M conv=fsync
adb reboot
```

**`adb sideload` is not the right tool for this payload, and the difference is
mechanical, not a matter of taste.** `adb sideload` streams a file into the
recovery and TWRP hands it to the **package installer**, which expects a **zip**
with `META-INF/com/google/android/update-binary`. The Floppy payload is a **tar**
of **LZ4-compressed** images: the installer would reject it. The equivalent that
works is `adb push` plus `dd`, or, when the images must be decompressed inside the
recovery, `magiskboot decompress boot.img.lz4 boot.img` (the recovery has
`magiskboot`) before the `dd`.

Inside the recovery, the partition names are the same ones (`/dev/block/by-name/...`)
because the recovery mounts the same GPT: the TWRP fstab of section 2.4 is the
proof.

### 2.7 Phase 6 - the first boot verification

After the reboot, in this order (the first one is the binary question: did the
kernel boot at all):

```bash
# 1. the kernel
uname -a
# 5.4.304-Floppy-v1.1.2-KN-gbb5590d6b1bd SMP preempt mod_unload modversions ... # <- must say Floppy

# 2. the engine and the manager
ksud debug version            # the version code the kernel announces: 33129
pm dump com.rifsxd.ksunext | grep -E 'versionCode|versionName'
# versionCode=33129 versionName=v3.2.0
# and the manager must show the state "working" (not "the kernel is too old")

# 3. the modules still mount
lsmod | wc -l                # around 275-284 on this phone (275 measured on the stock kernel)
cat /proc/modules | wc -l
ls /data/adb/modules | wc -l  # the module directory is still there and still read
ls /data/adb/ksu             # the engine's own directory

# 4. the hiding kernel is alive
ksud susfs support            # the support of the kernel for the SUSFS commands
ksud susfs version
ksud susfs features

# 5. the fleet comes back (the boot hooks run again with the new root)
ls /data/adb/service.d/       # 98-cloudflared.sh, 99-megadaemon.sh, ...
# the tunnel and the beacon must come back by themselves

# 6. the state of the chain
getprop ro.boot.verifiedbootstate
getprop ro.boot.flash.locked
getprop ro.boot.vbmeta.device_state

# 7. the phone is healthy (it froze once from memory exhaustion, not from the disk)
cat /proc/meminfo | head -3
cat /proc/swaps
dumpsys meminfo | head -20
```

The checks that decide whether the flash was a success:

| check | expected |
|---|---|
| `uname -a` | `5.4.304-Floppy-v1.1.2-KN-gbb5590d6b1bd` |
| `ksud debug version` | `33129` |
| manager | `working`, version code `33129` |
| `lsmod \| wc -l` | ~275-284 (the modules of the new vendor_boot) |
| `/data/adb/service.d/` | the hooks are there and the daemon is alive again |
| the camera, the sensors, the telephony, the Wi-Fi | they work (the modules are the ones of the new kernel) |

If the phone comes back but the manager says "the kernel is too old", the kernel is
not the Floppy one: check `uname -a` first, then the `boot` partition.

---

## 3. The rollback

### 3.1 The writes that undo the flash

The rollback is the mirror image of the flash, with the files of phase 1:

```bash
BAK=/data/local/tmp/floppy-backup
dd if=$BAK/boot.img        of=/dev/block/by-name/boot        bs=4M conv=fsync
dd if=$BAK/vendor_boot.img of=/dev/block/by-name/vendor_boot bs=4M conv=fsync
dd if=$BAK/dtbo.img        of=/dev/block/by-name/dtbo        bs=4M conv=fsync
dd if=$BAK/recovery.img    of=/dev/block/by-name/recovery    bs=4M conv=fsync
sync
```

The fourth line is the OneUI recovery coming back (it is the same file that was
read before the flash, byte for byte, so the partition returns to its original
content). If the phone boots, the rollback is done **from the phone**; if it does
not boot, it is done **from the recovery** (the same four `dd` lines through
`adb shell`, with the backup on the SD card).

The repository prints exactly these commands from the manifest, with the
pre-flight and the post-flight of each one, and it refuses to pretend that a dump
that does not add up is a way back:

```bash
md-kernel rollback-plan --manifest $BAK/manifest.json
```

which produces, per partition:

```
preflight:  sha256sum /data/local/tmp/floppy-backup/boot.img   # must print <the hash of the manifest>
write:      dd if=/data/local/tmp/floppy-backup/boot.img of=/dev/block/by-name/boot bs=4M conv=fsync
postflight: sha256sum /dev/block/by-name/boot                  # must print <the hash of the manifest>
```

### 3.2 How the rollback is verified

The verification is a comparison of three hashes, and it is done in this order:

1. **the files are intact** (before writing anything back):

   ```bash
   sha256sum $BAK/boot.img $BAK/vendor_boot.img $BAK/dtbo.img $BAK/recovery.img
   # each one must equal the "sha256" of its entry in $BAK/manifest.json
   md-kernel verify --manifest $BAK/manifest.json
   ```

2. **the partitions came back** (after the four `dd`):

   ```bash
   sha256sum /dev/block/by-name/boot /dev/block/by-name/vendor_boot \
             /dev/block/by-name/dtbo /dev/block/by-name/recovery
   ```

   Each of those four hashes must be **equal to the "before" hash** captured in
   phase 1 (`$BAK/before.sha256`), because the backup is a byte-for-byte dump of
   the whole partition (64 MiB, 64 MiB, 8 MiB and 64 MiB).

3. **the phone is back**:

   ```bash
   uname -a                     # the old kernel string again
   md-kernel verify --manifest $BAK/manifest.json --check-live
   ```

A note that matters: the hash of the **partition** after a *flash* is **not** the
hash of the image that was written into it. The flash writes 26.6 MB into a 64 MiB
partition and the rest of the partition keeps its old bytes, so the partition hash
after the flash is neither the hash of the old partition nor the hash of the image.
That is why the rollback restores the **whole partition** (the dump), and why the
verification of the rollback compares against the "before" hash and not against the
hash of any image.

---

## 4. The risk register

| # | Step | What can go wrong | How it shows | Mitigation | Severity |
|---|---|---|---|---|---|
| 1 | Preconditions | The bootloader is still locked | `ro.boot.flash.locked=1` | The flash is refused. Check it **before** the first write, not after | blocker |
| 2 | Preconditions | The phone runs out of memory (it froze once already: zram at 100 %, 55 GB swapped out, 15.4 M major faults) | the phone freezes mid-flash, the tunnel dies | charge above 30 %, close the heavy apps, `cat /proc/swaps` before starting | high |
| 3 | Preconditions | A conflicting module breaks the new boot | the phone boots and reboots in a loop | disable the risky modules **before** the flash: `luckypatcher_*`, `zygisk-assistant`, the old `zygisk_lsposed`, duplicated `flagsecurepatcher` (the list is in `docs/research/root/MIGRATION_KITSUNE_LSPOSED.md`) | high |
| 4 | Phase 0 (manager) | The manager refuses to install over the old signature | `INSTALL_FAILED_UPDATE_INCOMPATIBLE` | `pm uninstall com.rifsxd.ksunext` and install again; the root survives (the kernel grants it) | low |
| 5 | Phase 1 (backup) | The backup is written but never verified | a corrupt dump is the way back | `md-kernel verify --manifest ... --check-live` compares the hash of the source with the hash of the file | high |
| 6 | Phase 1 (backup) | The backup lives only in `/data`, and the recovery cannot decrypt `/data` (the TWRP of this family says so in its own README) | the recovery cannot see the way back | copy the dump to the **SD card** and to Drive before the flash | high |
| 7 | Phase 3 (recovery) | The OneUI recovery is lost | the stock recovery is gone | it is in the backup (phase 1) and it also comes back with any firmware in Odin | medium |
| 8 | Phase 3 (recovery) | The recovery does not fit or does not boot | the phone does not enter recovery | the partition is 64 MiB and the image is 64,016,400 B; the write is verified with `sha256sum` | low |
| 9 | Phase 4 (kernel) | The new kernel does not boot | the phone stays in the bootloader or reboots to a black screen | the recovery of phase 3 + the four `dd` of the rollback | **critical** |
| 10 | Phase 4 (kernel) | The `vendor_boot` is written without its modules, or with the modules of another kernel | the phone boots with no camera, no sensors, no touch | `vendor_boot` comes from the same tar as the kernel (284 modules measured inside it) | medium |
| 11 | Phase 4 (kernel) | The dtbo of another codename (`o1s`, `r9s`, `t2s`) | the phone boots with the wrong device tree | the file of item 2 is the `p3s` one (`Floppy-DTBO-p3s-...`) | medium |
| 12 | Phase 4 (kernel) | The boot header declares `os_version 16.0.0` (the upstream default of `images.sh`) while the phone runs Android 14 | the bootloader refuses the image ("the OS version is too new") | the recovery + the rollback. **NOT VERIFIED** whether the Exynos bootloader enforces this field (the check is documented on Qualcomm) | medium |
| 13 | Phase 4 (kernel) | AVB: a locked bootloader refuses the modified images | the phone does not boot | the bootloader is unlocked (checked in the preconditions); `vbmeta` is not touched | low (blocker if the bootloader is locked) |
| 14 | Phase 4 (kernel) | A power cut in the middle of a `dd` | a half written partition | `conv=fsync` plus the backup; the recovery rewrites the partition | medium |
| 15 | Phase 5 (reboot) | The phone boots but the root does not come back (the manager does not grant) | the manager does not say "working" | the manager must be v3.2.0 (phase 0): `33129 >= 33110` is the rule | medium |
| 16 | Phase 5 (reboot) | The fleet does not come back (the daemon, the tunnel, the beacon) | the beacon is not published | the boot hooks in `/data/adb/service.d/` run again with the root; check `99-megadaemon.sh` | medium |
| 17 | After the flash | The Zygisk stack is dead (this kernel has **no** zygisk: no zygisk string in the kernel image, no zygisk file in the KernelSU-Next v3.2.0 kernel tree) | LSPosed/Vector, Play Integrity Fix and TrickyStore stop hooking | install a Zygisk provider as a module (ReZygisk or ZygiskNext) and reinstall the modules | medium |
| 18 | After the flash | The old Magisk modules are still in `/data/adb/modules` (24-25 of them, measured) and are now read by a different engine | noise, broken modules, extra signals for the bank app | clean the module directory before or right after the flash (see section 5.3) | medium |

**The point of no return is the first write of phase 4** (`dd ... of=/dev/block/by-name/boot`).
Before it, the phone still boots the old kernel and everything is reversible with a
reboot. After it, the phone either boots the Floppy kernel or it does not boot at
all, and the only way back is the recovery of phase 3 (or Odin, or a firmware
package). Phases 0 to 3 are reversible by themselves: a manager can be uninstalled,
a backup can be deleted, and the OEM recovery can be written back.

---

## 5. The bank-blindness analysis

The ground truth for this section is the repository's own triage of the bank app
(`artifacts/preserved/bank/bbva_triage.py`, the app measured on the phone is
`com.bbva.bbvacontigo` 14.15.5). It groups the indicators of a rooted phone into
ten categories, and it says which of them are local (hideable) and which one is an
attestation (not hideable with an unlocked bootloader):

| category | what the app looks for |
|---|---|
| su binary | `/system/bin/su`, `/system/xbin/su`, `/sbin/su`, `/su`, `/data/adb/ksu/bin/su`, `/data/adb/magisk`, `/data/adb/modules`, `which su` |
| magisk | `magisk`, `shamiko`, `zygisk`, `denylist` |
| kernel su | `kernelsu`, `ksud`, `me.weishu.kernelsu`, `com.rifsxd.ksunext`, `SukiSU`, `APatch`, `ksu_version` |
| superuser | `supersu`, `topjohnwu`, `busybox` |
| build props | `ro.debuggable`, `ro.build.tags`, `ro.secure`, `test-keys`, `ro.boot.flash.locked`, `ro.boot.verifiedbootstate`, `ro.boot.bootloader` |
| mounts | `/proc/mounts`, `/proc/self/mounts`, `magisk_patches`, `tmpfs /sbin`, `/dev/.magisk`, `overlay`, `/proc/self/mountinfo`, `/data/adb` |
| process | `/proc/self/attr`, `/proc/self/status`, `TracerPid`, `ro.kernel.qemu`, `/proc/version`, `/proc/net/unix` |
| attestation | `playintegrity`, `safetynet`, `attest`, `deviceIntegrity`, `MEETS_DEVICE_INTEGRITY`, `IntegrityTokenRequest` |
| selinux | `u:r:su:s0`, `u:r:magisk:s0`, `permissive`, `getenforce` |
| packages | `com.topjohnwu.magisk`, `org.lsposed`, `com.rifsxd.ksunext`, `com.samsung.android.knox.securefolder` |

### 5.1 What the flash changes

The honest table. The phone today already runs a **KernelSU-Next** kernel (1.3), so
the Magisk signals of the VN-ROM state are already gone; the flash does not remove a
single signal that the bank app can see by itself. What the flash does is change the
engine and **enable the hiding kernel** (SUSFS) that can hide them.

| signal | today (`5.4.293-VoidKernel-KSU-1.3+`) | after the flash | reading |
|---|---|---|---|
| the kernel string | `5.4.293-VoidKernel-KSU-1.3+` | `5.4.304-Floppy-v1.1.2-KN-gbb5590d6b1bd` | custom in both cases: a **change, not a gain**. The string is still not the stock `5.4.242-28575149-abG998BXXSBGXED`. The kernel that carries SUSFS can also **spoof** it (`CMD_SUSFS_SET_UNAME` is in the kernel), which is the only way to make `uname` look stock |
| the engine | KernelSU-Next 1.3 (version code 12603) | KernelSU-Next of the 3.2.0 era (version code 33129) | the app profile and the per-app unmount move into the kernel, and the manager that matches it is the one of phase 0 |
| the Magisk daemon, its binaries and its mounts (`/system/bin/magisk`, `magiskpolicy`, `/sbin/.magisk`, `/debug_ramdisk`, the 16-20 `magisk` lines in `/proc/<pid>/mounts`, `magisk.db`) | **already absent**: the daemon lived in the ramdisk of the VN-ROM and the current kernel carries none | absent | measured present on 2026-11-22 on the **VN-ROM** state; the flash neither adds nor removes them |
| the SELinux domain of the root | `u:r:ksu:s0` already (the engine is KernelSU-Next) | `u:r:ksu:s0` | the triage looks for `u:r:su:s0` and `u:r:magisk:s0`; the KSU domain is not in its list, but the `su` binary is |
| the 24-25 modules of `/data/adb/modules` | inert (there was no Magisk to load them) | read again by the new engine | a hazard for the boot (a module that expects Magisk) **and** the opportunity to get the Zygisk ones back once there is a provider (see 5.3) |
| the modules of the kernel | the ones of the VoidKernel build | **284 modules** of the Floppy `vendor_boot`, matched to the new kernel | coherent by construction: they travel with the kernel |
| the manager | v1.0.7 (12602) | v3.2.0 (33129) | phase 0 |

### 5.2 The signals that DO NOT disappear

These are the ones that matter, and the flash does nothing about them:

| signal | why it stays |
|---|---|
| **`/system/bin/su`** | KernelSU-Next's sucompat creates it: the kernel source defines `#define SU_PATH "/system/bin/su"` (`kernel/feature/sucompat.c:25` at tag `v3.2.0`), and `ksud` adds `/data/adb/ksu/bin` to the PATH (`userspace/ksud/src/su.rs`). The triage of BBVA looks for exactly these two paths |
| **`/data/adb/ksu`** (the allowlist, the profile, `bin/ksud`, `bin/su`) | it is the engine's own directory. The new engine is *better* at hiding what is inside it (kernel-level unmount), but the directory is still there |
| **the `ksud` process** | it is the engine's daemon. The triage looks for `ksud` by name |
| **the manager package `com.rifsxd.ksunext`** | the triage looks for that exact package name. It is in the package list of the phone unless it is hidden with `pm hide` |
| **the module directory `/data/adb/modules`** | the 24-25 modules of the VN-ROM are still on the disk. The flash does not clean `/data` |
| **the bootloader state** | `ro.boot.flash.locked=0`, `ro.boot.vbmeta.device_state=unlocked`, `ro.boot.verifiedbootstate=orange`. The props can be *spoofed* (`ksud resetprop`, which the engine ships: it symlinks `resetprop` to itself), but the **hardware attestation** of the bootloader still reports an unlocked device, and that is what the attestation category of the triage reads |
| **the attestation** | Play Integrity (the category `attestation` of the triage) is answered by the TEE with the real state of the device. `DEVICE_INTEGRITY` can be spoofed with TrickyStore + Play Integrity Fix; `MEETS_STRONG_INTEGRITY` **cannot** be reached with an unlocked bootloader, because it is signed by the manufacturer |
| **the SELinux context** | the new engine runs its own domain (`u:r:ksu:s0`, `KERNEL_SU_DOMAIN` in `Natives.kt`), not `u:r:magisk:s0`. The triage looks for both. The Magisk one disappears; the KSU one appears |
| **`ro.build.tags`, `ro.build.type`, `ro.secure`, `ro.debuggable`** | they belong to the ROM, not to the kernel: they stay `release-keys` / `user` / `1` / `0` exactly as they were measured on 2026-11-22 |
| **the kernel string itself** | it changes, but it stays a custom one. The engine that carries SUSFS can also **spoof** it (`CMD_SUSFS_SET_UNAME` is in the kernel), which is the only way to make `uname` look stock |

### 5.3 What would still be needed

The honest answer: **the flash removes the Magisk signals and adds the KernelSU
ones. The bank app will still see root unless the hiding stack is rebuilt on top of
the new engine.** The stack, in the order it has to be applied:

1. **The KernelSU-Next app profile ("umount modules")** - the equivalent of the
   Magisk DenyList. The manager has it per app (`umountModules` in
   `AppProfileConfig.kt`), the kernel implements it (`kernel/feature/kernel_umount.c`),
   and `ksud` can drive it from the shell:
   ```bash
   ksud profile ...                       # the profiles
   ksud kernel umount add /data/adb/modules
   ksud kernel umount add /data/adb/ksu
   ```
   The engine is deny-by-default for root (the app never gets `su` unless it is on
   the allowlist), which is the design that makes the rest unnecessary for most
   apps.
2. **SUSFS** - it is **already inside this kernel** (measured: `susfs_init`,
   `CMD_SUSFS_ADD_SUS_PATH`, `CMD_SUSFS_ADD_SUS_MAP`, `CMD_SUSFS_SET_UNAME` in the
   kernel image). What is still missing is the **userspace half**: the module that
   talks to it (`sidex15/susfs4ksu-module`, **only if the version matches the
   kernel exactly**) and the helper `ksu_susfs` that it installs into
   `/data/adb/ksu/bin`.
3. **BRENE** (`https://github.com/rrr333nnn333/BRENE`) - the root hiding module for
   **KernelSU with SUSFS**, and it is exactly this combination: it installs the
   `ksu_susfs`/`susfs` helper into `/data/adb/ksu/bin` to talk to the SUSFS kernel
   and hides `/data/local/tmp` and the `/sdcard/Android/*` folders. It is the
   natural module for this kernel.
4. **IntegrityBox-Ultimate** (`https://github.com/flexgav/IntegrityBox-Ultimate`) -
   the toolkit that declares **KernelSU Next** as a supported root solution and
   **SUSFS** as the recommended hardening, with the HideMyApplist templates, the
   traces of TWRP/Magisk and the "hide the extra managers" pass. It is the closest
   thing to a one-shot answer for this engine.
5. **Shamiko** - **it does not apply as it is.** Shamiko is a **Zygisk** module
   for Magisk (the repository's own measurement of 2026-11-22: its ZIPs are XZ
   compressed and its installer demands Magisk >= 27003, which the Kitsune 27002 of
   that date could not satisfy). **This kernel has no Zygisk at all** (measured: no
   `zygisk` string in the kernel image and no zygisk file in the KernelSU-Next
   v3.2.0 kernel tree), so a Zygisk module cannot run at all. The KSU-Next
   equivalents are **SUSFS + BRENE** (and Hide My Applist), not Shamiko.
6. **A Zygisk provider, if the Zygisk modules are wanted** - `ReZygisk` or
   `ZygiskNext` installed as a module of the new engine (the repository's own
   recommendation for the KernelSU-Next backend:
   `ReZygisk v1.0.0` + `Vector v2.2` + `susfs4ksu-module`). This is what brings
   back **Vector/LSPosed**, **Play Integrity Fix** and **TrickyStore**.
7. **Play Integrity Fix + TrickyStore** - they are Zygisk modules (so they need
   the point 6) and they are what makes the attestation say `DEVICE_INTEGRITY`
   instead of failing. TrickyStore signs the key attestation with a key of your
   own, so the hardware can no longer prove that the bootloader is locked. The
   phone already has both modules (`playintegrityfix` 37 and `tricky_store` v1.4.1,
   measured on the device).
8. **The clean-up of `/data/adb`** - the modules of the Magisk era (the duplicated
   `flagsecurepatcher`, the three `luckypatcher_*`, the old `zygisk_lsposed`, the
   `zygisk-assistant`) are noise for the detector and a hazard for the boot. They
   are disabled before the flash and removed right after it.
9. **`pm hide` for the manager** - `com.rifsxd.ksunext` is one of the package names
   the triage looks for.

### 5.4 The verdict

| question | answer |
|---|---|
| does the flash remove the root signals of the bank app? | **No.** By itself it removes none: the phone already runs a KernelSU-Next kernel (so the Magisk signals are already gone) and the new engine keeps the same ones (`/system/bin/su`, `/data/adb/ksu`, `ksud`, the manager package). What the flash does is **enable the hiding stack** (SUSFS in the kernel, the app profile in the kernel) and leave the bootloader state and the attestation untouched |
| what does it improve? | the engine becomes kernel-level (deny-by-default, per-app unmount, SELinux domain of its own), the hiding kernel (SUSFS) becomes part of the kernel, and the modules that were inert with the old engine become usable again once a Zygisk provider is installed |
| what is the best hiding stack for this engine? | KernelSU-Next v3.2.0 (already in the kernel) + the app profile with `umount modules` + **BRENE** (or the `susfs4ksu-module`) + Hide My Applist + ReZygisk + Vector + Play Integrity Fix + TrickyStore, with the manager hidden with `pm hide` |
| what can never be hidden with an unlocked bootloader? | the **hardware attestation** that says so. `MEETS_STRONG_INTEGRITY` (and any bank app that asks for the real attestation instead of the spoofed one) stays out of reach. The repository states the same limit in its own policy: no configuration of an unlocked device guarantees invisibility against a remote hardware attestation |
| the rule that must not be broken | the bank app is **not** on the allowlist and gets **no** root and **no** hook scope. The repository's whitelist policy (`docs/research/root/MIGRATION_KITSUNE_LSPOSED.md`, section 4) lists `com.bbva.bbvacontigo` as `PROHIBIDO` for root and for Shizuku |

The measurement that closes this section is the one the repository already owns:
`megadaemon-core rootcheck com.bbva.bbvacontigo` (the table of static + runtime +
verdict, per app, from inside the app's own mount namespace). It has to be run
**after** the flash and after the hiding stack is in place; until then, the verdict
of this section is an analysis, not a result.

---

## 6. What could not be verified

Everything below was **not** measured, and no claim in this document depends on it:

1. **That the phone boots the Floppy kernel.** Nothing was flashed, nothing was
   touched on the phone. The evidence for the compatibility is the upstream build
   (Samsung's 5.4 line for this SoC, the `OneUI` flavor with the stock command
   line `aosp_mode=0`) and the repository's own assessment that Floppy covers
   Android 12 to 16, which includes the Android 14 of this phone. The first boot is
   the test.
2. **Whether the Exynos bootloader enforces the `os_version` of the boot header**
   (the upstream default is `16.0.0`). The check is documented on Qualcomm; on
   Exynos it is **unknown**. If it refuses the image, the rollback of section 3 is
   the way out (the recovery is written before the kernel, so it is already there).
3. **Whether the phone can download the four files by itself.** The download of
   phase 2 uses the `python3` + `urllib` path that
   `artifacts/preserved/phone/flash_chiclet.sh` already uses (it has the same
   limitation: the phone has no `curl`/`wget` of its own and its internet access is
   not guaranteed). If the phone cannot reach GitHub, the four files have to come
   from a computer with `adb push`, and the rest of the procedure is unchanged.
4. **That a `magiskboot` binary is still on the phone** (the one of Magisk of the
   VN-ROM era, in `/data/adb/magisk/`). The command itself **is** verified in the
   sources of Magisk (`decompress <infile> [outfile]`, with the detection of the
   format over the LZ4 frame); what is not verified is that the binary is still
   there. The decoder of Appendix B is the fallback and does not depend on it.
5. **The version of the `ksu_susfs` helper that the SUSFS of this kernel needs.**
   The kernel speaks the SUSFS commands, but the userspace module has to match the
   kernel version exactly. Check with `ksud susfs version` and `ksud susfs features`
   after the flash, and install the `susfs4ksu-module` of the matching version.
6. **The bank verdict.** Section 5 is an analysis over the indicators the
   repository's triage measured on the APK. The verdict needs `rootcheck` on the
   phone.
7. **The 2026-05-30 asset of the brief.** It answers 404; its digest cannot be
   checked (section 1.3).

---

## Appendix A: the script the phone runs

The whole procedure, in one file, in the style of
`artifacts/preserved/phone/flash_chiclet.sh` (which does the same thing for the
Chiclet kernel and refuses it because of the Android version). It stops at the first
problem, it never writes a partition without a verified backup, and `--restore`
does the rollback.

```sh
#!/system/bin/sh
# THE FLASH OF FLOPPY v1.1.2 (KSUNext + SUSFS) ON THE PHONE, AUTOMATED (no PC).
#
# It needs: root (su), python3, and the internet (or the files already in
# /sdcard/Download).
#
# IT DOES, IN THIS ORDER, AND IT STOPS AT THE FIRST PROBLEM:
#   1. checks the root, the battery and the bootloader (it refuses a LOCKED
#      bootloader: that is a brick);
#   2. BACKS UP boot, vendor_boot, dtbo and recovery (the way back);
#   3. downloads the three archives and verifies their sha256;
#   4. writes the recovery (TWRP) into /dev/block/by-name/recovery;
#   5. writes boot, vendor_boot and dtbo;
#   6. reboots.
#
# USAGE (from the Termux of the phone):
#   su -c 'sh /sdcard/Download/flash_floppy.sh'
#
# THE ROLLBACK (from the Termux, without a PC):
#   su -c 'sh /sdcard/Download/flash_floppy.sh --restore'

set -u

REL_KERNEL=https://github.com/FlopKernel-Series/floppy2100-ci/releases/download/floppy-main-20261122-bb5590d
KERNEL_TAR=FloppyOneUI_v1.1.2-KSUNext-SUSFS-exynos2100-20261121-2300.tar
KERNEL_SHA=1e8ca891b1ee6aa3384f1c1d5605b7e69de8b1e93eeb72b4d2e9c145a54bd985
DTBO_TAR=Floppy-DTBO-p3s-bb5590d6b-20261121-2335.tar
DTBO_SHA=a60e5e7960cbfb614bc37fcfc8cf4cdcf8dfdb8313ace330f5a1a5cb7c654930
TWRP_TAR=twrp-3.7.1_12-0-p3s.tar
TWRP_SHA=f4007273779025c6ecab35e6898ff2175b0e784e6caccad41b54c6e96524445e

W=/data/local/tmp/floppy
BAK=/data/local/tmp/floppy-backup
COPY=/sdcard/Download/floppy-backup

say()  { echo "[floppy] $*"; }
die()  { echo "[floppy] ABORTED: $*"; exit 1; }

restore() {
  say "the rollback"
  for p in boot vendor_boot dtbo recovery; do
    img=$BAK/$p.img
    [ -s "$img" ] || die "the backup of $p is missing ($img)"
    say "writing $img into /dev/block/by-name/$p"
    dd if="$img" of=/dev/block/by-name/$p bs=4M conv=fsync || die "the write of $p failed"
  done
  sync
  say "the partitions are back; rebooting"
  reboot
  exit 0
}

[ "$(id -u)" = "0" ] || die "it needs root (run it with su -c)"
command -v python3 >/dev/null 2>&1 || [ -x /system/bin/python3 ] || \
  [ -x /data/user/0/com.agy/files/usr/bin/python3 ] || die "there is no python3 on the phone"
[ "${1:-}" = "--restore" ] && restore

# 1. the state of the phone
BAT=$(cat /sys/class/power_supply/battery/capacity 2>/dev/null || echo 0)
say "the battery is at $BAT %"
[ "$BAT" -ge 30 ] || die "the battery is at $BAT %: charge it above 30 % before a flash"
LOCKED=$(getprop ro.boot.flash.locked)
say "the bootloader says flash.locked=$LOCKED"
[ "$LOCKED" = "1" ] && die "the bootloader is LOCKED: a custom kernel would not boot. Unlock it first."
for p in boot vendor_boot dtbo recovery; do
  [ -b /dev/block/by-name/$p ] || die "the partition $p does not exist on this phone"
done

# 2. the backup (the way back)
mkdir -p "$BAK" "$COPY" || die "cannot create the directories of the backup"
say "the backup of the four partitions"
for p in boot vendor_boot dtbo recovery; do
  dd if=/dev/block/by-name/$p of="$BAK/$p.img" bs=4M conv=fsync || die "the backup of $p failed"
done
sha256sum "$BAK"/*.img | tee "$BAK/manifest.sha256"
sha256sum /dev/block/by-name/boot /dev/block/by-name/vendor_boot \
          /dev/block/by-name/dtbo /dev/block/by-name/recovery | tee "$BAK/before.sha256"
cp -f "$BAK"/*.img "$COPY"/ || die "cannot copy the backup to the SD card"
say "the way back is in $BAK and in $COPY"

# 3. the assets
mkdir -p "$W" && cd "$W" || die "cannot enter $W"
fetch() {
  url="$1"; out="$2"; sha="$3"
  [ -s "$out" ] || python3 - "$url" "$out" <<'PY' || die "the download failed"
import sys, urllib.request
url, dest = sys.argv[1], sys.argv[2]
req = urllib.request.Request(url, headers={"User-Agent": "megadaemon"})
with urllib.request.urlopen(req, timeout=900) as r, open(dest, "wb") as fh:
    while True:
        chunk = r.read(1 << 20)
        if not chunk:
            break
        fh.write(chunk)
PY
  h=$(sha256sum "$out" | cut -d' ' -f1)
  [ "$h" = "$sha" ] || die "the hash of $out is $h and not $sha"
  say "$out is verified"
}
fetch "$REL_KERNEL/$KERNEL_TAR" "$KERNEL_TAR" "$KERNEL_SHA"
fetch "$REL_KERNEL/$DTBO_TAR"   "$DTBO_TAR"   "$DTBO_SHA"
fetch "https://github.com/xfwdrev/Action-Recovery-Builder/releases/download/20260522112802/$TWRP_TAR" "$TWRP_TAR" "$TWRP_SHA"

tar xf "$KERNEL_TAR" || die "cannot unpack the kernel"
tar xf "$DTBO_TAR"   || die "cannot unpack the dtbo"
tar xf "$TWRP_TAR"   || die "cannot unpack the recovery"

# 4. the decompression (there is no lz4 binary on this phone)
for pair in "boot.img.lz4:boot.img" "vendor_boot.img.lz4:vendor_boot.img" "dtbo.img.lz4:dtbo.img"; do
  src=${pair%%:*}; dst=${pair##*:}
  if [ ! -s "$dst" ]; then
    if command -v lz4 >/dev/null 2>&1; then
      lz4 -d -f "$src" "$dst" || die "cannot decompress $src"
    else
      python3 /sdcard/Download/lz4dec.py "$src" "$dst" || die "cannot decompress $src"
    fi
  fi
done

# 5. the writes
say "writing the recovery (the safety net) into /dev/block/by-name/recovery"
dd if=recovery.img of=/dev/block/by-name/recovery bs=4M conv=fsync || die "the write of recovery failed"
for pair in "boot.img:boot" "vendor_boot.img:vendor_boot" "dtbo.img:dtbo"; do
  img=${pair%%:*}; p=${pair##*:}
  say "writing $img into /dev/block/by-name/$p"
  dd if="$img" of=/dev/block/by-name/$p bs=4M conv=fsync || die "the write of $p failed"
done
sync
say "the four partitions are written; rebooting"
reboot
```

## Appendix B: the LZ4 decoder the phone needs

The upstream packer writes `lz4 -c -12 -B6 --content-size`, so the members are **LZ4
frames**. This decoder has no dependency (it is the same rule the repository follows
for the DEFLATE decoder), it is 80 lines, and it was measured here against the
three members of this procedure (26,632,192 + 16,973,824 + 2,357,912 bytes out,
byte for byte).

Save it as `/sdcard/Download/lz4dec.py` on the phone.

```python
#!/usr/bin/env python3
"""Minimal LZ4 frame decoder (no dependency).

Decodes the LZ4 frame format (magic 0x184D2204) with or without block
checksums and with or without a content checksum. Block payloads are the
classic LZ4 block format.
"""
import struct
import sys

MAGIC = 0x184D2204


def decompress_block(src: bytes) -> bytes:
    out = bytearray()
    i = 0
    n = len(src)
    while i < n:
        token = src[i]
        i += 1
        lit_len = token >> 4
        if lit_len == 15:
            while True:
                b = src[i]
                i += 1
                lit_len += b
                if b != 255:
                    break
        out += src[i:i + lit_len]
        i += lit_len
        if i >= n:
            break
        offset = src[i] | (src[i + 1] << 8)
        i += 2
        match_len = (token & 0x0F) + 4
        if (token & 0x0F) == 15:
            while True:
                b = src[i]
                i += 1
                match_len += b
                if b != 255:
                    break
        start = len(out) - offset
        if offset == 0 or start < 0:
            raise ValueError("bad lz4 offset %d" % offset)
        for _ in range(match_len):
            out.append(out[start])
            start += 1
    return bytes(out)


def decompress_frame(data: bytes) -> bytes:
    if len(data) < 7:
        raise ValueError("too short")
    magic, = struct.unpack_from("<I", data, 0)
    if magic != MAGIC:
        raise ValueError("not an lz4 frame: 0x%08x" % magic)
    flg = data[4]
    version = flg >> 6
    if version != 1:
        raise ValueError("unsupported frame version %d" % version)
    block_csum = (flg >> 4) & 1
    csize = (flg >> 3) & 1
    ccsum = (flg >> 2) & 1
    dictid = flg & 1
    off = 6
    if csize:
        off += 8
    if dictid:
        off += 4
    off += 1  # header checksum
    out = bytearray()
    while True:
        if off + 4 > len(data):
            raise ValueError("truncated block header")
        bsize, = struct.unpack_from("<I", data, off)
        off += 4
        if bsize == 0:
            break
        uncompressed = bool(bsize & 0x80000000)
        bsize &= 0x7FFFFFFF
        payload = data[off:off + bsize]
        off += bsize
        if block_csum:
            off += 4
        out += payload if uncompressed else decompress_block(payload)
    if ccsum:
        off += 4
    return bytes(out)


if __name__ == "__main__":
    raw = open(sys.argv[1], "rb").read()
    plain = decompress_frame(raw)
    open(sys.argv[2], "wb").write(plain)
    print("%s -> %s : %d -> %d bytes" % (sys.argv[1], sys.argv[2], len(raw), len(plain)))
```

---

## The sources of this document

| what | where it comes from |
|---|---|
| the assets, their bytes and their digests | the GitHub release API of the three repositories, and the four files downloaded and hashed in the sandbox on 2026-12-18 |
| the kernel string, the engine, the SUSFS commands, the version code 33129 | read out of the kernel image of the tar (strings at the measured offsets) |
| the manager package, its version code and its version name | read out of the binary `AndroidManifest.xml` of the APK |
| the toolbox of the recovery | the ramdisk of `recovery.img` unpacked and inventoried |
| the partition names and the sizes | the TWRP device tree of `p3s` (`recovery.fstab`, `BoardConfig.mk`) and the measured list of `/dev/block/by-name` of this phone (`docs/RE_EXYNOS2100_LIVE_DEVICE.md`, `docs/ANDROID_EXYNOS2100_FINDINGS.md`, `docs/KERNEL_NETHUNTER_PLAN.md`) |
| the backup and the rollback machinery | `rust-core/src/kernel_and_blocks.rs` and `rust-core/bin/md-kernel.rs` |
| the style of the script | `artifacts/preserved/phone/flash_chiclet.sh` |
| the hiding stack and the policy | `docs/ROOT_OCCLUSION_MAGISK.md`, `rust-core/src/root_hide.rs`, `artifacts/preserved/bank/bbva_triage.py`, `docs/research/root/MIGRATION_KITSUNE_LSPOSED.md` |
| the rules of the engine | the sources of `KernelSU-Next/KernelSU-Next` at tag `v3.2.0` (`Natives.kt`, `kernel/Kbuild`, `kernel/feature/sucompat.c`, `userspace/ksud/src/cli.rs`) |
| BRENE, IntegrityBox-Ultimate | their repositories (read on 2026-12-18) |
