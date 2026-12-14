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
