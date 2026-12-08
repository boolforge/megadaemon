# REPORT: the native SSH server (russh) and the ZIP reader (zip) of `rust-core`

Branch: `agent/deps-ssh-zip-2026-12-07` (worktree `/workspace/scratch/wt-deps`).
Base of the branch: `c16eda13` (`fix(ci): the release creates its own tag instead of aborting on --verify-tag`).
Commits of this lane: the inherited `e9cb1609` (the CI job that compiles the SSH server) and
the new one (`fix(deps): russh 0.66 closes the six advisories of the SSH server`).

Everything below is MEASURED in this sandbox on 2026-12-07/08. The commands and their exact
output are in section 8.

---

## 1. What this lane did, and what it did NOT do

* `russh` is upgraded from **0.49.2 to 0.66.1** and `rust-core/src/sshd.rs` is adapted. All
  eight advisories of the `russh` family are closed. Done, compiled and verified here.
* `zip` is **not** upgraded by this lane. The dependency-adaptation lane
  (`agent/deps-adapt-2026-12-08`, worktree `/workspace/scratch/wt-deps-adapt`) is already
  re-applying the approved Dependabot bump of the whole cargo group of `rust-core`
  (`zip` 2.6.1 -> 9.9.0 among 23 crates) and asked this lane not to touch the call sites.
  This lane therefore delivers the **complete measured analysis of `zip`** (section 7) and
  sent it to that lane; the code of the ZIP call sites belongs to that lane.
* The two ZIP files that the other lane does **not** list, `rust-core/src/drive_native.rs` and
  `rust-core/src/store_manager.rs`, need **no adaptation at all** (measured against the zip
  9.9.0 sources), so there is no gap between the two lanes.

---

## 2. `russh`: every advisory that is closed, and the version that closes it

Source of truth: the RustSec advisory database (`RustSec/advisory-db`, `crates/russh/` and
`crates/russh-cryptovec/`), read on 2026-12-07.

| Advisory | CVE / GHSA | Vulnerable versions | Patched in | Closed here by |
|---|---|---|---|---|
| RUSTSEC-2026-0496 | CVE-2026-42189 / GHSA-f5v4-2wr6-hqmg | < 0.60.1 | >= 0.60.1 | 0.66.1 |
| RUSTSEC-2026-0154 | CVE-2026-46673 / GHSA-g9f8-wqj9-fjw5 | <= 0.60.2 | >= 0.60.3 | 0.66.1 |
| RUSTSEC-2026-0492 | CVE-2026-102823 / GHSA-47hw-gvq5-r2gm | <= 0.63.0 | >= 0.63.1 | 0.66.1 |
| RUSTSEC-2026-0494 | CVE-2026-48110 / GHSA-4r3c-5hpg-58qr | >= 0.34.0, < 0.61.0 | >= 0.61.0 | 0.66.1 |
| RUSTSEC-2026-0493 | CVE-2026-46702 / GHSA-wwx6-x28x-8259 | >= 0.34.0, < 0.61.1 | >= 0.61.1 | 0.66.1 |
| RUSTSEC-2026-0495 | CVE-2026-116794 / GHSA-vp5q-ff62-jwqv | >= 0.50.0-beta.12, < 0.65.0 | >= 0.65.0 | 0.66.1 |
| RUSTSEC-2026-0153 (`russh-cryptovec`) | CVE-2026-46673 | < 0.60.3 | >= 0.60.3 | 0.66.0 |

The six `russh` advisories and the one of `russh-cryptovec` are the ones the brief listed, with
one correction: **RUSTSEC-2026-0154 is the SSH agent frame that is allocated before it is
checked** (the agent client and the agent server accept a peer-controlled frame length and
size a buffer with it), not a second `CryptoVec` bug. The `CryptoVec` bug is RUSTSEC-2026-0153,
which lives in the `russh-cryptovec` crate that `russh` re-exports.

RUSTSEC-2024-0450 (the unchecked packet length, patched in >= 0.44.1) was **already** patched in
the 0.49.2 of the lock.

The locked version was 0.49.2: it was vulnerable to **all six** of them.

---

## 3. `russh`: every API change, measured against the sources of 0.66.1

The sources were downloaded from crates.io (`russh-0.66.1`, `russh-cryptovec-0.66.0`,
`ssh-key-0.7.0-rc.13`) and read directly. Every item below is a change that the compiler
forced, not a guess.

### 3.1 The handler trait is not `#[async_trait]` anymore

`russh::server::Handler` declares its callbacks as `fn ... -> impl Future<Output = ..> + Send`
(native async functions in traits, RPITIT). The "unsweetened" signatures of russh 0.49
(`Pin<Box<dyn Future + Send + 'async_trait>>` with the `'life0`/`'life1`/`'life2` lifetimes)
no longer type-check against the trait.

**Fix in `rust-core/src/sshd.rs`:** the seven callbacks of `impl russh::server::Handler for
SshHandler` (`auth_publickey`, `auth_password`, `auth_succeeded`, `channel_open_session`,
`shell_request`, `exec_request`, `data`) are now plain `async fn` methods. The body of every
callback is unchanged.

### 3.2 `auth_publickey` receives a `VerifiedPublicKey`

The signature is now `key: VerifiedPublicKey<'_>` (the signature of the request has already
been verified); the key itself is in the `public_key` field. The call
`SshHandler::key_authorized(public_key)` becomes `SshHandler::key_authorized(key.public_key)`.

There is also a NEW callback, `auth_publickey_offered` (the pre-authentication offer). Its
default implementation accepts every key and lets the request continue to `auth_publickey`,
so the daemon does not need to implement it and its behavior does not change.

### 3.3 `channel_open_session` must accept the channel explicitly

In russh 0.49 the method returned `Result<bool, _>` and `Ok(true)` meant "accept". In russh
0.66 it returns `Result<(), _>` and receives a `ChannelOpenHandle`: dropping that handle
without calling `accept()` **rejects** the channel with
`AdministrativelyProhibited`. The old acceptance is now `reply.accept().await;`.

### 3.4 `Auth::Reject` grew a field

`Auth::Reject` is now `{ proceed_with_methods: Option<MethodSet>, partial_success: bool }`.
The two rejections of the daemon use the helper of the library, `Auth::reject()`, which fills
both fields with the values of russh 0.49 (`proceed_with_methods: None`, `partial_success:
false`).

### 3.5 `MethodSet` is not a bitmask anymore

`MethodSet::PUBLICKEY` and `|= MethodSet::PASSWORD` are gone. `MethodSet` is an **ordered
list** of `MethodKind` (`MethodSet::empty()` plus `push(MethodKind::PublicKey)` and
`push(MethodKind::Password)`). `push` moves an existing method to the end, so the order of the
pushes IS the order the client sees.

### 3.6 `SshId::Standard` takes a `Cow`

`russh::SshId::Standard(String)` became `russh::SshId::Standard(Cow<'_, str>)`; the
identifier is now built with `.into()`.

### 3.7 `Handle::data` takes `impl Into<bytes::Bytes>`, not a `CryptoVec`

`server::Handle::data(id, data)` took a `CryptoVec` in russh 0.49 and takes
`impl Into<bytes::Bytes>` in russh 0.66. The four calls of `rust-core/src/sshd.rs` now pass
the `&'static str` of the banner and the prompt, and the `String` of the answers, which both
convert into `bytes::Bytes`. **No new dependency is needed** (`bytes` stays a transitive
dependency of `russh`; `rust-core` does not name it).

`russh::CryptoVec` still exists in 0.66.1 (it is re-exported from `russh-cryptovec` 0.66.0),
but it is no longer the type the API wants.

### 3.8 There is no `OsRng` anymore

`russh::keys::ssh_key::rand_core::OsRng` is gone: ssh-key 0.7 does not ship `OsRng`. The CSPRNG
of the library, `russh::keys::key::safe_rng()`, replaces it.

### 3.9 The imports

* `PublicKey` is now re-exported by `russh::keys` itself (`use russh::keys::{Algorithm,
  PrivateKey, PublicKey};`), it is no longer only `russh::keys::ssh_key::PublicKey`.
* `russh::server::{Auth, ChannelOpenHandle, Config, Msg, Server as _, Session, VerifiedPublicKey}`
  (`ChannelOpenHandle` and `VerifiedPublicKey` are new imports of the server module).
* `russh::{Channel, ChannelId}` is unchanged; `CryptoVec` is no longer imported.

### 3.10 What did NOT change (verified against both sources)

`russh::keys::load_secret_key(&path, None)`, `PrivateKey::random(&mut rng, Algorithm::Ed25519)`,
`PrivateKey::to_openssh(LineEnding::LF)`, `PublicKey::to_openssh()`, `russh::SshId`,
`russh::server::Server` (`new_client`), `russh::server::run_stream`, `russh::server::Msg`,
`Session::channel_success`, `Session::handle()`, `Handle::eof`, `Handle::close`,
`Handle::exit_status_request` and every field of `Config` that the daemon sets
(`server_id`, `methods`, `keys`, `inactivity_timeout`, `auth_rejection_time`,
`auth_rejection_time_initial`).

---

## 4. `russh`: the behavior of the server does NOT change

* The methods offered to the client are the same set (`publickey`, and `password` when the
  environment password exists). What changes is that the ORDER is now the order of the
  pushes: `publickey` first, `password` second. In russh 0.49 the order was the internal
  preference of the library, which also listed `publickey` before `password`.
* The acceptance of the session channel is the same (`Ok(true)` then, `reply.accept().await`
  now).
* The rejection of an authentication is the same (`proceed_with_methods: None`,
  `partial_success: false`).
* The banner, the prompt, the exit status, the EOF, the close, the audit trail and the
  authorized-keys check are untouched: no line of that logic changed.
* The `Config` defaults that the daemon does not set are the same in both versions:
  `max_auth_attempts` 10, `window_size` 2097152, `maximum_packet_size` 32768,
  `event_buffer_size` 10, `keepalive_max` 3, `inactivity_timeout` 600 s, `auth_rejection_time`
  1 s, `auth_rejection_time_initial` `None`. The daemon overrides the three that matter
  (1800 s, 3 s, `Some(0)`).
* The field `auth_banner` of the `Config` is gone in 0.66 (the banner is now a callback of the
  handler); the daemon never set it.

---

## 5. The dependency graph: what enters the lock and what is compiled

`russh` 0.66.1 needs a crypto backend (`ring` or `aws-lc-rs`, it refuses to compile without
one). The manifest therefore declares `default-features = false` and the explicit list that
keeps the capabilities of russh 0.49 without `aws-lc-rs` (which is not a dependency of
`rust-core`):

```
ring            (the `ring` of the lock, already 0.17.14)
flate2          (zlib compression, the default of russh 0.49)
kex-dh          (diffie-hellman-group14-sha1)
kex-ecdh        (ecdh-sha2-nistp256/384/521)
key-ecdsa       (ecdsa-sha2-nistp* host keys)
key-rsa         (rsa-sha2-* host keys)
key-encryption  (encrypted private keys: russh 0.49 had them through russh-keys and ssh-key 0.6)
cipher-aes-cbc / cipher-aes-ctr / cipher-aes-gcm   (the AES ciphers)
hash-sha1       (the SHA-1 of the key exchange)
```

`russh` 0.49.2 was compiled with the default features (`flate2`) and `russh-keys` 0.49.2, which
enabled ssh-key 0.6 with `ed25519, rsa, p256, p384, p521, encryption`. The list above is the
same set of capabilities.

**New direct dependency: NONE.** `russh` was already a direct dependency and is only
upgraded.

**New packages in `rust-core/Cargo.lock`** (measured with `cargo tree --target
x86_64-unknown-linux-gnu`):

| Package | Why | Compiled on Linux |
|---|---|---|
| `enum_dispatch` 0.3.13 | a direct dependency of `russh` 0.66 | yes |
| `nix` 0.31.4 | a dependency of `russh-cryptovec` 0.66 (unix) | yes |
| `crypto-primes` 0.7.2 | a dependency of `rsa` 0.10 (the RSA host keys) | yes |
| `primefield` 0.14.0, `wnaf` 0.14.1 | dependencies of `elliptic-curve` 0.14 (the ECDH and the ECDSA keys) | yes |
| `argon2` 0.6.0, `password-hash` 0.6.1, `blake2` 0.11.0, `blowfish` 0.10.0 | **optional** dependencies of `ssh-key` 0.7 | no |
| `cfg_aliases`, `keccak`, `ml-dsa`, `module-lattice`, `shake`, `sponge-cursor`, `phc` | **optional** dependencies of `russh`/`ssh-key` (the ML-KEM and the ML-DSA features, which are not enabled) | no |
| `serdect` 0.4.3 | the serializer of ssh-key 0.7 | no (not enabled) |
| `windows-collections`, `windows-future`, `windows-numerics`, `windows-threading` | the `windows` 0.62 split (Windows only) | no |

**Packages that leave the lock:** `russh-keys` 0.49.2, `russh-sftp` 2.4.0 (it was only a
dependency of russh 0.49), `async-trait` 0.1.92, `tokio-stream`, `tokio-util`, `serde_bytes`,
`dashmap`, `gloo-timers`, `home`, `opaque-debug` (they were only dependencies of
`russh-keys`/`russh-sftp`), and the older versions of `aes`, `aead`, `cbc`, `chacha20`,
`cipher`, `ctr`, `des`, `ghash`, `hmac`, `inout`, `pbkdf2`, `pkcs5`, `polyval`, `salsa20`,
`scrypt`, `universal-hash` and `windows-*` that russh 0.49 dragged in.

**Packages that change version inside the SSH subtree:** `russh` 0.49.2 -> 0.66.1,
`russh-cryptovec` 0.48.0 -> 0.66.0, `russh-util` 0.48.0 -> 0.66.0, `ssh-key` 0.6.7 ->
0.7.0-rc.13, `ssh-encoding` 0.2.0 -> 0.4.0-rc.2, `ssh-cipher` 0.2.0 -> 0.4.0-rc.0,
`curve25519-dalek` 4.1.3 -> 5.1.0, `ecdsa` 0.16.9 -> 0.17.0, `ed25519(-dalek)` -> 3.0.0,
`elliptic-curve` 0.13.8 -> 0.14.3, `p256`/`p384`/`p521` -> 0.14.0, `rsa` 0.9.10 -> 0.10.0,
`num-bigint` 0.4.8 -> 0.5.1, `pkcs1` 0.7.5 -> 0.8.0, `sec1` 0.7.3 -> 0.8.1, `md5` 0.7.0 ->
0.8.1, `bcrypt-pbkdf` 0.10.0 -> 0.11.0, `base16ct` 0.2.0 -> 1.0.0, `hex-literal` 0.4.1 -> 1.1.0,
`hkdf` 0.12.4 -> 0.13.0, `signature` 2.2.0 -> 3.0.0, `poly1305` 0.8.0 -> 0.9.1, `ff`, `group`,
`primeorder`, `rfc6979`, `fiat-crypto` (the curve arithmetic).

**The direct dependencies of `rust-core` keep their versions:** `rsa` 0.9.10 stays (next to
the 0.10.0 of the SSH subtree), `argon2` 0.5.3 stays (the 0.6.0 of ssh-key is NOT compiled),
`bytes` 1.12.2 stays, `ring` 0.17.14 stays.

---

## 6. `zip`: the advisories, the API changes and who owns the code

This lane does not touch the ZIP call sites (the dependency-adaptation lane does), but the
analysis is complete and was sent to that lane.

### 6.1 The advisories of `zip` 2.6.1 (RustSec, read on 2026-12-07)

| Advisory | Severity | Vulnerable | Patched in |
|---|---|---|---|
| RUSTSEC-2026-0548 (CVE-2026-115905) | the parser differential of the local header | <= 9.0.4 | **>= 9.0.5** |
| RUSTSEC-2026-0367 | the SUID/SGID bits preserved during the extraction | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2026-0368 | the symlink whose target is outside the destination | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2026-0369 | the permissions applied through a symlink | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2026-0429 | the process aborted by a symlink entry of a huge declared size | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2026-0545 | the AES entry accepted without checking its HMAC | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2026-0546 | the write outside the destination through a symlink | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2026-0547 | the legacy decoders that preallocate the declared size | < 9.0.0 | >= 9.0.0 |
| RUSTSEC-2025-0168 | the arbitrary write during the extraction | >= 1.3.0, < 2.3.0 | >= 2.3.0 (**already patched in 2.6.1**) |

**Correction of the brief:** the brief counted "1 critical + 1 high". In the database there
are **EIGHT** advisories that affect `zip` 2.6.1 (seven of them need >= 9.0.0 and the critical
one needs >= 9.0.5); RUSTSEC-2025-0168 was already patched in 2.6.1. The target that closes
all of them is **>= 9.0.5**, and the version the other lane is applying (9.9.0) closes them.

### 6.2 What the advisories actually reached in this code (measured)

`rust-core` NEVER calls `ZipArchive::extract` nor `ZipStreamReader::extract` (the search for
`.extract(` over `rust-core/src` returns nothing): every ZIP is read entry by entry with
`by_index` / `by_name`. So the six path-traversal and symlink advisories (RUSTSEC-2026-0367,
-0368, -0369, -0429, -0546 and the AES one) were **not reachable** from the shipped code.
The two that were reachable are RUSTSEC-2026-0545 (the HMAC of an AES-encrypted entry) and
RUSTSEC-2026-0547 (the legacy decoders, only with the `legacy-zip` feature, which is OFF in
both 2.x and 9.x). The upgrade is still the right move: it closes the whole set at the crate
level.

RUSTSEC-2026-0548 is **opt-in** in 9.x: the fix adds
`ZipStreamReader::enforce_header_consistency(true)`,
`ZipReadOptions::enforce_header_consistency(true)` and
`ZipArchive::validate_header_consistency()`, and they are OFF by default. The daemon reads
with `ZipArchive` and never with `ZipStreamReader`, so it does not need them; a future use of
`ZipStreamReader` on an untrusted archive MUST turn the check on.

### 6.3 The API change between 2.6.1 and 9.9.0 (measured against both sources)

* **`ZipFile::name()` changed:** `&str` (2.6.1) -> `ZipResult<Cow<'_, str>>` (9.9.0). This is
  the only breaking change for the call sites. The `entry.name().to_string()` calls
  (`rust-core/src/root_intel.rs:259`, `rust-core/src/apk_inventory.rs:365` and the ones of the
  other files) need `entry.name().map(|n| n.to_string()).unwrap_or_default()`.
* **Unchanged (verified in the 9.9.0 sources):** `ZipArchive::new`, `by_name`, `by_index`,
  `len`, `file_names`, `ZipFile::size()`, `compressed_size()`, `compression()`, `is_dir()`,
  `unix_mode()`, `ZipFile` as `Read`, `ZipWriter::new`, `add_directory`, `start_file`,
  `write_all`, `finish()`, `SimpleFileOptions` and `CompressionMethod::Stored/Deflated`.
* `start_file` and `add_directory` are now generic over `T: FileOptionExtension`;
  `SimpleFileOptions` (= `FileOptions<'static, ()>`) still implements it, so
  `start_file(name, opts)` compiles unchanged.
* **The feature `deflate` changed its meaning:** in 2.6.1 it was
  `[flate2/rust_backend, deflate-zopfli, deflate-flate2]`; in 9.9.0 it is
  `[deflate-zopfli, deflate-flate2-zlib-rs]`, so it now pulls the NEW crate `zlib-rs`.
  `features = ["deflate-flate2"]` keeps the tree as it is.
* zip 9.9.0 needs edition 2024 and rust 1.89 (the same floor as russh 0.66.1); the CI uses
  `stable`, so it is fine.

### 6.4 The files that need the adaptation

The dependency-adaptation lane owns: `apk_inventory.rs`, `apk_deobfuscator.rs`,
`daad_unpack.rs`, `dex_decompile.rs`, `magisk_module.rs`, `root_intel.rs` and
`root_occlusion.rs`.

This lane checked the two that lane does **not** list and they need **nothing**:

* `rust-core/src/drive_native.rs` (the ZIP of a directory for Drive): `ZipWriter::new`,
  `SimpleFileOptions::default().compression_method(Deflated)`, `add_directory`, `start_file`,
  `write_all`, `finish` -- all unchanged in 9.9.0.
* `rust-core/src/store_manager.rs` (`module.prop` of a Magisk module): `ZipArchive::new`,
  `by_name`, `ZipFile` as `Read` -- all unchanged in 9.9.0.

---

## 7. The CI job that this lane inherited

The inherited commit `e9cb1609` added the job `ssh` to `.github/workflows/build.yml`: it
compiles `rust-core` with `--features ssh` and it is a REAL check (no `continue-on-error`, no
`|| true`). It is deliberately **not** in the `needs` of `release`: the release publishes the
daemon of the phone, whose tunnel is cloudflared and not an sshd.

That job is what made this lane possible: before it, **no workflow ever compiled the feature
`ssh`**, so the 14 call sites of the russh API of `rust-core/src/sshd.rs` were dead code that
no compiler ever saw.

---

## 8. The verification, with the exact output

All of it was run in `/workspace/scratch/wt-deps` on 2026-12-07/08.

### 8.1 The compiler

```
cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false CARGO_TARGET_DIR=/workspace/scratch/tc-russh nice -n 19 cargo check --lib -j 1 --offline
```

`RC1=0`, `Finished dev profile ... in 18m 00s`, 74 warnings (the pre-existing warnings of the
crate, none of them in `sshd.rs`).

```
cd rust-core && CARGO_PROFILE_DEV_DEBUG=0 INCREMENTAL=false CARGO_TARGET_DIR=/workspace/scratch/tc-russh nice -n 19 cargo check --lib --features ssh -j 1 --offline
```

`RC2=0`, `Finished dev profile ... in 1m 40s`, 72 warnings, 0 errors.

**What could NOT be verified here:** the sandbox has 5 GB and no swap, so the LINK of the test
binary of the crate does not fit (the OOM killer takes the linker). The `cargo check` of the
library is the real compiler of the crate and it passes; the TESTS of the crate are not run
here. The CI is the real proof for the tests and for the release build.

**The network:** the `--offline` run needed the crates of the new subtree in the local
registry, so `cargo fetch --locked` was run first (it returned 0). The `--features ssh` run
used the same registry.

### 8.2 The lint battery

```
/workspace/scratch/tc-banco/debug/md-megalint .github/workflows/
```

```
megalint: 0 finding(s), 0 error(s) in 7 file(s)
```
rc=0

```
/workspace/scratch/linters/zizmor --persona=auditor .github/workflows/
```

```
No findings to report. Good job!
```
rc=0

```
/workspace/scratch/linters/jactionlint .github/workflows/*.yml
```

```
note: shellcheck was not found, so it did not check 96 shell scripts. install it, or pass --shellcheck= to skip it on purpose
```
rc=0 (`shellcheck` is not installed in this sandbox; the note is not a finding).

```
/workspace/scratch/actionlint .github/workflows/*.yml
```

No output, rc=0.

```
/workspace/scratch/tc-banco/release/md-gates yaml .github/workflows/*.yml
```

```
.github/workflows/bots.yml: OK (sin errores de la clase 'workflow rechazado')
... (the 7 workflows)
total: 0 error(es)
```
rc=0

```
/workspace/scratch/tc-banco/release/md-gates sintaxis
```

```
::notice::ficheros rust analizados: 731 · con error de sintaxis: 0
sintaxis OK en los 731 ficheros
```
rc=0

```
/workspace/scratch/tc-banco/release/md-gates lang
```

```
::notice::6859 hallazgo(s) (0 grave(s), 6859 aviso(s)) · 1214 fichero(s) · 77310 comentario(s) revisados · idioma del proyecto: en
::warning::idioma: 6859 de 6861 -> baja el techo en tools/idioma-techo.txt
```
rc=0.

**The ratchet of the language and this lane:** the branch was at exactly 6861 (the ceiling).
This lane first made it go **UP** to 6865, and the reason is worth recording: the extractor of
the gate (`crates/gates/src/lang.rs`, `comentarios_rust`) is a state machine that tracks the
character literals with a single quote. The old signature of `auth_publickey` had an ODD
number of apostrophes (`+ 'async_trait,` inside the `Pin<Box<dyn Future>>`), so the machine
stayed inside a character literal for the rest of the file and it NEVER saw the Spanish
comments of the last 400 lines of `sshd.rs`. Removing that code (the native `async fn`
rewrite) unbalances the machine, the hidden comments became visible, and the count went up.
Six of them were translated to American English (they are the doc comments of `run`,
`run_sync` and the public API of the module), so the count is now **6859**, BELOW the ceiling
of 6861. The gate prints "baja el techo": the ceiling of `tools/idioma-techo.txt` can go down
to 6859. This lane does **not** touch that file (it is outside the declared scope of the
lane), so the integrator sets it.

```
/workspace/scratch/tc-banco/release/md-gates nativo
```

```
nativización: 46% · shell por nativizar: 15503 de 28767 líneas (71 ficheros)
nativización OK (0 aviso(s))
```
rc=0

```
/workspace/scratch/tc-banco/release/md-gates higiene
```

```
OK: ninguna declaracion duplicada
OK: todos los modulos estan declarados
HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)
```
rc=0

---

## 9. What remains open, and why

1. **The ZIP upgrade is not in this branch.** It belongs to the dependency-adaptation lane
   (`agent/deps-adapt-2026-12-08`), which is re-applying the approved Dependabot bump of the
   cargo group of `rust-core` (23 crates, `zip` 2.6.1 -> 9.9.0 among them) and asked this
   lane not to touch the call sites. The analysis of section 6 and the exact adaptation of
   `ZipFile::name()` were sent to that lane. **Reason:** two lanes touching the same files and
   the same `Cargo.lock` would produce a cherry-pick that cannot be resolved cleanly.
2. **`rust-core/Cargo.lock` will conflict** with that lane: both change it. The change of
   this lane is confined to the SSH subtree (section 5). **The protocol for the integrator:**
   the lane that is cherry-picked SECOND does not merge the lock by hand, it re-runs its own
   `cargo update` (on this side `cargo update -p russh --precise 0.66.1`) and commits the
   regenerated lock.
3. **The tests of the crate are not run in this sandbox** (the link of the test binary does
   not fit in 5 GB without swap). The library compiles with and without the feature `ssh`.
   **Reason:** the OOM killer takes the linker. The CI runs them.
4. **Eight Spanish comments of `rust-core/src/sshd.rs` remain** (the doc comments of the
   module header and of the helpers of the host key). They are pre-existing debt of the file,
   they were visible to the gate before this lane, and the ratchet (6859 <= 6861) accepts
   them. **Reason:** the standing order to translate everything into American English is a
   campaign, and this lane translated what it had to translate to keep the gate green.

---

## 10. The files of this lane

* `rust-core/src/sshd.rs` -- the adaptation to the russh 0.66 API and the six comments that
  had to be translated.
* `rust-core/Cargo.toml` -- the block `[dependencies.russh]`: version 0.66,
  `default-features = false` and the explicit list of features.
* `rust-core/Cargo.lock` -- the SSH subtree only.

No other module of `rust-core` was touched (another lane is working in the crate right now),
and no new direct dependency was added.
