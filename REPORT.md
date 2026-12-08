# The nativization of `lto-decomp/` — the engine of the specification inside the daemon

**Branch:** `agent/lto-decomp-nativo` · **Base:** `origin/main` (`4fd38640`)
**Commits:** `c13fd29a` the engine · `da012770` the report and the artifacts · `9fc71648` the merge of the reference · `bec6bee9` the fix de la lema · `95c66b1d` el cableado y los artefactos
**Measured:** `cargo check --lib` rc=0 · `cargo test --test re_spec_banco` **6/6** · the bank 16/16 ·
the checks 0 errors · the vectors 5/5 · the gates `sintaxis`/`lang`/`higiene`/`nativo` green.

**The second delivery (2026-12-08)** closed the four gaps of the first one:
the merge of the CIRX reference is now DONE inside `rust-core/src/cirx_rtl.rs`
(the nine missing items are back and the difference is measured), the dispatch
arms are WIRED (the five subcommands of `megadaemon-core`, the five of the
CLI `md-re` and the MCP tool `re_spec`), the artifacts are now written by the
DAEMON (so the phone can produce its own, with the same layout and the same
manifest), and the section 12 is a researched design with the phases, the
costs, the test matrices and the risks of each of the five ideas.

## 1. What this lane does

The package `lto-decomp/` (v3.4) is the "LTO-Decomp Architecture Specification": 30
files, 7 956 lines. Six of them are Python checks that scrape the text of the
specification, a seventh runs them, two are JSON schemas that nothing reads, one
is a captured output that cannot be re-run, and one is the Rust reference
implementation of the CIRX engine.

This lane turns all of that into the daemon:

| Prototype (Python / shell) | Rust module (new) | Subcommand |
|---|---|---|
| `tools/align.py` | `rust-core/src/re_checks.rs` (`check_align`, line 186) | `megadaemon-core re-spec-check --only align` |
| `tools/badges.py` | `rust-core/src/re_checks.rs` (`check_badges`, line 373) | `megadaemon-core re-spec-check --only badges` |
| `tools/conformal.py` | `rust-core/src/re_checks.rs` (`check_conformal`, line 301; the generator is `cirx_rtl::Rng64`, line 1266) | `megadaemon-core re-spec-check --only conformal` |
| `tools/overlap.py` | `rust-core/src/re_checks.rs` (`check_overlap`, line 82) | `megadaemon-core re-spec-check --only overlap` |
| `tools/polarity.py` | `rust-core/src/re_checks.rs` (`check_polarity`, line 146) | `megadaemon-core re-spec-check --only polarity` |
| `tools/lint_spec.py` | `rust-core/src/re_checks.rs` (`lint` line 658, `lint_structural` line 871) | `megadaemon-core re-spec-check --only lint` |
| `tools/run_checks.sh` | `rust-core/src/re_spec.rs` (`run_text` line 1008, `run_file` line 1053, `dispatch` line 1064) | `megadaemon-core re-spec-check` |
| (the captured output) | `rust-core/src/re_bank.rs` (`run` line 204, `dispatch` line 263) | `megadaemon-core re-spec-bank` |
| `schemas/scratchpad-entry-v3.json` | `rust-core/src/re_record.rs` (`ScratchpadEntry` line 313, `Contract` line 297) | `megadaemon-core re-record validate` |
| `schemas/verification-record-v3.json` | `rust-core/src/re_record.rs` (`VerificationRecord` line 357) | `megadaemon-core re-record validate` |
| `llm-kit/OBLIGATIONS.json` | `rust-core/src/re_spec.rs` (`obligations_context` line 1128, `agent_context` line 1164) + `rust-core/src/re_record.rs` (`discharge_obligations` line 606) | the context of the agent (MCP) |
| `src/cirx_micro_rtl_v2.rs` | `rust-core/src/cirx_rtl.rs` (already integrated) + `rust-core/src/cirx_conformance.rs` (the vectors, new) | `megadaemon-core cirx-conformance` |
| `(the rule of the artifacts)` | `rust-core/src/re_artifacts.rs` (`write` line 121, `produce` line 168, `dispatch` line 223) | `megadaemon-core re-spec-artifacts` |

**The features that this lane delivers** (each one is a capability of the
daemon, not a task):

| # | The feature | Where | What it buys |
|---|---|---|---|
| F1 | The specification as a STRUCTURAL model | `re_spec` | the checks survive a rewording; a moved section does not hide a dangling reference |
| F2 | Six checks with NDJSON findings and REAL exit codes (0/1/2) | `re_checks` | the gate of the CI can read the result; nothing exits 0 while it found something |
| F3 | A structural linter with SEVEN more invariants than the prototype | `re_checks` (`lint`, `lint_structural`) | the cross-document deviations (the absolute set, the enumerations) are detected |
| F4 | The two schemas as typed structures with validation | `re_record` | an unknown architecture, ABI, verdict or status is an error of the parse, not a string that slips through |
| F5 | Every finding carries its verification record, SEALED at runtime | `re_record::ReFinding::seal` | the Absolute Set Closure Lemma is enforced, not documented |
| F6 | The obligations are DISCHARGEABLE (the rule of the section 15.3) | `re_record::discharge_obligations` | the agent knows exactly what is missing to discharge each obligation |
| F7 | The context of the agent, built from the model | `re_spec::agent_context` | the agent reads the obligations natively instead of a paste of markdown |
| F8 | A reproducible bank with the captured output as the golden fixture | `re_bank` | 16 metrics compared with a known policy; a metric that the engine does not produce is a MISMATCH |
| F9 | The CIRX reference MERGED into the engine, with its vectors as TESTS | `cirx_rtl.rs` | the nine missing items of the reference are back; the four defects of the revision 1 are covered again |
| F10 | The artifacts written BY THE DAEMON, with the manifest | `re_artifacts` | the phone produces its own forensic artifacts, with the same layout and the same manifest |
| F11 | Five subcommands of `megadaemon-core`, five of `md-re` and one MCP tool | the wiring | the engine is reachable from the CLI, from the RE CLI and from the agent |
| F12 | A documented deterministic generator, shared | `cirx_rtl::Rng64` | the same check gives the same numbers on every machine (the prototype used the generator of numpy) |

4 228 new lines in the first delivery (five modules) and 936 in the second
(the merge of the reference inside `cirx_rtl.rs`, the module of the artifacts
and the wiring of the five subcommands): **six new modules**.  The existing
files that this lane touches are the five of the wiring
(`main.rs`, `bin/md-re.rs`, `mcp_ext.rs`, `mcp_server.rs` and `lib.rs`) and
`cirx_rtl.rs`, and the touch is ADDITIVE: nothing that existed changes its
behavior.

## 2. The wiring (applied, not just listed)

The owner's order of 2026-12-08 was to improve the gaps of the first delivery,
and one of them was that the dispatch arms were only LISTED.  They are now
WIRED, and the five files that the boundary of the lane protected are the only
existing files that this lane touches (and only additively):

| File | What was added |
|---|---|
| `rust-core/src/main.rs` | five arms (`re-spec-check`, `re-spec-bank`, `re-record`, `cirx-conformance`, `re-spec-artifacts`) and five lines of help |
| `rust-core/src/bin/md-re.rs` | the same five arms with the names of the CLI (`spec-check`, `spec-bank`, `record-validate`, `cirx-conformance`, `spec-artifacts`) and the help |
| `rust-core/src/mcp_ext.rs` | the tool `re_spec` (the definition and the dispatcher) |
| `rust-core/src/mcp_server.rs` | the tool `re_spec` in the list of the server |
| `rust-core/src/cirx_rtl.rs` | the merge of the reference (the section 8) |

The arms of `rust-core/src/main.rs`, next to the `"cirx-ssa"` arm:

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
        "re-spec-artifacts" => {
            let code = re_artifacts::dispatch(&args[2..]);
            std::process::exit(code);
        }
@```

The MCP tool (the definition in `mcp_ext.rs` and `mcp_server.rs`, the
dispatcher in `mcp_ext.rs`) answers with the obligations of the
specification, with the context of the agent (the obligations, the absolute
set, the guarantee classes and the map of the sections) or with the findings of
the check in NDJSON:

@```rust
        "re_spec" => {
            let accion = {
                let a = s("accion");
                if a.is_empty() { "obligations".to_string() } else { a }
            };
            match accion.as_str() {
                "check" => { /* re_spec::run_file -> to_ndjson */ }
                "context" => { /* re_spec::agent_context */ }
                _ => { /* re_spec::obligations_context */ }
            }
        }
@```

Every entry point returns a real exit code: **0** clean, **1** with findings of
the error severity, **2** with a usage or IO error. Nothing exits by panic and
nothing exits 0 while it found something.

## 3. The duplication findings (file:line)

The lane adds code next to code that already exists.  These are the places
where the new code repeats what `rust-core` already had (measured, not
guessed):

| # | The duplication | Where the old one is | Where the new one is | State |
|---|---|---|---|---|
| D1 | The exhaustive polarity of the carry (65 536 pairs) | `rust-core/src/cirx_rtl.rs:1116` `verify_flag_polarity_8bit()` | `rust-core/src/re_checks.rs:146` `check_polarity()` | open |
| D2 | The conformal quantile `k = ceil((n + 1)(1 - alpha))` | `rust-core/src/cirx_rtl.rs:1111` `conformal_quantile()` | `rust-core/src/re_checks.rs:220` `coverage()` (the arm `Rule::Corrected`) | open |
| D3 | The Absolute Set Closure Lemma | `rust-core/src/cirx_rtl.rs:1042` `verify_badge_closure(&str, bool)` | `rust-core/src/re_record.rs:521` `ReFinding::seal(&[String])` | open |
| D4 | The guarantee class as a value | `rust-core/src/cirx_rtl.rs:1052` (a `&str` compared against `"formal_control_flow"`) | `rust-core/src/re_record.rs:132` (`enum GuaranteeClass`, nine values) | open |
| D5 | The digest of a text in hexadecimal | `antigravity_endpoint.rs:189`, `antigravity_fake_so.rs:81`, `antigravity_intel.rs:185`, `apk_deobfuscator.rs:305`, `apk_inventory.rs:118`, `app_intel.rs:978` (six copies) | `rust-core/src/re_spec.rs:999` `sha256_hex()` (the seventh) and `rust-core/src/re_artifacts.rs:59` `sha256_text()` | open |
| D6 | The deterministic generator (xorshift64) | the reference `lto-decomp/src/cirx_micro_rtl_v2.rs` (`Rng`) | `rust-core/src/cirx_rtl.rs:1266` `Rng64` | **RESOLVED by the merge of 2026-12-08**: the reference lives in the module and `re_checks` uses it |

**D3 is the one that matters.**  The old implementation takes a string and
hardcodes the absolute set as `"formal_control_flow"`; the new one takes
the set from the model of the specification and uses a typed class.  The two
disagree about what the absolute set is: the specification says two different
things about it (the section 10.2 rule 1 names
`{formal_control_flow, formal_trace_equivalence}`, the closure lemma of the
section 15.2 names `{formal_control_flow}`), and the runnable code has to pick
one.  This lane picks the lemma (the conservative one) and REPORTS the
divergence (the finding `X-01`).

**D1, D2, D4 and D5 are left in place on purpose.**  The boundary of the lane
forbids touching an existing module, so the old copies stay.  The right fix,
when the integrator allows it, is: `cirx_rtl::verify_flag_polarity_8bit()` and
`cirx_rtl::conformal_quantile()` become thin wrappers over
`re_checks::check_polarity()` and `re_checks::coverage()`, the
`GuaranteeClass` replaces the `&str` of `verify_badge_closure`, and the
six copies of `sha256_hex` become one helper.  That is six files and two
lines each, and it is NOT done here.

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

The artifact `artifacts/lto-decomp/speedup-435ff6b4.json` holds the numbers of
the run that produced the artifacts (a different window of the same loaded
machine: overlap 9 087 ms against 83.83 ms, polarity 76 ms against
0.001382 ms, align 45 ms against 0.2092 ms, badges 26 ms against 0.0410 ms,
conformal 7 027 ms against 464.87 ms; 16 261 ms against 549.0 ms in total,
29.6x). The two windows agree on the ratios within the noise of the load; the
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
and 7 warnings**, exit code 0 (the gate is green and can be adopted by the CI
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

## 8. The merge of the CIRX reference (done, and the difference measured)

The brief asked for the reference (`lto-decomp/src/cirx_micro_rtl_v2.rs`,
743 lines) to be MERGED AND IMPROVED into `rust-core/src/cirx_rtl.rs`.  The integration
of the first delivery had kept the normative layer but had DROPPED ten items
of the reference, five of them the conformance vectors.  On 2026-12-08 the
merge was completed: the reference lives inside the module, and the module is
the engine.

The item-level comparison (the two sources parsed and normalized, item by
item) BEFORE and AFTER the merge:

| | Reference (v2) | Integrated, before | Integrated, after |
|---|---:|---:|---:|
| lines | 743 | 1 694 | **2 231** |
| items | 39 | 40 | **50** |
| identical items | | 7 | 7 (`Reg`, `ALL_REGS`, `fmt`, `ALL_FLAGS`, `MemorySpace`, `Machine`, `defs_uses`) |
| changed items | | 22 | 23 (the formatting and the documentation; the semantics are the same) |
| **items of the reference that were MISSING** | | **10** | **1** (`main`: the runner of the reference is the daemon itself) |
| items that the normative layer adds | | 11 | 11 (`CirxPipelineReport`, `verify_badge_closure`, `compute_risk_score`, `cirx_min_reaching_preds`, `cirx_track_a_min`, `cirx_track_a2_min`, `route_track`, `conformal_quantile`, `verify_flag_polarity_8bit`, `run_reference_pipeline`, `tests`) |

**The nine items that were missing and are now inside the module** (with the
name that the Rust convention gives them):

| The reference | Now | Where |
|---|---|---|
| `Rng` | `Rng64` | `rust-core/src/cirx_rtl.rs:1266` |
| `edge_values` | `edge_values` | `rust-core/src/cirx_rtl.rs:1299` |
| `diamond` | `diamond_cfg` | `rust-core/src/cirx_rtl.rs:1327` |
| `loop_cfg` | `loop_cfg_fixture` | `rust-core/src/cirx_rtl.rs:1377` |
| `t_cond_semantics` | `vector_cond_semantics` | `rust-core/src/cirx_rtl.rs:1423` |
| `t_memory` | `vector_memory` | `rust-core/src/cirx_rtl.rs:1494` |
| `t_exec` | `vector_exec` | `rust-core/src/cirx_rtl.rs:1551` |
| `t_ssa` | `vector_ssa` | `rust-core/src/cirx_rtl.rs:1648` |
| `t_smt` | `vector_smt` | `rust-core/src/cirx_rtl.rs:1741` |

**The improvement over the reference, not only the merge:**

- The vectors are **public**: they run at runtime through the subcommand
  `megadaemon-core cirx-conformance`, not only in the tests.  There is ONE
  definition of each vector: `cirx_conformance.rs` calls the ones of the
  module, it does not copy them.
- The vectors are **tests of the module**: five `#[test]` functions next to the
  other fourteen, so the merge is protected by `cargo test` and not only
  by a subcommand.
- The generator moved to where the reference shipped it: `re_checks` uses
  `crate::cirx_rtl::Rng64` (one generator for the checks and for the
  vectors), which removes one duplication of the first delivery.
- The masks of the width (`Width::mask`, `bits`, `sign_bit`) are private to
  the module: inside it the vectors use them, instead of re-implementing them
  (the first delivery had to copy them into `cirx_conformance.rs`).
- The reference covered FOUR defects of the revision 1 (the signed load of 64
  bits that panicked, the overlap that wraps around, the read of a memory
  that was never written, the call that did not rename its clobbers): they are
  covered again, and now by the tests of the module.

**Measured: 5 of 5 vectors pass against the integrated engine**, and the bank
of the specification is still 16 of 16.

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

## 10. The artifacts (the rule of the owner, and now it is CODE)

One directory: `artifacts/lto-decomp/` in the repository,
`/data/adb/megadaemon/artifacts/lto-decomp/` on the device, with the SAME layout.  Every
artifact carries the digest of its content in its NAME (so a re-run never
overwrites and two runs can be diffed) and a line in `artifacts/MANIFEST.ndjson`
with the path, the sha256, the bytes, the producer (tool + version + commit),
the inputs with their hashes, the timestamp, the reason and the `forensic` flag.

**What changed on 2026-12-08:** the rule was, until then, applied by a shell
script of the lane, which meant that the PHONE could not produce its own
artifacts.  Now the writer is a module of the daemon
(`rust-core/src/re_artifacts.rs`: `write` line 121, `produce` line 168,
`dispatch` line 223) and the phone runs the same code:

@```bash
# on the phone (or on the PC), with the same layout and the same manifest
megadaemon-core re-spec-artifacts lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md \
    --out /data/adb/megadaemon/artifacts
@```

The writer computes the digest of the content, names the file with it, and
appends the line of the manifest.  The timestamp is computed WITHOUT a
dependency (the civil date from the days of the epoch, the algorithm of Howard
Hinnant) so that the phone does not need a calendar library.

**The artifacts of this run** (produced by the writer of the daemon and by the
script of the lane, which adds the three artifacts of the research):

| Artifact | Producer | Forensic | What it is |
|---|---|---|---|
| `checks-<sha8>.ndjson` | the daemon | yes | the findings of the six checks, in NDJSON |
| `bank-<sha8>.json` | the daemon | yes | the bank against the captured output |
| `conformance-<sha8>.json` | the daemon | yes | the five vectors against the integrated engine |
| `speedup-<sha8>.json` | the script of the lane | no | the times of the prototype and of the engine |
| `python-checks-<sha8>.txt` | the script of the lane | yes | the captured output of the six Python checks |
| `golden-checks_output-<sha8>.md` | the script of the lane | yes | the captured output of the prototype (the golden fixture) |

**The device copy is still NOT done from this sandbox**: there is no device
here (there is no `adb` and `/data/adb/megadaemon` does not exist).  What changed is that
the copy is now ONE COMMAND of the daemon, and the daemon can also produce the
copy ON the device, without a PC:

@```bash
adb shell 'megadaemon-core re-spec-artifacts /data/adb/megadaemon/lto-decomp/spec/....md \
    --out /data/adb/megadaemon/artifacts'
@```

## 11. The verification (what was run and what was not)

| Check | Command | Result |
|---|---|---|
| The crate compiles | `cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false CARGO_TARGET_DIR=<dir> nice -n 19 cargo check --lib -j 1 --offline` | **rc=0** (74 warnings, ALL pre-existing: 0 of them in the new modules) |
| **The bank of the repository** | `cargo test --test re_spec_banco --offline -- --nocapture` | **6 passed, 0 failed, exit 0** (113.57 s) — MEASURED on 2026-12-08 (it was NOT MEASURED in the first delivery) |
| The binaries of the wiring | `cargo build --bin megadaemon-core --bin md-re --offline` | **rc=0** (0 errors; `megadaemon-core` compiled with 7 warnings, all pre-existing; `md-re` with 0 errors) |
| The bank | `re_bank::run(spec, re_bank::GOLDEN)` | **16/16 metrics agree, 0 mismatches, exit 0** |
| The checks | `re_spec::run_text(spec, ...)` | **0 errors, 7 warnings, exit 0** (the seventh is the X-01, which the fix of the lemma made visible) |
| The vectors | `cirx_conformance::run()` | **5/5 pass** against the integrated engine |
| The syntax gate | `md-gates sintaxis` | **OK** |
| The language gate | `md-gates lang` | **OK** (the count of Spanish comments is UNCHANGED: the new code is 100 % American English) |
| The hygiene gate | `md-gates higiene` | **OK** (nothing declared twice, every module declared) |
| The nativization gate | `md-gates nativo` | **OK** (this lane adds NO shell and NO Python to the repository) |

### 11.1 The recipe to LINK the tests of the daemon in a small machine

The first delivery could not run the bank of the repository: the LINKER of the
test binary of the daemon needs more RAM than a 5 GB sandbox has (the
compiler is fine, the linker is what dies).  The recipe that works, MEASURED
on 2026-12-08:

@```bash
cd rust-core
CARGO_PROFILE_DEV_DEBUG=0 \
CARGO_PROFILE_TEST_DEBUG=0 \
CARGO_INCREMENTAL=0 \
CARGO_TARGET_DIR=/workspace/scratch/tc-lto-test \
RUSTFLAGS="-C linker-features=-lld" \
nice -n 19 cargo test --test re_spec_banco --offline -- --nocapture
@```

What each part buys:

- `CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_PROFILE_DEV_DEBUG=0`: the debug information is
  the biggest part of the link; without it the link fits.
- `RUSTFLAGS="-C linker-features=-lld"`: the `rust-lld` that the toolchain
  brings (in `lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld`) instead of the
  GNU linker: it needs a fraction of the memory.
- `CARGO_TARGET_DIR` in another directory: the tree of the repository is
  not polluted.

With the recipe, the build of the test binary took **14 min 51 s** (the first
time, from zero) and the six tests took **113.57 s**.  This is the recipe to
put in the documentation of the repository: without it, the tests of the
daemon are NOT runnable in a small machine.

### 11.2 What the bank of the repository FOUND

The first run of the bank (before the fix of the lemma) failed with "the
absolute set": the lemma of the closure of the section 15.2 writes the set in
LaTeX (`\texttt{formal\_control\_flow}`) and the extraction rejected the word because of
the escapes.  The consequence was that the finding `X-01` (the absolute set is NOT
the same in the soundness rules and in the lemma) was NEVER emitted: half of
the comparison was empty.  Fixed (commit `bec6bee9`) and the bank passes
6 of 6.  This is the SECOND real bug that the bank of the repository found
(the first one was the heading of the sections, which parsed `20.1` as `20`).

### 11.3 The measurement vehicle

The numbers of this report come from a vehicle OUTSIDE the repository
(`/workspace/scratch/bench-lto/`) that compiles the NEW modules of the
daemon BY PATH (`#[path]`) and runs them: the numbers are the numbers of
the product code, not of a copy.  The vehicle is not part of the patch; the
bank that it runs IS (`rust-core/tests/re_spec_banco.rs`), and it is now
MEASURED here (6 of 6).

## 12. The five ideas, researched and developed

### 12.0 The research: what the state of the art says (and what it costs to copy)

The five ideas of the brief are not new: they are the convergent direction of
the field.  What follows is what the literature and the tools that ship it
actually do, because a design that ignores the state of the art is a design
that will be thrown away.

| What exists | What it proves | Source |
|---|---|---|
| **SLEIGH** (Ghidra): a language that describes a processor and translates each instruction into p-code. The model is THREE concepts: the **address space**, the **varnode** and the **operation**. | The description of an ISA is a FIRST-CLASS artifact, not code. The three concepts are enough to describe both the decoding and the semantics. | https://ghidra.re/ghidra_docs/languages/html/sleigh.html |
| **TableGen** (LLVM): the machine description of a target is generated code. | The same shape, in the compiler world: the target is data plus a generator. | https://llvm.org/docs/CodeGenerator.html |
| **ASL** (Arm) and **Sail**: the formal specification of an ISA, with the semantics of every instruction. | The semantics CAN be written down formally, and there is a decades-old list of the efforts (ASL, Sail, SLED, LISA, Remill, reopt, rev.ng, McSema, BinRec, Dagger, llvm-mctoll, TCG). | https://alastairreid.github.io/RelatedWork/notes/isa-specification/ |
| **BinSym** (2024): lifting a binary to an IR from the FORMAL semantics of the ISA, for symbolic execution. The evaluation found **five previously unknown bugs in the lifter of angr**. | The formal semantics are not academic: they found real bugs in a production lifter. And the cost of the formal route is a research project. | https://arxiv.org/html/2404.04132v2 |
| **SymCC**: "Don't interpret, compile!" — the symbolic execution is COMPILED into the binary, with the semantics of each instruction expressed in the IR. | There are TWO ways to get an interpreter (interpret the binary, or compile the semantics), and the second is orders of magnitude faster. | https://files.usenix.org/s3fs-public/cdn/sec20-poeplau.pdf |
| **The IR Lifting Benchmark**: compares Ghidra p-code, angr VEX and BAP BIL with the same metrics (performance, control flow, lifted semantics). | There is an AGREE-ON-METRIC benchmark for the lifters. The coverage ledger of this daemon can adopt its metrics instead of inventing new ones. | https://awesomerea.org/resources/ir-lifting-benchmark/ |
| **Mil Capivaras** (Rust): an emulator validated against the Verilog of the hardware, INSTRUCTION BY INSTRUCTION, with five levels of accuracy (Low, Medium, High, Cycle-accurate, Subcycle). | The levels of accuracy are the right granularity for a RE emulator: "High" (whole instructions with their exact cycle counts) is enough for RE and is a fraction of the cost of cycle accuracy. | https://github.com/PSGM-Romhacking/mil_capivaras/blob/main/docs/accuracy.md |
| **The binary diffing tools**: BinDiff (closed source), Ghidra Version Tracking (needs symbols), **ghidriff** (fuzzy matching and similarity scoring, works on stripped binaries), **Diaphora** (IDA, exports to SQLite, mixes heuristics, graph isomorphism and fuzzy matching), patchdiff2. | The state of the art is a SCORE with several signals, not a hash. The SQLite intermediate of Diaphora is the right shape for the result of a diff. | https://www.packetlabs.net/posts/binary-diffing/ |
| **REBench** (ACM 2025): a benchmark for LLMs on stripped binaries, with binaries spanning MULTIPLE ARCHITECTURES AND OPTIMIZATION LEVELS, and a ground truth stored as byte-level stack information. | The corpus of a modern RE engine is generated, not collected: the ground truth comes from the build, not from the labels. | https://dl.acm.org/doi/10.1145/3805760.3814935 |
| **ASSEMBLAGE** (NeurIPS 2024): an automatic binary dataset, generated by compiling with many compilers and flags. | The same: the corpus is a build matrix. | https://papers.nips.cc/paper_files/paper/2024/file/6bbefc73a187dd42e0dc065b4e7a0615-Paper-Datasets_and_Benchmarks_Track.pdf |
| **Kaitai Struct** (`.ksy`): the library of the binary formats, described declaratively. | A format IS a manifest; the ecosystem, the visualizer and the generated readers exist. | https://github.com/kaitai-io/kaitai_struct_formats |

**What the research changes in the design:**

1. The data model of the ISA is NOT a table of instructions: it is the three
   concepts of SLEIGH (address space, varnode, operation). The manifest of the
   daemon follows them, so the model can be mapped to SLEIGH, to TableGen and
   to p-code without a translation layer.
2. The semantics have TWO tiers, and the daemon needs both: a FAST tier (the
   table of the operations, enough for the analyses) and a FORMAL tier (the
   semantics of Sail/ASL, used to VALIDATE the fast tier, exactly as BinSym
   validated angr). The fast tier is what the analyses consume; the formal
   tier is what proves it.
3. The coverage ledger has to speak the metrics of the IR Lifting Benchmark,
   not invented ones.
4. The emulator has to declare its level of accuracy (the five levels of Mil
   Capivaras) and the trace has to be diffable up to the exact instruction
   where two implementations diverge.
5. The diff has to be a SCORE with several signals (the heuristics, the graph
   isomorphism and the fuzzy matching of Diaphora and ghidriff), and the
   result has to be a database, not a text.
6. The corpus is a BUILD MATRIX (the compilers, the flags, the architectures),
   not a pile of binaries.

### 12.1 The data-driven lifter (the ideas 1 and 2, fused)

**The idea, in one line.** The description of an ISA is DATA; the lifter is
ONE program; a new architecture is a manifest, never a module.

**Why it is the first one.** Every analysis of the daemon is written once over
the IR and then works on every generation. The repository already has the
two halves: `re_ir` (552 lines: `Ins`, `Flow`, `Block`, `Cfg`) and
`re_disasm` (298 lines, with iced for x86 and capstone for the rest).
What is missing is the BRIDGE, and the bridge is data.

**The data model** (the manifest of an ISA, in JSON, in the repository and on
the phone). The three concepts of SLEIGH are the backbone:

@```json
{
  "id": "z80",
  "generation": "8-bit",
  "word_bits": 8,
  "endian": "little",
  "address_space": {
    "regions": [
      { "name": "rom", "start": 0, "length": 16384, "kind": "read_only", "alias": null },
      { "name": "ram", "start": 0xc000, "length": 8192, "kind": "read_write", "alias": null }
    ],
    "pc": { "register": "pc", "width": 16, "mask": 65535 },
    "sp": { "register": "sp", "width": 16, "mask": 65535 }
  },
  "varnodes": {
    "r8":  { "width": 8,  "kind": "register", "encoding": { "field": "r", "index": 3, "bytes": 1 } },
    "r16": { "width": 16, "kind": "register", "encoding": { "field": "rp", "index": 2, "bytes": 2 } },
    "flags":{ "width": 8,  "kind": "flags", "bits": { "s": 0, "z": 1, "h": 4, "p": 2, "c": 3 } }
  },
  "operations": [
    { "name": "ld", "mnemonic": "ld", "opcode": { "primary": 0x40 }, "operands": ["r8", "r8"],
      "semantics": ["r8 = mem[addr]", "flags.z = (r8 == 0)"], "walls": [] },
    { "name": "ld_a", "mnemonic": "ld", "opcode": { "primary": 0x3a }, "operands": ["r8", "imm8"],
      "semantics": ["r8 = imm8"], "walls": [] }
  ],
  "modes": [ { "name": "normal", "prefixes": [] }, { "name": "cb", "prefixes": [0xcb] } ],
  "lowering": {
    "target": "megadaemon.re_ir",
    "rules": [
      { "when": "operation.name == 'ld'", "emit": [ { "op": "assign", "dst": "var($1)", "src": "load(mem, $2)" } ] }
    ]
  },
  "walls": { "max_blocks": 10000, "max_loops": 3, "max_symbolic_values": 1000000 }
}
@```

**The features** (each one is a feature of the product, not a task):

- **F1. The decoder of the manifest.** The operations and their opcodes are
  enough to decode the bytes: the manifest replaces the per-architecture
  decoder.
- **F2. The lowering to the IR.** The rules lower the decoded operation into
  `re_ir::Ins`, so every analysis of the daemon sees the same shape.
- **F3. The flag model.** The bits of the flags are declared, with their
  positions: the analyses of the flags (the MBA, the opaque predicates) stop
  guessing the position of the carry.
- **F4. The walls of the analysis.** The manifest declares the budgets (the
  blocks, the loops, the symbolic values) per architecture, instead of the
  global constants of the engine.
- **F5. The modes and the prefixes.** The state of the decoder (the mode, the
  prefix) becomes part of the IR, so a decoder that forgets the mode is a
  decoder that is caught by the fixtures.
- **F6. The formal tier.** A manifest may declare, for a subset of the
  operations, the FORMAL semantics (the expressions of Sail/ASL). The engine
  checks the fast tier against the formal tier on the corpus, exactly as
  BinSym checked angr. This is the feature that turns the lifter from "good
  enough" into "auditable".
- **F7. The profile of the architecture.** The manifest IS the `ArchProfile` of
  the specification of this lane (`re_spec` parses it): the C-PA check of
  the linter can then verify the manifest instead of a struct in a document.
- **F8. The differential decoder.** The manifest decoder and the reference
  decoder (iced, capstone) are compared over the corpus; a disagreement is a
  finding with the bytes that disagree.
- **F9. The coverage ledger.** The ledger of the specification (the rows V-NN
  and L-NN) becomes the MEASURED coverage of the lifter: the operations
  covered, the semantics validated, the walls hit.
- **F10. The export.** The manifest can be exported to the formats of the
  field (a TableGen-like table, a SLEIGH-like file) so that the work is not
  locked in this daemon.

**Where it lives.** `rust-core/src/re_lift.rs` (the decoder, the lowering,
the validation of the manifest) and `rust-core/assets/isa/` (the manifests).
Nothing else changes: the analyses of the daemon keep consuming `re_ir`.

**What it reuses.** `re_ir` (the target), `re_disasm` (the two reference
decoders), `cirx_rtl` (the Micro-RTL that the lifter lowers to, with its
vectors as the first fixture of the lifter), `re_cff`/`re_mba`/`re_opaque`/`re_strenc`
(the analyses that consume the IR), `kaitai_imhex` (the declarative parser
that shows how a manifest looks here), `re_spec` (the model and the linter of
the specification, which will check the manifests) and `re_record` (the
verification record that every finding of the lifter carries).

**The phases and the cost.**

| Phase | What | Cost |
|---|---|---|
| M1 | The format of the manifest, the loader, the validator (the schema of the manifest is checked by the engine) | 600 lines |
| M2 | The decoder of the manifest: the opcodes, the modes, the operands | 700 lines |
| M3 | The lowering to `re_ir`: the rules, the flags, the walls | 700 lines |
| M4 | The FIRST architecture end to end: 6502 (the smallest: 8-bit, no flags to speak of, 56 opcodes) | 250 lines of manifest |
| M5 | The differential decoder against the reference (F8) and the coverage ledger (F9) | 400 lines |
| M6 | The formal tier (F6): the semantics of a subset, validated against the corpus | 500 lines + the formal source of the subset |
| M7 | The export (F10) and the other architectures (Z80, 6502 done; then the 8-bit and the 16-bit families) | 500 lines + 200 lines per architecture |

Total to a working lifter with one architecture: about **2 900 lines of Rust
and 250 lines of manifest**. Total to four architectures with the formal tier:
about **4 500 lines**. Zero new dependencies (the manifests are JSON, parsed
with `serde_json`).

**The test matrix.**

| Test | What it proves | Where |
|---|---|---|
| The manifest is valid | the schema of the manifest is checked (the required fields, the types, the enum of the operations) | the unit tests of `re_lift` |
| The round trip | manifest -> decode -> manifest (the decoder is deterministic and reversible where it can be) | the unit tests |
| The golden fixtures | each operation of the manifest has a byte sequence and an expected IR | `artifacts/re-corpus/isa/<arch>` |
| The differential | the manifest and the reference decoder agree on the corpus (the disagreements are findings) | the bank of the corpus |
| The formal validation | the fast tier and the formal tier agree on the subset | the bank of the corpus |
| The analyses | the MBA, the opaque predicates, the CFG and the strings work on the lifted IR of each architecture | the existing banks of `re_mba` and `re_cff` extended |

**The risks, and how they are retired.**

- *The manifest is not expressive enough.* Mitigation: the first manifest is
  6502 (the smallest real ISA); if it does not fit, the format is wrong and
  it is changed in M2, not in M7.
- *The fast tier drifts from the hardware.* Mitigation: F6 (the formal tier)
  and F8 (the differential), with the corpus of the idea 7.
- *The lowering is slower than a native decoder.* Mitigation: the manifest is
  parsed ONCE into a table of operations (the hot path is a table lookup, not
  a JSON parse); the measurement is in the bank of the corpus.
- *The corpus is too small to be meaningful.* Mitigation: the corpus is the
  build matrix of REBench and ASSEMBLAGE, not a handful of binaries.

### 12.2 The system layer as data (the idea 3)

**The idea, in one line.** The memory map, the hardware registers, the
conventions of the loader and the formats of the containers are DATA per
system, so a new system is a manifest and not a module.

**Why now.** The repository already has the pieces of the puzzle and the
research says they belong together: `kaitai_imhex` (the declarative binary
parsers, 31 manifests in the daemon today), `hw_mapper` (the annotator of
the hardware registers), `rom_locator` (the automatic discovery of the
ROMs), `tile_vram` (the media) and `re_lift` (the lifter of the idea
12.1, which needs the memory map to lower the loads and the stores). The
research on the declarative formats (Kaitai) says the format IS a manifest,
and the note on the memory mapping says what is missing is "a ksy-like dialect
for describing the CONNECTION between the chunks of data and the physical space
locations". That is exactly this idea.

**The data model** (the manifest of a system, in JSON):

@```json
{
  "id": "megadrive",
  "generation": "16-bit",
  "cpu": { "manifest": "m68000", "clock_hz": 5340000 },
  "memory_map": [
    { "name": "rom",  "start": 0,        "length": 512,  "unit": "kbyte", "kind": "read_only",
      "mirrors": [ { "at": 0x200000, "length": 512 } ] },
    { "name": "ram",  "start": 0xff0000, "length": 64,   "unit": "kbyte", "kind": "read_write" },
    { "name": "vram", "start": 0xff0000, "length": 64,   "unit": "kbyte", "kind": "read_write", "alias": "ram" }
  ],
  "hardware": [
    { "name": "vdp", "kind": "video", "registers": [ { "at": 0xc00000, "name": "cr", "width": 8 } ],
      "notes": "the CRAM palette lives at the base of the VRAM" },
    { "name": "z80", "kind": "cpu", "registers": [ { "at": 0xa00000, "name": "bank", "width": 8 } ] }
  ],
  "loader": {
    "format": "rom",
    "entry_points": [ { "at": 0x100, "kind": "reset" }, { "at": 0x104, "kind": "irq" } ],
    "relocations": [ { "kind": "long", "at": 0x140, "size": 4 } ],
    "checksum": { "kind": "sum16", "at": 0x18e" }
  },
  "containers": [ { "format": "ips", "role": "patch", "magic": "PATCH" } ],
  "media": { "tiles": { "width": 320, "height": 224, "format": "planar" }, "palettes": { "format": "cram", "size": 64 } },
  "provenance": { "documentation": [ "the Mega Drive hardware manual, chapter 3" ] }
}
@```

**The features.**

- **F1. The memory map with the MIRRORS.** The Mega Drive mirrors the ROM
  every 512 KB; a manifest that cannot say it produces a lifter that
  mis-resolves a pointer. The mirrors are part of the map, with the rule that
  a region may alias another.
- **F2. The regions with their KIND.** Read-only, read-write, the I/O space:
  the aliasing analysis of the idea 12.1 uses the kind of the region, so a
  write to the ROM is detected as an impossible write.
- **F3. The hardware registers with their notes.** The annotator of
  `hw_mapper` gets its data from the manifest: the register at the
  address, its width and the note that explains what it does.
- **F4. The loader conventions.** The entry points, the relocations and the
  checksum: the finding of the "unresolved relocation" of the specification
  comes from the manifest, not from a heuristic.
- **F5. The containers.** The formats that the system accepts (the `.ips` patch, the
  `.bin` of the cartridge): the ingest of the idea 8 of the plan reads the
  manifest and knows what it is opening.
- **F6. The media.** The tiles, the palettes and the codecs: the extension of
  `tile_vram` with the per-platform palettes of the plan.
- **F7. The provenance.** Every fact of the manifest cites its documentation,
  so a claim about the hardware can be audited.

**Where it lives.** `rust-core/src/re_system.rs` and the manifests beside
the ISA ones.

**What it reuses.** `kaitai_imhex` (the format of the manifests and the
generated readers), `hw_mapper`, `rom_locator`, `tile_vram`,
`re_lift` (the memory model that the lifter consumes) and the
`ArchProfile` of the specification.

**The phases and the cost.**

| Phase | What | Cost |
|---|---|---|
| M1 | The format, the loader, the validator | 450 lines |
| M2 | The memory map with the mirrors and the kinds, and the bridge with `re_lift` | 350 lines |
| M3 | The hardware registers and the bridge with `hw_mapper` | 250 lines |
| M4 | The loader conventions and the bridge with the ingest | 400 lines |
| M5 | The first TWO systems end to end: the Mega Drive and the PC Engine (the two that the daemon already knows) | 150 lines of manifest each |
| M6 | The containers and the media | 400 lines |
| M7 | The rest of the catalog of the plan (the PC-88, the MSX2, the Sega CD, the Saturn, the PS1, the N64, the GBA, the DS) | 100 lines of manifest per system |

Total: about **1 850 lines of Rust and 150 lines of manifest per system**.

**The test matrix.** The validation of the manifest; the round trip of the
memory map (the region that contains an address is found for EVERY address of
the space, and the mirrors resolve to the same physical region); the golden
fixture of a real ROM per system (the entry point, the checksum and the
relocations of a real image); the round trip of the loader (the manifest of a
ROM describes the bytes that the ROM really has); and the differential of the
hardware notes against the documentation (a human check, published as an
artifact).

**The risks.** A system is only as good as its documentation (mitigation: F7,
the provenance, and the coverage ledger that says WHICH facts are cited and
which are inferred); the catalog of the plan is ten systems and the manifest
of each is a day of work (mitigation: the systems with the best value first:
the Mega Drive and the PC Engine, which are in the corpus of the daemon
today).

### 12.3 The deterministic interpreter (the idea 4)

**The idea, in one line.** A deterministic interpreter of the ISA (no JIT, no
execution of the target) that traces, dumps the state and validates a
hypothesis, with a budget of steps and a declared level of accuracy.

**What the research says (and it changes the design).**

- The interpretation of the binary is the SLOW route; the compilation of the
  semantics is the fast one (SymCC). The daemon cannot compile the semantics
  of an arbitrary binary, so the interpreter is the route available; but the
  design borrows the idea of the "compiled semantics": the operations of the
  manifest are INTERPRETED from a pre-compiled table (the closure of the
  lowering), not decoded again for every step.
- The accuracy has LEVELS, and they have to be declared (Mil Capivaras:
  Low, Medium, High, Cycle-accurate, Subcycle). For the RE of this daemon,
  **High** (the whole instruction with its exact number of cycles) is the
  target: it is what the analyses need (the data flow, the flags, the memory)
  and it is a fraction of the cost of the cycle accuracy.
- The validation of an emulator is a DIFFERENTIAL against a reference, and the
  trace is compared up to the EXACT instruction where the two diverge (Mil
  Capivaras against the Verilog of the hardware). The daemon has that
  reference for one family already: the interpreter of `cirx_rtl` is the
  AArch64 subset, and the vectors of the reference (the five of the merge) are
  the first differential.

**The data model.**

@```json
{
  "isa": "m68000",
  "accuracy": "high",
  "budget": { "max_steps": 1000000, "max_wall_ms": 30000, "max_memory_mb": 512 },
  "memory": { "map": "megadrive", "regions": [ { "name": "rom", "file": "game.bin", "at": 0 } ] },
  "trace": { "events": [ "step", "read", "write", "branch", "call", "return", "fault" ],
             "hash": "sha256", "max_events": 200000 }
}
@```

**The features.**

- **F1. The deterministic step.** No JIT, no randomness, no time: the same
  input gives the same trace, always (the hash of the trace is the proof).
- **F2. The budget.** The steps, the wall clock and the memory: an
  interpretation that does not terminate is STOPPED, and the stop is part of
  the trace (never a hang).
- **F3. The trace as an artifact.** The trace is hash stable and written with
  the manifest of the artifacts: a hypothesis that was tested is a forensic
  artifact, not a message in a log.
- **F4. The state dump.** The registers, the flags and the memory at the
  exact instruction where the trace diverges from the reference: the
  "compare two implementations up to the exact point where they did different
  things" of the research.
- **F5. The fire test.** The pattern of the plan: a hypothesis about a
  function (a decryption, a check, a magic) is EXECUTED against the
  interpreter with the real inputs of the binary; if the hypothesis survives,
  it is very likely true. The hypothesis is a small program of the engine
  (the same IR), not a script.
- **F6. The sandbox contract.** The interpreter never executes the target
  code: it interprets the IR. The safety contract of the section 7 of the
  specification (the sandbox of the Track B) is inherited: the budget and the
  determinism ARE the contract.
- **F7. The differential against the reference.** The interpreter of the
  daemon against `cirx_rtl` (the AArch64 subset) and against the
  emulator of the hardware when there is one.
- **F8. The levels of accuracy.** The trace declares the level it was
  produced at, so a consumer knows what it can conclude.

**Where it lives.** `rust-core/src/re_emul.rs`.

**What it reuses.** `cirx_rtl` (the Micro-RTL interpreter that already
exists, with its five vectors), `re_lift` (the lifter that feeds it),
`re_ir` (the IR that is interpreted), the memory model of the section
3.3.2 (the predicate of overlap that this lane checks exhaustively, 1 638 400
cases), `re_system` (the memory map of the system), `re_checks::Rng64`
(the generator of the traces, now living with the engine that shipped it) and
`re_artifacts` (the traces as artifacts, with their manifest).

**The phases and the cost.**

| Phase | What | Cost |
|---|---|---|
| M1 | The core: the state, the step, the budget, the trace | 700 lines |
| M2 | The bridge with `re_ir` (the IR is what is interpreted) and with `re_lift` | 400 lines |
| M3 | The fire test: the hypothesis language, the inputs of the binary, the verdict | 500 lines |
| M4 | The state dump and the differential against `cirx_rtl` (the AArch64 subset first) | 400 lines |
| M5 | The levels of accuracy and the report of them | 250 lines |
| M6 | The rest of the ISAs of the manifest catalog | 150 lines per ISA |

Total: about **2 250 lines of Rust** for the engine of the fire test over the
IR of any architecture.

**The test matrix.** The five vectors of the reference (the differential
against `cirx_rtl`); the determinism (the same input, the same hash of
the trace, twice); the budget (an infinite loop is stopped, and the stop is
in the trace); the fire test itself (a hypothesis that is true, a hypothesis
that is false and a hypothesis that hangs: three fixtures with their
verdicts); and the golden traces of the corpus.

**The risks.** The interpreter of an IR is slower than the execution of the
binary (mitigation: the budget, and the fact that the fire test is for
HYPOTHESES, not for throughput); the semantics of the exotic instructions are
not in the manifest (mitigation: the walls of the manifest and the
"out_of_envelope" verdict, the same vocabulary that the specification of this
lane already uses).

### 12.4 The corpus, the golden fixtures and the provenance (the ideas 7 and 8)

**The idea, in one line.** Every lifter, every decoder and every manifest has
fixtures with the expected output, the coverage ledger becomes a MEASURED
artifact of the CI, and every analysis emits a manifest of its provenance.

**What the research says.** The corpus of a modern RE engine is GENERATED, not
collected: REBench (ACM 2025) builds binaries across MULTIPLE ARCHITECTURES
AND OPTIMIZATION LEVELS and derives the ground truth from the build (the
byte-level stack information), and ASSEMBLAGE (NeurIPS 2024) does the same
with a matrix of compilers and flags. The metrics of the coverage are not
invented either: the IR Lifting Benchmark compares the lifters with a set of
agreed metrics (the performance, the control flow, the lifted semantics), and
the daemon can adopt them.

**The data model.**

@```json
{
  "id": "z80/ld-a/0001",
  "system": "msx2",
  "generation": "8-bit",
  "kind": "lift",
  "input": { "path": "corpus/z80/ld-a.bin", "sha256": "..." },
  "expected": { "path": "corpus/z80/ld-a.ir.json", "sha256": "..." },
  "tool": "re-lift",
  "version": "1.0",
  "commit": "...",
  "metrics": { "lifted": true, "semantics_validated": true, "blocks": 1, "nodes": 4 },
  "verdict": "pass"
}
@```

**The features.**

- **F1. The build matrix as a manifest.** The corpus is declared (the
  compilers, the flags, the architectures, the systems), so the corpus can be
  REBUILT and not only downloaded: the same idea as ASSEMBLAGE, with the
  builds done by the CI of the repository.
- **F2. The golden fixture per capability.** One fixture per operation of an
  ISA, per system, per analysis: the unit of the corpus is the CAPABILITY
  (`"z80/ld-a"`), not the binary.
- **F3. The coverage ledger as a measurement.** The ledger of the
  specification (the rows V-NN and L-NN) becomes the measured coverage: the
  operations covered, the semantics validated, the systems with a manifest,
  the analyses exercised. The linter of `re_spec` checks that the ledger
  and the corpus agree.
- **F4. The provenance of every analysis.** Every finding carries the
  manifest of its provenance (the inputs with their digests, the tool, the
  version, the commit, the profile of the system and the confidence). The
  infrastructure is ALREADY there: `re_record` (the verification record)
  and `re_artifacts` (the manifest of the artifacts).
- **F5. The verdict of a fixture.** `"pass"`, `"fail"`, `"not_applicable"` with the reason: a fixture that
  cannot run says why, instead of disappearing.
- **F6. The bank of the corpus.** The comparison with the tolerance policy
  that this lane already has (`re_bank`): the counts are equal, the
  statistics have their tolerance, and a metric that the engine does not
  produce is a MISMATCH.
- **F7. The differential fixture.** The pair of builds of the same binary
  (the idea 12.5) is a fixture too: the expected hunks and the expected
  carried symbols.
- **F8. The verdict of the corpus as an artifact.** The coverage of the CI is
  published as an artifact (the rule of the owner): the corpus is not a
  claim, it is a number with a digest.

**Where it lives.** `rust-core/src/re_corpus.rs` and `artifacts/re-corpus/`.

**The phases and the cost.**

| Phase | What | Cost |
|---|---|---|
| M1 | The format of the fixture, the loader, the bank of the corpus | 400 lines |
| M2 | The build matrix: the manifest of the corpus and the generator of the binaries (the compilers that the repository already uses) | 350 lines |
| M3 | The first corpus: the operations of the first ISA of 12.1, one fixture each | 60 fixtures (generated) |
| M4 | The coverage ledger as a measurement and the artifact of the CI | 250 lines |
| M5 | The corpus of the systems (the manifests of 12.2) | 40 fixtures per system |
| M6 | The provenance of the analyses (the wiring of `re_record` into the RE workflows) | 300 lines |

Total: about **1 300 lines of Rust**. The corpus itself is the expensive part
and it is a BUILD, not a purchase.

**The test matrix.** The bank of the corpus (the fixtures against the expected
outputs); the determinism of the build (the same manifest gives the same
binaries, with the digests); the coverage (a fixture that is not exercised is
a hole in the ledger, and the ledger says so); and the provenance (every
finding has a manifest and every manifest has a digest).

**The risks.** The corpus grows without a limit (mitigation: the coverage
ledger measures it and the CI publishes the number); the corpus of the
binaries is large (mitigation: the fixtures are the CAPABILITIES, and the
binaries are the input of the capabilities, not the unit).

### 12.5 The differential analysis (the idea 12)

**The idea, in one line.** Two builds of the same binary, compared: the
cheapest way to find the interesting code.

**What the research says (and it changes the design).** The state of the art is
a SCORE with several signals, not a hash: Diaphora mixes heuristics, graph
isomorphism and fuzzy matching and stores the result in an SQLite database
that is queried later; ghidriff adds the fuzzy matching and the similarity
scoring for STRIPPED binaries (the case of Ghidra's Version Tracking, which
needs the symbols); BinDiff is closed source. The result of a diff is
therefore a DATABASE with the matches and the scores, not a text.

**The data model.**

@```json
{
  "pair": { "a": { "path": "build-1.bin", "sha256": "..." }, "b": { "path": "build-2.bin", "sha256": "..." } },
  "matches": [
    { "a": 4096, "b": 4128, "score": 0.98,
      "signals": { "bytes": 0.97, "graph": 1.0, "strings": 1.0, "constants": 0.9 },
      "kind": "identical" },
    { "a": 8192, "b": 8256, "score": 0.71,
      "signals": { "bytes": 0.6, "graph": 0.9, "strings": 0.5, "constants": 0.4 },
      "kind": "similar", "hunks": [ { "at": 8200, "length": 16, "why": "a different constant" } ] }
  ],
  "added": [ { "b": 12000, "score": 0.0, "kind": "new" } ],
  "removed": [ { "a": 30000, "score": 0.0, "kind": "gone" } ],
  "carried": { "functions": 812, "bytes": 0.986 },
  "signatures": [ { "kind": "compiler_runtime", "where": 0x2000, "why": "the prologue of the runtime of the compiler" } ]
}
@```

**The features.**

- **F1. The signals.** The score is the sum of several signals (the bytes, the
  graph of the control flow, the strings, the constants), each one reported:
  a diff that says WHY it matched is a diff that a human can audit.
- **F2. The graph isomorphism.** The CFG of the IR (of the idea 12.1) is
  compared as a graph, not as a sequence of bytes: a function that moved keeps
  its match.
- **F3. The fuzzy matching for the stripped binaries.** The case that the
  research names: without symbols, the bytes are a weak signal and the graph
  is the strong one.
- **F4. The hunks with a reason.** The difference is located and EXPLAINED (a
  different constant, a different branch, a different string): the finding is
  a claim with a reason, not a range of bytes.
- **F5. The carried symbols.** What did NOT change is the most valuable part
  of a diff (the research tools all report it): the functions that the patch
  did not touch are the context of the finding.
- **F6. The signatures.** The patterns that the difference matches (the
  runtime of the compiler, an obfuscator, a patch of a cheat): the
  cross-target correlation of the idea 11 of the plan, with the signature
  library of the daemon.
- **F7. The database.** The result is stored where it can be queried (the
  SQLite that the daemon already uses), and the report is a VIEW of the
  database.
- **F8. The artifacts.** Two runs of the same diff are diffable (the rule of
  the owner already gives that), and the diff of two diffs is what says
  whether the TOOL changed or the BINARY changed.

**Where it lives.** `rust-core/src/re_diff.rs`.

**What it reuses.** `bindiff` (the matcher that already exists, 102 lines
and a multi-ISA cross-platform matcher), `re_ir` (the CFG of both sides),
`re_disasm`, `re_lift` (the IR of the old architectures), the
signature library of the idea 11 (which is a manifest of its own), the SQLite
of the daemon (`rusqlite`, already a dependency) and `re_record` (the
verification record of the difference).

**The phases and the cost.**

| Phase | What | Cost |
|---|---|---|
| M1 | The pairing, the signals, the score, the report | 600 lines |
| M2 | The graph isomorphism over the CFG of the IR | 400 lines |
| M3. The hunks with a reason and the carried symbols | 350 lines |
| M4 | The database and the views | 250 lines |
| M5 | The signatures (the library of the idea 11) | 300 lines + the library |
| M6 | The diff of two diffs (the tool against the binary) | 200 lines |

Total: about **2 100 lines of Rust**.

**The test matrix.** A pair of real builds of the same binary (the fixture):
the expected matches, the expected hunks and the expected carried symbols;
the invariance (the same pair in the other order gives the same result); the
robustness (a pair of binaries of DIFFERENT programs gives no match with a
high score); and the differential of the tool (the same pair, two versions of
the engine, the diff of the diffs says that the tool changed and not the
binary).

**The risks.** The cost of the graph comparison (mitigation: the budget and
the cheap signals first, the graph only for the candidates); the false
positives of the fuzzy matching (mitigation: the score is published with its
signals, and a match below the threshold is NOT a match).

### 12.6 The order, and why the lifter is the first one

| # | The idea | Depends on | The first deliverable | Cost |
|---|---|---|---|---|
| 1 | **The data-driven lifter** (12.1) | nothing | the manifest of the 6502, the decoder, the lowering, the differential | 2 900 lines |
| 2 | **The corpus and the provenance** (12.4) | 1 (the fixtures are per capability) | the manifest of the corpus and the bank | 1 300 lines |
| 3 | **The system layer as data** (12.2) | 1 (the memory map of the lifter) | the Mega Drive and the PC Engine | 1 850 lines |
| 4 | **The deterministic interpreter** (12.3) | 1, 3 | the fire test over the IR | 2 250 lines |
| 5 | **The differential analysis** (12.5) | 1, 2 | the pair of builds with the score | 2 100 lines |

**The lifter is first because it is the multiplier and because it is the only
one whose cost is frontier-permanent.**

1. **It is the multiplier.** Twenty modules of RE of the daemon consume the
   IR. With the bridge of the lifter, every one of them works on every
   generation; without it, each architecture is a separate project.
2. **Its cost stops growing.** The eighth architecture is a manifest of 200
   lines, not 2 000 lines of Rust. The other four ideas pay their cost per
   architecture anyway.
3. **The two halves are already there.** `re_ir` (552 lines) and
   `re_disasm` (298 lines) exist; the bridge is the missing piece and it
   is data.
4. **It unblocks the other four.** The corpus (2) needs fixtures of something
   that exists; the system layer (3) needs the memory map that the lifter
   consumes; the interpreter (4) needs the lifter to feed it; the diff (5)
   needs the CFG of the IR to compare graphs and not only bytes.
5. **Its first step is cheap and it proves the shape.** The 6502 (8-bit, no
   flags to speak of, 56 opcodes) end to end in a manifest of 250 lines. If
   the shape of the manifest survives an 8-bit CPU, it survives an ARM64, and
   if it does not, the shape is changed in the second phase, not in the
   seventh.

**What I would NOT do first, and why.** The interpreter is the most
impressive and the most expensive, and it needs the lifter. The differential
has the least marginal value (the matcher is already there). The system layer
is data work that waits for the memory model of the IR. The corpus is cheap
but it needs fixtures of something that does not exist yet.

## 13. What this lane deliberately did NOT do (and why)

1. **The rules of the repository were NOT touched:** `rust-core/src/sshd.rs`, the
   modules `sshd_*`, the files that use `zip::`, `crates/intel`,
   `crates/oneliner`, `crates/rescate`, `deploy/`, `daad/` and every
   workflow.  The five existing files that this lane touches are the ones that
   the owner ordered to improve on 2026-12-08 (the merge of the CIRX
   reference and the wiring of the subcommands), and the touch is ADDITIVE.
2. **Nothing was deleted.** `lto-decomp/`, `re_pipeline/` and `go-retool/` are
   exactly as they were.
3. **No CI job was added** (the workflows are forbidden).  The gate is the
   subcommand with its exit code; the job would be six lines:
   `cargo run --bin megadaemon-core -- re-spec-check lto-decomp/spec/....md` in the
   job of the quality.
4. **The artifacts were NOT copied to the device FROM HERE**: this sandbox has
   no device (there is no `adb` and `/data/adb/megadaemon` does not exist).  What
   changed is that the copy is now ONE COMMAND of the daemon, and the daemon
   can produce the copy on the device by itself (the section 10).
5. **The duplications of the section 3 were NOT consolidated** beyond the
   generator (which the merge resolved): the six copies of `sha256_hex` of
   the existing modules and the two copies of the polarity and of the
   quantile stay, because consolidating them means modifying six existing
   modules, which the boundary forbids.  The list of the places is the
   deliverable of that work.
6. **`re_pipeline/` was NOT ported**, as the brief says: it is read for
   ideas (the two Ghidra extractors, the angr analyzer, the symbolic telemetry
   of Frida) and it stays a preserved prototype.
7. **The ideas of the section 12 were NOT implemented** (they are a research
   and a design, with the phases and the cost).  The first one (the
   data-driven lifter) needs its own lane: it touches the IR, the decoder and
   the corpus.
8. **No new crate, no new dependency, no new shell file and no new Python
   file** were added.

## 14. How to reproduce

@```bash
# the bank and the vectors (the modules by path, outside the repository)
cd /workspace/scratch/bench-lto && cargo build --release --offline
./target/release/bench-lto /workspace/scratch/wt-ltodecomp/lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md

# the bank of the repository (the recipe that links in a small machine)
cd rust-core
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
CARGO_TARGET_DIR=/workspace/scratch/tc-lto-test RUSTFLAGS="-C linker-features=-lld" \
nice -n 19 cargo test --test re_spec_banco --offline -- --nocapture

# the subcommands, once the daemon is built
megadaemon-core re-spec-check lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md
megadaemon-core re-spec-check lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md --only lint --strict
megadaemon-core re-spec-bank  lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md
megadaemon-core cirx-conformance
megadaemon-core re-spec-artifacts lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md --out artifacts

# the gates
/workspace/scratch/tc-banco/release/md-gates sintaxis
/workspace/scratch/tc-banco/release/md-gates lang
/workspace/scratch/tc-banco/release/md-gates higiene
/workspace/scratch/tc-banco/release/md-gates nativo
@```

