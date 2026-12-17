# The work list of the port (the call graph of the original)

**What this is:** the functions of the OWN CODE of the app that the 333 RPC
handlers of the original depend on, with the file and the line of the
original for every one of them.

**How it is read:** a `bl` of AArch64 carries the offset of the callee, so
the whole call graph of the 181 MB of Go is read with arithmetic over the
text section: no decompiler, no seconds per function (`go2rust --callgraph`
takes 3 seconds over the 161,682 functions of the engine).  The roots are the
handlers of the RPCs (the same resolution that the evidence uses), so the list
is the dependency of the RPCs and nothing else.

**What it says (MEASURED, 2026-12-17):**

| | measured |
|---|---|
| the functions of the engine | 161,682 |
| the functions of the own code of the app that the RPCs need | **5,465** |
| the bytes of Go that they are | 3,651,456 |
| the biggest package | `language_server` (364 functions, 249,680 bytes) |

The generated protobuf is NOT in the list: the contract of the original is
already generated from it (`artifacts/re/contract/contract_generated.rs`),
so it is not work.

**`port_worklist.tsv`** has one line per function: the package, the name, the
file, the line, the bytes and the distance from the handler (1 is a direct
call of a handler).

**This is the size of the port, measured instead of guessed.**  The CI
regenerates it from the binary of the phone and prints the drift.
