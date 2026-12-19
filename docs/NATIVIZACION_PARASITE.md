# The parasite of the nativization: the free LLM tiers write the Rust bodies

MEASURED (2026-12-18): the shell that has to become native is written by the
FREE tiers of the external LLMs, not by an agent.  The lever is the same one
of the port of the original: the tokens of the agent are the scarce resource,
so the machine writes the code and the agent writes the rules.

The difference is the ADMISSION.  The port of the original admits a body when
it carries the exact answer of the original (the corpus of the oracle).  The
nativization admits a body when it BEHAVES like the original: the original
script and the Rust body are run with the same fake inputs and their stdout,
their stderr and their exit code are compared byte by byte.

## 1. The pieces

| piece | where | what it does |
|---|---|---|
| the reader of the scripts | `go-retool/crates/go-retool/src/nativespec.rs` | writes the SPEC of a script (the machine-readable contract) |
| the parasite | `go-retool/crates/go-retool/src/plan.rs` | sends the spec to the free tiers and writes the bodies |
| the differential gate | `crates/gates/src/diferencial.rs` | runs the original and the body and compares them byte by byte |
| the job of the CI | ` .github/workflows/port-parasite.yml` (the job `nativizacion`) | the loop: the bodies are written, the gate admits them |

ZERO new dependencies: the reader is in the crate of the parasite (which
already has serde_json) and the gate is in the crate of the gates (which has
none).

## 2. The spec of a script

`go2rust --nativo-spec --script <path>[,<path>...] --out <file>`

The schema is `megadaemon/native-script-spec/1`.  The spec has to be enough
to write a body that behaves exactly like the original WITHOUT seeing the
script, so it carries:

* `arguments`: the position of every argument, its name, its default (the
  `$${1:-x}` of the shell) and whether it is required.  The Rust index is in
  the prompt: the argument 1 of the script is `args[0]`.
* `exit_codes`: the code, WHEN it is used (the context of the block) and
  the texts that it writes.
* `stdout` and `stderr`: the EXACT texts, with the variables marked
  (`{i}` instead of `$i`).
* `commands`: the programs that the script starts, with their arguments,
  their line and the block they are in, and whether they write to stdout.
* `reads` and `writes`: the files, with the redirection or the argument
  that touches them.
* `env`: the variables of the environment that the script reads.
* `side_effects`: the programs, the services, the network, the processes and
  the filesystem that it touches.
* `control_flow`: the loops, the conditions and the cases.
* `variables`: what every variable carries.
* `scenarios`: the fake inputs that the differential gate runs (the
  arguments, the environment and the files of every scenario).

The reader is a READER, not a parser of the whole language: it walks the
lines, it splits the commands and it collects what the body has to
reproduce.  The scenarios of the scripts that RUN something are written by
hand (`nativizacion/spec/<name>.scenarios.json`), because the reader cannot
know what the stubs of the fake PATH have to answer.

## 3. The differential gate

`md-gates diferencial --spec <file> [--bodies-dir <dir>] [--admit-to <dir>]
[--report <file>] [--min-admitted N]`

For every script and for every scenario:

1. the sandbox is built: a temporary directory, a fake PATH (the stubs of
   the programs that the script starts), a fake HOME and a fake TMPDIR;
2. the ORIGINAL is run (bash, python3, ...) with the arguments of the
   scenario;
3. the BODY is compiled with `rustc` (the body is included VERBATIM: the
   harness only adds the `main` that calls it) and run with the same
   arguments;
4. the stdout, the stderr, the exit code, the files of the sandbox and the
   absolute files that the script writes are compared byte by byte.

A body is ADMITTED only when every scenario is identical.  The report says
the first difference (the byte, the two texts and the scenario).

THE GATE HAS TEETH: `--self-test` builds a fixture with a body that is
wrong and one that does not compile, and checks that the gate REJECTS both.
And `--min-admitted N` fails a run that admitted nothing: the green that
verified nothing is the failure that the `ui-chromium` job of 2026-12-03 was.

## 4. The loop

The parasite is a LOOP, not a generator:

1. the free tiers write the bodies from the spec (`--llm-plan`);
2. the gate admits the bodies that are exact and rejects the others;
3. the report of the gate is the FEEDBACK of the next attempt: the exact
   difference goes into the prompt (`--llm-plan --feedback <report>`);
4. the bodies that pass are copied into the tree (`--admit-to`).

MEASURED (2026-12-18, the wave of `tools/git-commit-retry.sh`): the first
attempt did not compile (the model wrote `is0_empty`), the second one
compiled but did not print the output of the `cat` of the error files, and
the third one was ADMITTED (with the model `gemini-3.5-flash` of the free
tier of AI Studio).  The difference that the gate reported is what taught
the model the `cat`: the spec had to be amended first (the commands that
write to stdout are part of the stdout of the script).

## 5. The proof

The script: `tools/git-commit-retry.sh` (15 lines, `pendiente` in
`tools/nativo-allowlist.txt`).

* the spec: `nativizacion/spec/scripts.json`;
* the scenarios: `nativizacion/spec/git-commit-retry.scenarios.json`;
* the bodies of the three attempts: `nativizacion/bodies/script_bodies/`;
* the verdict: `nativizacion/report/diferencial.json`;
* the admitted body, in the tree: `crates/herramientas/bodies/git-commit-retry.rs`;
* the binary: `crates/herramientas/src/bin/md-git-commit-retry.rs`.

The three scenarios: the commit works, there is nothing to commit and the
commit fails twelve times.  The fake `git` answers with the mode of the
scenario and the fake `sleep` makes the wait instant.

VERDICT: `1 admitted, 0 rejected, 0 pending`.

## 6. What is left to admit the rest of the wave

* THE SCENARIOS ARE HAND-WRITTEN.  Every script that runs something needs
  its stubs (the fake PATH) and its scenarios.  The reader proposes the
  scenarios of the scripts that only read and write, but a stub that answers
  the state of the world cannot be guessed.
* THE READER IS A READER.  It does not know the arithmetic of the shell, the
  functions, the traps, the here-documents or the `case` of the labels.  The
  scripts that it does not understand have to be admitted by hand (or the
  reader has to grow).
* THE WAVE IS 15 SCRIPTS AND NOT ONE.  The list of the `pendiente` files of
  `tools/nativo-allowlist.txt` is the queue: each one needs its spec, its
  scenarios, its body and its admission.  The shell is NOT deleted: the
  integration of the repository is central, so the native path lives beside
  the shell until the phone proves it.
* THE QUOTA IS THE BUDGET.  The free tier of AI Studio is 500 requests per
  day per model (`docs/FREE_LLM_TIERS.md`), so the wave is paced by the
  quota and not by the machine.

## 7. THE BUDGET IS THE WALL (MEASURED 2026-12-18)

MEASURED (the run `50285957947` of the CI): the job of the parasite ran 74
minutes and died at its 75-minute timeout.  **EVERY body it had written was
LOST**: the step that uploads the report comes AFTER the step that writes the
bodies, and a canceled job does not run the steps that follow it.

TWO CAUSES, MEASURED:

* THE WAIT OF A PROVIDER HAD NO DEADLINE.  A provider that answers "wait N
  seconds" parks the worker for N seconds (the gate of the rate limits).
  With a budget of 30 minutes, the run reached 74: the budget was checked
  BETWEEN the tasks, never during the wait.  The gate now carries the
  deadline of the run (`Gate::deadline`): the wait is capped by the budget
  that is left, the call of a model takes the smaller of its timeout and the
  time that is left, and the retries stop when the budget is gone.
* THE UPLOAD WAS SKIPPED WHEN THE JOB DIED.  Both uploads now run with
  `if: always()`: a report that is not uploaded is a report that is lost.

THE TEST (`go-retool`): `la_espera_del_proveedor_no_sobrevive_al_presupuesto`
blocks a provider for an hour with a deadline of 200 ms and proves that the
wait returns in seconds.  A gate that always passes is a broken gate.
