# The crash that made the phone unusable: F-01 to F-06

**Branch:** `agent/crash-fix-2026-12-11` (base: `origin/main` = `5294c798`)
**Date:** 2026-12-11
**Scope:** the SIGSEGV that killed `megadaemon-core cockpit 9090` every ~25 s,
the two Drive workers that burned the CPU, the boot-script war, the CORS
allowlist and the battery temperature.

---

## 1. What was measured (the tombstone of the owner)

```bash
megadaemon-core cockpit 9090
  -> Fatal signal 11 (SIGSEGV), code 1 (SEGV_MAPERR), fault addr 0x788b51cf2c
     in tid 13742 (HwBinder:12935_), pid 12935
  -> pc == lr == fault_addr in <unknown>   (an unmapped page)
  -> x1 = 0x00000000c0306201               (the BINDER_WRITE_READ ioctl)
```

- The RSS of the daemon climbs to ~433 MB, drops to ~82 MB, and 5-10 s later
  the SIGSEGV kills the process.
- Two threads burn the CPU: `diagnostico-drive`
  (`rust-core/src/diagnostics.rs:737`) and `telemetria-drive`
  (`rust-core/src/telemetria.rs:761`), each at ~97 %.
- The authentication works (`/v2` -> `mda_token` -> `X-Seere-Auth-Token` ->
  `/api/status` = 200).  The UI fails only because the process dies.

---

## 2. Root cause (verified: the analysis of the owner is correct)

The crash is a **use-after-unmap of `libhwbinder.so`**: the daemon loaded a
vendor library in-process, the library was unloaded (`dlclose`) while the
`HwBinder` thread it had started was still blocked in
`ioctl(BINDER_WRITE_READ)`, and when that thread returned it executed an
unmapped page.

The chain, with the lines that carried it (the line numbers are the ones of
the code BEFORE this patch):

1. `rust-core/src/cockpit_server.rs:3318` and `:3342` (the `/api/status`
   route) call `npu_bridge::probe_exynos_npu_cached()`.  The route is polled
   by the Web UI, so the probe runs at boot and on every poll.
2. `rust-core/src/npu_bridge.rs:64` (`probe_elf_symbols`) called
   `crate::sys::DynLib::open()` on `/vendor/lib64/libeden_wrapper.so` and
   `/vendor/lib64/libeden_ud_npu.so` (the Exynos NPU HAL).
3. `rust-core/src/npu_bridge.rs:128` (`check_kleidiai_dotprod`) called the
   same border on `libggml-opencl.so` and `libggml-vulkan.so` (the Mali
   OpenCL/Vulkan drivers).
4. `crate::npu_nnapi::probe()` reached `rust-core/src/sys/nnapi.rs:261`,
   which opens `/apex/com.android.neuralnetworks/lib64/libneuralnetworks.so`
   (the NNAPI library, present on this phone since Android 14).
5. All of those libraries link `libhwbinder.so`.  Loading one starts a
   `HwBinder:<pid>_` thread **inside the daemon**, blocked in
   `ioctl(BINDER_WRITE_READ)` -- that is exactly the `x1 = 0x00000000c0306201`
   of the tombstone.
6. `DynLib` (`rust-core/src/sys/ffi.rs:38`) held a
   `libloading::os::unix::Library`, and its `Drop` called `dlclose()`.  The
   probe is a temporary: the handle was dropped at the end of the probe, so
   the library (and with it `libhwbinder.so`) was unmapped **while the
   HwBinder thread was still alive**.
7. 5-10 s later that thread woke up, returned into the unmapped page and
   the process died with `pc == lr == fault_addr` in `<unknown>`
   (`SEGV_MAPERR`).

The RSS curve is the fingerprint of the same event: the ~350 MB of the HAL
mapping disappear the moment the `dlclose` runs (433 MB -> 82 MB), and the
crash arrives a few seconds later, when the thread returns.

### Why the patch of 2026-12-08 did not close it

Commit `f1b5dfe3` (on `origin/main`) added `RTLD_NODELETE` to
`DynLib::open`.  That prevents the unmap, so the SIGSEGV mechanism is
neutralized, but the daemon still **loads the libraries in-process**: the
HwBinder thread still lives in the daemon and the vendor mapping is still
there (the heat, the 433 MB).  The missing half of the fix is the isolation
in a child process, and that is what this patch adds.

The tombstone was also produced by a build that predates `f1b5dfe3`: the
empty `Access-Control-Allow-Origin` for `http://localhost:*` is exactly the
behavior of the code before that commit (the allowlist of
`rust-core/src/cockpit_server.rs:1389` already allows it since then).

---

## 3. The changes

### F-01 - the daemon never loads a HAL/NPU/NNAPI/OpenCL library in-process

- `rust-core/src/sys/ffi.rs:38` `DynLib` now holds `Option<Library>` and has a
  `Drop` (`rust-core/src/sys/ffi.rs:174`) that **leaks the handle instead of
  calling `dlclose`**.  `RTLD_NODELETE` stays as the second belt.  Rule of
  the border: a system library that is opened here stays mapped for the whole
  life of the process.
- `rust-core/src/npu_bridge.rs:416` `probe_carga_dinamica()` is the part of
  the probe that loads the libraries (Eden HAL, the ggml OpenCL/Vulkan
  backends, the NNAPI devices).  It runs **only** in an ephemeral process.
- `rust-core/src/npu_bridge.rs:474` `probe_carga_dinamica_aislada()` runs it
  in a child process (`megadaemon-core probe-npu --json`) with a hard
  timeout, and reads its JSON.
- `rust-core/src/npu_bridge.rs:529` `probe_exynos_npu()` is the entry point of
  the daemon: the `/sys` measurements are read here (they load nothing) and
  the dynamic part comes from the child.  **Every** caller of the probe
  (`cockpit_server.rs:3326`, `cockpit_server.rs:3350`, `webui.rs:1169`,
  `webui.rs:6601`, `providers.rs:2980`, `npu_cv.rs:189`) therefore stops
  loading vendor libraries.
- `rust-core/src/npu_bridge.rs:509` `probe_carga_dinamica_cacheada()` keeps
  the result of the child for 60 s (`MEGADAEMON_NPU_CARGA_TTL_SECS`), so the
  20 s poll of the UI does not start a child every time.  The timeout of the
  child is 8 s (`MEGADAEMON_NPU_PROBE_TIMEOUT_SECS`).
- `rust-core/src/ctl.rs:308` `ejecutar_json_aislado()` is the single
  implementation of "spawn this binary, wait with a timeout, parse the
  JSON" (the `probe-hw` helper now uses it too).
- `rust-core/src/main.rs:137` the new `probe-npu` subcommand is the child
  entry point: it prints the JSON of the dynamic probe and exits.  If the
  HAL crashes the child, the daemon survives.
- `rust-core/src/main.rs:2716` the CLI `npu-probe` uses
  `probe_exynos_npu_completo()` (the in-process variant): that command is
  already an ephemeral process.

### F-05 - the two Drive workers: delayed AND serialized

- `rust-core/src/drive_lock.rs` (new module, declared at
  `rust-core/src/lib.rs:315`): one process-wide lock for the Drive
  publications.
- `rust-core/src/diagnostics.rs:735` and `rust-core/src/telemetria.rs:759`:
  the first pass waits **at least 90 s** after the start (the environment
  variables can only make the wait longer, never shorter), and each
  publication takes the lock.  The two workers were at 194 % of CPU
  together; now only one of them uploads at a time.

### F-03 - ONE source of truth for the supervisor of the phone

The war was: the daemon wrote the legacy 88 KB shell monolith into
`/data/adb/service.d/99-megadaemon.sh`, and `stack:` wrote the short Rust
launcher (1,498 B) into the same path ten minutes later, asking for a
supervisor restart every time ("the supervisor changed and restarted").

- `rust-core/src/stack.rs:222` `contenido_supervisor()` is the supervisor of
  record (the short Rust launcher, the same content `stack:` writes).
- `rust-core/src/stack.rs:237` `supervisor_al_dia()` compares by **SHA-256**
  (the old check was a substring, `contains("megadaemon-core")`, which
  accepted both versions and is what let the two overwrite each other).
- `rust-core/src/supervisor.rs:105` `instalar()` writes the canonical
  launcher (not the 88 KB monolith) and does not touch the file when the
  hash matches.
- `rust-core/src/supervisor.rs:315` `asegurar_supervisor()` no longer writes
  the legacy monolith at boot; when the hash matches it writes nothing and
  asks for no restart.
- `rust-core/src/supervisor.rs:275` `estado()` compares by SHA-256 against
  the canonical launcher.
- `rust-core/src/repair_environment.rs:789` the repair writes the canonical
  launcher and compares by SHA-256 (`rust-core/src/stack.rs:243`
  `mismo_hash`).
- `crates/herramientas/src/bin/md-bundle.rs:222` the bundle installs the
  launcher in `service.d` and the legacy monolith in the prefix
  (`99-megadaemon.sh.completo`, the fallback that the launcher execs when
  the binary is not there).  The keeper and the tunnel follow the same rule.
- `rust-core/src/stack.rs:384` `supervisor_cambiado` is only set when the file
  was really written, so the restart is only asked when the content really
  changed.

### F-02 - the CORS allowlist and the empty header

The allowlist of `rust-core/src/cockpit_server.rs:1389` allows
`http://localhost:*`, `http://127.0.0.1:*`, `http://192.168.*:*`,
`https://mdtmfnc.duckdns.org` and the `*.trycloudflare.com` hosts (the active
tunnel host is one of them).

- `rust-core/src/cockpit_server.rs:1447` `cabecera_cors()` is the single
  implementation of the header: it returns `None` when the origin is not
  allowed, and the header is then **omitted** (never sent empty).  Both
  response writers use it.
- Four unit tests in `rust-core/src/cockpit_server.rs` cover the allowlist
  (the local web, the loopback, the LAN, the duckdns host, the tunnel host),
  the rejections, the same origin and the omission of the header.

### F-06 - the battery temperature is in tenths of a degree

- `rust-core/src/mobile/supervisor.rs:773` `temp_bat` is now an `Option<f32>`
  and `rust-core/src/mobile/supervisor.rs:797` divides by 10.0, so `358`
  prints `35.8C` (`rust-core/src/mobile/supervisor.rs:901`).

---

## 4. Verification

```bash
cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false \
  CARGO_TARGET_DIR=/workspace/scratch/tc-crash-fix \
  nice -n 19 cargo check --lib -j 1 --offline
```

```text
warning: `megadaemon-core` (lib) generated 73 warnings (run `cargo fix --lib -p megadaemon-core` to apply 4 suggestions)
    Finished `dev` profile [unoptimized] target(s) in 1m 01s
RC=0
```

The 73 warnings are the ones that were already there (the `non_snake_case` of
the old modules): this patch adds none.  The binaries were checked too
(`cargo check --bins -j 1 --offline` -> rc=0), because the new `probe-npu`
subcommand lives in `rust-core/src/main.rs` and the `--lib` check does not
compile the binary.

Unit tests (the CORS allowlist and the SHA-256 comparison):

```bash
cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 INCREMENTAL=false \
  CARGO_TARGET_DIR=/workspace/scratch/tc-crash-fix \
  nice -n 19 cargo test --lib --offline -- stack::tests cockpit_server::tests npu_bridge::tests
```

```text
running 25 tests
test cockpit_server::tests::the_cors_allowlist_accepts_the_local_web_and_the_tunnel ... ok
test cockpit_server::tests::the_cors_allowlist_rejects_everything_else ... ok
test cockpit_server::tests::the_cors_header_is_omitted_when_the_origin_is_not_allowed ... ok
test cockpit_server::tests::the_same_origin_is_allowed ... ok
test npu_bridge::tests::the_dynamic_probe_survives_the_json_round_trip ... ok
test stack::tests::the_sha256_comparison_detects_the_wrong_script ... ok
test stack::tests::the_same_hash_compares_contents ... ok
test stack::tests::the_supervisor_of_record_is_the_short_rust_launcher ... ok
test result: ok. 25 passed; 0 failed; 0 ignored; 0 measured; 3450 filtered out; finished in 2.50s
```

(the eight first ones are the new tests of this patch: the CORS allowlist and
the omission of the header, the SHA-256 comparison of the supervisor, and the
JSON round trip between the daemon and the isolated probe child.)

Gates:

```text
== sintaxis
::notice::ficheros rust analizados: 741 - con error de sintaxis: 0
sintaxis OK en los 741 ficheros
== lang
::notice::2960 hallazgo(s) (0 grave(s), 2960 aviso(s)) - 1238 fichero(s) - 78006 comentario(s) revisados - idioma del proyecto: en
IDIOMA DEL PROYECTO: 2960 comentario(s) en español todavia (aviso, no bloquea)
== higiene
OK: ninguna declaracion duplicada
OK: todos los modulos estan declarados
HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)
== nativo
nativización: 46% - shell por nativizar: 15275 de 28697 líneas (70 ficheros)
nativización OK (0 aviso(s))
```

The `lang` gate is a ratchet: the patch removed the Spanish comments of the
supervisor, so the count went DOWN (2960 of 2968) and the ceiling of
`tools/idioma-techo.txt` was lowered to 2960.  The gate
`md-gates escapes` does not exist on `origin/main` (it lives only in the
unmerged branch `agent/deps-adapt-2026-12-08`): it was built from there and
run against this tree, and this patch adds **zero** escapes (every finding
is pre-existing, in files this patch does not touch).  The other gates of
the CI were run too and are green: `tipos`, `unsafe`, `python`, `modulos`
(454 files, 0 unresolvable), `knobs` (1097 of 1097 read), `self-test` (20
gates with teeth), `secretos`, `arnes`, `ui-textos` and `ui`.

---

## 5. What I did NOT do (and why)

- **The NNAPI inference path still loads `libneuralnetworks.so` in the
  daemon** when the operator starts the continuous vision
  (`rust-core/src/npu_cv.rs`).  That is a workload, not a probe: it runs the
  model, and moving it to a child would fork twice per second.  It is safe
  now because the border never calls `dlclose` (F-01), so the use-after-unmap
  cannot happen; the residual is the memory of the HAL while the vision is
  running.
- **I did not delete the legacy 88 KB shell monolith**
  (`deploy/99-megadaemon.sh`).  It is now the fallback in the prefix, which
  is what the launcher expects; deleting it is a separate decision.
- **I did not merge the `escapes` gate into `main`.**  It only exists in the
  unmerged branch `agent/deps-adapt-2026-12-08`
  (`crates/gates/src/escapes.rs`), so `md-gates escapes` does not exist on
  `origin/main`.  I built that gate and ran it against this tree: this patch
  adds **zero** escapes (the findings are pre-existing, in files this patch
  does not touch).
- **I did not push** and I did not touch any other worktree.
- **I could not measure on the phone**: this sandbox has no `adb` and no
  device.  The measurements below are the ones of the code (compile, tests,
  gates); the acceptance on the device is the command of the next section.

---

## 6. Acceptance on the phone

```bash
su -c 'P1=$(cat /data/adb/megadaemon/daemon.pid 2>/dev/null); sleep 40; P2=$(cat /data/adb/megadaemon/daemon.pid 2>/dev/null); echo "PID_INICIO=$P1 PID_40S=$P2"; [ "$P1" = "$P2" ] && echo "ESTABLE OK" || echo "SIGUE CRASHEANDO"; logcat -d -b crash 2>/dev/null | grep "megadaemon-core" | tail -n 3'
```

It must print `PID_INICIO=<pid> PID_40S=<pid>` and `ESTABLE OK` (the same
pid), with **no** new `megadaemon-core` line in the crash buffer.  Then:

```bash
su -c 'for i in 1 2 3; do sleep 40; echo "T+$((i*40))s pid=$(cat /data/adb/megadaemon/daemon.pid)"; grep VmRSS /proc/$(cat /data/adb/megadaemon/daemon.pid)/status; done'
```

- the same pid for **at least 120 s**,
- **no new SIGSEGV** in `logcat -b crash`,
- `rss_daemon` **under 120 MB** (the vendor mapping is in the child now),
- the daemon does NOT load the vendor libraries: `ls /proc/<pid>/maps | grep
  -E "libhwbinder|libeden|libneuralnetworks"` must print **nothing**,
- the authentication still works: `/v2` -> `mda_token` ->
  `X-Seere-Auth-Token` -> `/api/status` = **200**.
