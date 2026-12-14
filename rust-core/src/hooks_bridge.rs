//! **daemon → mobile** bridge for instrumentation by hooks.
//!
//! Exposes the MCP tool `inject_hooks` with four actions:
//!
//! | action | what does it do |
//! |------------|-----------------------------------------------------------------|
//! | `estado`   | is there a payload? an injector? a `frida-server`? SELinux?      |
//! | `instalar` | puts the payload (and the injector) on the mobile, ready to use  |
//! | `inyectar` | attaches to the given process and returns the injector's report  |
//! | `leer`     | reads the last lines of the hooks NDJSON                         |
//!
//! EVERYTHING that needs root is done with `root_exec` (which already uses
//! `su -mm -c` ⇒ domain `magisk`): the injector **has** to run as
//! root because `ptrace` on a third-party app requires it.
//!
//! RULES of the repo that are respected here:
//! * no `unwrap()`: every error is a JSON with `ok:false` and the reason;
//! * the files that are written on the mobile have permissions 0600/0755
//! explicit, never with those that include the `umask`;
//! * **no secrets in the logs**: the hooks NDJSON is already written
//! by the payload and here it is only copied.

use crate::android::{audit, fs_write, root_exec, sh_quote};
use serde_json::{json, Value};

/// LEGACY working directory on the mobile (VOLATILE: `/data/local/tmp`).
///
/// MEASURED (2026-11-23): `/data/local/tmp` is wiped when Android restarts ⇒ the
/// hooks payload, injector and event NDJSON were lost on each
/// restart the mobile.  The **base directory of the instance** is now used
/// (on mobile, `/data/adb/megadaemon`, which is persistent) and the state dir
/// canonical state dir for the data.
pub const DIR_REMOTO_LEGADO: &str = "/data/local/tmp/megadaemon";
/// LEGACY payload (the hooks `.so`).
pub const PAYLOAD_REMOTO_LEGADO: &str = "/data/local/tmp/megadaemon/hooks-payload-arm64.so";
/// LEGACY injector (`md-inject`).
pub const INYECTOR_REMOTO_LEGADO: &str = "/data/local/tmp/megadaemon/md-inject";
/// LEGACY hooks NDJSON.
pub const NDJSON_REMOTO_LEGADO: &str = "/data/local/tmp/megadaemon/state/hooks.ndjson";

/// Work directory on mobile (persistent).
pub fn dir_remoto() -> String {
    crate::cockpit_server::instance_dir()
}

/// Payload (the hooks `.so`) at its reference path.
pub fn payload_remoto() -> String {
    format!("{}/hooks-payload-arm64.so", dir_remoto())
}

/// Variant of the payload according to the **libc of the target process**.
///
/// MEASURED (2026-11-26, mobile): Antigravity LS does NOT use the libc
/// Bionic: runs with its own **GLIBC** runtime
/// (`/data/user/0/com.agy/files/runtime/lib/libc.so.6`, confirmed in
/// `/proc/<pid>/maps`).  A payload linked against Bionic (NEEDED
/// `libc.so`, `libdl.so`, `liblog.so`) **cannot** be loaded there: the
/// glibc linker does not find those libraries.  That's why there are two
/// variants of the payload: one for Bionic (Android) and another for glibc.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VariantePayload {
    /// Linked against Bionic (`libc.so`, `libdl.so`, `liblog.so`).
    Bionic,
    /// Linked against glibc (`libc.so.6`, `libm.so.6`).
    Glibc,
}

impl VariantePayload {
    /// Name of the asset in the release.
    pub fn asset(&self) -> &'static str {
        match self {
            VariantePayload::Bionic => crate::hooks_payload::ASSET_PAYLOAD,
            VariantePayload::Glibc => crate::hooks_payload::ASSET_PAYLOAD_GLIBC,
        }
    }

    /// Name of the file as it is on the mobile.
    pub fn nombre(&self) -> &'static str {
        match self {
            VariantePayload::Bionic => "hooks-payload-arm64.so",
            VariantePayload::Glibc => "hooks-payload-linux-arm64.so",
        }
    }
}

/// Detect which libc the `pid` process uses by reading its `/proc/<pid>/maps`.
///
/// If the process has `libc.so.6` (or the glibc linker) mapped, it is a
/// **glibc** process ⇒ glibc payload.  If you cannot read the maps,
/// assumes Bionic (the normal case for an Android app).
pub fn detectar_variante(pid: i64) -> VariantePayload {
    let mapas = crate::inject::leer_maps_en(std::path::Path::new("/proc"), pid as i32);
    let es_glibc = mapas.iter().any(|m| {
        let r = &m.ruta;
        r.contains("libc.so.6") || r.contains("ld-linux-aarch64.so") || r.contains("ld-linux-x86")
    });
    if es_glibc {
        VariantePayload::Glibc
    } else {
        VariantePayload::Bionic
    }
}

/// Payload path of a variant in the remote directory of the mobile.
pub fn payload_remoto_para(variante: VariantePayload) -> String {
    format!("{}/{}", dir_remoto(), variante.nombre())
}

/// Payload path of a variant in the app's private directory.
pub fn payload_privado_para(paquete: &str, variante: VariantePayload) -> String {
    format!(
        "/data/data/{}/files/megadaemon/{}",
        paquete,
        variante.nombre()
    )
}

/// Injector (`md-inject`) on mobile.
pub fn inyector_remoto() -> String {
    format!("{}/md-inject", dir_remoto())
}

/// hooks NDJSON (reference path; the payload can use another).
pub fn ndjson_remoto() -> String {
    format!("{}/hooks.ndjson", crate::state_dir::state_dir())
}
/// Default package (the one that is looked for when nobody says another)
/// (`forense.hooks_default_package`).
fn paquete_por_defecto() -> String {
    crate::effective_config::string_de("forense.hooks_default_package", "com.google.antigravity")
}

/// Permissions of the payload (the app process has to be able to READ it)
/// (`forense.hooks_payload_perm`).
fn perm_payload() -> String {
    crate::effective_config::string_de("forense.hooks_payload_perm", "755")
}

/// Permissions of the injector (root runs it) (`forense.hooks_injector_perm`).
fn perm_inyector() -> String {
    crate::effective_config::string_de("forense.hooks_injector_perm", "755")
}

/// Milliseconds of the package manager query (`forense.hooks_pm_timeout_ms`).
fn hooks_pm_timeout_ms() -> u64 {
    crate::effective_config::u64_de("forense.hooks_pm_timeout_ms", 20_000)
}

/// Characters captured of the package manager query (`forense.hooks_pm_max_chars`).
fn hooks_pm_max_chars() -> usize {
    crate::effective_config::u64_de("forense.hooks_pm_max_chars", 1024) as usize
}

/// MCP definition of the tool.
pub fn tool_definition() -> Value {
    json!({
        "name": "inject_hooks",
        "description": "Real instrumentation of an Android process through ptrace: it installs the hooks payload (SQLite, network and files) on the phone, injects it into the target process and reads the NDJSON it generates. The injector runs as root (su -mm -c): ptrace into a third party app requires it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["estado", "instalar", "inyectar", "leer"]
                },
                "package": {
                    "type": "string",
                    "description": "Package of the target app (com.google.antigravity by default)."
                },
                "pid": {
                    "type": "integer",
                    "description": "PID of the process to instrument (if not given, it is looked up by the package name)."
                },
                "lib_path": {
                    "type": "string",
                    "description": "LOCAL path of the payload (.so) for the install action. If missing, it is looked up in the daemon state directory."
                },
                "bin_path": {
                    "type": "string",
                    "description": "LOCAL path of the injector (md-inject) for the install action."
                },
                "via": {
                    "type": "string",
                    "enum": ["ptrace", "mem"],
                    "description": "Way of writing into the memory of the target. ptrace = main; mem = /proc/<pid>/mem."
                },
                "lines": {
                    "type": "integer",
                    "default": 100,
                    "description": "How many NDJSON lines to read (read action)."
                }
            },
            "required": ["action"]
        }
    })
}

/// Dispatches the tool.
pub fn dispatch(args: &Value) -> Value {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let i = |k: &str| args.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
    match s("action").as_str() {
        "estado" | "status" => estado(&s("package")),
        "instalar" | "install" => instalar(&s("package"), &s("lib_path"), &s("bin_path")),
        "inyectar" | "inject" => inyectar(&s("package"), i("pid"), &s("via")),
        "leer" | "read" => leer(&s("package"), i("lines").max(1) as usize),
        "" => error(
            "falta_action",
            "the action is required (estado|instalar|inyectar|leer)",
        ),
        otra => error(
            "accion_desconocida",
            &format!("acción no conocida: {}", otra),
        ),
    }
}

/// Structured error.
fn error(codigo: &str, motivo: &str) -> Value {
    json!({"ok": false, "error": codigo, "hint": motivo})
}

/// Discover the package of the target app on mobile.
fn descubrir_paquete(paquete: &str) -> String {
    if !paquete.is_empty() {
        return paquete.to_string();
    }
    // MEASURED (2026-11-26, mobile): Antigravity app is called `com.agy`
    // (NOT `com.google.antigravity`) ⇒ the grep for "antigravity"
    // found nothing and everything went to the default package (which does not exist in
    // the mobile) ⇒ the payload was installed in a non-existent directory.
    let r = root_exec(
        "pm list packages 2>/dev/null | grep -i -E 'antigravity|^package:com\\.agy$' | head -1 | cut -d: -f2",
        hooks_pm_timeout_ms(),
        hooks_pm_max_chars(),
    );
    let p = r.stdout.trim().to_string();
    if p.is_empty() {
        paquete_por_defecto()
    } else {
        p
    }
}

/// `estado`: what is installed on the mobile.
fn estado(paquete: &str) -> Value {
    let script = format!(
        r#"echo '--- PAQUETES ---'
pm list packages 2>/dev/null | grep -i antigravity | head -5
echo '--- SELINUX ---'
getenforce 2>&1
echo '--- PAYLOAD-REFERENCIA ---'
ls -lZ {p} 2>&1 | head -2
ls -lZ {p2} 2>&1 | head -2
echo '--- INYECTOR ---'
ls -lZ {i} 2>&1 | head -2
echo '--- FRIDA-SERVER ---'
ls -l /data/local/tmp/frida-server* 2>&1 | head -2
command -v frida-server 2>&1 | head -1
echo '--- NDJSON ---'
ls -lZ {n} 2>&1 | head -2
echo '--- PROCESOS ---'
ps -A -o PID,NAME 2>/dev/null | grep -i antigravity | head -5
"#,
        p = sh_quote(&payload_remoto()),
        p2 = sh_quote(&payload_remoto_para(VariantePayload::Glibc)),
        i = sh_quote(&inyector_remoto()),
        n = sh_quote(&ndjson_remoto()),
    );
    let r = root_exec(&script, 40_000, 32 * 1024);
    let salida = r.combined();
    let tiene_payload = salida.contains("hooks-payload-arm64.so")
        && !salida.contains("No such file")
        && !salida.contains("Permission denied");
    let tiene_payload_glibc = salida.contains("hooks-payload-linux-arm64.so")
        && !salida.contains("No such file")
        && !salida.contains("Permission denied");
    let tiene_inyector = salida.contains("md-inject")
        && !salida.contains("No such file")
        && !salida.contains("Permission denied");
    let tiene_frida = salida.contains("frida-server")
        && !salida.contains("No such file")
        && !salida.contains("not found");
    json!({
        "ok": true,
        "paquete": descubrir_paquete(paquete),
        "payload_presente": tiene_payload,
        "payload_glibc_presente": tiene_payload_glibc,
        "inyector_presente": tiene_inyector,
        "frida_server_presente": tiene_frida,
        "payload_esperado": payload_remoto(),
        "payload_esperado_glibc": payload_remoto_para(VariantePayload::Glibc),
        "inyector_esperado": inyector_remoto(),
        "ndjson_esperado": ndjson_remoto(),
        "informe": salida,
    })
}

/// `instalar`: leaves the payload (and the injector) ready on the mobile.
fn instalar(paquete: &str, lib_path: &str, bin_path: &str) -> Value {
    let pkg = descubrir_paquete(paquete);

    // 1) The payload: it has to be on the mobile in a place **readable by the
    // app process** (the app's private directory: tag
    //       `app_data_file`; in `/data/local/tmp` the label is
    //       `shell_data_file` and `untrusted_app` cannot read it).
    //
    // BOTH VARIANTS (Bionic and glibc) are installed: the target can
    //       be a process of either runtime, and `inyectar`
    //       picks the matching one (see [`detectar_variante`]).
    let mut pasos: Vec<Value> = Vec::new();

    for variante in [VariantePayload::Bionic, VariantePayload::Glibc] {
        let destino_privado = payload_privado_para(&pkg, variante);
        let origen = match variante {
            // The Bionic one is EMBEDDED in the daemon: it is always there.
            VariantePayload::Bionic => lib_local(lib_path),
            // The glibc one is DOWNLOAD from the release (does not fit in the binary
            // main: it's 3 MB of gum per variant).
            VariantePayload::Glibc => asegurar_payload_local(lib_path, variante),
        };
        match origen {
            Ok((base64, origen_local)) => {
                let mut sub = Vec::new();
                for destino in [destino_privado.clone(), payload_remoto_para(variante)] {
                    let r = fs_write(&destino, &base64, true, &perm_payload(), false);
                    let ok = r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                    sub.push(json!({"destino": destino, "ok": ok, "detalle": r}));
                }
                // SELinux label and owner: the app process must
                // be able to READ the file.
                let fix = format!(
                    "restorecon {d} 2>&1; chown -R {uid}:{gid} {dir} 2>&1; chmod {perm} {d} 2>&1; ls -lZ {d} 2>&1",
                    d = sh_quote(&destino_privado),
                    uid = sh_quote(&uid_de(&pkg)),
                    gid = sh_quote(&gid_de(&pkg)),
                    dir = sh_quote(&format!("/data/data/{}/files/megadaemon", pkg)),
                    perm = perm_payload(),
                );
                let r = root_exec(&fix, 30_000, 4096);
                pasos.push(json!({
                    "que": "payload",
                    "variante": format!("{:?}", variante),
                    "origen_local": origen_local,
                    "escrituras": sub,
                    "selinux": r.combined(),
                }));
                // MEASURED (2026-11-26, mobile): glibc payload has
                // NEEDED `libgcc_s.so.1`, which is in the LS runtime but
                // the process does NOT have DT_RPATH (its glibc `--library-path`
                // is not translated to an ELF RPATH) ⇒ it is copied next to the
                // payload, which looks it up with `$ORIGIN`.
                if variante == VariantePayload::Glibc {
                    let runtime = format!("/data/user/0/{}/files/runtime/lib", pkg);
                    let dir = format!("/data/data/{}/files/megadaemon", pkg);
                    let deps = format!(
                        "for l in libgcc_s.so.1; do if [ -f {r}/$l ]; then cp -f {r}/$l {d}/ 2>&1; \
                         chmod 755 {d}/$l 2>&1; fi; done; ls -l {d} 2>&1 | head -8",
                        r = sh_quote(&runtime),
                        d = sh_quote(&dir),
                    );
                    let r = root_exec(&deps, 30_000, 4096);
                    pasos.push(json!({
                        "que": "dependencias del payload (glibc)",
                        "salida": r.combined(),
                    }));
                }
            }
            Err(e) => pasos
                .push(json!({"que": "payload", "variante": format!("{:?}", variante), "error": e})),
        }
    }

    // 2) The injector (`md-inject`): run by root.
    // MEASURED (2026-11-26): if it is not local, it is DOWNLOADED from the release
    //       (see [`asegurar_inyector_local`]): without an injector there is no load.
    match asegurar_inyector_local(bin_path) {
        Ok((base64, origen)) => {
            let r = fs_write(&inyector_remoto(), &base64, true, &perm_inyector(), false);
            let fix = format!(
                "restorecon {i} 2>&1; chmod {perm} {i} 2>&1; ls -lZ {i} 2>&1",
                i = sh_quote(&inyector_remoto()),
                perm = perm_inyector(),
            );
            let r2 = root_exec(&fix, 30_000, 4096);
            pasos.push(json!({
                "que": "inyector",
                "origen_local": origen,
                "escritura": r,
                "permisos": r2.combined(),
            }));
        }
        Err(e) => pasos.push(json!({"que": "inyector", "error": e})),
    }

    audit("inject_hooks.instalar", &json!({"paquete": pkg}));
    json!({
        "ok": true,
        "paquete": pkg,
        "payload_destino": payload_privado_para(&pkg, VariantePayload::Bionic),
        "payload_destino_glibc": payload_privado_para(&pkg, VariantePayload::Glibc),
        "pasos": pasos,
        "siguiente": "llama a la acción 'inyectar' con el pid o el paquete",
    })
}

/// `inyectar`: the injector does its job and returns its report.
fn inyectar(paquete: &str, pid: i64, via: &str) -> Value {
    let pkg = descubrir_paquete(paquete);

    // Is the injector in the mobile?
    let check = root_exec(
        &format!("ls -l {i} 2>&1", i = sh_quote(&inyector_remoto())),
        20_000,
        2048,
    );
    if !check.stdout.contains("md-inject") {
        // MEASURED (2026-11-26): the injector did not come in the release; now I know
        // It downloads itself (with sha256) and leaves it in place.  If I don't know either
        // maybe, the error says exactly what is missing.
        let _ = instalar(&pkg, "", "");
        let check2 = root_exec(
            &format!("ls -l {i} 2>&1", i = sh_quote(&inyector_remoto())),
            20_000,
            2048,
        );
        if !check2.stdout.contains("md-inject") {
            return error(
                "falta_inyector",
                &format!(
                    "no hay inyector en {} (instálalo con la acción 'instalar'): {}",
                    inyector_remoto(),
                    check2.combined().trim()
                ),
            );
        }
    }

    // The payload is searched AFTER knowing the PID: the variant depends on the
    // libc of the target process (see [`detectar_variante`]).

    // The PID: explicit or searched by the process name.
    let pid_real = if pid > 0 {
        pid
    } else {
        // MEASURED (2026-11-26, mobile): Antigravity's LS is NOT named what
        // the package: the process is `libloader.so` (which loads
        // `liblanguage_server.so`).  Search by package name
        // injected into the APP process, not into the LS ⇒ the probes
        // (LS pclntab addresses) didn't hook anything.
        let r_ls = root_exec(
            "ps -A -o PID,ARGS 2>/dev/null | grep -a liblanguage_server | grep -v grep | head -1 | awk '{print $1}'",
            20_000,
            1024,
        );
        let r_app = root_exec(
            &format!(
                "ps -A -o PID,NAME 2>/dev/null | grep -i {p} | head -1 | awk '{{print $1}}'",
                p = sh_quote(&pkg)
            ),
            20_000,
            1024,
        );
        let primero = |s: &str| {
            s.trim()
                .split_whitespace()
                .next()
                .and_then(|x| x.parse::<i64>().ok())
        };
        match primero(&r_ls.stdout).or_else(|| primero(&r_app.stdout)) {
            Some(p) => p,
            None => {
                return error(
                    "proceso_no_encontrado",
                    &format!(
                        "no hay ningún proceso del LS (liblanguage_server) ni de '{}' en el móvil",
                        pkg
                    ),
                )
            }
        }
    };

    // Is the payload there?  The VARIANT depends on the target's libc:
    // MEASURED (2026-11-26, mobile): Antigravity LS uses a runtime of
    // **glibc** (`libc.so.6`), not Bionic's ⇒ you have to load the
    // glibc payload, not the Android one.
    let variante = detectar_variante(pid_real);
    let ruta_payload = match payload_para_inyectar(&pkg, variante) {
        Ok(p) => p,
        Err(e) => return error("falta_payload", &e),
    };

    let via_arg = match via.trim() {
        "" | "ptrace" => "--mem=ptrace".to_string(),
        "mem" => "--mem=mem".to_string(),
        otra => {
            return error(
                "via_desconocida",
                &format!("vía no conocida: {} (ptrace|mem)", otra),
            )
        }
    };

    let cmd = format!(
        "{i} inject {pid} {lib} {via} 2>&1",
        i = sh_quote(&inyector_remoto()),
        pid = pid_real,
        lib = sh_quote(&ruta_payload),
        via = via_arg,
    );
    let r = root_exec(&cmd, 60_000, 64 * 1024);
    audit(
        "inject_hooks.inyectar",
        &json!({"pid": pid_real, "via": via_arg, "rc": r.code}),
    );
    // The injector writes JSON: an attempt is made to parse (the `2>&1` can introduce noise).
    let texto = r.stdout.trim();
    let informe: Value = match serde_json::from_str::<Value>(texto) {
        Ok(v) => v,
        Err(_) => json!({"ok": false, "error": "salida_no_json", "salida": texto}),
    };
    json!({
        "ok": informe.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        "pid": pid_real,
        "payload": ruta_payload,
        "variante": format!("{:?}", variante),
        "informe": informe,
        "stderr": r.stderr,
    })
}

/// Leave the payload of a variant in the **private** directory of the app
/// (the only thing the target process can read) and returns its path.
///
/// If it is not there, it is **downloaded from the release** (verifying its sha256) and
/// escribe troceado (`fs_write` trocea: son 3 MB).
fn payload_para_inyectar(pkg: &str, variante: VariantePayload) -> Result<String, String> {
    let privado = payload_privado_para(pkg, variante);
    let remoto = payload_remoto_para(variante);
    let cual = root_exec(
        &format!(
            "for f in {a} {b}; do [ -f \"$f\" ] && echo $f; done",
            a = sh_quote(&privado),
            b = sh_quote(&remoto),
        ),
        20_000,
        2048,
    );
    if let Some(l) = cual
        .stdout
        .lines()
        .map(|l| l.trim())
        .find(|l| l.ends_with(".so"))
    {
        if l == privado {
            return Ok(privado);
        }
    }
    // It is not there (or it is only in the reference path, which the app cannot
    // read): the binary is obtained and written to the private one.
    let (base64, _origen) = asegurar_payload_local("", variante).map_err(|e| {
        format!(
            "el payload de {:?} no está en {} ni en {} y no se pudo descargar: {}",
            variante, privado, remoto, e
        )
    })?;
    let r = fs_write(&privado, &base64, true, &perm_payload(), false);
    if !r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Err(format!(
            "no se pudo escribir el payload en {}: {}",
            privado, r
        ));
    }
    let fix = format!(
        "restorecon {d} 2>&1; chown -R {uid}:{gid} {dir} 2>&1; chmod {perm} {d} 2>&1",
        d = sh_quote(&privado),
        uid = sh_quote(&uid_de(pkg)),
        gid = sh_quote(&gid_de(pkg)),
        dir = sh_quote(&format!("/data/data/{}/files/megadaemon", pkg)),
        perm = perm_payload(),
    );
    let _ = root_exec(&fix, 30_000, 2048);
    Ok(privado)
}

/// Hooks NDJSON candidates: those from the payload + the live measurements.
///
/// MEASURED (2026-11-26, mobile, REAL injection in the LS of Antigravity): the
/// payload ended up writing to
/// `/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson` — the `tmp_dir`
/// that frida-gum sees **within** the app process, with the UID in the
/// name.  The READER candidates did not include that name ⇒, with the
/// payload dumping live data, `leer` answered "sin_ndjson".
///
/// The list replicates `hooks_payload::candidatas_ndjson` (the one with the payload) more
/// the variants with UID that the payload uses when the process runs as the
/// app.
pub fn candidatas_hooks(pkg: &str, uid: &str) -> Vec<String> {
    vec![
        ndjson_remoto(),
        "/data/local/tmp/megadaemon/state/hooks.ndjson".to_string(),
        format!("/data/local/tmp/megadaemon/state/hooks-{uid}.ndjson"),
        format!("/data/local/tmp/hooks-{uid}.ndjson"),
        format!("/data/user/0/{pkg}/cache/megadaemon-hooks.ndjson"),
        format!("/data/data/{pkg}/cache/megadaemon-hooks.ndjson"),
        format!("/data/data/{pkg}/files/megadaemon/hooks.ndjson"),
        format!("/data/user/0/{pkg}/files/megadaemon/hooks.ndjson"),
        // MEASURED (2026-11-26): the `tmp_dir` of the instrumented process, with UID.
        format!("/data/user/0/{pkg}/cache/megadaemon-hooks-{uid}.ndjson"),
        format!("/data/data/{pkg}/cache/megadaemon-hooks-{uid}.ndjson"),
        format!("/data/local/tmp/megadaemon/megadaemon-hooks-{uid}.ndjson"),
        format!("/data/local/tmp/megadaemon-hooks-{uid}.ndjson"),
    ]
}

/// `leer`: the last lines of the hooks NDJSON.
fn leer(paquete: &str, lineas: usize) -> Value {
    let pkg = descubrir_paquete(paquete);
    let uid = uid_de(&pkg);
    let candidatos = candidatas_hooks(&pkg, &uid);
    let mut lista = String::new();
    let mut encontrado: Option<String> = None;
    for c in &candidatos {
        let r = root_exec(
            &format!(
                "if [ -f {f} ]; then tail -n {n} {f}; fi",
                f = sh_quote(c),
                n = lineas
            ),
            30_000,
            512 * 1024,
        );
        if !r.stdout.trim().is_empty() {
            encontrado = Some(c.clone());
            lista.push_str(&r.stdout);
            break;
        }
    }
    // Safety net: if no exact candidate exists, the plausible
    // directories are SWEPT looking for any `*hooks*.ndjson`.  MEASURED
    // (2026-11-26): The name that the payload chooses depends on the `tmp_dir` that
    // sees frida-gum within the process ⇒ it cannot be guessed a priori.
    if encontrado.is_none() {
        let barrido = format!(
            "for d in {dirs}; do ls -1 \"$d\" 2>/dev/null | grep -i 'hooks.*\\.ndjson' | while read -r n; do echo \"$d/$n\"; done; done",
            dirs = [
                format!("/data/user/0/{}/cache", pkg),
                format!("/data/data/{}/cache", pkg),
                format!("/data/user/0/{}/files/megadaemon", pkg),
                "/data/local/tmp/megadaemon/state".to_string(),
                "/data/local/tmp".to_string(),
                crate::state_dir::state_dir(),
            ]
            .iter()
            .map(|d| sh_quote(d))
            .collect::<Vec<_>>()
            .join(" ")
        );
        let r = root_exec(&barrido, 30_000, 64 * 1024);
        for ruta in r.stdout.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            if candidatos.iter().any(|c| c == ruta) {
                continue;
            }
            let t = root_exec(
                &format!(
                    "if [ -f {f} ]; then tail -n {n} {f}; fi",
                    f = sh_quote(ruta),
                    n = lineas
                ),
                30_000,
                512 * 1024,
            );
            if !t.stdout.trim().is_empty() {
                encontrado = Some(ruta.to_string());
                lista.push_str(&t.stdout);
                break;
            }
        }
    }
    match encontrado {
        Some(ruta) => json!({
            "ok": true,
            "fichero": ruta,
            "lineas": lineas,
            "ndjson": lista,
        }),
        None => json!({
            "ok": false,
            "error": "sin_ndjson",
            "hint": "there is no hooks NDJSON: the payload was not injected or the process wrote nothing",
            "candidatos": candidatos,
        }),
    }
}

/// Local routes where an artifact (payload or injector) may be.
///
/// An explicit path is accepted; if not, the state directory is searched
/// of the daemon with **all** possible names: the release publishes them with
/// the asset suffix (`hooks-payload-arm64`, `md-inject-arm64`) and the
/// operator may have renamed them.
fn rutas_lib_local(lib_path: &str, nombres: &[&str]) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if !lib_path.trim().is_empty() {
        out.push(std::path::PathBuf::from(lib_path.trim()));
        return out;
    }
    let dir = crate::state_dir::state_dir();
    for n in nombres {
        out.push(std::path::Path::new(&dir).join(n));
        out.push(std::path::Path::new(&dir).join("hooks").join(n));
    }
    out
}

/// Loads a local file and returns it in base64.
///
/// `extra` are ADDITIONAL paths where that specific binary is searched for
/// (They do NOT mix between binaries: the payload and the injector have names
/// different and one cannot end up installed in the other's place).
fn bin_local(
    ruta: &str,
    nombres: &[&str],
    extra: &[std::path::PathBuf],
) -> Result<(String, String), String> {
    use base64ct::Encoding;
    let mut candidatas = rutas_lib_local(ruta, nombres);
    candidatas.extend(extra.iter().cloned());
    for candidata in candidatas {
        if let Ok(bytes) = std::fs::read(&candidata) {
            let b64 = base64ct::Base64::encode_string(&bytes);
            return Ok((b64, candidata.to_string_lossy().to_string()));
        }
    }
    Err(format!(
        "no se encuentra {} localmente (indica 'lib_path' o 'bin_path')",
        nombres.join(" / ")
    ))
}

/// The payload (the hooks `.so`).
///
/// MEASURED (2026-11-26, mobile): the payload was NOT in the `state_dir` (the
/// daemon installs it EMBEDDED at
/// `/data/local/tmp/megadaemon/hooks-payload.so`, see
/// `hooks_payload::RUTA_PAYLOAD`) ⇒ the search failed with "no se
/// encuentra hooks-payload-arm64.so localmente" and the instrumentation could not be
/// installed.  Now it is also searched there.
fn lib_local(ruta: &str) -> Result<(String, String), String> {
    bin_local(
        ruta,
        &["hooks-payload-arm64.so", "hooks-payload-arm64"],
        &[
            std::path::PathBuf::from(crate::hooks_payload::RUTA_PAYLOAD),
            std::path::PathBuf::from(payload_remoto()),
        ],
    )
}

/// The injector (`md-inject`).
fn injector_local(ruta: &str) -> Result<(String, String), String> {
    bin_local(
        ruta,
        &["md-inject-arm64", "md-inject"],
        &[
            std::path::PathBuf::from(dir_remoto()).join("md-inject-arm64"),
            std::path::PathBuf::from(inyector_remoto()),
        ],
    )
}

/// Ensures that there is a local payload of a variant, **downloading it from
/// release** if it is missing (or if its sha256 does not match the current release).
///
/// MEASURED (2026-11-26, mobile): **glibc** payload does not fit in the binary
/// main (they are 3 MB of gum) ⇒ it is downloaded from the release, with its `.sha256`,
/// Just like it is done with the injector.
fn asegurar_payload_local(
    ruta: &str,
    variante: VariantePayload,
) -> Result<(String, String), String> {
    // 1) Explicit operator route: respected as is.
    if !ruta.trim().is_empty() {
        let p = std::path::PathBuf::from(ruta.trim());
        if let Ok(bytes) = std::fs::read(&p) {
            use base64ct::Encoding;
            return Ok((
                base64ct::Base64::encode_string(&bytes),
                p.to_string_lossy().to_string(),
            ));
        }
    }
    let release = crate::self_update::url_release();
    let url = format!("{}/{}", release, variante.asset());
    let url_sha = format!("{url}.sha256");
    let nombres = [variante.nombre(), variante.asset()];
    // MEASURED (2026-11-26, mobile): the asset may NOT be in the release that
    // now it is the "latest" (the releases overlap and the "latest" changes
    // with any push).  If the `.sha256` cannot be fetched, the
    // payload that is already on the mobile (validated when downloaded).
    let texto_sha = match crate::self_update::descargar_texto(&url_sha) {
        Ok(t) => t,
        Err(e) => {
            if let Ok((b64, origen)) = bin_local(
                "",
                &nombres,
                &[std::path::PathBuf::from(payload_remoto_para(variante))],
            ) {
                return Ok((b64, origen));
            }
            return Err(format!("descargar {url_sha}: {}", e));
        }
    };
    let esperado = crate::self_update::parsear_sha256(&texto_sha)
        .ok_or_else(|| format!("{url_sha} no trae un sha256 legible"))?;
    // 2) Local: only valid if your sha256 is the one from the CURRENT release.
    if let Ok((b64, origen)) = bin_local(
        "",
        &nombres,
        &[std::path::PathBuf::from(payload_remoto_para(variante))],
    ) {
        if let Ok(bytes) = std::fs::read(&origen) {
            if sha256_hex(&bytes).eq_ignore_ascii_case(&esperado) {
                return Ok((b64, origen));
            }
        }
    }
    // 3) Download from the release and verify.
    let bytes =
        crate::self_update::descargar_bytes(&url).map_err(|e| format!("descargar {url}: {e}"))?;
    let real = sha256_hex(&bytes);
    if !real.eq_ignore_ascii_case(&esperado) {
        return Err(format!(
            "sha256 del payload {} NO coincide: esperado {esperado}, real {real}",
            variante.asset()
        ));
    }
    let destino = std::path::PathBuf::from(dir_remoto()).join(variante.asset());
    if let Some(dir) = destino.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&destino, &bytes).map_err(|e| format!("{}: {e}", destino.display()))?;
    set_modo(&destino, 0o700);
    use base64ct::Encoding;
    Ok((
        base64ct::Base64::encode_string(&bytes),
        destino.to_string_lossy().to_string(),
    ))
}

/// Ensure there is a local injector, **unloading it from the release** if
/// is missing.
///
/// MEASURED (2026-11-26, mobile): the injector did NOT come in the release (the CI
/// published `channel-publish`, `md-clipboard`… but not `md-inject`) ⇒ in
/// the mobile there was no injector: no `frida` client, no `frida-server`
/// running, no Zygisk module ⇒ **the hooks payload could not be
/// inject** and there was not a single line of live data.
///
/// The `md-inject-arm64` asset is checked against its `.sha256` before
/// execute it (it is a binary that is going to be inserted into a foreign process).
fn asegurar_inyector_local(ruta: &str) -> Result<(String, String), String> {
    let release = crate::self_update::url_release();
    let url = format!("{release}/md-inject-arm64");
    let url_sha = format!("{url}.sha256");
    let texto_sha = crate::self_update::descargar_texto(&url_sha)
        .map_err(|e| format!("descargar {url_sha}: {e}"))?;
    let esperado = crate::self_update::parsear_sha256(&texto_sha)
        .ok_or_else(|| format!("{url_sha} no trae un sha256 legible"))?;
    // MEASURED (2026-11-26, mobile): the injector was downloaded ONCE and never
    // touched again ⇒ it stayed with the bugs of that release (the one that
    // read `/proc/<pid>/maps` as text, e.g.) even if the daemon was already
    // newer.  Now its sha256 is compared with that of the CURRENT release and, if it does not
    // match, it is downloaded again.
    if let Ok((b64, origen)) = injector_local(ruta) {
        if let Ok(bytes) = std::fs::read(&origen) {
            let sha_local = sha256_hex(&bytes);
            if sha_local.eq_ignore_ascii_case(&esperado) {
                return Ok((b64, origen));
            }
        }
    }
    let bytes =
        crate::self_update::descargar_bytes(&url).map_err(|e| format!("descargar {url}: {e}"))?;
    let real = sha256_hex(&bytes);
    if !real.eq_ignore_ascii_case(&esperado) {
        return Err(format!(
            "sha256 del inyector NO coincide: esperado {esperado}, real {real}"
        ));
    }
    let destino = std::path::PathBuf::from(dir_remoto()).join("md-inject-arm64");
    if let Some(dir) = destino.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&destino, &bytes).map_err(|e| format!("{}: {e}", destino.display()))?;
    set_modo(&destino, 0o700);
    use base64ct::Encoding;
    Ok((
        base64ct::Base64::encode_string(&bytes),
        destino.to_string_lossy().to_string(),
    ))
}

/// sha256 in hexadecimal of a buffer.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Set the permissions of a file (best effort).
fn set_modo(ruta: &std::path::Path, modo: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(modo));
    }
    #[cfg(not(unix))]
    let _ = (ruta, modo);
}

/// UID of the package (so that the file is readable by the app).
pub(crate) fn uid_de(paquete: &str) -> String {
    let r = root_exec(
        &format!(
            "stat -c %u {p} 2>/dev/null",
            p = sh_quote(&format!("/data/data/{}", paquete))
        ),
        20_000,
        128,
    );
    let v = r.stdout.trim().to_string();
    if v.is_empty() {
        "0".to_string()
    } else {
        v
    }
}

/// GID of the package.
fn gid_de(paquete: &str) -> String {
    let r = root_exec(
        &format!(
            "stat -c %g {p} 2>/dev/null",
            p = sh_quote(&format!("/data/data/{}", paquete))
        ),
        20_000,
        128,
    );
    let v = r.stdout.trim().to_string();
    if v.is_empty() {
        "0".to_string()
    } else {
        v
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_tool_esta_declarada_con_sus_acciones() {
        let d = tool_definition();
        assert_eq!(d["name"], "inject_hooks");
        let acciones = d["inputSchema"]["properties"]["action"]["enum"]
            .as_array()
            .expect("la acción tiene que ser un enum");
        let lista: Vec<&str> = acciones.iter().filter_map(|v| v.as_str()).collect();
        for a in ["estado", "instalar", "inyectar", "leer"] {
            assert!(lista.contains(&a), "the action {} is missing", a);
        }
        assert_eq!(d["inputSchema"]["required"][0], "action");
    }

    #[test]
    fn una_accion_desconocida_da_error_estructurado() {
        let r = dispatch(&json!({"action": "inventada"}));
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], "accion_desconocida");
        assert!(r["hint"].as_str().unwrap_or("").contains("inventada"));
    }

    #[test]
    fn sin_accion_da_error_estructurado() {
        let r = dispatch(&json!({}));
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], "falta_action");
    }

    #[test]
    fn las_candidatas_incluyen_el_nombre_real_del_payload() {
        // MEASURED (2026-11-26, mobile, REAL injection): payload wrote in
        // `/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson`.
        let c = candidatas_hooks("com.agy", "11573");
        let real = "/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson";
        assert!(
            c.iter().any(|x| x == real),
            "las candidatas no cubren {}: {:?}",
            real,
            c
        );
    }

    #[test]
    fn las_candidatas_cubren_el_doble_de_cache_con_y_sin_uid() {
        let c = candidatas_hooks("com.agy", "11573");
        for base in ["/data/user/0/com.agy/cache", "/data/data/com.agy/cache"] {
            assert!(c
                .iter()
                .any(|x| x == &format!("{base}/megadaemon-hooks.ndjson")));
            assert!(c
                .iter()
                .any(|x| x == &format!("{base}/megadaemon-hooks-11573.ndjson")));
        }
    }
}
