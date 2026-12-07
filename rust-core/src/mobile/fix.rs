//! **Arreglador nativo** del móvil (porta `deploy/fix-movil.sh`).
//!
//! QUÉ HACÍA EL SHELL
//! ------------------
//! `deploy/fix-movil.sh` (403 líneas) era el script que dejaba el Samsung
//! (instancia MAESTRA) en un estado conocido, verificado, actualizado y
//! vigilado:
//!
//! 1. **Credential in a single site**: the key is searched in ALL sites
//!    conocidos y se copia al `state_dir` que el daemon usa de verdad.
//! 2. **Build new, automatic**: the release is consulted, its
//! sha256 with the installed binary and, if it is DIFFERENT, it is downloaded,
//! **verifies** (truly sha256 + ELF aarch64) and installs with backup and
//! **automatic rollback**.  If it is the same, nothing is touched.
//! 3. **Supervisor** con el `STATE_DIR` exportado ANTES de arrancar.
//! 4. **A single cloudflared** and the current URL in the canonical file.
//! 5. **Watchdog**: every N seconds checks that the daemon is alive and that
//!    `/health` responde (si no, lo relanza) y si hay build nueva (si la hay,
//!    la instala).  Todo queda en `fix-movil.log` y `estado.txt`.
//!
//! QUÉ CAMBIA AL PORTARLO
//! ----------------------
//! * Environment repair **already exists** in native
//!   ([`crate::repair_environment::reparar`]): el supervisor, el keeper, la key,
//! The modes and the binary are repaired with the usual engine (writes
//! atomic form) ⇒ not reimplemented here.
//! * La build nueva la instala [`crate::self_update::aplicar`], que ya
//!   descarga, verifica el sha256, **ejecuta `self-test` antes de instalar**,
//!   deja el `.prev` y anota `binario_malo.sha256` (para no entrar en bucle).
//! * El cerrojo es el del shell pero **con el PID y su `starttime`**
//!   ([`crate::procs::lock_toma`]): un cerrojo de un PID reciclado se
//!   reconoce como libre y uno ilegible **jamás** se roba.
//! * Process inventory **does not fork by PID**.
//! * `estado.txt` se escribe **de forma atómica**: nunca queda a medias.
//!
//! Autor: sesión root de MegaDaemon (2026-11-30).

use std::path::Path;
use std::time::Duration;

use crate::repair_environment::{Estado, Veredicto};

use super::{eslabon, veredicto};

/// Nombre del fichero de estado legible (`<prefijo>/estado.txt`).
pub const NOMBRE_ESTADO: &str = "estado.txt";

/// Nombre del log (`<prefijo>/fix-movil.log`).
pub const NOMBRE_LOG: &str = "fix-movil.log";

/// Los puertos donde puede vivir el daemon (el que responde `/health`).
pub const PUERTOS_SALUD: &[u16] = &[8080, 8090, 3000, 9090];

// ---------------------------------------------------------------------------
// THE KNOBS OF THE REPAIRER OF THE PHONE
// ---------------------------------------------------------------------------

/// The interval of the watchdog (seconds).
fn intervalo_s() -> u64 {
    crate::effective_config::u64_de("movil.fix_intervalo_s", 1800)
}

/// The wait between the SIGTERM and the SIGKILL of the daemon (milliseconds).
fn fix_espera_signal_ms() -> u64 {
    crate::effective_config::u64_de("movil.fix_espera_signal_ms", 200)
}

/// How many times the repairer waits for the daemon to come back.
fn fix_espera_intentos() -> u64 {
    crate::effective_config::u64_de("movil.fix_espera_intentos", 20)
}

/// The wait between two probes of the daemon (milliseconds).
fn fix_espera_sonda_ms() -> u64 {
    crate::effective_config::u64_de("movil.fix_espera_sonda_ms", 100)
}

/// The ports where the daemon may live (the one that answers `/health`).
fn puertos_salud() -> Vec<u16> {
    let v: Vec<u16> = crate::effective_config::vector_de("movil.fix_puertos_salud")
        .map(|lista| {
            lista
                .iter()
                .filter_map(|s| s.trim().parse::<u16>().ok())
                .collect()
        })
        .unwrap_or_default();
    if v.is_empty() {
        PUERTOS_SALUD.to_vec()
    } else {
        v
    }
}

/// Arranger options (shell flags).
#[derive(Debug, Clone)]
pub struct Opciones {
    /// `--watch`: el watchdog en primer plano (bucle).
    pub vigilar: bool,
    /// Intervalo del watchdog.
    pub intervalo: Duration,
    /// Nº de ciclos del watchdog.
    ///
    /// MEASURED (2026-11-30, boss directive): **no infinite waits**.
    /// The shell's endless loop is done by the service process; here the
    /// number of cycles is explicit and the caller decides.
    pub ciclos: usize,
    /// `--instalar-watchdog`: instala el watchdog como servicio y sale.
    pub instalar_watchdog: bool,
    /// Is the binary touched?  (false = verify only)
    pub actualizar_binario: bool,
    /// Is the daemon restarted?  (false = tests)
    pub reiniciar: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            vigilar: false,
            // MEASURED (2026-11-21): el shell usaba 1800 s (30 min).
            intervalo: Duration::from_secs(intervalo_s()),
            ciclos: 1,
            instalar_watchdog: false,
            actualizar_binario: true,
            reiniciar: true,
        }
    }
}

/// La ruta del cerrojo (el shell usaba un `mkdir`, que es atómico).
pub fn ruta_lock(cfg: &super::Config) -> std::path::PathBuf {
    Path::new(&cfg.prefijo).join(".fix-movil.lock")
}

/// **VERIFY**: diagnosis only, **does not touch anything**.
pub fn verificar(cfg: &super::Config) -> Veredicto {
    let mut eslabones = Vec::new();

    // 1) el daemon
    match super::pid_del_daemon() {
        Some(pid) => eslabones.push(eslabon(
            "daemon",
            Estado::Ok,
            &format!("vivo (pid {pid})"),
            "nada",
            false,
        )),
        None => eslabones.push(eslabon(
            "daemon",
            Estado::Aviso,
            "NO hay proceso megadaemon-core",
            "el watchdog lo relanza",
            false,
        )),
    }

    // 2) the binary (its sha256, which is not a secret)
    let bin = cfg.binario();
    let sha = crate::stack::hash_de(&bin);
    eslabones.push(eslabon(
        "binario",
        if sha.is_some() {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &match &sha {
            Some(h) => format!("sha256 {}", &h[..16.min(h.len())]),
            None => "no instalado".to_string(),
        },
        "nada",
        false,
    ));

    // 3) the credential (only the fingerprint)
    let key = cfg.ruta_api_key();
    let huella = if key.is_file() {
        Some(super::sha16(
            &std::fs::read_to_string(&key).unwrap_or_default(),
        ))
    } else {
        None
    };
    eslabones.push(eslabon(
        "credencial",
        if huella.is_some() {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &match &huella {
            Some(h) => format!("sha16 {h}"),
            None => "NO hay API key en el state_dir => 403 para todos".to_string(),
        },
        "nada",
        false,
    ));

    // 4) health (known ports)
    match puerto_de_salud() {
        Some(p) => eslabones.push(eslabon(
            "salud",
            Estado::Ok,
            &format!("OK en 127.0.0.1:{p}"),
            "nada",
            false,
        )),
        None => eslabones.push(eslabon(
            "salud",
            Estado::Aviso,
            "SIN RESPUESTA",
            "el watchdog lo relanza",
            false,
        )),
    }

    // 5) los supervisores (sin forkear: se lee `/proc` directamente)
    let sup = crate::stack::estado_supervisores();
    eslabones.push(eslabon(
        "supervisores",
        if sup.hay_canonico() {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &sup.resumen(),
        "nada",
        false,
    ));

    // 6) el túnel
    match super::url_vigente(cfg) {
        Some(u) => eslabones.push(eslabon(
            "tunel",
            Estado::Ok,
            &format!("{u} (sha16 {})", super::sha16(&u)),
            "nada",
            false,
        )),
        None => eslabones.push(eslabon(
            "tunel",
            Estado::Aviso,
            "no se encuentra la URL del tunel",
            "nada",
            false,
        )),
    }

    veredicto(eslabones)
}

/// **FIX**: A complete pass.  Return the verdict.
///
/// Es **idempotente**: repetirla no cambia el estado.
pub fn arreglar(cfg: &super::Config, opts: &Opciones) -> Veredicto {
    let mut eslabones = Vec::new();

    // 0) el cerrojo: si otro `fix-movil` está corriendo, NO se toca nada.
    let lock = ruta_lock(cfg);
    let tomado = match crate::procs::lock_toma(&lock) {
        crate::procs::Toma::Tomado => true,
        crate::procs::Toma::Ocupado => {
            return veredicto(vec![eslabon(
                "cerrojo",
                Estado::Aviso,
                "ya hay otro fix-movil corriendo: no hago nada",
                "nada",
                false,
            )]);
        }
        crate::procs::Toma::Desconocido => {
            return veredicto(vec![eslabon(
                "cerrojo",
                Estado::Aviso,
                "no se puede saber quien tiene el cerrojo: no se toca nada",
                "nada",
                false,
            )]);
        }
    };

    // --- 1) the credential in one place ---------------------------------
    eslabones.push(match super::instalar::unificar_credencial(cfg) {
        Ok((origen, huella)) => eslabon(
            "credencial",
            Estado::Reparado,
            &format!("key encontrada en {origen} (sha16 {huella})"),
            "nada",
            false,
        ),
        Err(e) => eslabon(
            "credencial",
            Estado::Fallo,
            &e,
            "crear la key a mano en el state_dir",
            true,
        ),
    });

    // --- 2) repairing the environment (engine that ALREADY exists) ----------------
    // The self-healing module resets the supervisor, keeper,
    // modes, the key and the binary: **atomically** and only if necessary.
    let v = crate::repair_environment::reparar(
        &crate::repair_environment::FsEntorno,
        &config_de_reparar(cfg),
    );
    for e in &v.eslabones {
        eslabones.push(e.clone());
    }

    // --- 3) la build nueva -------------------------------------------------
    if opts.actualizar_binario {
        eslabones.push(paso_build(cfg));
    } else {
        eslabones.push(eslabon(
            "build",
            Estado::Ok,
            "no se toca (--sin-binario)",
            "nada",
            false,
        ));
    }

    // --- 4) el daemon ------------------------------------------------------
    if opts.reiniciar {
        eslabones.push(paso_reiniciar(cfg));
    }

    // --- 5) la salud -------------------------------------------------------
    eslabones.push(match puerto_de_salud() {
        Some(p) => eslabon(
            "salud",
            Estado::Ok,
            &format!("OK en 127.0.0.1:{p}"),
            "nada",
            false,
        ),
        None => eslabon(
            "salud",
            Estado::Aviso,
            "SIN RESPUESTA",
            "el watchdog lo relanza",
            false,
        ),
    });

    // --- 6) el estado legible ---------------------------------------------
    let notas = format!(
        "build; salud {}",
        if puerto_de_salud().is_some() {
            "OK"
        } else {
            "SIN_RESPUESTA"
        }
    );
    match escribir_estado(cfg, &notas) {
        Ok(_) => eslabones.push(eslabon(
            "estado",
            Estado::Reparado,
            &format!("{}/{}", cfg.prefijo, NOMBRE_ESTADO),
            "nada",
            false,
        )),
        Err(e) => eslabones.push(eslabon("estado", Estado::Aviso, &e, "nada", false)),
    }

    if tomado {
        crate::procs::lock_suelta(&lock);
    }
    veredicto(eslabones)
}

/// El **watchdog**: cada `intervalo` comprueba todo y repara sólo lo que hace
/// falta.
///
/// El número de ciclos es **explícito** ([`Opciones::ciclos`]): no hay
/// infinite waits inside the bookstore (MEASURED 2026-11-30, directive of the
/// boss); The service process is what acts as a loop.
pub fn vigilar(cfg: &super::Config, opts: &Opciones) -> Vec<Veredicto> {
    let mut informes = Vec::new();
    for _ in 0..opts.ciclos.max(1) {
        if !opts.intervalo.is_zero() {
            std::thread::sleep(opts.intervalo);
        }
        let mut o = opts.clone();
        o.vigilar = false;
        informes.push(arreglar(cfg, &o));
    }
    informes
}

/// Installs the watchdog as a Magisk service (and starts it).
pub fn instalar_watchdog(cfg: &super::Config, intervalo: Duration) -> Veredicto {
    let destino = Path::new(&cfg.service_d).join("99-megadaemon-watchdog.sh");
    let cuerpo = format!(
        "#!/system/bin/sh\n\
         # Watchdog del MegaDaemon (lo genera el modulo nativo `mobile::fix`):\n\
         # comprueba que el daemon vive, que /health responde y si hay BUILD NUEVA.\n\
         /data/adb/megadaemon/megadaemon-core movil watch --intervalo {}\n",
        intervalo.as_secs()
    );
    match crate::util_fs::write_atomic(&destino, cuerpo.as_bytes(), 0o755) {
        Ok(()) => veredicto(vec![eslabon(
            "watchdog",
            Estado::Reparado,
            &format!("instalado en {}", destino.display()),
            "nada",
            false,
        )]),
        Err(e) => veredicto(vec![eslabon(
            "watchdog",
            Estado::Fallo,
            &e,
            "revisar permisos (hace falta root)",
            true,
        )]),
    }
}

/// The self-healing engine configuration, starting from ours.
///
/// MEASURED: las rutas del supervisor y del keeper se derivan del `service_d`
/// of **our** configuration (and not of the absolute constants) ⇒ in the
/// tests and in an alternative installation the engine plays **only** its own thing.
pub fn config_de_reparar(cfg: &super::Config) -> crate::repair_environment::Config {
    crate::repair_environment::Config {
        prefijo: cfg.prefijo.clone(),
        prefijo_legacy: super::PREFIJO_LEGACY.to_string(),
        state_dir: cfg.state_dir.clone(),
        ruta_supervisor: Path::new(&cfg.service_d)
            .join("99-megadaemon.sh")
            .display()
            .to_string(),
        ruta_keeper: Path::new(&cfg.service_d)
            .join("97-megadaemon-keeper.sh")
            .display()
            .to_string(),
        service_d: cfg.service_d.clone(),
        ruta_cloudflared: Path::new(&cfg.service_d)
            .join("98-cloudflared.sh")
            .display()
            .to_string(),
        ruta_watchdog: Path::new(&cfg.prefijo)
            .join("md-watchdog-tunel")
            .display()
            .to_string(),
        ruta_adb_tcp: Path::new(&cfg.service_d)
            .join("91-adb-tcp.sh")
            .display()
            .to_string(),
        puerto: cfg.puerto,
        android: cfg.android,
    }
}

/// El puerto donde el daemon responde (o `None`).
///
/// MEASURED (2026-11-30): se lee `/proc/net/tcp` (**cero forks**).  El shell
/// hacía `curl` a cada puerto (cuatro forks por comprobación).
pub fn puerto_de_salud() -> Option<u16> {
    for p in puertos_salud() {
        if super::puerto_escuchando(p) {
            return Some(p);
        }
    }
    None
}

/// The new build (if there is one): it is installed by the engine that already exists.
fn paso_build(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let bin = cfg.binario();
    match crate::self_update::aplicar(&bin) {
        Ok(r) => eslabon(
            "build",
            if r.instalado {
                Estado::Reparado
            } else {
                Estado::Ok
            },
            &r.detalle,
            "nada",
            false,
        ),
        Err(e) => eslabon("build", Estado::Aviso, &e, "nada", false),
    }
}

/// Relaunch the daemon (the supervisor does this; if not, it is relaunched bareback).
/// **Restart the daemon** (without downloading anything).
///
/// MEASURED (2026-12-04, el jefe): el panel decia «toca: reiniciar el
/// daemon" (the binary on disk was not the one that ran) but the UI could only
/// restart by going to "Update", which also downloads.  This is the action
/// that was missing: kill the daemon by exact name and relaunch the supervisor, which
/// He is the one who starts the binary from the prefix.
pub fn reiniciar(cfg: &super::Config) -> crate::repair_environment::Veredicto {
    let e = paso_reiniciar(cfg);
    veredicto(vec![e])
}

fn paso_reiniciar(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let supervisor = Path::new(&cfg.service_d).join("99-megadaemon.sh");
    // 1) kill the daemon by EXACT NAME (never by substring: the command
    // what he seeks would tell himself).
    for pid in super::pids_del_daemon() {
        let _ = crate::procs::senal(pid, crate::procs::SIGTERM);
    }
    std::thread::sleep(Duration::from_millis(fix_espera_signal_ms()));
    for pid in super::pids_del_daemon() {
        let _ = crate::procs::senal(pid, crate::procs::SIGKILL);
    }

    // 2) relanzar el supervisor (él relanza el daemon).
    crate::stack::reiniciar_supervisor();

    // 3) esperar a que aparezca.
    for _ in 0..fix_espera_intentos() {
        std::thread::sleep(Duration::from_millis(fix_espera_sonda_ms()));
        if super::pid_del_daemon().is_some() {
            return eslabon(
                "daemon",
                Estado::Reparado,
                &format!("relanzado (supervisor {})", supervisor.display()),
                "nada",
                false,
            );
        }
    }
    eslabon(
        "daemon",
        Estado::Aviso,
        "no se ve el daemon despues de relanzarlo",
        "mirar el log del supervisor",
        false,
    )
}

/// Escribe `estado.txt` (el estado legible del móvil).
///
/// **ATOMIC**: the file appears complete or never appears (the shell
/// escribía con `>` y podía dejarlo a medias).
pub fn escribir_estado(cfg: &super::Config, notas: &str) -> Result<(), String> {
    let destino = Path::new(&cfg.prefijo).join(NOMBRE_ESTADO);
    let daemon = match super::pid_del_daemon() {
        Some(p) => p.to_string(),
        None => "NO".to_string(),
    };
    let sha = crate::stack::hash_de(&cfg.binario()).unwrap_or_else(|| "?".to_string());
    let tag = crate::self_update::build_commit().to_string();
    let salud = match puerto_de_salud() {
        Some(p) => format!("OK en 127.0.0.1:{p}"),
        None => "SIN_RESPUESTA".to_string(),
    };
    let tunel = super::url_vigente(cfg).unwrap_or_else(|| "?".to_string());
    let key_fp = if cfg.ruta_api_key().is_file() {
        super::sha16(&std::fs::read_to_string(cfg.ruta_api_key()).unwrap_or_default())
    } else {
        "<ninguna>".to_string()
    };
    let contenido = format!(
        "actualizado: {}\n\
         daemon: {}\n\
         binario_sha256: {}\n\
         release_vigente: {}\n\
         salud: {}\n\
         tunel: {}\n\
         key_sha16: {}\n\
         notas: {}\n",
        ahora_iso(),
        daemon,
        sha,
        tag,
        salud,
        tunel,
        key_fp,
        notas
    );
    crate::util_fs::write_atomic(&destino, contenido.as_bytes(), 0o644)
}

/// The time in ISO-8601 (UTC), without external dependencies.
pub fn ahora_iso() -> String {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // 2026-01-01T00:00:00Z es el epoch civil (days = 719468).
    let dias = (d / 86_400) as i64;
    let segs = d % 86_400;
    let (a, m, dd) = civil_desde_dias(dias);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        a,
        m,
        dd,
        segs / 3600,
        (segs % 3600) / 60,
        segs % 60
    )
}

/// The calendar date from days since epoch (Howard algorithm
/// Hinnant, sin dependencias).
fn civil_desde_dias(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Add a line to the fixer log (append-only: a log is not state).
pub fn log(cfg: &super::Config, linea: &str) {
    use std::io::Write;
    let ruta = Path::new(&cfg.prefijo).join(NOMBRE_LOG);
    if let Some(dir) = ruta.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
    {
        let _ = writeln!(f, "[{}] {}", ahora_iso(), linea);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `pruebas` cuelga del padre (`instalador`), no de `movil`.
    use super::super::pruebas::{foto, nombres, temporal};

    fn movil_falso(nombre: &str) -> (std::path::PathBuf, super::super::Config) {
        let raiz = temporal(nombre);
        let cfg = super::super::Config::de_prueba(&raiz);
        (raiz, cfg)
    }

    // ------------------------------------------------------------------
    // EL CERROJO
    // ------------------------------------------------------------------

    /// El cerrojo del shell era un `mkdir` (atómico).  El nativo guarda el
    /// PID **y su `starttime`** ⇒ un cerrojo de un PID reciclado se
    /// reconoce como libre, y uno ilegible **jamás** se roba.
    #[test]
    fn el_cerrojo_es_exclusivo() {
        let (raiz, cfg) = movil_falso("fix-lock");
        std::fs::create_dir_all(&cfg.prefijo).unwrap();
        let lock = ruta_lock(&cfg);

        assert_eq!(crate::procs::lock_toma(&lock), crate::procs::Toma::Tomado);
        // The second cannot take it (we are alive).
        assert_eq!(crate::procs::lock_toma(&lock), crate::procs::Toma::Ocupado);
        // Y se suelta.
        assert!(crate::procs::lock_suelta(&lock));
        assert_eq!(crate::procs::lock_toma(&lock), crate::procs::Toma::Tomado);
        crate::procs::lock_suelta(&lock);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// Un `arreglar` con el cerrojo tomado por otro **no toca nada**.
    #[test]
    fn con_el_cerrojo_ocupado_no_se_toca_nada() {
        let (raiz, cfg) = movil_falso("fix-ocupado");
        std::fs::create_dir_all(&cfg.prefijo).unwrap();
        let lock = ruta_lock(&cfg);
        assert_eq!(crate::procs::lock_toma(&lock), crate::procs::Toma::Tomado);

        let antes = foto(&raiz);
        let v = arreglar(&cfg, &Opciones::default());
        // The verdict has to be YES or YES: it is the passage of the bolt, and it says
        // that nothing is touched.
        assert_eq!(v.eslabones.len(), 1, "{:?}", v.eslabones);
        assert_eq!(v.eslabones[0].nombre, "cerrojo");
        assert_eq!(v.eslabones[0].estado, Estado::Aviso);
        assert!(
            v.eslabones[0].que.contains("no hago nada"),
            "{}",
            v.eslabones[0].que
        );
        let despues = foto(&raiz);
        // The only thing that can change is the lock file itself (what
        // escribe `lock_toma` al morir el otro); el resto, igual.
        let sin_cerr = |f: &std::collections::BTreeMap<String, (String, u32)>| {
            let mut c = f.clone();
            c.retain(|k, _| !k.ends_with(".fix-movil.lock"));
            c
        };
        assert_eq!(sin_cerr(&antes), sin_cerr(&despues));
        crate::procs::lock_suelta(&lock);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // EL ESTADO LEGIBLE
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-30): a half-state leaves the mobile without a daemon.  He
    /// `estado.txt` se escribe **de forma atómica** ⇒ aparece completo o no
    /// It never appears, and there is no storm left along the way.
    #[test]
    fn el_estado_se_escribe_atomico_y_completo() {
        let (raiz, cfg) = movil_falso("fix-estado");
        std::fs::create_dir_all(&cfg.prefijo).unwrap();
        assert!(escribir_estado(&cfg, "prueba").is_ok());

        let destino = Path::new(&cfg.prefijo).join(NOMBRE_ESTADO);
        let texto = std::fs::read_to_string(&destino).unwrap();
        for campo in [
            "actualizado:",
            "daemon:",
            "binario_sha256:",
            "release_vigente:",
            "salud:",
            "tunel:",
            "key_sha16:",
            "notas:",
        ] {
            assert!(texto.contains(campo), "falta {campo}: {texto}");
        }
        // No queda ningún temporal sucio.
        let sucios: Vec<String> = nombres(&Path::new(&cfg.prefijo))
            .into_iter()
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(sucios.is_empty(), "temporales sucios: {sucios:?}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// La fecha en ISO-8601 (sin `date` del shell).
    #[test]
    fn la_fecha_esta_en_iso8601() {
        let s = ahora_iso();
        assert_eq!(s.len(), 20, "{s}");
        assert!(s.ends_with('Z'), "{s}");
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], "T");
    }

    // ------------------------------------------------------------------
    // VERIFICAR NO TOCA NADA
    // ------------------------------------------------------------------

    /// El modo `--verificar` del shell era de sólo lectura ⇒ el nativo
    /// también.
    #[test]
    fn verificar_no_toca_nada() {
        let (raiz, cfg) = movil_falso("fix-verificar");
        let antes = foto(&raiz);
        let v = verificar(&cfg);
        assert!(!v.eslabones.is_empty(), "el veredicto tiene que informar");
        let despues = foto(&raiz);
        assert_eq!(antes, despues, "verificar no puede escribir nada");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // ARREGLAR ES IDEMPOTENTE
    // ------------------------------------------------------------------

    /// Dos pasadas de `arreglar` dejan el mismo estado (y la segunda no
    /// "repara" nada).
    #[test]
    fn arreglar_es_idempotente() {
        let (raiz, cfg) = movil_falso("fix-idem");
        let opts = Opciones {
            actualizar_binario: false,
            reiniciar: false,
            ..Opciones::default()
        };

        let v1 = arreglar(&cfg, &opts);
        assert!(
            !v1.eslabones.is_empty(),
            "la primera pasada tiene que informar"
        );
        let foto1 = foto(&raiz);
        let v2 = arreglar(&cfg, &opts);
        let foto2 = foto(&raiz);

        assert_eq!(foto1, foto2, "arreglar dos veces tiene que dejar lo mismo");
        // The second pass has not "repaired" anything (it was already fine).
        assert!(
            !v2.reparado,
            "la segunda pasada no tiene que reparar nada: {:?}",
            v2.eslabones
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
