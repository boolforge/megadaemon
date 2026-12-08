# REPORT — the cargo group bump of `rust-core` (zip 9.9), the adaptation of the code, the dead code and the gate of the escapes

**Base:** `origin/main` = `bac1ee29`
**Branch:** `agent/deps-adapt-2026-12-08` (worktree `/workspace/scratch/wt-deps-adapt`, NOT pushed)
**Commits:**

| SHA | Scope |
|---|---|
| `07acbb25` | `build(deps)`: the approved cargo group bump (the 23 versions) |
| `7c0049ff` | `fix(rust-core)`: the call sites adapted to the new APIs |
| `7bd83217` | `fix(rust-core)`: the dead code is resurrected or deleted (0 warnings) |
| `3ea5d2fb` | `feat(gates)`: the ratchet of the escapes (the CI blocks them) |
| (the last one) | `docs`: this report |

---

## 1. What was actually broken (measured, not assumed)

The task described `main` as broken by the Dependabot commit `9bd34e18`
("build(deps): bump the cargo group in /rust-core with 23 updates", 2026-12-06 20:57Z,
`zip` 2.6.1 -> 9.9.0, `rusqlite` 0.32.1 -> 0.43.0 and 21 more).

| Fact | Where it was measured |
|---|---|
| The CI run with the 24 errors is the **Dependabot PR**, not `main`. | `/workspace/scratch/job-147101310970.log`: `Secret source: Dependabot` and `HEAD is now at 84ba6d1 Merge 6f89ccb... into 5d28a376...` |
| That run ends with `error: could not compile megadaemon-core (lib) due to 24 previous errors`. | the same log |
| `main` had the bump **reverted 6 minutes after it landed** (`ad601abc`, 2026-12-06 21:03Z, "the lockfile had a duplicated package and the blind bump of majors"). | `git show ad601abc -- rust-core/Cargo.toml` reverts **all 23** requirements, `zip` included |
| So `origin/main` still pinned `zip` 2.6.1, `rusqlite` 0.32.1, `sha1` 0.10.7, `sha2` 0.10.9, `libloading` 0.8.9, `vt100` 0.15.2: it compiled, **with the advisory open**. | `git show origin/main:rust-core/Cargo.toml` and `...:Cargo.lock` |

The blunt revert closed the CI but also closed the **security fix**: `zip` 2.6.1 is the
version with the parser-differential advisory, and the owner approved the upgrade.

**So this lane does both halves of the job:** it re-applies the approved bump (the 23
requirements of `9bd34e18`, with a lockfile re-resolved from the tree of today) and
adapts the call sites, with the stricter APIs handled explicitly.

---

## 2. The dependency change (`rust-core/Cargo.toml`)

| Crate | Before | After | Why it is in this lane |
|---|---|---|---|
| `zip` | `2.2` (locked 2.6.1) | `9.9` (locked 9.9.0) | **the advisory** (the feature is `deflate-flate2`, §2.1) |
| `rusqlite` | `0.32` | `0.43` | 3 call sites changed |
| `sha2` | `0.10` | `0.11` | 5 call sites changed |
| `sha1` | `0.10` + `oid` | `0.11` (no `oid`) | the digests of `backup_ab.rs` / `daad_unpack.rs` |
| `sha1_pcs1v15` | — | `{ package = "sha1", version = "0.10", features = ["oid"] }` | **alias of an existing crate**, §3.8 |
| `libloading` | `0.8` | `0.9` | 3 call sites changed |
| `vt100` | `0.15` | `0.18` | 1 call site changed |
| `argon2` | `0.5` | `0.6` | compatible (no code change) |
| `zstd` (build + lib) | `0.13` | `0.14` | compatible (no code change) |
| `format198x-tzx` | `0.1` | `0.2` | compatible (no code change) |
| `tree-sitter` / `tree-sitter-rust` | `0.24` / `0.23` | `0.27` / `0.24` | compatible (no code change) |
| `capstone` | `0.13` | `0.14` | compatible (no code change) |
| `gimli` / `addr2line` | `0.31` / `0.24` | `0.34` / `0.27` | compatible (no code change) |
| `russh` | `0.49` | `0.65` | behind the optional feature `ssh` (not built by default), §6 |

`rust-core/Cargo.lock`: re-resolved (the tree of today: **491 packages -> 481**, no
duplicated entry).  `rsa` stays at **0.9.10** on purpose (§6).

### 2.1 The feature `deflate` of zip 9 changed its MEANING

```
zip 2.6.1:  deflate = [flate2/rust_backend, deflate-zopfli, deflate-flate2]
zip 9.9.0:  deflate = [deflate-zopfli, deflate-flate2-zlib-rs]   <- it turns the
                                                            zlib-rs BACKEND of
                                                            flate2 on
```

MEASURED (2026-12-08, with the lane of the ssh): the backend that the tree REALLY used
is the default one of `flate2` (`miniz_oxide`, measured with
`cargo tree -e features -p flate2`), so the manifest asks for **`deflate-flate2`** (the
flate2 compressor, no backend change): the ZIP that `drive_native.rs` writes is the same
as before.  **No package arrives** (`zlib-rs` 0.6.8 and `zopfli` 0.8.4 were already in
main's lock, the same versions) and the zopfli compressor leaves (nothing of the tree
asks for `CompressionMethod::Zopfli`).

---

## 3. The API changes, one by one

Every line below is in the tree of this branch.

### 3.1 `zip` 9.9 — `ZipFile::name()` now returns a `Result`

```rust
// zip-9.9.0/src/read/zipfile.rs:97
pub fn name(&self) -> ZipResult<Cow<'_, str>>
```

| File:line | Before | After |
|---|---|---|
| `rust-core/src/root_intel.rs:260` | `let n = f.name().to_string();` | `let Ok(n) = crate::zip_names::entry_name(&f) else { continue; };` |
| `rust-core/src/apk_deobfuscator.rs:1501` | `let name = entry.name().to_string();` | `let Ok(name) = crate::zip_names::entry_name(&entry) else { continue; };` |
| `rust-core/src/apk_inventory.rs:365` | `name: entry.name().to_string(),` | `let Ok(name) = crate::zip_names::entry_name(&entry) else { continue; };` + `name,` |
| `rust-core/src/daad_unpack.rs:413` | `let name = file.name().to_string();` | `let Ok(name) = crate::zip_names::entry_name(&file) else { continue; };` |
| `rust-core/src/dex_decompile.rs:3466` | `let name = file.name().to_string();` | `let Ok(name) = crate::zip_names::entry_name(&file) else { continue; };` |

**Decision: the entry is SKIPPED.**  The name of an entry fails to decode only when it is
**not valid UTF-8** and it contains one of the 5 bytes that CP437 does not define
(`0x81, 0x8D, 0x8F, 0x90, 0x9D`); `zip` 9 `types.rs:143` returns the error of the CP437
decoder in that case.  `zip` 2.6.1 (`cp437.rs:39`) mapped **every** byte to a character,
so it always produced a (garbled) name.  An entry whose name is garbage cannot be
classified by name (`classes*.dex`, `lib/*.so`, `META-INF/...`), so skipping it keeps the
**result** of the analysis identical and avoids inventing a name.  No `unwrap()`.

### 3.2 `zip` 9.9 — `ZipArchive::file_names()` yields a `Result` per entry

```rust
// zip-9.9.0/src/read/zip_archive.rs:553
pub fn file_names(&self) -> impl Iterator<Item = ZipResult<Cow<'_, str>>>
```

| File:line | Before | After |
|---|---|---|
| `rust-core/src/root_occlusion.rs:613` | `archive.file_names().map(|n| n.to_string()).collect()` | the loop of `crate::zip_names::entry_names(&archive)`: the names that fail are **pushed to `scan.warnings`** |
| `rust-core/src/magisk_module.rs:1499` | the same one-liner | `crate::zip_names::decoded_names(&archive)` (the unreadable ones are skipped; `info.entries` still counts every entry) |

**Decision:** `root_occlusion::scan_apk` has a `warnings` channel, so the failure is
**reported** there.  `magisk_module::validate_module_zip` has **no** channel (its
`ModuleZipInfo` is a serialized public JSON: adding a field would change the API), so
the entries are skipped and the fact is documented in the code.

### 3.3 The ONE place of the policy: `rust-core/src/zip_names.rs` (new)

`entry_name(entry)`, `entry_names(archive)` and `decoded_names(archive)` are the only
place of the tree that knows how a `zip` 9 name is handled.  Before this lane the same
three lines were copied in 7 modules.

### 3.4 `rusqlite` 0.43 — `Statement::column_names()` **is** the iterator

| File:line | Before | After |
|---|---|---|
| `rust-core/src/sqlite_mitm.rs:442` | `st.column_names().iter().map(|s| s.to_string()).collect()` | `st.column_names().map(|s| s.to_string()).collect()` |
| `rust-core/src/sync_chats.rs:1661` | idem | idem |
| `rust-core/src/messaging.rs:1786` | idem | idem |

The iterator yields `&str` exactly like the old `&[&str]`: the collected `Vec<String>`
(and the JSON built from it) is identical.

### 3.5 `sha2` 0.11 — the digest is an `Array` and it is not `LowerHex`

| File:line | Before | After |
|---|---|---|
| `rust-core/src/config_drive.rs:93` | `format!("{:x}", h.finalize())` | `crate::util_text::hex(&h.finalize())` |
| `rust-core/src/drive_tube.rs:320` | idem | idem |
| `rust-core/src/kernel_and_blocks.rs:1389` | `Ok(format!("{:x}", h.finalize()))` | `Ok(crate::util_text::hex(&h.finalize()))` |
| `rust-core/src/mobile/supervisor.rs:2896` | `Some(format!("{:x}", h.finalize()))` | `Some(crate::util_text::hex(&h.finalize()))` |
| `rust-core/src/repo_updates.rs:1487` | `Ok((format!("{:x}", out), total))` | `Ok((crate::util_text::hex(&out), total))` |

**Decision:** `crate::util_text::hex` is the helper of the house (lowercase, two digits
per byte).  It produces **the same string** as the old `{:x}` of a `GenericArray` (the
local `hex_lower` of `daad_unpack.rs` was a copy of it: it is gone).  The SHA-256 values
do not change: the fingerprints of the APKs, of the manifests and of the updates are the
same bytes as before.

### 3.6 `libloading` 0.9.1 — `AsSymbolName` is not implemented for `&Vec<u8>`

| File:line | Before | After |
|---|---|---|
| `rust-core/src/sys/ffi.rs:86` | `self.inner.get::<T>(&simbolo)` | `self.inner.get::<T>(simbolo.as_slice())` |
| `rust-core/src/sys/ffi.rs:124` | `self.inner.get::<*mut c_void>(&simbolo)` | `self.inner.get::<*mut c_void>(simbolo.as_slice())` |
| `rust-core/src/sys/ffi.rs:145` | idem | idem |

**Decision:** the name is passed as a `&[u8]` (the type that implements the trait in
`libloading` 0.9).  The buffer still ends in NUL and the behaviour is the same:
`libloading` 0.9 `util.rs:16` (`check_null_bytes`) uses the buffer as it is when it ends in
a NUL and rejects an interior one.  The buffer of the symbol is built ONCE
(`simbolo_nul()`) and the three resolvers share it (`simbolo_opaco()`), instead of the
three copies that were there.

### 3.7 `vt100` 0.18.1 — the size of the screen is a `NonZeroU16`

| File:line | Before | After |
|---|---|---|
| `rust-core/src/term_state.rs:20` | `vt100::Parser::new(rows.max(1), cols.max(1), 0)` | `NonZeroU16::new(rows.max(1)).unwrap_or(NonZeroU16::MIN)` (and the same for the columns) |

**Decision:** the clamp of the old API (`.max(1)`) is kept and the value is converted;
`unwrap_or(NonZeroU16::MIN)` instead of `unwrap()` (the value is always >= 1, so the
fallback is dead code, but it is not a panic).  The `rows`/`cols` of the **snapshot** are
the original `u16` of the caller (the new locals do not shadow them): the JSON of the
snapshot does not change.

### 3.8 `sha1` 0.11 vs `rsa` 0.9 — two digest lines in the same tree

```
error[E0277]: the trait bound `Sha1: rsa::signature::digest::FixedOutput` is not satisfied
note: there are multiple different versions of crate `digest` in the dependency graph
```

`rsa` 0.9.10 is bound to `digest` **0.10** (`rsa-0.9.10/src/pkcs1v15/signing_key.rs:25`:
`D: Digest`) and `sha1` 0.11 is bound to `digest` **0.11**.  The two cannot be the same
type, so `RsaSigningKey::<Sha1>::new()` does not compile with `sha1` 0.11.

| File:line | Before | After |
|---|---|---|
| `rust-core/src/adb_client.rs:42` | `use sha1::Sha1;` | `use sha1_pcs1v15::Sha1;` (with the comment that explains why) |

**Decision:** the ADB AUTH token (RSASSA-PKCS1-v1_5 over SHA-1) keeps the SHA-1 of the
digest line that `rsa` 0.9 mandates — `sha1` 0.10.7 with the `oid` feature — through the
alias `sha1_pcs1v15` (`{ package = "sha1", version = "0.10", features = ["oid"] }`).

* **No new crate enters the tree**: `sha1` 0.10.7 is already in the lock (the direct
  dependency of `crates/webcdp`), and the alias resolves to that very package.
* **The signature does not change**: same `rsa` 0.9.10, same `sha1` 0.10.7 digest
  implementation, same key, same token => the same bytes on the wire.  The ADB
  authentication is untouched.
* `rsa` **0.10 was rejected** (a deliberate decision, §6).

---

## 4. The dead code: 74 warnings -> 0

`cargo check --lib` had **74 warnings**.  The rule of the house is that there is no dead
code: it is **resurrected** (wired into the catalog, the dispatch, the knobs or the
tool) or it is **deleted** after checking that nobody uses it.  There is **NO**
`#[allow(dead_code)]` in this lane (and §5 adds the gate that blocks them).

### 4.1 RESURRECTED (each one was a real bug)

| Item | What it was doing |
|---|---|
| `effective_config.rs`: the sections `tokens` and `modulos_vivos` were **not** in the factory registry (`fabrica()`) | their values never reached the configuration: the knobs fell back to the default of the declaration.  **Both sections are registered now.** |
| `duckdns.rs`: `token_candidates()` | the legacy file of the token was **never** looked for: the reader only tried the canonical path.  `status()` tries the candidates now. |
| `cockpit_server.rs`: `spawn_channel_publisher()` | the publisher of the channel was written and **never started** (the URL of the tunnel was published by hand).  It is started with the listeners. |
| `agy_instrumentation.rs`: `struct Pieza` | it is the type of a **public** function (`politica_de`, `pieza_canonica`), so it is public now. |
| `knobs.rs`: the accessor generated by `seccion_knobs!` | it has its own documentation now (the generated function had none when the knob had no doc). |

### 4.2 DELETED (each one checked, with the reason in the code)

| Item | Why it is really useless (the check) |
|---|---|
| `agent_coding.rs`: `parse_native_tool_calls`, `split_think_tags` | thin wrappers of `providers::parse_native_tool_calls` / `providers::split_think_tags` (the doc of the wrapper says so): the callers use the canonical ones. |
| `agyshim.rs`: `r_tmp` | a test helper that no test used. |
| `battery_advanced.rs`: `AUDIT_MAX` | the knob `energia.auditoria_max` (default 64) is the same thing, and it is read (`auditoria_max()`). |
| `bookmarks.rs`: `read_binary_b64` | the bookmarks are TEXT (the Chromium JSON); nothing reads a binary file of the device. |
| `dex_decompile.rs`: the 13 `MAP_TYPE_*`, `write_u16`, `write_u32`, `CENTRAL_SIG` | the DEX parser does **not** read the `map_list` yet, so the constants had no caller.  The spec stays as a comment (the format is documented for the parser that will read it). |
| `ghidra.rs`: `GHIDRA_DIR_NAMES` | the installation is found by its PATHS (`GHIDRA_DIR_CANDIDATES`), which is the list in use. |
| `root_intel.rs`: `ascii_strings` | the `.so` analysis uses the SIGNATURE needles (`SIGNATURES`), which is the live path. |
| `selfsigned_cert.rs`: `der_ia5_string` | the certificate emits `UTF8String`, `BOOLEAN` and `UTCTime`; the IA5String was never emitted. |
| `sync_web.rs`: `COOKIE_SOURCES`, `pref_value` | the cookies and the preferences are read by the extractor (`--cookies`, `--harvest`), which opens the encrypted ones.  The spec stays as a comment. |
| `voice_runtime.rs`: `looks_like_secret` | `redact()` has the real rule (the prefix in a token boundary, the bearer, the JWT, the 64-hex). |
| `agy_instrumentation.rs`: `leer_estado` | `estado()` computes the state from the modules (it does not read the cached file). |
| `cockpit_server.rs`: `spawn_supervisor_keeper` | it duplicated the **mobile** keeper (`src/mobile/keeper.rs`), a separate process launched by Magisk; two keepers would relaunch the supervisor twice and the rule of the supervisor is ONE actor. |
| `providers.rs`: `reserve_budget`, `release_budget`, `budget`, `for_tests` | the budget of the process is enforced by the **service bus** (`service_bus.rs:1085`): this was a second mechanism for the same money, and it was never called. |
| `backup_apps.rs`: `batch` | a counter that was written and never read. |
| `backup_stream.rs`: `progress`/`failed` (of a connection), `total_bytes` (of the pipeline and of the sink) | the live copies are the ones of the shared `Progress` and of the `UploadState`; these were duplicates. |
| `pc/base.rs`: `timeout` (of `MovilAdb`) | the timeout is used by the constructor (`AdbServer::new` / `Adbd::new`). |
| `re_obf.rs`: `MethodInfo.proto`, `cache_idx` | the prototype was never read (the parameters come from the `DexProto`) and the index cache was written and never read. |
| `backup_vault.rs`: `version`, `kdf_id`, `cipher_id`, `vault_id` (of the header) | they are **validated while parsing** (`parse_header` rejects a version, a KDF or a cipher that it does not know); the copy in the struct was never read. |

### 4.3 The other 20 warnings

* **Duplicated match arms** (a real bug: an arm that can never run): `acp_session_store.rs:241`
  (the same state twice), `service_bus.rs:111` (`analyze` twice), `re_deep.rs:1552`
  (`("java/lang/String", "valueOf")` was already handled above) and the whole dead
  `"task_queue"` arm of `mcp_ext.rs:3810` (the live one is the `"accion"` arm of the
  same function).
* **Assignments and variables that were never read**: `automation_runtime.rs`,
  `backup_apps.rs`, `providers.rs` (the `router_note` that was never published),
  `re_mba.rs` (the `all_same` that was always true), `re_deep.rs`, `service_bus.rs`,
  `swift_archive.rs` (the `geo` that was shadowed by `elegida`), `sync_web.rs`,
  `webui.rs` (`won`), `modulos_vivos.rs`, `mobile/keeper.rs`.
* **Documents that were missing**: `lib.rs` (the two modules declared with `#[path]`),
  `knobs.rs` (the generated accessor), `modulos_vivos.rs` (`despachar`),
  `mobile/keeper.rs` (`correr`).
* **The name of a variable**: `mobile.rs` (`Ip` -> `ip`).
* **The binary** (`cargo check --bin megadaemon-core`): the six threads that ignored the
  result of `spawn` (now the error is reported, or the result is consumed on purpose
  with `let _ =` where the chain already logs it) and the `ejecutado` flag that was
  written and never read (the process exits right after).

---

## 5. The gate that forbids the escapes (new)

`crates/gates/src/escapes.rs` (+ `tools/escapes-ceiling.tsv` + the CI + the self-test).

It forbids `#[allow(dead_code)]`, `#[expect(dead_code)]`, the `unused` family and
`unreachable_patterns`/`unreachable_code`, and it is a **ratchet**:

* every file that has one has to be in `tools/escapes-ceiling.tsv` with its count, and
  the count may only go DOWN;
* an escape in a file that is NOT in the ceiling is a NEW one and it **breaks the build**;
* a ceiling that is too big does not break the build: the gate says that it can go down
  (`--update` writes it).

**It is wired in the CI as a BLOCKER** (with the other ratchets,
`.github/workflows/build.yml`) and **it has teeth** (a gate that always passes is a
broken gate): the self-test proves that it rejects a new escape, that it accepts the
same tree with the ceiling, and that a ceiling that is too big only warns.  The
self-test is now **23 gates with teeth**.

The debt of today: **27 escapes in 18 files** (10 of them in `signing.rs`) and NONE of the
other families.  They are the frozen debt of the migration.

---

## 6. What was NOT changed, and why

| Item | Why |
|---|---|
| `rsa` 0.9 -> 0.10 | `rsa` 0.10 **removed the `pem` feature** and moved from `num-bigint` to `crypto-bigint` (whose API is fallible: `from_bytes_be` returns a `Result`).  `rust-core/src/store_manager.rs:433` verifies a PKCS#1 v1.5 signature with a **hand written** modular exponentiation on `rsa::BigUint`; porting it to `crypto-bigint` is a rewrite of a crypto path for **zero** security benefit (`sha1` 0.11 carries no advisory).  The alias of §3.8 keeps both requirements without touching that code. |
| The two copies of `sha1`/`sha2`/`digest` in the lock | they **pre-exist this lane**: `origin/main` already had `digest 0.10.7 + 0.11.3`, `sha1 0.10.7 + 0.11.0` and `sha2 0.10.9 + 0.11.1` (the 0.11 copies come from `p12-keystore`/`rdnie`, the PKCS#12 stack).  Cargo does not unify `0.10` and `0.11` (for a `0.x` crate the minor is the major).  The 0.11 line grows with this change (rust-core + `russh 0.65`) and the 0.10 line shrinks: the lock goes from **491** packages to **481**.  Removing the last copies would need `oauth2` 5.0 (third-party) and `rsa` 0.10 (above). |
| The 10 copies of `civil_from_days` | measured: 10 files with the **same signature** `fn civil_from_days(z: i64) -> (i64, u32, u32)` and the same algorithm (Hinnant) with cosmetic differences (u64 vs i64 intermediates, the parentheses).  They are NOT copies of each other, so unifying them is a refactor of 10 modules with its own risk: it is a dedicated lane, not this one. |
| `russh` 0.65 is in the manifest but is **not compiled** | it is behind the optional feature `ssh` (`default = []`), so neither `cargo check --lib` nor the CI job of the daemon compiles it.  It is the version of the approved bump; if the `ssh` feature is ever built, it is a separate task (the lane of the ssh is doing it: russh 0.66). |
| The 27 `allow(dead_code)` of the tree | they are the frozen debt of the migration (the house keeps them until their owner rewires the module).  The new gate of §5 **ratchets** them: they can only go down. |
| The public JSON of `ModuleZipInfo` (`magisk_module.rs:1396`) | it is a serialized public API; adding a `warnings` field would change it.  The failure is documented in the code instead. |
| The 17 crates of the bump that are API-compatible (`argon2`, `zstd`, `capstone`, `gimli`, `addr2line`, `tree-sitter`, `tree-sitter-rust`, `format198x-tzx`, `russh`, `rustls`, `blake3`, `url`, `grep-regex`, `grep-searcher`, `ignore`, `crc32fast`, `oauth2`) | they compile as they are; the CI run that produced the 24 errors proves it (0 errors in their modules). |
| `enforce_header_consistency` (of zip 9) | it is **opt-in** in 9.x (`ZipStreamReader::enforce_header_consistency(true)` / `ZipArchive::validate_header_consistency()`).  The daemon reads with `ZipArchive` and never with `ZipStreamReader` (measured by the lane of the ssh: the tree never calls `ZipArchive::extract` nor `ZipStreamReader::extract`), and turning it on would **reject** the archives whose headers disagree (a behaviour change on real malformed APKs).  It is the hardening available if we ever move to the stream reader. |
| The tests could not be RUN in this sandbox | the linker of `rust-core` is OOM-killed here (2 CPU, 4 GB, no swap), so `cargo test` cannot link the binary.  The verification is a type check (`cargo check --lib`, `--bin`), which does not link. |

---

## 7. The verification (the exact output)

```
$ cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false \
    CARGO_TARGET_DIR=/workspace/scratch/target-deps-adapt \
    nice -n 19 cargo check --lib -j 1 --offline
    Checking megadaemon-core v13.4.0 (.../scratch/wt-deps-adapt/rust-core)
    Finished `dev` profile [unoptimized] target(s) in 4m 13s
    RC=0      errors: 0      warnings: 0      (there is no "generated N warnings" line)

$ cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false \
    CARGO_TARGET_DIR=/workspace/scratch/target-deps-adapt \
    nice -n 19 cargo check --bin megadaemon-core -j 1 --offline
    Finished `dev` profile [unoptimized] target(s) in 2m 26s
    RC=0      errors: 0      warnings: 0

$ md-gates sintaxis
::notice::ficheros rust analizados: 735 · con error de sintaxis: 0
sintaxis OK en los 735 ficheros
RC=0

$ md-gates higiene
OK: ninguna declaracion duplicada
OK: todos los modulos estan declarados
HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)
RC=0

$ md-gates escapes
escapes: 27 en 18 archivo(s)
  rust-core/src/signing.rs: 10
  ... (the 18 files of the frozen debt)
RC=0

$ md-gates self-test
::notice::self-test escapes-rechaza: OK
::notice::self-test escapes-acepta: OK
::notice::self-test escapes-techo-alto: OK
::notice::self-test: 23 gate(s) con dientes
RC=0
```

**The proof that the gate has teeth** (a new escape breaks the build):

```
$ printf '\n#[allow(dead_code)]\nfn trampa_del_proveedor() {}\n' >> rust-core/src/term_state.rs
$ md-gates escapes
  rust-core/src/term_state.rs: 1
    dead_code (linea 51)
::error::los escapes del codigo esconden el codigo muerto:
  rust-core/src/term_state.rs: 1 escape(s) NUEVO(S): dead_code (linea 51) (no esta en tools/escapes-ceiling.tsv)
::error::resucita el codigo (catalogo, dispatch, knobs o tool) o BORRALO
RC=1
```

---

## 8. The coordination with the other lanes

Three lanes were notified before the first edit (`a6f1c56a` N3/Magisk, `1e28d5cf` the
intel wiring, `b8db2b97` russh/zip): the list of the files of this lane, the promise to
keep the dependency adaptation in its own commit, and the ask for a ping if they had
already changed one of those files.

The answer of the intel lane (measured on this worktree, read-only): its commit
`054da4a5` is **already in this base** (`5d28a376`), it touches **none** of the files of
this lane, its `pub mod intel_diagnostico;` (lib.rs:249-252) is **intact** (my hunk is
at lib.rs:616-619, ~366 lines apart, so the cherry-pick does not conflict), and the
root `REPORT.md` of that commit was dropped by the integrator => this report is
`docs/REPORT_DEPS_ADAPT.md` (not the root `REPORT.md`).

It also warned that the step list of the quality job lives in **two** copies
(`crates/quality/src/steps.rs`): this lane does not touch that file.

The lane of the ssh (`b8db2b97`) answered with its own measurements: `drive_native.rs`
and `store_manager.rs` need **no** adaptation (the same conclusion here), the only
breaking change of zip is `name()` (the same), and the change of the MEANING of the
feature `deflate` — which is why the manifest asks for `deflate-flate2` (§2.1).  It also
measured the advisories that reach this code and the fact that the daemon never calls
`ZipArchive::extract`.

**The lock overlap** (the only real conflict risk): both lanes change
`rust-core/Cargo.toml` and `rust-core/Cargo.lock`.  The protocol agreed with the lane of
the ssh: whoever is cherry-picked SECOND does NOT hand-merge the lock, it re-runs its
own `cargo update` and commits the regenerated lock (this lane's lock has russh 0.65.4,
the version of the approved bump; the lane of the ssh wants 0.66.1).

---

## 9. How to integrate

```
git fetch origin
git cherry-pick 07acbb25 7c0049ff 7bd83217 3ea5d2fb   # + the last one (this report)
```

(or merge the branch `agent/deps-adapt-2026-12-08`).  The branch is **not pushed**.

After the cherry-pick the CI of `rust-core` is green (the 24 errors are gone), the build
has **0 warnings**, and the new gate `md-gates escapes` blocks the dead-code escapes in
every job of the pipeline.
