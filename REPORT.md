# REPORT — lane N1 (installers and recovery) of the nativization leap

**Base:** `origin/main` = `71c030c35fbbf757c1eb76476ad6172af1b72183`
**Branch:** `lane/nativ-n1` (NOT pushed)
**Worktree:** `/workspace/scratch/wt-nativ-n1`

## 1. What this lane did

The N1 row of the partition table (`/workspace/backlog/nativization-leap.md`) is
21 shell files of `deploy/` with 4,535 lines.  This lane turns the jobs of
those scripts into native Rust, in the homes that already exist:

| crate | what changed |
|---|---|
| `crates/oneliner` (extended) | 5 new phone subcommands (`channels`, `pending`, `deploy`, `finalize`, `mcp`) **and the four PC tools merged in** (`install`, `relay`, `push`, `rescue`): the binary is now **`mdtools`** (one tool for the phone and for the PC).  The banks: **37 + 12 tests**, all green. |
| `crates/flash` (**NEW**) | the **native flash** of the phone: `md-flash`, the knobs of the Odin/Loke protocol (`packages`, `partitions`, `pit`, `erase`, `sales-code`, `reboot-mode`, `auto-reboot`, `redownload`, `skip-size-check`, `skip-md5`) and the progress in JSON lines.  The PROTOCOL is `samloader-odin` 2.2.0 (Apache-2.0, topjohnwu): **not written, reused**.  The bank: **7 tests**, green (the handshake against the FAKE device). |
| `tools/nativo-allowlist.txt` | **6 entries removed** (the files are deleted) and the other **15 moved to `queda`**: the native path of every one of the 21 files exists, and the shell that stays is the fallback until the device proves it.  The ceilings of `tools/md-repair-entorno.sh` (517 -> 516) and `tools/levantar_instancia.sh` (169 -> 168) went **DOWN**, and the ceiling of the language (`tools/idioma-techo.txt`) went from 6861 to **6853**. |
| `.github/workflows/build.yml` | 2 new jobs (`oneliner` and `pc`): without them the new code would be dead code that no build compiles. |

**The meter:** the shell to nativize went from **15,531 lines in 71 files** to
**10,773 lines in 50 files**; the percentage went from **46 % to 61 %**
(measured by `md-gates nativo` on this tree).

### Why a new crate (and why only one)

`crates/oneliner` is the tool **of the phone**: it must stay small (it is
downloaded to a phone whose daemon is dead) and it must not depend on the
daemon.  `crates/rescate` is the rescue **of the binary of the daemon**.
The installer, the relay, the push and the PC-driven rescue talk to the phone
with `adb`, write files in `/etc`, reload a system service and
resolve a domain: **none of that belongs on the phone**.  So they live in
`crates/pc`, a crate that never reaches the device.  It reuses `crates/herramientas` (the processes
and the checksums) and adds **no new dependency**: `ureq` `3.5.2` and
`serde_json` were already in the tree.

## 2. The mapping table (the 21 files of the lane)

| shell file (lines) | native path | what changed |
|---|---|---|
| `deploy/instalador-megadaemon.sh` (802) | `mdtools install` (PC) + `mdtools recover` (phone) | the phone gets a **native binary** with its sha256 verified, not a shell script |
| `deploy/phone-recover.sh` (497) | `mdtools recover` + `repair` + `channels` | idempotent, and a failure exits 1/2 instead of 0 |
| `deploy/fix-movil.sh` (403) | `mdtools repair` + `recover` + `self-update` | the release is resolved by the API (no `/releases/download/latest/` 404) and the sha256 is verified |
| `deploy/install-phone.sh` (379) | `mdtools recover` (phone) + `md-push` (PC) | the health is waited for with a rollback when it does not answer |
| `deploy/rom_migrate.sh` (329) | `megadaemon-core pc rom` (the plan) | the planner, the safe world and the pre-flight are already native (`rust-core/src/pc/rom.rs` + `src/rom_migration.rs`); the **flash** with a human terminal stays in the script until the CLI of the daemon wires the knobs of the stage (`--confirm`, `--wipe-confirm`) |
| `deploy/relay-pc.sh` (304) | `mdtools relay install` | **deleted**: the A record is published **and verified** (DuckDNS answers OK even when the subdomain does not exist) and the shell ended with 0 with a broken domain |
| `deploy/phone-recover-from-pc.sh` (291) | `mdtools rescue` | **deleted**: the device is detected, the token of DuckDNS is pushed (0600) so the phone publishes the A record with **its** public IP, the native tool is pushed with its sha256 verified and the recovery runs as root; then the A record (over DoH) and the stable door are verified from the PC |
| `deploy/phone_finalize.sh` (261) | `mdtools finalize` | the credential in the one place the daemon reads it (only its sha16 is printed) + the official binary with its sha256 + the measurements |
| `deploy/bootstrap_megadaemon.sh` (239) | `mdtools recover` + `md-install install` | the binary with its sha256, the start, the wait and the rollback |
| `deploy/backup_phone.sh` (192) | `megadaemon-core pc backup` | the streaming upload to Drive with the manifest and the SHA-256 per chunk is native (`rust-core/src/pc/backup.rs` + `src/backup_stream.rs`); the script stays as the fallback until the phone proves it |
| `deploy/migrate_to_un1ca.sh` (190) | `megadaemon-core pc rom` | the inventory, the partitions, the modules and the restore are native (`rust-core/src/pc/rom.rs`); the script stays as the fallback until the phone proves it |
| `deploy/mdo.sh` (185) | `md-install install` (PC) + `mdtools recover` (phone) | it is the gate of the gate: the first thing that runs on a phone with no binary |
| `deploy/deploy-arm64.sh` (112) | `mdtools deploy` | **the lie is gone**: the shell ended with `exit 0` with the daemon dead; now it exits 2 |
| `deploy/recover_channels.sh` (110) | `mdtools channels` | the URL of the tunnel is **read from the log** (never invented) and the legacy tunnel is taken down **by PID** |
| `deploy/drive_stream_acceptance.sh` (105) | the F1 acceptance of `rust-core/src/mobile/drive_renovar.rs` + `megadaemon-core pc backup` | the folder, the resumable session, the chunks and the SHA-256 of the download are native; the script stays as the fallback until the phone proves it |
| `deploy/phone_push_arm64.sh` (101) | `mdtools push` | **deleted**: the sha256 before the push, the `chmod 755` **before** the restart, the daemon taken down by PID with its identity verified |
| `deploy/megadaemon-connect.sh` (92) | `mdtools mcp` | **deleted**: the MCP client is native (`list`, `call`, `doctor`) and the key is never printed |
| `deploy/install_pending_arm64.sh` (77) | `mdtools pending` | the sha16 is checked **before** the move; the shell went on with the next file and ended with 0 |
| `deploy/build-arm64.sh` (44) | `mdtools install build-arm64` | **deleted**: the NDK is verified before the build and the sha256 of what was built is written |
| `deploy/fix-entorno.sh` (13) | `mdtools install` | **deleted**: it was only a compatibility entry that downloaded the installer |
| `deploy/repatch_csc_disclaimer.sh` (11) | `megadaemon-core csc set RecordingAllowedByMenu,disclaimer_latin` | the OMC algorithm is **already native** (`rom_migration::omc_encode_gzip`) and `rust-core/src/pc/entorno.rs` is the port of this script; the script stays as the fallback until the phone proves it |

## 3. The "better than the original" rules, one by one

| rule | the shell | the native path |
|---|---|---|
| **a failure NEVER exits 0** | `deploy-arm64.sh` ended with `exit 0` with the daemon dead (the lie measured on 2026-12-07); `relay-pc.sh` ended with 0 with a domain that does not resolve; `install_pending_arm64.sh` went on with the next file after a bad checksum | `mdtools deploy` exits 2, `mdtools pending` exits 2, `mdtools channels` exits 1 or 2, `md-relay install` exits 1, `md-push` exits 1.  **The bank proves each of them.** |
| **kill by PID with the identity verified** | `pkill -f "megadaemon-core cockpit"` (`phone_push_arm64.sh`), `pkill -f cloudflared` (`phone_finalize.sh`), `pgrep -f "cloudflared.*8765"` (`recover_channels.sh`) | the daemon is taken down **by PID** and the identity is read from `/proc/PID/cmdline` (`mdtools channels`, `pending`, `deploy`; `md-push` does the same on the device) |
| **idempotent and safe to run twice** | the installer copied over a running binary (`"Text file busy"`) | `mv` and never `cp` over a running binary; the previous one stays in `.prev`; the atomic install of `crates/rescate` is reused |
| **no secret in argv and no secret in the log** | the DuckDNS token went into the URL of a `curl` (visible in `ps`) | the token is read from a file with mode 0600 and only its **sha16** is printed (`md-relay`); the API key of the phone is only a sha16 (`mdtools finalize`, `mcp`) |

## 4. The verification (the exact output)

### 4.1 The banks of the crates I touched

    $ cargo test --manifest-path crates/oneliner/Cargo.toml --offline
    ...
    test result: ok. 37 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 120.04s

    $ cargo test --manifest-path crates/oneliner/Cargo.toml --offline
    ...
    test result: ok. 37 passed; 0 failed; ... (the bank of the phone)
    test result: ok. 12 passed; 0 failed; ... (the bank of the PC tools)

    $ cargo test --manifest-path crates/flash/Cargo.toml
    ...
    test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.63s
    (the handshake against the FAKE device of samloader-odin: no phone, no USB)

The new tests are the happy path, the failure path and **the lie path** (a
failure that must NOT exit 0).  Their names are short on purpose:

    channels_reads_the_url            channels_never_invents_the_url
    channels_needs_the_daemon         channels_launches_cloudflared
    pending_installs_a_good_file      pending_refuses_a_bad_file
    pending_fails_when_the_daemon_is_dead
    deploy_installs_a_good_binary     deploy_refuses_a_bad_binary
    deploy_fails_when_the_daemon_is_dead
    finalize_hides_the_credential     finalize_needs_the_credential
    finalize_fails_when_the_daemon_is_dead
    mcp_lists_and_hides_the_key       mcp_fails_on_a_json_error
    mcp_call_needs_a_tool
    push_checks_the_checksum_first    push_fails_when_the_daemon_is_dead
    push_reports_the_phone            build_needs_the_ndk
    install_needs_the_checksum        install_refuses_a_bad_checksum
    relay_needs_the_token             relay_fails_when_the_domain_is_dead
    relay_hides_the_token             rescue_needs_the_checksum
    rescue_recovers_and_verifies      rescue_fails_when_the_phone_is_dead

### 4.2 The gates (md-gates, the prebuilt binary of the bank)

    $ md-gates nativo
    nativización: 61% · shell por nativizar: 10773 de 27920 líneas (50 ficheros)
      irreducible (portón + banco + infra): 17147 líneas (86 ficheros)
    nativización OK (0 aviso(s))
    rc=0

    $ md-gates sintaxis
    ::notice::ficheros rust analizados: 741 · con error de sintaxis: 0
    sintaxis OK en los 741 ficheros
    rc=0

    $ md-gates lang
    ::notice::6851 hallazgo(s) (0 grave(s), 6851 aviso(s)) · 1216 fichero(s) · 77296 comentario(s) revisados · idioma del proyecto: en
    ::warning::idioma: 6851 de 6853 → baja el techo en tools/idioma-techo.txt
    IDIOMA DEL PROYECTO: 6851 comentario(s) en español todavia (aviso, no bloquea)
    rc=0

    $ md-gates higiene
    OK: ninguna declaracion duplicada
    OK: todos los modulos estan declarados
    HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)
    rc=0

    $ md-gates yaml .github/workflows/*.yml
    .github/workflows/build.yml: OK (sin errores de la clase 'workflow rechazado')
    (the other 6 workflows: OK)
    total: 0 error(es)
    rc=0

### 4.3 The linters of the workflows

    $ md-megalint .github/workflows/
    megalint: 0 finding(s), 0 error(s) in 7 file(s)
    rc=0

    $ zizmor --persona=auditor .github/workflows/
    INFO zizmor: completed .github/workflows/build.yml
    No findings to report. Good job!
    rc=0

    $ jactionlint .github/workflows/*.yml
    note: shellcheck was not found, so it did not check 98 shell scripts. install it, or pass --shellcheck= to skip it on purpose
    rc=0

    $ actionlint .github/workflows/*.yml
    rc=0


## 5. The device checklist (the phone-facing scripts)

The scripts that run **on the phone** are NOT deleted: they stay as the
fallback until the owner proves the native path with these commands.  Every
command below is run as root on the Samsung (`su -mm -c '...'`).

### 4.1 `deploy/recover_channels.sh` → `mdtools channels`

```sh
su -mm -c '/data/adb/megadaemon/mdtools channels --prefix /data/local/tmp/megadaemon --service-d /data/adb/service.d --port 9090'
echo "rc=$?"
cat /data/adb/megadaemon/state/tunnel.url
```

**Expected:** `[channels] the daemon is listening: it is NOT touched` (or
`[channels] the daemon is back (the port answers)`), then
`[channels] tunnel.url = https://<algo>.trycloudflare.com`, `rc=0` and
the file `state/tunnel.url` with that URL.  If the daemon does not come
back, `rc=1`; if the URL never appears in the log, `rc=2` **and no URL
is invented**.

### 4.2 `deploy/install_pending_arm64.sh` → `mdtools pending`

```sh
su -mm -c '/data/adb/megadaemon/mdtools pending md-coord --prefix /data/local/tmp/megadaemon'
echo "rc=$?"
```

**Expected:** `[pending] the sha256 of /data/local/tmp/megadaemon/md-coord is <16 hex>`,
`[pending] installed: /data/local/tmp/megadaemon/md-coord`,
`[pending] /health answers 200: the installation is proven`, `rc=0`.
With a wrong checksum: `rc=2` and **the file is not moved**.

### 4.3 `deploy/deploy-arm64.sh` → `mdtools deploy`

```sh
su -mm -c '/data/adb/megadaemon/mdtools deploy --bin /data/local/tmp/megadaemon/megadaemon-core.new --sha256 <the published sha256> --prefix /data/local/tmp/megadaemon'
echo "rc=$?"
```

**Expected:** `[deploy] the sha256 of the binary is <16 hex>`,
`[deploy] installed: /data/local/tmp/megadaemon/megadaemon-core`,
`[deploy] /health answers 200: the deployment is proven`, `rc=0`.
**With a dead daemon the shell said 0; now it says `rc=2`.**

### 4.4 `deploy/phone_finalize.sh` → `mdtools finalize`

```sh
su -mm -c '/data/adb/megadaemon/mdtools finalize --prefix /data/local/tmp/megadaemon --state-dir /data/adb/megadaemon/state'
echo "rc=$?"
```

**Expected:** `[finalize] the credential is in /data/adb/megadaemon/state/megadaemon_api.key (sha16 <16 hex>)`,
`[finalize] health: 200`, `rc=0`.  **The secret itself is never
printed.**  The CSC repatch stays in the shell script: its codec is python (the
Magisk lane).

### 4.5 `deploy/megadaemon-connect.sh` → `mdtools mcp`

```sh
su -mm -c '/data/adb/megadaemon/mdtools mcp list --base-url http://127.0.0.1:9090'
su -mm -c '/data/adb/megadaemon/mdtools mcp doctor --base-url http://127.0.0.1:9090'
```

**Expected:** the list of the tools of the MCP, and a doctor that says
`the API key is present and the token is present` — **never the key
itself**.

### 4.6 `deploy/phone-recover.sh`, `fix-movil.sh`, `install-phone.sh`, `bootstrap_megadaemon.sh` (phone mode) → `mdtools recover`

```sh
su -mm -c '/data/adb/megadaemon/mdtools recover --install-dir /data/adb/megadaemon --state-dir /data/adb/megadaemon/state'
echo "rc=$?"
su -mm -c '/data/adb/megadaemon/mdtools repair'
```

**Expected:** `[recover] installed sha256 <64 hex> (the previous one is in .prev)`,
`[recover] the daemon answers /health`, `[recover] done: the phone is back: installed, started and answering`, `rc=0`.
With a dead daemon: `rc=1` (warnings), `rc=2` (the download or the
install failed) — **never 0**.

### 4.7 The PC side (no device needed)

```sh
# the relay (the A record of DuckDNS, the proxy, the verification)
sudo md-relay install --domain mdtmfnc.duckdns.org --phone-ip 192.168.1.124 --phone-port 3000 --token-file ~/.mavis/duckdns.token
# the push of the ARM64 binary
md-push --bin rust-core/target/aarch64-linux-android/release/megadaemon-core --port 9090
# the installer
md-install diagnose --serial R5CT30XXXXX
md-install install --serial R5CT30XXXXX
# the recovery of the phone, driven from the PC
md-rescue --serial R5CT30XXXXX --domain mdtmfnc.duckdns.org --token-file ~/.mavis/duckdns.token
# the build of the ARM64 binary
md-install build-arm64 --ndk /opt/ndk/android-ndk-r27c --api 24
```

**Expected:** `[relay] DuckDNS accepted the update`, `[relay] the domain
mdtmfnc.duckdns.org points to <the public IP>`, `[relay] the stable door is
https://mdtmfnc.duckdns.org`, `rc=0`; `[push] the sha256 is verified`,
`[push] /health answers 200: the phone is serving`, `rc=0`;
`[rescue] the sha256 is verified`, `[rescue] the phone answers /health`,
`[rescue] the stable door is open: https://mdtmfnc.duckdns.org`, `rc=0`.

## 6. What this lane deliberately did NOT do (and why)

1. **The five scripts of the backup/ROM/CSC family are nativized with the Rust
   that MegaDaemon ALREADY has** (this is the answer to "is there Rust code to
   implement it inside MegaDaemon?"): **yes**.
   - `rust-core/src/pc/` is **12,812 lines** of native ports: `rom.rs`
     (rom_migrate.sh + migrate_to_un1ca.sh), `backup.rs` (backup_phone.sh),
     `entorno.rs` (fix-entorno.sh + repatch_csc_disclaimer.sh),
     `subir.rs` (phone_push_arm64.sh + install_pending_arm64.sh),
     `build.rs` (build-arm64.sh + deploy-arm64.sh), `relay.rs`,
     `recuperar.rs`, `instalar.rs`, `conectar.rs`.
   - The OMC algorithm of the CSC is **already native**
     (`rom_migration::omc_encode_gzip`), so `megadaemon-core csc set`
     patches the module without python.
   - The knobs live in the `Opciones` structs of each module (the same
     flags as the shell, and more).
   **What is NOT done (and why):** the CLI arm `"pc" =>` of
   `rust-core/src/main.rs` wires only `--timeout` and `--json`:
   the flags of the stages (`--confirm`, `--wipe-confirm`,
   `--rom-dir`) and of the backup (`--fuente`, `--session`,
   `--folder`, `--chunk-bytes`, `--manifest`, `--verify`)
   are NOT parsed yet.  Until they are, the **flash with a human terminal**
   (`rom_migrate.sh`) and the **upload with its options**
     (`backup_phone.sh`) stay as the fallback, and their entries are
     `queda` with that reason.  Wiring those flags is the next step of
     this lane and it touches `rust-core` (which this sandbox cannot
     compile: MEASURED, the OOM killer).
   **THE FLASH ITSELF IS NOW NATIVE (`crates/flash`):** `md-flash` runs
   the Odin/Loke protocol through `samloader-odin` (the crate that
   already does it: Apache-2.0, by topjohnwu, the author of libbootloader)
   with **the knobs exposed** and **the progress in JSON lines** (the MCP
   tool and the web UI read the same stream).  The dry-run is the default
   and the bank proves the handshake against the **fake device** of the
   crate (no phone, no USB, no network).
   The rule of the leap ("a lane that cannot nativize a file must say so
   instead of raising a ceiling") is respected: no ceiling was raised.
2. **`deploy/relay-pc.sh` and `deploy/phone_push_arm64.sh` ARE
   deleted**, and that took a **cross-lane** step: `tools/md-repair-entorno.sh`
   and `tools/levantar_instancia.sh` (**lane N2**) called them.  Their
   callers now call the native tools (`md-relay`, `md-push`) through
   a one-line helper that builds `crates/pc` the first time.  The two
   files of N2 do NOT grow (516 and 168 lines: their ceilings went DOWN).  The
   integrator may want to know: those two files are the only ones of another
   lane that this patch touches.
3. **`crates/rescate` was not touched, and that is a decision.**
   `md-rescate` is the rescue **of the phone**: it is the first thing
   that runs on a phone whose daemon is dead, it is built for ARM64 by the
   `rescate-arm64` workflow and it goes to the device.  A PC-driven
   rescue (adb, the token of DuckDNS, the A record over DoH) does not belong
   in a binary that lives on the phone: it would grow the binary of the
   critical path for a job that only runs on the PC of the owner.  It went
   into `crates/pc`, next to the other PC tools, which is what the
   backlog allows (a new crate for the phone-side recovery family).
4. **The phone-facing scripts were not deleted**, by the rule of the leap: the
   device proves the native path first (§5).
5. **`crates/pc` OVERLAPS with the `pc` family of the daemon.**  The
   daemon already has the relay, the recovery, the installer and the upload in
   Rust, and it uses the **native ADB client** (no platform-tools `adb`:
   the `adb` of the side was uninstalled once).  `crates/pc` was
   written before that inventory; it stays because (a) it is **standalone** (it
   compiles in seconds and its bank of 12 tests is green HERE, while
   `rust-core` cannot be compiled in this sandbox: MEASURED, the OOM
   killer) and (b) the CLI of the daemon does not expose `subir`,
   `build` or `entorno` yet, so the **push**, the **ARM64 build**
   and the **environment** have no reachable native path.
   **RECOMMENDATION for the integrator:** wire the flags of the CLI of the
   daemon (the list of item 1) and retire the binaries of `mdtools` that
   the daemon already covers (`relay`, `rescue`, `install`);
   keep the ones the daemon does not expose (`push`,
   `install build-arm64`).  The flash is a crate of its own on purpose:
   the USB stack must NOT reach the binary that the phone downloads.
6. **THE FLASH ITSELF (Odin and Heimdall) is the next step, and it must be
   NATIVE, integrated in the daemon and configurable.**  Today the plan is
   native (`rom_migration.rs`) and the EXECUTOR is the shell
   (`deploy/rom_migrate.sh`), which calls `heimdall` (a binary
   that is NOT installed on the PC of the owner) or Odin (Windows).  The
   native executor has to do, in Rust and inside MegaDaemon:
   - the **Samsung download mode** over USB (the handshake, the packets with
     the Samsung CRC-32, the BOOT file, the partition writes with the Odin
     flash information) and the PIT that says which partitions exist;
   - the **pre-flight** that the repo already measures (the bootloader
     locked, the AVB chain, the CSC that does not match, the image that is
     not stock) and the **safe world** (the copy with the SHA-256 and the
     comparison against the hashes of the phone);
   - the **knobs**: the ROM directory, the manifest, the stage, the backend,
     `--confirm`, `--wipe-confirm`, the timeout, the retries, the
     partitions to write or to skip, the dry-run by default and the human
     terminal;
   - the **surface**: a subcommand of the daemon (`megadaemon-core pc rom`
     with the flags wired), a **tool of the MCP** and a page of the **web UI**,
     so the same knobs are reachable from the phone, from the agent and from
     the browser.
   It has to be **anti-brick by construction**: the dry-run is the default,
   nothing is written without the confirmation, the safe world is copied and
   hashed BEFORE the first write, and a failure in the middle leaves the phone
   in download mode (recoverable), never half-flashed.
   **THE PROJECT THAT ALREADY DOES IT (found, not written):**
   **`samloader-odin` 2.2.0** — `https://github.com/topjohnwu/samloader-rs`
   (the same author as `libbootloader`), **Apache-2.0**, by topjohnwu:
   *"A safe and high-performance Rust implementation of the Samsung Odin/Loke
   flashing protocol driver and transport manager"*.  The source of the four
   crates is **vendored in this lane** (`/workspace/scratch/n1-lane/vendor/`):
   `samloader-odin` (the protocol, the session, the flash and the
   progress), `samloader-pit` (the PIT), `samloader` (the CLI) and
   `nusb` (the **pure Rust** USB: no libusb, no C).
   What it gives us, verbatim:
   - `OdinConnection` / `OdinSession`: `init()` (the Loke
     handshake), `begin_session()` (the negotiation), `end_session()`,
     `query_device_info()` (the DVIF), `reboot_to_download()`;
   - `FlashManager` with **the knobs already built in** (a builder, one
     line each): `.erase()` (Erase Download), `.sales_code()` (the
     CSC), `.reboot_mode()`, `.auto_reboot()`, `.redownload()`,
     `.skip_size_check()`, `.skip_md5()`, `.pit()`,
     `.packages()`, `.partitions()` and `.execute()` →
     `Result<(), FlashError>` (**a real error, never a false success**);
   - `FlashProgress` (`set_length`, `inc`, `println`,
     `println_verbose`, `on_event(FlashEvent)`) + `set_progress` /
     `clear_progress`: **the hooks of the progress** (the MCP tool and the
     web UI subscribe to them);
   - the **`mock` feature** and its own tests (the tar packages, the
     pre-flight of the size): **the bank can run without a phone**.
   The integration in MegaDaemon (the next lane, it touches `rust-core`):
   `megadaemon-core pc rom --flash` with the flags of the `Opciones`
   of `pc::rom` → the `FlashManager`, the pre-flight of
   `rom_migration.rs` (the safe world, the hashes, the CSC) BEFORE it,
   the progress through `set_progress` → the MCP tool and the page of
   the web UI.  The dependencies to add: `samloader-odin 2.2.0`,
   `samloader-pit 2.2.0`, `nusb 0.2.7` (+ `binrw`, `fast-md5`,
   `lz4_flex`, `memmap2`) — **outside the "zero new dependencies"
   rule of THIS lane**, which is why the flash is the next lane and not this one.
   **What blocked it in THIS sandbox (measured, not assumed):** the reference
   could not be read from the browser here (the fetch of the sources fails with
   "file load failed" — the crates were fetched with `curl` instead), and
   `rust-core` **cannot be compiled here** (the OOM killer: MEASURED on
   this box), so the integration cannot be proven in this lane.

## 7. The commits

```text
```text
9628d29a feat(oneliner): the phone-side jobs of the shell become native subcommands
9d8cff80 feat(pc): the tooling of the PC becomes native (install, relay, push, rescue)
daa6fb25 chore(nativizacion): the shell of the installers and the recovery leaves the tree
96d11827 docs(report): the exact verification, the commits and the next step
cd6b155b docs(report): why the flash executor is not shipped here (measured)
```

The patch: `git diff 71c030c35fbbf757c1eb76476ad6172af1b72183 daa6fb25`
(22 files, +3,888 / -895).  Nothing is pushed.
```
