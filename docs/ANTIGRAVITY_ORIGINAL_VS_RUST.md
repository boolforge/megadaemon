# The original of Antigravity, measured against the Rust that replaces it

**What this is:** the comparison between the app INSTALLED on the phone (the
original binaries, measured) and the Rust that speaks to it instead of
patching it.  Every number here is measured, and the measurement is
automated: the CI takes the APK of the phone from Google Drive, runs the
native pipeline over it (the DEX, the obfuscation, the classification, the
call graph and the native libraries) and publishes the report to Drive on
every push.

## The original (measured on the APK of the phone)

The APK is `com.agy.app` (the backup of the phone in Google Drive, file
`1RCkAR2JB9We6-WRZ1W-LXXnanUdiZYVM`, 103,469,317 bytes; the backup of the
next day has the same size: **the same build**).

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
3. **The engine** (181 MB) is not to be ported: the bridge speaks to it, and
   the MITM replaces the 40 patches of the reference.
4. **The drift detector** must compare the new report with the previous one
   and shout when the surface moves (the endpoints, the RPCs, the headers).
5. **The web IDE** of the app (9.9 MB of `main.js`) is the surface that the
   cockpit replaces: that is where the comparison of the features has to be
   measured, not assumed.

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
