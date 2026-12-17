# The Go reconstructions of the handlers of the original

**What this is:** the Go source of the handlers of the original, reconstructed
from its own machine code (no agent in the loop), so that the **transpiler**
can do the mechanical part of the port.

**Why a directory of Go:** the original is a BINARY: there is no Go source to
translate.  The chain is therefore:

1. the binary (the 181 MB of the engine) -> the decompilation (rizin 0.9.1);
2. the decompilation -> the evidence (the Go functions that the handler calls
   and the literals that it builds) and the Go reconstruction;
3. the Go reconstruction -> the Rust (**go2rust**, the transpiler, built by
   the CI with Go and pinned to a commit).

**The rule:** one file per RPC, named after the RPC, with the header comment
that says which function of the original it replaces (the file and the line
that the generator measured).  The CI transpiles every file of this directory
into `artifacts/re/gostub-out/`.

**Two kinds of file, and both are exact:**

* `Server_<Method>.go`: the handler EXISTS in the engine of the original and
  its body is a refusal.  The original builds the error with
  `errutil.NewWithDepth(1, "<Method> is not implemented")` and the message it
  returns is that literal, verbatim (the stack of the error is not part of
  the message: the decompilation of `errutil.(*leafError).Error` reads the
  string header and returns it as it is).
* `<service><Method>.go`: the engine of the original does NOT serve the RPC
  (the IDE does: the extension server is a client in the engine).  The stub
  that the original carries answers it, and the answer is reproduced here
  with the path of the protocol that the binary carries, for example
  `/exa.extension_server_pb.ExtensionServerService/OpenSetting`.

**`generated.list`** is the list of the files that the tool wrote the last
time it ran: the CI uses it to compare the committed files with the ones
that the binary produces, so a file that nobody maintains can never drift
away from the original.

**The first pass (2026-12-17, earlier in the day) computed the path of the
protocol instead of reading it.**  The binary carries the real paths
(`/exa.extension_server_pb.…`, not `/google3.third_party.jetski.…`), so the
second pass corrected them: the ledger of `artifacts/MANIFEST.ndjson` keeps
the sha256 of both passes, and the git history keeps the bytes of the first
one.

See `docs/ANTIGRAVITY_ORIGINAL_VS_RUST.md` for the numbers and the order of
the work (the worklist: `artifacts/re/contract/worklist.md`).
