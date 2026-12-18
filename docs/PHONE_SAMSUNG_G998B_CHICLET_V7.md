# Chiclet v7.1 on the SM-G998B: the kit, the flash, the root and the revert

**Decision (the owner, 2026-12-18): install Chiclet v7.1.** This document is
the runbook, with every number measured on the day.

## 1. Why this kernel, and why it fixes the root too

The phone runs a custom VoidKernel build (`5.4.293-VoidKernel-KSU-1.3+`) whose
root does not work: the manager of the screen (`v3.4.2-spoofed`, version code
**33355**) refuses it because the engine that the kernel announces (1.3) is
older than the manager (3.4.2) - "Actualizacion del Kernel necesaria".

**Chiclet v7.1 carries KernelSU-Next**, and the manager that the phone already
has (**v3.4.2, code 33355**) is exactly the one that matches it. So the flash
alone repairs the root: no extra APK, no manager to reinstall.

Chiclet is also the only public kernel for this SoC: the searches for a
VoidKernel build for the SM-G998B, for `exynos2100` and for `SM-G998` return
ZERO repositories, so the VoidKernel of this phone comes from a distribution
that is not on GitHub (the SourceForge and Telegram channels of the family;
this sandbox gets HTTP 403 from SourceForge, so its contents cannot be
enumerated from here - the owner can add its URL to this document when he
wishes).

## 2. The kit (measured)

```
https://github.com/xfwdrev/android_kernel_samsung_ex2100/releases/download/v7.1/ChicletKernel-v7.1_p3s_KSUN_SUSFS_OFFICIAL_16-11-2026_02-13-23.zip
```

- the variant `p3s` is the **S21 Ultra** (o1s = S21/S21+, r9s = S21 FE,
  t2s = S21+); the phone is p3s.
- the flavour `KSUN_SUSFS` = KernelSU-Next + the SUSFS module. The plain
  `..._p3s_KSUN_OFFICIAL_16-11-2026_02-11-33.zip` (29.5 MB) is the same
  without SUSFS.
- size: **30,988,923 B**
- sha256: **4372ae3c0591c749bab1c4611b2a34997b06bc1feb50c4dbf3e631e9aaf54327**

What is inside (MEASURED, not assumed):

| member | bytes | what it is |
|---|---|---|
| `boot.img` | 30,048,256 | **the kernel** (Samsung keeps the kernel in the boot partition) |
| `dtbo.img` | 5,020,828 | the device tree overlay (the device-specific one: flash it too) |
| `vendor_boot.img` | 12,038,144 | the vendor boot |
| `modules/system/lib/modules/` | - | the modules of the flavour (SUSFS) |
| `META-INF/com/google/android/update-binary`, `anykernel.sh`, `tools/` | - | **AnyKernel3**: the zip is flashable with a custom recovery, and the release notes say it is compatible with the "KSUNext App Kernel Flasher" |
| `LICENSE` | 11,630 | the GPL of the kernel |

The release notes of v7.1: upstreamed to **Linux 5.4.305**, switched to
OpenELA, "Synced KernelSU-Next to latest legacy branch changes", built with
AnyKernel3. The 5.4 line is EOL and the project says the kernel stays at 5.4.

## 3. The flash (two ways; both are possible now)

### 3.1 Odin, without a recovery and WITHOUT needing the root

The zip carries plain images, so they can be flashed as-is with Odin (the
method this repository already documents in
`docs/RE_EXYNOS2100_ROMASTERS.md`):

1. Unpack the zip and check the hash:
   ```bash
   sha256sum ChicletKernel-v7.1_p3s_KSUN_SUSFS_OFFICIAL_16-11-2026_02-13-23.zip
   # 4372ae3c0591c749bab1c4611b2a34997b06bc1feb50c4dbf3e631e9aaf54327
   ```
2. The phone into the download mode (the key combination of the model, or
   `adb reboot download`), and Odin with **AP** = `boot.img` (the kernel),
   then `dtbo.img`, then `vendor_boot.img`. The pre-flight of
   `rust-core/src/rom_migration.rs` refuses to flash under the battery
   threshold, that reads the FRL/FLL before the flash and that names the
   slot: use its verdict.
3. Reboot. The kernel must read `5.4.305` and the engine must accept the
   manager that is already installed.

### 3.2 The AnyKernel3 route (a custom recovery, possible because the OEM is unlocked)

Install a custom recovery (the unlock is what allows it) and flash the zip
from it, or let the "KSUNext App Kernel Flasher" of the KernelSU-Next app do
it. The AnyKernel3 script (`anykernel.sh`) is what installs the images and
the modules of the flavour.

## 3.3 The state that must not go stale after the flash (measured in the inventory)

The phone carries **24 Magisk modules** (the inventory of the device: LSPosed,
playintegrityfix, tricky_store, the NPU, the Wi-Fi, the RAM and the CSC ones)
and **Vecotr**, the modern LSPosed fork, is one of them: it hooks the apps of
the phone through **Zygisk**.

A kernel flash replaces Magisk (the kernel image carries KernelSU-Next and the
zip has no ramdisk to patch), so after the flash, without any other change:

- **Magisk is dead** (its daemon lived in the ramdisk): the app and the modules
  are inert files in /data.
- **Vecotr stops hooking** (no Zygisk backend) and every app that depended on
  its hooks is a normal app again.
- The bank app sees the new engine (and complains about the integrity, since
  playintegrityfix needs Zygisk too).

So the order after the flash is: install a **Zygisk provider** as a module of
the new engine (the **FinaSU metamodule**, which brings the built-in
FolkZygisk, or **ZygiskNext**), then re-install **Vecotr** and the Zygisk
modules (playintegrityfix, tricky_store) as modules of the new engine, then
add the bank app to the hidden list of the manager and to the denylist. The
modules that are not Zygisk (the NPU, the Wi-Fi, the RAM, the CSC) are read by
the new engine as well: the format in /data/adb/modules is the same.

## 4. After the flash

- The manager of the phone (`v3.4.2-spoofed`, 33355) must stop complaining:
  the kernel now carries KernelSU-Next of the 3.4 era.
- The SUSFS module of the flavour is in `modules/system/lib/modules/`; the
  manager exposes its controls.
- **The root returns without any other change**, and with it the boot hooks
  in `/data/adb/service.d/` run again: the daemon and the Cloudflare
  connector come back, the beacon is published, and the fleet has its way in
  again.
- Verify with the diagnostic of `docs/PHONE_SAMSUNG_G998B_ROOT.md` (the
  kernel line, the root line, the boot hooks, the memory and the ANR count).

## 5. The revert

The VN-ROM is one flash away: its `boot.img` (with Magisk 27.2-kitsune-4 and
the 21 modules) is flashed the same way with Odin, and the procedure and its
pre-flight are in `docs/RE_EXYNOS2100_ROMASTERS.md`. Keep the current
`boot.img` before the flash (a copy of the partition with
`adb pull` or a dump with the pre-flight of the repository), because that is
the way back in minutes.

## 6. What is NOT recommended

- Do not mix the images of two flavours: the `KSUN` and the `KSUN_SUSFS`
  zips are different builds of the kernel.
- Do not flash the `o1s`, `r9s` or `t2s` variants: those are the other
  models of the family.
- Do not flash the Snapdragon package (SM-G901B/G998U): the bootloader and the
  kernel of the two SoCs are not interchangeable.
