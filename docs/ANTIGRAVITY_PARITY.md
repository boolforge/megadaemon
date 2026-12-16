# The parity with the installed Antigravity

**What this is:** the comparison between the app installed on the phone and the
native implementation of MegaDaemon.  The compatibility is not a promise: it is
a MATRIX, measured by the native code (`rust-core/src/antigravity_parity.rs`) and
published by the CI to Google Drive on every run.

**Status (MEASURED 2026-12-16, the CI run that published this report):**

* features of the **installed app**: **19**
* features with a native counterpart: **19**
* compatibility: **100%**
* tools that the daemon publishes: **178**
* features on top of the app: **159 (836% more)**

## The matrix

| feature of the app | constant (measured on the phone) | the native counterpart |
|---|---|---|
| the MCP configuration of the app | /data/user/0/com.agy/files/.gemini/config/mcp_config.json | antigravity |
| the configuration of the app | /data/user/0/com.agy/files/.gemini/config/config.json | antigravity |
| the tasks of the daemon of the app (the hooks) | /data/user/0/com.agy/files/.gemini/antigravity-app/daemon/tasks.json | antigravity_sessions |
| the BYOK models of the client | /data/user/0/com.agy/files/.gemini/antigravity/custom_models.json | antigravity_model |
| the root of the sandbox of the app | /data/user/0/com.agy/files | antigravity_env |
| the root of the configuration of Gemini | /data/user/0/com.agy/files/.gemini | antigravity_env |
| the transport over stdio | stdio | antigravity |
| the transport over http | http | antigravity_env |
| the header of the session | X-Seere-Auth-Token | antigravity_env |
| the header of the API key | X-API-Key | antigravity_model |
| the endpoint of the cloud code | https://daily-cloudcode-pa.googleapis.com | antigravity |
| the RPC that writes the state | JetboxWriteState | antigravity_model |
| the RPC that reads the state | JetboxReadAppState | antigravity_model |
| the RPC that subscribes to the state | JetboxSubscribeToState | antigravity_sessions |
| the model of BYOM | GOOGLE_GEMINI_INTERNAL_BYOM | antigravity_model |
| the EVERGREEN provider | API_PROVIDER_GOOGLE_EVERGREEN | antigravity_model |
| the prefix of the agent | /mda | agyshim |
| the fake language server (the .so) | language_server.so | antigravity_fake_so |
| the instrumentation of the app (the MITM of the database) | instrumentacion_agy | instrumentacion_agy |

## Where the numbers come from

* The **19 features** are the surface of the app that was extracted from the
  installation on the phone: the paths of `com.agy`, the headers of its local
  server, the names of its RPCs, the ids of its models and its endpoint.  Each
  row cites the constant that proves the feature exists, so the matrix can be
  checked against the source, not against a belief.
* The **178 tools** are the merged MCP catalog of the daemon
  (`mcp_server::tool_definitions()`): what an agent can actually call.
* The **159 features on top** are the tools of the daemon that the app does not
  have: 159 of 19 = 836% more published capabilities, counted the same way in
  both columns.  The counting rule is explicit on purpose: a percentage
  without a denominator is a slogan, not a measurement.

## The efficiency: NO MEDIDO

The phone is **not reachable** from the sandbox that built this report (the
channel does not answer and the ports 3000, 9090 and 45157 are closed), so the
CPU, the memory and the latency of the app against the daemon are **not
measured**.  The command to measure them, on the phone:

```
adb shell dumpsys meminfo com.agy | sed -n '1,12p'   # the app
adb shell top -n 1 | grep -i megadaemon              # the daemon
```

The rule of this repository is the rule of the boss: a claim without a
measurement is not a claim, it is a wish.

## How the comparison is kept true

* The unit tests of the module **fail** when a feature of the app loses its
  counterpart, so the CI (`quality-suite`) is red: the compatibility is a
  gate, not a hope.
* The job of the pipeline of RE measures the matrix and publishes the report to
  Drive (`MegaDaemon/re/paridad-antigravity.md`) with the credential of the
  owner (a repository secret), on every run.
* To add a feature of the app: add its row to `app_features()` with the
  constant that proves it.  The matrix grows and the test keeps the gate
  honest.

## The path of the reverse engineering (decompile, deobfuscate, open source)

* The **pipeline** (`rust-core/src/re_pipeline.rs`, the MCP tool
  `re_pipeline`) detects the type of the input (DEX, APK, JAR, OAT, VDEX, ART,
  ELF), parses the DEX, searches and decompiles the classes that match, and
  writes the report with the sha256 of the artifact.  The CI runs it and
  uploads the report to Drive on every run.
* The **deobfuscator** is native as well (`rust-core/src/apk_deobfuscator.rs`,
  with the rewriter `dex_rewrite.rs`): it parses the DEX and gives the classes
  and the members their names back.
* The **open source** side is `agy-next/` (the clean-room Rust crate: the host,
  the MCP, the PTY, the packages, the daemon and the agent) plus the modules
  of `rust-core/src/antigravity_*.rs` (bridge, clone, endpoint, env, fake_so,
  gateway, intel, intercept, model, sessions).
* The **third-party ecosystem** (the catalog of the patches: eligibility, the
  geofencing, the BYOK, the RTL, the proxy) is in `docs/ANTIGRAVITY_INTEL.md`
  and in the attachment `antigravity-ecosystem-catalog.md`.  Those tools
  PATCH the app; the native implementation REPLACES the patch: the daemon
  speaks the protocol of the app instead of modifying it.

## What is NOT done

* The **APK of the installed app is not in the sandbox** (the device is not
  reachable), so the 19 features come from the constants that were extracted
  from the app while the phone was reachable.  To decompile the app itself:
  pull the APK (`adb shell pm path com.agy`, then `adb pull <path>`) and run
  `md-re-pipeline base.apk --buscar <CLASS>`; the report lands in Drive.
* The **efficiency numbers**: NO MEDIDO (the command is above).
