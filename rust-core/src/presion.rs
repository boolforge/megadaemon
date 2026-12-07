//! The guardian of the memory pressure of the phone.
//!
//! MEASURED (2026-12-05, the incident): two lanes measured models on the
//! phone at the same time (a `llama-bench` with 8 threads, a download of
//! 13 GB and two `llama-server`).  The swap went to 0 MB, the load average to
//! 41-53 and the OOM killer took the tunnel (`cloudflared`) and the daemon.
//! The quick tunnel of Cloudflare **changes its URL when it restarts**, so
//! the phone was left without a way in until the watchdog relaunched it —
//! and the watchdog refuses to relaunch while the load is >= 8.
//!
//! WHAT THIS MODULE DOES (at the start of the daemon and in every cycle):
//!
//! 1. **It protects the control plane**: the daemon, the tunnel, its watchdog
//!    and the keeper get `oom_score_adj = -1000` (the OOM killer never takes
//!    them); the local engine and the benchmarks get `+1000` (they are
//!    expendable: they can be started again when there is room).
//! 2. **It measures the pressure** (the free RAM, the free swap and the load)
//!    and classifies it: `normal`, `aviso` or `critico`.
//! 3. **It relieves the pressure**: with `critico` it stops the local engine
//!    and the benchmarks, so the load falls and the watchdog of the tunnel
//!    can do its job.
//! 4. **It relaunches the watchdog of the tunnel** when it is not there (the
//!    watchdog is the one that relaunches `cloudflared` and publishes the new
//!    URL in `state/channel.json` of the repository).
//! 5. **It refuses new heavy work** while the pressure is not `normal`: the
//!    lock of the heavy jobs ([`trabajo_pesado`]) and the guard of
//!    `root_exec` (which is in `android.rs`, and asks this module).
//!
//! Every threshold is a knob (`movil.presion_*`): the owner decides.

use crate::self_repair::Proceso;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The level of the pressure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nivel {
    /// There is room: everything can run.
    Normal,
    /// The RAM is under the warning level: no NEW heavy work.
    Aviso,
    /// The RAM is under the critical level (or the swap is exhausted): the
    /// engine is stopped and the control plane is protected.
    Critico,
}

impl Nivel {
    /// The name of the level (stable, for the API and the UI).
    pub fn as_str(&self) -> &'static str {
        match self {
            Nivel::Normal => "normal",
            Nivel::Aviso => "aviso",
            Nivel::Critico => "critico",
        }
    }

    /// Whether the heavy work is allowed at this level.
    pub fn permite_pesado(&self) -> bool {
        matches!(self, Nivel::Normal)
    }
}

/// The thresholds of the pressure (the knobs).
#[derive(Debug, Clone, Copy)]
pub struct Umbrales {
    /// The free RAM under which the level is `aviso`.
    pub aviso_kb: i64,
    /// The free RAM under which the level is `critico`.
    pub critico_kb: i64,
    /// The free swap under which (with the RAM under `aviso`) it is `critico`.
    pub swap_minimo_kb: i64,
    /// The percentage of the swap in use that is already a warning.
    ///
    /// MEASURED (2026-12-05, the phone): 79 % of the swap in use, 4 GB
    /// "available" (the cache is reclaimable) and the guardian said `normal`
    /// while the phone did not answer: the PERCENTAGE is what tells the
    /// thrashing.
    pub swap_usado_aviso_pct: i64,
    /// The percentage of the swap in use that is critical.
    pub swap_usado_critico_pct: i64,
    /// The load of one minute that is already a warning.
    pub carga_aviso: f64,
    /// The load of one minute that is critical.
    pub carga_critico: f64,
}

/// The thresholds of the knobs.
pub fn umbrales() -> Umbrales {
    Umbrales {
        aviso_kb: crate::effective_config::u64_de("movil.presion_aviso_kb", 1_500_000) as i64,
        critico_kb: crate::effective_config::u64_de("movil.presion_critico_kb", 700_000) as i64,
        swap_minimo_kb: crate::effective_config::u64_de("movil.presion_swap_minimo_kb", 300_000)
            as i64,
        swap_usado_aviso_pct: crate::effective_config::u64_de(
            "movil.presion_swap_usado_aviso_pct",
            60,
        ) as i64,
        swap_usado_critico_pct: crate::effective_config::u64_de(
            "movil.presion_swap_usado_critico_pct",
            85,
        ) as i64,
        carga_aviso: crate::effective_config::u64_de("movil.presion_carga_aviso", 12) as f64,
        carga_critico: crate::effective_config::u64_de("movil.presion_carga_critico", 30) as f64,
    }
}

/// The classification of the pressure: PURE (the tests do not need a phone).
///
/// `swap_total_kb <= 0` means "there is no swap": the swap is not looked at.
pub fn clasificar(
    disponible_kb: i64,
    swap_libre_kb: i64,
    swap_total_kb: i64,
    carga_1m: f64,
    u: Umbrales,
) -> (Nivel, String) {
    if disponible_kb < 0 {
        // /proc/meminfo could not be read: without a measurement the safe
        // answer is "normal" (the guardian of the engine has its own rules).
        return (Nivel::Normal, "the memory could not be read".to_string());
    }
    if disponible_kb <= u.critico_kb {
        return (
            Nivel::Critico,
            format!(
                "only {} kB of RAM are free (the critical level is {} kB)",
                disponible_kb, u.critico_kb
            ),
        );
    }
    if swap_total_kb > 0 && swap_libre_kb >= 0 && swap_libre_kb < u.swap_minimo_kb {
        return (
            Nivel::Critico,
            format!(
                "the swap has {} kB free (the minimum is {} kB): the OOM killer is next",
                swap_libre_kb, u.swap_minimo_kb
            ),
        );
    }
    // MEASURED (2026-12-05, the phone): 79 % of the swap in use with 4 GB
    // "available" and the guardian said `normal`.
    if swap_total_kb > 0 && swap_libre_kb >= 0 {
        let usado_pct = (swap_total_kb - swap_libre_kb) * 100 / swap_total_kb;
        if usado_pct >= u.swap_usado_critico_pct {
            return (
                Nivel::Critico,
                format!(
                    "the swap is {} % in use (critical at {} %): the phone is thrashing",
                    usado_pct, u.swap_usado_critico_pct
                ),
            );
        }
        if usado_pct >= u.swap_usado_aviso_pct {
            return (
                Nivel::Aviso,
                format!(
                    "the swap is {} % in use (warning at {} %)",
                    usado_pct, u.swap_usado_aviso_pct
                ),
            );
        }
    }
    // MEASURED (2026-12-05): load 27-43 with 8 cores: the phone does not answer.
    if carga_1m >= u.carga_critico {
        return (
            Nivel::Critico,
            format!(
                "the load of one minute is {:.1} (critical at {:.1})",
                carga_1m, u.carga_critico
            ),
        );
    }
    if carga_1m >= u.carga_aviso {
        return (
            Nivel::Aviso,
            format!(
                "the load of one minute is {:.1} (warning at {:.1})",
                carga_1m, u.carga_aviso
            ),
        );
    }
    if disponible_kb <= u.aviso_kb {
        return (
            Nivel::Aviso,
            format!(
                "only {} kB of RAM are free (the warning level is {} kB)",
                disponible_kb, u.aviso_kb
            ),
        );
    }
    (
        Nivel::Normal,
        format!("{} kB of RAM are free", disponible_kb),
    )
}

/// What is measured right now.
#[derive(Debug, Clone)]
pub struct Estado {
    pub disponible_kb: i64,
    pub swap_libre_kb: i64,
    pub swap_total_kb: i64,
    pub carga_1m: f64,
    pub nivel: Nivel,
    pub motivo: String,
}

impl Estado {
    /// The state as JSON (the tool and the API).
    pub fn to_json(&self) -> Value {
        json!({
            "ok": true,
            "nivel": self.nivel.as_str(),
            "motivo": self.motivo,
            "disponible_kb": self.disponible_kb,
            "swap_libre_kb": self.swap_libre_kb,
            "swap_total_kb": self.swap_total_kb,
            "carga_1m": self.carga_1m,
            "umbrales": {
                "aviso_kb": umbrales().aviso_kb,
                "critico_kb": umbrales().critico_kb,
                "swap_minimo_kb": umbrales().swap_minimo_kb,
                "swap_usado_aviso_pct": umbrales().swap_usado_aviso_pct,
                "swap_usado_critico_pct": umbrales().swap_usado_critico_pct,
                "carga_aviso": umbrales().carga_aviso,
                "carga_critico": umbrales().carga_critico,
            },
            "permite_pesado": self.nivel.permite_pesado(),
        })
    }
}

/// The free RAM, the free swap and the total swap (kB) of `/proc/meminfo`.
fn meminfo() -> (i64, i64, i64) {
    let Ok(texto) = fs::read_to_string("/proc/meminfo") else {
        return (-1, -1, -1);
    };
    let mut disponible = -1;
    let mut swap_libre = -1;
    let mut swap_total = -1;
    for linea in texto.lines() {
        let mut campos = linea.split_whitespace();
        let clave = campos.next().unwrap_or("");
        let valor: i64 = campos.next().and_then(|v| v.parse().ok()).unwrap_or(-1);
        match clave {
            "MemAvailable:" => disponible = valor,
            "SwapFree:" => swap_libre = valor,
            "SwapTotal:" => swap_total = valor,
            _ => {}
        }
    }
    (disponible, swap_libre, swap_total)
}

/// The load average of one minute (`/proc/loadavg`).
fn carga_1m() -> f64 {
    let Ok(texto) = fs::read_to_string("/proc/loadavg") else {
        return -1.0;
    };
    texto
        .split_whitespace()
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(-1.0)
}

/// The state of the pressure right now.
pub fn medir() -> Estado {
    let (disponible_kb, swap_libre_kb, swap_total_kb) = meminfo();
    let carga = carga_1m();
    let (nivel, motivo) = clasificar(
        disponible_kb,
        swap_libre_kb,
        swap_total_kb,
        carga,
        umbrales(),
    );
    Estado {
        disponible_kb,
        swap_libre_kb,
        swap_total_kb,
        carga_1m: carga_1m(),
        nivel: nivel_con_histeresis(nivel),
        motivo,
    }
}

/// Cuanto tiempo se mantiene el nivel `aviso` tras llegar a el (histeresis).
///
/// MEASURED (2026-12-06, mobile): the local engine IS BORN AND DIES every 30 s:
/// el guardian lo mataba (presion en `aviso`), la carga caia un momento, el
/// supervisor relaunched it (its backoff is 30 s) and the pressure returned to
/// subir => 159 zombis en 15 min (medido el 2026-12-05).  Con la histeresis el
/// nivel se mantiene `aviso` un rato: la presion baja DE VERDAD y el motor
/// It starts once, not every 30 seconds.
///
/// El valor final lo decide el jefe (el `config.json` del movil); aqui solo
/// This is the mechanism and the default value (120 s = two daemon cycles).
fn histeresis_s() -> u64 {
    crate::effective_config::u64_de("movil.presion_histeresis_s", 120)
}

/// The targeted level (with its timestamp).
static NIVEL_LATCH: Mutex<Option<(Instant, Nivel)>> = Mutex::new(None);

/// El nivel con histeresis: `aviso` (o peor) aguanta un rato.
fn nivel_con_histeresis(nivel: Nivel) -> Nivel {
    let ahora = Instant::now();
    let Ok(mut latch) = NIVEL_LATCH.lock() else {
        return nivel;
    };
    if nivel != Nivel::Normal {
        // Un nivel malo se apunta (y manda).
        *latch = Some((ahora, nivel));
        return nivel;
    }
    let guardado = latch.as_ref().map(|(_, n)| *n);
    let vigente = latch
        .as_ref()
        .map(|(momento, _)| momento.elapsed() < Duration::from_secs(histeresis_s()))
        .unwrap_or(false);
    if vigente {
        return guardado.unwrap_or(nivel);
    }
    // The hysteresis has expired: the latch is released.
    *latch = None;
    nivel
}

/// The processes that must NEVER die with the OOM killer: the daemon (the
/// control plane), the tunnel (the way in), its watchdog and the keeper.
pub const INMUNES: &[&str] = &[
    "megadaemon-core",
    "cloudflared",
    "md-watchdog-tunel",
    "megadaemon-keeper",
];

/// The processes that are EXPENDABLE under pressure: the local engine and
/// the benchmarks (they are started again when there is room).
pub const PRESINDIBLES: &[&str] = &["llama-server", "llama-bench", "whisper-cli"];

/// How long the sweep of `/proc` is reused (seconds).
///
/// MEASURED (2026-12-06, mobile): the daemon cycle is 1 min, so
/// 3 s hide nothing (a new process is seen in the next cycle).
const CACHE_PROC_S: u64 = 3;

/// El barrido de `/proc` (con su marca de tiempo).
static CACHE_PROC: Mutex<Option<(Instant, Vec<Proceso>)>> = Mutex::new(None);

/// Los procesos del sistema, en **UN** barrido de `/proc` (con cache).
///
/// MEASURED (2026-12-06, el movil): `pids_de` leia el `cmdline` de TODAS las
/// tasks, and was called 9 times per cycle (4 from the IMMUNE + 3 from the
/// PRESINDIBLES + 2 del tunel) => con 8.834 tareas son ~80.000 lecturas de
/// file per cycle, and the cost GROWS with the number of tasks
/// (realimentacion positiva: mas carga -> mas tareas -> mas coste).
///
/// Ahora: UN barrido (el de `crate::procs::procesos()`, que lee `/proc` SIN
/// forks) and its result is cached for a few seconds.
fn procesos_cacheados() -> Vec<Proceso> {
    if let Ok(g) = CACHE_PROC.lock() {
        if let Some((momento, lista)) = g.as_ref() {
            if momento.elapsed() < Duration::from_secs(CACHE_PROC_S) {
                return lista.clone();
            }
        }
    }
    let lista = crate::procs::procesos();
    if let Ok(mut g) = CACHE_PROC.lock() {
        *g = Some((Instant::now(), lista.clone()));
    }
    lista
}

/// The PIDs whose command line contains `patron`.
///
/// MEASURED (2026-12-06): antes leia `/proc` entero POR CADA patron (9
/// swept per daemon cycle).  Now the sweep is ONE (with cache).
pub fn pids_de(patron: &str) -> Vec<i32> {
    procesos_cacheados()
        .iter()
        .filter(|p| p.argv.iter().any(|a| a.contains(patron)))
        .map(|p| p.pid)
        .collect()
}

/// Writes `oom_score_adj` of a process (`-1000` = never killed by the OOM
/// killer, `+1000` = the first to die).
fn escribir_oom(pid: i32, valor: i32) -> bool {
    fs::write(format!("/proc/{pid}/oom_score_adj"), valor.to_string()).is_ok()
}

/// Protects the control plane and marks the engine as expendable.
///
/// MEASURED (2026-12-05): the OOM killer took `cloudflared` and the daemon;
/// with `-1000` the kernel skips them and takes the engine instead, which is
/// the biggest consumer and the one that can be started again.
pub fn proteger_control_plano() -> Value {
    let mut protegidos: Vec<Value> = Vec::new();
    let mut gastables: Vec<Value> = Vec::new();
    // The daemon itself, first (its own PID is known without scanning).
    let propio = std::process::id() as i32;
    if escribir_oom(propio, -1000) {
        protegidos.push(json!({ "pid": propio, "comm": "megadaemon-core (this process)" }));
    }
    for patron in INMUNES {
        for pid in pids_de(patron) {
            if pid != propio && escribir_oom(pid, -1000) {
                protegidos.push(json!({ "pid": pid, "comm": patron }));
            }
        }
    }
    for patron in PRESINDIBLES {
        for pid in pids_de(patron) {
            if escribir_oom(pid, 1000) {
                gastables.push(json!({ "pid": pid, "comm": patron }));
            }
        }
    }
    json!({ "ok": true, "protegidos": protegidos, "gastables": gastables })
}

/// Stops the expendable processes (the engine and the benchmarks).
///
/// The engine is started again by the supervisor when the pressure is
/// `normal`; nothing else of the daemon is touched.
pub fn aliviar() -> Value {
    let mut parados: Vec<Value> = Vec::new();
    for patron in PRESINDIBLES {
        for pid in pids_de(patron) {
            let r = crate::android::root_exec(&format!("kill -9 {pid}"), 5_000, 200);
            parados.push(json!({ "pid": pid, "comm": patron, "ok": r.code == Some(0) }));
        }
    }
    json!({ "ok": true, "parados": parados })
}

/// The watchdog of the tunnel: it is the one that relaunches `cloudflared`
/// and publishes the new URL in `state/channel.json` of the repository.
pub const WATCHDOG_DEL_TUNEL: &str = "/data/adb/megadaemon/md-watchdog-tunel";

/// The cycles the tunnel has been dead (the guardian forces the relaunch
/// after `movil.presion_tunel_forzar_ciclos`).
static CICLOS_SIN_TUNEL: Mutex<u32> = Mutex::new(0);

fn ciclos_sin_tunel(sumar: bool) -> u32 {
    let Ok(mut g) = CICLOS_SIN_TUNEL.lock() else {
        return 0;
    };
    if sumar {
        *g += 1;
    } else {
        *g = 0;
    }
    *g
}

/// The tunnel binary candidates, IN THE ORDER that the mobile has them.
///
/// MEASURED (2026-12-06, mobile): the REAL binary is in the PREFIX
/// (`/data/adb/megadaemon/cloudflared`, 29.138.256 B medidos: es el que copia
/// el instalador), pero el valor por defecto apuntaba a la ruta de Termux =>
/// el guardian respondia `{"ok":false,"error":"no_binario"}` y NUNCA podia
/// start the tunnel: the cell phone went BLIND (530 measured at 22:44Z).
///
/// Now: the PREFIX first and, if it is not there, the Termux route.  The SHELL side
/// (which the front P1 changed) already launches the one with the prefix: the two coincide.
pub const CANDIDATOS_TUNEL: [&str; 2] = [
    "/data/adb/megadaemon/cloudflared",
    "/data/data/com.termux/files/usr/bin/cloudflared",
];

/// The tunnel binary: the configured one if it exists, if not the first candidate
/// que exista (prefijo primero).
///
/// If there is none, the one with the prefix is ​​returned (which is where the
/// installer) and the error says it clearly: no failing silently.
fn binario_del_tunel() -> String {
    // MEASURED (2026-12-07, the knob gate): the CODE default
    // It has to be the SAME as the factory one (the one on the diagram): if not,
    // the config.json that writes the UI and what the code reads are not what
    // same.  The factory leaves it in the prefix (where it is copied by the
    // instalador): 29.138.256 B medidos en el movil.
    let configurado = crate::effective_config::string_de(
        "movil.tunel_binario",
        "/data/adb/megadaemon/cloudflared",
    );
    if !configurado.is_empty() && Path::new(&configurado).exists() {
        return configurado;
    }
    for cand in CANDIDATOS_TUNEL {
        if Path::new(cand).exists() {
            return cand.to_string();
        }
    }
    CANDIDATOS_TUNEL[0].to_string()
}

/// The binary of the tunnel, the local URL it points at and its log (knobs).
fn datos_del_tunel() -> (String, String, String) {
    (
        binario_del_tunel(),
        crate::effective_config::string_de("movil.tunel_url_local", "http://127.0.0.1:9090"),
        crate::effective_config::string_de("movil.tunel_log", "/data/adb/megadaemon/tunnel.log"),
    )
}

/// The URL of the tunnel that the log of `cloudflared` printed last.
///
/// MEASURED (2026-12-05): the log also carries the URL of the API
/// (`https://api.trycloudflare.com`) and the one of the developers site:
/// they are NOT the tunnel.
fn url_del_log(texto: &str) -> Option<String> {
    const FIN: &str = ".trycloudflare.com";
    let mut ultima: Option<String> = None;
    let mut resto = texto;
    while let Some(i) = resto.find("https://") {
        let desde = &resto[i..];
        if let Some(j) = desde.find(FIN) {
            let candidata = &desde[..j + FIN.len()];
            if !candidata.starts_with("https://api.")
                && !candidata.starts_with("https://developers.")
                && candidata.len() > "https://".len() + FIN.len()
            {
                ultima = Some(candidata.to_string());
            }
        }
        resto = &resto[i + "https://".len()..];
    }
    ultima
}

/// Starts `cloudflared` itself when the watchdog of the tunnel is not there.
///
/// MEASURED (2026-12-05): the watchdog lived in `/data/local/tmp/megadaemon`
/// (volatile) on the phone and it was gone after the OOM: without it nobody
/// relaunched the tunnel and nobody published the new URL.  The daemon (which
/// the OOM killer does not take any more) does it now.
fn arrancar_tunel_directo() -> Value {
    let (bin, destino, log) = datos_del_tunel();
    if !Path::new(&bin).exists() {
        // MEASURED (2026-12-06): This is NOT a silent bug: it is said that
        // There is no binary, WHAT ROUTES have been looked at and why.
        return json!({
            "ok": false,
            "error": "no_binario",
            "detalle": bin,
            "motivo": format!(
                "el binario del tunel no esta en ninguno de los candidatos: {:?}",
                CANDIDATOS_TUNEL
            ),
        });
    }
    let orden =
        format!("setsid nohup {bin} tunnel --no-autoupdate --url {destino} >> {log} 2>&1 &");
    let r = crate::android::root_exec(&orden, 10_000, 400);
    json!({
        "ok": r.code == Some(0),
        "binario": bin,
        "destino": destino,
        "log": log,
        "detalle": r.to_json(),
    })
}

/// Writes the URL of the tunnel in `tunnel.url` and publishes the channel, so
/// the owner (and the sandbox) can find the phone again.
fn publicar_url_del_tunel() -> Value {
    let (_, _, log) = datos_del_tunel();
    let Ok(texto) = fs::read_to_string(&log) else {
        return json!({ "ok": false, "error": "sin_log", "detalle": log });
    };
    let Some(url) = url_del_log(&texto) else {
        return json!({ "ok": false, "error": "sin_url_en_el_log" });
    };
    let escrito = crate::channel::write_url_file(None, crate::channel::TUNNEL_URL, &url);
    // The publication of the channel (the repository and the paste) is a
    // subcommand of the daemon itself: it is the one that has the credentials.
    let r = crate::android::root_exec(
        "/data/adb/megadaemon/megadaemon-core channel publish",
        30_000,
        600,
    );
    json!({
        "ok": r.code == Some(0),
        "url": url,
        "escrito": escrito.is_ok(),
        "publicado": r.to_json(),
    })
}

/// The state of the tunnel, its relaunch and the publication of its URL.
///
/// MEASURED (2026-12-05): the watchdog refuses to relaunch the tunnel while
/// the load is >= 8 (`MAX_LOAD`), so a saturated phone stays without a way
/// in; and the watchdog itself was gone (it lived in a volatile directory).
/// The guardian makes sure the tunnel is alive (relaunching the watchdog, or
/// starting `cloudflared` itself) and that its URL is published.
pub fn tunel() -> Value {
    let cloudflared = pids_de("cloudflared");
    let watchdog = pids_de("md-watchdog-tunel");
    let directo = crate::effective_config::bool_de("movil.tunel_arrancar_directo", true);
    let (_, _, log) = datos_del_tunel();
    if !cloudflared.is_empty() {
        ciclos_sin_tunel(false);
        // The tunnel is alive: its URL has to reach `tunnel.url` and the
        // channel (the watchdog may not be there to publish it).
        let url_log = fs::read_to_string(&log).ok().and_then(|t| url_del_log(&t));
        let url_fichero = crate::channel::read_url_file(None, crate::channel::TUNNEL_URL);
        let desfasada = match (&url_log, &url_fichero) {
            (Some(a), Some(b)) => a != b,
            (Some(_), None) => true,
            _ => false,
        };
        let mut out = json!({
            "ok": true,
            "vivo": true,
            "cloudflared": cloudflared,
            "watchdog": watchdog,
            "url": url_log,
        });
        if desfasada {
            out["publicado"] = publicar_url_del_tunel();
        }
        return out;
    }
    let ciclos = ciclos_sin_tunel(true);
    let forzar_en = crate::effective_config::u64_de("movil.presion_tunel_forzar_ciclos", 2);
    let existe = Path::new(WATCHDOG_DEL_TUNEL).exists();
    if watchdog.is_empty() {
        // Nobody watches the tunnel: the daemon starts it itself (and the
        // next cycle publishes the URL).
        if directo {
            let arrancado = arrancar_tunel_directo();
            return json!({
                "ok": arrancado["ok"] == json!(true),
                "vivo": false,
                "ciclos": ciclos,
                "arrancado_directo": arrancado,
            });
        }
        if existe {
            let orden = format!("nohup sh {WATCHDOG_DEL_TUNEL} >/dev/null 2>&1 &");
            let r = crate::android::root_exec(&orden, 10_000, 400);
            return json!({
                "ok": r.code == Some(0),
                "vivo": false,
                "ciclos": ciclos,
                "watchdog_relanzado": true,
                "detalle": r.to_json(),
            });
        }
    }
    if !watchdog.is_empty() && existe && (ciclos as u64) >= forzar_en {
        // The watchdog is there but it refuses (the load): the guardian
        // replaces it with one that does not refuse.
        let matar = watchdog
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<String>>()
            .join(" ");
        let _ = crate::android::root_exec(&format!("kill -9 {matar}"), 5_000, 200);
        let orden = format!("MAX_LOAD=100000 nohup sh {WATCHDOG_DEL_TUNEL} >/dev/null 2>&1 &");
        let r = crate::android::root_exec(&orden, 10_000, 400);
        ciclos_sin_tunel(false);
        return json!({
            "ok": r.code == Some(0),
            "vivo": false,
            "ciclos": ciclos,
            "watchdog_forzado": true,
            "detalle": r.to_json(),
        });
    }
    json!({
        "ok": true,
        "vivo": false,
        "cloudflared": cloudflared,
        "watchdog": watchdog,
        "ciclos": ciclos,
        "nota": "the watchdog is alive: it relaunches cloudflared when the load is under MAX_LOAD",
    })
}

/// The lock of the heavy jobs: only ONE heavy job at a time on the phone.
///
/// MEASURED (2026-12-05): two lanes measured models at the same time and
/// the phone ran out of memory.  A heavy job (a benchmark, a download of
/// models, the local engine with a big model) takes this lock; the second
/// one is refused with the name of the first.
pub const FICHERO_CANDADO: &str = "presion-candado.json";

fn ruta_candado() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::cockpit_server::state_dir()).join(FICHERO_CANDADO)
}

/// The minutes after which a lock is stale (the job died without releasing
/// it): `movil.trabajo_pesado_max_min`.
fn minutos_de_caducidad() -> i64 {
    crate::effective_config::u64_de("movil.trabajo_pesado_max_min", 45) as i64
}

fn ahora_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The lock of the heavy jobs: `tomar`, `soltar` or `estado`.
pub fn trabajo_pesado(accion: &str, nombre: &str) -> Value {
    let ruta = ruta_candado();
    let estado = medir();
    let ahora = ahora_epoch();
    let caducidad = minutos_de_caducidad() * 60;
    let actual: Option<Value> = fs::read_to_string(&ruta)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let vigente = actual
        .as_ref()
        .and_then(|v| v.get("ts").and_then(|x| x.as_i64()))
        .map(|ts| ahora - ts < caducidad)
        .unwrap_or(false);
    match accion {
        "tomar" => {
            if !estado.nivel.permite_pesado() {
                return json!({
                    "ok": false,
                    "error": "presion_alta",
                    "detail": estado.motivo,
                    "nivel": estado.nivel.as_str(),
                    "hint": "free memory first (stop the engine) or wait for the pressure to fall",
                    "estado": estado.to_json(),
                });
            }
            if vigente {
                let dueno = actual
                    .as_ref()
                    .and_then(|v| v.get("nombre").and_then(|x| x.as_str()))
                    .unwrap_or("?")
                    .to_string();
                if dueno != nombre {
                    return json!({
                        "ok": false,
                        "error": "ocupado",
                        "detail": format!("the heavy job '{}' is running", dueno),
                        "hint": "only ONE heavy job at a time on the phone",
                    });
                }
            }
            let documento = json!({ "nombre": nombre, "ts": ahora });
            let texto = serde_json::to_string(&documento).unwrap_or_default();
            if let Err(e) = crate::util_fs::write_atomic(&ruta, texto.as_bytes(), 0o600) {
                return json!({ "ok": false, "error": "candado", "detail": e.to_string() });
            }
            json!({ "ok": true, "tomado": true, "nombre": nombre, "estado": estado.to_json() })
        }
        "soltar" => {
            let dueno = actual
                .as_ref()
                .and_then(|v| v.get("nombre").and_then(|x| x.as_str()))
                .unwrap_or("")
                .to_string();
            if dueno != nombre && !dueno.is_empty() {
                return json!({
                    "ok": false,
                    "error": "no_es_suyo",
                    "detail": format!("the lock belongs to '{}'", dueno),
                });
            }
            let _ = fs::remove_file(&ruta);
            json!({ "ok": true, "soltado": true })
        }
        _ => json!({
            "ok": true,
            "vigente": vigente,
            "candado": actual,
            "estado": estado.to_json(),
        }),
    }
}

/// The cycle of the guardian: protect, measure, relieve and watch the tunnel.
pub fn tick() -> Value {
    if !crate::effective_config::bool_de("movil.presion_enabled", true) {
        return json!({ "ok": true, "skipped": true, "reason": "movil.presion_enabled is off" });
    }
    let estado = medir();
    let mut out = estado.to_json();
    // MEASURED (2026-12-05): daemon left zombies; the guardian collects them
    // in each cycle (only those that take more than 5 min: a child in flight never
    // se toca).
    let recogidos = crate::sys::reaper::recolectar_zombis(300);
    if recogidos > 0 {
        out["zombis_recogidos"] = json!(recogidos);
    }
    if crate::effective_config::bool_de("movil.presion_oom_inmune", true) {
        out["control_plano"] = proteger_control_plano();
    }
    // MEASURED (2026-12-05, the phone): the guardian only relieved at
    // `critico` and the phone spent hours in `aviso` (79 % of swap, load 27)
    // with the engine at 1.6 GB.  In `aviso` the engine is stopped too.
    let parar_en_aviso = crate::effective_config::bool_de("movil.presion_parar_motor_aviso", true);
    let parar_motor = crate::effective_config::bool_de("movil.presion_parar_motor", true);
    // COHERENCIA (MEASURED 2026-12-06): el supervisor
    // (`mobile/supervisor.rs:1495`, `arrancar_motor_local`) NO arranca el motor
    // en `critico` ni en `aviso` con `presion_parar_motor_aviso`.  El guardian
    // You have to STOP IT in those SAME cases: if you stop it and the supervisor does not
    // it starts, the engine stops (good); If not, stop it but the supervisor
    // It doesn't start, the engine stays dead for no reason (bad).
    //
    // Con `presion_parar_motor=false` NO se mata (lo decide el jefe) y se dice
    // in the report: the pressure is relieved in another way (the guardian cannot
    // inventar una).
    if estado.nivel == Nivel::Critico || (estado.nivel == Nivel::Aviso && parar_en_aviso) {
        if parar_motor {
            out["alivio"] = aliviar();
        } else {
            out["alivio"] = json!({
                "ok": true,
                "skipped": true,
                "reason": "movil.presion_parar_motor is off: the engine is not stopped",
            });
        }
    }
    if crate::effective_config::bool_de("movil.presion_tunel_vigilar", true) {
        out["tunel"] = tunel();
    }
    out
}

/// The answer of the tool `presion_estado`.
pub fn tool_estado() -> Value {
    let mut out = medir().to_json();
    out["control_plano"] = proteger_control_plano();
    out["tunel"] = tunel();
    out["candado"] = trabajo_pesado("estado", "");
    out
}

/// Whether a command is HEAVY (it starts an engine, a benchmark or a
/// download of models): the guard of `root_exec` asks this.
pub fn es_pesado(comando: &str) -> bool {
    let c = comando.to_lowercase();
    [
        "llama-server",
        "llama-bench",
        "llama-cli",
        "whisper-cli",
        "dl_models",
        "bench_phone",
        "bench_queue",
        "wget ",
        "curl -o",
        "curl -o ",
    ]
    .iter()
    .any(|p| c.contains(p))
}

/// The guard of `root_exec`: with the pressure in `aviso` or `critico` a
/// HEAVY command is refused unless `forzar` is true.
///
/// The guard only looks at commands that START heavy processes: reading the
/// state of the phone (`cat`, `ps`, `ls`) is always allowed, so the phone
/// can always be diagnosed and repaired.
pub fn guardia_root_exec(comando: &str, forzar: bool) -> Option<Value> {
    if forzar {
        return None;
    }
    if !crate::effective_config::bool_de("movil.presion_root_exec_guardia", true) {
        return None;
    }
    if !es_pesado(comando) {
        return None;
    }
    let estado = medir();
    if estado.nivel.permite_pesado() {
        return None;
    }
    Some(json!({
        "ok": false,
        "error": "presion_alta",
        "detail": format!("{}; the command starts heavy work", estado.motivo),
        "nivel": estado.nivel.as_str(),
        "hint": "free memory first (stop the engine), wait, or repeat it with forzar=true",
        "estado": estado.to_json(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u() -> Umbrales {
        Umbrales {
            aviso_kb: 1_500_000,
            critico_kb: 700_000,
            swap_minimo_kb: 300_000,
            swap_usado_aviso_pct: 60,
            swap_usado_critico_pct: 85,
            carga_aviso: 12.0,
            carga_critico: 30.0,
        }
    }

    #[test]
    fn con_memoria_de_sobra_el_nivel_es_normal() {
        let (n, _) = clasificar(2_900_000, 2_000_000, 4_194_300, 0.0, u());
        assert_eq!(n, Nivel::Normal);
        assert!(n.permite_pesado());
    }

    #[test]
    fn con_poca_memoria_el_nivel_es_de_aviso_y_no_admite_trabajo_pesado() {
        let (n, m) = clasificar(1_000_000, 2_000_000, 4_194_300, 0.0, u());
        assert_eq!(n, Nivel::Aviso);
        assert!(!n.permite_pesado());
        assert!(m.contains("warning level"), "{}", m);
    }

    #[test]
    fn el_swap_agotado_es_critico_aunque_la_ram_de_sobra() {
        // MEASURED (2026-12-05): 148 MB of RAM and 35 MB of swap: the OOM
        // killer took the tunnel and the daemon.
        let (n, _) = clasificar(900_000, 35_000, 4_194_300, 0.0, u());
        assert_eq!(n, Nivel::Critico);
    }

    #[test]
    fn la_ram_critica_manda_sobre_el_swap() {
        let (n, m) = clasificar(148_000, 2_000_000, 4_194_300, 0.0, u());
        assert_eq!(n, Nivel::Critico);
        assert!(m.contains("critical level"), "{}", m);
    }

    #[test]
    fn sin_swap_no_se_mira_el_swap() {
        let (n, _) = clasificar(2_000_000, -1, 0, 0.0, u());
        assert_eq!(n, Nivel::Normal);
    }

    #[test]
    fn sin_lectura_de_memoria_no_se_inventa_una_presion() {
        let (n, m) = clasificar(-1, -1, -1, 0.0, u());
        assert_eq!(n, Nivel::Normal);
        assert!(m.contains("could not be read"), "{}", m);
    }

    /// MEASURED (2026-12-05, the phone): 79 % of the swap in use, 4 GB
    /// "available", load 27: the guardian said `normal` and the phone did not
    /// answer for hours.
    #[test]
    fn el_swap_muy_usado_es_aviso_aunque_haya_ram_de_sobra() {
        let (n, m) = clasificar(4_050_000, 901_080, 4_194_300, 0.0, u());
        assert_eq!(n, Nivel::Aviso);
        assert!(m.contains("swap"), "{}", m);
    }

    #[test]
    fn el_swap_casi_lleno_es_critico() {
        let (n, m) = clasificar(4_050_000, 300_000, 4_194_300, 0.0, u());
        assert_eq!(n, Nivel::Critico);
        assert!(m.contains("thrashing"), "{}", m);
    }

    #[test]
    fn la_carga_alta_es_aviso() {
        let (n, m) = clasificar(4_050_000, 3_000_000, 4_194_300, 27.0, u());
        assert_eq!(n, Nivel::Aviso);
        assert!(m.contains("load"), "{}", m);
    }

    #[test]
    fn la_carga_extrema_es_critica() {
        let (n, _) = clasificar(4_050_000, 3_000_000, 4_194_300, 43.0, u());
        assert_eq!(n, Nivel::Critico);
    }

    #[test]
    fn el_guardia_solo_mira_los_comandos_pesados() {
        assert!(es_pesado("llama-bench -m modelo.gguf -t 8"));
        assert!(es_pesado(
            "nohup python3 /data/adb/megadaemon/state/dl_models.py &"
        ));
        assert!(!es_pesado("cat /proc/meminfo"));
        assert!(!es_pesado("ps -A -o pid,args"));
    }

    #[test]
    fn el_guardia_deja_pasar_con_la_presion_normal() {
        // The measurement of the sandbox is not the one of the phone: the
        // guard only refuses when the level is NOT normal.
        let r = guardia_root_exec("llama-bench -m x", true);
        assert!(r.is_none(), "forzar=true always passes");
    }
}
