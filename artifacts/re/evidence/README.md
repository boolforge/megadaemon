# The evidence of the handlers of the original

**What this is:** what the machine code of every handler of the original
builds, read with rizin 0.9.1 by `go2rust --decompile`.  Nothing of it is
written by hand: the CI regenerates it from the binary of the phone and
prints the drift.

**`handlers.json`** has one row per RPC of the original (391) with:

| field | what it is |
|---|---|
| `service`, `method` | the RPC |
| `kind` | `served` (the engine of the original serves it) or `not-served` (the IDE does) |
| `symbol`, `file`, `line`, `size` | the function of Go that serves it, with the file and the line of the original |
| `calls` | the Go functions that its code calls (the `bl` of the machine code) |
| `literals` | the strings that its code builds (the pointer and the length of a string of Go travel together) |
| `stub`, `stub_literals` | the generated stub of the original and the literals that it builds |
| `path`, `exact` | the path of the RPC in the protocol and the answer of the original, verbatim |

**`handlers.md`** is the same thing for a human: the table by service and
the detail of every handler (where it lives, what it calls, what it says).

**How the server of a service is decided (measured, not guessed):** the
receiver that implements the MAJORITY of the methods of the service is its
server, and a client never wins.  The extension server is a client in the
engine (the IDE serves it), and that is why the engine of the original
serves 333 of the 391 RPC methods and not more.

See `docs/ANTIGRAVITY_ORIGINAL_VS_RUST.md` for the numbers.
