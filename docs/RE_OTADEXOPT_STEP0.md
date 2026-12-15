# Step 0 Reverse Engineering Report: `otadexopt`, `dex2oat64`, ART & Samsung `BgDexOptUtils`

**Date:** 2026-12-15  
**Target Device:** Samsung Galaxy S21 Ultra (Exynos 2100, AArch64, ART APEX `com.android.art@374233560`)  
**Status:** Step 0 COMPLETE (100% measured directly on device binaries).

---

## 1. Critical Discovery: `/apex/com.android.art/bin/dex2oat64` Is a Zygisk Vector Wrapper

Measured via `/proc/self/mountinfo` and `llvm-readelf` / `strings`:

```text
82849 ... / /apex/com.android.art@374233560 ro - ext4 /dev/block/dm-7
82850 ... / /apex/com.android.art           ro - ext4 /dev/block/dm-7
82851 ... /adb/modules/zygisk_vector/bin/dex2oat32 -> /apex/com.android.art/bin/dex2oat32
82852 ... /adb/modules/zygisk_vector/bin/dex2oat64 -> /apex/com.android.art/bin/dex2oat64
```

- The 56 KB binary at `/apex/com.android.art/bin/dex2oat64` (`NEEDED`: `liblog.so`, `libm.so`, `libdl.so`, `libc.so`) is **NOT** AOSP `dex2oat64` — it is **Zygisk Vector's `dex2oat_wrapper`**.
- The **real AOSP `dex2oat64`** remains untouched under `/apex/com.android.art@374233560/bin/dex2oat64`.
- **Exact wrapper execution flow (measured from `.dynsym` + strings):**
  1. Connects to its daemon over a UNIX domain socket (`socket` + `connect`).
  2. Receives an fd for `liboat_hook.so` via `recvmsg` (`SCM_RIGHTS`).
  3. Copies it into `memfd_create("liboat_hook_memfd")` via `sendfile` (falling back to the original fd on `memfd_create` failure).
  4. Sets `LD_PRELOAD=/proc/self/fd/<fd>` via `setenv`.
  5. Appends **`--inline-max-code-units=0`** to `argv` (disabling ART method inlining so hooks cannot be inlined away).
  6. Executes the real `dex2oat64` via `execve("/apex/com.android.runtime/bin/linker64", ...)`.

**Architectural implication for MegaDaemon:**  
Because `dex2oat64` is already bind-mounted by a Magisk module, MegaDaemon's install-time replacement can use the **exact same Magisk bind-mount chain** — running MegaDaemon's native Rust pass first, verifying byte-exactness/hash atomically, and falling back to the chained original wrapper/real `dex2oat64` on any verification failure without touching `/apex` or breaking Zygisk Vector.

---

## 2. ART Runtime & Format Versions on This Device

- **ART APEX:** `/apex/com.android.art@374233560`
- **Monolithic compiler/runtime:** `/apex/com.android.art/lib64/libart.so` (15 MB) — no separate `libart-compiler.so`.
- **VDEX format:** **`vdex027`** (measured in `libart.so`).
- **ART Service daemon:** `/apex/com.android.art/bin/artd` + `odrefresh` + `profman` + `dexoptanalyzer` + `oatdump` (426 KB) + `dexdump` (132 KB).

---

## 3. Java Service Layer (`services.jar` → `classes3.dex`)

Measured directly from `/system/framework/services.jar` (`classes.dex` 10.8 MB, `classes2.dex` 10.8 MB, `classes3.dex` 9.7 MB; 83,756 strings in `classes3.dex`, 111 dexopt/ART hits):

### Core AOSP Classes
| Class | Role |
|---|---|
| `Landroid/content/pm/IOtaDexopt;` & `$Stub` | AIDL binder interface (`prepare`, `cleanup`, `isDone`, `getProgress`, `dexoptNextPackage`, `nextDexoptCommand`) |
| `Lcom/android/server/pm/OtaDexoptService;` | Service implementation, package queue, space check (`Not enough space for OTA dexopt`) |
| `Lcom/android/server/pm/OtaDexoptService$OTADexoptPackageDexOptimizer;` | Generates per-package dexopt commands instead of executing in-place |
| `Lcom/android/server/pm/OtaDexoptShellCommand;` | `cmd package otadexopt` / `otadexopt` shell entry (`prepare`, `cleanup`, `done`, `step`, `next`, `progress`) |
| `Lcom/android/server/pm/PackageDexOptimizer;` & `$ForcedUpdatePackageDexOptimizer` | Legacy dexopt path; delegates/guards against ART Service (`Invalid call to legacy dexopt method while ART Service is in use.`) |

### Samsung Vendor Extensions
| Class | Measured Behavior |
|---|---|
| `Lcom/samsung/android/server/pm/dexopt/BgDexOptUtils;` | Enforces Samsung background dexopt gates: charging gate (`Can't run bg dexopt by not fully charged`), thermal throttling (`dalvik.vm.dexopt.thermal-cutoff`, `Canceling bg dexopt by thermal throttling`), and system-busy skip (`System is busy state and dexopt skipped!`). |

### Key System Properties & Entry Points
- `dalvik.vm.dex2oat-filter` — default compiler filter (`speed-profile`, `speed`, `verify`, `everything`, `extract`, `assume-verified`)
- `dalvik.vm.dexopt.secondary` — secondary DEX optimization toggle
- `dalvik.vm.dexopt.thermal-cutoff` — thermal abort threshold
- Shell entry points:
  - `cmd package otadexopt prepare | next | step | done | progress | cleanup`
  - `cmd package bg-dexopt-job [PACKAGE... | --cancel | --disable | --enable]`
  - `cmd package delete-dexopt PACKAGE`
  - `odrefresh` (system server jars)

---

## 4. Next Step (Slice 1 Implementation)

1. Build the native Rust DEX optimization + atomic verification pass in `rust-core` reusing `apk_deobfuscator::DexFile::parse` and `dex_rewrite::reconstruir` (zero new parser).
2. Add the measurement harness comparing wall-clock time, peak RSS, output size, and verification fidelity against `/apex/com.android.art@374233560/bin/dex2oat64` on a real APK.
3. Wire the Magisk bind-mount wrapper + fallback chain in `deploy/` and `crates/oneliner` so MegaDaemon runs its pass at install time while preserving Zygisk Vector and real `dex2oat64` as fallback.
