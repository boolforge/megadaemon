//! **Self-contained stack**: the daemon carries INSIDE everything that the mobile
//! needs, and it repairs itself.
//!
//! WHY IT EXISTS (measured on 2026-11-25 on the user's mobile phone)
//! -----------------------------------------------------------
//! The binary was updated, but **the rest of the stack was not**.  He
//! supervisor installed on the mobile was still an old version whose
//! prefijo era la ruta VOLÁTIL (`/data/local/tmp/megadaemon`), mientras el
//! binario canónico vive en `/data/adb/megadaemon`:
//!
//! ```text
//! [2026-11-25 12:00:57] ERROR: /data/local/tmp/megadaemon/megadaemon-core does not exist
//! (and there is no deployment in progress)
//! ```
//!
//! ⇒ the supervisor could not find the binary ⇒ **could not relaunch the
//! daemon** ⇒ the mobile was left without a daemon (UI and gateway down) and
//! It went into a reboot loop.  Furthermore, the Web UI served was V1
//! (7 views, without Antigravity) because the HTML on disk was old.
//!
//! WHAT THIS MODULE DOES
//! --------------------
//! 1. An **embedded** table of the stack files (supervisor,
//! keeper, cloudflared, ADB-TCP, Antigravity scripts and the Web UI).
//! 2. [`reconciliar`]: compara el SHA-256 de lo que hay en disco con lo
//! embedded and rewrites **only what differs**.  It is idempotent and
//!    escritura es atómica (`.tmp` + `rename`).
//! 3. [`estado`]: el veredicto, para la Web UI, el tablón y el log.
//!
//! GOLDEN RULE
//! ------------
//! The stack that is reconciled is **always that of the running binary**
//! ⇒ there is never a mix of versions: if the binary is old, repair it with the
//! oldStack (coherent); when the binary is updated, the stack is
//! update with it on next boot.
//!
//! Author: MegaDaemon root session (2026-11-25).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Persistent installation prefix on Android.
pub const PREFIJO: &str = "/data/adb/megadaemon";

/// Where does a stack file go?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destino {
    /// Absolute path (does not depend on the prefix).
    Absoluta(&'static str),
    /// Dentro del prefijo persistente: `<prefijo>/<resto>`.
    Prefijo(&'static str),
    /// En el directorio de servicios de Magisk: `<padre del prefijo>/service.d/<resto>`.
    Servicio(&'static str),
}

/// A stack file, embedded in the binary.
#[derive(Debug, Clone, Copy)]
pub struct Entrada {
    /// Where does it come from (in the repo), to be able to audit.
    pub origen: &'static str,
    /// Dónde se instala.
    pub destino: Destino,
    /// Permissions of the installed file.
    pub modo: u32,
    /// Embedded content.
    pub contenido: &'static str,
}

impl Entrada {
    /// Resolves the final installation path.
    pub fn ruta(&self, prefijo: &str) -> PathBuf {
        match self.destino {
            Destino::Absoluta(p) => PathBuf::from(p),
            Destino::Prefijo(r) => Path::new(prefijo).join(r),
            Destino::Servicio(r) => Path::new(prefijo)
                .parent()
                .unwrap_or_else(|| Path::new("/data/adb"))
                .join("service.d")
                .join(r),
        }
    }
}

/// **The mobile stack, embedded.**
///
/// MEASURED (2026-11-25): the supervisor is the CRITICAL file (it is the one that
/// relanza el daemon, el túnel y la política de energía).  El keeper es su
/// guardian.  Antigravity scripts are what launch the tasks.  AND
/// the Web UI on disk is the one served by the daemon if it exists (if not, the
/// embedded) ⇒ keeping it up to date avoids returning to V1.
pub const STACK: &[Entrada] = &[
    // MEASURED (2026-12-04, the boss: "replace the shell with Rust and
    // integrate it into MegaDaemon»): the supervisor, the keeper and the tunnel now
    // they were WRITTEN in Rust inside the binary and were not reachable; he
    // mobile continued with 1,927 + 460 + 528 shell lines.  Now the service
    // instala un LANZADOR (que exec `megadaemon-core supervisor|keeper|tunel`)
    // and leave the entire script in the prefix as BACKUP: if the binary
    // It is not there or the shell is requested (MD_*_SHELL=1), the usual one is used.
    Entrada {
        origen: "deploy/99-megadaemon.rust.sh",
        destino: Destino::Servicio("99-megadaemon.sh"),
        modo: 0o755,
        contenido: include_str!("../../deploy/99-megadaemon.rust.sh"),
    },
    Entrada {
        origen: "deploy/99-megadaemon.sh",
        destino: Destino::Prefijo("99-megadaemon.sh.completo"),
        modo: 0o755,
        contenido: include_str!("../../deploy/99-megadaemon.sh"),
    },
    Entrada {
        origen: "deploy/97-megadaemon-keeper.rust.sh",
        destino: Destino::Servicio("97-megadaemon-keeper.sh"),
        modo: 0o755,
        contenido: include_str!("../../deploy/97-megadaemon-keeper.rust.sh"),
    },
    Entrada {
        origen: "deploy/97-megadaemon-keeper.sh",
        destino: Destino::Prefijo("97-megadaemon-keeper.sh.completo"),
        modo: 0o755,
        contenido: include_str!("../../deploy/97-megadaemon-keeper.sh"),
    },
    Entrada {
        origen: "deploy/98-cloudflared.rust.sh",
        destino: Destino::Servicio("98-cloudflared.sh"),
        modo: 0o755,
        contenido: include_str!("../../deploy/98-cloudflared.rust.sh"),
    },
    Entrada {
        origen: "deploy/98-cloudflared.sh",
        destino: Destino::Prefijo("98-cloudflared.sh.completo"),
        modo: 0o755,
        contenido: include_str!("../../deploy/98-cloudflared.sh"),
    },
    Entrada {
        // MEASURED (2026-11-26): tunnel watchdog was OUT of the stack
        // embedded ⇒ only the manual installer installed it ⇒ the
        // auto-actualización del daemon NUNCA lo refrescaba (y `98-cloudflared.sh`
        // lo lanza: sin él, "NO existe $WATCHDOG").  Con el watchdog en el
        // stack, the mobile also repairs itself with this script.
        //
        // MEASURED (2026-12-07): the tunnel guard is now NATIVE
        // (`megadaemon-tunnel-watchdog`, dentro del propio daemon: lo lleva
        // el guardián, `mobile/keeper.rs`, con la maquina de estados
        // LIVE/DEAD/UNFINISHED, consecutive failures and stoppage of the
        // cloudflared BY PID).  This shell script is ONLY as the
        // Legacy BACKUP, with the same pattern as 99/97/98: the native rules
        // and the complete script remains in the prefix for mobile phones without the
        // runtime nativo (`98-cloudflared.sh` lo lanza desde ahi).
        //
        // The shell ceiling is NOT lowered yet (the file is still in the repo):
        // to delete it completely, see the plan in docs/COORDINATION.md.
        origen: "deploy/tunnel-watchdog.sh",
        destino: Destino::Prefijo("tunnel-watchdog.sh.completo"),
        modo: 0o755,
        contenido: include_str!("../../deploy/tunnel-watchdog.sh"),
    },
    Entrada {
        origen: "deploy/91-adb-tcp.sh",
        destino: Destino::Servicio("91-adb-tcp.sh"),
        modo: 0o755,
        contenido: include_str!("../../deploy/91-adb-tcp.sh"),
    },
    Entrada {
        origen: "deploy/antigravity-task-runner.sh",
        destino: Destino::Prefijo("antigravity-task-runner.sh"),
        modo: 0o755,
        contenido: include_str!("../../deploy/antigravity-task-runner.sh"),
    },
    Entrada {
        origen: "deploy/antigravity-task-supervisor.sh",
        destino: Destino::Prefijo("antigravity-task-supervisor.sh"),
        modo: 0o755,
        contenido: include_str!("../../deploy/antigravity-task-supervisor.sh"),
    },
    Entrada {
        origen: "web/cockpit_v2.html",
        destino: Destino::Prefijo("web/cockpit_v2.html"),
        modo: 0o644,
        contenido: include_str!("../../web/cockpit_v2.html"),
    },
    Entrada {
        origen: "web/webui_v2.css",
        destino: Destino::Prefijo("web/webui_v2.css"),
        modo: 0o644,
        contenido: include_str!("../../web/webui_v2.css"),
    },
    Entrada {
        origen: "web/cockpit_template.html",
        destino: Destino::Prefijo("web/cockpit_template.html"),
        modo: 0o644,
        contenido: include_str!("../../web/cockpit_template.html"),
    },
];

/// Minimum reconciler configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Prefijo de la instalación.
    pub prefijo: String,
    /// ¿Estamos en Android?  (en un PC no se toca `/data/adb`).
    pub android: bool,
}

impl Config {
    /// Configuración autodetectada.
    pub fn del_entorno() -> Config {
        let android = crate::supervisor::es_android();
        let prefijo = std::env::var("MEGADAEMON_PREFIX")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| PREFIJO.to_string());
        Config { prefijo, android }
    }
}

/// SHA-256 de un fichero (o `None` si no existe).
pub fn hash_de(ruta: &Path) -> Option<String> {
    // MEASURED (2026-12-05): this read the WHOLE file into memory (43 MB for
    // the binary of the phone) and hashed it on every publication.  Now it is
    // streamed and cached by (path, size, mtime).
    crate::self_update::sha256_de_fichero_cacheado(ruta)
}

/// Expected (embedded) SHA-256 of an entry.
pub fn hash_esperado(e: &Entrada) -> String {
    crate::self_update::sha256_hex(e.contenido.as_bytes())
}

/// State of a stack file.
#[derive(Debug, Clone)]
pub struct EstadoFichero {
    /// Final route.
    pub ruta: String,
    /// Where does it come from in the repo.
    pub origen: &'static str,
    /// Embedded hash (the one that should be on disk).
    pub esperado: String,
    /// Actual hash on disk (if exists).
    pub actual: Option<String>,
    /// Does it match?
    pub ok: bool,
}

/// The verdict of a reconciliation.
#[derive(Debug, Clone, Default)]
pub struct Informe {
    /// Ficheros reescritos.
    pub escritos: Vec<String>,
    /// Files that were already good.
    pub correctos: Vec<String>,
    /// (route, reason) of which could not be written.
    pub fallidos: Vec<(String, String)>,
    /// Ficheros **sobrantes** que se han borrado (copias `.bak` del
    /// supervisor en `service.d`).
    ///
    /// MEASURED 2026-11-28 (móvil): una copia `.bak-50k` del supervisor se
    /// quedó en `/data/adb/service.d/` ⇒ **Magisk la ejecutaba en cada
    /// boot** ⇒ two supervisors fighting over the daemon and a tunnel
    /// `mcp-legacy` relanzado en bucle (12 reinicios/15 min medidos).
    pub borrados: Vec<String>,
    /// Did the supervisor change?  (then you have to restart it)
    pub supervisor_cambiado: bool,
}

impl Informe {
    /// Were there changes?
    pub fn cambio(&self) -> bool {
        !self.escritos.is_empty() || !self.fallidos.is_empty() || !self.borrados.is_empty()
    }

    /// Everything correct?
    pub fn ok(&self) -> bool {
        self.fallidos.is_empty()
    }

    /// One line summary.
    pub fn linea(&self) -> String {
        format!(
            "stack: {} escrito(s), {} ya ok, {} borrado(s), {} fallo(s)",
            self.escritos.len(),
            self.correctos.len(),
            self.borrados.len(),
            self.fallidos.len()
        )
    }

    /// To JSON (for Web UI and Dashboard).
    pub fn a_json(&self) -> Value {
        json!({
            "escritos": self.escritos,
            "correctos": self.correctos.len(),
            "borrados": self.borrados,
            "fallidos": self.fallidos,
            "supervisor_cambiado": self.supervisor_cambiado,
            "ok": self.ok(),
        })
    }
}

/// Escribe bytes de forma ATÓMICA (`.tmp` + `rename`) y con permisos.
///
/// Es la versión binaria de [`escribir_atomico`] (la del bundle meta).
pub fn escribir_atomico_bytes(destino: &Path, datos: &[u8], modo: u32) -> Result<(), String> {
    if let Some(p) = destino.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("no se pudo crear {}: {e}", p.display()))?;
    }
    let tmp = destino.with_extension("tmp-bundle");
    std::fs::write(&tmp, datos)
        .map_err(|e| format!("no se pudo escribir {}: {e}", tmp.display()))?;
    chmod(&tmp, modo)?;
    std::fs::rename(&tmp, destino)
        .map_err(|e| format!("no se pudo renombrar a {}: {e}", destino.display()))?;
    chmod(destino, modo)?;
    Ok(())
}

/// Escribe un fichero de forma ATÓMICA (`.tmp` + `rename`) y con permisos.
///
/// MEASURED: un `cp` directo deja el fichero a medias si el sistema se queda
/// no battery in half ⇒ the supervisor can read a truncated shell.
pub fn escribir_atomico(destino: &Path, contenido: &str, modo: u32) -> Result<(), String> {
    if let Some(p) = destino.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("no se pudo crear {}: {e}", p.display()))?;
    }
    let tmp = destino.with_extension("tmp-stack");
    std::fs::write(&tmp, contenido.as_bytes())
        .map_err(|e| format!("no se pudo escribir {}: {e}", tmp.display()))?;
    chmod(&tmp, modo)?;
    std::fs::rename(&tmp, destino)
        .map_err(|e| format!("no se pudo renombrar a {}: {e}", destino.display()))?;
    chmod(destino, modo)?;
    Ok(())
}

#[cfg(unix)]
fn chmod(p: &Path, modo: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(modo))
        .map_err(|e| format!("chmod {}: {e}", p.display()))
}

#[cfg(not(unix))]
fn chmod(_p: &Path, _modo: u32) -> Result<(), String> {
    Ok(())
}

/// **RECONCILE** the stack: rewrite only what differs from the embedded one.
///
/// It is **idempotent**: it can be called every minute and it does nothing if everything
/// is in its place.  Return what you touched.
pub fn reconciliar(cfg: &Config) -> Informe {
    let mut inf = Informe::default();
    for e in STACK {
        let ruta = e.ruta(&cfg.prefijo);
        let esperado = hash_esperado(e);
        let actual = hash_de(&ruta);
        if actual.as_deref() == Some(esperado.as_str()) {
            inf.correctos.push(ruta.display().to_string());
            continue;
        }
        match escribir_atomico(&ruta, e.contenido, e.modo) {
            Ok(()) => {
                inf.escritos.push(ruta.display().to_string());
                if matches!(e.destino, Destino::Servicio(r) if r == "99-megadaemon.sh") {
                    inf.supervisor_cambiado = true;
                }
            }
            Err(e) => inf.fallidos.push((ruta.display().to_string(), e)),
        }
    }
    limpiar_servicios_sobrantes(cfg, &mut inf);
    inf
}

/// Nombres canónicos del stack que viven en `service.d` (Magisk).
fn nombres_de_servicio() -> Vec<String> {
    STACK
        .iter()
        .filter_map(|e| match e.destino {
            Destino::Servicio(r) => Some(r.to_string()),
            _ => None,
        })
        .collect()
}

/// **Delete leftovers** from the Magisk services directory.
///
/// MEASURED 2026-11-28 (móvil): el `.bak` del supervisor (la copia de
/// security that is done when updating) stayed **within**
/// `/data/adb/service.d/` ⇒ Magisk lo ejecutaba igual que al canónico
/// (Magisk runs everything executable in that directory) ⇒ two
/// supervisores, y el viejo relanzaba el túnel `mcp-legacy` en bucle
/// (measured: 12 reboots/15 min) against a port (8765) that no one
/// I listened.
///
/// Only **our** files are deleted (those that start with
/// canonical name of a stack file): those of other apps are not
/// they touch  Neither do directories.
fn limpiar_servicios_sobrantes(cfg: &Config, inf: &mut Informe) {
    let dir = Path::new(&cfg.prefijo)
        .parent()
        .unwrap_or_else(|| Path::new("/data/adb"))
        .join("service.d");
    let canonicos = nombres_de_servicio();
    // El prefijo de cada nombre canónico: "99-megadaemon.sh" -> "99-megadaemon"
    let prefijos: Vec<&str> = canonicos
        .iter()
        .filter_map(|c| c.split('.').next())
        .collect();
    let Ok(entradas) = std::fs::read_dir(&dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        let nombre = entrada.file_name().to_string_lossy().to_string();
        if canonicos.contains(&nombre) {
            continue;
        }
        if !prefijos.iter().any(|p| nombre.starts_with(p)) {
            continue;
        }
        if !ruta.is_file() {
            continue;
        }
        match std::fs::remove_file(&ruta) {
            Ok(()) => inf.borrados.push(ruta.display().to_string()),
            Err(e) => inf
                .fallidos
                .push((ruta.display().to_string(), e.to_string())),
        }
    }
}

/// State (without touching anything) of each file in the stack.
pub fn estado(cfg: &Config) -> Vec<EstadoFichero> {
    STACK
        .iter()
        .map(|e| {
            let ruta = e.ruta(&cfg.prefijo);
            let esperado = hash_esperado(e);
            let actual = hash_de(&ruta);
            EstadoFichero {
                ruta: ruta.display().to_string(),
                origen: e.origen,
                ok: actual.as_deref() == Some(esperado.as_str()),
                esperado,
                actual,
            }
        })
        .collect()
}

/// Stack status in JSON.
pub fn estado_json(cfg: &Config) -> Value {
    let lista = estado(cfg);
    let fuera = lista.iter().filter(|e| !e.ok).count();
    json!({
        "prefijo": cfg.prefijo,
        "total": lista.len(),
        "correctos": lista.len() - fuera,
        "desfasados": fuera,
        "ficheros": lista.iter().map(|e| json!({
            "ruta": e.ruta,
            "origen": e.origen,
            "ok": e.ok,
            "esperado": e.esperado,
            "actual": e.actual,
        })).collect::<Vec<Value>>(),
    })
}

/// Ruta canónica del supervisor (la de Magisk `service.d`).
pub const RUTA_SUPERVISOR_CANONICO: &str = "/data/adb/service.d/99-megadaemon.sh";

/// **Restart the supervisor** if its file on disk changed, and
/// **remains with ONLY ONE supervisor**.
///
/// MEASURED (2026-11-25, mobile): automatic diagnosis found TWO
/// living supervisors:
///
/// ```text
/// 4808 sh /data/adb/service.d/99-megadaemon.sh
/// 4823 sh /data/adb/service.d/99-megadaemon.sh.bak-50k
/// ```
///
/// El segundo es una COPIA del supervisor (el `.bak` que se hace al
/// install).  With two supervisors, one restarts the daemon while the
/// another kills it ⇒ reboot loop (measured: "the daemon is not responding
/// /health nor /api/power (failure 3/3)" again and again).
///
/// El patrón de `pkill -f` es una SUBSTRING, así que también se lleva el
/// `.bak-50k` (que contiene la ruta canónica) ⇒ aquí se matan TODOS y se
/// relaunches the canonical, so as not to depend on the keeper (which takes up to 60 s).
///
/// Bracketed pattern: The command itself does not kill itself.
pub fn reiniciar_supervisor() -> bool {
    // Bracketed pattern: The command itself does not kill itself.
    // MEASURED: `pkill -f` con un patrón que aparece en la propia línea de
    // commands commit suicide ⇒ that's why the bracket trick is used.
    let _ = std::process::Command::new("pkill")
        .args(["-9", "-f", "service.d/99-megadaemo[n].sh"])
        .output();
    // Let only the canonical remain.
    let _ = std::process::Command::new("pkill")
        .args(["-9", "-f", "service.d/99-megadaemo[n].sh.bak"])
        .output();
    // MEASURED 2026-11-28 (móvil): matarlo NO basta.  El fichero `.bak*` se
    // queda en `service.d/` ⇒ Magisk lo vuelve a ejecutar en el siguiente
    // boot ⇒ the obsolete supervisor returns and with it the tunnel
    // `mcp-legacy` relanzado en bucle.  Ahora el fichero también se borra.
    borrar_copias_de_servicio();
    // Relaunch the canonical if none were left alive (do not depend on the keeper).
    if !supervisor_vivo() {
        if let Ok(mut h) = std::process::Command::new("setsid")
            .args(["nohup", "sh", RUTA_SUPERVISOR_CANONICO])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            // MEASURED (2026-12-05): without this each re-release left a
            // zombi.  `setsid` sale enseguida: esperarle lo recoge.
            let _ = h.wait();
        }
    }
    true
}

/// Borra las copias `.bak*` del supervisor en `service.d`.
///
/// MEASURED 2026-11-28 (mobile): Magisk runs **all** executable file
/// `/data/adb/service.d/`, así que la "copia de seguridad" del supervisor
/// (`99-megadaemon.sh.bak-50k`) era un **segundo supervisor** ⇒ bucle de
/// reinicios del daemon y del túnel `mcp-legacy`.
fn borrar_copias_de_servicio() {
    let dir = Path::new(RUTA_SUPERVISOR_CANONICO)
        .parent()
        .unwrap_or_else(|| Path::new("/data/adb/service.d"));
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        let nombre = entrada.file_name().to_string_lossy().to_string();
        if !nombre.starts_with("99-megadaemon.sh.") {
            continue;
        }
        if !ruta.is_file() {
            continue;
        }
        let _ = std::fs::remove_file(&ruta);
    }
}

/// A living supervisor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupervisorVivo {
    /// The PID of the process.
    pub pid: i32,
    /// Is **the** canonical supervisor (the one from the Magisk route)?
    pub canonico: bool,
    /// El `cmdline` (los elementos unidos por espacio), para el informe.
    pub cmdline: String,
}

/// COMPLETE status of the supervisors: those who are canonical, those who are not,
/// and what **could not be read**.
///
/// MEASURED (2026-11-28, real mobile, build 4a51e82): the daemon diagnosis
/// decía `"supervisores": 0` mientras el instalador (shell, root, en el mismo
/// cell phone and at the same minute) said "4 supervisors alive."  **Both
/// figures lied**, and for different reasons:
///
/// * El instalador cuenta con `grep -lsa '99-megadaemon.sh' /proc/[0-9]*/cmdline`
///   ⇒ **el comando se cuenta a SÍ MISMO**: su propio `cmdline` contiene el
///   patrón, y el del envoltorio (`su -mm -c ...`) también.  MEASURED (2026-11-28,
///   sandbox): con UN solo supervisor real, ese `grep | wc -l` devuelve **3**
///   (1 real + el `grep` + su envoltorio); en el móvil, con el envoltorio del
/// Magisk provider on top, there are **4** ⇒ the "4" on the mobile was FOUR
/// false positives and ZERO supervisors.
/// * El daemon contaba por SUBSTRING (`cmd.contains("99-megadaemon.sh")`) ⇒
/// the same false positive: the time it was measured (diagnosis published at
/// 11:50:38, build 4a51e82) counted **1**, and that "1" was the command itself
///   `grep -lsa 99-megadaemon.sh /proc/[0-9]*/cmdline` del instalador, NO un
/// supervisor.  When that command had already finished (11:52:01) the daemon
/// counted 0.
/// * Y lo peor: `unwrap_or_default()` **se tragaba el error** de lectura ⇒
/// "could not read" was INDISTIGIBLE from "there are no supervisors."
///
/// That is why now the state says three things: how many canons there are,
/// how many non-canonical ones, and whether it has been possible to read everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EstadoSupervisores {
    /// Los que son **el** supervisor canónico (`/data/adb/service.d/99-megadaemon.sh`).
    pub canonicos: Vec<SupervisorVivo>,
    /// Supervisores que **NO** son el canónico (copias `.bak*`, prefijo viejo...).
    pub no_canonicos: Vec<SupervisorVivo>,
    /// PIDs cuyo `cmdline` **no se ha podido leer**: de ellos no se puede
    /// affirm nothing (neither that there is a supervisor nor that there is not one).
    pub ilegibles: Vec<i32>,
    /// Error al listar `/proc`: si está, el conteo NO es concluyente.
    pub error: Option<String>,
}

impl EstadoSupervisores {
    /// Total living supervisors (canonical + copies).
    pub fn total(&self) -> usize {
        self.canonicos.len() + self.no_canonicos.len()
    }

    /// Is there at least one **canonical** supervisor?
    pub fn hay_canonico(&self) -> bool {
        !self.canonicos.is_empty()
    }

    /// ¿El conteo es CONFIABLE?  (false si no se pudo leer `/proc` o algún `cmdline`)
    pub fn fiable(&self) -> bool {
        self.error.is_none() && self.ilegibles.is_empty()
    }

    /// A sentence for the report: what is there and what could not be read.
    pub fn resumen(&self) -> String {
        let mut s = format!("{} supervisor(es) canonico(s)", self.canonicos.len());
        if !self.no_canonicos.is_empty() {
            s.push_str(&format!(", {} NO canonico(s)", self.no_canonicos.len()));
        }
        match (&self.error, self.ilegibles.len()) {
            (Some(e), _) => s.push_str(&format!(", no se pudo leer /proc: {e}")),
            (None, 0) => {}
            (None, n) => s.push_str(&format!(
                ", {n} proceso(s) con cmdline ilegible: el conteo NO es concluyente"
            )),
        }
        s
    }
}

/// Los elementos del `cmdline` de un proceso (los `\0` son separadores).
fn elementos_cmdline(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).to_string())
        .collect()
}

/// ¿Es este elemento del `argv` la RUTA de un supervisor?
///
/// MEASURED (2026-11-28, móvil): tiene que ser una RUTA (con `/`) y **sin
/// spaces**:
///
/// * el comando que cuenta los supervisores (`grep -lsa 99-megadaemon.sh ...`)
///   tiene el patrón como argumento suelto (`"99-megadaemon.sh"`, sin `/`)
/// ⇒ It is NOT a supervisor (it was what the daemon counted as such);
/// * el envoltorio (`su -mm -c "sh /data/.../99-megadaemon.sh"`) lo lleva
/// like A string with spaces ⇒ NOT a supervisor;
/// * el supervisor de verdad: `sh /data/adb/service.d/99-megadaemon.sh` ⇒ sí.
fn es_ruta_de_supervisor(elemento: &str) -> bool {
    if !elemento.contains('/') || elemento.chars().any(char::is_whitespace) {
        return false;
    }
    let nombre = elemento.rsplit('/').next().unwrap_or(elemento);
    nombre.starts_with("99-megadaemon.sh")
}

/// ¿Este `argv` es el del supervisor **CANÓNICO**?  (elemento a elemento)
///
/// MEASURED (2026-11-28): la copia `.bak-50k` tiene la ruta canónica como
/// PREFIX ⇒ with a substring comparison the copy WAS canonical
/// (and the real canonical one was never re-released).  Here we compare the
/// elementos del `argv` uno a uno, como hace el instalador (`grep -qx`).
pub fn es_supervisor_canonico(argv: &[String]) -> bool {
    argv.iter().any(|a| a == RUTA_SUPERVISOR_CANONICO)
}

/// ¿Este `argv` es el de ALGÚN supervisor (canónico o copia)?
pub fn es_supervisor(argv: &[String]) -> bool {
    argv.iter().any(|a| es_ruta_de_supervisor(a))
}

/// Estado de los supervisores vivos, leyendo `/proc`.
pub fn estado_supervisores() -> EstadoSupervisores {
    estado_supervisores_en(Path::new("/proc"))
}

/// Igual que [`estado_supervisores`] pero con la raíz de `/proc`
/// parameterizable (to be able to test with fake directories; the same
/// patrón que [`crate::inject::listar_procesos_en`]).
pub fn estado_supervisores_en(raiz: &Path) -> EstadoSupervisores {
    let mut st = EstadoSupervisores::default();
    let entradas = match std::fs::read_dir(raiz) {
        Ok(e) => e,
        Err(e) => {
            // NO se puede listar `/proc` ⇒ no se puede afirmar nada.
            st.error = Some(format!("no se pudo listar {}: {}", raiz.display(), e));
            return st;
        }
    };
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.is_empty() || !nombre.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = nombre.parse::<i32>() else {
            continue;
        };
        let bytes = match std::fs::read(e.path().join("cmdline")) {
            Ok(b) => b,
            Err(err) => {
                // The process is gone while we look at it (ENOENT): it is a
                // normal run, not a read failure.
                if err.kind() != std::io::ErrorKind::NotFound {
                    // A read failure is NOT "no supervisor": it is noted.
                    st.ilegibles.push(pid);
                }
                continue;
            }
        };
        if bytes.is_empty() {
            // Hilo del kernel o zombie: no tiene `cmdline`.
            continue;
        }
        let argv = elementos_cmdline(&bytes);
        if !es_supervisor(&argv) {
            continue;
        }
        let v = SupervisorVivo {
            pid,
            canonico: es_supervisor_canonico(&argv),
            cmdline: argv.join(" "),
        };
        if v.canonico {
            st.canonicos.push(v);
        } else {
            st.no_canonicos.push(v);
        }
    }
    st.canonicos.sort_by_key(|s| s.pid);
    st.no_canonicos.sort_by_key(|s| s.pid);
    st.ilegibles.sort_unstable();
    st
}

/// How many supervisors are there alive?  (canonical + copies)
///
/// MEASURED (2026-11-28, mobile): before it counted by SUBSTRING ⇒ it counted the
/// comando que cuenta (`grep -lsa 99-megadaemon.sh ...`) y las copias
/// `.bak*` indistinguibles del canónico.  Ahora es el total real.
pub fn numero_supervisores() -> usize {
    estado_supervisores().total()
}

/// Igual que [`numero_supervisores`] con la raíz de `/proc` parametrizable.
pub fn numero_supervisores_en(raiz: &Path) -> usize {
    estado_supervisores_en(raiz).total()
}

/// Does the **CANONICAL** supervisor process exist?
///
/// MEASURED (2026-11-28): antes cualquier copia `.bak*` hacía de canónico ⇒
/// The real canonical one was NOT re-released (the mobile phone was left without it).
pub fn supervisor_vivo() -> bool {
    estado_supervisores().hay_canonico()
}

/// Igual que [`supervisor_vivo`] con la raíz de `/proc` parametrizable.
pub fn supervisor_vivo_en(raiz: &Path) -> bool {
    estado_supervisores_en(raiz).hay_canonico()
}

/// The status of the monitors in JSON (for diagnostics).
pub fn estado_supervisores_json() -> Value {
    estado_supervisores_json_de(&estado_supervisores())
}

/// Igual que [`estado_supervisores_json`] pero sobre un estado ya calculado
/// (para no barrer `/proc` dos veces).
pub fn estado_supervisores_json_de(st: &EstadoSupervisores) -> Value {
    json!({
        "canonicos": st.canonicos.len(),
        "no_canonicos": st.no_canonicos.len(),
        "total": st.total(),
        "ilegibles": st.ilegibles.len(),
        "pids_canonicos": st.canonicos.iter().map(|s| s.pid).collect::<Vec<i32>>(),
        "pids_no_canonicos": st.no_canonicos.iter().map(|s| s.pid).collect::<Vec<i32>>(),
        "cmdlines_no_canonicos": st.no_canonicos.iter().map(|s| s.cmdline.clone()).collect::<Vec<String>>(),
        "error": st.error,
        "fiable": st.fiable(),
        "resumen": st.resumen(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Temporary prefix **unique per thread**, with its own parent.
    ///
    /// MEASURED (2026-11-25, CI): los destinos `servicio/` caen en
    /// `<padre del prefijo>/service.d/`.  Con el prefijo directamente en
    /// /tmp, TODOS los hilos compartian `/tmp/service.d` => los tests se
    /// stepped (one wrote, another saw the hash already correct and counted 5 of
    /// 9) and one DELETED the other's directory.  Now each thread has its
    /// own tree
    fn prefijo_temporal() -> String {
        let raiz = std::env::temp_dir().join(format!(
            "megadaemon-stack-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let prefijo = raiz.join("prefijo");
        std::fs::create_dir_all(&prefijo).expect("temp");
        prefijo.to_string_lossy().to_string()
    }

    // --- The supervisors: the argv rules, not the substring ---------------
    //
    // MEASURED (2026-11-28, real mobile, build 4a51e82): the diagnosis said
    // "supervisors: 0" and the installer "4".  The two figures were
    // FALSOS POSITIVOS del comando que cuenta (su propio `cmdline` contiene
    // the boss) and no supervisor was really alive.

    /// Escribe un `cmdline` de mentira (los elementos van separados por `\0`).
    fn escribir_cmdline(dir: &Path, pid: i32, argv: &[&str]) {
        let d = dir.join(pid.to_string());
        let _ = std::fs::create_dir_all(&d);
        let mut bytes: Vec<u8> = Vec::new();
        for a in argv {
            bytes.extend_from_slice(a.as_bytes());
            bytes.push(0);
        }
        let _ = std::fs::write(d.join("cmdline"), &bytes);
    }

    /// Un `/proc` de mentira, único por prueba.
    fn proc_de_mentira(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "megadaemon-sup-{nombre}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp");
        dir
    }

    /// MEASURED (2026-11-28, mobile): the actual argv of the supervisor is
    /// `busybox\0sh\0/data/adb/service.d/99-megadaemon.sh\0` ⇒ el
    /// canonical is recognized ELEMENT BY ELEMENT.
    #[test]
    fn el_supervisor_canonico_se_reconoce_elemento_a_elemento() {
        let dir = proc_de_mentira("canonico");
        escribir_cmdline(
            &dir,
            100,
            &[
                "/debug_ramdisk/.magisk/busybox/busybox",
                "sh",
                RUTA_SUPERVISOR_CANONICO,
            ],
        );
        let st = estado_supervisores_en(&dir);
        assert_eq!(st.canonicos.len(), 1, "no vio el canonico: {st:?}");
        assert_eq!(st.no_canonicos.len(), 0);
        assert_eq!(st.total(), 1);
        assert_eq!(st.canonicos[0].pid, 100);
        assert!(st.hay_canonico());
        assert!(supervisor_vivo_en(&dir));
        assert!(st.fiable());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-11-28, movil): la copia `.bak-50k` tiene la ruta
    /// canonical as PREFIX ⇒ with substring passed as canonical and the
    /// real canon was never re-released.
    #[test]
    fn la_copia_bak_no_es_el_canonico() {
        let dir = proc_de_mentira("bak");
        escribir_cmdline(
            &dir,
            100,
            &[
                "busybox",
                "sh",
                "/data/adb/service.d/99-megadaemon.sh.bak-50k",
            ],
        );
        let st = estado_supervisores_en(&dir);
        assert_eq!(st.canonicos.len(), 0, "la copia NO es el canonico: {st:?}");
        assert_eq!(st.no_canonicos.len(), 1);
        assert_eq!(st.total(), 1, "pero sigue siendo un supervisor vivo");
        assert!(
            !supervisor_vivo_en(&dir),
            "una copia NO puede hacer de canonico (el movil se queda sin supervisor)"
        );
        // With the true canonical at the side, the canonical rules.
        escribir_cmdline(&dir, 200, &["busybox", "sh", RUTA_SUPERVISOR_CANONICO]);
        let st2 = estado_supervisores_en(&dir);
        assert_eq!(st2.canonicos.len(), 1);
        assert_eq!(st2.no_canonicos.len(), 1);
        assert_eq!(st2.total(), 2);
        assert!(supervisor_vivo_en(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-11-28, mobile): the command that counts the supervisors
    /// tiene el patron en SU PROPIO `cmdline` ⇒ se contaba a si mismo.  El
    /// diagnosis at 11:50:38 (build 4a51e82) said "1" and that "1" was
    /// el `grep -lsa 99-megadaemon.sh ...` del instalador.
    #[test]
    fn el_comando_que_cuenta_no_cuenta_a_si_mismo() {
        let dir = proc_de_mentira("autoconteo");
        escribir_cmdline(
            &dir,
            100,
            &["grep", "-lsa", "99-megadaemon.sh", "/proc/[0-9]*/cmdline"],
        );
        escribir_cmdline(
            &dir,
            101,
            &[
                "su",
                "-mm",
                "-c",
                "grep -lsa 99-megadaemon.sh /proc/[0-9]*/cmdline | wc -l",
            ],
        );
        escribir_cmdline(
            &dir,
            102,
            &[
                "sh",
                "-c",
                "grep -lsa 99-megadaemon.sh /proc/[0-9]*/cmdline | wc -l",
            ],
        );
        escribir_cmdline(&dir, 103, &["wc", "-l"]);
        let st = estado_supervisores_en(&dir);
        assert_eq!(
            st.total(),
            0,
            "el comando que cuenta no es un supervisor: {st:?}"
        );
        assert_eq!(numero_supervisores_en(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-11-28, movil): `unwrap_or_default()` se tragaba el error
    /// of reading ⇒ "could not be read" was INDISTIGIBLE from "there is no".
    #[test]
    fn un_cmdline_ilegible_no_es_cero_supervisores() {
        let dir = proc_de_mentira("ilegible");
        // A "cmdline" that is a DIRECTORY: reading fails (EISDIR)
        // with any user, even root.
        let d = dir.join("100");
        std::fs::create_dir_all(&d).expect("temp");
        std::fs::create_dir_all(d.join("cmdline")).expect("cmdline");
        let st = estado_supervisores_en(&dir);
        assert_eq!(
            st.ilegibles.len(),
            1,
            "el fallo de lectura tiene que verse: {st:?}"
        );
        assert_eq!(st.total(), 0);
        assert!(
            !st.fiable(),
            "con algo ilegible el conteo no es concluyente"
        );
        assert!(
            st.resumen().contains("ilegible"),
            "resumen: {}",
            st.resumen()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A process that goes away while we look at it (ENOENT) is NOT a failure of
    /// reading: it is a normal race and cannot return "inconclusive".
    #[test]
    fn un_proceso_que_se_va_no_es_ilegible() {
        let dir = proc_de_mentira("enoent");
        // A "cmdline" which is a broken symlink: reading gives ENOENT.
        let d = dir.join("100");
        std::fs::create_dir_all(&d).expect("temp");
        std::os::unix::fs::symlink("/no/existe/cmdline", d.join("cmdline")).expect("symlink");
        let st = estado_supervisores_en(&dir);
        assert_eq!(st.ilegibles.len(), 0, "ENOENT no es ilegible: {st:?}");
        assert!(st.fiable(), "el conteo sigue siendo concluyente");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Si `/proc` no se puede listar, el estado lo DICE (no inventa un cero
    /// clean).
    #[test]
    fn si_no_se_puede_listar_proc_no_se_inventa_un_cero() {
        let dir = proc_de_mentira("nopro");
        let _ = std::fs::remove_dir_all(&dir);
        let st = estado_supervisores_en(&dir);
        assert!(st.error.is_some(), "tiene que decir que no pudo leer");
        assert_eq!(st.total(), 0);
        assert!(!st.fiable());
        assert!(
            st.resumen().contains("no se pudo leer"),
            "resumen: {}",
            st.resumen()
        );
        // Y `supervisor_vivo` NO puede dar un "si" falso: da "no" => se relanza.
        assert!(!supervisor_vivo_en(&dir));
    }

    /// The diagnostic JSON says ALL THREE things: canonical, non-canonical
    /// and if it could be read.
    #[test]
    fn el_json_del_estado_dice_los_tres_cosas() {
        let dir = proc_de_mentira("json");
        escribir_cmdline(&dir, 100, &["busybox", "sh", RUTA_SUPERVISOR_CANONICO]);
        escribir_cmdline(
            &dir,
            101,
            &[
                "busybox",
                "sh",
                "/data/adb/service.d/99-megadaemon.sh.bak-50k",
            ],
        );
        let st = estado_supervisores_en(&dir);
        let j = estado_supervisores_json_de(&st);
        assert_eq!(j["canonicos"].as_u64().unwrap(), 1);
        assert_eq!(j["no_canonicos"].as_u64().unwrap(), 1);
        assert_eq!(j["total"].as_u64().unwrap(), 2);
        assert_eq!(j["fiable"].as_bool().unwrap(), true);
        assert!(j["error"].is_null());
        assert_eq!(j["pids_canonicos"][0].as_i64().unwrap(), 100);
        assert_eq!(j["pids_no_canonicos"][0].as_i64().unwrap(), 101);
    }

    #[test]
    fn el_manifiesto_no_esta_vacio() {
        assert!(!STACK.is_empty(), "el stack no puede estar vacio");
        assert!(STACK.len() >= 5, "faltan entradas: {}", STACK.len());
    }

    #[test]
    fn los_contenidos_no_estan_vacios() {
        for e in STACK {
            assert!(
                e.contenido.len() > 100,
                "{} esta vacio o es un resto",
                e.origen
            );
        }
    }

    /// El watchdog del túnel tiene que estar en el stack: `98-cloudflared.sh`
    /// HE LAUNCHES it (without it, the tunnel is left without a guard and the cell phone remains
    /// unreachable when cloudflared dies).
    ///
    /// MEASURED (2026-11-26): was out of the stack ⇒ auto-update
    /// of the daemon never refreshed him.
    #[test]
    fn el_watchdog_del_tunel_esta_en_el_stack() {
        let w = STACK
            .iter()
            .find(|e| e.origen == "deploy/tunnel-watchdog.sh")
            .expect("el watchdog del tunel esta en el stack");
        assert!(
            w.contenido.contains("publicar_repo"),
            "el watchdog embebido no publica el canal en el repo"
        );
        assert!(
            matches!(w.destino, Destino::Prefijo(_)),
            "el watchdog va al prefijo (lo lanza 98-cloudflared.sh desde ahi)"
        );
    }

    /// The embedded supervisor MUST use the persistent prefix.
    ///
    /// MEASURED (2026-11-25): the REAL mobile bug was an old supervisor
    /// con `PREFIX=/data/local/tmp/megadaemon` ⇒ no encontraba el binario
    /// and couldn't relaunch the daemon.  This test is the safety net.
    #[test]
    fn el_supervisor_embebido_usa_el_prefijo_persistente() {
        let sup = STACK
            .iter()
            .find(|e| e.origen == "deploy/99-megadaemon.sh")
            .expect("el supervisor esta en el stack");
        // MEASURED (2026-11-25, CI): assert search for substring
        // "PREFIX=/data/local/tmp/megadaemon" was jumping because the supervisor
        // tiene `LEGACY_PREFIX=/data/local/tmp/megadaemon` (que es
        // CORRECT: it is the route that is migrated).  The line is checked
        // complete, at the beginning of the line.
        //
        // MEASURED (2026-11-25, CI run 46145859102): commit fb07dab made
        // CONFIGURABLE el prefijo => la linea pasa a ser
        //   PREFIX="${MEGADAEMON_PREFIX:-/data/adb/megadaemon}"
        // The test accepts BOTH forms (fixed or configurable) but still
        // requiring the DEFAULT VALUE to be the persistent prefix.
        let usa_prefijo_persistente = sup.contenido.contains("\nPREFIX=/data/adb/megadaemon")
            || sup
                .contenido
                .contains("\nPREFIX=\"${MEGADAEMON_PREFIX:-/data/adb/megadaemon}\"");
        assert!(
            usa_prefijo_persistente,
            "el supervisor embebido NO usa el prefijo persistente"
        );
        assert!(
            !sup.contenido
                .contains("\nPREFIX=/data/local/tmp/megadaemon"),
            "el supervisor embebido usa la ruta volatil como PREFIX"
        );
        assert!(
            !sup.contenido
                .contains("MEGADAEMON_PREFIX:-/data/local/tmp/megadaemon"),
            "el supervisor embebido usa la ruta volatil como PREFIX por defecto"
        );
    }

    #[test]
    fn los_destinos_se_resuelven_bajo_el_prefijo() {
        let p = prefijo_temporal();
        let padre = Path::new(&p)
            .parent()
            .unwrap()
            .to_string_lossy()
            .to_string();
        for e in STACK {
            let r = e.ruta(&p);
            let s = r.to_string_lossy().to_string();
            match e.destino {
                // Magisk services live in the FATHER of the prefix
                // (/data/adb/service.d), not within the prefix.
                Destino::Servicio(_) => {
                    assert!(
                        s.starts_with(&padre) && s.contains("/service.d/"),
                        "{} deberia ir a service.d: {s}",
                        e.origen
                    );
                }
                _ => {
                    assert!(s.starts_with(&p), "{} se sale del prefijo: {s}", e.origen);
                }
            }
        }
        let _ = std::fs::remove_dir_all(Path::new(&p).parent().unwrap());
    }

    #[test]
    fn reconciliar_escribe_y_es_idempotente() {
        let p = prefijo_temporal();
        let cfg = Config {
            prefijo: p.clone(),
            android: true,
        };
        let inf = reconciliar(&cfg);
        assert!(inf.ok(), "fallos: {:?}", inf.fallidos);
        assert_eq!(inf.escritos.len(), STACK.len(), "deberia escribir todo");
        assert!(inf.supervisor_cambiado, "el supervisor cambio");

        // Second time: it doesn't touch anything.
        let inf2 = reconciliar(&cfg);
        assert!(inf2.escritos.is_empty(), "reescribio: {:?}", inf2.escritos);
        assert_eq!(inf2.correctos.len(), STACK.len());
        assert!(!inf2.supervisor_cambiado);

        // The status matches.
        for e in estado(&cfg) {
            assert!(e.ok, "{} no coincide", e.ruta);
        }
        let _ = std::fs::remove_dir_all(Path::new(&p).parent().unwrap());
    }

    #[test]
    fn reconciliar_repara_un_fichero_manipulado() {
        let p = prefijo_temporal();
        let cfg = Config {
            prefijo: p.clone(),
            android: true,
        };
        reconciliar(&cfg);
        // Someone touches the supervisor.
        let sup = Path::new(&p)
            .parent()
            .unwrap()
            .join("service.d")
            .join("99-megadaemon.sh");
        std::fs::write(&sup, "# manipulado\n").expect("escritura");
        let inf = reconciliar(&cfg);
        assert_eq!(
            inf.escritos.len(),
            1,
            "solo el manipulado: {:?}",
            inf.escritos
        );
        assert!(inf.supervisor_cambiado);
        assert_eq!(
            hash_de(&sup).as_deref(),
            Some(hash_esperado(&STACK[0]).as_str()),
            "no se reparo"
        );
        let _ = std::fs::remove_dir_all(Path::new(&p).parent().unwrap());
    }

    #[test]
    fn reconciliar_borra_las_copias_bak_del_service_d() {
        // MEASURED (2026-11-28, movil): el `.bak` del supervisor dentro de
        // `service.d/` era un SEGUNDO supervisor (Magisk ejecuta todo lo
        // ejecutable de ahi) => bucle de reinicios y tunel mcp-legacy
        // relaunched non-stop.
        let p = prefijo_temporal();
        let cfg = Config {
            prefijo: p.clone(),
            android: true,
        };
        reconciliar(&cfg);
        let dir = Path::new(&p).parent().unwrap().join("service.d");
        let bak = dir.join("99-megadaemon.sh.bak-50k");
        std::fs::write(&bak, "#!/bin/sh\n# copia vieja\n").expect("escritura");
        let otro = dir.join("99-megadaemon.sh.otro");
        std::fs::write(&otro, "#!/bin/sh\n").expect("escritura");
        // A file from ANOTHER app is not touched.
        let ajeno = dir.join("99-otra-app.sh");
        std::fs::write(&ajeno, "#!/bin/sh\n").expect("escritura");

        let inf = reconciliar(&cfg);
        assert!(
            inf.borrados.iter().any(|b| b.contains(".bak-50k")),
            "no se borro la copia: {:?}",
            inf.borrados
        );
        assert!(
            inf.borrados.iter().any(|b| b.contains(".otro")),
            "no se borro la copia: {:?}",
            inf.borrados
        );
        assert!(!bak.exists(), "la copia sigue en service.d");
        assert!(!otro.exists(), "la copia sigue en service.d");
        assert!(ajeno.exists(), "no se debe tocar lo de otras apps");
        // The canonical one is still there.
        assert!(dir.join("99-megadaemon.sh").exists());
        let _ = std::fs::remove_dir_all(Path::new(&p).parent().unwrap());
    }

    #[test]
    fn el_estado_json_es_consistente() {
        let p = prefijo_temporal();
        let cfg = Config {
            prefijo: p.clone(),
            android: true,
        };
        let v = estado_json(&cfg);
        assert_eq!(v["total"].as_u64().unwrap(), STACK.len() as u64);
        assert_eq!(v["desfasados"].as_u64().unwrap(), STACK.len() as u64);
        reconciliar(&cfg);
        let v2 = estado_json(&cfg);
        assert_eq!(v2["desfasados"].as_u64().unwrap(), 0);
        assert_eq!(v2["correctos"].as_u64().unwrap(), STACK.len() as u64);
        let _ = std::fs::remove_dir_all(Path::new(&p).parent().unwrap());
    }
}
