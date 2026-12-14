# Worktrees and branches — the inventory of 2026-12-14

**Status:** CURRENT.  **Language:** English.

Every worktree of this machine and every branch that is not on `origin` was
audited on 2026-12-14.  The branches that were only local were PUSHED to
`origin` so nothing is lost; nothing was merged by pushing them.

## The worktrees

| path | branch | tip |
|---|---|---|
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/megadaemon` | `agent/automacion-software` | `0114e5b6` |
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/scratch/wt-crash-land` | `land/crash-2026-12-12` | `b5c2a7ac` |
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/scratch/wt-land-deps` | `fix/drive-verify-2026-12-12` | `1a2f9446` |
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/scratch/wt-main` | `lane/calidad-20261206` | `1f0de5e3` |
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/scratch/wt-merge-lanes` | `main` | `5a17a5b6` |
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/scratch/wt-nativ` | `lane/merge-1` | `b31b06f5` |
| `/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/wt-clean` | `agent/wt-cleanup-2026-12-11` | `889c33c9` |

## The RE corpus of the DEX optimizer (received 2026-12-14)

| file | bytes | sha256 | what it is |
|---|---|---|---|
| `md-re-otadexopt.tar.gz` | 69368116 | `ec5bde507512dc78` | the whole ART APEX (bin, lib64, javalib), the framework oat/arm64 outputs, services.jar and build.prop |
| `md-re-boot.tar.gz` | 12009480 | `1612c2ceaa966d7b` | the componentised boot image (boot*.art and boot*.oat of /system/framework/arm64) |
| `services.jar` | 31396543 | `f35fe1d088f88884` | services.jar with its three DEX (IOtaDexopt, ArtOatDexOptimizer) |
| `dex2oat64` | 56944 | `145ba7d14470c5e5` | the native driver of the optimizer |
| `libart.so` | 15012408 | `51615f0851ae09bb` | the ART runtime, which on this device carries the optimizing compiler |
| `libdexfile.so` | 266760 | `3299bdc3ec1d89be` | the DEX reader |
| `libartbase.so` | 402096 | `70958ac49f90f257` | the base runtime |
