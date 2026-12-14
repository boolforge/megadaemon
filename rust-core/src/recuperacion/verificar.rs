//! `verificar` — the **battery of checks** of the mobile, with a verdict.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! The checklist of the mobile was spread over four places (the seven checks of
//! the installer, the five of the manual, the five of Antigravity and the three
//! of the sessions) and the boss had to run them one by one in the Android shell,
//! where there is no `curl`, no `wget`, no `pgrep` and no
//! `sqlite3`.  Here it is **one command** and a verdict with counters.
//!
//! THE TWO VERIFICATIONS (they are not the same)
//! ---------------------------------------------
//! * `tools/verificar-movil.sh` -> run from the **PC**, against the tunnel URL.
//! * `tools/verificar-movil-dentro.sh` -> run **inside** the mobile, as root.
//!
//! This module is the second one (the inside one); the PC one is the same
//! battery pointed at the tunnel.
//!
//! READ ONLY
//! ---------
//! It does not kill anything, does not restart anything, does not download
//! anything and does not write anything.
//!
//! THE VERDICT
//! ----------
//! Three states, exactly like the shell: `PASA`, `FALLA` and `SIN DATOS`.
//! **A failure is never 0**: the exit code of the process comes from
//! `Informe::exit_code`.

use std::path::Path;

use crate::mobile::roles::RolMovil;

use super::estado::Instantanea;
use super::Informe;

/// The tables of the board that the mobile has to have (MEASURED: 10).
pub const TABLAS_TABLERO: &[&str] = &[
    "sessions",
    "messages",
    "message_nodes",
    "subagent_heads",
    "tool_call_state",
    "prompt_history",
    "rendered_commits",
    "live_row_times",
    "session_window_tools",
    "app_state",
];

/// The size (in bytes) below which the binary in service is considered OLD.
///
/// MEASURED (2026-11-28): the binary of the release is 13 MB; a file of a
/// couple of hundred KB is a stale build (or a truncated download).
pub const BYTES_MINIMOS_BINARIO: u64 = 1_000_000;

/// The free space (in MB) below which the bundle does not fit.
pub const MB_MINIMOS_LIBRES: u64 = 50;

/// The names that `service.d` may hold (Magisk runs everything executable
/// that it finds there).
pub const SERVICE_D_CANONICOS: &[&str] = &[
    "99-megadaemon.sh",
    "97-megadaemon-keeper.sh",
    "98-cloudflared.sh",
    "91-adb-tcp.sh",
];

/// The facts that are **not** in the snapshot (they need a read or a probe).
#[derive(Debug, Clone, Default)]
pub struct Hechos {
    /// The names of the files of `service.d`.
    pub nombres_service_d: Vec<String>,
    /// The HTTP code of `/health` (0 when there was no answer).
    pub codigo_salud: Option<u16>,
    /// The HTTP code of `/api/health`.
    pub codigo_api_salud: Option<u16>,
    /// The last lines of the log (the ones that matter: the last 200).
    pub lineas_log: Vec<String>,
    /// The tables of the board that were found.
    pub tablas_tablero: Vec<String>,
    /// Does the board exist?
    pub tablero_existe: bool,
    /// Optional pre-evaluated check for whether the live supervisor is canonical.
    /// When `None`, [`juzgar`] inspects `/proc/<pid>/cmdline` and reports `SIN DATOS` if unreadable.
    pub supervisor_canonico: Option<bool>,
}

/// Reads the facts that the snapshot does not carry.
pub fn juntar(cfg: &crate::mobile::instalador::Config) -> Hechos {
    let mut h = Hechos::default();

    // --- the names of service.d -------------------------------------------
    if let Ok(entradas) = std::fs::read_dir(&cfg.service_d) {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if !nombre.contains("megadaemon") && !nombre.contains("cloudflared") {
                continue;
            }
            h.nombres_service_d.push(nombre);
        }
    }
    h.nombres_service_d.sort();

    // --- the health of the daemon (a socket, zero forks) -------------------
    let base = format!("http://127.0.0.1:{}", cfg.puerto);
    h.codigo_salud =
        crate::mobile::http_get(&format!("{base}/health"), 4096).map(|(codigo, _)| codigo);
    h.codigo_api_salud =
        crate::mobile::http_get(&format!("{base}/api/health"), 4096).map(|(codigo, _)| codigo);

    // --- the tail of the log ----------------------------------------------
    h.lineas_log = ultimas_lineas(&ruta_log(cfg), 200);

    // --- the board ---------------------------------------------------------
    let tablero = super::estado::ruta_tablero(cfg);
    h.tablero_existe = tablero.is_file();
    if h.tablero_existe {
        if let Ok(bytes) = std::fs::read(&tablero) {
            let texto = String::from_utf8_lossy(&bytes);
            for t in TABLAS_TABLERO {
                if texto.contains(t) {
                    h.tablas_tablero.push((*t).to_string());
                }
            }
        }
    }

    h
}

/// The last lines of a file (the ones that matter, not the whole history).
///
/// MEASURED (2026-11-28, mobile): the log **accumulates** (1,325 old notices)
/// => counting the whole file says nothing about NOW.
pub fn ultimas_lineas(ruta: &Path, cuantas: usize) -> Vec<String> {
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return Vec::new();
    };
    let lineas: Vec<&str> = texto.lines().collect();
    let inicio = lineas.len().saturating_sub(cuantas);
    lineas[inicio..].iter().map(|l| l.to_string()).collect()
}

/// The route of the log of the stack.
pub fn ruta_log(cfg: &crate::mobile::instalador::Config) -> std::path::PathBuf {
    if let Ok(v) = std::env::var("MEGADAEMON_LOG") {
        if !v.trim().is_empty() {
            return std::path::PathBuf::from(v);
        }
    }
    // The log inside the prefix wins over the one of the sdcard (the prefix is
    // the persistent place and the sdcard can be unmounted).
    let en_el_prefijo = std::path::Path::new(&cfg.prefijo).join("megadaemon.log");
    if en_el_prefijo.is_file() {
        return en_el_prefijo;
    }
    std::path::PathBuf::from("/sdcard/megadaemon.log")
}

/// Judges the snapshot: the whole battery, with its verdict.
///
/// This is the **pure** part: it only looks at what it is given, so a bank can
/// feed it a synthetic snapshot and check every branch.
pub fn juzgar(snap: &Instantanea, hechos: &Hechos) -> Informe {
    let mut i = Informe::nuevo();

    // --- 1) service.d: only the canonical ones ----------------------------
    let sobran: Vec<String> = hechos
        .nombres_service_d
        .iter()
        .filter(|n| !SERVICE_D_CANONICOS.contains(&n.as_str()))
        .cloned()
        .collect();
    if sobran.is_empty() {
        if hechos.nombres_service_d.is_empty() {
            i.sin_datos(
                "service.d",
                format!("no existe {}: no se puede mirar service.d", "service.d"),
            );
        } else {
            i.pasa("service.d", "solo los canonicos");
        }
    } else {
        i.falla(
            "service.d",
            format!("sobran ficheros: {}", sobran.join(" ")),
        );
    }

    // --- 2..6) one process per role ----------------------------------------
    for rol in [
        RolMovil::Supervisor,
        RolMovil::Keeper,
        RolMovil::Watchdog,
        RolMovil::Cloudflared,
        RolMovil::Daemon,
    ] {
        let estado = snap.roles.iter().find(|r| r.rol == rol).cloned();
        let etiqueta = format!("{}: proceso", rol.nombre());
        match estado {
            None => i.sin_datos(etiqueta, "el rol no se pudo clasificar"),
            Some(r) => match r.pids.len() {
                1 => i.pasa(etiqueta, format!("1 proceso (pid {})", r.pids[0])),
                0 => {
                    if r.lectura_concluyente {
                        i.falla(etiqueta, "NINGUN proceso");
                    } else {
                        i.sin_datos(
                            etiqueta,
                            "no se puede leer algun cmdline (SELinux): no se puede probar",
                        );
                    }
                }
                n => i.falla(etiqueta, format!("{} procesos (duplicados)", n)),
            },
        }
    }

    // --- 7) the PID files agree with the reality --------------------------
    for f in &snap.pids {
        let etiqueta = format!("pid {}: ", f.nombre);
        match f.estado {
            crate::procs::EstadoPid::Vivo => {
                i.pasa(etiqueta, format!("vive ({})", f.ruta.display()))
            }
            crate::procs::EstadoPid::Muerto => i.falla(
                etiqueta,
                format!("MUERTO ({}): el guardian va a relanzar", f.ruta.display()),
            ),
            crate::procs::EstadoPid::Inconcluyente => {
                i.sin_datos(etiqueta, format!("fichero ilegible ({})", f.ruta.display()))
            }
            crate::procs::EstadoPid::SinRegistro => i.sin_datos(
                etiqueta,
                format!("sin fichero de PID ({})", f.ruta.display()),
            ),
        }
    }

    // --- 8) the live supervisor is the canonical one ------------------------
    let sup = snap.pids_de(RolMovil::Supervisor);
    let canonico = super::estado::ruta_supervisor_canonico(&cfg_para(&snap));
    if sup.is_empty() {
        i.sin_datos(
            "supervisor canonico",
            "no hay supervisor vivo: no se puede decir cual es el canonico",
        );
    } else if let Some(es_canonico) = hechos.supervisor_canonico {
        if es_canonico {
            i.pasa(
                "supervisor canonico",
                format!("vive el canonico (pid {})", sup[0]),
            );
        } else {
            i.falla(
                "supervisor canonico",
                format!("el supervisor vivo NO es el canonico (pid {})", sup[0]),
            );
        }
    } else {
        let canonico_str = canonico.to_string_lossy().to_string();
        let mut leidos = 0usize;
        let mut es_canonico = false;
        for pid in &sup {
            if let Some(argv) = crate::procs::cmdline(*pid) {
                leidos += 1;
                if argv.iter().any(|a| a == &canonico_str) {
                    es_canonico = true;
                    break;
                }
            }
        }
        if es_canonico {
            i.pasa(
                "supervisor canonico",
                format!("vive el canonico (pid {})", sup[0]),
            );
        } else if leidos == 0 {
            i.sin_datos(
                "supervisor canonico",
                format!("cmdline del supervisor ilegible (pid {})", sup[0]),
            );
        } else {
            i.falla(
                "supervisor canonico",
                format!("el supervisor vivo NO es el canonico (pid {})", sup[0]),
            );
        }
    }

    // --- 9..11) the ports --------------------------------------------------
    for p in &snap.puertos {
        let etiqueta = format!("puerto {}: ", p.puerto);
        if p.debe_escuchar {
            if p.escuchando {
                i.pasa(etiqueta, "con listener");
            } else {
                i.falla(etiqueta, "SIN listener");
            }
        } else if p.escuchando {
            i.falla(etiqueta, "tiene listener: sobra");
        } else {
            i.pasa(etiqueta, "sin listener");
        }
    }

    // --- 12) the tunnel URL ------------------------------------------------
    match &snap.tunel {
        None => i.falla(
            "tunnel.url",
            "no hay tunnel.url: el tunel no esta publicado",
        ),
        Some(u) if !snap.tunel_valido => i.falla("tunnel.url", format!("tunnel.url INVALIDA: {u}")),
        Some(u) => i.pasa("tunnel.url", format!("valida: {u}")),
    }

    // --- 13) the log does not announce the legacy tunnel --------------------
    let legacy = hechos
        .lineas_log
        .iter()
        .filter(|l| l.contains("mcp-legacy caido"))
        .count();
    if hechos.lineas_log.is_empty() {
        i.sin_datos("log", "no se puede leer el log");
    } else if legacy == 0 {
        i.pasa(
            "log",
            "el log no anuncia el tunel legacy en las ultimas lineas",
        );
    } else {
        i.falla(
            "log",
            format!("el tunel legacy sigue cayendo: {legacy} vez/veces"),
        );
    }

    // --- 14) the board ------------------------------------------------------
    if !hechos.tablero_existe {
        i.falla(
            "board.sqlite",
            "no existe (o esta vacio): el binario es viejo",
        );
    } else if hechos.tablas_tablero.is_empty() {
        i.sin_datos(
            "board.sqlite",
            "sin tablas todavia: es que no se ha creado ninguna sesion ACP",
        );
    } else if hechos.tablas_tablero.len() == TABLAS_TABLERO.len() {
        i.pasa(
            "board.sqlite",
            format!("tiene las {} tablas medidas", TABLAS_TABLERO.len()),
        );
    } else {
        i.falla(
            "board.sqlite",
            format!(
                "con el esquema A MEDIAS: {}/{} tablas",
                hechos.tablas_tablero.len(),
                TABLAS_TABLERO.len()
            ),
        );
    }

    // --- 15) the binary in service ------------------------------------------
    match &snap.binario {
        Some(f) if f.bytes > BYTES_MINIMOS_BINARIO => i.pasa(
            "binario en servicio",
            format!("{} B (sha16 {})", f.bytes, f.sha16),
        ),
        Some(f) => i.falla(
            "binario en servicio",
            format!("son solo {} B: parece viejo", f.bytes),
        ),
        None => i.falla("binario en servicio", "no hay binario en servicio"),
    }

    // --- 16) the daemon answers --------------------------------------------
    match hechos.codigo_salud {
        Some(c) if (200..500).contains(&c) => i.pasa("daemon", format!("responde /health con {c}")),
        Some(c) => i.falla("daemon", format!("/health respondio {c}")),
        None => i.falla(
            "daemon",
            "el daemon NO responde a /health (¿binario viejo?)",
        ),
    }

    // --- 17) the API health --------------------------------------------------
    match hechos.codigo_api_salud {
        Some(200) => i.pasa("api/health", "responde 200"),
        Some(c) => i.falla("api/health", format!("respondio {c}")),
        None => i.sin_datos("api/health", "sin respuesta"),
    }

    // --- 18) the daemon runs the binary that is on disk ----------------------
    match snap.daemon_con_binario_actual {
        Some(true) => i.pasa("binario en servicio", "el daemon corre el binario actual"),
        Some(false) => i.falla(
            "binario en servicio",
            "el daemon corre el binario VIEJO: hay que reiniciarlo",
        ),
        None => i.sin_datos("binario en servicio", "no hay daemon con el que comparar"),
    }

    // --- 19) the load, attributed --------------------------------------------
    match snap.carga {
        Some(carga) => {
            let cpu = snap.cpu_stack.unwrap_or(0.0);
            if carga < 5.0 {
                i.pasa("carga", format!("load1 = {carga:.2}"));
            } else if cpu < 50.0 {
                i.pasa(
                    "carga",
                    format!(
                        "load1 = {carga:.2}: alta, pero NO es de nuestro stack (el stack usa {cpu:.1}% de CPU)"
                    ),
                );
            } else {
                i.falla(
                    "carga",
                    format!("load1 = {carga:.2} Y nuestro stack usa {cpu:.1}% de CPU: el stack se multiplica"),
                );
            }
        }
        None => i.sin_datos("carga", "no se puede leer la carga"),
    }

    // --- 20) the memory ------------------------------------------------------
    match snap.memoria_libre {
        Some(b) => {
            let mb = b / (1024 * 1024);
            if mb > 100 {
                i.pasa("memoria", format!("disponible: {mb} MB"));
            } else {
                i.falla("memoria", format!("disponible: solo {mb} MB"));
            }
        }
        None => i.sin_datos("memoria", "no se puede leer la memoria"),
    }

    // --- 21) the disk ----------------------------------------------------------
    match snap.disco_libre {
        Some(b) => {
            let mb = b / (1024 * 1024);
            if mb < MB_MINIMOS_LIBRES {
                i.falla(
                    "espacio",
                    format!("solo {mb} MB libres: el bundle son 13 MB, no se instala"),
                );
            } else {
                i.pasa("espacio", format!("{mb} MB libres"));
            }
        }
        None => i.sin_datos("espacio", "no se puede leer el espacio"),
    }

    i
}

/// A configuration rebuilt from the snapshot (only the service.d is needed).
fn cfg_para(snap: &Instantanea) -> crate::mobile::instalador::Config {
    crate::mobile::instalador::Config {
        prefijo: snap.prefijo.to_string_lossy().to_string(),
        state_dir: snap.state_dir.to_string_lossy().to_string(),
        service_d: snap
            .prefijo
            .parent()
            .map(|p| p.join("service.d").to_string_lossy().to_string())
            .unwrap_or_default(),
        android: true,
        puerto: snap.puerto,
    }
}

/// The whole battery: reads the facts, takes the snapshot and judges it.
pub fn correr(cfg: &crate::mobile::instalador::Config) -> Informe {
    let snap = super::estado::recoger(cfg);
    let hechos = juntar(cfg);
    juzgar(&snap, &hechos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobile::roles::RolMovil;

    fn instantanea_de_prueba() -> Instantanea {
        let mut s = Instantanea {
            prefijo: std::path::PathBuf::from("/data/adb/megadaemon"),
            state_dir: std::path::PathBuf::from("/data/adb/megadaemon/state"),
            puerto: 9090,
            ..Instantanea::default()
        };
        for rol in [
            RolMovil::Supervisor,
            RolMovil::Keeper,
            RolMovil::Watchdog,
            RolMovil::Cloudflared,
            RolMovil::Daemon,
        ] {
            s.roles.push(super::super::estado::EstadoRol {
                rol,
                pids: vec![1234],
                lectura_concluyente: true,
            });
        }
        s.binario = Some(super::super::estado::Fichero {
            ruta: std::path::PathBuf::from("/data/adb/megadaemon/megadaemon-core"),
            bytes: 13_000_000,
            sha16: "0123456789abcdef".to_string(),
        });
        s.tunel = Some("https://graphical-subscriber-sys-oil.trycloudflare.com".to_string());
        s.tunel_valido = true;
        s.daemon_con_binario_actual = Some(true);
        s.carga = Some(1.0);
        s.memoria_libre = Some(2 * 1024 * 1024 * 1024);
        s.disco_libre = Some(1024 * 1024 * 1024);
        s.puertos = vec![
            super::super::estado::Puerto {
                puerto: 9090,
                escuchando: true,
                debe_escuchar: true,
            },
            super::super::estado::Puerto {
                puerto: 8080,
                escuchando: true,
                debe_escuchar: true,
            },
            super::super::estado::Puerto {
                puerto: 8765,
                escuchando: false,
                debe_escuchar: false,
            },
        ];
        s
    }

    fn hechos_de_prueba() -> Hechos {
        Hechos {
            nombres_service_d: vec!["99-megadaemon.sh".to_string()],
            codigo_salud: Some(200),
            codigo_api_salud: Some(200),
            lineas_log: vec!["nada raro".to_string()],
            tablas_tablero: TABLAS_TABLERO.iter().map(|t| t.to_string()).collect(),
            tablero_existe: true,
            supervisor_canonico: Some(true),
        }
    }

    #[test]
    fn un_movil_sano_no_falla() {
        let i = juzgar(&instantanea_de_prueba(), &hechos_de_prueba());
        let (pasa, falla, _) = i.cuenta();
        assert_eq!(
            falla,
            0,
            "there must be no failures: {}",
            i.lineas().join(" | ")
        );
        assert!(pasa > 10);
        assert_eq!(i.exit_code(), 0);
    }

    #[test]
    fn un_daemon_muerto_es_un_fallo_y_no_un_cero() {
        let mut s = instantanea_de_prueba();
        s.roles
            .iter_mut()
            .find(|r| r.rol == RolMovil::Daemon)
            .unwrap()
            .pids
            .clear();
        let i = juzgar(&s, &hechos_de_prueba());
        assert!(!i.ok());
        assert_eq!(i.exit_code(), 1);
    }

    #[test]
    fn un_fichero_sobrante_en_service_d_es_un_fallo() {
        let mut h = hechos_de_prueba();
        h.nombres_service_d
            .push("99-megadaemon.sh.bak-50k".to_string());
        let i = juzgar(&instantanea_de_prueba(), &h);
        assert!(!i.ok());
        assert!(i.lineas().iter().any(|l| l.contains("service.d")),);
    }

    #[test]
    fn una_lectura_no_concluyente_da_sin_datos_y_no_falla() {
        let mut s = instantanea_de_prueba();
        s.roles
            .iter_mut()
            .find(|r| r.rol == RolMovil::Keeper)
            .unwrap()
            .pids
            .clear();
        s.roles
            .iter_mut()
            .find(|r| r.rol == RolMovil::Keeper)
            .unwrap()
            .lectura_concluyente = false;
        let i = juzgar(&s, &hechos_de_prueba());
        let (_, falla, sin_datos) = i.cuenta();
        assert_eq!(falla, 0, "an unreadable cmdline is NOT a proof of death");
        assert!(sin_datos > 0);
    }

    #[test]
    fn un_binario_viejo_es_un_fallo() {
        let mut s = instantanea_de_prueba();
        s.binario = Some(super::super::estado::Fichero {
            ruta: std::path::PathBuf::from("/x"),
            bytes: 12_345,
            sha16: String::new(),
        });
        let i = juzgar(&s, &hechos_de_prueba());
        assert!(!i.ok());
    }

    #[test]
    fn una_url_de_la_api_no_pasa_la_comprobacion_del_tunel() {
        let mut s = instantanea_de_prueba();
        s.tunel = Some("https://api.trycloudflare.com".to_string());
        s.tunel_valido = false;
        let i = juzgar(&s, &hechos_de_prueba());
        assert!(!i.ok());
    }

    #[test]
    fn el_log_que_anuncia_el_tunel_legacy_es_un_fallo() {
        let mut h = hechos_de_prueba();
        h.lineas_log.push("mcp-legacy caido de nuevo".to_string());
        let i = juzgar(&instantanea_de_prueba(), &h);
        assert!(!i.ok());
    }

    #[test]
    fn las_ultimas_lineas_solo_dan_el_final() {
        let d = std::env::temp_dir().join(format!("md-log-{}", std::process::id()));
        let mut texto = String::new();
        for i in 0..500 {
            texto.push_str(&format!("linea {i}\n"));
        }
        std::fs::write(&d, texto).expect("write");
        let l = ultimas_lineas(&d, 200);
        let _ = std::fs::remove_file(&d);
        assert_eq!(l.len(), 200);
        assert_eq!(l[0], "linea 300");
        assert_eq!(l[199], "linea 499");
    }
}
