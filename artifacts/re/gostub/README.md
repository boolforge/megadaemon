# The Go reconstructions of the handlers of the original

**What this is:** the Go source of the handlers of the original, reconstructed
one by one (an agent, from the decompilation of the binary and the contract
that the generator extracted), so that the **transpiler** can do the
mechanical part of the port.

**Why a directory of Go:** the original is a BINARY: there is no Go source to
translate.  The chain is therefore:

1. the binary (the 181 MB of the engine) -> the decompilation (rizin, Ghidra);
2. the decompilation + the contract -> the Go reconstruction (an agent);
3. the Go reconstruction -> the Rust (**go2rust**, the transpiler, built by
   the CI with Go and pinned to a commit).

**The rule:** one file per RPC, named after the RPC, with the header comment
that says which function of the original it replaces (the file and the line
that the generator measured).  The CI transpiles every file of this directory
into `artifacts/re/gostub-out/` and the counter of the port compares the
result with the 391 RPCs of the original.

See `docs/ANTIGRAVITY_ORIGINAL_VS_RUST.md` for the numbers and the order of
the work (the worklist: `artifacts/re/contract/worklist.md`).
