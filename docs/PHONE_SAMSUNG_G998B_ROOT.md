# The root of the SM-G998B: what broke, how it is fixed, and how it is verified

**Status (2026-12-18, MEASURED):** the phone has NO working root. The boot
hooks that bring the daemon and the connector back do not run, so the phone
cannot heal itself and the whole fleet lost its way in.

## 1. What the phone is running now (from the screen of the owner)

```
KernelSU-Next  "Funcionando"  BUILT-IN (GKI1)  SU COMPAT DESHABILITADO
  "Actualizacion del Kernel necesaria"
  "Error al conceder root! Pulse para reiniciar el gestor."
  Version del gestor: v3.4.2-spoofed (33355-5)
  Metodo de intercepcion: Unknown
  Metamodulo en uso: No instalado
  Version del kernel: 5.4.293-VoidKernel-KSU-1.3+ (aarch64)
  Version de Android: 14 (34)   ABI: arm64-v8a, armeabi-v7a, armeabi
  SELinux: Estricto            Seccomp: Filter
```

**The kernel is NOT the one this repository measured.** The kernel of the
Dr.Ketan U08 VN-ROM was `5.4.242-28575149-abG998BXXSBGXED` (Samsung's, with
Magisk inside the boot image). The running kernel is
`5.4.293-VoidKernel-KSU-1.3+`: a custom VoidKernel build that carries a
root engine reporting `KSU-1.3`.

## 2. The chain of causes (each link measured)

1. **The kernel was replaced.** The boot image of the VN-ROM held Magisk
   27.2-kitsune and 21 modules (playintegrityfix, tricky_store, ...). A kernel
   swap takes Magisk's userspace with it: `magiskd` and Magisk's `su` live in
   the ramdisk, not in `/data`.
2. **Therefore `su` is gone.** The boot hooks live in
   `/data/adb/service.d/` and run as root at boot: with no `su`, they never
   run, so the daemon and the Cloudflare connector never come back. MEASURED:
   the beacon's `ssh_user` changed from `root` to `u0_a1573` at 03:07:56Z -
   the publisher of the beacon was already an unprivileged user by then.
3. **The manager that is installed cannot talk to that kernel.** The installed
   one is **KernelSU-Next v3.4.2** (version code 33355-5). Both the plain and
   the `-spoofed` APKs are OFFICIAL assets of the KernelSU-Next releases
   (`KernelSU_Next_v3.4.0-spoofed_33294-release.apk` and
   `KernelSU_Next_v3.4.0_33294-release.apk`), so "spoofed" is the official
   build that hides the root from the apps - it is not a broken artifact. The
   rule behind "Actualizacion del Kernel necesaria" is that **the manager
   refuses when the kernel is older than it**: the manager is 3.4.2 and the
   kernel announces 1.3, so it asks for a kernel update and then refuses to
   grant root.

## 3. Which engine is inside the kernel (measured, and one thing NOT assumed)

The banner names the engine's version, not its project. What the sources say:

| candidate | project | state (measured) | prebuilt manager? | verdict for this phone |
|---|---|---|---|---|
| KernelSU-Next | `KernelSU-Next/KernelSU-Next` | 17 releases: `v3.4.2 ... v3.0.0` and `v1.1.1 ... v1.0.3`; the kernel side computes `KSU_VERSION = 30000 + git + 200` (the 3.x space) | YES, every release ships the manager (plain and `-spoofed`) | the installed manager is v3.4.2 (33355) → it wants a kernel of the 3.x space; the kernel says 1.3 → mismatch |
| FinaSU | `LyraVoid/FinaSU` | 528 stars, pushed 2026-12-16, 4 releases; the manager APK (v2.0.6, 33434), the kernel bundle, ksuinit and 18 `.ko` modules | YES (published 2026-12-16) | **RULED OUT as the engine of the kernel**: its modules cover android12-5.10 up to android17-6.18 and **none for 5.4**, and the phone runs 5.4.293 |
| VoidSU | `heySaish/VoidSU` | 1 star, last push 2026-10-08, **0 releases**; its kernel IS KernelSU-Next based (the same `KSU_VERSION` arithmetic in its `kernel/Kbuild`) | **NO** (no release asset at all) | plausible but NOT proven: the "VoidKernel" naming is theirs, and a fork can carry its own numbering (1.3) |
| YukiSU | `Anatdx/YukiSU` | cited by FinaSU as the "dynamic manager reference" | - | another KernelSU-Next fork |
| Magisk 27.2-kitsune | the phone | the file system of the fleet (21 systemless modules) | the app is installed | was the root; its userspace died with the kernel swap |
| APatch | - | a different mechanism (not a KernelSU fork) | - | not applicable |

**A correction to a previous version of this document:** the repository
`pissarro-development/VoidKernel-Releases` is **NOT** the source of this
kernel. Its own README says it is for the **Redmi Note 11 Pro+ 5G**
(pissarro, MediaTek Dimensity 920), a different device from the SM-G998B
(Exynos 2100). The searches for a VoidKernel build for the SM-G998B, for
`exynos2100` and for `SM-G998` return **zero** repositories, so the kernel of
this phone comes from a distribution that is not a public GitHub repository
(the same SourceForge / Telegram channels that carry the Redmi builds).

**So the engine is identified EMPIRICALLY, by trying a manager whose version
is not newer than the kernel's 1.3.** The newest official manager of that era
is **KernelSU-Next v1.1.1** (version code 12851):

```
https://github.com/KernelSU-Next/KernelSU-Next/releases/download/v1.1.1/KernelSU_Next_v1.1.1-spoofed_12851-release.apk
```

(the `-spoofed` one, 17.7 MB: it is the official build that hides the root
from the apps. The plain `KernelSU_Next_v1.1.1_12851-release.apk` is the same
without the hiding.) Open it in the browser of the phone, allow the install,
open the manager: if it says "Funcionando" and grants `su`, the root is fixed
and the boot hooks bring the daemon and the connector back by themselves.

If that manager does not talk to the kernel, the exact manager has to be
BUILT: the source is `heySaish/VoidSU` (the manager lives in its
`manager/` directory with a `build.sh`) and it is being built in the CI of
the fork `boolforge/VoidSU`, published as a public release asset that the
phone downloads from its browser.


## 3.2 The engine of the phone, IDENTIFIED (the owner gave the thread)

The XDA thread of the kernel (the VoidKernel for the S21 series, S21+, S21FE
and S21 Ultra; 'Kernel with KernelSU Next and susfs'; the variants o1s, t2s,
p3s and r9s) points at the source: the repository
any444v/android_kernel_samsung_universal2100, whose newest release is 1.3
(2025-06-06) with the asset VoidKernel-p3s-KSU-1.3.zip (25.3 MB): the kernel
is 5.4.293 and it carries KernelSU Next 1.3 with SuSFS.  The banner of the
phone (5.4.293-VoidKernel-KSU-1.3+) IS that build.

Three consequences, all measured:

1. The engine is KernelSU Next 1.3, not VoidSU and not FinaSU (whose modules
   do not cover 5.4).  The manager that the phone needs is the one of the 1.3
   line that the thread links ('Get the KernelSU Next apk from here, then
   install the susfs module').  KernelSU-Next has no v1.3 release of its own
   (its releases go v1.1.1 to v3.4.2), and the official v1.1.1 (code 12851) is
   OLDER than the kernel, which is the direction the version check accepts.
2. The project is 18 months old (last push 2025-06-06, 7 stars) and there is
   no newer VoidKernel for this SoC: the phone runs the newest build that
   exists, and that is the price of a custom kernel nobody maintains.
3. The cheapest repair touches no partition at all: install the manager of
   the 1.3 line and the phone heals itself (the boot hooks, the daemon, the
   connector, the beacon) and Vecotr keeps hooking, because it runs on the
   SuSFS stack that the kernel already carries.


## 3.3 The manager that talks to this kernel (the version codes, measured)

The manager of the phone reads the kernel and prints its version code:
**12603** (the header of the app: 'Version Unknown (12603-0)').  The rule of
KernelSU-Next is that the manager refuses when the KERNEL is older than it
('Actualizacion del Kernel necesaria'), so the manager has to be OLDER OR
EQUAL to 12603.

The official managers, newest first, with their codes: 33355 (v3.4.2),
33333, 33294, 33214, 33129, 33024, 32967 (the 3.x line), 12862 (v1.1.0) and
12851 (v1.1.1).  **The oldest official manager is 12851, which is NEWER than
12603**: there is no official release that can talk to this kernel, and the
v1.0.x line that carried the 12603 code is no longer published.  That is why
the thread of the kernel links a SPECIFIC manager ('Get the KernelSU Next apk
from here'): it is the build of the 1.3 line that this kernel integrates.

So the repair is: take the APK that the thread links, install it, and the
manager talks to the kernel.  No partition is touched, the kernel stays, and
the phone heals itself.

The SuSFS module (the Zygisk that Vecotr needs) is installed from the
manager itself; the module of the project is
ksu_module_susfs_1.5.2+.zip (sidex15/susfs4ksu-module, v1.5.2+_R28).

## 4. The two ways to get a fixed root (pick one, do NOT mix)

### Path A - keep the custom kernel, install a manager that speaks it

- The instant candidate is the official KernelSU-Next **v1.1.1** above (a
  download and a tap; no build, no CI, no PC).
- The exact one (the VoidSU manager of the 1.3 lineage) has to be built; the
  CI of the fork does that and publishes the APK as a public release asset.
- Cost: low. Risk: LOW for the data, but the phone keeps a custom kernel
  that this repository never measured, and the hiccups may come from it.

### Path B - restore the known-good state of the repository

Flash the **Dr.Ketan U08 VN-ROM** again with Odin: the EXYNOS 2100 package
(home_csc of the SAME region), AP + HOME_CSC, the phone in download mode, the
slot that the pre-flight names, and the anti-rollback file (FRL/FLL) read
BEFORE the flash. That restores the patched `boot.img` of the ROM, with
**Magisk 27.2-kitsune and the 21 modules**, and Samsung's
`5.4.242-28575149-abG998BXXSBGXED` kernel.

- The repository owns this flow: `rust-core/src/rom_migration.rs` has the
  `preflight` that refuses to flash under the battery threshold, that reads
  the FRL/FLL before the flash, that names the slot and that checks the free
  space of the data partition (a flash on a full disk is how the data of the
  owner is lost). `docs/RE_EXYNOS2100_ROMASTERS.md` has the step by step.
- The SM-G901B / G998U (Snapdragon) package MUST NOT be flashed on this
  device: the bootloader and the kernel of the two SoCs are not
  interchangeable.
- This is the state on which every measurement of this repository was taken
  (the memory exhaustion, the ANR loop, the cleanup), so it is the state that
  is KNOWN to work.

**Recommendation:** Path A with the v1.1.1 manager first (it costs one tap
and it keeps the custom kernel), and Path B if the phone still hiccups or the
manager does not speak the kernel.

## 5. The verification (one paste, in the Termux of the phone)

```bash
su -c "echo == KERNEL; head -1 /proc/version; echo == SU; ls -la /system/bin/su /system/xbin/su 2>/dev/null; echo == ROOT; id; echo == MAGISK; magisk -v; magisk -V; echo == MANAGERS; pm list packages | grep -iE 'magisk|kernelsu'; echo == MODULES; ls /data/adb/modules 2>/dev/null; echo == BOOT_HOOKS; ls /data/adb/service.d/ 2>/dev/null; echo == MEMORY; grep -E 'MemFree|MemAvailable|SwapFree' /proc/meminfo; echo == LOAD; cat /proc/loadavg; echo == ANR; ls /data/anr 2>/dev/null | wc -l" 2>&1 | head -70
```

- `ROOT` must answer `uid=0(root)`.
- `KERNEL` must be the kernel of the path that was chosen.
- `BOOT_HOOKS` must list `99-agy-bridge.sh` and `99-megadaemon.sh`: those
  are what bring the bridge and the connector back after a reboot.
- `MEMORY` and `LOAD` are the numbers of the freezes: the measured cause was
  the swap at 100 % (SwapFree 32 kB of 4.19 GB, 55 GB swapped out, 15,410,955
  major faults) and the ANR loop of Samsung's `HeavyFaceService` (that one is
  fixed: 65 traces and zero new ones in 62+ minutes).

## 6. The revert of everything that is in place now

- The cleanup of the phone (the 68 proven leftovers, the appops restrictions,
  the seven disabled KDE clients, the deleted files with their manifest) is in
  `artifacts/preserved/phone/phone_repair_bundle.tar.gz` as
  `phone_backup/restore.sh`, which reverts **each** change, including the
  reinstall of the removed packages (`pm install --user 0 <apk>`, with the
  APKs saved in `phone_backup/apks/`).
- The managers are applications, not partitions: `pm uninstall --user 0`
  of the package removes them and leaves the data alone.
- Nothing of this document changes a partition: only Path B does, and its
  pre-flight (`rom_migration::preflight`) is the gate that decides whether
  the flash may happen.

## 7. What the owner has to know to avoid the next dead end

The KernelSU-Next manager of the screenshot is not a broken app and not a
hack: it is the official "spoofed" flavour of a **different** root engine
than the one inside the kernel. The kernel announces its engine in its own
banner (`VoidKernel-KSU-1.3+`), and **the manager must not be newer than the
engine of the kernel**. A manager that asks for "a kernel update" is telling
the truth: the kernel is not the one it was built for. And the name of the
kernel is not the name of the engine: the repositories that build
"VoidKernel" for the other devices of that family do not build the one of
this phone, so the engine has to be found by trying, not by reading a name.
