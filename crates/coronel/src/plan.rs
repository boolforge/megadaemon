//! El PLAN de la restauracion: las fases, en el orden que el movil
//! necesita, y el porque de cada una.
//!
//! EL ORDEN NO ES UN CAPRICHO
//! --------------------------
//!
//! MEASURED (2026-11-28, movil Samsung + Magisk): el "pastel" de procesos
//! (4 supervisores, 4 watchdogs, 5 cloudflared, 6 daemons, `load1=58`) NO
//! es un residuo: se RELANZA.  La causa esta en `97-megadaemon-keeper.sh`:
//! `[ -r "$_pp/cmdline" ] || continue` ⇒ si el cmdline no es legible, el
//! proceso se cuenta como MUERTO ⇒ el keeper relanza al supervisor detras
//! del que ya esta vivo.
//!
//! De ahi las TRES reglas del plan:
//!
//!   1. se para PRIMERO el KEEPER (es el que relanza): si se para al
//!      final, el stack vuelve solo mientras se limpia;
//!   2. se mira el ARGV COMPLETO, no el `argv[0]`: un script arrancado con
//!      `sh /data/adb/service.d/97-megadaemon-keeper.sh` tiene `argv[0]`
//!      = `sh`, y el que cuenta mal es el que mira solo el primero;
//!   3. se arranca UNO de cada rol y se VERIFICA que hay exactamente uno:
//!      el numero de vivos es el veredicto.

use mddoctor_forense::config::Config;
use mddoctor_forense::hallazgo::{Informe, Veredicto};
use mddoctor_forense::reparacion;
use mddoctor_forense::salud;
use mddoctor_forense::sistema;
use std::path::PathBuf;

/// Los roles del stack y el patron que los reconoce en el ARGV COMPLETO.
///
/// El orden es el INVERSO al de arranque: se para primero el que relanza.
pub const ROLES: [(&str, &str); 5] = [
    ("keeper", "97-megadaemon-keeper"),
    ("watchdog", "tunnel-watchdog"),
    ("supervisor", "99-megadaemon"),
    ("cloudflared", "cloudflared"),
    ("daemon", "megadaemon-core"),
];

/// How the colonel was asked to work.
#[derive(Clone, Debug)]
pub struct Opciones {
    /// Apply the repairs (without this it only says what it WOULD do).
    pub aplicar: bool,
    /// The milliseconds it waits between the SIGTERM and the SIGKILL.
    pub espera_ms: i32,
    /// The directory where the report is written.
    pub salida: Option<PathBuf>,
    /// Whether the report carries the complete log.
    pub con_contenido: bool,
    /// The cap of the content of ONE file in the report.
    pub max_bytes: u64,
}

impl Default for Opciones {
    fn default() -> Opciones {
        Opciones {
            aplicar: false,
            espera_ms: 1500,
            salida: None,
            con_contenido: true,
            max_bytes: megadaemon_herramientas::para::MAX_POR_DEFECTO,
        }
    }
}

/// One phase of the plan.
pub struct Fase {
    /// The name of the phase.
    pub nombre: &'static str,
    /// What it did (or what it would do).
    pub detalle: String,
    /// The code of the phase (0 = it went well).
    pub rc: i32,
}

/// The result of the whole plan.
pub struct Resultado {
    /// The phases, in order.
    pub fases: Vec<Fase>,
    /// The findings of the diagnosis.
    pub informe: Informe,
    /// Whether every phase went well.
    pub ok: bool,
}

impl Resultado {
    /// The report of the plan, for the screen.
    pub fn informe_texto(&self) -> String {
        let mut s = String::new();
        for fase in &self.fases {
            s.push_str(&format!(
                "[{}] {} :: {}\n",
                if fase.rc == 0 { " OK " } else { "FALLA" },
                fase.nombre,
                fase.detalle.replace('\n', " · ")
            ));
        }
        s.push_str(&self.informe.tabla());
        s
    }
}

/// The census of the roles: how many processes of each role are alive.
///
/// The ARGV COMPLETE is what is looked at (see the header of this file).
pub fn censo(proc: &str) -> Vec<(&'static str, usize)> {
    let mut pids: Vec<i32> = Vec::new();
    if let Ok(lectura) = std::fs::read_dir(proc) {
        for e in lectura.flatten() {
            if let Ok(n) = e.file_name().to_string_lossy().parse::<i32>() {
                pids.push(n);
            }
        }
    }
    pids.sort();
    let mut salida: Vec<(&'static str, usize)> = Vec::new();
    for (rol, patron) in ROLES {
        let mut n = 0usize;
        for pid in &pids {
            if *pid == std::process::id() as i32 {
                continue;
            }
            let Ok(crudo) = std::fs::read(format!("{}/{}/cmdline", proc, pid)) else {
                continue;
            };
            let argv: Vec<String> = crudo
                .split(|b| *b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).to_string())
                .collect();
            if argv.is_empty() {
                continue;
            }
            // The WHOLE argv, joined: the pattern can be in ANY element (the
            // script is 'sh /data/adb/service.d/99-megadaemon.sh').
            let todo = argv.join(" ");
            if todo.contains(patron) {
                n += 1;
            }
        }
        salida.push((rol, n));
    }
    salida
}

/// The whole plan: the diagnosis, the stop, the clean, the start and the
/// verification.
pub fn restaurar(cfg: &Config, opciones: &Opciones) -> Resultado {
    let mut fases: Vec<Fase> = Vec::new();
    let mut informe = Informe::nuevo();

    // --- 1. the diagnosis ---------------------------------------------------
    salud::salud(cfg, &mut informe, opciones.espera_ms);
    sistema::hallazgos_sistema(&mut informe);
    sistema::hallazgos_estado(&mut informe, &cfg.state_dir);
    let (ok, avisos, criticos) = informe.recuento();
    fases.push(Fase {
        nombre: "1 diagnostico",
        detalle: format!("{} OK · {} AVISO · {} CRITICO", ok, avisos, criticos),
        rc: if criticos > 0 {
            2
        } else if avisos > 0 {
            1
        } else {
            0
        },
    });

    // --- 2. the stop --------------------------------------------------------
    let mut parados = Vec::new();
    for (rol, patron) in ROLES {
        let n = salud::matar(patron, opciones.espera_ms);
        if n > 0 {
            parados.push(format!("{}:{}", rol, n));
        }
    }
    fases.push(Fase {
        nombre: "2 parar (el keeper primero: es el que relanza)",
        detalle: if parados.is_empty() {
            "no habia nada vivo".to_string()
        } else {
            parados.join(" ")
        },
        rc: 0,
    });

    // --- 3. the clean -------------------------------------------------------
    let mut texto = String::new();
    let rc = reparacion::reparar(cfg, opciones.aplicar, &mut texto);
    fases.push(Fase {
        nombre: "3 limpiar (lo que se puede arreglar sin riesgo)",
        detalle: texto.replace('\n', " · "),
        rc,
    });

    // --- 4. the start -------------------------------------------------------
    let mut texto = String::new();
    let rc = reparacion::reconectar(cfg, opciones.aplicar, opciones.espera_ms, &mut texto);
    fases.push(Fase {
        nombre: "4 arrancar (uno de cada rol)",
        detalle: texto.replace('\n', " · "),
        rc,
    });

    // --- 5. the verification ------------------------------------------------
    let despues = censo("/proc");
    let mut texto = String::new();
    let mut rc = 0;
    for (rol, n) in &despues {
        texto.push_str(&format!("{}={} ", rol, n));
        if *n > 1 {
            rc = 2;
        }
    }
    let tunel = salud::leer_tunel(cfg);
    if !tunel.is_empty() && !tunel.contains("trycloudflare.com") {
        texto.push_str(&format!("tunel={}", tunel));
    }
    fases.push(Fase {
        nombre: "5 verificar (un vivo por rol y el tunel)",
        detalle: texto.trim().to_string(),
        rc,
    });

    let ok = fases.iter().all(|f| f.rc == 0);
    Resultado {
        fases,
        informe,
        ok,
    }
}

/// The diagnosis alone (no changes at all).
pub fn diagnosticar(cfg: &Config, espera_ms: i32) -> Informe {
    let mut informe = Informe::nuevo();
    salud::salud(cfg, &mut informe, espera_ms);
    sistema::hallazgos_sistema(&mut informe);
    sistema::hallazgos_estado(&mut informe, &cfg.state_dir);
    informe
}

/// The number of processes of each role (the text of the census).
pub fn texto_censo(proc: &str) -> String {
    let mut s = String::new();
    for (rol, n) in censo(proc) {
        s.push_str(&format!("{}={} ", rol, n));
    }
    if s.is_empty() {
        s.push_str("sin datos");
    }
    s.trim().to_string()
}

/// The worst verdict of the findings.
pub fn peor(informe: &Informe) -> Veredicto {
    let (_, avisos, criticos) = informe.recuento();
    if criticos > 0 {
        Veredicto::Critico
    } else if avisos > 0 {
        Veredicto::Aviso
    } else {
        Veredicto::Ok
    }
}
