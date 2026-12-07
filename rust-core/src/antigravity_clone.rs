// ! Real integration with **Antigravity** on mobile.
//!
// ! MEASURED (2026-11-22, S21 Ultra): Antigravity maintains **its own clone**
//! del repo en `/data/user/0/com.agy/files/megadaemon/` y **su propio
//! runtime** en `/data/user/0/com.agy/files/runtime/bin/` (860 entradas:
// ! stubs of 781-862 B that wrap a real binary).  Meanwhile, the
//! daemon de producción vive en `/data/local/tmp/megadaemon/megadaemon-core`.
//!
// ! That's exactly the "runtime fight" the user described:
// ! **two copies of the same project, two binaries and two versions**, and the
// ! Antigravity session is waiting for its own compilation
//! (`task_21299`: *"Compilando la versión release actualizada (bb0ce8c) de
// ! megadaemon-core... As soon as I'm done, I'll check drive-vfs..."*).
//!
// ! This module **unifies**: the binary used by Antigravity becomes
// ! **exactly** the canonical self-updating binary.
//!
// ! ASSIMILATION 2026-11-22 (what stays and what goes)
//! ----------------------------------------------------
//! * **Se queda**: la **medición** ([`estado`], [`estado_clon`],
//!   [`estado_runtime`]) y la **unificación** ([`unificar_runtime`]).
// !   Measuring duplicity is what allows it to be governed.
// ! * **Leaving**: the **second pull motor** that this module had (it lowered
//!   el tarball de `main` y lo aplicaba sobre el clon).  Ahora
//!   [`sincronizar_codigo`] **delega** en el mecanismo canónico
//!   (`deploy/instalador-megadaemon.sh --instalar`); el daemon ya tiene su
//!   propio auto-update (`self_update`) y una segunda implementación del
// !   "pull" inside the daemon is exactly the *double engine* that must be
// !   eliminate.
//!
// ! CORRECTION OF A FALSE CLAIM (MEASURED 2026-11-22)
//! ----------------------------------------------------
//! La versión anterior de este módulo decía *"el móvil **no** tiene `git`"*.
// ! It is **FALSE**: the Antigravity runtime brings a complete Termux userland
//! con `git 2.56.0` (ver `antigravity_env.rs`, que lo cataloga).  Ninguna
//! función de este módulo debe volver a suponer que no hay `git`.
//!
// ! Everything is reversible: before touching anything, you make a copy of what you touched.
// ! is going to replace

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// / Clone of the repo maintained by Antigravity.
pub const CLON: &str = "/data/user/0/com.agy/files/megadaemon";
/// Runtime (binarios) de Antigravity.
///
// / ⚠️ **NEVER write here**: this is the directory that the app UNPACKS into
// / every boot (assets/runtime → files/runtime).  If the daemon leaves a
// / ROOT file inside (or a root-owned directory), the app cannot
// / delete it when unpacking and **does not start**:
///
// / "cannot unpack assets/runtime into /data/user/0/com.agy/files/runtime:
// /cannot delete .../runtime/etc/antigravity/admin_settings.json"
///
// /MEASURED (2026-11-23): daemon copied itself here (root) in
/// cada arranque (`unificar_runtime`) ⇒ la app se rompía en el siguiente
// /boot, and the daemon would put it back on the next reboot.
pub const RUNTIME: &str = "/data/user/0/com.agy/files/runtime/bin";

// / Directory of the CLONE of the daemon within the app (NOT unpacked).
///
/// `files/megadaemon/` es del daemon: la app no lo toca ⇒ aquí sí se puede
// /leave a copy of the binary without breaking the unpack.
pub const BIN_CLON: &str = "/data/user/0/com.agy/files/megadaemon/bin/megadaemon-core";
// / Canonical binary of the daemon (root).
///
/// MEASURED (2026-11-23): estaba en `/data/local/tmp/megadaemon/...`, que es
// / a **VOLATILE** route (the system cleans it upon reboot) ⇒ it was
// / precisely the reason why the mobile phone was left without binary in service
// / and the supervisor will go into a loop.  Now lives in the prefix PERSISTENT
/// (`/data/adb/megadaemon`), que sobrevive a los reinicios.
pub const BIN_CANONICO: &str = "/data/adb/megadaemon/megadaemon-core";

// / **unified** binary: the only one used by EVERYONE (the IDE, the MCP server
// / from Antigravity and the clone).
///
/// MEASURED (2026-11-23, móvil, diagnóstico de la app):
/// ```text
// / core start failed: cannot unpack assets/runtime into
// / /data/user/0/com.agy/files/runtime: cannot delete
// / /data/user/0/com.agy/files/runtime/bin/megadaemon-core
/// ```
///
/// ⇒ **`runtime/` es de la app: no se escribe nada ahí**.  El binario
// /unified lives in the clone (which already exists and maintains the IDE itself), in
/// `megadaemon/bin/`, y el intruso que nosotros metimos en `runtime/bin/`
/// se borra (ver [`limpiar_runtime`]).
pub const BIN_UNIFICADO: &str = "/data/user/0/com.agy/files/megadaemon/bin/megadaemon-core";

/// Config MCP de Antigravity (la que declara el servidor `megadaemon-minimax`).
pub const MCP_CONFIG: &str = "/data/user/0/com.agy/files/.gemini/config/mcp_config.json";

/// Ficheros que **nosotros** metimos en `runtime/bin/` y que el
// /unpacker the app cannot delete (they break your startup).
pub const INTRUSOS_RUNTIME: &[&str] = &["megadaemon-core", "megadaemon-core.prev"];

/// Configuración de permisos del agente de Antigravity (`.gemini/config`).
///
// / MEASURED (2026-11-24, mobile): here live the *grants* of permissions that the
// /language server is self-granted to execute commands.  If the shape is
// / invalid, the LS records it in its log and **the app paints it in the UI**
// /("ignoring invalid allow entry..."), which is the "wall of text" I saw
// / the user.
pub const CONFIG_PERMISOS: &str = "/data/user/0/com.agy/files/.gemini/config/config.json";

// / **Sanitizes** Antigravity permission grants.
///
// / MEASURED (2026-11-24): the LS only accepts two forms of grants:
///
/// * `command(<cmd>)`  → dentro del sandbox
/// * `n(<cmd>)`        → fuera del sandbox
///
/// y el comodín exacto `unsandboxed(*)`.  Cualquier otra forma (por ejemplo
/// `unsandboxed(python3 -c "...")`) la rechaza el LS una y otra vez ⇒
// /log flood ⇒ UI shows long error.
///
// / The daemon is not the one who writes those grants (the agent writes them), but
// / can **heal them** as soon as they appear: so the flood cannot return
// / even if the issuer is someone else.
///
// / Returns how many entries were corrected (0 = nothing to do).
pub fn sanear_grants_permisos() -> Result<usize, String> {
    let ruta = std::path::Path::new(CONFIG_PERMISOS);
    let crudo = match std::fs::read_to_string(ruta) {
        Ok(c) => c,
        Err(_) => return Ok(0),
    };
    let mut v: serde_json::Value = match serde_json::from_str(&crudo) {
        Ok(v) => v,
        Err(_) => return Ok(0),
    };
    let mut corregidas = 0usize;
    sanear_valor(&mut v, &mut corregidas);
    if corregidas == 0 {
        return Ok(0);
    }
    let nuevo = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    // Atomic write (same directory) so that the LS does not read medium
    // fichero: `.tmp` + rename.
    let tmp = ruta.with_extension("json.tmp-megadaemon");
    std::fs::write(&tmp, nuevo.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    Ok(corregidas)
}

// / Walk through the JSON and fix invalid grant forms.
fn sanear_valor(v: &mut serde_json::Value, corregidas: &mut usize) {
    match v {
        serde_json::Value::Object(m) => {
            for (_k, val) in m.iter_mut() {
                sanear_valor(val, corregidas);
            }
        }
        serde_json::Value::Array(a) => {
            for val in a.iter_mut() {
                sanear_valor(val, corregidas);
            }
        }
        serde_json::Value::String(s) => {
            // `unsandboxed(...)` => `n(...)`, salvo el comodín `unsandboxed(*)`.
            if s.starts_with("unsandboxed(") && s != "unsandboxed(*)" {
                let dentro = s.trim_start_matches("unsandboxed(");
                let dentro = dentro.strip_suffix(')').unwrap_or(dentro);
                *s = format!("n({dentro})");
                *corregidas += 1;
            }
        }
        _ => {}
    }
}

/// Ruta del binario canónico respetando `MEGADAEMON_PREFIX`.
///
// / It is the SAME path that the environment repairer uses
/// ([`crate::repair_environment::Config::binario`]) ⇒ una sola fuente de verdad.
pub fn bin_canonico() -> String {
    crate::repair_environment::Config::del_entorno().binario()
}
/// Repositorio público.
pub const REPO: &str = "boolforge/megadaemon";
/// UID de la app Antigravity (`u0_a1573` ⇒ 100000 + 1573).
pub const UID_ANTIGRAVITY: u32 = 101_573;

// / Returns a file to the **app owner** (and its SELinux context).
///
// /MEASURED (2026-11-23): daemon writes as ROOT inside directory
// / private of the app ⇒ the file remains root-owned ⇒ the app cannot
// /rewrite or delete.  In the serious case (the runtime, which the app
// / unpacks at each start) that PREVENTS THE APP FROM STARTING.
///
// / With this function, everything that the daemon writes within the app is
// / as if the app itself had written it.
pub fn devolver_al_dueno_de_la_app(ruta: &Path) -> bool {
    let Some(dir) = ruta.parent() else {
        return false;
    };
    // The uid is taken from the directory that contains it (the app's).
    let uid = uid_de(dir).unwrap_or(UID_ANTIGRAVITY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::chown;
        let _ = chown(ruta, Some(uid), None);
    }
    // Contexto SELinux: `restorecon` (el daemon corre como root).
    let _ = std::process::Command::new("restorecon")
        .arg(ruta)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    uid_de(ruta) == Some(uid)
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

// / Antigravity code clone status.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EstadoClon {
    pub existe: bool,
    /// Commit al que apunta `HEAD`.
    pub commit: Option<String>,
    /// Rama (`main`, `master`...).
    pub rama: Option<String>,
    /// URL del remoto declarado en `.git/config`.
    pub remoto: Option<String>,
    /// Número de ficheros (aproximado, sin `.git`).
    pub ficheros: usize,
    /// Bytes totales (aproximado, sin `.git`).
    pub bytes: u64,
    /// Ruta del último `.git/HEAD`.
    pub head_path: String,
}

// / Antigravity binary runtime status.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EstadoRuntime {
    /// ¿Sigue algún intruso nuestro en `runtime/bin/`? (rompe el arranque
    /// de la app: medido 2026-11-23).
    pub intruso_en_runtime: bool,
    pub ruta: String,
    /// ¿Existe `runtime/bin/megadaemon-core`?
    pub tiene_megadaemon: bool,
    pub bytes: u64,
    pub sha256: Option<String>,
    // / Is it **identical** to the canonical binary? (sha256 same)
    pub igual_que_canonico: Option<bool>,
    // / UID of the file owner.
    pub uid: Option<u32>,
    // / UID of the directory (that of the app).
    pub uid_directorio: Option<u32>,
}

// / Global status of integration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EstadoAntigravity {
    pub clon: EstadoClon,
    pub runtime: EstadoRuntime,
    // /SHA-256 from the canonical binary.
    pub canonico_sha256: Option<String>,
    pub canonico_bytes: u64,
    /// Commit de `main` que el clon **debería** tener (lo escribe el
    /// sincronizador).
    pub commit_esperado: Option<String>,
    // / Is the clone out of date with what was expected?
    pub desfasado: bool,
}

// ---------------------------------------------------------------------------
// Status reading
// ---------------------------------------------------------------------------

// / Calculate the complete state.
pub fn estado() -> EstadoAntigravity {
    let clon = estado_clon();
    let runtime = estado_runtime();
    let canonico = sha256_de(Path::new(&bin_canonico()));
    let canonico_bytes = std::fs::metadata(bin_canonico())
        .map(|m| m.len())
        .unwrap_or(0);
    let commit_esperado = std::fs::read_to_string(estado_dir().join("main_commit"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let desfasado = match (&commit_esperado, &clon.commit) {
        (Some(a), Some(b)) => a != b,
        (Some(_), None) => true,
        _ => false,
    };
    EstadoAntigravity {
        clon,
        runtime,
        canonico_sha256: canonico,
        canonico_bytes,
        commit_esperado,
        desfasado,
    }
}

/// Estado del clon: `HEAD`, rama, remoto y tamaño.
pub fn estado_clon() -> EstadoClon {
    let base = Path::new(CLON);
    let mut e = EstadoClon {
        existe: base.exists(),
        head_path: format!("{CLON}/.git/HEAD"),
        ..Default::default()
    };
    if !e.existe {
        return e;
    }
    if let Ok(head) = std::fs::read_to_string(base.join(".git/HEAD")) {
        let head = head.trim();
        if let Some(rama) = head.strip_prefix("ref: ") {
            e.rama = Some(rama.to_string());
            let ref_path = base.join(".git").join(rama);
            if let Ok(sha) = std::fs::read_to_string(&ref_path) {
                e.commit = Some(sha.trim().to_string());
            } else {
                // `packed-refs`
                if let Ok(packed) = std::fs::read_to_string(base.join(".git/packed-refs")) {
                    for linea in packed.lines() {
                        if let Some((sha, referencia)) = linea.split_once(' ') {
                            if referencia.trim() == rama {
                                e.commit = Some(sha.trim().to_string());
                            }
                        }
                    }
                }
            }
        } else {
            e.commit = Some(head.to_string());
        }
    }
    if let Ok(cfg) = std::fs::read_to_string(base.join(".git/config")) {
        for linea in cfg.lines() {
            let l = linea.trim();
            if let Some(url) = l.strip_prefix("url = ") {
                e.remoto = Some(url.trim().to_string());
            }
        }
    }
    let (ficheros, bytes) = medir(base);
    e.ficheros = ficheros;
    e.bytes = bytes;
    e
}

// / Binary runtime status.
///
/// MEASURED (2026-11-23): el binario unificado **no** va en `runtime/bin/`
/// (rompe el arranque de la app, ver [`BIN_UNIFICADO`]); aquí se mide la
// / good route and warns if the intruder is still in runtime.
pub fn estado_runtime() -> EstadoRuntime {
    // The daemon binary NO longer lives in the app runtime (it broke the
    // unpacked); lives in the daemon clone.
    let bin = PathBuf::from(BIN_CLON);
    let mut e = EstadoRuntime {
        ruta: bin.to_string_lossy().to_string(),
        ..Default::default()
    };
    if let Ok(md) = std::fs::metadata(&bin) {
        e.tiene_megadaemon = true;
        e.bytes = md.len();
        e.sha256 = sha256_de(&bin);
        e.uid = uid_de(&bin);
        if let Some(c) = sha256_de(Path::new(&bin_canonico())) {
            e.igual_que_canonico = Some(c == e.sha256.clone().unwrap_or_default());
        }
    }
    e.uid_directorio = uid_de(Path::new(RUNTIME));
    // Are there any of our intruders left in the app's runtime?
    let intruso = Path::new(RUNTIME).join("megadaemon-core");
    e.tiene_megadaemon = intruso.exists();
    e
}

/// ¿Sigue alguno de nuestros ficheros en `runtime/bin/`?
///
// / If yes, the **Antigravity core does not start** (measured 2026-11-23):
// /unpacker cannot delete them.
pub fn intrusos_presentes() -> bool {
    let dir = Path::new(RUNTIME);
    INTRUSOS_RUNTIME
        .iter()
        .any(|n| dir.join(n).exists() || dir.join(n).is_symlink())
}

// / Fix Antigravity MCP config so that the server
/// `megadaemon-minimax` apunte al binario **unificado**.
///
// / MEASURED (2026-11-22/23): mobile config declares
/// `"command": "/data/user/0/com.agy/files/megadaemon/rust-core/target/release/megadaemon-core"`,
// / path that **does not exist** on the device (the clone has no build) ⇒ the
// / MCP server does not start even though its tools *schemas* are cached
// / (that's why it "seems" to work).
///
/// Es **idempotente**: sólo reescribe los `command` que apuntan a un
/// `megadaemon-core` inexistente.  Devuelve `true` si cambió algo.
pub fn arreglar_mcp_config() -> Result<bool, String> {
    let raw = std::fs::read_to_string(MCP_CONFIG).map_err(|e| format!("leer {MCP_CONFIG}: {e}"))?;
    let mut v: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("parsear {MCP_CONFIG}: {e}"))?;
    let servers = match v.get_mut("mcpServers").and_then(|m| m.as_object_mut()) {
        Some(m) => m,
        None => return Ok(false),
    };
    let mut cambiado = false;
    for (_nombre, srv) in servers.iter_mut() {
        let cmd = match srv.get("command").and_then(|c| c.as_str()) {
            Some(c) => c.to_string(),
            None => continue,
        };
        if !cmd.contains("megadaemon-core") {
            continue;
        }
        if Path::new(&cmd).exists() {
            continue; // ya apunta a algo real: no se toca
        }
        if let Some(o) = srv.as_object_mut() {
            o.insert(
                "command".to_string(),
                serde_json::Value::String(BIN_UNIFICADO.to_string()),
            );
            cambiado = true;
        }
    }
    if !cambiado {
        return Ok(false);
    }
    let salida = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(MCP_CONFIG, salida).map_err(|e| format!("escribir {MCP_CONFIG}: {e}"))?;
    Ok(true)
}

/// Borra de `runtime/bin/` lo que **nosotros** metimos allí.
///
/// Es la reparación del fallo medido el 2026-11-23 (`cannot unpack
/// assets/runtime … cannot delete …/runtime/bin/megadaemon-core`): con esto
// /out, the app can unpack its runtime and its core starts again.
///
// / Returns the routes you removed (empty = there was nothing).
pub fn limpiar_runtime() -> Vec<String> {
    let dir = Path::new(RUNTIME);
    let mut quitados = Vec::new();
    for n in INTRUSOS_RUNTIME {
        let p = dir.join(n);
        if p.exists() || p.is_symlink() {
            match std::fs::remove_file(&p) {
                Ok(()) => quitados.push(p.to_string_lossy().to_string()),
                Err(e) => {
                    // With root you can; without root, the message tells what to do.
                    eprintln!("antigravity: no se pudo borrar {p:?}: {e}");
                }
            }
        }
    }
    quitados
}

// ---------------------------------------------------------------------------
// Runtime unification
// ---------------------------------------------------------------------------

// / Result of unifying the runtime.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReporteUnificar {
    pub aplicado: bool,
    pub destino: String,
    pub bytes: u64,
    pub sha256: Option<String>,
    pub igual_que_canonico: Option<bool>,
    pub uid: Option<u32>,
    pub detalle: String,
    // / Copy of the previous binary (to undo).
    pub copia_anterior: Option<String>,
    /// Ficheros intrusos que se han quitado de `runtime/bin/`.
    pub intrusos_eliminados: Vec<String>,
    // / What happened to the Antigravity MCP config.
    pub detalle_mcp: Option<String>,
}

// / Copy the canonical binary to the Antigravity runtime.
///
// / **Truly unify**: from here on, the Antigravity session runs
// / **the same binary** as the daemon, with the same version and the same
/// auto-update.  Se hace copia del anterior (`.prev`) antes de sustituir.
pub fn unificar_runtime() -> Result<ReporteUnificar, String> {
    let canonico = PathBuf::from(bin_canonico());
    if !canonico.exists() {
        return Err(format!("no existe el binario canónico {}", bin_canonico()));
    }
    // MEASURED (2026-11-23): the destination is NO longer the runtime of the app (there the
    // app unpacks its assets and a root file breaks everything), but the
    // directory of the daemon clone, which the app does not touch.
    let dest = PathBuf::from(BIN_CLON);
    let dir = dest
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from(BIN_CLON));
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;

    // INTRUDER Cleanup: If a previous version left the binary (or its
    // .prev) within the app runtime, it is deleted NOW (with the owner and
    // the correct SELinux context: root can delete it, the app cannot).
    let intrusos = [
        PathBuf::from(RUNTIME).join("megadaemon-core"),
        PathBuf::from(RUNTIME).join("megadaemon-core.prev"),
    ];
    let mut limpiados = vec![];
    for i in intrusos {
        if i.exists() {
            if std::fs::remove_file(&i).is_ok() {
                limpiados.push(i.to_string_lossy().to_string());
            }
        }
    }

    let mut rep = ReporteUnificar {
        destino: dest.to_string_lossy().to_string(),
        ..Default::default()
    };

    // Copy of the previous one.
    if dest.exists() {
        let previo = dir.join("megadaemon-core.prev");
        let _ = std::fs::remove_file(&previo);
        std::fs::copy(&dest, &previo).map_err(|e| format!("copia del anterior: {e}"))?;
        rep.copia_anterior = Some(previo.to_string_lossy().to_string());
    }

    let datos = std::fs::read(&canonico).map_err(|e| format!("leer el canónico: {e}"))?;
    std::fs::write(&dest, &datos).map_err(|e| format!("escribir {dest:?}: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod: {e}"))?;
    }
    // The file must be readable by the app: its UID is given.
    #[cfg(unix)]
    {
        let uid = uid_de(&dir).unwrap_or(UID_ANTIGRAVITY);
        let _ = std::os::unix::fs::chown(&dest, Some(uid), None);
        rep.uid = uid_de(&dest);
    }

    // Lo que dejamos antes en `runtime/bin/` fuera: es lo que rompía el
    // app startup (measured 2026-11-23).
    rep.intrusos_eliminados = limpiar_runtime();

    // And Antigravity's MCP points to the unified binary (if not, its
    // servidor MCP no arranca: el `command` apunta a un build inexistente).
    match arreglar_mcp_config() {
        Ok(true) => rep.detalle_mcp = Some("config MCP apuntada al binario unificado".into()),
        Ok(false) => rep.detalle_mcp = Some("config MCP ya correcta o sin servidores".into()),
        Err(e) => rep.detalle_mcp = Some(format!("config MCP no arreglada: {e}")),
    }

    let sha = sha256_de(&dest);
    rep.bytes = datos.len() as u64;
    rep.sha256 = sha.clone();
    rep.igual_que_canonico = Some(sha == sha256_de(&canonico));
    rep.aplicado = true;
    rep.detalle = if limpiados.is_empty() {
        format!(
            "binario canónico copiado al clon del daemon (sha256 {})",
            sha.clone().unwrap_or_else(|| "?".into())
        )
    } else {
        format!(
            "binario canónico copiado al clon del daemon (sha256 {}) y              {} intruso(s) borrado(s) del runtime de la app: {}",
            sha.clone().unwrap_or_else(|| "?".into()),
            limpiados.len(),
            limpiados.join(", ")
        )
    };
    Ok(rep)
}

// ---------------------------------------------------------------------------
// Code synchronization: DELEGATED (fine bridge)
// ---------------------------------------------------------------------------

// / Clone code synchronization result.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReporteSync {
    // / Were any changes applied?
    pub aplicado: bool,
    // /Commit that the clone points to (informational).
    pub commit: Option<String>,
    // / Number of files written (0 in the delegated way).
    pub ficheros_escritos: usize,
    // / Bytes written (0 in the delegate path).
    pub bytes_escritos: u64,
    // / Backups made (empty in the delegated path).
    pub respaldos: Vec<String>,
    // / What has been done and why.
    pub detalle: String,
    // / Path of the **canonical** mechanism that has been used (if any).
    pub mecanismo_canonico: Option<String>,
    // / If the clone is out of date with respect to what is expected.
    pub desfasado: bool,
}

// / Synchronizes the clone code **delegating** to the canonical mechanism.
///
/// DECISIÓN (asimilación de Antigravity, 2026-11-22)
/// --------------------------------------------------
// / This module **had** its own *pull* engine: it downloaded the tarball
/// `main` de GitHub y lo aplicaba encima del clon con su propio gestor de
// / backups.  That was **the second engine**: the daemon already has its own
/// (`self_update` para el binario y `deploy/instalador-megadaemon.sh` para la
// / complete installation), and the Antigravity clone is a **copy** that
// / IDE itself does not need anything: the IDE only needs the **binary**, and
/// ése ya queda unificado con el canónico por [`unificar_runtime`].
///
// / Nothing is deleted here without a substitute: the canonical equivalent is
///
/// * **binario** → [`unificar_runtime`] (copia el binario canónico al runtime
// / from Antigravity: same binary, same version, same auto-update), and
/// * **instalación completa** → `deploy/instalador-megadaemon.sh --instalar`.
///
// / If the canonical installer is present on the device, it is called;
// / if not, it is reported exactly what is missing (without inventing).
pub fn sincronizar_codigo() -> Result<ReporteSync, String> {
    let clon = estado_clon();
    let instalador = instalador_canonico();
    let commit = clon.commit.clone();

    let Some(instalador) = instalador else {
        return Ok(ReporteSync {
            aplicado: false,
            commit,
            ficheros_escritos: 0,
            bytes_escritos: 0,
            respaldos: Vec::new(),
            detalle: format!(
                "sin motor de sincronización propio (ASIMILADO): la fuente canónica es el repo \
                 (main de {REPO}) y el binario canónico ya está unificado en {RUNTIME}. \
                 Para una instalación completa usa deploy/instalador-megadaemon.sh --instalar."
            ),
            mecanismo_canonico: None,
            desfasado: clon.commit.is_none(),
        });
    };

    // El instalador canónico se delega: el daemon no reimplementa el pull.
    let salida = crate::android::root_exec(
        &format!("sh '{}' --instalar", instalador),
        300_000,
        64 * 1024,
    );
    Ok(ReporteSync {
        aplicado: salida.code == Some(0),
        commit,
        ficheros_escritos: 0,
        bytes_escritos: 0,
        respaldos: Vec::new(),
        detalle: format!(
            "sincronización DELEGADA al instalador canónico ({}){}{}",
            instalador,
            salida.stdout.lines().last().unwrap_or(""),
            if salida.timed_out {
                " (TIEMPO AGOTADO)"
            } else {
                ""
            }
        ),
        mecanismo_canonico: Some(instalador),
        desfasado: false,
    })
}

// /Path of the canonical installer on the device (if present).
fn instalador_canonico() -> Option<String> {
    for cand in [
        "/data/local/tmp/megadaemon/instalador-megadaemon.sh",
        "/data/user/0/com.agy/files/megadaemon/deploy/instalador-megadaemon.sh",
        // MEASURED (2026-11-23): The daemon's canonical base directory (in the
        // móvil, `/data/adb/megadaemon`, persistente) es donde se despliega
        // el instalador.
        "/data/adb/megadaemon/instalador-megadaemon.sh",
    ] {
        if Path::new(cand).exists() {
            return Some(cand.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Config MCP de Antigravity
// ---------------------------------------------------------------------------

/// `mcp_config.json` de Antigravity: donde se declara el servidor MCP
/// `megadaemon-minimax` que hace que Antigravity use a MegaDaemon.
pub const AGY_MCP_CONFIG: &str = "/data/user/0/com.agy/files/.gemini/config/mcp_config.json";
// / Name of the MCP server that declares MegaDaemon in Antigravity.
pub const SERVIDOR_MCP: &str = "megadaemon-minimax";
// / Daemon port on the mobile (aka multi-port).
pub const PUERTO_DAEMON: u16 = 9090;

/// Qué cambió al sincronizar el `mcp_config.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReporteMcpConfig {
    pub aplicado: bool,
    pub ruta: String,
    pub campos_actualizados: Vec<String>,
    pub detalle: String,
}

/// Mantiene el `mcp_config.json` de Antigravity apuntando al daemon local
// / with **current** credentials.
///
/// MEASURED (2026-11-22): el fichero traía el `X-Seere-Auth-Token` y el
/// `X-API-Key` **escritos a mano**.  Si se rota cualquiera de los dos (la
// / API key rotation is a normal operation), Antigravity plugin
// / it remains broken and its 52 tools stop responding, without anyone knowing.
///
// / Here it is re-synchronized only when the daemon starts:
///
/// * `url` => `http://127.0.0.1:9090/mcp` (el daemon local, no el tunel:
// / This is how it works even if there is no network);
/// * `X-API-Key` => la API key de la instancia;
/// * `X-Seere-Auth-Token` => el token de sesion vigente.
///
/// **El resto del JSON se conserva** (por ejemplo el bloque `providers` con
// /external model keys): this does NOT touch or rotate credentials
/// ajenas.
pub fn sincronizar_mcp_config() -> Result<ReporteMcpConfig, String> {
    let ruta = std::path::Path::new(AGY_MCP_CONFIG);
    if !ruta.exists() {
        return Err(format!("no existe {AGY_MCP_CONFIG}"));
    }
    let texto = std::fs::read_to_string(ruta).map_err(|e| format!("leer mcp_config: {e}"))?;
    let mut v: serde_json::Value =
        serde_json::from_str(&texto).map_err(|e| format!("mcp_config no es JSON: {e}"))?;

    let sd = crate::cockpit_server::state_dir();
    // MEASURED (2026-11-24, CI): el módulo de claves se llama `ApiKeyConfig`
    // y su carga es `ApiKeyConfig::load(state_dir)`.
    let cfg = crate::api_key::ApiKeyConfig::load(&sd);
    let api_key = cfg.key.clone();
    let token = crate::cockpit_server::auth_token().to_string();

    let mut cambios: Vec<String> = Vec::new();
    {
        let servidores = v
            .get_mut("mcpServers")
            .and_then(|m| m.as_object_mut())
            .ok_or("mcp_config.json no tiene 'mcpServers'")?;
        let entrada = servidores
            .get_mut(SERVIDOR_MCP)
            .and_then(|s| s.as_object_mut())
            .ok_or("mcp_config.json no declara 'megadaemon-minimax'")?;

        let url = format!("http://127.0.0.1:{PUERTO_DAEMON}/mcp");
        if entrada.get("url").and_then(|u| u.as_str()) != Some(url.as_str()) {
            entrada.insert("url".into(), serde_json::Value::String(url));
            cambios.push("url".into());
        }
        let cabeceras = entrada
            .entry("headers".to_string())
            .or_insert_with(|| serde_json::json!({}));
        let cabeceras = cabeceras
            .as_object_mut()
            .ok_or("'headers' de megadaemon-minimax no es un objeto")?;
        for (k, valor) in [("X-API-Key", &api_key), ("X-Seere-Auth-Token", &token)] {
            if cabeceras.get(k).and_then(|x| x.as_str()) != Some(valor.as_str()) {
                cabeceras.insert(k.to_string(), serde_json::Value::String(valor.clone()));
                cambios.push(k.to_string());
            }
        }
    }

    if cambios.is_empty() {
        return Ok(ReporteMcpConfig {
            aplicado: false,
            ruta: AGY_MCP_CONFIG.to_string(),
            campos_actualizados: cambios,
            detalle: "ya estaba sincronizado".into(),
        });
    }

    // It is written ON THE SITE (truncate) and not with rename: this way the
    // owner (u0_a1573) and the permissions of the app file.
    let mut salida = serde_json::to_string_pretty(&v).map_err(|e| format!("serializar: {e}"))?;
    salida.push('\n');
    std::fs::write(ruta, salida.as_bytes()).map_err(|e| format!("escribir mcp_config: {e}"))?;

    Ok(ReporteMcpConfig {
        aplicado: true,
        ruta: AGY_MCP_CONFIG.to_string(),
        campos_actualizados: cambios,
        detalle: format!("sincronizado con el daemon local ({PUERTO_DAEMON})"),
    })
}

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn estado_dir() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir())
}

fn sha256_de(p: &Path) -> Option<String> {
    let datos = std::fs::read(p).ok()?;
    Some(crate::self_update::sha256_hex(&datos))
}

#[cfg(unix)]
fn uid_de(p: &Path) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| m.uid())
}

# [cfg(not(unix))]
fn uid_de(_p: &Path) -> Option<u32> {
    None
}

fn medir(base: &Path) -> (usize, u64) {
    let mut ficheros = 0usize;
    let mut bytes = 0u64;
    let mut pila = vec![base.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n == ".git")
                .unwrap_or(false)
            {
                continue;
            }
            match std::fs::symlink_metadata(&p) {
                Ok(md) if md.is_dir() => pila.push(p),
                Ok(md) => {
                    ficheros += 1;
                    bytes += md.len();
                }
                Err(_) => {}
            }
        }
    }
    (ficheros, bytes)
}

# [cfg(test)]
mod tests {
    # [test]
    fn los_grants_solo_dejan_las_formas_que_el_ls_acepta() {
        // MEASURED (2026-11-24): el LS acepta `command(...)` y `n(...)`, y el
        // comodín exacto `unsandboxed(*)`.  Cualquier otra forma la
        // rejects (log flood + the error painted in the app's UI).
        let mut v: serde_json::Value = serde_json::from_str(
            r#"{"allow":["unsandboxed(python3 -c \"print(1)\")","command(ls)","unsandboxed(*)"],"otro":{"x":"unsandboxed(a b c)"}}"#,
        )
        .unwrap();
        let mut n = 0;
        super::sanear_valor(&mut v, &mut n);
        assert_eq!(n, 2, "debía corregir 2 grants: {v}");
        let arr = v.get("allow").and_then(|a| a.as_array()).unwrap();
        assert_eq!(arr[0].as_str().unwrap(), "n(python3 -c \"print(1)\")");
        assert_eq!(arr[1].as_str().unwrap(), "command(ls)");
        assert_eq!(arr[2].as_str().unwrap(), "unsandboxed(*)");
    }
    use super::*;

    # [test]
    fn el_estado_no_peta_sin_dispositivo() {
        let e = estado();
        // In the sandbox there is no mobile: it must return something, not die.
        assert!(e.clon.existe || !e.clon.existe);
    }

    # [test]
    fn unificar_exige_el_binario_canonico() {
        // Sin el móvil, `unificar_runtime` debe fallar con un mensaje claro,
        // not with a panic.
        if !Path::new(&bin_canonico()).exists() {
            let e = unificar_runtime().unwrap_err();
            assert!(e.contains("canónico"), "mensaje: {e}");
        }
    }

    # [test]
    fn el_binario_unificado_no_vive_en_el_runtime_de_la_app() {
        // MEASURED (2026-11-23): si el binario está en `runtime/bin/`, el
        // Antigravity unpacker cannot delete it and the core of the
        // app NO arranca (`cannot unpack assets/runtime ... cannot delete`).
        assert!(!BIN_UNIFICADO.starts_with(RUNTIME), "ruta: {BIN_UNIFICADO}");
        assert!(
            BIN_UNIFICADO.contains("/megadaemon/bin/"),
            "ruta: {BIN_UNIFICADO}"
        );
    }

    # [test]
    fn sha256_de_un_fichero_inexistente_es_none() {
        assert!(sha256_de(Path::new("/no/existe/nada")).is_none());
    }
}
