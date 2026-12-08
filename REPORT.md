# The nativization of `lto-decomp/` — the engine of the specification inside the daemon

**Branch:** `agent/lto-decomp-nativo` · **Base:** `origin/main` (`4fd38640`) · **Commit:** `c13fd29a`
**Measured:** `cargo check --lib` rc=0 · the bank 16/16 · the checks 0 errors · the vectors 5/5 · the gates `sintaxis`/`lang`/`higiene`/`nativo` green.

## 1. What this lane does

The package `lto-decomp/` (v3.4) is the "LTO-Decomp Architecture Specification": 30
files, 7 956 lines. Six of them are Python checks that scrape the text of the
specification, a seventh runs them, two are JSON schemas that nothing reads, one
is a captured output that cannot be re-run, and one is the Rust reference
implementation of the CIRX engine.

This lane turns all of that into the daemon:

| Prototype (Python / shell) | Rust module (new) | Subcommand |
|---|---|---|
| `tools/align.py` | `rust-core/src/re_checks.rs` (`check_align`, line 219) | `megadaemon-core re-spec-check --only align` |
| `tools/badges.py` | `rust-core/src/re_checks.rs` (`check_badges`, line 406) | `megadaemon-core re-spec-check --only badges` |
| `tools/conformal.py` | `rust-core/src/re_checks.rs` (`check_conformal`, line 334; `Rng64`, line 47) | `megadaemon-core re-spec-check --only conformal` |
| `tools/overlap.py` | `rust-core/src/re_checks.rs` (`check_overlap`, line 115) | `megadaemon-core re-spec-check --only overlap` |
| `tools/polarity.py` | `rust-core/src/re_checks.rs` (`check_polarity`, line 179) | `megadaemon-core re-spec-check --only polarity` |
| `tools/lint_spec.py` | `rust-core/src/re_checks.rs` (`lint` line 691, `lint_structural` line 904) | `megadaemon-core re-spec-check --only lint` |
| `tools/run_checks.sh` | `rust-core/src/re_spec.rs` (`run_text` line 1008, `run_file` line 1053, `dispatch` line 1064) | `megadaemon-core re-spec-check` |
| (the captured output) | `rust-core/src/re_bank.rs` (`run` line 204, `dispatch` line 263) | `megadaemon-core re-spec-bank` |
| `schemas/scratchpad-entry-v3.json` | `rust-core/src/re_record.rs` (`ScratchpadEntry` line 313, `Contract` line 297) | `megadaemon-core re-record validate` |
| `schemas/verification-record-v3.json` | `rust-core/src/re_record.rs` (`VerificationRecord` line 357) | `megadaemon-core re-record validate` |
| `llm-kit/OBLIGATIONS.json` | `rust-core/src/re_spec.rs` (`obligations_context` line 1128) + `rust-core/src/re_record.rs` (`discharge_obligations` line 606) | the context of the agent (MCP) |
| `src/cirx_micro_rtl_v2.rs` | `rust-core/src/cirx_rtl.rs` (already integrated) + `rust-core/src/cirx_conformance.rs` (the vectors, new) | `megadaemon-core cirx-conformance` |

4 228 new lines, 5 new modules, **0 existing modules touched** (the only edit
to an existing file is the five `pub mod` declarations in
`rust-core/src/lib.rs`, which is what makes a new module a module).

## 2. The exact dispatch lines (the boundary says: list them, do not edit them)

`rust-core/src/main.rs`, in `print_usage()` after the line 19 (the help of `cirx-ssa`):

@```rust
    eprintln!("  re-spec-check <spec.md> [--only <checks>] [--summary] [--strict]   The structural checks of the LTO-Decomp specification, in NDJSON");
    eprintln!("  re-spec-bank <spec.md> [--golden <file>]                             The reproducible bank against the captured output");
    eprintln!("  re-record validate <entry.json>                                       The validation of a scratchpad entry or a verification record");
    eprintln!("  cirx-conformance                                                      The conformance vectors of the CIRX reference");
@```

`rust-core/src/main.rs`, in the dispatcher, next to the `"cirx-ssa" => {` arm
(line 2290):

@```rust
        "re-spec-check" => {
            let code = re_spec::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "re-spec-bank" => {
            let code = re_bank::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "re-record" => {
            let code = re_record::dispatch(&args[2..]);
            std::process::exit(code);
        }
        "cirx-conformance" => {
            let code = cirx_conformance::dispatch(&args[2..]);
            std::process::exit(code);
        }
@```

`rust-core/src/bin/md-re.rs` (the CLI of the RE engine), in the dispatcher
(`let v: serde_json::Value = match sub.as_str() {`, line 123) the same four
arms, and in `ayuda()` the same four help lines.

Every entry point returns a real exit code: **0** clean, **1** with findings of
the error severity, **2** with a usage or IO error. Nothing exits by panic and
nothing exits 0 while it found something.

### 2.1 The MCP wiring (the context of the agent)

The agent that drives the daemon must read the obligations NATIVELY, not from a
paste of markdown. The context is built from the model of the specification
(`re_spec::obligations_context` and `re_spec::agent_context`), and the
runtime assertions are `re_record::ReFinding::seal` (the lemma of the closure
of the absolute set) and `re_record::discharge_obligations` (the rule of the
discharge of the section 15.3).

`rust-core/src/mcp_ext.rs`, in `tool_definitions()`, next to the
`"re_disasm"` entry (line 156):

```rust
            {
                "name": "re_spec",
                "description": "The structural checks of the LTO-Decomp specification, the obligations that are still open and the context of the agent (the obligations, the absolute set, the guarantee classes and the map of the sections).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ["obligations", "check", "context"], "default": "obligations" },
                        "spec": { "type": "string", "description": "Path of the specification (for the check)" }
                    }
                }
            },
```

`rust-core/src/mcp_ext.rs`, in the dispatcher, next to the `"re_disasm"` arm
(line 2966):

```rust
        "re_spec" => {
            let accion = {
                let a = s("accion");
                if a.is_empty() { "obligations".to_string() } else { a }
            };
            match accion.as_str() {
                "check" => {
                    let report = crate::re_spec::run_file(
                        std::path::Path::new(&s("spec")),
                        &crate::re_spec::RunOptions::default(),
                    );
                    match report {
                        Ok(r) => crate::re_spec::RunReport::to_ndjson(&r),
                        Err(e) => format!("{{\"ok\":false,\"error\":\"{}\"}}", e),
                    }
                }
                "context" => {
                    let model = crate::re_spec::parse_spec(&std::fs::read_to_string(s("spec")).unwrap_or_default());
                    serde_json::to_string(&crate::re_spec::agent_context(&model)).unwrap_or_default()
                }
                _ => {
                    let model = crate::re_spec::parse_spec(&std::fs::read_to_string(s("spec")).unwrap_or_default());
                    serde_json::to_string(&crate::re_spec::obligations_context(&model)).unwrap_or_default()
                }
            }
        }
```

`rust-core/src/mcp_server.rs`, in the list of the tools, next to
`"megadaemon_cirx_analyze"` (line 184): the same definition of
`"re_spec"`.

## 3. The duplication findings (file:line)

The lane adds code next to code that already exists. These are the places
where the new code repeats what `rust-core` already had (measured, not
guessed):

| # | The duplication | Where the old one is | Where the new one is |
|---|---|---|---|
| D1 | The exhaustive polarity of the carry (65 536 pairs) | `rust-core/src/cirx_rtl.rs:1116` `verify_flag_polarity_8bit()` | `rust-core/src/re_checks.rs:179` `check_polarity()` |
| D2 | The conformal quantile `k = ceil((n + 1)(1 - alpha))` | `rust-core/src/cirx_rtl.rs:1111` `conformal_quantile()` | `rust-core/src/re_checks.rs:286` `coverage()` (arm `Rule::Corrected`) |
| D3 | The Absolute Set Closure Lemma | `rust-core/src/cirx_rtl.rs:1042` `verify_badge_closure(&str, bool)` | `rust-core/src/re_record.rs:521` `ReFinding::seal(&[String])` |
| D4 | The guarantee class as a value | `rust-core/src/cirx_rtl.rs:1052` (a `&str` compared against `"formal_control_flow"`) | `rust-core/src/re_record.rs:132` (`enum GuaranteeClass`, nine values) |
| D5 | The digest of a text in hexadecimal | `antigravity_endpoint.rs:189`, `antigravity_fake_so.rs:81`, `antigravity_intel.rs:185`, `apk_deobfuscator.rs:305`, `apk_inventory.rs:118`, `app_intel.rs:978` (six copies) | `rust-core/src/re_spec.rs:999` `sha256_hex()` (the seventh) |

**D3 is the one that matters.** The old implementation takes a string and
hardcodes the absolute set as `"formal_control_flow"`; the new one takes
the set from the model of the specification and uses a typed class. The two
disagree about what the absolute set is: the specification says two different
things about it (section 10.2 rule 1 names `{formal_control_flow, formal_trace_equivalence}`,
the closure lemma of the section 15.2 names `{formal_control_flow}`), and the
runnable code has to pick one. This lane picks the lemma (the conservative
one) and REPORTS the divergence (finding `X-01`).

**D1, D2 and D5 are left in place on purpose.** The boundary of this lane
forbids touching an existing module, so the old copies stay. The right fix,
when the integrator allows it, is: `cirx_rtl::verify_flag_polarity_8bit()` and
`cirx_rtl::conformal_quantile()` become thin wrappers over
`re_checks::check_polarity()` and `re_checks::coverage()`, and the six
copies of `sha256_hex` become one helper in `re_spec.rs` (or in a
`util_text`-like module). That is 6 files and 2 lines each, and it is NOT
done here.

## 4. The measured speedups (the same input, the same machine, interleaved)

Measured with the best of three runs of each side, alternating Python and Rust
in the same window (the sandbox has two CPUs and other lanes were compiling,
so the absolute numbers move; the RATIO is stable):

| Check | Prototype (Python) | Engine (Rust) | Speedup | What the engine does that the prototype cannot |
|---|---:|---:|---:|---|
| `overlap` (1 638 400 cases) | 9 831 ms | 89.56 ms | **109.8x** | the same exhaustive sweep |
| `polarity` (65 536 pairs) | 134 ms | 0.00098 ms | **136 456x** | the same exhaustive sweep |
| `align` (32 815 cases) | 215 ms | 0.198 ms | **1087x** | the same exhaustive sweep |
| `badges` (3 digests) | 59 ms | 0.0397 ms | **1486x** | the digests come from the MODEL of the spec, not from a hardcoded list |
| `conformal` (40 000 trials x 4 strata x 2 rules) | 7 285 ms | 439.52 ms | **16.6x** | a documented PRNG (the prototype used the generator of numpy: the same check gave different numbers on different machines) and a selection instead of a full sort |
| `lint` (the structural lint) | 709 ms | 101.43 ms | **7.0x** | six findings that the prototype never produced (it never ran) |
| **Total** | **18 233 ms** | **630.72 ms** | **28.9x** | |

The times of the prototype INCLUDE the start of the interpreter (29 ms
measured with `python3 -c pass`), which the engine does not pay: with the
startup subtracted the ratios of the three trivial checks are 106 925x
(`polarity`), 755x (`badges`) and 940x (`align`).

The counts are identical, case by case, and the bank proves it: the golden
fixture of the prototype says `Cases: 1638400`, `Cases: 65536` and
`Cases: 32815`; the engine measures exactly the same three numbers.

The artifact `artifacts/lto-decomp/speedup-b5b7f17f.json` holds the numbers of
the run that produced the artifacts (a different window of the same loaded
machine: overlap 9 308 ms against 136.84 ms, polarity 88 ms against
0.001485 ms, align 81 ms against 0.2106 ms, badges 27 ms against 0.0374 ms,
conformal 7 007 ms against 493.74 ms; 16 511 ms against 630.83 ms in total,
26.2x). The two windows agree on the ratios within the noise of the load; the
table above is the interleaved one, with both sides in the same window.

## 5. What the prototype never did (and this lane does)

These are the measured facts about `lto-decomp/tools/`, not opinions:

1. **The linter never ran.** `run_checks.sh` passes
   `"$HERE/../LTO-Decomp-Architecture-Specification-v3.4.md"` to `lint_spec.py` and the
   file lives in `$HERE/../spec/`. The captured output
   (`lto-decomp/verify/checks_output.md`) has an **empty** linter section: the
   proof of the lint was never produced.
2. **The C-PA check was a no-op.** It looked for a TABLE in the section 20.1
   (`re.match(r'\| \`(\w+)\` \|', line)`) and the section has a LIST (the
   checklist of the section 20.1.1). It found no parameters and returned
   without an issue. The engine parses the LIST: it extracts 10 parameters
   (`word_bits`, `endianness`, `insn_encoding`, `isa_modes`, `delay_slots`,
   `flag_model`, `reg_file`, `abi_set`, `atomics`, `lowering_rules`) and compares them
   with the 18 fields of `pub struct ArchProfile`.
3. **The conformal check was not reproducible.** `conformal.py` uses
   `np.random.default_rng(0)`: the numbers depend on the version of numpy
   and on the machine. The captured output says `0.901` for `n=19`; a
   different numpy gives a different number, and there is no tolerance
   anywhere. The engine uses a documented xorshift64 with a fixed seed
   (`re_checks.rs:47`) and the bank compares with the tolerance of the
   noise of the Monte Carlo (0.02 for 40 000 trials).
4. **The exit codes were the ones of Python.** `assert` means a traceback
   and the message of the assertion, not a code that a gate can read; the
   runner `run_checks.sh` ends with `cat "$OUT"` and always exits 0.
5. **The banks were never run in CI.** There is no job, no gate and no tool
   that runs the checks of the package; `crates/gates/src/lib.rs` only
   excludes the directory `lto-decomp` from the scan (as third-party
   material).

## 6. The findings of the nativized lint (the deviations of the specification)

The engine runs over the specification of the package and reports **0 errors
and 6 warnings**, exit code 0 (the gate is green and can be adopted by the CI
as it is; `--strict` turns the warnings into errors). The warnings, with
the evidence:

| Id | Severity | What | Where |
|---|---|---|---|
| `C-PA` | warning | the parameter `lowering_rules` of the section 20.1 has no field in `ArchProfile` (the struct has 18 fields and none of them is the lowering rules) | the checklist item 5 of the section 20.1.1 |
| `X-01` | warning | the absolute set is not the same in the soundness rules (section 10.2 rule 1: `{formal_control_flow, formal_trace_equivalence}`) and in the closure lemma (section 15.2: `{formal_control_flow}`) | the two sections |
| `X-02` | warning | the guarantee class `formal_data_flow_relative` is in the scratchpad and in the record and is NOT in the grammar of the badge | the two schemas against the section 10.1 |
| `L03` | warning (x3) | the British spelling of `toward` (the American form is `toward`) | the lines 354, 5233 and 5234 of the specification |

The severities are deliberate:

- The **British spellings** are a warning because the specification is
  PRESERVED material: this lane does not modify it, and the repository itself
  excludes `lto-decomp/` from the scan of the language gate for the same
  reason.
- The **`C-PA`** and the **`X-01`/`X-02`** are warnings because
  they are deviations of the DOCUMENT, not of the code: the engine reports
  them, the gate stays green, and the obligations that depend on them
  (`O-2` and `O-8`) stay OPEN, which is what the discharge rule of
  the section 15.3 says.

Two more deviations were found by reading the package and are NOT findings of
the lint (they are between documents, and the lint works on one document):

- The two schemas of the package do NOT declare the same enumeration of the
  guarantee class (the scratchpad has nine values, the record has eight) while
  the section 9.2 says `"The guarantee_class enumeration is identical"`.
- The `verification-record-v3.json` of the package has no `abi` property,
  and the section 3.7 of the specification declares it as REQUIRED (the section
  9.2 says that v3.2 added it). The shipped schema file is behind the
  normative text.

## 7. The bank (the captured output is now a fixture)

`rust-core/src/re_bank.rs` compiles the captured output INTO the binary
(`include_str!` of `lto-decomp/verify/checks_output.md`), so the bank runs
on the phone with no file to lose. The comparison knows WHICH metric it
compares and HOW: the counts must be equal, the coverages are compared with
the tolerance of the noise of the Monte Carlo, and a metric of the golden that
the engine does not produce is a MISMATCH (never a silent skip).

**Result: 16 of 16 metrics agree, 0 mismatches, exit 0.**

| Metric | Golden | Engine | Agrees |
|---|---|---|---|
| `overlap.cases` | 1638400 | 1638400 | yes |
| `overlap.mismatches` | 0 | 0 | yes |
| `polarity.cases` | 65536 | 65536 | yes |
| `polarity.mismatches` | 0 | 0 | yes |
| `align.cases` | 32815 | 32815 | yes |
| `align.mismatches` | 0 | 0 | yes |
| `badges.verified` | 3 | 3 | yes |
| `badges.total` | 3 | 3 | yes |
| `conformal.corrected.19` | 0.901 | 0.901700 | yes |
| `conformal.corrected.49` | 0.902 | 0.898825 | yes |
| `conformal.corrected.99` | 0.900 | 0.901775 | yes |
| `conformal.corrected.240` | 0.900 | 0.898350 | yes |
| `conformal.v2_2.19` | 0.850 | 0.851850 | yes |
| `conformal.v2_2.49` | 0.881 | 0.880275 | yes |
| `conformal.v2_2.99` | 0.892 | 0.892725 | yes |
| `conformal.v2_2.240` | 0.899 | 0.895500 | yes |

## 8. The merge of the CIRX reference (the difference, measured)

`rust-core/src/cirx_rtl.rs` (1 694 lines) already integrates the reference
`lto-decomp/src/cirx_micro_rtl_v2.rs` (743 lines) with the normative layer of
the version 3.4 on top. The item-level comparison (the two sources parsed and
normalized, item by item) says:

| | Reference (v2) | Integrated | |
|---|---:|---:|---|
| lines | 743 | 1 694 | +951 (the normative layer) |
| items | 39 | 40 | +11 |
| identical items | 7 | | `Reg`, `ALL_REGS`, `fmt`, `ALL_FLAGS`, `MemorySpace`, `Machine`, `defs_uses` |
| changed items | 22 | | the formatting and the documentation; the semantics are the same |
| only in the reference | **10** | | `Rng`, `edge_values`, `t_cond_semantics`, `t_memory`, `t_exec`, `diamond`, `loop_cfg`, `t_ssa`, `t_smt`, `main` |
| only in the integrated | **11** | | `CirxPipelineReport`, `verify_badge_closure`, `compute_risk_score`, `cirx_min_reaching_preds`, `cirx_track_a_min`, `cirx_track_a2_min`, `route_track`, `conformal_quantile`, `verify_flag_polarity_8bit`, `run_reference_pipeline`, `tests` |

**The ten dropped items are the problem.** Five of them are the conformance
vectors of the reference, and they covered FOUR defects of the revision 1:

- the signed load of 64 bits that panicked in the debug builds;
- the overlap that wraps around the end of the address space;
- the read of a memory that was never written (it has to be an error);
- the call that did not rename its clobbers.

The integrated engine KEEPS the behavior (its own tests cover the memory and
the interpreter) but LOST the vectors that prove it against the reference.
`rust-core/src/cirx_conformance.rs` restores them: the five vectors run
against the INTEGRATED engine, and the two fixtures of the control flow graph
(the diamond and the loop) come with them. The generator of the reference
(`Rng`, the xorshift64 with the shifts 13, 7 and 17) is the same one
that `re_checks::Rng64` publishes, with the same seed, so the stream is
reproduced bit for bit.

**Measured: 5 of 5 vectors pass against the integrated engine.**

| Vector | Of the reference | Covers | Result |
|---|---|---|---|
| `flags` | `t_cond_semantics` | the flags of the subtraction and of the addition over 40 242 pairs of both widths | pass |
| `memory` | `t_memory` | the signed load, the overlap that wraps around, the separation of the regions, the uninitialized read | pass |
| `interpreter` | `t_exec` | the program of 64 bits, the zero extension of 32 bits, the call with its return address | pass |
| `ssa` | `t_ssa` | the frontiers of the dominance, the phis, the renaming of the clobbers, the versions of the flags | pass |
| `smt` | `t_smt` | the emitter of the query of overlap | pass |

## 9. The preserved prototypes

Nothing was deleted. The three trees of preserved material stay as they were:

- `lto-decomp/` (30 files, 7 956 lines): the prototype. Its Python, its
  shell, its schemas, its captured output and its Rust reference stay. The
  provenance of each one is in the table of section 1 (what was ported, where).
- `re_pipeline/`: the Snatcher work (two Ghidra Java extractors, the
  angr analyzer, the playtest video generator, the symbolic telemetry of
  Frida, the telemetry of memory). READ for ideas, NOT ported in this lane, as
  the brief says.
- `go-retool/`: already integrated as a crate of the daemon
  (`rust-core/Cargo.toml` depends on it); it is the queue of the next
  lane.

What was ported, exactly: the ALGORITHMS of the six checks (with the fixes of
section 5), the two schemas (as typed structs), the captured output (as the
golden fixture of the bank) and the conformance vectors of the reference (as a
bank that runs against the integrated engine). What was NOT ported: the
runner `run_checks.sh` (replaced by the subcommand), the numpy dependency
(replaced by a documented generator) and the text scraping (replaced by the
model).

## 10. The artifacts (the rule of the owner)

One directory: `artifacts/lto-decomp/` in the repository. Every artifact
carries the digest of its content in its NAME (so a re-run never overwrites and
two runs can be diffed) and a line in `artifacts/MANIFEST.ndjson` with the
path, the sha256, the bytes, the producer (tool + version + commit), the inputs
with their hashes, the timestamp, the reason and the `forensic` flag.

| Artifact | sha256 (8) | Bytes | Forensic | What it is |
|---|---|---:|---|---|
| Artifact | sha256 (8) | Bytes | Forensic | What it is |
|---|---|---:|---|---|
| `checks-ba0792e1.ndjson` | `ba0792e1` | 5 293 | true | the findings of the six checks, in NDJSON |
| `bank-4130edbb.json` | `4130edbb` | 3 174 | true | the bank against the captured output |
| `conformance-6d37e2b0.json` | `6d37e2b0` | 1 287 | true | the five vectors against the integrated engine |
| `speedup-b5b7f17f.json` | `b5b7f17f` | 709 | false | the times of the prototype and of the engine |
| `python-checks-3a1bf925.txt` | `3a1bf925` | 1 845 | true | the captured output of the six Python checks, with the linter that never ran |
| `golden-checks_output-869b1dbc.md` | `869b1dbc` | 2 215 | true | the captured output of the prototype, the golden fixture |

The producer of all of them: `re-spec-check 13.4.0+c13fd29a`.

**The device half of the rule is NOT done:** this sandbox has no device
(`adb` is not installed and `/data/adb/megadaemon` does not exist), so
`/data/adb/megadaemon/artifacts/lto-decomp/` could not be written. The
command to run it, once there is a device:

@```bash
adb shell mkdir -p /data/adb/megadaemon/artifacts/lto-decomp
adb push artifacts/lto-decomp/. /data/adb/megadaemon/artifacts/lto-decomp/
adb push artifacts/MANIFEST.ndjson /data/adb/megadaemon/artifacts/MANIFEST.ndjson
@```

## 11. The verification (what was run and what was not)

| Check | Command | Result |
|---|---|---|
| The crate compiles | `cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false CARGO_TARGET_DIR=/workspace/scratch/tc-lto-decomp nice -n 19 cargo check --lib -j 1 --offline` | **rc=0** (1 m 48 s, incremental; 74 warnings, all pre-existing, 0 of them in the new modules) |
| The bank | `re_bank::run(spec, re_bank::GOLDEN)` | **16/16 metrics agree, 0 mismatches, exit 0** |
| The checks | `re_spec::run_text(spec, ...)` | **0 errors, 6 warnings, 11 findings, exit 0** |
| The vectors | `cirx_conformance::run()` | **5/5 pass** against the integrated engine |
| The syntax gate | `md-gates sintaxis` | **OK** (731 files, 0 with a syntax error) |
| The language gate | `md-gates lang` | **OK** (the 6 new files: 0 Spanish comments, 0 British spellings) |
| The hygiene gate | `md-gates higiene` | **OK** (nothing declared twice, every module declared) |
| The nativization gate | `md-gates nativo` | **OK** (46 %; this lane adds NO shell and NO Python to the repository) |
| The bank of the repository | `cargo test --manifest-path rust-core/Cargo.toml --test re_spec_banco` | **NOT MEASURED** (see below) |

**Why the bank of the repository was not run here:** the sandbox has two CPUs,
no swap and not enough RAM to LINK the test binary of the daemon (the linker
is what dies, not the compiler: `cargo check` passes in 1 m 48 s). The
command to run it, on a machine with RAM:

@```bash
cd rust-core && cargo test --test re_spec_banco -- --nocapture
@```

The six tests of `rust-core/tests/re_spec_banco.rs` are: the bank agrees
with the golden fixture, the six checks pass, the model holds the structures,
the bank of the real file agrees, the five vectors pass and the engine is
reproducible.

**The measurement vehicle.** The numbers of this report come from a vehicle
OUTSIDE the repository (`/workspace/scratch/bench-lto/`) that compiles the
NEW modules of the daemon BY PATH (`#[path]`) and runs them: the numbers
are the numbers of the product code, not of a copy. The vehicle is not part of
the patch; the bank that it runs IS (`rust-core/tests/re_spec_banco.rs`).

## 12. The five ideas, deepened

The brief of the plan has twelve ideas. These five are the ones that carry the
"multiplatform, multisystem, multigenerational" weight, with the data model,
the place, the reuse, the cost and the test of each one.

### 12.1 The data-driven lifter (the ideas 1 and 2, fused)

**The idea.** Every analysis is written once over the IR of the daemon
(`re_ir`: `Ins`, `Flow`, `Block`, `Cfg`) and then works on
every generation: the MBA (`re_mba`), the opaque predicates (`re_opaque`),
the decryption of the strings (`re_strenc`), the recovery of the control
flow (`re_cff`). Today the lifters are code per architecture; the idea
is that the ISA is DATA and the lifter is ONE.

**The data model.** `IsaSpec` (one manifest per architecture) with:
`id`, `word_bits`, `endian`, `regs` (the file of registers with
their widths and their aliases), `flags` (the model of the flags), `modes`,
`encodings` (the table of the instructions: mnemonic, operands, the
semantic), `lowering` (the rule that lowers an instruction into the IR)
and `walls` (the policy of the analysis). The manifest is JSON (the
daemon already depends on `serde_json`), so a new architecture is a file.

**Where it lives.** `rust-core/src/re_lift.rs` (new) plus
`rust-core/assets/isa/``.json` (the manifests). Nothing else changes.

**What it reuses.** `re_ir` (the target), `re_disasm` (the two backends
that already decode x86 with iced and the rest with capstone), `cirx_rtl`
(the Micro-RTL that the lifter lowers to), `re_cff`/`re_mba`/`re_opaque`/`re_strenc`
(the analyses that consume the IR), `kaitai_imhex` (the declarative parser
that shows how a manifest looks in this repository).

**What it costs.** The manifest format and the lifter: about 1 200 lines of
Rust. Then 150 to 400 lines of JSON per architecture. Zero new dependencies.
The first architecture end to end (6502 or Z80, the smallest): about 400 lines
of manifest and 2 days.

**How it is tested.** A golden fixture per architecture (the idea 7) with the
expected IR, and a DIFFERENTIAL test against the reference disassembler: the
same bytes decoded by the backend and by the manifest have to agree, or the
manifest is wrong. The fixture is a file in `artifacts/re-corpus/` and the
comparison is the bank of this lane (the same machinery, the same tolerance
policy).

### 12.2 The system layer as data (the idea 3)

**The idea.** The memory map, the hardware registers, the conventions of the
loader and the container formats are DATA per system (PC-88, MSX2, PC Engine,
Mega Drive, Sega CD, Saturn, PS1, N64, GBA, DS and the modern ones), so a new
system is a manifest and not a module.

**The data model.** `SystemSpec` with `id`, `generation`, `memory_map`
(the regions with their permissions), `hardware` (the registers with their
reset values), `loader` (the conventions: the entry point, the
relocations, the header), `containers` (the formats that the system
accepts) and `media` (the tiles, the palettes and the codecs).

**Where it lives.** `rust-core/src/re_system.rs` plus the manifests beside
the ISA ones.

**What it reuses.** `kaitai_imhex` (the declarative binary parsers that are
already a manifest in disguise), `hw_mapper` (the annotator of the
hardware registers), `rom_locator` (the discovery of the ROMs), `tile_vram`
(the media), `re_lift` (the memory model that the lifter consumes) and the
`ArchProfile` of the specification of this lane (the profile of the
architecture is the same kind of thing).

**What it costs.** About 800 lines of Rust and 100 to 300 lines of JSON per
system. Zero new dependencies.

**How it is tested.** A round trip (parse, serialize, parse, compare) per
manifest, and one golden fixture per system: a header of a real ROM that the
manifest has to describe (the offset of the entry point, the regions, the
relocations).

### 12.3 The deterministic interpreter (the idea 4)

**The idea.** A deterministic interpreter per CPU (no JIT, no execution of the
binary): it traces, dumps the state and validates a hypothesis with a step
budget. The "fire test": if the hypothesis about a function survives the
interpreter, it is very likely true.

**The data model.** `Emulator` with `isa` (the manifest), `memory`
(`MemorySpace` with the regions of the system), `state` (the registers
and the flags, versioned), `budget` (the steps, the wall clock and the
memory) and `Trace` (the events, hash stable).

**Where it lives.** `rust-core/src/re_emul.rs`.

**What it reuses.** `cirx_rtl` (its Micro-RTL is ALREADY an interpreter of
a subset of AArch64: `Machine`, `MemorySpace`, `step`, `run_block`),
`re_lift` (the lifter that feeds it), the memory model of the section 3.3.2
(the predicate of overlap that this lane checks exhaustively, 1 638 400 cases),
`re_checks::Rng64` (the generator of the traces) and the bank of this
lane (the conformance vectors of the reference are the FIRST fixture of the
interpreter).

**What it costs.** About 1 500 lines for the first two architectures, then
about 200 lines per manifest (the interpreter is a state machine over the
manifest, not over the assembly). Zero new dependencies.

**How it is tested.** The vectors of the reference implementation (they already
run: 5/5), the traces as golden fixtures with their hashes, and the property
that the trace of the same input is the same hash twice (the reproducibility
that the sandbox of the section 7 demands).

### 12.4 The corpus, the golden fixtures and the provenance (the ideas 7 and 8)

**The idea.** Every lifter, every decoder and every manifest has fixtures with
the expected output, and the coverage ledger becomes a MEASURED artifact of the
CI instead of a document. Every analysis emits a manifest (the inputs with
their hashes, the tool, the version, the system profile, the findings with
their confidence).

**The data model.** `CorpusEntry` with `id`, `system`, `generation`,
`input` (the path and the sha256), `expected` (the path and the
sha256 of the expected output), `tool`, `commit` and `verdict`.
The provenance of an analysis is the manifest of the owner (the rule of the
artifacts), extended with the confidence of each finding.

**Where it lives.** `rust-core/src/re_corpus.rs` plus `artifacts/re-corpus/`.

**What it reuses.** The rule of the artifacts of the owner (already applied in
this lane: `artifacts/MANIFEST.ndjson`), `re_bank` (the comparison with
the tolerance policy), `re_record` (the verification record that every
finding carries) and the jobs of the CI of the crates (`cargo test
--manifest-path crates/quality/Cargo.toml`).

**What it costs.** About 600 lines of Rust and the fixtures themselves (the
expensive part is the corpus, not the code). Zero new dependencies.

**How it is tested.** The bank IS the test: a fixture that is not compared
against an expected output is not a test, and the bank says so (a metric of
the golden that the engine does not produce is a MISMATCH, never a silent
skip). The coverage ledger is the count of the fixtures that pass, published
as an artifact of the CI.

### 12.5 The differential analysis (the idea 12)

**The idea.** Two builds of the same binary, compared: the cheapest way to
find the interesting code (the patch of a cheat, the version of a runtime, the
change of a compiler).

**The data model.** `DiffReport` with `pairs` (the two blobs with their
hashes), `hunks` (the regions that changed, with the bytes), `signatures`
(the patterns that the change matches: a compiler runtime, an obfuscator) and
`carried` (the symbols that the change does not touch, which is what
makes the report readable).

**Where it lives.** `rust-core/src/re_diff.rs`.

**What it reuses.** `bindiff` (the matcher that ALREADY exists: 102 lines
and a multi-ISA cross-platform matcher), `re_disasm` (the decoder of both
sides), `re_ir` (the CFG of both sides, to compare the graphs and not
only the bytes), the rule of the artifacts (two runs of the same analysis are
already diffable, because the names carry the digest) and `re_record` (the
verification record of the difference).

**What it costs.** About 700 lines of Rust; the matcher is already there, so
the marginal cost is the pairing, the graph comparison and the signatures.
Zero new dependencies.

**How it is tested.** A pair of real builds of the same binary as the fixture,
with the expected hunks and the expected carried symbols, compared by the bank.

### 12.6 Which one first, and why

**The data-driven lifter (12.1) is the first one.**

1. **It is the multiplier.** Every analysis of the daemon is written once over
   the IR and then works on every generation. The five other ideas and the
   twenty modules of RE that already exist consume the IR: without the bridge
   between the ISA and the IR, each architecture is a separate project.
2. **It is the only one whose cost is FRONTIER-PERMANENT.** The eighth
   architecture is a manifest of 300 lines, not 2 000 lines of Rust. The
   other ideas pay their cost once per architecture anyway.
3. **The two halves already exist.** `re_ir` (552 lines) and `re_disasm`
   (298 lines, with iced for x86 and capstone for the rest) are there. What
   is missing is the bridge, and the bridge is data.
4. **It unblocks the other four.** The emulator (12.3) needs the lifter to
   feed it; the corpus (12.4) needs fixtures of something that exists; the
   differential (12.5) needs the CFG of the IR to compare graphs and not only
   bytes; the system layer (12.2) needs the memory map that the lifter
   consumes.
5. **Its first step is cheap and proves the shape.** One architecture end to
   end (6502 or Z80: 8-bit, no flags to speak of, a hundred opcodes) with a
   manifest and its fixtures. If the shape of the manifest survives an 8-bit
   CPU, it survives an ARM64.

What I would NOT do first, and why: the emulator is the most impressive and
the most expensive, and it needs the lifter; the differential analysis has the
least marginal value (the matcher is already there); the system layer is data
work that waits for the memory model of the IR; the corpus is cheap but it
needs fixtures of something that does not exist yet.

## 13. What this lane deliberately did NOT do (and why)

1. **The merge into `rust-core/src/cirx_rtl.rs` was NOT done.** The brief
   asks for it and the boundary forbids modifying an existing module. What IS
   done: the new module `cirx_conformance.rs` restores the ten dropped
   items of the reference and runs the five vectors against the integrated
   engine (5/5, measured). The lines that would go into `cirx_rtl.rs` are
   the five vectors as `#[cfg(test)]` tests (the bodies are in
   `cirx_conformance.rs`, in the functions `vector_cond_semantics`,
   `vector_memory`, `vector_exec`, `vector_ssa` and
   `vector_smt`) and the two fixtures `diamond` and `loop_cfg`.
2. **The dispatch arms were NOT added** to `rust-core/src/main.rs` nor to
   `rust-core/src/bin/md-re.rs`: the boundary says to list them. They
   are in the section 2, ready to paste.
3. **Nothing was deleted.** `lto-decomp/`, `re_pipeline/` and
   `go-retool/` are exactly as they were.
4. **The forbidden files were NOT touched:** `rust-core/src/sshd.rs`, the
   modules `sshd_*`, the files that use `zip::`, `crates/intel`,
   `crates/oneliner`, `crates/rescate`, `deploy/`, `daad/` and
   every workflow.
5. **No CI job was added** (the workflows are forbidden). The gate is the
   subcommand with its exit code; the job would be six lines:
   `cargo run --bin megadaemon-core -- re-spec-check lto-decomp/spec/....md`
   in the job of the quality.
6. **The artifacts were NOT written on the device**: this sandbox has no
   device (`adb` is not installed, `/data/adb/megadaemon` does not
   exist). The commands are in the section 10.
7. **The bank of the repository was NOT run** (the linker needs more RAM than
   the sandbox has). The exact command is in the section 11 and the vehicle
   that ran the same code is named there.
8. **The duplications of the section 3 were NOT consolidated.** The six copies
   of `sha256_hex`, the polarity of `cirx_rtl.rs:1116` and the
   quantile of `cirx_rtl.rs:1111` stay: consolidating them means
   modifying six existing modules, which the boundary forbids. The list of the
   places is the deliverable of that work.
9. **`re_pipeline/` was NOT ported**, as the brief says: it is read for
   ideas (the two Ghidra extractors, the angr analyzer, the symbolic telemetry
   of Frida) and it stays a preserved prototype.
10. **No new crate, no new dependency, no new shell file and no new Python
    file** were added. The only edit to an existing file is the five
    `pub mod` declarations in `rust-core/src/lib.rs` (the gate of
    hygiene verifies that every module declared resolves and that nothing is
    declared twice).

## 14. How to reproduce

@```bash
# the bank and the vectors (the modules by path, outside the repository)
cd /workspace/scratch/bench-lto && cargo build --release --offline
./target/release/bench-lto /workspace/scratch/wt-ltodecomp/lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md

# the bank of the repository, on a machine with RAM
cd rust-core && cargo test --test re_spec_banco -- --nocapture

# the gates
/workspace/scratch/tc-banco/release/md-gates sintaxis
/workspace/scratch/tc-banco/release/md-gates lang
/workspace/scratch/tc-banco/release/md-gates higiene
/workspace/scratch/tc-banco/release/md-gates nativo
@```

The patch: `git diff origin/main..agent/lto-decomp-nativo` (two commits: the
engine and this report with the artifacts).
