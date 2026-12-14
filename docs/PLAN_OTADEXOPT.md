# Plan: the native DEX optimizer that replaces `otadexopt`

**Status:** OPEN — requested by the owner on 2026-12-14, not started.
**Language:** English.
**Owner of the request:** the boss (in the session of 2026-12-14).

## The request, verbatim in substance

Could MegaDaemon implement this **much better than the original**, reusing as
much code as possible, and **replace it at install time**?

The original is Android's OTA dex optimizer, seen in a logcat as:

    213 otadexopt: [android.content.pm.IOtaDexopt]

## What already exists to reuse (measured 2026-12-14)

| piece | where | what it gives |
|---|---|---|
| the DEX parser | `rust-core/src/apk_deobfuscator.rs` | header, string/type/proto/field/method/class tables, the `map_list`, and — added today — the RAW fields of every table (`header_size`, `endian_tag`, `link_size`, `link_off`, `data_size`, `data_off`, `string_offsets`, `type_string_idx`, `map_items`, the per-table indices) |
| the rebuilder | `rust-core/src/dex_rewrite.rs` (recovered from the 99 worktrees and integrated today) | `reconstruir(&DexFile, &[u8]) -> Reconstruccion` with the byte-exact check, `decompilar_clase`, `apis_de_clase` |
| the instruction decoder | `apk_deobfuscator::decode_insn` + `Insn` | one instruction with its operands |
| the crypto | `sha256_hex` of the same module | the integrity of the artifact |
| the installer | `mdtools` (`crates/oneliner`) and `deploy/` | the path that can replace a component at install time |

**The rule of this plan: no second parser and no second DEX model.** Whatever
the optimizer needs is added to the structures that already exist (as the raw
fields were today) and consumed by both.

## What "better than the original" has to mean, measurably

Nothing here is decided yet; these are the axes to measure, not promises:

1. **Time** — the wall clock of the optimization of a real APK, against the
   device's own `otadexopt` on the same file.
2. **Memory** — the peak RSS (the phone is the constrained instance).
3. **Safety** — a failure never leaves a half-written artifact: atomic write,
   verification by hash, rollback to the previous one.
4. **Fidelity** — the rebuilt DEX is byte-exact or provably equivalent
   (`reconstruir` already reports the differences).

## Open questions for the owner

* What does the optimizer have to produce: an optimized DEX (a `.odex`/`.vdex`
  equivalent), or a rebuilt APK?
* What does "replace it at install" mean exactly: the installer swaps the
  binary that `cmd package otadexopt` invokes, or MegaDaemon runs its own pass
  after the install and the original stays as the fallback?
* Which devices: only the S21 Ultra of the owner, or any Android?

## Why it is not started yet

The scope is a real feature (an optimizer plus an install-time replacement), and
the session that received it was in the middle of the secrets work and the
pre-commit gate.  This document exists so the request is not lost.

## Decisions of the owner (2026-12-14) — the scope is closed

The three open questions were answered by the owner:

1. **Replace at install: BOTH.** MegaDaemon runs **its own pass** after the
   install, and **the original executable is reversed/replaced** by the
   installer.  The original stays as the **fallback**: if the native pass does
   not verify its result, the original runs and nothing is lost.
2. **The bar:** the Rust reimplementation has to be *much* better than the
   original in features, optimization, capabilities and efficiency — not a
   clone.  Every one of those four words is a measurable axis (below).
3. **Devices:** not restricted yet; the S21 Ultra of the owner is the first
   target because it is the MASTER instance.

## What "better" means, as measurements (the acceptance of the feature)

| axis | what is measured | against what |
|---|---|---|
| efficiency | the wall clock of a full pass over a real APK, and the peak RSS | the device's own `otadexopt` on the same file, same device |
| optimization | the size and the load time of the artifact it produces | the artifact the original produces |
| capabilities | what it can do that the original cannot: rebuild from the model, verify byte-exactness, report the differences, decompile what it touched | the original does none of this |
| features | the safety: atomic write, hash verification, rollback, and the fallback to the original when the verification fails | the original writes in place |

## The first slice (next)

1. `rust-core`: a pass that takes an APK/DEX, parses it with
   `apk_deobfuscator::DexFile::parse`, and rebuilds it with
   `dex_rewrite::reconstruir`, verifying the result (byte-exact or the list of
   differences) **before** writing anything.  No new parser, no new model.
2. The measurement harness: the same file through the original and through the
   native pass, on the device, with the four axes of the table.
3. The installer hook: the own pass after the install, the original as the
   fallback, and the replacement of the original executable.

## Step 0 (ASAP): reverse-engineer the original executable

MEASURED (2026-12-14): there is NO copy of the original in the repository or in
the archive of the 99 worktrees (`git ls-tree` over both: zero hits for
`dex2oat`, `otadexopt`, `IOtaDexopt`).  It lives on the device, and it has two
halves:

| half | artifact on the device | our tool |
|---|---|---|
| the native optimizer | `/apex/com.android.art/bin/dex2oat64` (and `lib64/libart*.so`) | Ghidra (`tools/ghidra-resume/ghidra-resume.py` resumes a session) + `core_pointers` / `core_dump` |
| the Java service | `services.jar` → `com.android.server.pm.IOtaDexopt` and `ArtOatDexOptimizer` | `apk_deobfuscator` (the DEX parser) + `dex_decompile` (the decompiler) + `dex_rewrite` (the rebuilder) |

### How to obtain them (the owner, on the phone, as root)

    adb pull /apex/com.android.art/bin/dex2oat64 /sdcard/dex2oat64
    adb pull /system/framework/services.jar /sdcard/services.jar

or, without ADB, the daemon's own inventory: `megadaemon-core apk_inventory`
and the Drive tube (`drive_tube`) to bring them to the workspace.  The artifact
rule applies: they land in `artifacts/` with their MANIFEST lines (path,
sha256, producer, timestamp, reason, forensic), never overwritten.

### What the RE has to answer (the acceptance of step 0)

1. What the original READS and WRITES (the `.odex`/`.vdex`/`.art` files, the
   oat header, the verification metadata).
2. What it OPTIMIZES and how (the passes, their order, their cost).
3. What it does when it FAILS (this is what the fallback has to reproduce).
4. Where it is invoked from (the install path, the OTA path, the `cmd package
   otadexopt` entry) so the installer can replace it.

### The readable original, in parallel

The AOSP source of the same code (`art/dex2oat/` and
`frameworks/base/services/core/java/com/android/server/pm/dex/`) is public and
is the authoritative description of the algorithm; the binary RE is what tells
us what the DEVICE actually runs (versions, vendor patches, flags).

## Step 0, first result (2026-12-15): where the original lives

MEASURED, on `services.jar` (31,396,543 bytes, three DEX): the entry point of
the OTA dex optimizer is in **`classes3.dex`**, and it is this:

| class | role |
|---|---|
| `Landroid/content/pm/IOtaDexopt;` | the AIDL interface (plus `IOtaDexopt$Stub`) |
| `Lcom/android/server/pm/OtaDexoptService;` | the implementation |
| `Lcom/android/server/pm/OtaDexoptService$OTADexoptPackageDexOptimizer;` | the optimizer itself |
| `OtaDexoptService$1` and two `$$ExternalSyntheticLambda` | the callbacks |

`ArtOatDexOptimizer` is **not** in `services.jar` nor in the ART APEX's
`service-art.jar` (both measured: zero occurrences).  On this device the work is
in `OtaDexoptService$OTADexoptPackageDexOptimizer`, and that is the class to
decompile next.

The native half is `dex2oat64` (56,944 bytes, a driver: its `NEEDED` are only
`liblog`, `libm`, `libdl`, `libc` and it `dlopen`s the ART libraries at run
time), with the optimizing compiler inside `libart.so` (15,012,408 bytes) — this
ART has no separate `libart-compiler.so`.
