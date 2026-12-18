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
Magisk inside the boot image). The running kernel is now
`5.4.293-VoidKernel-KSU-1.3+`: a **custom VoidKernel build for pissarro**
(the codename of the SM-G998B) that carries a **different root engine**
(VoidSU 1.3).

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
   build that hides the root from the apps - it is not a broken artifact. But
   the kernel carries **VoidSU 1.3**, and the VoidSU project documents that
   its kernel needs the **VoidSU Manager**, not the KernelSU-Next one. That is
   the whole of "Actualizacion del Kernel necesaria" and "Error al conceder
   root": the manager asks for a kernel that reports a version it does not
   have, and refuses to work with the one it does.
4. **The metamodule is not the answer either.** The screen of the installer
   offers to patch `init_boot/vendor_boot`; that path writes to the boot
   partitions of a **LOCKED** bootloader (`ro.boot.flash.locked=1`, measured)
   and it would also replace the 21 Magisk modules of the VN-ROM.

## 3. The two ways to get a fixed root (pick one, do NOT mix)

### Path A - keep the custom kernel, install ITS manager

The kernel wants the **VoidSU Manager** of the project
`heySaish/VoidSU` (the source of the manager is in its `manager/` directory
and it is built with its `build.sh`; its README says the manager is taken
from its releases, but **that repository publishes no release asset today**,
and neither does `pissarro-development/VoidKernel-Releases`). So the manager
has to be **built from the source of `heySaish/VoidSU`** and sideloaded, and
it must be the build whose version matches the engine of the kernel (1.3).

- Cost: a build on a PC (or on the phone with its Termux toolchain).
- Risk: LOW for the data, but the phone keeps a custom kernel that this
  repository never measured.
- Result: root works again, the boot hooks run again, the daemon and the
  connector come back, the beacon is published, and the fleet is unblinded.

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

**Recommendation:** Path B, with Path A as the fallback if the custom kernel
must stay for a reason the owner knows. Path B also removes the unknown (a
custom kernel from a small project is the most plausible source of the
"hiccups" that the owner reports).

## 4. The verification (one paste, in the Termux of the phone)

```bash
su -c "echo == KERNEL; head -1 /proc/version; echo == SU; ls -la /system/bin/su /system/xbin/su 2>/dev/null; echo == ROOT; id; echo == MAGISK; magisk -v; magisk -V; echo == MANAGERS; pm list packages | grep -iE 'magisk|kernelsu'; echo == MODULES; ls /data/adb/modules 2>/dev/null; echo == BOOT_HOOKS; ls /data/adb/service.d/ 2>/dev/null; echo == MEMORY; grep -E 'MemFree|MemAvailable|SwapFree' /proc/meminfo; echo == LOAD; cat /proc/loadavg; echo == ANR; ls /data/anr 2>/dev/null | wc -l" 2>&1 | head -70
```

- `ROOT` must answer `uid=0(root)`.
- `KERNEL` must be the kernel of the path that was chosen (the VN-ROM's
  `5.4.242-28575149-abG998BXXSBGXED` on Path B, the VoidKernel on Path A).
- `BOOT_HOOKS` must list `99-agy-bridge.sh` and `99-megadaemon.sh`: those
  are what bring the bridge and the connector back after a reboot.
- `MEMORY` and `LOAD` are the numbers of the freezes: the measured cause was
  the swap at 100 % (SwapFree 32 kB of 4.19 GB, 55 GB swapped out, 15,410,955
  major faults) and the ANR loop of Samsung's `HeavyFaceService` (that one is
  fixed: 65 traces and zero new ones in 62+ minutes).

## 5. The revert of everything that is in place now

- The cleanup of the phone (the 68 proven leftovers, the appops restrictions,
  the seven disabled KDE clients, the deleted files with their manifest) is in
  `artifacts/preserved/phone/phone_repair_bundle.tar.gz` as
  `phone_backup/restore.sh`, which reverts **each** change, including the
  reinstall of the removed packages (`pm install --user 0 <apk>`, with the
  APKs saved in `phone_backup/apks/`).
- The two managers are applications, not partitions: `pm uninstall --user 0`
  of the package removes them and leaves the data alone.
- Nothing of this document changes a partition: only Path B does, and its
  pre-flight (`rom_migration::preflight`) is the gate that decides whether
  the flash may happen.

## 6. What the owner has to know to avoid the next dead end

The KernelSU-Next manager of the screenshot is not a broken app and not a
hack: it is the official "spoofed" flavour of a **different** root engine
than the one inside the kernel. The kernel announces its engine in its own
banner (`VoidKernel-KSU-1.3+`), and **the manager must be the one of that
engine**. A manager that asks for "a kernel update" is telling the truth:
the kernel is not the one it was built for.
