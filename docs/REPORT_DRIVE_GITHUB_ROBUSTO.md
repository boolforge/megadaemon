# REPORT — Drive and GitHub paths robust (2026-12-08)

Lane: `feat/drive-github-robusto` (base `origin/main` = `1dd9d4a3`).
Scope: `rust-core/src/telemetria.rs`, `rust-core/src/drive_vfs.rs`,
`rust-core/src/channel.rs`, `rust-core/src/main.rs`,
`rust-core/src/bin/channel-publish.rs` and their tests.

---

## 0. What was MEASURED (and one correction to the brief)

### 0.1 The installation report DOES reach Drive

With the read-only OAuth credential (the token was exchanged and NEVER
printed; `sha16(access_token) = 23940200bba7a7e4`):

```
folder 1fGQBR7Sl7BEcCmKIi38cWaDIC5dibrwI -> HTTP 200
  {"id": "1fGQBR7Sl7BEcCmKIi38cWaDIC5dibrwI", "name": "android",
   "mimeType": "application/vnd.google-apps.folder",
   "modifiedTime": "2026-11-27T02:30:19.490Z"}
children HTTP 200 count=57
  instalacion.json   size=1887    modified=2026-12-08T02:21:07.994Z
  instalacion.json   size=1817    modified=2026-12-08T02:19:09.264Z
  t-1796696311.json  size=183189  modified=2026-12-08T02:18:54.214Z
  t-1796696311.md    size=416     modified=2026-12-08T02:18:58.161Z
  t-1796696430.json  size=183041  modified=2026-12-08T02:20:54.217Z
```

The downloaded `instalacion.json` (1,887 B, 02:21:07Z) IS the installation
report of that run:

```json
{ "verificaciones_ok": 6, "verificaciones_total": 8, "verificaciones_fallo": 2,
  "resultado": "ok_con_avisos",
  "release": "vbac1ee293a135dbe38b6862f3dd8c2bb10e69cd9",
  "url": "https://mag-stage-incredible-marijuana.trycloudflare.com",
  "pasos": [ ... 14 pasos ... ] }
```

**CORRECTION**: the brief says "no installation report exists". It DOES exist
(`instalacion.json`, 1,887 B, 2026-12-08T02:21:07.994Z) and it is a complete
report.  The folder `1fGQBR7Sl7BEcCmKIi38cWaDIC5dibrwI` is named `android`: it is
the node folder `MegaDaemon/telemetria/android`, not the parent.

The real defect is therefore **the judgment, not the upload** (see §1).

### 0.2 The repo carried a TRUNCATED channel URL

`https://raw.githubusercontent.com/boolforge/megadaemon/main/state/channel.json`
(HTTP 200) at the time of the measurement:

```json
{ "canonical": "https://mdtmfnc.duckdns.org/channel.json",
  "credenciales": { "drive": {"estado": null, "sha16": null},
                    "github": {"estado": "ok", "sha16": "145c99938ee89116"},
                    "ok": false, "ts": 1796698438 },
  "duckdns": null,
  "quick": "https://vegetation-sendi",
  "ts": "2026-12-08T02:54:45Z" }
```

`https://vegetation-sendi` is NOT a tunnel: the fleet had no URL to connect to.
The history of `state/channel.json` shows the same truncation three times:

| commit | quick published |
|---|---|
| `1dd9d4a3` | `https://mag-stage-incredible-marijuana.trycloudflare.com` (good) |
| `4e8c801a` | `https://guides-nominations-doctrine-visited.try` (truncated) |
| `d371b705` | `https://mag-stage-incredible-marijuana.trycloudflare.com` (good) |
| `c53bb55f` | `https://mag-stage-incredible-marijuana.trycloudflare.com` (good) |
| `ba038b99` | `https://oppose` (truncated) |

The phone's own report says the channel publish FAILED that night:
`{"nombre": "canal_repo", "ok": false, "detalle": "sin token o fallo"}` — a
GUESS, not a cause (see §3).

---

## 1. ROOT CAUSE of the report failure

The upload worked.  The SHELL judged the result and the judgment was broken
in two independent ways:

**(a) The pattern can never match.**
`deploy/megadaemon-oneliner.sh:1724`:

```sh
case "$_sal" in
  *'"ok":true'*) say "    informe de instalación subido a Drive ($INFORME)" ;;
  *) warn "    el informe NO se pudo subir a Drive (rc=$_rc): mira el error de arriba" ;;
esac
```

The daemon prints the result with `serde_json::to_string_pretty`, so the line
is `  "ok": true,` — **WITH a space**.  The pattern `"ok":true` (no space) does
not match any output of the daemon ⇒ the warning was printed on EVERY run,
even when the report was in Drive (which is exactly what the Drive listing of
§0.1 shows).

**(b) The exit code was always 0.**
`rust-core/src/main.rs` (the `telemetria` arm):

```rust
let ok = match sub.as_str() {
    "listo" => out["listo"].as_bool().unwrap_or(false),
    "sonda" => out["ok"].as_bool().unwrap_or(false),
    _ => true,          // <-- "artefacto" lands here: a FAILED upload exits 0
};
std::process::exit(if ok { 0 } else { 1 });
```

⇒ `rc=0` in the phone log means "the command did not crash", not "it worked".

---

## 2. ROOT CAUSE of the SIGABRT

**A double panic on a broken pipe.**

1. `deploy/megadaemon-oneliner.sh:2528` pipes the output of the daemon:
   `r "'DAEMON telemetria publicar" 2>&1 | head -6 | sed 's/^/    /'` —
   `2>&1` merges stderr INTO the same pipe.
2. The result is a pretty JSON with more than six lines ⇒ `head -6` exits
   after six lines and closes the pipe.
3. The next write of the daemon fails with `EPIPE` ⇒ `println!` panics
   ("failed printing to stdout: Broken pipe").
4. `rust-core/src/main.rs:90` — the panic hook installed by
   `install_panic_hook()` — printed the trace with `eprintln!`, i.e. into the
   SAME broken pipe ⇒ `eprintln!` panics too.
5. A panic **inside** the panic hook is a DOUBLE panic: the Rust runtime
   aborts the process ⇒ **SIGABRT (exit 134)**.  The phone log shows exactly
   that: the JSON, then `Aborted`, then the next command.

The repository already knew about the symptom without knowing the cause —
`rust-core/src/main.rs:78`: *"the '134' that was seen on the mobile, which
CANNOT be a Rust panic"*.  It IS a Rust panic: two of them.

The same defect killed the **thread** of the periodic publication: the
`eprintln!` of `telemetria::publicar_periodico` (`rust-core/src/telemetria.rs`)
panics on a closed stderr ⇒ the thread dies ⇒ the node stops publishing the
telemetry and nobody sees why.

---

## 3. ROOT CAUSE of the channel publish

Three separate defects:

**(a) No read-back.** `rust-core/src/bin/channel-publish.rs` (`--repo-publish`)
called `channel::publish_to_repo` (a PUT to the Contents API) and stopped
there: the answer 200/201 of the API was taken as the proof.  The repo can
answer 200 and keep the PREVIOUS version.

**(b) The exit code was the only verdict, and it was wrong.**
`rust-core/src/main.rs` (the `channel publish` arm) had NO `std::process::exit`
at all ⇒ it always ended with 0.  `deploy/megadaemon-oneliner.sh:2541` judged
the publication with `... >/dev/null 2>&1 && publico=1` and, when it failed,
printed a GUESS: `warn "  el canal NO se pudo publicar en el repo (¿token de
GitHub?)"` — the token was never the problem (the report of the same run says
`"gh_token": true`).

**(c) A truncated URL was published.** `channel::write_url_file` and
`channel::write_channel_json` used `fs::write`, which TRUNCATES the file and
then writes it: a concurrent reader (the publisher itself) could read a PARTIAL
URL ⇒ the repo got `https://vegetation-sendi`.

---

## 4. What was changed

### 4.1 The SIGABRT and the broken pipe

* `rust-core/src/main.rs` — `install_panic_hook()`: the trace is written with
  `writeln!(std::io::stderr(), ...)` and the error is ignored.  **The panic
  hook can no longer panic** ⇒ no double panic ⇒ no SIGABRT.
* `rust-core/src/main.rs` — new `emitir_json()`: prints the result WITHOUT
  panicking (a broken pipe is not a failure of the command) and prints a
  **compact verdict line first** (`{"ok":true,"verificado":true}`) so that a
  reader that takes only the first lines still gets the outcome.  The pretty
  JSON follows (and it also carries `"ok": true` / `"verificado": true`), so
  BOTH patterns of the scripts match.
* `rust-core/src/telemetria.rs` — new `avisar()`: the log of the periodic
  thread is written without panicking ⇒ a closed stderr no longer kills the
  thread of the publication.

### 4.2 The Drive uploads are read back

* `rust-core/src/drive_vfs.rs` — new `verificar_archivo_con()` (with an
  injectable GET) and `verificar_archivo()`: after EVERY upload the object is
  read back with `files.get` (`fields=id,name,size,md5Checksum`) and its size
  is compared with the local file.  The transient answers (408/429/5xx) and
  the network errors are retried with an exponential backoff (3 attempts);
  the final failure is loud and names the cause (the HTTP status, the size that
  was found, or the id that Drive did not return).
* `rust-core/src/drive_vfs.rs` — `write_local_file()` only returns `Ok` after
  that read-back, and its result now carries `"verificado": true`.  Every
  caller (telemetry, diagnostics, the MCP tools) inherits the guarantee.
* `rust-core/src/telemetria.rs` — `publicar()`, `publicar_conexion()` and
  `subir_artefacto()` return `"verificado": true`.

### 4.3 The exit codes tell the truth

* `rust-core/src/main.rs` — the `telemetria` arm: `publicar`, `conexion` and
  `artefacto` exit **1** unless `ok` AND `verificado`; the `channel publish`
  arm exits **1** unless the repo publication was verified.
* `rust-core/src/bin/channel-publish.rs` — `--repo-publish` exits **0** only
  when `ok` AND `verificado`, and it prints the JSON with the real cause.

### 4.4 The channel publication is verified and never truncated

* `rust-core/src/channel.rs` — new `verificar_publicacion_con()` /
  `verificar_publicacion()`: the published `state/channel.json` is fetched
  from the **raw** URL and the `quick` of it is compared with the URL that was
  published.  The CDN can lag behind the commit ⇒ the read is retried (4
  attempts, exponential backoff, knob `tunel.verificar_espera_ms`).
* `rust-core/src/channel.rs` — `publish_to_repo()`: the `quick` is validated
  BEFORE publishing (`self_repair::motivo_url_tunel`) ⇒ a truncated URL is
  never published and the repo keeps the last good one; after the PUT the
  publication is read back; a failure names the real cause (the HTTP status
  and the message of GitHub, or the transport error) instead of `None`/a
  guess.
* `rust-core/src/channel.rs` — `write_url_file()` and `write_channel_json()`
  write ATOMICALLY (temporary file + `fsync` + `rename`) ⇒ a reader never
  sees half a URL.
* `rust-core/src/channel.rs` — `publicar_y_verificar()` validates the URL and
  returns `"verificado"` in every branch.

---

## 5. Verification

PLACEHOLDER_VERIFICATION

---

## 6. What was deliberately NOT done (and why)

PLACEHOLDER_NOT_DONE
