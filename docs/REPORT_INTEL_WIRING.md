# The shared intelligence, wired to its consumers


> **What this is:** the report of the wiring of the shared intelligence crate: what is wired now, how it was measured and what was left out on purpose.
> **Who should read it:** an engineer who changes the crates that consume crates/intel, or who has to know whether the shared crate is really shared.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT - **Language:** English

`crates/intel` (the package `megadaemon-intel`) was dead code in the dependency
graph: no crate depended on it. Its own manifest promised that "the HTTP
transport is injected by the caller (ureq in the one-liner and in the daemon, a
subprocess in the gates)" and that wiring did not exist. This report says what
is wired now, how it was measured and what was left out on purpose.

Base commit: `c98ff64a` (`fix(ci): the cross builds install their Rust target
again (E0463)`). Worktree: `/workspace/scratch/wt-intel` (not pushed, main
untouched).

## The problem, measured

```
$ grep -rn intel --include=Cargo.toml .
./crates/intel/Cargo.toml:name = "megadaemon-intel"
./crates/intel/tests/banco.rs:use megadaemon_intel::{cadena, extraer, ...
```

Only the crate itself and its own bank referenced it.

## What is wired now

### 1. `crates/intel` — the shared crate (the only crate whose API changed)

* The English names of the public types: `Request`, `Transport`, `Keys`,
  `Answer`, `ask` and `redact` (the historic Spanish names stay, so nothing
  breaks).
* The transport method is `send` (it was `enviar`).
* The chain learned the two shapes of a keyless endpoint: `keyless` (Ollama,
  the body of `/api/generate`) and `keyless_openai` (llama.cpp, LM Studio,
  the body of a chat), and the model of the local ones is now the one the
  caller asks for (`model_keyless`) instead of the hardcoded `"local"`.
* The bank grew from 13 to 17 tests (the four new ones cover the keyless
  shapes).

### 2. `crates/oneliner` — the emergency tool of the phone

* New library target `megadaemon_oneliner` (`crates/oneliner/src/lib.rs`):
  the seam that the bank can test — the ureq transport (`UreqTransport`, with
  a 30 s timeout per request so the emergency path cannot hang the phone), the
  keys of the chain (`keys`) and the ask (`seek`).
* The "seek intelligence" step of the NO-ARGUMENT path (`consultar`, called by
  `emergencia`) and of the `prompt` command now go through the shared chain.
* The local copies of the intelligence are gone: `preguntar_google`,
  `preguntar_openai`, `preguntar_saas`, `preguntar_llm` and the local
  `redactar` (the shared redaction is used now, also for the copy that travels
  to Drive and to the issue of the repository).
* The bank grew from 21 to 25 tests.

### 3. `rust-core` — the daemon

* New module `rust-core/src/intel_diagnostico.rs`: the same seam with the
  transport of the daemon (ureq), the keys harvested from the environment and
  from the state dir (`<state>/<provider>.key`), the shared prompt
  (`prompt_de_informe`) and the reading of the diagnosis.
* The diagnosis path can use it: `megadaemon-core diagnostico --intel`
  (`--preguntar` and `intel` are aliases; `--json` prints the answer as
  JSON).

### 4. `crates/quality` — the job of the CI

* New blocking step `intel`: the bank of the shared crate runs in the quality
  job (before it, the crate was compiled as a dependency but its tests never
  ran in the CI). The step list lives in TWO copies (`pasos()` and the
  expected vector of the test `las_ordenes_son_las_del_job`): both were
  updated, and that test is green.

## The verification (exact output)

### The banks

```
$ cargo test --manifest-path crates/intel/Cargo.toml --offline
test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo test --manifest-path crates/oneliner/Cargo.toml --offline
test result: ok. 25 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 110.82s
```

### The quality job (the step list that lives in TWO copies)

```
$ cargo test --manifest-path crates/quality/Cargo.toml --lib --tests --offline
test steps::tests::las_ordenes_son_las_del_job ... ok
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.51s
```

### The directed gate of the commit

```
$ bash tools/verificar-commit.sh --staged
── rustfmt sobre 9 fichero(s) ──
AVISO: crates/intel/src/lib.rs no esta formateado (no bloquea)
AVISO: crates/intel/tests/banco.rs no esta formateado (no bloquea)
AVISO: crates/oneliner/src/main.rs no esta formateado (no bloquea)
AVISO: crates/oneliner/tests/banco.rs no esta formateado (no bloquea)
AVISO: crates/quality/src/steps.rs no esta formateado (no bloquea)
AVISO: rust-core/src/lib.rs no esta formateado (no bloquea)
AVISO: rust-core/src/main.rs no esta formateado (no bloquea)
── geometría de módulos ──
files analyzed: 452 · unresolvable declarations: 0
gate dirigido OK (13 fichero(s))
```

Those AVISOs are the pre-existing deviations of the tree (the gate does not
block on the format): the count of rustfmt deviations does not grow with this
patch — intel 3 → 3, the bank of intel 4 → 4, the bank of the oneliner 33 → 33,
the steps of the quality 5 → 5, the main of the oneliner 62 → 54 (it shrinks:
the local copies of the intelligence that were not formatted are gone).

### The NEW tests (the proof that the consumer really calls intel)

They inject a fake transport and assert the prompt and the redaction path, not
just that it compiles:

* `the_consumer_asks_the_shared_chain_and_the_prompt_travels_redacted`: the
  report reaches the provider, the secret of the report does NOT (the body has
  `[redacted]`), and the key of the provider travels ONLY in the header.
* `the_consumer_gives_the_ollama_endpoint_to_the_shared_chain`: the local
  endpoint reaches the chain with its model.
* `the_consumer_gives_the_openai_endpoint_to_the_shared_chain`: the
  OpenAI-shaped local endpoint reaches the chain with the body of a chat.
* `the_emergency_path_asks_the_shared_chain_and_says_when_there_is_none`: the
  NO-ARGUMENT path (the emergency) really asks the shared chain: the message
  that is printed is the one of the chain ("no provider answered: no
  provider...").

In the daemon: `the_diagnosis_reaches_the_chain_redacted` and `without_keys_there_is_no_chain_to_ask`
(the module `intel_diagnostico`).

### The daemon compiles

```
$ cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false \
    CARGO_TARGET_DIR=/workspace/scratch/target-rustcore-intel nice -n 19 \
    cargo check --lib -j 1 --offline
    Finished `dev` profile [unoptimized] target(s) in 8m 53s
CHECK_RC=0
```

0 errors, and 0 warnings that mention the new module (the 74 warnings of the
crate are pre-existing). The test targets compile too:

```
$ cargo check --lib --tests -j 1 --offline
    Finished `dev` profile [unoptimized] target(s) in 8m 13s
rc=0
```

### The fixed battery (on this tree)

```
$ /workspace/scratch/tc-banco/debug/md-megalint .github/workflows/
megalint: 0 finding(s), 0 error(s) in 7 file(s)
rc=0

$ /workspace/scratch/linters/zizmor --persona=auditor .github/workflows/
No findings to report. Good job!

$ /workspace/scratch/linters/jactionlint .github/workflows/*.yml
rc=0

$ /workspace/scratch/actionlint .github/workflows/*.yml
rc=0

$ /workspace/scratch/tc-banco/release/md-gates yaml .github/workflows/*.yml
total: 0 error(es)
rc=0

$ /workspace/scratch/tc-banco/release/md-gates sintaxis
::notice::ficheros rust analizados: 733 · con error de sintaxis: 0
sintaxis OK en los 733 ficheros
rc=0

$ /workspace/scratch/tc-banco/release/md-gates lang
::notice::6861 hallazgo(s) (0 grave(s), 6861 aviso(s)) · 1217 fichero(s) · 77403 comentario(s) revisados · idioma del proyecto: en
IDIOMA DEL PROYECTO: 6861 comentario(s) en español todavia (aviso, no bloquea)
rc=0

$ /workspace/scratch/tc-banco/release/md-gates nativo
nativización: 46% · shell por nativizar: 15503 de 28767 líneas (71 ficheros)
  irreducible (portón + banco + infra): 13264 líneas (71 ficheros)
nativización OK (0 aviso(s))
rc=0

$ /workspace/scratch/tc-banco/release/md-gates higiene
OK: ninguna declaracion duplicada
OK: todos los modulos estan declarados
HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)
rc=0
```

The language count is EXACTLY the ceiling (6861 of 6861): the new code is in
American English, so the ratchet did not move. The ceiling of
`tools/idioma-techo.txt` is not touched (the integrator sets it over the final
tree).

## What I deliberately did NOT do

* **`crates/gates` does NOT depend on `megadaemon-intel`.** The gates have to
  build in seconds with zero dependencies and today they need no model: the
  "subprocess injection" of the manifest is NOT implemented, because nothing in
  the gates asks a model. That is the honest answer, not an omission.
* **No new dependency.** `ureq` 3.5.2 was already in the oneliner and already
  in `rust-core/Cargo.lock`; `megadaemon-intel` has NO dependencies of its
  own (it is a path dependency). The lock of `rust-core` grew by five lines
  (the new path dependency), nothing else.
* **The provider URLs of the chain are still hardcoded** (google, openrouter,
  openai). That is why the end-to-end test of the emergency path cannot
  intercept a provider with a fake server: the proof is done with the injected
  fake transport instead. A seam for the base URL would be a change of the
  shared API that nobody asked for.
* **`crates/intel` was NOT translated to English.** Its identifiers and its
  comments are pre-existing debt that the language ratchet already counts; the
  new code of this task is English and the new public names of the crate are
  English too.
* **The keys of `minimax` and `anthropic` are still harvested and still
  unused**: the shared chain does not know those providers (they need another
  protocol), exactly as before.
* **The shell one-liner (`deploy/megadaemon-oneliner.sh`) and the workflows
  were not touched**: no shell and no Python was added, and the battery of the
  workflows is the same as the base (it is green).
* **The URL of the OpenAI-shaped keyless endpoint keeps the old behavior**
  (`{base}/chat/completions`, not `{base}/v1/chat/completions`): changing it
  would be a behavior change of the phone that this task does not ask for.
