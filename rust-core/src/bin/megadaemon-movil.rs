//! `megadaemon-movil` — el **runtime NATIVO** del móvil.
//!
//! POR QUÉ ESTE BINARIO EXISTE
//! ---------------------------
//! MEASURED (2026-11-30, Samsung SM-G998B): el stack del móvil era **shell**
//! y el shell **for-keaba un `tr` POR CADA PID** al recorrer `/proc`
//! (849 PIDs ⇒ ~850 forks por barrido, 4 scripts × cada 60 s) ⇒ la cola de
//! `tr` se acumuló (2 procesos con 3 h de CPU), el `load1` llegó a **26** y
//! el daemon **murió**.  Este binario es el sustituto: el barrido de
//! procesos es [`megadaemon_core::procs::procesos`] (una lectura de `/proc`,
//! **cero** procesos hijos).
//!
//! LA SUSTITUCIÓN
//! --------------
//! Decisión del jefe (2026-11-30): **sustitución directa**.  Cuando este
//! binario esté en el `service.d` y el CI esté verde, el shell **sale del
//! `service.d`** pero **queda en disco** (en `…/legacy/`) y el shim
//! `exec nativo || exec legacy` cae a él ⇒ robustez sin depender del móvil.
//!
//! USO
//! ---
//! ```text
//! megadaemon-movil supervise     # el supervisor (sustituye a 99-megadaemon.sh)
//! megadaemon-movil keeper        # el guardián  (sustituye a 97-megadaemon-keeper.sh)
//! megadaemon-movil tunnel        # el túnel    (sustituye a 98-cloudflared.sh)
//! megadaemon-movil adb           # el ADB TCP  (sustituye a 91-adb-tcp.sh)
//! megadaemon-movil antigravity   # Antigravity (sustituye a antigravity-task-runner.sh)
//! megadaemon-movil estado        # un JSON con el estado del daemon
//! megadaemon-movil mantenimiento <accion> [json]   # el plano de control
//! ```
//!
//! TODO lo que hace este binario es **nativo**: no hay ni un `sh -c` en los
//! bucles de sondeo.  Los secretos **no se imprimen**: sólo su `sha16`.

use serde_json::json;

/// Los subcomandos que este binario entiende.
const SUBCOMANDOS: &[&str] = &[
    "supervise",
    "keeper",
    "tunnel",
    "adb",
    "antigravity",
    "estado",
    "mantenimiento",
    "ayuda",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("ayuda");

    let cfg = megadaemon_core::mobile::Config::desde_entorno();

    // El pánico NO se traga: se deja rastro y se sale con el código 70
    // (EX_SOFTWARE), que es el que el instalador reconoce como "el runtime
    // se cayó".  Es idempotente.
    megadaemon_core::mobile::instalar_panic_handler(&cfg);

    match sub {
        "supervise" => megadaemon_core::mobile::supervisor::correr(&cfg),
        "keeper" => megadaemon_core::mobile::keeper::correr(&cfg),
        "tunnel" => megadaemon_core::mobile::supervisor::correr_tunel(&cfg),
        "adb" => {
            let acfg = megadaemon_core::mobile::adb::ConfigAdb::desde_entorno();
            megadaemon_core::mobile::adb::correr(&acfg)
        }
        "antigravity" => {
            // El `Config` de Antigravity es OTRO tipo que el `Config` del
            // móvil (éste es el de `prefix`/`port`): el suyo es el que lee
            // `AGY_ROOT` y `ANTIGRAVITY_*` del entorno, con los MISMOS
            // nombres y los MISMOS valores por defecto que el shell
            // (`deploy/antigravity-task-supervisor.sh`).  Antes se le pasaba
            // `&cfg` (el del móvil) y el crate ya no compilaba (E0308).
            let acfg = megadaemon_core::mobile::antigravity::Config::desde_entorno();
            megadaemon_core::mobile::antigravity::correr_supervisor(&acfg)
        }
        "estado" => {
            // `EstadoActor` es un enum plano (no `Serialize`), asi que se
            // imprime con su `Debug`: el JSON es para maquinas y para el
            // diagnostico, no para un humano.
            let v = megadaemon_core::mobile::supervisor::estado_daemon(&cfg);
            println!("{}", json!({ "estado": format!("{v:?}") }).to_string());
        }
        "mantenimiento" => {
            // El MISMO dispatcher que sirve el cockpit en `/api/mantenimiento`
            // ⇒ una sola implementación, dos puertas (web y CLI).
            let cuerpo: serde_json::Value = match args.get(3) {
                Some(texto) => serde_json::from_str(texto).unwrap_or_else(
                    |e| json!({ "accion": "estado", "error": format!("json inválido: {e}") }),
                ),
                None => json!({ "accion": args.get(2).map(|s| s.as_str()).unwrap_or("estado") }),
            };
            let v = megadaemon_core::maintenance::dispatch(&cuerpo);
            println!("{}", v.to_string());
            if v.get("ok").and_then(|o| o.as_bool()) == Some(false) {
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!(
                "megadaemon-movil: subcomando desconocido: {sub}\n\
                 disponibles: {}",
                SUBCOMANDOS.join(", ")
            );
            std::process::exit(2);
        }
    }
}
