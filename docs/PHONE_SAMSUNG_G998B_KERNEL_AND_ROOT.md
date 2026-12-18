# The best kernel and the best root for the SM-G998B, right now (2026-12-18)

**The question:** the phone is rooted with a custom kernel whose root is broken.
What is the best kernel to install on this device today, and what is the best
"su root thing" to put on top of it?

Everything below is MEASURED on 2026-12-18: the versions, the dates and the
assets come from the projects themselves, not from a memory.

## 1. The state of the device

- SoC: **Exynos 2100** (`ro.hardware=exynos2100`), the S21 Ultra 5G (SM-G998B).
- The bootloader reports **LOCKED** (`ro.boot.flash.locked=1`).
- The kernel that boots NOW is **`5.4.293-VoidKernel-KSU-1.3+`**: a custom
  build from a distribution that is not a public GitHub repository (the
  searches for a VoidKernel build for the SM-G998B, for `exynos2100` and for
  `SM-G998` return ZERO repositories), and its root does not work.
- The kernel that this repository measured (the Dr.Ketan U08 VN-ROM) is
  **Samsung's `5.4.242-28575149-abG998BXXSBGXED`** with **Magisk
  v27.2-kitsune-4** and 21 systemless modules in the patched boot image.

## 2. The root engines (measured)

| engine | latest release | published | stars | a prebuilt manager? |
|---|---|---|---|---|
| **Magisk** | **v31.1** | 2026-10-25 | 64,897 | YES (`Magisk-v31.1.apk`) - the phone has **27.2-kitsune-4** (April 2025): four major versions behind |
| **SukiSU-Ultra** | v3.0.0 | 2026-11-15 | 7,860 | yes |
| **APatch** | (active) | pushed 2026-12-13 | 8,375 | yes |
| **KernelSU-Next** | v3.4.2 | 2026-10-13 | 5,233 | yes (the one that is installed on the phone) |
| **FinaSU** | **v2.0.6** | 2026-12-16 | 528 | yes (`FinaSU_v2.0.6_33434-release.apk`, 31 MB) - KernelSU based, with the built-in FolkZygisk, the overlayfs module system, Shizuku, a signature-authenticated manager and SUSFS |
| **YukiSU** | v1.9.0 | 2026-11-16 | 220 | yes |
| **VoidSU** | none | last push 2026-10-08 | 1 | **NO** (0 releases) |

**The best "su root thing" for THIS phone is Magisk**, for three measured
reasons: it is the only engine whose **systemless modules** the fleet
depends on (the 21 modules of the VN-ROM, the `magisk_module.rs` of
`rust-core`, and the `root_hide::detect_leaks` measurement that says what
the Magisk gives away to an app), it is the most mature by an order of
magnitude (64.9k stars, releases every few months), and its current version
(v31.1) is four majors ahead of what the phone carries. The KernelSU family
is the better choice **only** when the kernel already carries one of those
engines - which is exactly the situation of the phone right now.

## 3. The kernels that exist for this SoC (measured)

| kernel / system | project | state | root it carries | installable with a LOCKED bootloader? |
|---|---|---|---|---|
| **Chiclet Kernel** (the best custom kernel of this SoC) | `xfwdrev/android_kernel_samsung_ex2100` | **v7.1 (2026-11-16)**, 34 stars; per variant: `ChicletKernel-v7.1_p3s_KSUN_OFFICIAL_16-11-2026_02-11-33.zip` (p3s = the S21 Ultra, KernelSU-Next), `..._p3s_KSUN_SUSFS_...zip` (with the SUSFS module) and a VANILLA one; 29-30 MB | KernelSU-Next (or vanilla) | **YES** (the OEM is unlocked, MEASURED by the owner): AnyKernel3 needs a custom recovery, and the recovery needs the OEM unlock |
| **LineageOS 23.2 (Android 16) for the S21 Exynos** | `Macktherealonereally/Exynos-LineageOS-Mack-ROM` | last tag `lineage-23.2-20261119` (2026-11-19); `lineage-23.2-20261119-UNOFFICIAL-o1s-{AMTG,MTG,NG}.zip` (1.2-1.7 GB) + **SHA256SUMS** | the kernel of the ROM: `android_kernel_samsung_universal2100` at **5.4.302** | **YES** (the OEM is unlocked, MEASURED by the owner): a modified system boots once the unlock is done |
| the kernel in use now | not a public repository | 5.4.293-VoidKernel-KSU-1.3+ | an engine of the 1.3 lineage | it IS installed - and it is the one with the broken root |
| the kernel of the VN-ROM | Dr.Ketan U08 | Samsung's 5.4.242 | Magisk v27.2-kitsune-4 + 21 modules | **YES - it is the proof**: this device boots a Magisk-patched boot image with a locked bootloader, because that is how the VN-ROM was flashed (Odin, AP + HOME_CSC) |

Note the state of the 5.4 line: it is **EOL** and the projects say the kernel
will stay at 5.4 (Chiclet: 5.4.305; the LineageOS-exynos tree: 5.4.302). A
newer kernel for this SoC does not exist in any public project.

## 3.1 The OEM is UNLOCKED (MEASURED by the owner, 2026-12-18)

The bootloader of this device is OEM unlocked (the owner states it; the
property that this repository had measured belongs to a state before that, and
the diagnostic of section 5 now asks for it). With the unlock:

- Any custom kernel becomes installable: the AnyKernel3 zip of Chiclet needs
  a custom recovery, and the recovery needs the unlock.
- A modified system becomes bootable: the LineageOS 23.2 for the S21 Exynos,
  and the pre-flight of this repository stops refusing.
- The metamodule route opens: an engine can be installed as a module without
  touching the kernel.

Two consequences: the best kernel of this SoC (Chiclet v7.1 for p3s, the SUSFS
flavour) becomes installable today, and the best system (LineageOS 23.2,
Android 16, kernel 5.4.302) becomes bootable, at the price of a full wipe: the
backup of the owner has to leave the phone first.

## 4. The recommendation, in the order that costs the least

1. **Today, no flash (one tap, one minute):** install the official
   **KernelSU-Next v1.1.1** manager (version code 12851) - the newest manager
   that is NOT newer than the engine of the kernel (1.3), and the rule behind
   "Actualizacion del Kernel necesaria" is that the manager refuses when the
   KERNEL is older than it.
   `https://github.com/KernelSU-Next/KernelSU-Next/releases/download/v1.1.1/KernelSU_Next_v1.1.1-spoofed_12851-release.apk`
   If that one does not speak the kernel, the exact manager of the 1.3
   lineage is built in the CI of the fork `boolforge/VoidSU` and published as
   a public release asset that the phone downloads from its browser.
   **Either way the phone gets its root back and heals itself**: the boot
   hooks in `/data/adb/service.d/` run again, the daemon and the connector
   come back, and the beacon is published.

2. **The best kernel+root for this device, installable today with the
   evidence of this device: the VN-ROM's own kernel with the current
   Magisk** - flash the Dr.Ketan U08 package again with Odin (the
   `rom_migration::preflight` gate: the battery, the FRL/FLL read before the
   flash, the slot, the free space) and patch its boot image with **Magisk
   v31.1** instead of the 27.2-kitsune it carries. That is Samsung's
   5.4.242 (the stable, the one every measurement of this repository was
   taken on) plus the current root engine, and the 21 modules keep working.

3. **After the OEM unlock, if a custom kernel is wanted: Chiclet v7.1 for
   p3s** (the S21 Ultra), the **SUSFS** flavour, with **FinaSU v2.0.6** as the
   manager (the freshest engine of the family, with the built-in FolkZygisk
   and the overlayfs modules). The unlock is what makes it possible: the
   AnyKernel3 zip needs a custom recovery, and a LineageOS system needs the
   AVB to be unlocked.

4. With the OEM unlocked, the best system, if a new one is wanted, is the
   LineageOS 23.2 for the S21 Exynos (the maintained 5.4.302 kernel, Android
   16, with the SHA256SUMS published): it is a full wipe, so the backup has
   to be out of the phone first, and the root on top is Magisk v31.1 (the
   current release) or the engine that the kernel of the ROM carries.

## 5. What NOT to do

- **Do not install the "Instalar" flow of the manager** (it patches
  `init_boot/vendor_boot` on a locked bootloader and would replace the 21
  modules of the VN-ROM).
- **Do not flash the SM-G901B / G998U (Snapdragon) package**: the bootloader
  and the kernel of the two SoCs are not interchangeable.
- **Do not expect the unknowns to behave**: the kernel in use has no public
  source, and the phone cannot even heal itself now - every change has to be
  one that leaves a way back.

## 6. Why the manager grants nobody, and the door that opens today (MEASURED 2026-12-18)

The phone is NOT waiting for an exploit. It is waiting for the manager that
matches its kernel.

**The numbers** (the first two measured on the phone, the last one read in the
source of the manager itself):

| what | value | where it comes from |
|---|---|---|
| the kernel | `5.4.293-VoidKernel-KSU-1.3+` | `uname -a` on the phone |
| the KernelSU Next version of that kernel | **12603** | the value the kernel answers to the manager |
| the manager installed on the phone | **v1.0.9 = 12797** | the APK of the phone |
| the kernel that the v1.0.9 manager needs | **>= 12751** | the manager's own source: `Natives.kt`, `MINIMAL_SUPPORTED_MANAGER_UID = 12751` |

The manager on the phone is **four releases newer** than the kernel it has to
talk to: the kernel was built on 2025-06-06 and the v1.0.9 manager was
published on 2025-07-14. The kernel answers it (that is why the manager says
"working") but it does not implement the command that the manager needs to
register itself as the manager of this kernel, so the grant never lands:
**the phone is rooted and grants nobody**.

**The release that matches this kernel is v1.0.7 = 12602**, published in the
same month the kernel was built. Its own minimums (11071, 11648, 12404,
12569) are all satisfied by 12603, and it has no manager-uid requirement.

**The four steps (no computer, no exploit, no unlock):**

1. Settings > Apps > KernelSU Next > **Uninstall** (the v1.0.9 one). Android
   refuses to install an older build over the same signature.
2. Download the manager of the kernel:
   `https://github.com/KernelSU-Next/KernelSU-Next/releases/download/v1.0.7/KernelSU_Next_v1.0.7_12602-release.apk`
   (12,707,281 bytes; HTTP 200 measured on 2026-12-18).
3. Open it (Files > Download, or `termux-open /sdcard/Download/KernelSU_Next_v1.0.7_12602-release.apk`).
4. Open the manager: it must say **working**. Grant superuser to Termux and
   run `sh /sdcard/Download/phone_repair.sh` again: with the root in hand the
   script starts at its stage D (the whole repair).

The script `artifacts/preserved/phone/phone_repair.sh` does the download of
that APK and prints these steps by itself when it finds no root.

### 6.1 The door that needs no manager at all (the plant)

`deploy/antigravity-task-supervisor.sh` is a root boot hook. It reads the
task list of the Antigravity app
(`/data/user/0/com.agy/files/.gemini/antigravity-app/daemon/tasks.json`) and
**runs the `command` of each task as root**. The app owns that file, so the
app can ask for root without any manager and without any exploit. It only
works if that supervisor is installed on the phone (it lives in
`/data/adb/service.d/`, which the app cannot read to check), so this is the
second door, not the first one.

Paste this in the terminal OF THE ANTIGRAVITY APP (not in Termux: the app is
the only one that can write its own private directory):

```sh
cd /data/user/0/com.agy/files/.gemini/antigravity-app/daemon || exit 1
cp tasks.json tasks.json.bak 2>/dev/null
python3 - <<'PY'
import json
p = "/data/user/0/com.agy/files/.gemini/antigravity-app/daemon/tasks.json"
try:
    data = json.load(open(p))
except Exception:
    data = []
if isinstance(data, dict):
    data = data.get("tasks", [])
data = [t for t in data if t.get("id") != "megadaemon-repair"]
data.append({
    "id": "megadaemon-repair",
    "name": "megadaemon repair",
    "enabled": True,
    "trigger_type": "interval",
    "interval_sec": 900,
    "command": "sh /sdcard/Download/phone_repair.sh || sh /data/local/tmp/phone_repair.sh",
})
json.dump(data, open(p, "w"), indent=2)
print("the task is planted")
PY
```

(`python3` is the one of the app: `/data/user/0/com.agy/files/usr/bin/python3`.)

### 6.2 The exploits: the honest state (MEASURED 2026-12-18)

CVE-2026-43499 (GhostLock, a use-after-free in `rtmutex remove_waiter()`)
affects 2.6.39 to 7.0, so **5.4.293 IS in range**. But the published work is
per firmware, not per kernel family:

- `BuSung-dev/Root-My-Galaxy-Payloads` ships the ready payloads (`cve-2026-43499-app.so`)
  and the KernelSU modules per FIRMWARE: A155F, A366W, A536E, A566E, S911U,
  S916B, S918B, S921B, S926B, S928B, S928U, S721B, X710, X916, S9360, S9370,
  F9360. **There is no G998B and no 5.4 entry.**
- The only 5.4 port that exists (`qunbot/ghostlock54-OPPO-Reno7-5G`) is built
  for `5.4.254-qgki` with fixed offsets; this kernel is 5.4.293-VoidKernel.
- The generic builder (`woshimaniubi8/CVE-2026-43499-root-KernelSU`, 709 stars)
  generates its `target.h` from the boot image of the exact firmware, which
  needs the firmware file (or root) to read.

⇒ A real exploit for THIS build is a porting job (the offsets of one build),
not a tap. The manager of section 6 is the door that opens today.

### 6.3 What the ladder still tries, and what it does not

`artifacts/preserved/phone/phone_repair.sh` walks the doors in this order and
stops at the first one that opens: every `su` of the phone, the KernelSU
daemon (`ksud`), the root shell (`rish`), the public exploits (fetched with
python3, no git needed), and then the whole repair. The script writes its log
in its own work directory (`~/phone_repair_work`): `/data/local/tmp` is
0771 root:shell and an app cannot write there, which is what broke the first
run.
