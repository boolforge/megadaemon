//! **Native Bootstrap** of the mobile (ports `deploy/bootstrap_megadaemon.sh` and
//! `deploy/bootstrap-movil.sh`).
//!
//! WHAT THE TWO SHELL SCRIPTS DID
//! ------------------------
//! `bootstrap_megadaemon.sh` (239 lines) leaves the mobile **installed, with URL
//! fixed URL and alive**:
//!
//! 1. preflight: root, directories, binary, DuckDNS, supervisor;
//! 2. **green**: does NOT install if `main` CI is not green (`--force`
//!    skips it);
//! 3. install: the latest Android build, with sha256 verified and
//! atomic facility;
//! 4. Sticky URL: Canonical DuckDNS + channel post;
//! 5. ultra robust: always active supervisor + probe with backoff (3 faults
//! CONTINUED, 30 s) and hot standby on restart (45 s): never a loop
//!    restarts;
//! 6. rollback: if the new build does not respond, the previous one is restored.
//!
//! `bootstrap-movil.sh` (145 lines) is the same path but **without PC or adb**:
//! persistent route, sha256, supervisor + keeper, environment with auto-update every
//! 30 min, boot, and the **API key** (without it the daemon starts "healthy" but
//! everything remains in 403).
//!
//! WHAT CHANGES IN THE PORT
//! ----------------------
//! * Binary download and verification is **delegated** to
//!   [`crate::self_update::aplicar`] (which already checks sha256, runs
//! `self-test` before installing and leave the `.prev`).
//! * The API key is minted with the engine that already exists
//!   ([`crate::api_key::ApiKeyConfig::generate_and_store`]), not with a
//!   shell `head -c 32 /dev/urandom | base64`.
//! * The environment (`.env`) is written **idempotently and atomic**: the
//! key is never duplicated and the file is not touched if it is already good.
//! * Supervisor and keeper are installed from [`crate::stack::STACK`].
//! * Shell probe (bash `/dev/tcp`, which **does not exist** in Android
//!   `sh`) is done by reading `/proc/net/tcp` ([`super::puerto_escuchando`]).
//!
//! Author: MegaDaemon root session (2026-11-30).

use std::path::Path;
use std::time::Duration;

use crate::repair_environment::{Estado, Veredicto};

use super::{eslabon, veredicto};

/// Default canonical (DuckDNS) domain.
pub const DOMINIO_POR_DEFECTO: &str = "mdtmfnc.duckdns.org";

// ---------------------------------------------------------------------------
// THE KNOBS OF THE BOOTSTRAP
// ---------------------------------------------------------------------------

/// The wait between two probes of the daemon (seconds).
fn intervalo_sonda_s() -> u64 {
    crate::effective_config::u64_de("movil.bootstrap_intervalo_sonda_s", 30)
}

/// How many probes are made before giving up.
fn esperas() -> u32 {
    crate::effective_config::u64_de("movil.bootstrap_esperas", 12) as u32
}

/// How many CONSECUTIVE failures abort the probe.
fn fallos_seguidos() -> u32 {
    crate::effective_config::u64_de("movil.bootstrap_fallos_seguidos", 3) as u32
}

/// The interval of the auto-updater that the bootstrap writes in the env.
fn auto_update_intervalo_min() -> String {
    crate::effective_config::string_de("movil.bootstrap_auto_update_intervalo_min", "30")
}

/// Bootstrap options (shell flags).
#[derive(Debug, Clone)]
pub struct Opciones {
    /// `--check`: only diagnoses, does not touch anything.
    pub check_only: bool,
    /// `--force`: install even if the CI is not green.
    pub force: bool,
    /// `--no-restart`: do not restart the daemon at the end.
    pub no_restart: bool,
    /// Is the binary touched?  (false = diagnosis and tests)
    pub actualizar_binario: bool,
    /// Wait between probes.
    pub intervalo_sonda: Duration,
    /// Maximum number of probes.
    pub esperas: u32,
    /// FOLLOWING failures that cause the probe to abort (never 1: a slow start
    /// would be read as "fallen").
    pub fallos_seguidos: u32,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            check_only: false,
            force: false,
            no_restart: false,
            actualizar_binario: true,
            // MEASURED (2026-11-23): 3 CONSECUTIVE failures and 30 s between probes
            // (never 5 s: a slow start would be read as "dropped" and
            // restart a healthy daemon).
            intervalo_sonda: Duration::from_secs(intervalo_sonda_s()),
            esperas: esperas(),
            fallos_seguidos: fallos_seguidos(),
        }
    }
}

/// The status of the `main` CI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCi {
    /// Green: safe to install.
    Verde,
    /// Red: do NOT install (unless `--force`).
    Rojo,
    /// Could not query (no network): warn and continue.
    Desconocido,
}

impl EstadoCi {
    /// One line for the report.
    pub fn as_str(&self) -> &'static str {
        match self {
            EstadoCi::Verde => "verde",
            EstadoCi::Rojo => "rojo",
            EstadoCi::Desconocido => "desconocido",
        }
    }
}

/// Effective canonical domain (`MEGADAEMON_DUCKDNS_DOMAIN` or
/// default).
pub fn dominio_canonico() -> String {
    std::env::var("MEGADAEMON_DUCKDNS_DOMAIN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DOMINIO_POR_DEFECTO.to_string())
}

/// The **fixed URL** (canonical) of the mobile: does not expire with quick tunnels.
pub fn url_canonica() -> String {
    format!("https://{}", dominio_canonico())
}

/// Queries `main` CI status.
///
/// Without GitHub API (or no network) cannot check => [`EstadoCi::Desconocido`]
/// (the gate is a HELP, not a dead-end condition: the shell continued).
pub fn estado_ci(repo: &str) -> EstadoCi {
    let url = format!("https://api.github.com/repos/{repo}/actions/runs?branch=main&per_page=1");
    let Ok(texto) = crate::self_update::descargar_texto(&url) else {
        return EstadoCi::Desconocido;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&texto) else {
        return EstadoCi::Desconocido;
    };
    let conclusion = v
        .get("workflow_runs")
        .and_then(|r| r.get(0))
        .and_then(|r| r.get("conclusion"))
        .and_then(|c| c.as_str());
    match conclusion {
        Some("success") => EstadoCi::Verde,
        Some(_) => EstadoCi::Rojo,
        None => EstadoCi::Desconocido,
    }
}

/// **BOOTSTRAP**: leaves the mobile installed, with a fixed and live URL.
///
/// It is **idempotent**: it can be repeated as many times as necessary and the
/// final state is EXACTLY the same.
pub fn bootstrap(cfg: &super::Config, opts: &Opciones) -> Veredicto {
    let mut eslabones = Vec::new();

    // --- 0) `--check` mode: READ-ONLY ------------------------------------
    //
    // MEASURED: shell created directories BEFORE checking `--check`
    // (`mkdir -p '$PREFIX' '$STATE'` was in preflight), so its
    // "diagnosis" he wrote on his cell phone.  Here the check mode does not work
    // nothing**: it is limited to saying what there is.
    if opts.check_only {
        eslabones.push(eslabon(
            "prefijo",
            if Path::new(&cfg.prefijo).exists() {
                Estado::Ok
            } else {
                Estado::Aviso
            },
            &cfg.prefijo,
            "nada",
            false,
        ));
        eslabones.push(eslabon(
            "state_dir",
            if Path::new(&cfg.state_dir).exists() {
                Estado::Ok
            } else {
                Estado::Aviso
            },
            &cfg.state_dir,
            "nada",
            false,
        ));
        eslabones.push(eslabon(
            "binario",
            if cfg.binario().is_file() {
                Estado::Ok
            } else {
                Estado::Aviso
            },
            &cfg.binario().display().to_string(),
            "nada",
            false,
        ));
        eslabones.push(eslabon(
            "url_fija",
            Estado::Ok,
            &url_canonica(),
            "nada",
            false,
        ));
        return veredicto(eslabones);
    }

    // --- 1) preflight ----------------------------------------------------
    eslabones.push(paso_directorios(cfg));

    // --- 2) the IC must be green ---------------------------------
    //
    // MEASURED (shell): with `--force`, CI is **not even queried**
    // (`if [ "$FORCE" = "0" ] && [ "$CHECK_ONLY" = "0" ]`).
    if opts.force {
        eslabones.push(eslabon(
            "ci",
            Estado::Ok,
            "omitido (--force): se instala sin consultar el CI",
            "nada",
            false,
        ));
    } else {
        match estado_ci(&repo_por_defecto()) {
            EstadoCi::Verde => eslabones.push(eslabon(
                "ci",
                Estado::Ok,
                "CI en verde: se puede instalar",
                "nada",
                false,
            )),
            EstadoCi::Rojo => {
                eslabones.push(eslabon(
                    "ci",
                    Estado::Fallo,
                    "el CI de main NO esta en verde: NO se instala",
                    "usar --force si de verdad quieres",
                    true,
                ));
                // The shell exited with code 3 WITHOUT touching anything else.
                return veredicto(eslabones);
            }
            EstadoCi::Desconocido => eslabones.push(eslabon(
                "ci",
                Estado::Aviso,
                "no se pudo consultar el CI (sin red): se instala igualmente",
                "nada",
                false,
            )),
        }
    }

    // --- 3) binary -------------------------------------------------------
    if opts.actualizar_binario {
        eslabones.push(paso_binario(cfg));
    } else {
        eslabones.push(eslabon(
            "binario",
            Estado::Ok,
            "no se toca (--sin-binario)",
            "nada",
            false,
        ));
    }

    // --- 3) the credential (without it EVERYTHING is 403) ----------------------
    eslabones.push(paso_credencial(cfg));

    // --- 4) environment (idempotent) -------------------------------------
    eslabones.push(paso_entorno(cfg));

    // --- 5) the supervisor and the keeper (from STACK) ------------------------
    eslabones.push(paso_stack(cfg));

    // --- 6) fixed URL + channel publish ----------------------------------
    eslabones.push(paso_url_fija(cfg));

    // --- 7) ALWAYS ALIVE: probe with backoff + rollback ----------------------
    if opts.no_restart {
        eslabones.push(eslabon(
            "vivo",
            Estado::Ok,
            "omitido (--no-restart)",
            "nada",
            false,
        ));
    } else {
        eslabones.push(paso_sonda(cfg, opts));
    }

    veredicto(eslabones)
}

/// The default repository (the one of the release).
pub fn repo_por_defecto() -> String {
    crate::self_update::repo()
}

/// Step 0: directories (prefix and state, 0700).
fn paso_directorios(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let mut fallos: Vec<String> = Vec::new();
    for d in [&cfg.prefijo, &cfg.state_dir] {
        if let Err(e) = std::fs::create_dir_all(d) {
            fallos.push(format!("{d}: {e}"));
            continue;
        }
        crate::util_fs::set_mode(Path::new(d), 0o700);
    }
    if fallos.is_empty() {
        eslabon(
            "directorios",
            Estado::Reparado,
            &format!("{} y {}", cfg.prefijo, cfg.state_dir),
            "nada",
            false,
        )
    } else {
        eslabon(
            "directorios",
            Estado::Fallo,
            &fallos.join("; "),
            "hace falta root",
            true,
        )
    }
}

/// Step 2: binary (delegated to `self_update`).
fn paso_binario(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let bin = cfg.binario();
    // MEASURED (2026-11-23): shell delegated to `megadaemon-core update`
    // (which checks the sha256 of the manifest).  Here the motor is called
    // native engine directly: `self_update::aplicar` does exactly that (and
    // also runs `self-test` before installing).
    match crate::self_update::aplicar(&bin) {
        Ok(r) => {
            // Previous binary is saved to `.prev` for rollback (handled by
            // `self_update::aplicar`).
            eslabon(
                "binario",
                if r.instalado {
                    Estado::Reparado
                } else {
                    Estado::Ok
                },
                &r.detalle,
                "nada",
                false,
            )
        }
        Err(e) => eslabon(
            "binario",
            Estado::Fallo,
            &e,
            "no se instala nada sin verificar (el actual sigue intacto)",
            true,
        ),
    }
}

/// Step 3: the credential.  Without it the daemon starts "healthy" but EVERYTHING remains
/// at 403.
fn paso_credencial(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let key = cfg.ruta_api_key();
    if key.is_file() {
        let contenido = std::fs::read_to_string(&key).unwrap_or_default();
        if !contenido.trim().is_empty() {
            crate::util_fs::set_mode(&key, 0o600);
            return eslabon(
                "credencial",
                Estado::Ok,
                &format!("ya esta (sha16 {})", super::sha16(&contenido)),
                "nada",
                false,
            );
        }
    }
    // No key: mint one with the EXISTING engine (`api_key`), which writes
    // it to `<state_dir>/megadaemon_api.key` with mode 0600.
    match crate::api_key::ApiKeyConfig::generate_and_store(&cfg.state_dir) {
        Ok(k) => eslabon(
            "credencial",
            Estado::Reparado,
            &format!("API key generada (sha16 {})", super::sha16(&k)),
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
    }
}

/// Step 4: environment (`.env`).
///
/// IDEMPOTENT: each key is written **once** and the file is not touched if
/// that's fine (not even the mtime).
fn paso_entorno(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let ruta = cfg.ruta_env();
    let claves: Vec<(String, String)> = vec![
        ("MEGADAEMON_STATE_DIR".to_string(), cfg.state_dir.clone()),
        (
            "MEGADAEMON_LISTEN".to_string(),
            format!("127.0.0.1:{}", cfg.puerto),
        ),
        (
            "MD_AUTO_UPDATE_INTERVAL_MIN".to_string(),
            auto_update_intervalo_min(),
        ),
        (
            "MEGADAEMON_ALLOW_CANONICAL_DNS".to_string(),
            "1".to_string(),
        ),
        ("MEGADAEMON_DUCKDNS_DOMAIN".to_string(), dominio_canonico()),
        (
            "MEGADAEMON_GDRIVE_CREDENTIALS".to_string(),
            format!("{}/gdrive_credentials.json", cfg.state_dir),
        ),
    ];
    let mut cambios: Vec<String> = Vec::new();
    let mut errores: Vec<String> = Vec::new();
    for (k, v) in claves {
        match super::escribir_env(&ruta, &k, &v) {
            Ok(true) => cambios.push(k),
            Ok(false) => {}
            Err(e) => errores.push(format!("{k}: {e}")),
        }
    }
    if !errores.is_empty() {
        return eslabon(
            "entorno",
            Estado::Fallo,
            &errores.join("; "),
            "revisar permisos del prefijo",
            true,
        );
    }
    eslabon(
        "entorno",
        if cambios.is_empty() {
            Estado::Ok
        } else {
            Estado::Reparado
        },
        &format!(
            "{} (cambios: {})",
            ruta.display(),
            if cambios.is_empty() {
                "ninguno".to_string()
            } else {
                cambios.join(", ")
            }
        ),
        "nada",
        false,
    )
}

/// Step 5: the stack (supervisor + keeper, from STACK).
fn paso_stack(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let inf = super::instalar::instalar_stack(cfg);
    if !inf.ok() {
        return eslabon(
            "stack",
            Estado::Fallo,
            &format!("{} escritura(s) fallida(s)", inf.fallidos.len()),
            "revisar permisos (hace falta root)",
            true,
        );
    }
    // On a real phone, keeper is STARTED (Magisk `service.d` only
    // lanza al boot).
    if cfg.android {
        let _ = crate::supervisor::instalar_keeper();
    }
    eslabon(
        "stack",
        if inf.escritos.is_empty() {
            Estado::Ok
        } else {
            Estado::Reparado
        },
        &format!(
            "{} escrito(s), {} ya ok",
            inf.escritos.len(),
            inf.correctos.len()
        ),
        "nada",
        false,
    )
}

/// Step 6: Sticky URL and channel post.
fn paso_url_fija(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let canonica = url_canonica();
    let destino = Path::new(&cfg.state_dir).join(crate::channel::CHANNEL_URL);
    if let Err(e) = super::escribir_url(&destino, &canonica) {
        return eslabon(
            "url_fija",
            Estado::Aviso,
            &format!("no se pudo escribir {}: {e}", destino.display()),
            "nada",
            false,
        );
    }
    eslabon("url_fija", Estado::Reparado, &canonica, "nada", false)
}

/// Step 7: the probe with backoff and the rollback.
fn paso_sonda(cfg: &super::Config, opts: &Opciones) -> crate::repair_environment::Eslabon {
    // Restart: supervisor is relaunched (it relaunches the daemon).
    crate::stack::reiniciar_supervisor();

    let mut fallos = 0u32;
    let mut viva = false;
    for _ in 0..opts.esperas.max(1) {
        if super::puerto_escuchando(cfg.puerto) {
            viva = true;
            break;
        }
        fallos += 1;
        if fallos >= opts.fallos_seguidos.max(1) {
            break;
        }
        if !opts.intervalo_sonda.is_zero() {
            std::thread::sleep(opts.intervalo_sonda);
        }
    }

    if viva {
        return eslabon(
            "vivo",
            Estado::Ok,
            &format!("el daemon responde en 127.0.0.1:{}", cfg.puerto),
            "nada",
            false,
        );
    }

    // Not responding: ROLLBACK (if previous build exists).
    let prev = cfg.binario_prev();
    if prev.is_file() {
        let bin = cfg.binario();
        if std::fs::copy(&prev, &bin).is_ok() {
            crate::util_fs::set_mode(&bin, 0o755);
            crate::stack::reiniciar_supervisor();
            return eslabon(
                "vivo",
                Estado::Reparado,
                &format!(
                    "el daemon NO responde: restaurada la build anterior ({})",
                    prev.display()
                ),
                "nada",
                false,
            );
        }
    }
    eslabon(
        "vivo",
        Estado::Fallo,
        &format!("el daemon NO responde en 127.0.0.1:{}", cfg.puerto),
        "mirar el log del daemon",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // `pruebas` hangs off the parent (`instalador`), not `movil`.
    use super::super::pruebas::{foto, nombres, temporal};

    fn movil_falso(nombre: &str) -> (std::path::PathBuf, super::super::Config) {
        let raiz = temporal(nombre);
        let cfg = super::super::Config::de_prueba(&raiz);
        (raiz, cfg)
    }

    fn opciones_de_prueba() -> Opciones {
        Opciones {
            // `--force`: CI is not queried (and there is no network in tests).
            force: true,
            // The binary is not touched (network is required).
            actualizar_binario: false,
            // Probe does not wait.
            intervalo_sonda: Duration::from_millis(0),
            esperas: 1,
            fallos_seguidos: 1,
            ..Opciones::default()
        }
    }

    // ------------------------------------------------------------------
    // IDEMPOTENCY
    // ------------------------------------------------------------------

    /// The bootstrap has to be **idempotent**: two passes leave the
    /// same state. With shell, `.env` grew (each key was checked with
    /// `grep -q` but the file was rewritten in full) and
    /// `state/channel.json` was duplicated.
    #[test]
    fn el_bootstrap_dos_veces_no_cambia_nada() {
        let (raiz, cfg) = movil_falso("bootstrap-idem");
        let opts = opciones_de_prueba();

        bootstrap(&cfg, &opts);
        let foto1 = foto(&raiz);
        assert!(!foto1.is_empty(), "el bootstrap tiene que instalar algo");

        bootstrap(&cfg, &opts);
        let foto2 = foto(&raiz);
        assert_eq!(foto1, foto2, "el bootstrap tiene que ser idempotente");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// The environment key is **not duplicated** (the `grep -q … || echo … >>`
    /// of the shell was correct, but the rest of the bootstrap was not).
    #[test]
    fn el_entorno_no_duplica_las_claves() {
        let (raiz, cfg) = movil_falso("bootstrap-env");
        let opts = opciones_de_prueba();

        bootstrap(&cfg, &opts);
        bootstrap(&cfg, &opts);

        let env = cfg.ruta_env();
        let texto = std::fs::read_to_string(&env).unwrap();
        for clave in [
            "MEGADAEMON_STATE_DIR",
            "MEGADAEMON_LISTEN",
            "MD_AUTO_UPDATE_INTERVAL_MIN",
            "MEGADAEMON_ALLOW_CANONICAL_DNS",
            "MEGADAEMON_DUCKDNS_DOMAIN",
            "MEGADAEMON_GDRIVE_CREDENTIALS",
        ] {
            let n = texto
                .lines()
                .filter(|l| l.starts_with(&format!("{clave}=")))
                .count();
            assert_eq!(n, 1, "la clave {clave} aparece {n} veces: {texto}");
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // `--check` TOUCHES NOTHING
    // ------------------------------------------------------------------

    /// Shell created directories BEFORE checking `--check` => its
    /// "diagnosis" he wrote on his cell phone.  The native **does not touch anything**.
    #[test]
    fn el_check_no_toca_nada() {
        let (raiz, cfg) = movil_falso("bootstrap-check");
        let antes = foto(&raiz);

        let opts = Opciones {
            check_only: true,
            force: true,
            ..opciones_de_prueba()
        };
        bootstrap(&cfg, &opts);

        let despues = foto(&raiz);
        assert_eq!(antes, despues, "el modo --check no puede escribir nada");
        assert!(!Path::new(&cfg.prefijo).exists(), "no se crea el prefijo");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // Fixed URL
    // ------------------------------------------------------------------

    /// The canonical URL **does not expire** (unlike the quick tunnel, which
    /// changes on every restart).
    #[test]
    fn la_url_fija_es_la_canonica() {
        let u = url_canonica();
        assert!(u.starts_with("https://"), "{u}");
        assert!(u.contains(DOMINIO_POR_DEFECTO), "{u}");
        assert!(
            !u.contains("trycloudflare"),
            "la URL fija no puede ser un quick tunnel: {u}"
        );
    }

    /// `.env` and `channel.url` are placed correctly with proper mode.
    #[test]
    fn el_entorno_y_el_canal_quedan_con_el_modo_bueno() {
        let (raiz, cfg) = movil_falso("bootstrap-modos");
        bootstrap(&cfg, &opciones_de_prueba());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(cfg.ruta_env())
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(modo, 0o600, "el .env tiene que ser 0600 (modo {modo:o})");
        }
        let channel = Path::new(&cfg.state_dir).join(crate::channel::CHANNEL_URL);
        assert!(channel.is_file(), "tiene que estar el channel.url");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// The API key is minted with the engine that already exists (0600) and **not** with
    /// shell `head -c 32 /dev/urandom`.
    #[test]
    fn la_credencial_se_acuna_con_el_motor_existente() {
        let (raiz, cfg) = movil_falso("bootstrap-key");
        bootstrap(&cfg, &opciones_de_prueba());

        let key = cfg.ruta_api_key();
        assert!(key.is_file(), "tiene que haber key");
        let contenido = std::fs::read_to_string(&key).unwrap();
        assert!(
            contenido.trim().len() >= 16,
            "la key es corta: {contenido:?}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(&key).unwrap().permissions().mode() & 0o7777;
            assert_eq!(modo, 0o600, "la key tiene que ser 0600 (modo {modo:o})");
        }
        // And the key is NOT duplicated anywhere else in the state_dir.
        let claves: Vec<String> = nombres(&Path::new(&cfg.state_dir))
            .into_iter()
            .filter(|n| n.starts_with("megadaemon_api.key"))
            .collect();
        assert_eq!(claves.len(), 1, "la key no se puede duplicar: {claves:?}");
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
