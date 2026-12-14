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

## Where the corpus lives (2026-12-14)

The binaries are NOT in the repository: they are in **Google Drive**, folder
`MegaDaemon/re-otadexopt` (folder id `17BadDJ-e1djhrwFgkWVkd4y712bVHIDp`).  Every
upload was verified: the size Drive reports equals the local size and the md5
checksum matches.

| file | drive file id |
|---|---|
| `md-re-otadexopt.tar.gz` | `1f47SRyrwz-gI6wcvk9zUJ4AGHlVWxWYR` |
| `md-re-boot.tar.gz` | `1J_IaNr1EnZBbby33J55rgHXY_TbEBbnW` |
| `services.jar` | `1lpKTa-2zyJAo5qdXqmrWWEmVjpeglzKF` |
| `dex2oat64` | `1gP2Qah1bcPQdhMefaFw1LxmvHZJ_rv54` |
| `libart.so` | `1IrzOuoMbRLS_SPiPWjfV0TP1gKt8oMF0` |
| `libdexfile.so` | `1tWyDu-C8ZCH4UaIzm0Hj8YtPzBdt7rkY` |
| `libartbase.so` | `1w5BGsimN_1C14bm_o58HfV8XA44dcvwU` |

## The branches and the worktrees, in Google Drive (2026-12-14)

Exported with `git archive` (branches) and `tar --exclude=.git --exclude=target`
(worktrees), uploaded to `MegaDaemon/worktrees-and-branches`.  9 files,
3,184,338,968 bytes, **0 failures**.

| archive | bytes | drive file id |
|---|---|---|
| `agent-merge-flota-pendiente.tar.gz` | 4,824,133 | `1BslDrQsYWgfErmTXBFCd2HUkh36Ov5IC` |
| `agent-wt-cleanup-2026-12-11.tar.gz` | 594,028,835 | `1xysZBas5pTjTQEDxCR_6XxfgvvQHo7tS` |
| `wt-megadaemon.tar.gz` | 9,031,026 | `1RrDc6DiQ53X1cyzgMvGvzvrMG6PTXv7t` |
| `wt-wt-crash-land.tar.gz` | 283,836,283 | `1PFrKZiC3BUmj32a0PQBnMHtlhKvK0BOJ` |
| `wt-wt-land-deps.tar.gz` | 283,887,407 | `1aDF68SQLlF80GdC6WT13K4rApStfm07k` |
| `wt-wt-main.tar.gz` | 283,602,889 | `1LwUf5NpCCJ3U1JFsP_caI5GYyN7RAKUX` |
| `wt-wt-merge-lanes.tar.gz` | 283,821,809 | `17St-dGBPFoeFgC8I0ibrEta9OQA0A3Ea` |
| `wt-wt-nativ.tar.gz` | 284,269,630 | `1S-XVe-dRHi04r2BSnUAdkoicBFreyC3s` |
| `wt-wt-clean.tar.gz` | 1,157,036,956 | `1al1z9-vyc2O_vQCYVBVT54xICZtx4pBn` |

The two branches stay out of `origin` on purpose (the 594 MB archive carries
credential-shaped literals, which is why it was never merged); Drive holds them.
