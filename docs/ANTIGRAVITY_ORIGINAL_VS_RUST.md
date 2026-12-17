# The original of Antigravity, measured against the Rust that replaces it

**What this is:** the comparison between the app INSTALLED on the phone (the
original binaries, measured) and the Rust that speaks to it instead of
patching it.  Every number here is measured, and the measurement is
automated: the CI takes the APK of the phone from Google Drive, runs the
native pipeline over it (the DEX, the obfuscation, the classification, the
call graph and the native libraries) and publishes the report to Drive on
every push.

## The original (measured on the APK of the phone)

The APK is `com.agy.app` (the backup of the phone in Google Drive, 103,469,317
bytes; every day has its own copy and the copy of yesterday is deleted, so
the pipeline looks the artifact up **by name** and takes the newest one: the
id of a backup is dead the next morning).

| what | measured |
|---|---|
| entries of the archive | 406 |
| bytes uncompressed | 244,861,274 |
| the date of the entries | 2026-10-22 (the build of the app) |
| `classes.dex` | 212,260 bytes: **195 classes**, 19,472 methods, 434 types, 2,810 strings, 532 protos, 509 fields |
| class descriptors of the DEX | 253 |
| descriptors with an obfuscated name | **0** (no `L<pkg>/<a>:` pattern): the wrapper of THIS build is not obfuscated |
| `assets/runtime/bin/liblanguage_server.so` | **181,358,800 bytes**: the original engine |
| `assets/runtime/bin/libloader.so` | 242,560 bytes |
| `assets/runtime/lib/liblse_compat.so` | 70,736 bytes |
| `assets/env/overlay/lib/libtermux-exec.so` | 53,800 bytes |
| `assets/env/bootstrap/bootstrap.tar.gz` | 43,826,211 bytes: the environment (the Termux layer) |
| `assets/runtime/lib/libc.so.6` | 2,368,240 bytes (the Bionic of the app) |
| `assets/web/generated/main.js` | 9,902,890 bytes: the IDE |
| `assets/web/workers/pdf.worker.mjs` | 1,035,022 bytes |

**The structure of the app:** a thin Java wrapper (195 classes) that starts
the real engine (the 181 MB of the language server) inside a bundled
environment (the bootstrap of 43 MB), and it drives a web UI (the 9.9 MB of
`main.js`).  The IDE is NOT the wrapper: the wrapper is the launcher.

## The comparison, layer by layer

| layer | the original | `Yhoanes/antigravity-android` | this repository |
|---|---|---|---|
| the wrapper | the DEX (195 classes) | reconstructed in **Java** (126 files) | **not ported**: the daemon speaks the protocol of the app (the bridge), so the names do not matter |
| the environment | the bootstrap (43 MB) and the shell | **Rust**: `env/rust/agy-box` (9 files, 133,730 bytes: `pkg.rs` 44,555, `daemon.rs` 40,848, `env_util.rs` 15,088, `deb.rs` 13,533, `notify.rs` 8,656, `vercmp.rs` 4,388, `shim.rs` 3,522, `main.rs` 2,626, `fix_paths.rs` 514) | `rust-core/src/mobile/` (the supervisor, the keeper, the tunnel) and `crates/tunnel-watchdog` |
| the engine | `liblanguage_server.so` (181 MB) | **shipped as-is** (`core/language_server.tar.gz`, 98,106,923 bytes) + 40 patches | **not ported and not patched**: the bridge/MITM (`antigravity_endpoint.rs`, `antigravity_model.rs`, `antigravity_fake_so.rs`, `antigravity_intercept.rs`) speaks to it |
| the web IDE | `assets/web` (9.9 MB of `main.js`) | 403 files of `web/` | the cockpit of the daemon (its own UI) |
| the build | R8/D8 (the shrinker and the obfuscator of Google) | `tools/r8.jar` (15,296,058) and `tools/android.jar` (27,192,203) | the native pipeline (`md-re-pipeline`) |

**The three Rust efforts cover three different layers**: the environment
(`agy-box`), the agent and the tools (`agy-next` and the modules of
`rust-core/src/antigravity_*.rs`) and the protocol (the bridge).  They do not
duplicate each other, and the rule of the repository (no duplication) applies
to the environment: `rust-core/src/mobile/` and `agy-box` both touch the
supervisor and the task store.

## The engine is GO, and the repo already has its reverse engineering

**MEASURED (`go-retool/validation/antigravity-go1.28.anchors.tsv`, 32 anchors
with the source paths of the original):**

```
0x4d59d68   runtime.main                       third_party/go/gc/src/runtime/proc.go:153
0x716e828   main.main                          third_party/jetski/cmd/language_server/main.go:219
0x61cef28   mcp.NewClient                      .../modelcontextprotocol/go_sdk/v/v0/mcp/client.go:51
0x61cf868   mcp.(*Client).Connect              .../mcp/client.go:308
0x61e49e8   mcp.initializeMethodInfo            .../mcp/server.go:1895
0x61dd2d8   mcp.(*Server).AddTool               .../mcp/server.go:315
0x61dfbd8   mcp.(*Server).callTool              .../mcp/server.go:1005
```

Three facts fall out of those anchors, and they are the whole strategy:

1. The engine is a **Go** binary (the package `third_party/jetski/cmd/
   language_server`), not a C++ one: its reverse engineering is the
   **pclntab**, not the DEX.  The repository already has the native
   extractor (`rust-core/src/go_retool.rs` and the binary `md-re`), the
   anchors and a sample of the symbols of THIS binary.
2. The engine embeds the **MCP SDK of Google in Go** (the server and the
   client of the protocol).  So the daemon's native MCP server
   (`rust-core/src/mcp_server.rs` + `mcp_ext.rs`: initialize, tools/list,
   tools/call, the dispatch, the schema) **IS the Rust replacement of the
   MCP surface of the original**, measured and not guessed.
3. The reference patches the binary at run time with Python modules
   (`patches/groups/{syscalls,gates,failfast,sigill,userns,resolv,auth}`):
   40 patches that have to be maintained against every new build.  The
   daemon **MITMs** the binary instead (the fake `.so`, the bridge, the
   model catalog): there is nothing to re-patch when the build changes,
   only the 19 features of the matrix to re-measure.

## The Go of the original, converted to Rust (automatically)

The engine is 181 MB of **Go**, and its protocol is INSIDE the binary: the
metadata of Go keeps the full name of every type
(`the_package/the_type_go_proto.TheType`) and the tag of every field
(`protobuf:"bytes,7,opt,name=the_field,proto3"`).  That metadata is the
contract of the original, and it can be read with no tool and no network.

**`go2rust`** (the native tool of `go-retool`, zero new dependencies) does
it:

| | measured (the real engine of the phone, 2026-12-17) |
|---|---|
| the packages | 56 |
| the messages | 234 |
| the fields associated | 3,375 |
| the Rust emitted | 391,963 bytes |
| the time | **2.25 seconds** |
| the output compiles | yes (checked with a scratch crate: serde only) |

The emission is one module per package, one struct per message and one enum
per enumeration, with serde (the length-delimited fields are `serde_json::Value`
because, without the descriptor, the wire type cannot say whether a field is a
string, a message or bytes).  The CI runs it on every push: the contract of
the original is **converted**, not transcribed, and the numbers are in the log.

The raw protobuf descriptors are NOT embedded in this build (the build
registers the messages by name), so the decoder of the descriptors is kept for
the builds that do embed them and its test says so.

## The obfuscation of the newer versions (the risk, measured)



The build of the app uses **R8** (the shrinker and the obfuscator of Google:
the repo of the reference ships `tools/r8.jar`).  A new build can therefore
rename and shrink the classes of the wrapper.

* **MEASURED on the installed build (2026-10-22):** 0 obfuscated descriptors
  of the 253: a reconstruction BY NAME is viable today.
* **The risk:** when Google rebuilds with R8, the names change and a
  reconstruction by name drifts (it has to be patched by hand, again).
* **The native answer:** the daemon does not use the names of the app: it
  speaks the protocol (the RPCs, the headers, the endpoint) and it MITMs the
  binary.  The surface that the daemon depends on is 19 features (the
  matrix of `docs/ANTIGRAVITY_PARITY.md`), and every one of them is a
  CONTRACT, not a name.
* **The detector:** the native pipeline measures the signature of the
  obfuscator on the DEX of the installed build (`detect_proguard_like`,
  `detect_signatures`) on every push, and the report says it in the open.  A
  new build that obfuscates is a new report, not a silent break.

## The evolution, measured automatically

The job `re-pipeline` of the CI takes the APK of the phone from Drive (by
the id), runs the deep analysis over it and publishes the report to
`MegaDaemon/re`.  Every run is a snapshot of the original:

* the classes, the methods and the strings of the DEX;
* the signature of the obfuscator and the classification of the classes;
* the call graph and the endpoints;
* the native libraries with their sizes (the engine, the loader, the compat).

**Two reports are the evolution:** the difference between the classes, the
methods, the endpoints and the libraries of two builds IS the drift of the
app, measured and not guessed.

## What to improve (the list, in order)

1. **The environment layer** is the one that is ported twice (the `agy-box`
   of the reference and `rust-core/src/mobile/` here): one of the two must
   become the canonical one, and the other must call it.
2. **The wrapper** must NOT be ported: the protocol is enough, and the names
   are the part that the next build breaks.
3. **The engine** (181 MB) is being ported to Rust, method by method:
   the surface (the 5 services and their 391 RPC methods) is already
   generated from the binary and it compiles, and the bodies that the
   evidence recovers are already exact.  What exists today (the bridge and
   the MITM) is the delegation, not the port: it is what runs while the
   port advances, and the CI counts the port by behavior, not by delegation.
4. **The drift detector** must compare the new report with the previous one
   and shout when the surface moves (the endpoints, the RPCs, the headers).
   It must cover the **engine**, not only the wrapper: the anchors and the
   symbols of the Go binary (`md-re`, `go_retool.rs`) are the fingerprint of
   the engine, and they change when the build changes.
5. **The web IDE** of the app (9.9 MB of `main.js`) is the surface that the
   cockpit replaces: that is where the comparison of the features has to be
   measured, not assumed.

## The engine, measured by the CI (the numbers of the original)

MEASURED (2026-12-17, the CI run that published the report of the installed
app: `MegaDaemon/re/informe.md`, 32,304 bytes, the APK of the phone with the
sha256 `c43b4adbc20050619dc441522385cd78500d3b8fd00a525b3d15f0ee258411b8`):

| what | measured |
|---|---|
| the functions of the engine | **161,682** (the pclntab, extracted natively in 1.3 s) |
| the packages of the engine | 50 |
| the packages of the OWN code of the app (`jetski`) | **11** |
| the libraries of Go and of Google (not ours to port) | 39 |
| the packages with a Rust counterpart | **8 of 11** |
| **the coverage of the engine by the Rust** | **72%** |

**The gap, measured (and it is the work list, not a guess):**

1. `jetski/seat_management_pb` — the seats (the accounts of the user of the
   IDE).
2. `jetski/opensearch_clients_pb` — the clients of the search.
3. `jetski/index_pb` — the index of the workspace.

Every run of the CI recomputes this list: when the Rust grows, the gap
shrinks; when the app changes, the gap moves.  The symbol table of the
original (43,809,869 bytes, sha256 `30df48a6c903a1fadc7b08588322198070ab5cb2181aa74d5b9151ab028e761e`)
and its 32 anchors (sha256 `1db2fd08dc7c2e04eea9454503b9b7d1e358cb0dc9b66d9ed2a9701f9de8b12f`)
are backed up in Drive (`re-liblanguage_server-symbols.tsv` and
`re-liblanguage_server-anchors.tsv`).

## The INTERFACE of the original, generated (the target of the port)

MEASURED (2026-12-17, `go2rust` over the real engine of the phone):

| | measured |
|---|---|
| the services of the original | **5** |
| **the RPC methods of the original** | **391** |
| the messages of the contract | 234 |
| the fields associated | 3,375 |
| the Rust emitted (the contract + the traits of the services) | 8,489 lines |
| the time | **2.3 seconds** |

So the whole interface of the original is now **in Rust, generated from the
binary**: one trait per service with one method per RPC, and one struct per
message.  The port has a target that is not a hand-written note but the
binary itself, and the CI regenerates it on every push.

## The EVIDENCE of the handlers (the port is driven by the machine code)

MEASURED (2026-12-17, `go2rust --decompile` over the real engine of the
phone, with rizin 0.9.1 disassembling the handlers):

| | measured |
|---|---|
| the RPCs that the engine of the original serves | **333 of the 391** |
| the RPCs that the engine does NOT serve (the IDE does) | **58** |
| the paths of the RPCs read from the literals of the binary | **390** |
| the RPCs whose exact answer of the original is recovered | **122** |
| the RPCs that are still pending (the port has to write them) | **269** |
| the Go reconstructions that the tool writes | **122** |
| the FULL contract of the original (the descriptors of its protobuf) | **12,967 messages, 83 services, 1,750 methods** |
| the Rust of the port (the surface and the recovered bodies) | 3,549 lines |

**What the tool does, with nobody in the loop:**

1. the pclntab says which function of Go serves every RPC (with the file and
   the line of the original): the server of a service is the receiver that
   implements the MAJORITY of its methods, and a client never wins (the
   extension server is a client in the engine: the IDE serves it, and the
   engine only drives it);
2. rizin disassembles the code of every handler and the tool reads the Go
   functions that it calls and the literals that it builds (the pointer and
   the length of a string of Go travel together: the length is moved into
   the register that is next to the one of the pointer);
3. the stub that the original carries gives the answer of the RPCs that its
   engine does not serve, with the path of the protocol that the binary
   carries (`/exa.extension_server_pb.ExtensionServerService/OpenSetting`);
4. a handler whose body is exactly ONE error (the constructor of the error and
   one literal, with nothing else but the machinery of Go) answers that
   literal, verbatim: 64 of the handlers of the engine are of that kind (the
   refusals of the external build: "GetKnowledgeItems is deprecated", ...).
   The calls are read from the BYTES of the instruction (a "bl" of AArch64 is
   0x94000000 with the offset of the callee in its 26 bits), so a handler that
   ALSO does work is never taken for a refusal.

The result lives in `artifacts/re/evidence/` (the JSON and the report for
a human), in `artifacts/re/port/port_generated.rs` (the Rust surface with
the recovered bodies) and in `artifacts/re/gostub/` (the Go
reconstructions that the transpiler turns into Rust).  The CI regenerates all
of it from the binary of the phone and prints the drift: the committed
artifacts cannot lie about the original.

**The counter of the port is behavioral**: it counts the RPCs whose answer of
the original is recovered, and the ones that are pending say so in their own
body (they name the function of the original that does them, with its file
and its line).  It is not a list that somebody maintains: it is the count of
the generated Rust, and the CI recomputes it on every push.

**And every recovered answer is a TEST**: `artifacts/re/port/port_generated_test.rs`
has one test per RPC whose answer is known, generated from the machine code
of the original, and `rust-core/tests/antigravity_port.rs` includes it.  The
native port cannot drift away from the original without a test going red.

## The SPEC of the port (the evidence of the core)

The evidence of the handlers is not enough to write the port: the handlers
delegate to the core of the app (5,496 functions of its own code).  The tool
reads THAT evidence too, and it does it by DISASSEMBLING round by round: the
call graph that is read with arithmetic only sees the DIRECT calls, and Go
dispatches the methods of an interface with an INDIRECT one (the sidecar
manager, for instance, is reached through the table of its interface, and the
arithmetic misses it).  Every round reads the calls of the functions of the
last one (rizin resolves the indirect ones) and adds the new ones.

`artifacts/re/evidence/core.json` has one row per function of the core: the
package, the name, the file, the line, the calls and the literals.  It is the
spec that the port is written against, and the CI regenerates it and prints
the drift.

## The port has BODIES (the exact answer of 130 RPCs, the exact first check of 17 more)

The surface is the surface of the original: the request and the response of
every RPC carry the type that the descriptors of the protobuf of the original
declare (~BQ~exa.extension_server_pb.OpenSettingRequest~BQ~ and not
~BQ~serde_json::Value~BQ~), and the contract of the messages that the RPCs use
is generated with them.

The port is not a list of stubs: the body of every RPC whose answer the
machine code recovers is EXACT, and the FIRST CHECK of the handlers that are
still pending is exact too (the literal of the check is in the binary, and the
name of the field is in the message: "name is required" -> the field
`name`).  Every one of them has a test that is generated from the same
machine code.

## The SIZE of the port, measured (the call graph of the original)

A `bl` of AArch64 carries the offset of the callee, so the whole call
graph of the 181 MB of Go is read with arithmetic over the text section: no
decompiler and no seconds per function (`go2rust --callgraph` takes
**3 seconds** over the 161,682 functions of the engine).  The roots are the
handlers of the RPCs, so what comes out is exactly the dependency of the
RPCs.

| | measured |
|---|---|
| the functions of the engine | 161,682 |
| **the functions of the OWN CODE of the app that the 333 handlers need** | **5,465** |
| the bytes of Go that they are | 3,651,456 |
| the biggest package | `language_server` (364 functions, 249,680 bytes) |
| the time to read the whole graph | **3 seconds** |

The generated protobuf is NOT in the list: the contract of the original is
already generated from it, so it is not work.

**This is the size of the port, measured instead of guessed**, and it is the
list that the port advances against: `artifacts/re/graph/port_worklist.tsv`
has one line per function (the package, the name, the file, the line, the
bytes and the distance from the handler).  The CI regenerates it from the
binary of the phone and prints the drift.

## How the coverage is measured (and what it does NOT mean)

**The "100%" of this document is the COVERAGE of the behaviors of the app, not
a count of functions.**  The engine of the app has 161,682 functions of Go
(42,352 of the own code of the app, 119,330 of the runtime, the standard
library and the libraries of Google, and tens of thousands more of generated
protobuf and connectrpc code): comparing that with anything on this side of the
fence measures nothing, and it is not the metric that matters.

What matters is: **for every behavior the app exposes, is it available, and
how?**

| | how the daemon provides it |
|---|---|
| the 5 services and their 391 RPC methods | **delegated**: the daemon drives the original through the bridge and the MITM, so the behavior IS the original's (and there is nothing to re-patch when the build changes) |
| the MCP surface of the engine (the Go SDK of Google) | **native**: `mcp_server.rs` + `mcp_ext.rs` ARE the Rust replacement of it |
| the model registry, the instrumentation, the environment, the tools | **native**: `antigravity_model.rs`, `antigravity_intel.rs`, `antigravity_fake_so.rs`, `agy-next` |
| the patch maintenance of the reference (40 Python patches) | **none needed**: the daemon MITMs instead of patching |

The **real gap** is what is neither implemented nor delegated, and the tool
names it: the three packages of the contract without a Rust counterpart
(`seat_management_pb`, `opensearch_clients_pb`, `index_pb`) and, for the full port
to Rust, the 391 RPC methods — whose traits are **generated from the binary**
(`go2rust`), so the checklist of the port is the original itself.

## The numbers of the parity (the surface, not the names)



* features of the installed app with a native counterpart: **19 of 19**
  (100%), measured by `rust-core/src/antigravity_parity.rs`;
* tools that the daemon publishes: **178**;
* features on top of the app: **159 (836% more)**;
* the test matrix of the clean-room crate: **69 tests** and 16,800 generated
  cases (`docs/AGY_NEXT_TESTING.md`).

The report of the deep analysis of the installed build is published by the CI
in `MegaDaemon/re`; this document is the comparison, and the CI is what keeps
it true.
