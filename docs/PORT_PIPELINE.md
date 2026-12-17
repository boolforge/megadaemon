# The pipeline of the port of the original

**What this is:** the machine that turns a BUILD of the app into the port of
that build, with no human in the loop, and that tells the truth about what is
left.

The original is a binary: 181 MB of Go that nobody has the source of.  The
port replaces it with Rust, and the only honest way to do that is to read the
binary and to write down, mechanically, everything that it says.

## THE STAGES (all of them run in the CI, on every push)

| stage | what it does | what it produces |
|---|---|---|
| 1. the input | the APK of the phone, taken from Google Drive **by name** (the backups rotate every day) and the engine that it carries | the binary |
| 2. the contract | the descriptors of the protobuf that the binary carries, read with a decoder of the wire format written here | 494 files, 12,967 messages, 83 services, 1,750 methods |
| 3. the surface | the services and their RPC methods, with the EXACT type of the request and of the response | the traits of the port (391 methods) |
| 4. the evidence | rizin disassembles every handler and the tool reads the Go functions that it calls, the literals that it builds and the stub that the original carries | the answer of 122 RPCs, verbatim |
| 5. the core | the call graph (read with arithmetic: a `bl` of AArch64 carries the callee) and the evidence of every function of the own code that the RPCs need | the work list: 5,465 functions, 3.65 MB of Go |
| 6. the data flow | the layout of the Go struct of every message (from the descriptors) and the offsets that every handler reads and writes | the fields that each handler touches |
| 7. the queue | one small task per RPC that is left, with the whole spec that the work needs | 333 tasks, each with the file and the line of the original, its calls, its literals and its types |
| 8. the port | the bodies that the evidence recovers, plus the ones that the tasks wrote | the Rust of the port |
| 9. the tests | one test per recovered answer, generated from the machine code of the original | the suite of the port |
| 10. the drift | the CI regenerates EVERYTHING from the binary and prints the difference with what is committed | the truth about the state of the port |

**A new build of the app changes the input of stage 1 and nothing else.**  Every
stage is a pure function of the binary, so a new version of the app produces a
new queue, a new contract and a new set of tests, and the drift that the CI
prints says exactly what the new build changed.  That is what makes the port
replicable instead of a one-time effort.

## THE OFFLOAD (the LLM does the small work, the machine does the rest)

Stage 7 writes the queue: one task per RPC, with the spec that the work
needs (the symbol of the original, its file and its line, the functions that it
calls, the literals that it builds, the types of its request and its response).
A task is small enough to be written by a model in one go and verified by the
CI, and the supervision is the queue itself: the tool measures what is left
and orders it.

The rules that the pipeline holds:

* a body never invents a message that the binary does not have, and never
  loses one that it does;
* a body that cannot be reproduced says so, and names the function of the
  original that it could not port (the pending error of the generated trait);
* the tests come from the binary, not from the body: a body that lies fails
  the test that the machine generated for it.

## THE DIFFERENTIAL TEST (the original and the port, side by side)

The oracle is the ORIGINAL, running on the phone: the daemon already speaks
its protocol (`antigravity_bridge.rs`).  The corpus is a file of RPCs with
their inputs; the checker sends each one to the original and to the port and
compares the answers (the message, the error and the state that the answer
carries).

The dynamic part is already in the repository: `frida_hooks.rs`,
`hooks_payload.rs` and the crate `crates/hooks-payload` observe a
process with frida-gum and write one NDJSON line per event.  The same
machinery observes the engine: the hooks that record the answer of every RPC
that the engine serves are the corpus that the port is checked against, and
they are recorded on the phone, where the original runs.

The symbolic part (angr) is not a substitute for the dynamic one: it is what
answers "which input makes the original take this branch" when the corpus does
not have it.  It runs against the same spec (the contract and the evidence),
not against a guess.

## THE SELF-IMPROVEMENT (the metrics are the queue)

The pipeline measures itself on every push:

* the RPCs with the exact answer of the original (**122** of 391 now);
* the functions of the own code that the port still needs (**5,465**);
* the handlers whose body is one function or less (the quick wins);
* the drift against the previous build of the app.

Those numbers decide the order of the queue, so the work always goes to the
place where the original is still missing and the evidence is already there.

## WHERE IT IS (measured on the engine of the phone, 2026-12-17)

| | measured |
|---|---|
| the RPC methods of the original | 391 |
| the RPCs with the exact answer of the original | **122** (58 that the engine does not serve + 64 refusals) |
| the RPCs pending | 269 |
| the first check of the handlers recovered | 17 |
| the functions of the own code that the port needs | 5,465 (3.65 MB of Go) |
| the core already written in Rust | the paths of the app, the metadata and the auth client, and the first two RPC bodies |
| the tests | 144 generated from the binary + the tests of the core |
