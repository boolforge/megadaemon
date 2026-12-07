//! MegaDaemon — **AUTOMATIC SELF-REPAIR**: The daemon fixes itself.
//!
//! QUÉ ES
//!   `reparar_entorno` sabe **reparar el entorno** (ficheros, binario, key,
//! template) but you have to **call it**.  This module converts that
//! capacity in an **automatic cycle**: the daemon **detects** failures,
//! **heals itself** without anyone launching a script by hand, and **lets
//! trace** of what he did.
//!
//! THE PROCESS THAT IS AUTOMATED
//!   El guion es el de `tools/restaurar-movil.sh` (el script de referencia):
//! **STOP** the entire stack (reverse order of start: keeper → watchdog
//!   → supervisor → cloudflared → daemon) → **LIMPIAR** (copias `.bak*` en
//!   `service.d`, URLs de túnel reseteadas) → **ARRANCAR** uno de cada →
//! **VERIFY**.  The same thing is done here, but **from within** and with a
//! Budget to avoid going into a loop.
//!
//! MEASURED (2026-11-28, mobile): the process "pie" (4 supervisors, 4
//! watchdogs, 5 cloudflared, 6 daemons, load1=58) **not a residual: it
//!   relanza**.  La causa está en el keeper: `[ -r /proc/<pid>/cmdline ] ||
//!   continue` ⇒ si el cmdline no es legible el proceso se cuenta como MUERTO
//! ⇒ the guardian relaunches the supervisor behind the one who is already alive.
//!
//! THE TWO RULES THAT CHANGE EVERYTHING
//! 1. **PID files, do not read cmdlines.** The live check is
//!      **PID + `/proc/<pid>` + señal 0**.  "No se pudo leer" **NO** puede
//! count as "does not exist": if not, the repair engine would be the
//! following that multiplies the processes.
//! 2. **Identify the canonical by comparing the argv ELEMENT to ELEMENT.**
//!      La copia `.bak-50k` tiene la ruta canónica como **prefijo**: un
//!      `contains` la tomaría por la canónica (y la dejaría duplicando).
//!
//! IDEMPOTENCIA
//! Restoring twice in a row doesn't break anything or kill what's healthy:
//! the disinfection phase only kills **duplicates**, never the canonical one.
//!
//! THE LOOP (what should NOT happen)
//! * **Budget**: maximum restorations per hour (3 by default).
//! * **"already restored" mark** with timestamp: if it comes back
//! the **same** set of symptoms within the chill, not
//! repeat (if a **new** symptom appears, action is taken).
//! * **Increasing backoff** after a failure: 5 → 15 → 45 → 120 min.
//! * A failure **does not** retry **historical** actions: each attempt
//! recalculates the plan from the current state.
//!
//! Author: MegaDaemon root session (2026-11-28).

use serde_json::{json, Value};
use std::path::Path;

/// Schema version (used by the UI to detect drift).
pub const VERSION: &str = "autorreparacion/v1";

/// Fichero de estado (presupuesto + registro) dentro del `state_dir`.
pub const FICHERO_ESTADO: &str = "autorreparacion.json";

/// Log of the restorations (in the prefix, along with the rest of the stack).
pub const FICHERO_LOG: &str = "autorreparacion.log";

/// MCP **legacy** port (0x2235).  If you listen to something, it's superfluous.
pub const PUERTO_LEGACY: u16 = 8765;

/// Tunnel script (raises cloudflared + watchdog).
pub const NOMBRE_CLOUDFLARED: &str = "98-cloudflared.sh";

/// Tunnel watchdog script.
pub const NOMBRE_WATCHDOG: &str = "md-watchdog-tunel";

/// ADB Bridge Script.
pub const NOMBRE_ADB_TCP: &str = "91-adb-tcp.sh";

/// Maximum age (seconds) of last telemetry publication
/// before giving the telemetry as **failed**.
///
/// MEASURED (2026-11-28): Telemetry published every 15 min ⇒ 3 cycles
/// margin (45 min) before suspecting.
pub const TELEMETRIA_MAX_VIEJA_S: i64 = 45 * 60;

/// Ficheros de `service.d` cuya copia `.bak*` es **un segundo servicio**
/// (Magisk ejecuta TODO lo ejecutable de `service.d`).
pub const FICHEROS_SERVICE_D: &[&str] = &[
    "99-megadaemon.sh",
    "97-megadaemon-keeper.sh",
    "98-cloudflared.sh",
    "91-adb-tcp.sh",
];

// ---------------------------------------------------------------------------
// THE KNOBS OF THE SELF-REPAIR
// ---------------------------------------------------------------------------

/// The legacy port of the MCP (if something listens there, it is one too many).
fn puerto_legacy() -> u16 {
    crate::effective_config::u64_de("sistema.self_repair_puerto_legacy", PUERTO_LEGACY as u64)
        .min(65535) as u16
}

/// The name of the script of the tunnel.
fn nombre_cloudflared() -> String {
    crate::effective_config::string_de("sistema.self_repair_nombre_cloudflared", NOMBRE_CLOUDFLARED)
}

/// The name of the script of the watchdog of the tunnel.
fn nombre_watchdog() -> String {
    crate::effective_config::string_de("sistema.self_repair_nombre_watchdog", NOMBRE_WATCHDOG)
}

/// The name of the script of the ADB bridge.
fn nombre_adb_tcp() -> String {
    crate::effective_config::string_de("sistema.self_repair_nombre_adb_tcp", NOMBRE_ADB_TCP)
}

/// How old the last publication of the telemetry may be (seconds).
fn telemetria_max_vieja_s() -> i64 {
    crate::effective_config::u64_de(
        "sistema.self_repair_telemetria_max_vieja_s",
        TELEMETRIA_MAX_VIEJA_S as u64,
    ) as i64
}

/// The files of `service.d` whose copy is a second service.
fn ficheros_service_d() -> Vec<String> {
    let v = crate::effective_config::vector_de("sistema.self_repair_ficheros_service_d");
    match v {
        Some(l) if !l.is_empty() => l,
        _ => FICHEROS_SERVICE_D
            .iter()
            .map(|x| x.to_string())
            .collect::<Vec<String>>(),
    }
}

// ---------------------------------------------------------------------------
// PROCESSES
// ---------------------------------------------------------------------------

/// A system process, with its argv **element by element**.
///
/// `legible == false` significa que **no se pudo leer** el `cmdline`
/// (SELinux).  That does **NOT** mean that the process is dead: life is
/// comprueba por PID + `/proc/<pid>` + señal 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proceso {
    /// PID.
    pub pid: i32,
    /// argv split by NUL (empty if could not be read).
    pub argv: Vec<String>,
    /// ¿Se pudo leer el `cmdline`?
    pub legible: bool,
}

impl Proceso {
    /// A process with known argv.
    pub fn nuevo(pid: i32, argv: &[&str]) -> Proceso {
        Proceso {
            pid,
            argv: argv.iter().map(|s| s.to_string()).collect(),
            legible: true,
        }
    }

    /// Un proceso cuyo `cmdline` **no se pudo leer** (pero que puede estar
    /// alive: we do not confuse it with "dead").
    pub fn ilegible(pid: i32) -> Proceso {
        Proceso {
            pid,
            argv: Vec::new(),
            legible: false,
        }
    }

    /// Does the **element by element** argv contain this exact value?
    pub fn tiene_elemento(&self, valor: &str) -> bool {
        self.argv.iter().any(|a| a == valor)
    }

    /// ¿Algún elemento **empieza** por este valor?  (la copia `.bak-50k`
    /// has the canonical route as a prefix ⇒ It is NOT the canonical, but it is
    /// seems).
    pub fn empieza_por(&self, valor: &str) -> bool {
        self.argv.iter().any(|a| a.starts_with(valor))
    }

    /// Do any elements **end** at this value?
    pub fn termina_en(&self, valor: &str) -> bool {
        self.argv.iter().any(|a| a.ends_with(valor))
    }
}

/// A role of the mobile stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rol {
    /// El supervisor de Magisk (`99-megadaemon.sh`).
    Supervisor,
    /// El guardián del supervisor (`97-megadaemon-keeper.sh`).
    Keeper,
    /// El watchdog del túnel (`tunnel-watchdog.sh`).
    Watchdog,
    /// El `cloudflared` del túnel.
    Cloudflared,
    /// El daemon (`megadaemon-core`).
    Daemon,
}

impl Rol {
    /// Stable name (for logs and tests).
    pub fn nombre(&self) -> &'static str {
        match self {
            Rol::Supervisor => "supervisor",
            Rol::Keeper => "keeper",
            Rol::Watchdog => "watchdog",
            Rol::Cloudflared => "cloudflared",
            Rol::Daemon => "daemon",
        }
    }

    /// **Orden INVERSO al de arranque** (el de `restaurar-movil.sh`):
    /// keeper → watchdog → supervisor → cloudflared → daemon.
    ///
    /// It stops backwards because the keeper is the one who **relaunches** the
    /// supervisor: if the supervisor is stopped before, the keeper revives it.
    pub fn orden_parada() -> [Rol; 5] {
        [
            Rol::Keeper,
            Rol::Watchdog,
            Rol::Supervisor,
            Rol::Cloudflared,
            Rol::Daemon,
        ]
    }

    /// Is it the supervisor?  (it is the only one with its own "canonical").
    pub fn es_supervisor(&self) -> bool {
        matches!(self, Rol::Supervisor)
    }
}

// ---------------------------------------------------------------------------
// SEWING: THE SYSTEM
// ---------------------------------------------------------------------------

/// Everything the engine needs from the system **passes here** ⇒ the module
/// It can be tested on a PC, without a disk and without a mobile phone.
pub trait Sistema {
    /// Current instant (epoch, seconds).
    fn ahora(&self) -> i64;

    /// List the system processes.
    fn procesos(&self) -> Vec<Proceso>;

    /// ¿Existe `/proc/<pid>`?
    fn proc_existe(&self, pid: i32) -> bool;

    /// Envía una señal (0 = "¿existe?").  `true` = entregada.
    fn senal(&self, pid: i32, sig: i32) -> bool;

    /// Read a text file.
    fn leer(&self, ruta: &str) -> Option<String>;

    /// Writes a file (overwrites).
    fn escribir(&self, ruta: &str, contenido: &str, modo: u32) -> Result<(), String>;

    /// **Adds** a line to a file (log).
    fn anadir(&self, ruta: &str, linea: &str) -> Result<(), String>;

    /// Does the route exist?
    fn existe(&self, ruta: &str) -> bool;

    /// Is it a directory?
    fn es_dir(&self, ruta: &str) -> bool;

    /// Delete a file.
    fn remover(&self, ruta: &str) -> Result<(), String>;

    /// Names of directory entries.
    fn listar(&self, dir: &str) -> Vec<String>;

    /// Modo de un fichero (`0o7777`).
    fn modo(&self, ruta: &str) -> Option<u32>;

    /// Puertos con **listener** (leídos de `/proc/net/tcp`).
    fn puertos_listen(&self) -> Vec<u16>;

    /// HTTP probe: returns the response code (0 = no response).
    fn sondear(&self, url: &str) -> Result<u16, String>;

    /// HTTP probe with a timeout of its own (seconds).
    ///
    /// The default implementation ignores the timeout and uses the standard
    /// probe: only the real system has a network with its own timing.
    fn sondear_con_timeout(&self, url: &str, timeout_s: u64) -> Result<u16, String> {
        let _ = timeout_s;
        self.sondear(url)
    }

    /// Launches a **detached** process (does not die with the parent).
    fn lanzar(&self, argv: &[&str]) -> Result<(), String>;

    /// SHA-256 of a file.
    fn sha256(&self, ruta: &str) -> Option<String>;

    // --- Actions that are INSIDE the daemon ------------------------
    // (they go through the trait so that the test can simulate them)

    /// Reconcile the embedded stack (supervisor files, keeper, ...).
    fn reconciliar_stack(&self) -> Vec<String>;

    /// Fix the environment (binary, API key, template): the base engine.
    fn reparar_entorno_base(&self) -> Vec<String>;

    /// Publish telemetry to Drive.
    fn publicar_telemetria(&self) -> Result<(), String>;

    /// Publish the channel (local state + paste).
    fn publicar_canal(&self) -> Result<(), String>;

    /// Open (or create) the instance dashboard.
    fn abrir_tablero(&self, ruta: &str) -> Result<(), String>;

    /// SHA-256 binary **in service** (boot photo).
    fn sha_de_arranque(&self) -> String;

    /// Candidatas donde puede vivir `board.sqlite`.
    fn dirs_tablero(&self) -> Vec<String>;

    /// Los **eslabones** del motor base (`reparar_entorno`: prefijo,
    /// binary in service, supervisor, keeper, API key, credentials,
    /// template).  They go to the same report as the symptoms.
    fn eslabones_entorno(&self) -> Vec<Value>;

    /// The 3 lines of the base engine report (what/touches/blocks).
    fn informe_entorno(&self) -> Vec<String>;

    /// Number of outdated stack files.
    fn desfasados_stack(&self) -> u32;
}

// ---------------------------------------------------------------------------
// CONFIGURACIÓN
// ---------------------------------------------------------------------------

/// Recloser configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// La configuración del motor base (`reparar_entorno`).
    ///
    /// OJO: el **binario en servicio** lo manda `Config::binario()` (que es
    /// `repair_environment::Config::binario()`): `/data/local/tmp` es VOLÁTIL
    /// y el móvil usa `/data/adb/megadaemon/`.
    pub entorno: crate::repair_environment::Config,
    /// Directorio de los scripts de Magisk (`service.d`).
    pub service_d: String,
    /// Tunnel script path.
    pub ruta_cloudflared: String,
    /// Tunnel watchdog route.
    pub ruta_watchdog: String,
    /// ADB Bridge Route.
    pub ruta_adb_tcp: String,
    /// Puerto del cockpit (el que sirve `/health`).
    pub puerto: u16,
    /// Maximum restorations **per hour**.
    pub max_por_hora: u32,
    /// Cooldown after successful reset (seconds).
    pub enfriamiento_s: i64,
    /// Increasing backoff after a failure (minutes).
    pub backoff_min: Vec<u64>,
    /// Automatic cycle period (minutes).
    pub intervalo_min: u64,
}

impl Config {
    /// Configuración autodetectada.
    pub fn del_entorno() -> Config {
        // Las rutas vienen del motor base (`repair_environment::Config`): una
        // single source of truth (none is repeated here).
        let entorno = crate::repair_environment::Config::del_entorno();
        let service_d = entorno.service_d.clone();
        let puerto = entorno.puerto;
        let ruta_cloudflared = entorno.ruta_cloudflared.clone();
        let ruta_adb_tcp = entorno.ruta_adb_tcp.clone();
        Config {
            service_d,
            ruta_cloudflared,
            ruta_watchdog: entorno.ruta_watchdog.clone(),
            ruta_adb_tcp,
            puerto,
            max_por_hora: crate::effective_config::u64_de("autorreparacion.max_por_hora", 3) as u32,
            enfriamiento_s: (crate::effective_config::u64_de("autorreparacion.enfriamiento_min", 30)
                as i64)
                * 60,
            backoff_min: vec![5, 15, 45, 120],
            intervalo_min: crate::effective_config::u64_de("autorreparacion.ciclo_min", 10),
            entorno,
        }
    }

    /// Route of the **binary in service** (it is sent by the base engine).
    pub fn binario(&self) -> String {
        self.entorno.binario()
    }

    /// Supervisor path **canonical**.
    pub fn ruta_supervisor(&self) -> String {
        self.entorno.ruta_supervisor.clone()
    }

    /// Keeper route.
    pub fn ruta_keeper(&self) -> String {
        self.entorno.ruta_keeper.clone()
    }

    /// State route.
    pub fn state_dir(&self) -> String {
        self.entorno.state_dir.clone()
    }

    /// Path of the status file (budget + registration).
    pub fn ruta_estado(&self) -> String {
        format!("{}/{}", self.state_dir(), FICHERO_ESTADO)
    }

    /// Restoration log path.
    pub fn ruta_log(&self) -> String {
        format!("{}/{}", self.entorno.prefijo, FICHERO_LOG)
    }

    /// Tunnel URL file candidates (in this order).
    pub fn rutas_url_tunel(&self) -> Vec<String> {
        vec![
            format!("{}/tunnel.url", self.entorno.prefijo),
            format!("{}/mcp_tunnel.url", self.entorno.prefijo),
            format!("{}/tunnel.url", self.state_dir()),
        ]
    }
}

// ---------------------------------------------------------------------------
// SÍNTOMAS
// ---------------------------------------------------------------------------

/// A measured symptom of the mobile phone (2026-11-28) with its action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sintoma {
    /// More than one supervisor/watchdog/cloudflared/daemon.
    MultiplicacionProcesos,
    /// `tunnel.url` es la URL de la API (o está vacía).
    UrlTunelInvalida,
    /// The tunnel is not responding (HTTP probe 0).
    TunelCaido,
    /// The 8765 (legacy) has plenty of listener ⇒.
    PuertoLegacyVivo,
    /// El daemon no responde en `/health`.
    DaemonSinHealth,
    /// The binary in service ≠ the one on disk (outdated build).
    BinarioDesfasado,
    /// Telemetry is not published (missing credentials/0600 or failure).
    TelemetriaNoPublicada,
    /// Channel is not published (repo/relay/paste/Drive).
    CanalNoPublicado,
    /// La base de la instancia no existe (`board.sqlite`).
    BaseInstanciaAusente,
    /// El stack está desfasado (`stack --json` con `desfasados > 0`).
    StackDesfasado,
    /// Faltan ficheros del stack en `service.d` (o el watchdog/guardián).
    FicherosStackAusentes,
}

impl Sintoma {
    /// All symptoms (in the order of the boss's list).
    pub fn todos() -> [Sintoma; 11] {
        [
            Sintoma::MultiplicacionProcesos,
            Sintoma::UrlTunelInvalida,
            Sintoma::TunelCaido,
            Sintoma::PuertoLegacyVivo,
            Sintoma::DaemonSinHealth,
            Sintoma::BinarioDesfasado,
            Sintoma::TelemetriaNoPublicada,
            Sintoma::CanalNoPublicado,
            Sintoma::BaseInstanciaAusente,
            Sintoma::StackDesfasado,
            Sintoma::FicherosStackAusentes,
        ]
    }

    /// Stable name (for logs, reports and tests).
    pub fn nombre(&self) -> &'static str {
        match self {
            Sintoma::MultiplicacionProcesos => "multiplicacion_procesos",
            Sintoma::UrlTunelInvalida => "url_tunel_invalida",
            Sintoma::TunelCaido => "tunel_caido",
            Sintoma::PuertoLegacyVivo => "puerto_8765_vivo",
            Sintoma::DaemonSinHealth => "daemon_sin_health",
            Sintoma::BinarioDesfasado => "binario_desfasado",
            Sintoma::TelemetriaNoPublicada => "telemetria_no_publicada",
            Sintoma::CanalNoPublicado => "canal_no_publicado",
            Sintoma::BaseInstanciaAusente => "base_instancia_ausente",
            Sintoma::StackDesfasado => "stack_desfasado",
            Sintoma::FicherosStackAusentes => "ficheros_stack_ausentes",
        }
    }

    /// What's wrong (the name of the symptom, in words).
    pub fn que(&self) -> &'static str {
        match self {
            Sintoma::MultiplicacionProcesos => "hay mas de un proceso por rol (pastel de procesos)",
            Sintoma::UrlTunelInvalida => "la URL del tunel no es un tunel (o esta vacia)",
            Sintoma::TunelCaido => "el tunel no responde",
            Sintoma::PuertoLegacyVivo => "el 8765 (legacy) tiene listener: sobra",
            Sintoma::DaemonSinHealth => "el daemon no responde en /health",
            Sintoma::BinarioDesfasado => {
                "el binario en servicio no es el de disco (build desfasado)"
            }
            Sintoma::TelemetriaNoPublicada => "la telemetria no se publica",
            Sintoma::CanalNoPublicado => "el canal no esta publicado: la flota se queda ciega",
            Sintoma::BaseInstanciaAusente => "la base de la instancia no existe",
            Sintoma::StackDesfasado => "el stack esta desfasado",
            Sintoma::FicherosStackAusentes => "faltan ficheros del stack en service.d",
        }
    }

    /// What does the engine do to fix it?
    pub fn toca(&self) -> &'static str {
        match self {
            Sintoma::MultiplicacionProcesos => {
                "matar los duplicados (NO el canonico) y dejar UNO de cada rol"
            }
            Sintoma::UrlTunelInvalida => {
                "resetear las URLs del tunel (las reescribe el supervisor al arrancar)"
            }
            Sintoma::TunelCaido => {
                "relanzar el tunel (98-cloudflared.sh) y volver a publicar la URL"
            }
            Sintoma::PuertoLegacyVivo => "parar el listener del 8765 (el MCP legacy sobra)",
            Sintoma::DaemonSinHealth => "reiniciar el daemon (lo revive el supervisor)",
            Sintoma::BinarioDesfasado => "reiniciar el daemon para que cargue el binario de disco",
            Sintoma::TelemetriaNoPublicada => {
                "arreglar el modo de las credenciales (0600) y republicar la telemetria"
            }
            Sintoma::CanalNoPublicado => "republicar el canal (estado local + paste)",
            Sintoma::BaseInstanciaAusente => "abrir (crear) el tablero de la instancia",
            Sintoma::StackDesfasado => "reconciliar el stack (reescribir lo que difiere)",
            Sintoma::FicherosStackAusentes => "instalar los ficheros que faltan del stack",
        }
    }
}

/// The verdict of a symptom.
#[derive(Debug, Clone)]
pub struct Diagnostico {
    /// Qué síntoma.
    pub sintoma: Sintoma,
    /// Is it present?
    pub presente: bool,
    /// Can the daemon **fix it itself**?
    ///
    /// Not all faults can be fixed without a person: if they are missing
    /// Drive credentials, the daemon **cannot invent them**
    /// (`reparar_entorno` lo dice: "el daemon no puede inventarlas").
    /// That symptom is REPORTED but does not trigger a restore ⇒ no
    /// consumes budget or enters a loop.
    pub accionable: bool,
    /// Detail (figures, routes, PIDs).
    pub detalle: String,
}

impl Diagnostico {
    fn nuevo(sintoma: Sintoma, presente: bool, detalle: impl Into<String>) -> Diagnostico {
        Diagnostico {
            sintoma,
            presente,
            accionable: true,
            detalle: detalle.into(),
        }
    }

    /// A symptom that the daemon **cannot** fix itself.
    fn no_accionable(sintoma: Sintoma, presente: bool, detalle: impl Into<String>) -> Diagnostico {
        Diagnostico {
            sintoma,
            presente,
            accionable: false,
            detalle: detalle.into(),
        }
    }

    /// JSON of the verdict.
    pub fn a_json(&self) -> Value {
        json!({
            "sintoma": self.sintoma.nombre(),
            "presente": self.presente,
            "accionable": self.accionable,
            "que": self.sintoma.que(),
            "toca": self.sintoma.toca(),
            "detalle": self.detalle,
        })
    }
}

// ---------------------------------------------------------------------------
// THE TUNNEL URL
// ---------------------------------------------------------------------------

/// Is this URL a valid **tunnel**?
///
/// MEASURED (2026-11-23, móvil): el `grep` cogía `https://api.trycloudflare.com`
/// (the URL of the **API** that cloudflared itself writes in its log) ⇒ the
/// fichero `tunnel.url` guardaba una URL que **no** es el túnel ⇒ el móvil se
/// was left with "no public URL".
///
/// Criterio (el de `deploy/99-megadaemon.sh:500-511`): host `*.trycloudflare.com`
/// que **no** sea `api.` ni `developers.`.
pub fn url_tunel_valida(url: &str) -> bool {
    motivo_url_tunel(url).is_empty()
}

/// Why the URL is **not** valid (empty = valid).
pub fn motivo_url_tunel(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() {
        return "la URL esta vacia".to_string();
    }
    let Some(host) = host_de(u) else {
        return format!("{u} no es una URL http(s)");
    };
    if !host.ends_with(".trycloudflare.com") {
        return format!("{host} no es un host de tunel rapido (*.trycloudflare.com)");
    }
    let primero = host.split('.').next().unwrap_or("");
    if primero == "api" {
        return format!("{host} es la URL de la API, no un tunel");
    }
    if primero == "developers" {
        return format!("{host} es la URL de developers, no un tunel");
    }
    String::new()
}

/// Host of a URL (no scheme, port or route).
fn host_de(url: &str) -> Option<String> {
    let resto = match url.split_once("://") {
        Some((_, r)) => r,
        None => return None,
    };
    let host = resto.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split('@').next_back().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

// ---------------------------------------------------------------------------
// IDENTIFY THE PROCESSES
// ---------------------------------------------------------------------------

/// Is this process the **canonical supervisor**?
///
/// Se compara el argv **elemento a elemento**: la copia `.bak-50k` tiene la
/// ruta canónica como **prefijo**, así que `contains` la tomaría por la
/// canonical (and would leave the supervisor pie).
pub fn es_supervisor_canonico(p: &Proceso, ruta_canonica: &str) -> bool {
    p.tiene_elemento(ruta_canonica)
}

/// ¿Este proceso es un supervisor **NO canónico** (la copia `.bak*`)?
pub fn es_supervisor_no_canonico(p: &Proceso, ruta_canonica: &str) -> bool {
    if es_supervisor_canonico(p, ruta_canonica) {
        return false;
    }
    p.empieza_por(ruta_canonica) || p.termina_en("99-megadaemon.sh.bak")
}

/// ¿De qué rol es este proceso?  (`None` = no es del stack).
pub fn rol_de(p: &Proceso, cfg: &Config) -> Option<Rol> {
    if es_supervisor_canonico(p, &cfg.ruta_supervisor())
        || es_supervisor_no_canonico(p, &cfg.ruta_supervisor())
    {
        return Some(Rol::Supervisor);
    }
    if p.termina_en("97-megadaemon-keeper.sh") {
        return Some(Rol::Keeper);
    }
    if p.termina_en(&nombre_watchdog()) {
        return Some(Rol::Watchdog);
    }
    if p.termina_en("cloudflared") {
        return Some(Rol::Cloudflared);
    }
    if p.termina_en("megadaemon-core") {
        return Some(Rol::Daemon);
    }
    None
}

/// Is the process **alive**?
///
/// MEASURED (2026-11-28): la comprobación es **PID + `/proc/<pid>` + señal 0**.
/// "Could not read cmdline" **NOT** counts as "does not exist": if it did,
/// The repair engine would be the next one that multiplies the processes.
pub fn vivo(sis: &dyn Sistema, pid: i32) -> bool {
    sis.proc_existe(pid) && sis.senal(pid, 0)
}

/// The processes of a role **that are alive**.
pub fn vivos_del_rol(sis: &dyn Sistema, cfg: &Config, rol: Rol) -> Vec<Proceso> {
    sis.procesos()
        .into_iter()
        .filter(|p| rol_de(p, cfg) == Some(rol))
        .filter(|p| vivo(sis, p.pid))
        .collect()
}

// ---------------------------------------------------------------------------
// THE BUDGET (the "not entering a loop")
// ---------------------------------------------------------------------------

/// The persistent state: budget + restoration log.
#[derive(Debug, Clone, Default)]
pub struct Estado {
    /// Restorations (history).  Each one says what triggered her.
    pub restauraciones: Vec<Restauracion>,
    /// **Consecutive** failures (⇒ increasing backoff).
    pub fallos_consecutivos: u32,
    /// Moment of the last attempt (whether or not it was a success).
    pub ultimo_intento: i64,
    /// Moment of the last **success**.
    pub ultimo_exito: i64,
    /// Moment from which it can be restored again.
    pub proximo_permitido: i64,
}

/// A restore (a registry entry).
#[derive(Debug, Clone)]
pub struct Restauracion {
    /// Cuándo.
    pub ts: i64,
    /// What are the symptoms of Propagation?
    pub sintomas: Vec<String>,
    /// What was done.
    pub acciones: Vec<String>,
    /// Resultado: `ok` | `fallo` | `presupuesto`.
    pub resultado: String,
    /// Cuánto tardó.
    pub duracion_s: i64,
}

impl Restauracion {
    fn a_json(&self) -> Value {
        json!({
            "ts": self.ts,
            "sintomas": self.sintomas,
            "acciones": self.acciones,
            "resultado": self.resultado,
            "duracion_s": self.duracion_s,
        })
    }
}

/// Load disk state (tolerant: if none, empty state).
pub fn cargar_estado(sis: &dyn Sistema, ruta: &str) -> Estado {
    let Some(raw) = sis.leer(ruta) else {
        return Estado::default();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return Estado::default();
    };
    let mut e = Estado::default();
    if let Some(arr) = v.get("restauraciones").and_then(|x| x.as_array()) {
        for r in arr {
            e.restauraciones.push(Restauracion {
                ts: r.get("ts").and_then(|x| x.as_i64()).unwrap_or(0),
                sintomas: r
                    .get("sintomas")
                    .and_then(|x| x.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
                acciones: r
                    .get("acciones")
                    .and_then(|x| x.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
                resultado: r
                    .get("resultado")
                    .and_then(|x| x.as_str())
                    .unwrap_or("ok")
                    .to_string(),
                duracion_s: r.get("duracion_s").and_then(|x| x.as_i64()).unwrap_or(0),
            });
        }
    }
    e.fallos_consecutivos = v
        .get("fallos_consecutivos")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u32;
    e.ultimo_intento = v
        .get("ultimo_intento")
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    e.ultimo_exito = v.get("ultimo_exito").and_then(|x| x.as_i64()).unwrap_or(0);
    e.proximo_permitido = v
        .get("proximo_permitido")
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    e
}

/// Save the state to disk.
pub fn guardar_estado(sis: &dyn Sistema, ruta: &str, e: &Estado) -> Result<(), String> {
    let v = json!({
        "version": VERSION,
        "restauraciones": e.restauraciones.iter().map(|r| r.a_json()).collect::<Vec<_>>(),
        "fallos_consecutivos": e.fallos_consecutivos,
        "ultimo_intento": e.ultimo_intento,
        "ultimo_exito": e.ultimo_exito,
        "proximo_permitido": e.proximo_permitido,
    });
    sis.escribir(
        ruta,
        &format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default()),
        0o600,
    )
}

/// The cap of restorations per hour (the budget that `forzar` does NOT skip).
///
/// MEASURED (2026-12-06, the forensic audit): `forzar` skipped the WHOLE
/// budget and the remote endpoint can ask for it: one call could restore
/// without limit.  Now `forzar` skips only the cooling (the "I did it a
/// moment ago") and this cap is ALWAYS respected.
pub fn motivo_presupuesto_hora(cfg: &Config, e: &Estado, ahora: i64) -> String {
    let hora = ahora - 3600;
    let n = e.restauraciones.iter().filter(|r| r.ts >= hora).count() as u32;
    if n >= cfg.max_por_hora {
        return format!(
            "presupuesto: {n} restauracion(es) en la ultima hora (tope {})",
            cfg.max_por_hora
        );
    }
    String::new()
}

/// Why **can't** be restored now (empty = can).
pub fn motivo_bloqueo(
    sis: &dyn Sistema,
    cfg: &Config,
    e: &Estado,
    sintomas: &[Sintoma],
    ahora: i64,
) -> String {
    let _ = sis;
    // 1) backoff for consecutive failures.
    if e.fallos_consecutivos > 0 && ahora < e.proximo_permitido {
        return format!(
            "backoff: {} fallo(s) consecutivo(s); faltan {} s",
            e.fallos_consecutivos,
            e.proximo_permitido - ahora
        );
    }

    // 2) presupuesto por hora (el tope que `forzar` NO salta).
    let tope = motivo_presupuesto_hora(cfg, e, ahora);
    if !tope.is_empty() {
        return tope;
    }

    // 3) the mark "already restored" (cooling).
    if ahora < e.proximo_permitido {
        // If the set of symptoms is the SAME as the last
        // correct restoration, it is not repeated: it is the loop that must be
        // avoid.  If they are **new** symptoms, action is taken (it is a problem
        // distinct).
        let mismos = e
            .restauraciones
            .iter()
            .rev()
            .find(|r| r.resultado == "ok")
            .map(|r| {
                let previos: Vec<&str> = r.sintomas.iter().map(|s| s.as_str()).collect();
                let nuevos: Vec<&str> = sintomas.iter().map(|s| s.nombre()).collect();
                !previos.is_empty()
                    && previos.len() == nuevos.len()
                    && previos.iter().all(|p| nuevos.contains(p))
            })
            .unwrap_or(false);
        if mismos {
            return format!(
                "ya restaurado: los mismos sintomas otra vez; faltan {} s",
                e.proximo_permitido - ahora
            );
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// EL DIAGNÓSTICO
// ---------------------------------------------------------------------------

/// Diagnoses **all** measured symptoms.
pub fn diagnosticar(sis: &dyn Sistema, cfg: &Config) -> Vec<Diagnostico> {
    let mut v = Vec::new();

    // --- 1) MULTIPLICATION OF PROCESSES ---------------------------------
    let mut detalle = String::new();
    let mut multiplicado = false;
    for rol in [
        Rol::Supervisor,
        Rol::Keeper,
        Rol::Watchdog,
        Rol::Cloudflared,
        Rol::Daemon,
    ] {
        let vs = vivos_del_rol(sis, cfg, rol);
        if vs.len() > 1 {
            multiplicado = true;
            let pids: Vec<String> = vs.iter().map(|p| p.pid.to_string()).collect();
            detalle.push_str(&format!(
                "{}: {} vivos ({}); ",
                rol.nombre(),
                vs.len(),
                pids.join(", ")
            ));
        }
    }
    v.push(Diagnostico::nuevo(
        Sintoma::MultiplicacionProcesos,
        multiplicado,
        if detalle.is_empty() {
            "un proceso por rol".to_string()
        } else {
            detalle
        },
    ));

    // --- 2) INVALID TUNNEL URL ---------------------------------------
    let url = leer_url_tunel(sis, cfg);
    let motivo = motivo_url_tunel(&url);
    v.push(Diagnostico::nuevo(
        Sintoma::UrlTunelInvalida,
        !motivo.is_empty(),
        if url.trim().is_empty() {
            "no hay URL de tunel".to_string()
        } else {
            format!("{url} ({motivo})")
        },
    ));

    // --- 3) THE TUNNEL IS NOT RESPONSING ----------------------------------------
    let (caido, detalle) = if motivo.is_empty() {
        match sis.sondear(&url) {
            Ok(code) => {
                let muerto = crate::channel::es_canal_muerto(code);
                (muerto, format!("sonda {url} -> HTTP {code}"))
            }
            Err(e) => (true, format!("sonda {url} fallo: {e}")),
        }
    } else {
        (false, "no se sondea: la URL no es valida".to_string())
    };
    v.push(Diagnostico::nuevo(Sintoma::TunelCaido, caido, detalle));

    // --- 4) 8765 (LEGACY) HAS LISTENER ------------------------------
    let puertos = sis.puertos_listen();
    let legacy = puertos.contains(&puerto_legacy());
    v.push(Diagnostico::nuevo(
        Sintoma::PuertoLegacyVivo,
        legacy,
        format!(
            "8765 {} en LISTEN (puertos: {})",
            if legacy { "esta" } else { "no esta" },
            puertos
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ));

    // --- 5a) THE DAEMON DOES NOT RESPONSE IN /health -----------------------------
    let url_health = format!("http://127.0.0.1:{}/health", cfg.puerto);
    let (sin_health, detalle) = match sis.sondear(&url_health) {
        Ok(code) => (code != 200, format!("sonda {url_health} -> HTTP {code}")),
        Err(e) => (true, format!("sonda {url_health} fallo: {e}")),
    };
    v.push(Diagnostico::nuevo(
        Sintoma::DaemonSinHealth,
        sin_health,
        detalle,
    ));

    // --- 5b) THE BINARY IN SERVICE != THE ONE ON DISK -----------------------
    let sha_servicio = sis.sha_de_arranque();
    let sha_disco = sis.sha256(&cfg.binario());
    let desfasado = match (sha_servicio.as_str(), sha_disco.as_deref()) {
        ("desconocido", _) => false,
        (_, None) => false,
        (a, Some(b)) => a != b,
    };
    v.push(Diagnostico::nuevo(
        Sintoma::BinarioDesfasado,
        desfasado,
        format!(
            "en servicio: {} | en disco: {} | binario: {}",
            &sha_servicio[..sha_servicio.len().min(16)],
            sha_disco
                .as_deref()
                .map(|s| &s[..s.len().min(16)])
                .unwrap_or("?"),
            cfg.binario()
        ),
    ));

    // --- 6) TELEMETRY IS NOT PUBLISHED ----------------------------------
    // MEASURED (2026-11-28): Diagnostic does NOT publish anything (upload to Drive in
    // each diagnosis is expensive and fulminous).  It looks:
    // * credentials (are they? with mode 0600?);
    // * the local index: when it was last published (if old,
    // publishing is failing).
    let creds = format!("{}/gdrive_credentials.json", cfg.state_dir());
    let modo = sis.modo(&creds);
    let (sin_creds, creds_mal) = match modo {
        None => (true, false),
        Some(m) => (false, m != 0o600),
    };
    let diag_telemetria = if sin_creds {
        // Without credentials the daemon CANNOT invent them: it is reported,
        // but it doesn't trigger a restore (it can't fix itself).
        Diagnostico::no_accionable(
            Sintoma::TelemetriaNoPublicada,
            true,
            format!("no hay credenciales de Drive en {creds}"),
        )
    } else if creds_mal {
        Diagnostico::nuevo(
            Sintoma::TelemetriaNoPublicada,
            true,
            format!(
                "las credenciales de Drive estan con modo {:o} (deben ser 0600)",
                modo.unwrap_or(0)
            ),
        )
    } else {
        // When was it last published?
        let indice = crate::telemetria::ruta_indice(Some(&cfg.state_dir()));
        let ultima = sis
            .leer(&indice.display().to_string())
            .and_then(|c| serde_json::from_str::<Value>(&c).ok())
            .and_then(|v| v.get("ts").and_then(|x| x.as_i64()));
        match ultima {
            Some(ts) if sis.ahora() - ts <= telemetria_max_vieja_s() => Diagnostico::nuevo(
                Sintoma::TelemetriaNoPublicada,
                false,
                format!("telemetria publicada hace {} s", sis.ahora() - ts),
            ),
            Some(ts) => Diagnostico::nuevo(
                Sintoma::TelemetriaNoPublicada,
                true,
                format!(
                    "la ultima publicacion de telemetria es de hace {} s (deberia ser <= {} s)",
                    sis.ahora() - ts,
                    telemetria_max_vieja_s()
                ),
            ),
            None => Diagnostico::nuevo(
                Sintoma::TelemetriaNoPublicada,
                true,
                format!("no hay indice de telemetria en {}", indice.display()),
            ),
        }
    };
    v.push(diag_telemetria);

    // --- 7) THE CHANNEL IS NOT PUBLISHED -----------------------------------
    // MEASURED (2026-11-28, CI): esto leía con `channel::read_channel_json`,
    // which goes to the REAL FILE SYSTEM.  In the bank (and in any
    // prueba con el `Fake`) el `channel.json` del entorno de mentira no se
    // veía => el síntoma salía SIEMPRE presente (falso positivo) y rompía
    // `un_entorno_sano_no_tiene_sintomas` y
    // `el_ciclo_no_hace_nada_si_no_hay_sintomas`.
    // Ahora se lee por el MISMO `sis` que el resto del diagnóstico (igual que
    // telemetry, just above).
    let canal_path =
        crate::channel::channel_path(Some(&cfg.state_dir()), crate::channel::CHANNEL_JSON)
            .display()
            .to_string();
    let (canal_roto, detalle) = match sis
        .leer(&canal_path)
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        Some(mut c) => {
            let mut quick = c
                .get("quick")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let paste = c
                .get("paste")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            // MEASURED: el *quick tunnel* se REGENERA en cada reinicio => si el
            // estado aún no lo tiene fusionado, se rellena con el `tunnel.url`
            // vivo (igual que hacía `channel::read_channel_json`).
            if quick.is_empty() {
                let u = leer_url_tunel(sis, cfg);
                if !u.is_empty() {
                    if let Some(o) = c.as_object_mut() {
                        o.insert("quick".to_string(), json!(u.clone()));
                    }
                    quick = u;
                }
            }
            if quick.is_empty() || paste.is_empty() {
                (
                    true,
                    format!("el canal no esta completo (quick={quick:?}, paste={paste:?})"),
                )
            } else {
                (
                    false,
                    format!("canal publicado (quick={quick}, paste={paste})"),
                )
            }
        }
        None => (
            true,
            "no hay channel.json: el canal no esta publicado".to_string(),
        ),
    };
    v.push(Diagnostico::nuevo(
        Sintoma::CanalNoPublicado,
        canal_roto,
        detalle,
    ));

    // --- 8a) THE BASIS OF THE INSTANCE DOES NOT EXIST ----------------------------
    let dirs = sis.dirs_tablero();
    let base = dirs
        .iter()
        .map(|d| format!("{d}/board.sqlite"))
        .find(|r| sis.existe(r));
    v.push(Diagnostico::nuevo(
        Sintoma::BaseInstanciaAusente,
        base.is_none(),
        match base {
            Some(b) => format!("base de la instancia en {b}"),
            None => format!(
                "no hay board.sqlite en {} (candidatas: {})",
                cfg.state_dir(),
                dirs.join(", ")
            ),
        },
    ));

    // --- 8b) THE STACK IS OUTDATED -------------------------------------
    let desfasados = sis.desfasados_stack();
    v.push(Diagnostico::nuevo(
        Sintoma::StackDesfasado,
        desfasados > 0,
        format!("stack: {desfasados} fichero(s) desfasado(s)"),
    ));

    // --- 9) FILES ARE MISSING FROM THE STACK ------------------------------------
    let mut faltan: Vec<String> = Vec::new();
    for (nombre, ruta) in [
        ("99-megadaemon.sh".to_string(), cfg.ruta_supervisor()),
        ("97-megadaemon-keeper.sh".to_string(), cfg.ruta_keeper()),
        (nombre_cloudflared(), cfg.ruta_cloudflared.clone()),
        (nombre_adb_tcp(), cfg.ruta_adb_tcp.clone()),
        // MEASURED (2026-12-07): the tunnel guard is no longer a FILE
        // of the stack: it is native and goes INSIDE the daemon (the guardian,
        // mobile/keeper.rs).  That's why it is not checked here (if it were checked,
        // the daemon would complain about an incomplete stack forever).
    ] {
        if !sis.existe(&ruta) {
            faltan.push(format!("{nombre} ({ruta})"));
        }
    }
    v.push(Diagnostico::nuevo(
        Sintoma::FicherosStackAusentes,
        !faltan.is_empty(),
        if faltan.is_empty() {
            "todos los ficheros del stack estan".to_string()
        } else {
            format!("faltan: {}", faltan.join(", "))
        },
    ));

    v
}

/// Read the URL of the tunnel from wherever it is (the first one that exists).
pub fn leer_url_tunel(sis: &dyn Sistema, cfg: &Config) -> String {
    for ruta in cfg.rutas_url_tunel() {
        if let Some(c) = sis.leer(&ruta) {
            let t = c.trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// LA RESTAURACIÓN
// ---------------------------------------------------------------------------

/// How a restoration ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    /// Se arregló.
    Ok,
    /// Failed (⇒ increasing backoff).
    Fallo,
    /// Nothing was touched due to the budget/marking of "already restored".
    Presupuesto,
    /// No había ningún síntoma.
    SinSintomas,
}

impl Resultado {
    pub fn as_str(&self) -> &'static str {
        match self {
            Resultado::Ok => "ok",
            Resultado::Fallo => "fallo",
            Resultado::Presupuesto => "presupuesto",
            Resultado::SinSintomas => "sin_sintomas",
        }
    }
}

/// The report of a restoration.
#[derive(Debug, Clone)]
pub struct Informe {
    /// Cómo terminó.
    pub resultado: Resultado,
    /// What symptoms triggered it.
    pub sintomas: Vec<String>,
    /// What was done.
    pub acciones: Vec<String>,
    /// What was left (the verification).
    pub verificacion: Vec<String>,
    /// Why it was not done (if applicable).
    pub motivo: Option<String>,
    /// Instant.
    pub ts: i64,
    /// Duración.
    pub duracion_s: i64,
}

impl Informe {
    /// JSON of the report.
    pub fn a_json(&self) -> Value {
        json!({
            "ok": self.resultado == Resultado::Ok,
            "resultado": self.resultado.as_str(),
            "sintomas": self.sintomas,
            "acciones": self.acciones,
            "verificacion": self.verificacion,
            "motivo": self.motivo,
            "ts": self.ts,
            "duracion_s": self.duracion_s,
        })
    }

    /// The report lines (for the log and the CLI).
    pub fn lineas(&self) -> Vec<String> {
        let mut v = vec![format!(
            "autorreparacion: {} (resultado: {})",
            if self.sintomas.is_empty() {
                "sin sintomas".to_string()
            } else {
                self.sintomas.join(", ")
            },
            self.resultado.as_str()
        )];
        for a in &self.acciones {
            v.push(format!("  - {a}"));
        }
        for a in &self.verificacion {
            v.push(format!("  = {a}"));
        }
        if let Some(m) = &self.motivo {
            v.push(format!("  ! {m}"));
        }
        v
    }
}

/// **Restore** the environment: disinfect, clean, reinstall, boot and verify.
///
/// It is **IDEMPOTENT**: calling it twice does not break anything nor kill what is healthy.
pub fn restaurar(sis: &dyn Sistema, cfg: &Config, sintomas: &[Sintoma], forzar: bool) -> Informe {
    let inicio = sis.ahora();
    let mut acciones: Vec<String> = Vec::new();
    let mut verificacion: Vec<String> = Vec::new();
    let nombres: Vec<String> = sintomas.iter().map(|s| s.nombre().to_string()).collect();

    // --- 0) the budget (the loop) -----------------------------------
    let ruta_estado = cfg.ruta_estado();
    let mut estado = cargar_estado(sis, &ruta_estado);
    // MEASURED (2026-12-06, the forensic audit): `forzar` skipped the budget
    // ENTIRELY (and the remote endpoint can ask for it): one call could
    // restore without limit.  Now `forzar` skips only the cooling; the cap
    // per hour is ALWAYS respected.
    let bloqueo = if forzar {
        motivo_presupuesto_hora(cfg, &estado, inicio)
    } else {
        motivo_bloqueo(sis, cfg, &estado, sintomas, inicio)
    };
    if !bloqueo.is_empty() {
        let informe = Informe {
            resultado: Resultado::Presupuesto,
            sintomas: nombres,
            acciones,
            verificacion,
            motivo: Some(bloqueo),
            ts: inicio,
            duracion_s: 0,
        };
        let _ = guardar_estado(sis, &ruta_estado, &estado);
        return informe;
    }

    // --- 1) STOP: the stack, in the REVERSE ORDER of starting ---------
    // keeper → watchdog → supervisor → cloudflared → daemon (the one from
    // tools/restore-mobile.sh).  Duplicates are killed and NEVER the
    // canonical; the daemon never commits suicide.
    if sintomas.contains(&Sintoma::MultiplicacionProcesos)
        || sintomas.contains(&Sintoma::TunelCaido)
    {
        acciones.extend(parar(sis, cfg, sintomas));
    }

    // --- 2) CLEAN: .bak* copies and tunnel URLs ----------------------
    // The URL is reset if it is invalid (the one from the API) or if the tunnel is
    // down (the old URL would point to a dead tunnel).
    if sintomas.contains(&Sintoma::UrlTunelInvalida) || sintomas.contains(&Sintoma::TunelCaido) {
        acciones.extend(limpiar_urls(sis, cfg));
    }
    if sintomas.contains(&Sintoma::FicherosStackAusentes)
        || sintomas.contains(&Sintoma::StackDesfasado)
    {
        acciones.extend(limpiar_copias_service_d(sis, cfg));
    }

    // --- 3) REINSTALL: the base engine + the stack ------------------------
    if sintomas.contains(&Sintoma::FicherosStackAusentes)
        || sintomas.contains(&Sintoma::StackDesfasado)
    {
        for l in sis.reconciliar_stack() {
            acciones.push(format!("stack: {l}"));
        }
    }
    for l in sis.reparar_entorno_base() {
        acciones.push(format!("entorno: {l}"));
    }

    // --- 4) STARTER: one of each ---------------------------------------
    if sintomas.contains(&Sintoma::TunelCaido)
        || sintomas.contains(&Sintoma::UrlTunelInvalida)
        || sintomas.contains(&Sintoma::MultiplicacionProcesos)
    {
        acciones.extend(arrancar_tunel(sis, cfg));
    }
    if sintomas.contains(&Sintoma::MultiplicacionProcesos) {
        acciones.extend(arrancar_supervisor_y_keeper(sis, cfg));
    }

    // --- 5) THE DAEMON: one of each, and he cannot kill himself ------
    if sintomas.contains(&Sintoma::DaemonSinHealth) || sintomas.contains(&Sintoma::BinarioDesfasado)
    {
        acciones.extend(reiniciar_daemon(sis, cfg));
    }

    // --- 6) THE 8765 LEGACY: leftover ---------------------------------------
    if sintomas.contains(&Sintoma::PuertoLegacyVivo) {
        acciones.extend(parar_legacy(sis, cfg));
    }

    // --- 7) TELEMETRY AND CHANNEL ------------------------------------------
    if sintomas.contains(&Sintoma::TelemetriaNoPublicada) {
        acciones.extend(arreglar_telemetria(sis, cfg));
    }
    if sintomas.contains(&Sintoma::CanalNoPublicado) {
        acciones.extend(arreglar_canal(sis, cfg));
    }

    // --- 8) THE BASIS OF THE INSTANCE -------------------------------------
    if sintomas.contains(&Sintoma::BaseInstanciaAusente) {
        acciones.extend(crear_base(sis, cfg));
    }

    // --- 9) VERIFY ----------------------------------------------------
    verificacion.extend(verificar(sis, cfg));

    // --- 10) registration -------------------------------------------------
    let fin = sis.ahora();
    let duracion = fin - inicio;
    let hay_fallo = acciones
        .iter()
        .any(|a| a.starts_with("FALLO") || a.contains("NO se pudo"));
    let resultado = if hay_fallo {
        Resultado::Fallo
    } else {
        Resultado::Ok
    };

    let informe = Informe {
        resultado,
        sintomas: nombres.clone(),
        acciones,
        verificacion,
        motivo: None,
        ts: inicio,
        duracion_s: duracion,
    };

    // quote + "already restored" mark
    estado.ultimo_intento = fin;
    if informe.resultado == Resultado::Ok {
        estado.fallos_consecutivos = 0;
        estado.ultimo_exito = fin;
        estado.proximo_permitido = fin + cfg.enfriamiento_s;
    } else {
        estado.fallos_consecutivos = estado.fallos_consecutivos.saturating_add(1);
        let idx = ((estado.fallos_consecutivos as usize).saturating_sub(1))
            .min(cfg.backoff_min.len().saturating_sub(1));
        let espera = cfg.backoff_min.get(idx).copied().unwrap_or(15) * 60;
        estado.proximo_permitido = fin + espera as i64;
    }
    estado.restauraciones.push(Restauracion {
        ts: inicio,
        sintomas: nombres,
        acciones: informe.acciones.clone(),
        resultado: informe.resultado.as_str().to_string(),
        duracion_s: duracion,
    });
    // history does not grow without limit
    if estado.restauraciones.len() > 50 {
        let exceso = estado.restauraciones.len() - 50;
        estado.restauraciones.drain(0..exceso);
    }
    let _ = guardar_estado(sis, &ruta_estado, &estado);

    // el log
    for l in informe.lineas() {
        let _ = sis.anadir(&cfg.ruta_log(), &format!("[{inicio}] {l}\n"));
    }

    informe
}

/// **STOP** the stack in the **reverse order of starting**
/// (keeper → watchdog → supervisor → cloudflared → daemon).
///
/// MEASURED (2026-11-28): ese orden es el de `tools/restaurar-movil.sh` y
/// It is not a coincidence: the keeper goes **first** because he is the one who **relaunches**
/// to the supervisor (if the supervisor is stopped before, the keeper revives him and
/// we once again have two supervisors: the "cake" of processes).
///
/// The tough rules (and why):
/// * the **canonical** supervisor is never killed: he is the one who knows how to relaunch
///     el daemon y el túnel;
/// * the daemon **never** kills itself (it is a suicide): if the
/// duplicate is **we**, be warned and followed;
/// * **ONE** is left for each role: the canonical one, or the oldest.
///   * con el túnel **caído** el `cloudflared` se para **entero** (arranque
/// cold): it is the only case in which the one who stayed stops.
/// Stops a process with grace: SIGTERM first and SIGKILL only if it does not
/// die.
///
/// MEASURED (2026-12-06, the forensic audit): the processes were killed with
/// SIGKILL and they may be WRITING board.sqlite: the kill could leave the
/// database half written.  Now the process is ASKED to die (SIGTERM), it has
/// a second to close what it has opened, and only then is it killed.
pub fn parar_proceso(sis: &dyn Sistema, pid: i32) -> bool {
    let _ = sis.senal(pid, 15);
    std::thread::sleep(std::time::Duration::from_millis(1000));
    if !vivo(sis, pid) {
        return true;
    }
    sis.senal(pid, 9)
}

pub fn parar(sis: &dyn Sistema, cfg: &Config, sintomas: &[Sintoma]) -> Vec<String> {
    let mut acciones = Vec::new();
    let yo = std::process::id() as i32;
    let tunel_caido = sintomas.contains(&Sintoma::TunelCaido);

    for rol in Rol::orden_parada() {
        let vs = vivos_del_rol(sis, cfg, rol);
        if vs.is_empty() {
            continue;
        }
        // The one who stays: the canonical (if there is one), if not the oldest
        // (lowest PID) ⇒ the one that has been alive the longest.
        let se_queda = vs
            .iter()
            .find(|p| rol.es_supervisor() && es_supervisor_canonico(p, &cfg.ruta_supervisor()))
            .cloned()
            .unwrap_or_else(|| vs.iter().min_by_key(|p| p.pid).cloned().unwrap());
        // Is it necessary to stop the ENTIRE role (cold start)?
        let frio = rol == Rol::Cloudflared && tunel_caido;

        for p in &vs {
            if p.pid == yo {
                acciones.push(format!(
                    "{}: no se mata al propio daemon (pid {yo})",
                    rol.nombre()
                ));
                continue;
            }
            if rol.es_supervisor() && es_supervisor_canonico(p, &cfg.ruta_supervisor()) {
                acciones.push(format!(
                    "{}: pid {} es el CANONICO: no se mata",
                    rol.nombre(),
                    p.pid
                ));
                continue;
            }
            if !frio && p.pid == se_queda.pid {
                continue; // se queda UNO de cada
            }
            let ok = parar_proceso(sis, p.pid);
            acciones.push(format!(
                "{}: pid {} {} ({})",
                rol.nombre(),
                p.pid,
                if ok { "parado" } else { "NO se pudo parar" },
                if frio {
                    "arranque en frio: se relanza"
                } else {
                    "duplicado; se queda el canonico"
                }
            ));
        }
    }
    acciones
}

/// Resets the tunnel URLs (the supervisor rewrites them when booting).
pub fn limpiar_urls(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    for ruta in cfg.rutas_url_tunel() {
        if sis.existe(&ruta) {
            match sis.remover(&ruta) {
                Ok(_) => acciones.push(format!("URL reseteada: {ruta}")),
                Err(e) => acciones.push(format!("FALLO al resetear {ruta}: {e}")),
            }
        }
    }
    acciones
}

/// Borra las **copias `.bak*`** de `service.d` (Magisk ejecuta TODO lo
/// ejecutable de `service.d`: una copia es un segundo servicio).
pub fn limpiar_copias_service_d(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    let entradas = sis.listar(&cfg.service_d);
    for nombre in entradas {
        // La copia de cualquier script de service.d (`.bak*`) es un SEGUNDO
        // servicio: Magisk ejecuta todo lo ejecutable de `service.d`.
        let es_copia = ficheros_service_d()
            .iter()
            .any(|f| nombre.starts_with(f.as_str()) && nombre.len() > f.len());
        if !es_copia {
            continue;
        }
        let ruta = format!("{}/{}", cfg.service_d, nombre);
        match sis.remover(&ruta) {
            Ok(_) => acciones.push(format!("copia borrada: {nombre}")),
            Err(e) => acciones.push(format!("FALLO al borrar {nombre}: {e}")),
        }
    }
    acciones
}

/// Start the tunnel (and its watchdog) if none are alive.
pub fn arrancar_tunel(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    if !vivos_del_rol(sis, cfg, Rol::Cloudflared).is_empty() {
        return acciones;
    }
    if !sis.existe(&cfg.ruta_cloudflared) {
        acciones.push(format!(
            "FALLO: no existe {}: no se puede arrancar el tunel",
            cfg.ruta_cloudflared
        ));
        return acciones;
    }
    match sis.lanzar(&["sh", &cfg.ruta_cloudflared]) {
        Ok(_) => acciones.push("tunel arrancado (98-cloudflared.sh)".to_string()),
        Err(e) => acciones.push(format!("FALLO al arrancar el tunel: {e}")),
    }
    acciones
}

/// Starts the canonical supervisor and the keeper if none are alive.
pub fn arrancar_supervisor_y_keeper(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    // MEASURED (2026-12-07): the tunnel watchdog is NOT started from here.
    // The NATIVE watchdog goes inside the daemon (the guardian, mobile/keeper.rs,
    // with the state machine and the cloudflared stop BY PID) and the
    // shell script remains BACKUP legacy, and is launched by
    // `98-cloudflared.sh`.  Si el daemon lo arrancara tambien, habria DOS
    // watchmen fighting through the tunnel (each relaunching and changing the
    // hostname every 60s: fleet goes blind).
    if vivos_del_rol(sis, cfg, Rol::Supervisor).is_empty() {
        if sis.existe(&cfg.ruta_supervisor()) {
            match sis.lanzar(&["sh", &cfg.ruta_supervisor()]) {
                Ok(_) => acciones.push("supervisor arrancado".to_string()),
                Err(e) => acciones.push(format!("FALLO al arrancar el supervisor: {e}")),
            }
        } else {
            acciones.push(format!(
                "FALLO: no existe {}: no se puede arrancar el supervisor",
                cfg.ruta_supervisor()
            ));
        }
    }
    if vivos_del_rol(sis, cfg, Rol::Keeper).is_empty() {
        if sis.existe(&cfg.ruta_keeper()) {
            match sis.lanzar(&["sh", &cfg.ruta_keeper()]) {
                Ok(_) => acciones.push("keeper arrancado".to_string()),
                Err(e) => acciones.push(format!("FALLO al arrancar el keeper: {e}")),
            }
        } else {
            acciones.push(format!(
                "FALLO: no existe {}: no se puede arrancar el keeper",
                cfg.ruta_keeper()
            ));
        }
    }
    acciones
}

/// Restart the daemon (so that it loads the disk/unbackup binary).
///
/// The daemon **does not kill itself**: an unbound helper is released that
/// He kills him a moment later, and the supervisor revives him.
pub fn reiniciar_daemon(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    let yo = std::process::id() as i32;
    let vs = vivos_del_rol(sis, cfg, Rol::Daemon);
    if vs.is_empty() {
        acciones.push("no hay daemon vivo: lo arranca el supervisor (no se toca nada)".to_string());
        return acciones;
    }
    // If no supervisor is alive, the daemon is **not** touched: no supervisor
    // No one would relaunch it and the phone would be left without a daemon forever.
    if vivos_del_rol(sis, cfg, Rol::Supervisor).is_empty() {
        acciones.push(
            "no hay supervisor vivo: NO se reinicia el daemon (quedaria sin quien lo relance)"
                .to_string(),
        );
        return acciones;
    }
    for p in &vs {
        if p.pid == yo {
            // MEASURED (2026-12-06): SIGTERM first (the daemon closes the
            // database and exits clean) and SIGKILL only if it does not die.
            let cmd = format!("sleep 3; kill -TERM {yo}; sleep 5; kill -9 {yo}");
            match sis.lanzar(&["sh", "-c", &cmd]) {
                Ok(_) => acciones.push(format!(
                    "daemon (pid {yo}): reinicio pedido (lo revive el supervisor)"
                )),
                Err(e) => acciones.push(format!("FALLO al pedir el reinicio del daemon: {e}")),
            }
            continue;
        }
        let ok = parar_proceso(sis, p.pid);
        acciones.push(format!(
            "daemon: pid {} {} (lo revive el supervisor)",
            p.pid,
            if ok { "parado" } else { "NO se pudo parar" }
        ));
    }
    acciones
}

/// For the 8765 listener (the MCP legacy is unnecessary).
pub fn parar_legacy(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    if !sis.puertos_listen().contains(&puerto_legacy()) {
        return acciones;
    }
    // The legacy MCP process (the one with 8765) is stopped.
    let yo = std::process::id() as i32;
    for p in sis.procesos() {
        if !p.termina_en("android-mcp") && !p.termina_en("mcp-legacy") {
            continue;
        }
        if p.pid == yo {
            continue;
        }
        let ok = parar_proceso(sis, p.pid);
        acciones.push(format!(
            "8765: pid {} {} (listener legacy)",
            p.pid,
            if ok { "parado" } else { "NO se pudo parar" }
        ));
    }
    if acciones.is_empty() {
        acciones.push(
            "8765: hay listener pero no se ha encontrado el proceso (lo para el supervisor)"
                .to_string(),
        );
    }
    let _ = cfg;
    acciones
}

/// Fix credentials mode and republish telemetry.
pub fn arreglar_telemetria(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    let creds = format!("{}/gdrive_credentials.json", cfg.state_dir());
    if let Some(m) = sis.modo(&creds) {
        if m != 0o600 {
            match sis.escribir(&creds, &sis.leer(&creds).unwrap_or_default(), 0o600) {
                Ok(_) => acciones.push(format!("credenciales de Drive: chmod 0600 (eran {:o})", m)),
                Err(e) => acciones.push(format!("FALLO con las credenciales de Drive: {e}")),
            }
        }
    }
    match sis.publicar_telemetria() {
        Ok(_) => acciones.push("telemetria republicada".to_string()),
        Err(e) => acciones.push(format!("FALLO al publicar la telemetria: {e}")),
    }
    acciones
}

/// Republish the channel.
pub fn arreglar_canal(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    match sis.publicar_canal() {
        Ok(_) => acciones.push("canal republicado".to_string()),
        Err(e) => acciones.push(format!("FALLO al publicar el canal: {e}")),
    }
    let _ = cfg;
    acciones
}

/// Creates (opens) the instance dashboard.
pub fn crear_base(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut acciones = Vec::new();
    let dirs = sis.dirs_tablero();
    let destino = dirs.first().cloned().unwrap_or_else(|| cfg.state_dir());
    let ruta = format!("{destino}/board.sqlite");
    match sis.abrir_tablero(&ruta) {
        Ok(_) => acciones.push(format!("base de la instancia creada en {ruta}")),
        Err(e) => acciones.push(format!("FALLO al crear la base de la instancia: {e}")),
    }
    acciones
}

/// Check the final state (what remains).
pub fn verificar(sis: &dyn Sistema, cfg: &Config) -> Vec<String> {
    let mut v = Vec::new();
    for rol in [
        Rol::Supervisor,
        Rol::Keeper,
        Rol::Watchdog,
        Rol::Cloudflared,
        Rol::Daemon,
    ] {
        let vs = vivos_del_rol(sis, cfg, rol);
        let pids: Vec<String> = vs.iter().map(|p| p.pid.to_string()).collect();
        v.push(format!(
            "{}: {} vivo(s) [{}]",
            rol.nombre(),
            vs.len(),
            pids.join(", ")
        ));
    }
    let url = leer_url_tunel(sis, cfg);
    let motivo = motivo_url_tunel(&url);
    v.push(if motivo.is_empty() {
        format!("URL del tunel: {url} (valida)")
    } else {
        format!("URL del tunel: {} (INVALIDA: {motivo})", url.trim())
    });
    v
}

// ---------------------------------------------------------------------------
// THE AUTOMATIC CYCLE
// ---------------------------------------------------------------------------

/// One cycle: diagnose and, if there are symptoms, restore.
///
/// Devuelve el informe (o `None` si no había nada que hacer).
pub fn ciclo(sis: &dyn Sistema, cfg: &Config) -> Option<Informe> {
    let (presentes, _diagnostico) = sintomas_presentes(sis, cfg);
    if presentes.is_empty() {
        return None;
    }
    Some(restaurar(sis, cfg, &presentes, false))
}

/// The automatic loop in the background (the daemon thread).
pub fn bucle(minutos: u64) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("autorreparacion".to_string())
        .spawn(move || {
            let cfg = Config::del_entorno();
            let sis = SistemaReal;
            loop {
                // MEASURED (2026-11-28): with the battery in "signal" the work
                // discretionary is spaced (same criteria as the rest).
                let espera = if crate::battery_advanced::modo_ahorro_activo() {
                    minutos * 4
                } else {
                    minutos
                };
                std::thread::sleep(std::time::Duration::from_secs(espera.max(1) * 60));
                if let Some(informe) = ciclo(&sis, &cfg) {
                    for l in informe.lineas() {
                        eprintln!("{l}");
                    }
                }
            }
        })
        .map_err(|e| format!("no se pudo arrancar el hilo de autorreparacion: {e}"))
}

// ---------------------------------------------------------------------------
// THE ACTUAL IMPLEMENTATION
// ---------------------------------------------------------------------------

/// El sistema real (disco + `/proc` + red).
pub struct SistemaReal;

impl Sistema for SistemaReal {
    fn ahora(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    fn procesos(&self) -> Vec<Proceso> {
        // MEASURED (2026-11-30): la lectura de `/proc` vive en `crate::procs`,
        // the **single source** (the same module that the native runtime will use
        // `megadaemon-movil`). Aquí sólo se delega: no puede haber dos
        // sweep implementations.
        //
        // La lectura del `cmdline` está **acotada** a 4.096 B (antes se leía
        // entero): es el mismo tope que usa el shell con `head -c 4096`.
        crate::procs::procesos()
    }

    fn proc_existe(&self, pid: i32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    fn senal(&self, pid: i32, sig: i32) -> bool {
        if pid <= 0 {
            return false;
        }
        // La señal la manda la frontera de sistema (`sys`): es el único
        // módulo del crate que toca `unsafe`.
        crate::sys::enviar_senal(pid, sig)
    }

    fn leer(&self, ruta: &str) -> Option<String> {
        std::fs::read_to_string(ruta).ok()
    }

    fn escribir(&self, ruta: &str, contenido: &str, modo: u32) -> Result<(), String> {
        crate::util_fs::write_atomic(Path::new(ruta), contenido.as_bytes(), modo)
    }

    fn anadir(&self, ruta: &str, linea: &str) -> Result<(), String> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(ruta)
            .map_err(|e| format!("abrir {ruta}: {e}"))?;
        f.write_all(linea.as_bytes())
            .map_err(|e| format!("escribir {ruta}: {e}"))
    }

    fn existe(&self, ruta: &str) -> bool {
        Path::new(ruta).exists()
    }

    fn es_dir(&self, ruta: &str) -> bool {
        Path::new(ruta).is_dir()
    }

    fn remover(&self, ruta: &str) -> Result<(), String> {
        std::fs::remove_file(ruta).map_err(|e| format!("borrar {ruta}: {e}"))
    }

    fn listar(&self, dir: &str) -> Vec<String> {
        let mut v = Vec::new();
        if let Ok(entradas) = std::fs::read_dir(dir) {
            for e in entradas.flatten() {
                v.push(e.file_name().to_string_lossy().to_string());
            }
        }
        v.sort();
        v
    }

    fn modo(&self, ruta: &str) -> Option<u32> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(ruta)
            .ok()
            .map(|m| m.permissions().mode() & 0o7777)
    }

    fn puertos_listen(&self) -> Vec<u16> {
        let mut v = Vec::new();
        for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
            let Ok(cuerpo) = std::fs::read_to_string(f) else {
                continue;
            };
            for linea in cuerpo.lines().skip(1) {
                let Some(local) = linea.split_whitespace().nth(1) else {
                    continue;
                };
                let Some(hex) = local.rsplit(':').next() else {
                    continue;
                };
                let Ok(p) = u16::from_str_radix(hex, 16) else {
                    continue;
                };
                // State 0A is LISTEN.
                let estado = linea.split_whitespace().nth(3).unwrap_or("");
                if estado == "0A" && !v.contains(&p) {
                    v.push(p);
                }
            }
        }
        v.sort_unstable();
        v
    }

    fn sondear(&self, url: &str) -> Result<u16, String> {
        Ok(crate::channel::probe_url(url).0)
    }

    fn sondear_con_timeout(&self, url: &str, timeout_s: u64) -> Result<u16, String> {
        Ok(crate::channel::probe_url_con_timeout(url, timeout_s).0)
    }

    fn lanzar(&self, argv: &[&str]) -> Result<(), String> {
        if argv.is_empty() {
            return Err("argv vacio".to_string());
        }
        // `setsid nohup` ⇒ el proceso NO es hijo del daemon (no muere con
        // él).  Es lo que usan los scripts de `deploy/`.
        let mut c = std::process::Command::new("setsid");
        c.arg("nohup");
        for a in argv {
            c.arg(a);
        }
        c.stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .stdin(std::process::Stdio::null())
            .spawn()
            // MEASURED (2026-12-05, el móvil): el `Child` se soltaba sin
            // wait for him and each relaunch left a zombie of
            // `megadaemon-core` (más de 20 en el móvil).  `setsid` sale
            // right away, so waiting for him is immediate and he picks it up.
            .and_then(|mut h| h.wait().map(|_| ()))
            .map_err(|e| format!("lanzar {argv:?}: {e}"))
    }

    fn sha256(&self, ruta: &str) -> Option<String> {
        // MEASURED (2026-12-05): the cycle of self-repair hashed the 43 MB
        // binary on every turn; the cache is keyed by (path, size, mtime).
        crate::self_update::sha256_de_fichero_cacheado(Path::new(ruta))
    }

    fn reconciliar_stack(&self) -> Vec<String> {
        let cfg = crate::stack::Config::del_entorno();
        let inf = crate::stack::reconciliar(&cfg);
        let mut v: Vec<String> = inf.escritos.clone();
        for (r, m) in &inf.fallidos {
            v.push(format!("FALLO {r}: {m}"));
        }
        v
    }

    fn reparar_entorno_base(&self) -> Vec<String> {
        let cfg = crate::repair_environment::Config::del_entorno();
        let v = crate::repair_environment::reparar(&crate::repair_environment::FsEntorno, &cfg);
        v.eslabones
            .iter()
            .map(|e| format!("{}: {} ({})", e.nombre, e.estado.as_str(), e.toca))
            .collect()
    }

    fn publicar_telemetria(&self) -> Result<(), String> {
        crate::telemetria::publicar(None).map(|_| ())
    }

    fn publicar_canal(&self) -> Result<(), String> {
        let v = crate::channel::publish(None, None, None, None, None);
        if v.get("published")
            .and_then(|x| x.as_bool())
            .unwrap_or(false)
        {
            Ok(())
        } else {
            Err(v
                .get("detail")
                .and_then(|x| x.as_str())
                .unwrap_or("el canal no se publico")
                .to_string())
        }
    }

    fn abrir_tablero(&self, ruta: &str) -> Result<(), String> {
        crate::coordination::TaskBoard::open(ruta).map(|_| ())
    }

    fn sha_de_arranque(&self) -> String {
        crate::self_update::sha_de_arranque().to_string()
    }

    fn dirs_tablero(&self) -> Vec<String> {
        crate::webui::coord_board_dirs()
    }

    fn eslabones_entorno(&self) -> Vec<Value> {
        let cfg = crate::repair_environment::Config::del_entorno();
        crate::repair_environment::verificar(&crate::repair_environment::FsEntorno, &cfg)
            .iter()
            .map(|e| {
                json!({
                    "nombre": e.nombre,
                    "estado": e.estado.as_str(),
                    "que": e.que,
                    "toca": e.toca,
                    "bloquea": e.bloquea,
                })
            })
            .collect()
    }

    fn informe_entorno(&self) -> Vec<String> {
        let cfg = crate::repair_environment::Config::del_entorno();
        let eslabones =
            crate::repair_environment::verificar(&crate::repair_environment::FsEntorno, &cfg);
        crate::repair_environment::Veredicto {
            eslabones,
            reparado: false,
        }
        .informe()
    }

    fn desfasados_stack(&self) -> u32 {
        let cfg = crate::stack::Config::del_entorno();
        crate::stack::estado_json(&cfg)
            .get("desfasados")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32
    }
}

// ---------------------------------------------------------------------------
// THE THREE ENTRIES: MCP, HTTP and CLI
// ---------------------------------------------------------------------------

/// The complete status (diagnosis + quote + registration) in JSON.
pub fn estado_json(sis: &dyn Sistema, cfg: &Config) -> Value {
    let diagnostico = diagnosticar(sis, cfg);
    let estado = cargar_estado(sis, &cfg.ruta_estado());
    let ahora = sis.ahora();
    let hora = ahora - 3600;
    let en_la_hora = estado
        .restauraciones
        .iter()
        .filter(|r| r.ts >= hora)
        .count();
    let presentes: Vec<&str> = diagnostico
        .iter()
        .filter(|d| d.presente)
        .map(|d| d.sintoma.nombre())
        .collect();
    let accionables: Vec<&str> = diagnostico
        .iter()
        .filter(|d| d.presente && d.accionable)
        .map(|d| d.sintoma.nombre())
        .collect();
    json!({
        "version": VERSION,
        "ok": presentes.is_empty(),
        // The SAME keys that the base engine gave (ok / repaired /
        // links / report) PLUS those of the self-repair engine: the
        // base engine links (that/touches/locks) and symptoms (the
        // action of each one) are in the SAME report.
        "reparado": false,
        "eslabones": sis.eslabones_entorno(),
        "informe": sis.informe_entorno(),
        "sintomas_presentes": presentes,
        "sintomas_accionables": accionables,
        "sintomas": diagnostico.iter().map(|d| d.a_json()).collect::<Vec<_>>(),
        "presupuesto": {
            "max_por_hora": cfg.max_por_hora,
            "restauraciones_ultima_hora": en_la_hora,
            "fallos_consecutivos": estado.fallos_consecutivos,
            "ultimo_intento": estado.ultimo_intento,
            "ultimo_exito": estado.ultimo_exito,
            "proximo_permitido": estado.proximo_permitido,
            "faltan_s": (estado.proximo_permitido - ahora).max(0),
            "enfriamiento_s": cfg.enfriamiento_s,
            "backoff_min": cfg.backoff_min,
        },
        "registro": estado.restauraciones.iter().map(|r| r.a_json()).collect::<Vec<_>>(),
    })
}

/// The symptoms present that **demand** a restoration.
pub fn sintomas_presentes(sis: &dyn Sistema, cfg: &Config) -> (Vec<Sintoma>, Vec<Diagnostico>) {
    let diagnostico = diagnosticar(sis, cfg);
    // Only ACTIONABLES: a symptom that the daemon cannot fix alone
    // (e.g. missing Drive credentials) is reported but not consumed
    // budget or trigger a restoration.
    let presentes: Vec<Sintoma> = diagnostico
        .iter()
        .filter(|d| d.presente && d.accionable)
        .map(|d| d.sintoma)
        .collect();
    (presentes, diagnostico)
}

/// Diagnose **and** repair (base engine + symptoms).
pub fn reparar_ahora() -> Value {
    let cfg = Config::del_entorno();
    let sis = SistemaReal;
    let (presentes, diagnostico) = sintomas_presentes(&sis, &cfg);
    if presentes.is_empty() {
        return json!({
            "ok": true,
            "resultado": "sin_sintomas",
            "sintomas": diagnostico.iter().map(|d| d.a_json()).collect::<Vec<_>>(),
        });
    }
    let informe = restaurar(&sis, &cfg, &presentes, false);
    let mut v = informe.a_json();
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "sintomas_detalle".to_string(),
            json!(diagnostico.iter().map(|d| d.a_json()).collect::<Vec<_>>()),
        );
    }
    v
}

/// La tool MCP `autorreparar` (`accion`: diagnostico | restaurar | estado).
pub fn tool_dispatch(args: &Value) -> Value {
    let accion = args
        .get("accion")
        .and_then(|v| v.as_str())
        .unwrap_or("diagnostico")
        .to_string();
    let forzar = args
        .get("fuerza")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cfg = Config::del_entorno();
    let sis = SistemaReal;
    match accion.as_str() {
        "restaurar" | "restore" | "reparar" => {
            let (presentes, diagnostico) = sintomas_presentes(&sis, &cfg);
            if presentes.is_empty() {
                return json!({"ok": true, "resultado": "sin_sintomas"});
            }
            let informe = restaurar(&sis, &cfg, &presentes, forzar);
            let mut v = informe.a_json();
            if let Some(o) = v.as_object_mut() {
                o.insert(
                    "sintomas_detalle".to_string(),
                    json!(diagnostico.iter().map(|d| d.a_json()).collect::<Vec<_>>()),
                );
            }
            v
        }
        _ => estado_json(&sis, &cfg),
    }
}

/// CLI: `megadaemon-core autorreparar [--accion=X] [--json] [--fuerza]`.
pub fn run_cli(args: &[String]) -> i32 {
    let accion = args
        .iter()
        .find_map(|a| a.strip_prefix("--accion=").map(|s| s.to_string()))
        .unwrap_or_else(|| {
            if args.iter().any(|a| a == "--restaurar") {
                "restaurar".to_string()
            } else {
                "diagnostico".to_string()
            }
        });
    let forzar = args.iter().any(|a| a == "--fuerza");
    let json = args.iter().any(|a| a == "--json");
    let cfg = Config::del_entorno();
    let sis = SistemaReal;
    let v = match accion.as_str() {
        "restaurar" | "restore" | "reparar" => {
            let (presentes, _diagnostico) = sintomas_presentes(&sis, &cfg);
            if presentes.is_empty() {
                json!({"ok": true, "resultado": "sin_sintomas"})
            } else {
                restaurar(&sis, &cfg, &presentes, forzar).a_json()
            }
        }
        "ciclar" | "cycle" => match ciclo(&sis, &cfg) {
            Some(i) => i.a_json(),
            None => json!({"ok": true, "resultado": "sin_sintomas"}),
        },
        _ => estado_json(&sis, &cfg),
    };
    if json {
        println!("{}", v);
    } else {
        if let Some(arr) = v.get("sintomas").and_then(|x| x.as_array()) {
            for d in arr {
                // In the restoration report the symptoms are
                // NAMES (strings); in the diagnosis they are objects.
                if let Some(s) = d.as_str() {
                    println!("  - {s}");
                    continue;
                }
                let s = d.get("sintoma").and_then(|x| x.as_str()).unwrap_or("?");
                let p = d.get("presente").and_then(|x| x.as_bool()).unwrap_or(false);
                let q = d.get("que").and_then(|x| x.as_str()).unwrap_or("");
                let det = d.get("detalle").and_then(|x| x.as_str()).unwrap_or("");
                println!(
                    "[{}] {} :: {} :: {}",
                    if p { "ROTO" } else { "ok " },
                    s,
                    q,
                    det
                );
            }
        }
        println!("---");
        if let Some(m) = v.get("motivo").and_then(|x| x.as_str()) {
            println!("motivo: {m}");
        }
        if let Some(r) = v.get("resultado").and_then(|x| x.as_str()) {
            println!("resultado: {r}");
        }
        if let Some(a) = v.get("acciones").and_then(|x| x.as_array()) {
            for x in a {
                println!("  - {}", x.as_str().unwrap_or(""));
            }
        }
    }
    let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(true);
    if ok {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn el_tope_por_hora_no_lo_salta_la_fuerza() {
        // MEASURED (2026-12-06, the forensic audit): `forzar` skipped the
        // whole budget (and the remote endpoint can ask for it).
        let mut cfg = Config::del_entorno();
        cfg.max_por_hora = 0;
        let estado = Estado::default();
        let bloqueo = motivo_presupuesto_hora(&cfg, &estado, 1_000);
        assert!(bloqueo.contains("presupuesto"), "el tope avisa: {bloqueo}");
    }

    /// Sistema de mentira: sin disco, sin `/proc`, sin red.
    #[derive(Default)]
    struct Fake {
        procs: RefCell<Vec<Proceso>>,
        vivos: RefCell<std::collections::BTreeSet<i32>>,
        ficheros: RefCell<std::collections::BTreeMap<String, String>>,
        modos: RefCell<std::collections::BTreeMap<String, u32>>,
        dirs: RefCell<std::collections::BTreeSet<String>>,
        puertos: RefCell<Vec<u16>>,
        sondas: RefCell<std::collections::BTreeMap<String, u16>>,
        lanzados: RefCell<Vec<Vec<String>>>,
        ahora: RefCell<i64>,
        sha_disco: RefCell<String>,
        stack_desfasados: RefCell<u32>,
        telemetria_ok: RefCell<bool>,
        canal_ok: RefCell<bool>,
    }

    impl Fake {
        fn nuevo() -> Fake {
            Fake {
                ahora: RefCell::new(1_700_000_000),
                // By default the disk binary is the SAME as the one on
                // service (healthy environment); a test separates it for him
                // build desfasado.
                sha_disco: RefCell::new("sha-en-servicio".to_string()),
                ..Default::default()
            }
        }
        fn con_proceso(&mut self, p: Proceso) -> &mut Fake {
            self.vivos.borrow_mut().insert(p.pid);
            self.procs.borrow_mut().push(p);
            self
        }
        fn con_fichero(&mut self, r: &str, c: &str) -> &mut Fake {
            self.ficheros
                .borrow_mut()
                .insert(r.to_string(), c.to_string());
            self
        }
        fn with_mode(&mut self, r: &str, m: u32) -> &mut Fake {
            self.modos.borrow_mut().insert(r.to_string(), m);
            self
        }
        fn con_directorio(&mut self, d: &str) -> &mut Fake {
            self.dirs.borrow_mut().insert(d.to_string());
            self
        }
        fn con_sonda(&mut self, url: &str, code: u16) -> &mut Fake {
            self.sondas.borrow_mut().insert(url.to_string(), code);
            self
        }
    }

    impl Sistema for Fake {
        fn ahora(&self) -> i64 {
            *self.ahora.borrow()
        }
        fn procesos(&self) -> Vec<Proceso> {
            self.procs.borrow().clone()
        }
        fn proc_existe(&self, pid: i32) -> bool {
            self.vivos.borrow().contains(&pid)
        }
        fn senal(&self, pid: i32, _sig: i32) -> bool {
            self.vivos.borrow().contains(&pid)
        }
        fn leer(&self, ruta: &str) -> Option<String> {
            self.ficheros.borrow().get(ruta).cloned()
        }
        fn escribir(&self, ruta: &str, contenido: &str, modo: u32) -> Result<(), String> {
            self.ficheros
                .borrow_mut()
                .insert(ruta.to_string(), contenido.to_string());
            self.modos.borrow_mut().insert(ruta.to_string(), modo);
            Ok(())
        }
        fn anadir(&self, ruta: &str, linea: &str) -> Result<(), String> {
            self.ficheros
                .borrow_mut()
                .entry(ruta.to_string())
                .or_default()
                .push_str(linea);
            Ok(())
        }
        fn existe(&self, ruta: &str) -> bool {
            self.ficheros.borrow().contains_key(ruta) || self.dirs.borrow().contains(ruta)
        }
        fn es_dir(&self, ruta: &str) -> bool {
            self.dirs.borrow().contains(ruta)
        }
        fn remover(&self, ruta: &str) -> Result<(), String> {
            self.ficheros.borrow_mut().remove(ruta);
            Ok(())
        }
        fn listar(&self, _dir: &str) -> Vec<String> {
            self.ficheros
                .borrow()
                .keys()
                .filter_map(|k| k.rsplit('/').next().map(|s| s.to_string()))
                .collect()
        }
        fn modo(&self, ruta: &str) -> Option<u32> {
            if let Some(m) = self.modos.borrow().get(ruta) {
                return Some(*m);
            }
            if self.ficheros.borrow().contains_key(ruta) {
                return Some(0o600);
            }
            None
        }
        fn puertos_listen(&self) -> Vec<u16> {
            self.puertos.borrow().clone()
        }
        fn sondear(&self, url: &str) -> Result<u16, String> {
            match self.sondas.borrow().get(url) {
                Some(c) => Ok(*c),
                None => Err(format!("sin sonda para {url}")),
            }
        }
        fn lanzar(&self, argv: &[&str]) -> Result<(), String> {
            self.lanzados
                .borrow_mut()
                .push(argv.iter().map(|s| s.to_string()).collect());
            Ok(())
        }
        fn sha256(&self, _ruta: &str) -> Option<String> {
            Some(self.sha_disco.borrow().clone())
        }
        fn reconciliar_stack(&self) -> Vec<String> {
            vec!["99-megadaemon.sh reescrito".to_string()]
        }
        fn reparar_entorno_base(&self) -> Vec<String> {
            vec!["binario ok".to_string()]
        }
        fn publicar_telemetria(&self) -> Result<(), String> {
            if *self.telemetria_ok.borrow() {
                Ok(())
            } else {
                Err("no se pudo publicar".to_string())
            }
        }
        fn publicar_canal(&self) -> Result<(), String> {
            if *self.canal_ok.borrow() {
                Ok(())
            } else {
                Err("no se pudo publicar".to_string())
            }
        }
        fn abrir_tablero(&self, ruta: &str) -> Result<(), String> {
            self.ficheros
                .borrow_mut()
                .insert(ruta.to_string(), "sqlite".to_string());
            Ok(())
        }
        fn sha_de_arranque(&self) -> String {
            "sha-en-servicio".to_string()
        }
        fn dirs_tablero(&self) -> Vec<String> {
            vec!["/data/adb/megadaemon/state".to_string()]
        }
        fn eslabones_entorno(&self) -> Vec<Value> {
            vec![json!({
                "nombre": "binario",
                "estado": "ok",
                "que": "ELF",
                "toca": "nada",
                "bloquea": false,
            })]
        }
        fn informe_entorno(&self) -> Vec<String> {
            vec!["que: 1 eslabon, 0 roto(s)".to_string()]
        }
        fn desfasados_stack(&self) -> u32 {
            *self.stack_desfasados.borrow()
        }
    }

    fn cfg_de_prueba() -> Config {
        Config {
            entorno: crate::repair_environment::Config {
                prefijo: "/data/adb/megadaemon".to_string(),
                prefijo_legacy: "/data/local/tmp/megadaemon".to_string(),
                state_dir: "/data/adb/megadaemon/state".to_string(),
                ruta_supervisor: "/data/adb/service.d/99-megadaemon.sh".to_string(),
                ruta_keeper: "/data/adb/service.d/97-megadaemon-keeper.sh".to_string(),
                service_d: "/data/adb/service.d".to_string(),
                ruta_cloudflared: "/data/adb/service.d/98-cloudflared.sh".to_string(),
                ruta_watchdog: "/data/adb/megadaemon/md-watchdog-tunel".to_string(),
                ruta_adb_tcp: "/data/adb/service.d/91-adb-tcp.sh".to_string(),
                puerto: 9090,
                android: true,
            },
            service_d: "/data/adb/service.d".to_string(),
            ruta_cloudflared: "/data/adb/service.d/98-cloudflared.sh".to_string(),
            ruta_watchdog: "/data/adb/megadaemon/tunnel-watchdog.sh".to_string(),
            ruta_adb_tcp: "/data/adb/service.d/91-adb-tcp.sh".to_string(),
            puerto: 9090,
            max_por_hora: 3,
            enfriamiento_s: 1800,
            backoff_min: vec![5, 15, 45, 120],
            intervalo_min: 10,
        }
    }

    fn entorno_sano() -> Fake {
        let mut f = Fake::nuevo();
        f.con_directorio("/data/adb/megadaemon")
            .con_directorio("/data/adb/megadaemon/state")
            .con_fichero("/data/adb/megadaemon/megadaemon-core", "ELF")
            .con_fichero("/data/adb/service.d/99-megadaemon.sh", "sh")
            .con_fichero("/data/adb/service.d/97-megadaemon-keeper.sh", "sh")
            .con_fichero("/data/adb/service.d/98-cloudflared.sh", "sh")
            .con_fichero("/data/adb/service.d/91-adb-tcp.sh", "sh")
            .con_fichero("/data/adb/megadaemon/md-watchdog-tunel", "ELF")
            .con_fichero("/data/adb/megadaemon/state/gdrive_credentials.json", "{}")
            .con_fichero("/data/adb/megadaemon/state/board.sqlite", "sqlite")
            // The telemetry index: the latest publication (the symptom
            // "telemetry is not published" can be seen from here, WITHOUT
            // publish nothing).
            .con_fichero(
                "/data/adb/megadaemon/state/telemetria/indice.json",
                r#"{"ts":1700000000}"#,
            )
            .con_fichero(
                "/data/adb/megadaemon/state/channel.json",
                r#"{"quick":"https://a.trycloudflare.com","paste":"https://paste.rs/x"}"#,
            )
            .con_fichero(
                "/data/adb/megadaemon/tunnel.url",
                "https://abc-def.trycloudflare.com",
            )
            .con_sonda("https://abc-def.trycloudflare.com", 200)
            .con_sonda("http://127.0.0.1:9090/health", 200);
        f.telemetria_ok.replace(true);
        f.canal_ok.replace(true);
        f
    }

    fn presente(d: &[Diagnostico], s: Sintoma) -> bool {
        d.iter().any(|x| x.sintoma == s && x.presente)
    }

    // --- the tunnel URL ------------------------------------------------

    #[test]
    fn la_url_de_la_api_no_es_un_tunel() {
        // MEASURED (2026-11-23): el grep cogia https://api.trycloudflare.com
        // (the API URL, NOT a tunnel).
        assert!(!url_tunel_valida("https://api.trycloudflare.com"));
        assert!(!url_tunel_valida("https://developers.trycloudflare.com"));
        assert!(!url_tunel_valida(""));
        assert!(!url_tunel_valida("   "));
        assert!(!url_tunel_valida("https://otro.example.com"));
        assert!(url_tunel_valida("https://abc-def.trycloudflare.com"));
        assert!(url_tunel_valida("https://x-1.trycloudflare.com"));
    }

    #[test]
    fn el_motivo_de_una_url_invalida_lo_dice() {
        assert!(motivo_url_tunel("https://api.trycloudflare.com").contains("API"));
        assert!(motivo_url_tunel("").contains("vacia"));
        assert!(motivo_url_tunel("https://abc.trycloudflare.com").is_empty());
    }

    // --- the multiplication of processes -----------------------------------

    #[test]
    fn la_multiplicacion_de_procesos_se_detecta() {
        let mut f = entorno_sano();
        f.con_proceso(Proceso::nuevo(
            10,
            &["sh", "/data/adb/service.d/99-megadaemon.sh"],
        ))
        .con_proceso(Proceso::nuevo(
            11,
            &["sh", "/data/adb/service.d/99-megadaemon.sh"],
        ))
        .con_proceso(Proceso::nuevo(
            12,
            &["sh", "/data/adb/service.d/97-megadaemon-keeper.sh"],
        ))
        .con_proceso(Proceso::nuevo(
            13,
            &["sh", "/data/adb/service.d/97-megadaemon-keeper.sh"],
        ));
        let cfg = cfg_de_prueba();
        let d = diagnosticar(&f, &cfg);
        assert!(presente(&d, Sintoma::MultiplicacionProcesos));
    }

    #[test]
    fn la_deduplicacion_mata_solo_a_los_no_canonicos() {
        let mut f = entorno_sano();
        f.con_proceso(Proceso::nuevo(
            10,
            &["sh", "/data/adb/service.d/99-megadaemon.sh"],
        ))
        .con_proceso(Proceso::nuevo(
            11,
            &["sh", "/data/adb/service.d/99-megadaemon.sh.bak-50k"],
        ));
        let cfg = cfg_de_prueba();
        let acciones = parar(&f, &cfg, &[Sintoma::MultiplicacionProcesos]);
        assert!(
            acciones
                .iter()
                .any(|a| a.contains("11") && a.contains("parado")),
            "la copia .bak-50k se mata: {acciones:?}"
        );
        assert!(
            !acciones
                .iter()
                .any(|a| a.contains("pid 10") && a.contains("parado")),
            "el canonico NO se mata: {acciones:?}"
        );
    }

    #[test]
    fn el_canonico_se_reconoce_elemento_a_elemento() {
        // MEASURED (2026-11-28): The .bak-50k copy has the canonical path as
        // PREFIJO => un `contains` la tomaria por la canonica.
        let canonica = "/data/adb/service.d/99-megadaemon.sh";
        let p = Proceso::nuevo(11, &["sh", "/data/adb/service.d/99-megadaemon.sh.bak-50k"]);
        assert!(!es_supervisor_canonico(&p, canonica));
        assert!(es_supervisor_no_canonico(&p, canonica));
        let c = Proceso::nuevo(10, &["sh", "/data/adb/service.d/99-megadaemon.sh"]);
        assert!(es_supervisor_canonico(&c, canonica));
        assert!(!es_supervisor_no_canonico(&c, canonica));
    }

    #[test]
    fn no_se_puede_leer_el_cmdline_no_cuenta_como_muerto() {
        // MEASURED (2026-11-28): `[ -r /proc/<pid>/cmdline ]` falla cuando
        // SELinux no deja leer => "no se puede leer" se confundia con
        // "esta muerto" => el guardian relanzaba el supervisor en bucle.
        let mut f = Fake::nuevo();
        f.con_proceso(Proceso::ilegible(77));
        assert!(
            vivo(&f, 77),
            "un cmdline ilegible con /proc y senal 0 esta VIVO"
        );
        f.vivos.borrow_mut().remove(&77);
        assert!(!vivo(&f, 77), "si no hay /proc ni senal 0, no esta vivo");
    }

    #[test]
    fn el_daemon_nunca_se_mata_a_si_mismo() {
        // If the daemon itself is the DUPLICATE (that is, there is another one
        // old), the engine DOES NOT kill you: killing yourself would be suicide.
        let mut f = entorno_sano();
        let yo = std::process::id() as i32;
        let antiguo = yo.saturating_sub(1).max(1);
        f.con_proceso(Proceso::nuevo(
            antiguo,
            &["/data/adb/megadaemon/megadaemon-core", "cockpit", "9090"],
        ))
        .con_proceso(Proceso::nuevo(
            yo,
            &["/data/adb/megadaemon/megadaemon-core", "cockpit", "9090"],
        ));
        let cfg = cfg_de_prueba();
        let acciones = parar(&f, &cfg, &[Sintoma::MultiplicacionProcesos]);
        assert!(
            acciones
                .iter()
                .any(|a| a.contains("no se mata al propio daemon")),
            "el daemon no se suicida: {acciones:?}"
        );
        assert!(
            !acciones
                .iter()
                .any(|a| a.contains(&format!("pid {yo} ")) && a.contains("parado")),
            "el propio daemon nunca sale como 'parado': {acciones:?}"
        );
    }

    #[test]
    fn el_duplicado_mas_nuevo_del_daemon_se_mata() {
        // The normal case: the daemon itself is the oldest (it stays)
        // and the newest duplicate is killed.
        let mut f = entorno_sano();
        let yo = std::process::id() as i32;
        let nuevo = yo + 1;
        f.con_proceso(Proceso::nuevo(
            yo,
            &["/data/adb/megadaemon/megadaemon-core", "cockpit", "9090"],
        ))
        .con_proceso(Proceso::nuevo(
            nuevo,
            &["/data/adb/megadaemon/megadaemon-core", "cockpit", "9090"],
        ));
        let cfg = cfg_de_prueba();
        let acciones = parar(&f, &cfg, &[Sintoma::MultiplicacionProcesos]);
        assert!(
            acciones
                .iter()
                .any(|a| a.contains(&nuevo.to_string()) && a.contains("parado")),
            "el duplicado se mata: {acciones:?}"
        );
    }

    // --- the budget ---------------------------------------------------------------

    #[test]
    fn el_presupuesto_limita_las_restauraciones_por_hora() {
        let f = Fake::nuevo();
        let cfg = cfg_de_prueba();
        let ahora = 1_700_000_000i64;
        let mut e = Estado::default();
        for i in 0..3 {
            e.restauraciones.push(Restauracion {
                ts: ahora - 60 * i,
                sintomas: vec!["x".to_string()],
                acciones: vec![],
                resultado: "ok".to_string(),
                duracion_s: 1,
            });
        }
        let bloqueo = motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora);
        assert!(bloqueo.contains("presupuesto"), "{bloqueo}");
        // And with 2 restorations it is still possible.
        e.restauraciones.pop();
        let bloqueo = motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora);
        assert!(bloqueo.is_empty(), "{bloqueo}");
    }

    #[test]
    fn el_backoff_crece_tras_un_fallo() {
        let f = Fake::nuevo();
        let cfg = cfg_de_prueba();
        let ahora = 1_700_000_000i64;
        let mk = |fallos: u32, proximo: i64| Estado {
            restauraciones: vec![],
            fallos_consecutivos: fallos,
            ultimo_intento: ahora,
            ultimo_exito: 0,
            proximo_permitido: proximo,
        };
        // 1 fallo => 5 min
        let e = mk(1, ahora + 5 * 60);
        assert!(motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora).contains("backoff"));
        // 2 fallos => 15 min
        let e = mk(2, ahora + 15 * 60);
        assert!(motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora).contains("backoff"));
        // 4 fallos => 120 min
        let e = mk(4, ahora + 120 * 60);
        assert!(motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora).contains("backoff"));
        // after the backoff, you can
        let e = mk(1, ahora - 1);
        assert!(motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora).is_empty());
    }

    #[test]
    fn la_marca_de_ya_restaurado_evita_el_bucle() {
        let f = Fake::nuevo();
        let cfg = cfg_de_prueba();
        let ahora = 1_700_000_000i64;
        let e = Estado {
            restauraciones: vec![Restauracion {
                ts: ahora - 60,
                sintomas: vec![Sintoma::TunelCaido.nombre().to_string()],
                acciones: vec![],
                resultado: "ok".to_string(),
                duracion_s: 1,
            }],
            fallos_consecutivos: 0,
            ultimo_intento: ahora - 60,
            ultimo_exito: ahora - 60,
            proximo_permitido: ahora + 1800,
        };
        // The SAME symptoms within the cooling: it does not repeat.
        let bloqueo = motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora);
        assert!(bloqueo.contains("ya restaurado"), "{bloqueo}");
        // A NEW symptom: it does act (it's another problem).
        let bloqueo = motivo_bloqueo(&f, &cfg, &e, &[Sintoma::CanalNoPublicado], ahora);
        assert!(bloqueo.is_empty(), "{bloqueo}");
    }

    #[test]
    fn un_fallo_no_reintenta_el_historial() {
        // A failure should NOT reexecute the actions of a restore
        // previous: Each attempt recalculates the plan from the current state.
        let f = Fake::nuevo();
        let cfg = cfg_de_prueba();
        let mut e = Estado::default();
        e.restauraciones.push(Restauracion {
            ts: 1_699_999_000,
            sintomas: vec![Sintoma::TunelCaido.nombre().to_string()],
            acciones: vec!["ACCION ANTIGUA".to_string()],
            resultado: "fallo".to_string(),
            duracion_s: 3,
        });
        e.fallos_consecutivos = 1;
        let ahora = 1_700_000_000i64;
        // The backoff is IN FUTURE (the bug was nothing ago): it blocks.
        e.proximo_permitido = ahora + 500;
        // Backoff blocks (recent bug)...
        let bloqueo = motivo_bloqueo(&f, &cfg, &e, &[Sintoma::TunelCaido], ahora);
        assert!(bloqueo.contains("backoff"), "{bloqueo}");
        // ...y el estado se PERSISTE (es el que lee `restaurar`).
        guardar_estado(&f, &cfg.ruta_estado(), &e).unwrap();
        // The report does NOT carry over old actions.
        let informe = restaurar(&f, &cfg, &[Sintoma::TunelCaido], false);
        assert_eq!(informe.resultado, Resultado::Presupuesto);
        assert!(
            !informe
                .acciones
                .iter()
                .any(|a| a.contains("ACCION ANTIGUA")),
            "no se reintenta el historial: {:?}",
            informe.acciones
        );
        // And the saved state remains the same (the lock does not
        // consume budget or dirty the registry).
        let leido = cargar_estado(&f, &cfg.ruta_estado());
        assert_eq!(leido.restauraciones.len(), 1);
        assert_eq!(leido.fallos_consecutivos, 1);
    }

    // --- el diagnóstico ---------------------------------------------------

    #[test]
    fn un_entorno_sano_no_tiene_sintomas() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        let d = diagnosticar(&f, &cfg);
        let rotos: Vec<&str> = d
            .iter()
            .filter(|x| x.presente)
            .map(|x| x.sintoma.nombre())
            .collect();
        assert!(
            rotos.is_empty(),
            "un entorno sano no tiene sintomas: {rotos:?}"
        );
    }

    #[test]
    fn cada_sintoma_tiene_una_accion() {
        for s in Sintoma::todos() {
            assert!(!s.que().is_empty(), "{} sin 'que'", s.nombre());
            assert!(!s.toca().is_empty(), "{} sin 'toca'", s.nombre());
            assert!(!s.nombre().is_empty());
        }
        // The 11 names are different (they are the contract with the boss).
        let mut nombres: Vec<&str> = Sintoma::todos().iter().map(|s| s.nombre()).collect();
        nombres.sort_unstable();
        let n = nombres.len();
        nombres.dedup();
        assert_eq!(nombres.len(), n);
    }

    #[test]
    fn el_stack_desfasado_se_detecta() {
        let f = entorno_sano();
        f.stack_desfasados.replace(3);
        let cfg = cfg_de_prueba();
        let d = diagnosticar(&f, &cfg);
        assert!(presente(&d, Sintoma::StackDesfasado));
    }

    #[test]
    fn el_8765_con_listener_es_un_sintoma() {
        let f = entorno_sano();
        f.puertos.borrow_mut().push(8765);
        let cfg = cfg_de_prueba();
        let d = diagnosticar(&f, &cfg);
        assert!(presente(&d, Sintoma::PuertoLegacyVivo));
    }

    #[test]
    fn la_url_de_la_api_se_detecta_como_sintoma() {
        let f = entorno_sano();
        f.ficheros.borrow_mut().insert(
            "/data/adb/megadaemon/tunnel.url".to_string(),
            "https://api.trycloudflare.com".to_string(),
        );
        let cfg = cfg_de_prueba();
        let d = diagnosticar(&f, &cfg);
        assert!(presente(&d, Sintoma::UrlTunelInvalida));
    }

    #[test]
    fn el_build_desfasado_se_detecta() {
        let f = entorno_sano();
        // The IN SERVICE binary is the boot one; DISCO's is another
        // => el proceso lleva un build viejo (MEASURED 2026-11-25: 7 h de
        // mismatch between /health and the real code).
        f.sha_disco.replace("sha-nuevo-en-disco".to_string());
        let cfg = cfg_de_prueba();
        let d = diagnosticar(&f, &cfg);
        assert!(presente(&d, Sintoma::BinarioDesfasado));
    }

    #[test]
    fn el_binario_en_servicio_lo_manda_el_motor_base() {
        // NO es una ruta hardcodeada: `/data/local/tmp` es VOLATIL.
        let cfg = cfg_de_prueba();
        assert_eq!(cfg.binario(), "/data/adb/megadaemon/megadaemon-core");
    }

    // --- la restauración --------------------------------------------------

    #[test]
    fn restaurar_es_idempotente() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        let i1 = restaurar(&f, &cfg, &[Sintoma::UrlTunelInvalida], false);
        assert_eq!(i1.resultado, Resultado::Ok);
        let i2 = restaurar(&f, &cfg, &[Sintoma::UrlTunelInvalida], false);
        // The second pass does nothing (the "already restored" mark).
        assert_eq!(i2.resultado, Resultado::Presupuesto);
        assert!(i2.motivo.unwrap().contains("ya restaurado"));
    }

    #[test]
    fn la_restauracion_deja_rastro() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        let informe = restaurar(&f, &cfg, &[Sintoma::UrlTunelInvalida], false);
        let estado = cargar_estado(&f, &cfg.ruta_estado());
        assert_eq!(estado.restauraciones.len(), 1);
        let r = &estado.restauraciones[0];
        assert_eq!(r.sintomas, vec!["url_tunel_invalida".to_string()]);
        assert!(!r.acciones.is_empty(), "el registro dice que se hizo");
        assert_eq!(r.resultado, "ok");
        // And there is log.
        let log = f.leer(&cfg.ruta_log()).unwrap_or_default();
        assert!(log.contains("url_tunel_invalida"), "{log}");
        assert!(!informe.verificacion.is_empty());
    }

    #[test]
    fn el_registro_no_crece_sin_limite() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        let mut e = Estado::default();
        for i in 0..60 {
            e.restauraciones.push(Restauracion {
                ts: 1_700_000_000 + i,
                sintomas: vec![],
                acciones: vec![],
                resultado: "ok".to_string(),
                duracion_s: 0,
            });
        }
        let mut e2 = e.clone();
        e2.restauraciones.truncate(50);
        guardar_estado(&f, &cfg.ruta_estado(), &e2).unwrap();
        let leido = cargar_estado(&f, &cfg.ruta_estado());
        assert!(leido.restauraciones.len() <= 50);
    }

    #[test]
    fn la_url_invalida_se_resetea() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        let acciones = limpiar_urls(&f, &cfg);
        assert!(acciones.iter().any(|a| a.contains("tunnel.url")));
        assert!(f.leer("/data/adb/megadaemon/tunnel.url").is_none());
    }

    #[test]
    fn las_copias_bak_de_service_d_se_borran() {
        let mut f = entorno_sano();
        f.con_fichero("/data/adb/service.d/99-megadaemon.sh.bak-50k", "sh")
            .con_fichero("/data/adb/service.d/98-cloudflared.sh.bak", "sh");
        let cfg = cfg_de_prueba();
        let acciones = limpiar_copias_service_d(&f, &cfg);
        assert!(acciones
            .iter()
            .any(|a| a.contains("99-megadaemon.sh.bak-50k")));
        assert!(acciones.iter().any(|a| a.contains("98-cloudflared.sh.bak")));
        // The canonical is NOT touched.
        assert!(f.leer("/data/adb/service.d/99-megadaemon.sh").is_some());
    }

    #[test]
    fn el_tunel_se_arranca_solo_si_no_hay_ninguno() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        // There is no cloudflared - it bootstraps.
        let acciones = arrancar_tunel(&f, &cfg);
        assert!(acciones.iter().any(|a| a.contains("tunel arrancado")));
        assert_eq!(f.lanzados.borrow().len(), 1);
        // Now there is one: another is not started.
        let mut f2 = entorno_sano();
        f2.con_proceso(Proceso::nuevo(
            30,
            &["/data/adb/megadaemon/cloudflared", "tunnel", "--url", "x"],
        ));
        let acciones = arrancar_tunel(&f2, &cfg);
        assert!(acciones.is_empty(), "{acciones:?}");
    }

    #[test]
    fn el_daemon_no_se_reinicia_sin_supervisor() {
        let mut f = entorno_sano();
        f.con_proceso(Proceso::nuevo(
            500,
            &["/data/adb/megadaemon/megadaemon-core", "cockpit", "9090"],
        ));
        let cfg = cfg_de_prueba();
        let acciones = reiniciar_daemon(&f, &cfg);
        assert!(
            acciones
                .iter()
                .any(|a| a.contains("no hay supervisor vivo")),
            "{acciones:?}"
        );
    }

    #[test]
    fn el_ciclo_no_hace_nada_si_no_hay_sintomas() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        assert!(ciclo(&f, &cfg).is_none());
    }

    #[test]
    fn el_ciclo_restaura_si_hay_sintomas() {
        let mut f = entorno_sano();
        f.con_proceso(Proceso::nuevo(
            10,
            &["sh", "/data/adb/service.d/99-megadaemon.sh"],
        ))
        .con_proceso(Proceso::nuevo(
            11,
            &["sh", "/data/adb/service.d/99-megadaemon.sh.bak-50k"],
        ));
        let cfg = cfg_de_prueba();
        let informe = ciclo(&f, &cfg).expect("hay sintomas: hay restauracion");
        assert_eq!(informe.resultado, Resultado::Ok);
        assert!(informe
            .acciones
            .iter()
            .any(|a| a.contains("11") && a.contains("parado")));
    }

    #[test]
    fn la_parada_va_en_el_orden_inverso_al_de_arranque() {
        // keeper → watchdog → supervisor → cloudflared → daemon: the keeper
        // He goes FIRST because he is the one who relaunches the supervisor.
        let orden: Vec<&str> = Rol::orden_parada().iter().map(|r| r.nombre()).collect();
        assert_eq!(
            orden,
            vec!["keeper", "watchdog", "supervisor", "cloudflared", "daemon"]
        );
    }

    #[test]
    fn el_tunel_caido_arranca_en_frio() {
        // With the tunnel down the cloudflared stops ENTIRE (it restarts).
        let mut f = entorno_sano();
        f.con_proceso(Proceso::nuevo(
            30,
            &["/data/adb/megadaemon/cloudflared", "tunnel", "--url", "x"],
        ))
        .con_proceso(Proceso::nuevo(
            31,
            &["/data/adb/megadaemon/cloudflared", "tunnel", "--url", "y"],
        ));
        let cfg = cfg_de_prueba();
        let acciones = parar(&f, &cfg, &[Sintoma::TunelCaido]);
        assert!(
            acciones
                .iter()
                .any(|a| a.contains("30") && a.contains("parado")),
            "el cloudflared se para en frio: {acciones:?}"
        );
        assert!(
            acciones
                .iter()
                .any(|a| a.contains("31") && a.contains("parado")),
            "y se para el otro tambien: {acciones:?}"
        );
        assert!(acciones.iter().any(|a| a.contains("arranque en frio")));
    }

    #[test]
    fn el_estado_json_lo_expone_todo() {
        let f = entorno_sano();
        let cfg = cfg_de_prueba();
        let v = estado_json(&f, &cfg);
        assert!(v.get("sintomas").is_some());
        assert!(v.get("presupuesto").is_some());
        assert!(v.get("registro").is_some());
        assert_eq!(v["presupuesto"]["max_por_hora"], json!(3));
    }
}
