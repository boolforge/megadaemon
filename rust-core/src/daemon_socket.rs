// ! MegaDaemon — **Pattern 7**: the daemon (Unix socket + instance lock +
// ! handshake fail-closed + RPC queue).
//!
// ! # WHAT THIS MODULE COPIES
//!
// ! The "Unix socket + lock + handshake + RPC queue" pattern of the
//! referencia (`chisel-server`), documentado en
//! `docs/PATRONES_CLI_RUST_DEFINICION.md` §"Patrón 7" y con la fuente
//! medida en `docs/RE_DEVIN_CLI_RUST.md` §5.
//!
// ! The idea: **one daemon per state directory**, which talks over a socket
// ! Unix and only obeys whoever **shows up** with the state credential.
// ! The handshake goes **before** obeying anything: a client without a credential is
// ! is left without API (acceptance criterion 2), and two daemons on the same
//! `state_dir` no pueden convivir (criterio 1).
//!
// ! # MEASURED SOURCE (what is verified in the reference)
//!
//! * `daemon.lock` y `daemon.sock` en el directorio de sesiones
//!   (`docs/RE_DEVIN_CLI_RUST.md` §5, y su §11 "Trazabilidad": las cadenas
//!   `daemon.lock`, `daemon.sock`, `list claimed sessions` y
//!   `list queued sessions` están **literalmente** en el binario medido).
// ! * The daemon **verifies that the person connecting is its own protocol** before
// !   to obey: the measured chain is
//!   `"the process at the daemon socket is not a devin daemon"` ⇒ handshake
// !   before touching anything.
//! * Los tres nombres de RPC medidos: `list claimed sessions`,
//!   `list queued sessions`, `list outposts` (y además `create outpost` y
//!   `SSH forward supervisor`, que **NO** se implementan aquí: ver abajo).
//! * La **cola** que se consulta es la real del repo, `task_scheduler.rs`
//!   (MEASURED): estados `Pending`, `Running`, `Paused`, `Done`, `Failed`,
//!   `Canceled`; y por tarea `node` (a quién se asignó), `lease_expira`
//!   (lease), `resume_after` (pausa), `attempts`/`max_attempts`.
// ! * **fail-closed authentication pattern** already exists in the repo
//!   (`cockpit_server.rs`): token 0600 en `<state_dir>/cockpit_token` ⇒ aquí
// !   it is replicated as is, with the SAME credential source.
//!
// ! # WHAT IS **NOT** MEASURED (and therefore NOT faked)
//!
// ! * **The protocol of the reference, byte by byte.** The measured reference does not
// !   publishes the format of its frames (neither its framing, nor the JSON, nor the
// !   greeting). What is here is its own protocol, documented and
// !   consistent** with the measured idea (handshake first, then RPC), not a
//!   reimplementación byte a byte de `chisel-server`.
//! * **Qué es exactamente un "outpost".** §5 enumera el RPC `list outposts`
//!   y `create outpost` pero **NO define** el concepto. Por eso
//!   `list outposts` va marcado aquí como **NOT MEASURED** y se implementa con
// !   a **conservative and reasoned** interpretation (the "positions of
// !   advanced": the nodes that **have work in flight**), declared
//!   explícitamente en la propia respuesta (`result.definition`) para que el
//!   consumidor sepa qué está leyendo. `create outpost` **no** se implementa:
// !   There is nothing measured to create.
// ! * **The "SSH forward supervisor"** of the reference: they are SSH tunnels, another
// !   history; There is no SSH server or tunnel supervisor here.
// ! * **The "sessions" framework** of the reference: there a "session" is a
// !   product session; here the session is **a queue task** (the
// !   real equivalent that we have measured). Equivalence is a decision
// !   of this repo, not a measurement.
//! * **La persistencia del lock** entre reinicios: el fichero `daemon.lock`
// !   of the reference could not be inspected ⇒ the
//!   comportamiento exacto (ver [`InstanceLock::acquire`]).
//!
// ! # PROTOCOL (documented, stable)
//!
//! Transporte: **socket Unix** (`std::os::unix::net`), tramas **JSON
//! línea a línea** (NDJSON: un objeto JSON por línea, `\n` como separador,
//! UTF-8). Se eligió NDJSON porque `serde_json` ya es dependencia del crate y
//! porque una línea = una trama hace el protocolo auditable con `nc -U`.
//!
//! ```text
//! C -> D   {"auth":"<credencial>"}\n
//! D -> C   {"ok":true,"event":"handshake","protocol":"megadaemon-daemon-socket/1"}\n
//! C -> D   {"command":"list queued sessions"}\n
//! D -> C   {"ok":true,"command":"list queued sessions","result":{...}}\n
//! ```
//!
// ! * The **handshake is mandatory and comes first**: without it (or with credential
// !   incorrect) the daemon responds with a **generic** error and **closes**; No
// !   no RPC is served.
//! * Petición desconocida ⇒ error **tipado** (`error.code =
//!   "unknown_command"`), nunca un pánico.
// ! * Credentials: are compared in **constant time** and **not** recorded
//!   en ningún log.
//!
// ! # I/O SEPARATION ↔ DECISION (to be able to test without network)
//!
//! * **E/S** (abstraído): [`DaemonSocket::bind`], [`DaemonSocket::serve`],
//!   [`DaemonSocket::serve_once`], [`DaemonSocket::handle`],
//!   [`DaemonClient`], [`InstanceLock`].
//! * **Decisión pura** (testeable sin abrir nada): [`Comando::parse`],
//!   [`token_valido`], [`claimed_sessions`], [`queued_sessions`],
//!   [`outposts`], [`construir_respuesta`].
//!
//! Los tests usan un socket Unix en un temporal de `std::env::temp_dir()`
//! (nunca puertos de red) y `std::env::temp_dir()` con nombre único por
//! test (no se usa `tempfile`, que no es dependencia del crate).
//!
// ! # QUALITY / ROBUSTNESS (manager's directive, applied to this module)
//!
//! * **`unsafe` mínimo y confinado**: este módulo **no tiene ni un solo
//!   `unsafe`**. La única llamada al sistema que necesita (`kill(pid, 0)`,
// !   to find out if the owner of the lock is still alive) delegate to the **border
//!   del crate** ([`crate::sys`]): la API de arriba es 100 % segura y el
//!   `unsafe` vive abajo, en un único sitio, con su `# Safety` al lado.
//!   Este módulo entero va con `#![deny(unsafe_op_in_unsafe_fn)]`.
//! * **Nada de `unwrap()`/`expect()` en producción**: los fallos son
//!   [`DaemonError`] tipados. (Los `expect()` que hay están en los tests.)
//! * **Disco**: todo fichero que se crea se crea con `O_EXCL` (exclusivo),
//!   `O_NOFOLLOW` (no se siguen enlaces simbólicos), `O_CLOEXEC` (no se
// !   inherit the descriptors) and **mode 0600 at the time of creation** (nothing
// !   of a window with 0644). When reading a credential, a symbolic link
// !   **not** followed: rejected.
// ! * **Socket**: binds to a **temporary** name, leaves it at 0600 and
// !   rename to final name ⇒ the socket is **never** visible with
// !   open permissions (not even a microsecond window).
// ! * **No infinite waiting**: each reading of a connection has a
//!   timeout ([`TIMEOUT_LECTURA`]); si el peer no manda nada, la conexión se
//!   cierra con un error tipado [`DaemonError::Timeout`]. Sólo el `accept`
// !   The daemon loop waits indefinitely, which is what **is** a
//!   daemon.
//! * **Cero pánicos en producción**: ni `unwrap`, ni `expect`, ni
//!   indexaciones que puedan fallar, ni `panic!`.
//!
// ! # CAVILLO MEASURED IN THE TESTS (important for whoever reads them)
//!
//! `crate::state_dir::state_dir_de_test()` aísla el estado **por hilo**
// ! (MEASURED 2026-11-25: parallel tests were on the back foot). That's why
// ! the thread serving the socket would see **another, empty queue**. The source of
//! la cola es por tanto **inyectable** ([`DaemonSocket::bind_con_cola`]) y el
// ! provider **default** is the actual queue of the process
//! ([`fuente_cola_real`] ⇒ [`crate::task_scheduler::list`]). En producción
// ! there is no injection: the daemon ALWAYS serves the real queue.

#![warn(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]

use crate::task_scheduler::{State, Task};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Fichero del lock de instancia (medido en la referencia: `daemon.lock`).
pub const LOCK_FILE: &str = "daemon.lock";

/// Fichero del socket Unix (medido en la referencia: `daemon.sock`).
pub const SOCKET_FILE: &str = "daemon.sock";

// / Cockpit token: the state credential if it already exists (0600).
pub const COCKPIT_TOKEN_FILE: &str = "cockpit_token";

// / Socket's own credential, if there is no cockpit token (0600).
pub const DAEMON_TOKEN_FILE: &str = "daemon_token";

// /Measured RPC: Sessions already claimed by a node.
pub const CMD_CLAIMED: &str = "list claimed sessions";

// /Measured RPC: queued sessions.
pub const CMD_QUEUED: &str = "list queued sessions";

// / Measured RPC: "outposts" (**NOT MEASURED concept**, see header).
pub const CMD_OUTPOSTS: &str = "list outposts";

// / Protocol label (goes in the handshake response).
pub const PROTOCOLO: &str = "megadaemon-daemon-socket/1";

// / Maximum size of a frame (protection against infinite memory).
pub const MAX_LINEA: usize = 64 * 1024;

// / Connection reading timeout (limited: **no** waiting
// / infinite). An inactive peer does not retain the daemon longer than this time.
pub const TIMEOUT_LECTURA: Duration = Duration::from_secs(25);

/// Nodo sintético para el trabajo que se ejecuta en LOCAL (sin `node`).
pub const NODO_LOCAL: &str = "local";

// / The name of the file of the instance lock.
pub fn fichero_lock() -> String {
    crate::effective_config::string_de("red.daemon_fichero_lock", LOCK_FILE)
}

// / The name of the file of the Unix socket.
pub fn fichero_socket() -> String {
    crate::effective_config::string_de("red.daemon_fichero_socket", SOCKET_FILE)
}

// / The name of the file of the credential of the cockpit.
pub fn fichero_token_cockpit() -> String {
    crate::effective_config::string_de("seguridad.daemon_fichero_token_cockpit", COCKPIT_TOKEN_FILE)
}

// / The name of the file of the daemon's own credential.
pub fn fichero_token_daemon() -> String {
    crate::effective_config::string_de("seguridad.daemon_fichero_token_daemon", DAEMON_TOKEN_FILE)
}

// / The label of the protocol of the daemon socket (the handshake).
pub fn protocolo() -> String {
    crate::effective_config::string_de("red.daemon_protocolo", PROTOCOLO)
}

// / The maximum size of a frame of the daemon socket.
pub fn max_linea() -> usize {
    crate::effective_config::u64_de("red.daemon_max_linea", MAX_LINEA as u64) as usize
}

// / The read timeout of a connection of the daemon socket.
pub fn timeout_lectura() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "red.daemon_timeout_lectura_s",
        25,
    ))
}

// / The synthetic node of the work that runs in this machine.
pub fn nodo_local() -> String {
    crate::effective_config::string_de("red.daemon_nodo_local", NODO_LOCAL)
}

/// Fuente de la cola: cierre `() -> Vec<Task>` compartible entre hilos.
pub type FuenteCola = Arc<dyn Fn() -> Vec<Task> + Send + Sync>;

/// La cola REAL del proceso (`task_scheduler`).
pub fn fuente_cola_real() -> FuenteCola {
    Arc::new(crate::task_scheduler::list)
}

// ---------------------------------------------------------------------------
// FRONTERA DE SISTEMA: aquí vive TODO el `unsafe` del módulo
// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------
// SYSTEM BORDER
// ---------------------------------------------------------------------------

// / Is the pid still alive?
///
/// Delega en la **frontera del crate** ([`crate::sys`]): allí vive el único
/// `unsafe` del crate y la regla es que **ningún** módulo toque el sistema
/// por su cuenta.  Aquí no hay ni un `unsafe`.
///
/// Fail-closed: un pid que no cabe en `i32` (o que no es positivo) no puede
/// ser un proceso real ⇒ se da por muerto; un `EPERM` del kernel (existe
// / but it is from another user) is counted as **alive**.
fn pid_vivo(pid: u32) -> bool {
    match i32::try_from(pid) {
        Ok(p) if p > 0 => crate::sys::proceso_vivo(p),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// ERRORS
// ---------------------------------------------------------------------------

// / Daemon errors (typed: the caller can decide with them).
#[derive(Debug)]
pub enum DaemonError {
    // / The instance lock is already taken ⇒ another daemon is running.
    LockTaken {
        // /Lock file path.
        path: PathBuf,
        // / Ask who took it (if it could be read).
        pid: Option<u32>,
    },
    // / I/O failure.
    Io {
        // / Affected route (if any).
        path: Option<PathBuf>,
        // /Original error.
        source: std::io::Error,
    },
    // / Invalid or missing credential in the handshake.
    Unauthorized,
    // / Malformed frame (broken JSON, huge line, empty required field).
    Malformed(String),
    // /RPC that does not exist.
    UnknownCommand(String),
    /// El peer cerró la conexión.
    Closed,
    // / The peer did not send anything in the allotted time (it is not a wait
    // /infinite: The connection is broken with this error).
    Timeout {
        // / Bytes read before timeout.
        leidos: usize,
        // / Time that was expected.
        limite: Duration,
    },
    // / The state credential exists but is not usable (empty,
    // / too short or illegible).
    CredencialInvalida {
        // / Credential file path.
        path: PathBuf,
    },
}

impl std::fmt::Display for DaemonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DaemonError::LockTaken { path, pid } => match pid {
                Some(p) => write!(
                    f,
                    "ya hay otro daemon en marcha sobre este estado: el lock {} lo tiene el pid {p}; sólo un daemon por state_dir",
                    path.display()
                ),
                None => write!(
                    f,
                    "ya hay otro daemon en marcha sobre este estado: el lock {} existe pero no se puede leer su pid; bórralo si el daemon ya murió",
                    path.display()
                ),
            },
            DaemonError::Io { path, source } => match path {
                Some(p) => write!(f, "error de E/S en {}: {source}", p.display()),
                None => write!(f, "error de E/S: {source}"),
            },
            DaemonError::Unauthorized => {
                write!(f, "handshake rechazado: credencial inválida")
            }
            DaemonError::Malformed(m) => write!(f, "petición malformada: {m}"),
            DaemonError::UnknownCommand(c) => write!(f, "comando desconocido: {c}"),
            DaemonError::Closed => write!(f, "conexión cerrada"),
            DaemonError::Timeout { leidos, limite } => write!(
                f,
                "el peer no mandó nada en {} s ({leidos} bytes leídos): se corta la conexión",
                limite.as_secs_f64()
            ),
            DaemonError::CredencialInvalida { path } => write!(
                f,
                "la credencial {} existe pero no es utilizable; bórrala para que se regenere",
                path.display()
            ),
        }
    }
}

impl std::error::Error for DaemonError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DaemonError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl DaemonError {
    // / I/O error with path.
    fn io(path: Option<&Path>, source: std::io::Error) -> Self {
        DaemonError::Io {
            path: path.map(|p| p.to_path_buf()),
            source,
        }
    }
}

// ---------------------------------------------------------------------------
// COMMANDS (pure)
// ---------------------------------------------------------------------------

// / The three tail RPCs of pattern 7 (names are MEASURED).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comando {
    /// `list claimed sessions`: tareas ya asignadas a un nodo (`node`).
    ListClaimedSessions,
    /// `list queued sessions`: tareas pendientes de ejecutar, sin dueño.
    ListQueuedSessions,
    /// `list outposts`: puestos con trabajo en vuelo (**concepto NOT MEASURED**).
    ListOutposts,
}

impl Comando {
    // / The exact name of the RPC.
    pub fn as_str(&self) -> &'static str {
        match self {
            Comando::ListClaimedSessions => CMD_CLAIMED,
            Comando::ListQueuedSessions => CMD_QUEUED,
            Comando::ListOutposts => CMD_OUTPOSTS,
        }
    }

    // / Classifies a request (Pure). **typed** error if it does not exist.
    ///
    // / The spaces are normalized (the followed ones are collapsed) and the
    /// caso: `"list  claimed   sessions"` es la misma RPC que
    /// `"list claimed sessions"`.
    pub fn parse(s: &str) -> Result<Comando, DaemonError> {
        let norm = normalizar(s);
        match norm.as_str() {
            "list claimed sessions" => Ok(Comando::ListClaimedSessions),
            "list queued sessions" => Ok(Comando::ListQueuedSessions),
            "list outposts" => Ok(Comando::ListOutposts),
            _ => Err(DaemonError::UnknownCommand(s.trim().to_string())),
        }
    }
}

// / Collapses spaces and becomes lowercase (to classify requests).
fn normalizar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut espacio = false;
    for c in s.trim().chars() {
        if c.is_whitespace() {
            espacio = true;
            continue;
        }
        if espacio && !out.is_empty() {
            out.push(' ');
        }
        espacio = false;
        for l in c.to_lowercase() {
            out.push(l);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// CREDENTIAL (pure the comparator; I/O the file)
// ---------------------------------------------------------------------------

// / Is the credential presented the state one? (comparison in constant time)
///
// / Fail-closed: an **empty** credential is never valid (neither the expected one nor
// / the one presented) ⇒ a customer without a credential cannot sneak through a
// /carelessness (a state without a materialized token also validates nothing).
pub fn token_valido(esperado: &str, presentado: &str) -> bool {
    if esperado.is_empty() || presentado.is_empty() {
        return false;
    }
    let a = esperado.as_bytes();
    let b = presentado.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut dif = 0u8;
    for i in 0..a.len() {
        dif |= a[i] ^ b[i];
    }
    dif == 0
}

// /The state credential for the socket.
///
// /Order (MEASURED in repo, replicated from cockpit):
/// 1. `<state_dir>/cockpit_token` si ya existe ⇒ **esa** es la credencial
// / (same file 0600 that the HTTP cockpit uses).
/// 2. `<state_dir>/daemon_token` si ya existe ⇒ credencial propia ya
///    materializada.
// / 3. If there is none ⇒ your own is **generated** and saved **0600**
///    (con `O_EXCL`, en el momento de crearlo: nunca hay una ventana con
// / open permissions).
///
// / NOTICE (decision of this repo, not measurement): reuse the token of the
// /cockpit extends the circle of trust of the socket (the cockpit token
// / It is also carried by the embedded UI). This is what pattern 7 asks for, as
// / is defined in the repo; whoever wants to separate the two domains can
/// borrar `cockpit_token` y dejar que el socket use `daemon_token`.
pub fn credencial_del_estado(state_dir: &Path) -> Result<String, DaemonError> {
    for nombre in [fichero_token_cockpit(), fichero_token_daemon()] {
        let ruta = state_dir.join(nombre);
        if let Some(t) = leer_token(&ruta)? {
            return Ok(t);
        }
    }
    // There is no credential: we generate our own.
    let token = hex_aleatorio(32);
    let ruta = state_dir.join(fichero_token_daemon());
    fs::create_dir_all(state_dir).map_err(|e| DaemonError::io(Some(state_dir), e))?;
    match abrir_exclusivo_0600(&ruta) {
        Ok(mut f) => {
            f.write_all(token.as_bytes())
                .and_then(|_| f.sync_all())
                .map_err(|e| DaemonError::io(Some(&ruta), e))?;
            Ok(token)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // It was created by another process at the same time (or left over from a run
            // previous): yours is used if it is valid; if not, type error
            // (fail-closed: no blind overwriting).
            match leer_token(&ruta)? {
                Some(t) => Ok(t),
                None => Err(DaemonError::CredencialInvalida { path: ruta }),
            }
        }
        Err(e) => Err(DaemonError::io(Some(&ruta), e)),
    }
}

// / Opens a file to write it **exclusively** and with mode 0600.
///
/// * `create_new(true)` ⇒ `O_CREAT | O_EXCL`: falla si ya existe (nadie
// / overwrites another's lock).
/// * `mode(0o600)` ⇒ el modo se fija **al crear**: no hay ninguna ventana
// / with umask permissions.
/// * `O_NOFOLLOW` ⇒ si la ruta es un enlace simbólico, el `open` falla
// / (the link is not followed: no one can "hijack" the lock with a symlink).
/// * `O_CLOEXEC` ⇒ el descriptor no se hereda al ejecutar otros programas.
fn abrir_exclusivo_0600(ruta: &Path) -> Result<File, std::io::Error> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(ruta)
}

// / Reads a token from a file (minimum 16 characters ⇒ accepted).
///
// / Fail-closed: a **symbolic link** is not followed (the
// / file, its destination is not read) and an unreadable file is an error
// /typed, not a "no credential".
fn leer_token(ruta: &Path) -> Result<Option<String>, DaemonError> {
    let mut f = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(ruta)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            // The file is a SYMBOLIC LINK: we do not follow it.
            eprintln!(
                "[daemon_socket] {} es un enlace simbólico: no se usa como credencial",
                ruta.display()
            );
            return Ok(None);
        }
        Err(e) => return Err(DaemonError::io(Some(ruta), e)),
    };
    let mut txt = String::new();
    f.read_to_string(&mut txt)
        .map_err(|e| DaemonError::io(Some(ruta), e))?;
    let t = txt.trim().to_string();
    if t.len() >= 16 {
        Ok(Some(t))
    } else {
        Ok(None)
    }
}

/// Hex aleatorio de `nbytes` bytes ( `/dev/urandom`, con respaldo).
fn hex_aleatorio(nbytes: usize) -> String {
    let mut buf = vec![0u8; nbytes];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_err() {
            buf.iter_mut().for_each(|b| *b = 0);
        }
    }
    // Backup: clock + pid (not cryptographic; only if there is no urandom).
    if buf.iter().all(|b| *b == 0) {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::process::id() as u128;
        let v = t ^ (p << 64);
        buf[..16].copy_from_slice(&v.to_le_bytes());
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

// / Epoch in seconds.
fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// INSTANCE LOCK
// ---------------------------------------------------------------------------

/// El lock de instancia: **un solo daemon por `state_dir`**.
///
/// Se implementa con un fichero (`daemon.lock`, el nombre MEASURED) creado en
/// exclusiva (`O_EXCL`, sin dependencias externas). El fichero guarda el pid
// / of the owner to be able to distinguish "live daemon" from "dead daemon":
///
/// * si el lock existe y su pid **sigue vivo** ⇒ `LockTaken` (el segundo
// / daemon **does not start**, acceptance criterion 1);
// /* if the lock exists but its pid is **dead** ⇒ the lock is **expired**
// / (previous daemon died) ⇒ takes over;
// /* if the lock exists but **its pid cannot be read** ⇒ **fail-closed**:
// / the boot is rejected and the file must be deleted manually.
///
/// Al soltar el guard ([`Drop`]) el fichero **se borra**: el estado queda
// / coherent (there are no orphaned locks through the normal way).
#[derive(Debug)]
pub struct InstanceLock {
    path: PathBuf,
    pid: u32,
}

impl InstanceLock {
    /// Toma el lock de instancia de un `state_dir`.
    pub fn acquire(state_dir: &Path) -> Result<InstanceLock, DaemonError> {
        fs::create_dir_all(state_dir).map_err(|e| DaemonError::io(Some(state_dir), e))?;
        let path = state_dir.join(fichero_lock());
        match Self::crear(&path) {
            Ok(l) => Ok(l),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(DaemonError::io(Some(&path), e));
                }
                let pid = leer_pid(&path);
                match pid {
                    // Lock CADUCADO: el dueño está muerto => se toma el relevo.
                    Some(p) if p != std::process::id() && !pid_vivo(p) => {
                        let _ = fs::remove_file(&path);
                        Self::crear(&path).map_err(|e2| {
                            if e2.kind() == std::io::ErrorKind::AlreadyExists {
                                DaemonError::LockTaken {
                                    path: path.clone(),
                                    pid: leer_pid(&path),
                                }
                            } else {
                                DaemonError::io(Some(&path), e2)
                            }
                        })
                    }
                    // Lock VIVO (o ilegible) => fail-closed.
                    _ => Err(DaemonError::LockTaken { path, pid }),
                }
            }
        }
    }

    // / Create the exclusive lock file (0600, without symlinks) and write
    /// el pid.
    fn crear(path: &Path) -> Result<InstanceLock, std::io::Error> {
        let mut f = abrir_exclusivo_0600(path)?;
        let pid = std::process::id();
        let contenido = json!({
            "pid": pid,
            "started_at": ahora(),
            "socket": fichero_socket(),
        })
        .to_string();
        if let Err(e) = f.write_all(contenido.as_bytes()).and_then(|_| f.sync_all()) {
            // We do not leave a lock halfway: without pid it cannot even be recovered.
            drop(f);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(InstanceLock {
            path: path.to_path_buf(),
            pid,
        })
    }

    // /Lock file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    // /Pid from the lock owner.
    pub fn pid(&self) -> u32 {
        self.pid
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        // The file is deleted when you release the save: the state remains consistent.
        let _ = fs::remove_file(&self.path);
    }
}

/// Lee el pid del fichero de lock (`None` si no se puede leer ⇒ fail-closed).
fn leer_pid(path: &Path) -> Option<u32> {
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut txt = String::new();
    f.read_to_string(&mut txt).ok()?;
    let v: Value = serde_json::from_str(txt.trim()).ok()?;
    let pid = v.get("pid")?.as_u64()?;
    u32::try_from(pid).ok()
}

// ---------------------------------------------------------------------------
// LA COLA REAL -> RESPUESTAS (puro)
// ---------------------------------------------------------------------------

// / Task in JSON (the REAL queue, without inventing fields).
fn tarea_json(t: &Task) -> Value {
    json!({
        "id": t.id,
        "kind": t.kind,
        "state": t.state.as_str(),
        "priority": t.priority,
        "node": t.node,
        "attempts": t.attempts,
        "max_attempts": t.max_attempts,
        "created_at": t.created_at,
        "started_at": t.started_at,
        "finished_at": t.finished_at,
        "lease_expira": t.lease_expira,
        "resume_after": t.resume_after,
        "motivo_pausa": t.motivo_pausa,
        "error": t.error,
        "deps": t.deps,
        "payload": t.payload,
    })
}

/// Definición textual de `list claimed sessions` (va en la respuesta).
const DEF_CLAIMED: &str = "Tareas de la cola real con 'node' no vacio: ya estan asignadas a un nodo. Es la columna 'node' tal cual (MEASURED en task_scheduler), sin filtrar por estado: una tarea terminada conserva su nodo, asi que tambien aparece aqui. Las que estan 'pending' sin nodo estan en 'list queued sessions'.";

/// Definición textual de `list queued sessions` (va en la respuesta).
const DEF_QUEUED: &str = "Tareas de la cola real en estado 'pending' y sin nodo asignado: la cola de espera, lo que todavia no ha separado nadie (nadie las ha reclamado). Las tareas 'paused' NO estan aqui (esperan a 'resume_after').";

/// Definición textual de `list outposts` (va en la respuesta).
const DEF_OUTPOSTS: &str = "NOT MEASURED en la referencia: §5 enumera el RPC 'list outposts' pero no define que es un outpost. Interpretacion conservadora de este repo: los puestos con trabajo EN VUELO, es decir los nodos que tienen alguna tarea 'running' o con un lease vivo ('lease_expira' en el futuro). Las tareas sin 'node' se agrupan bajo el nodo sintetico 'local' (se ejecutan en esta maquina).";

/// `list claimed sessions`: lo ya asignado a un nodo (columna `node`).
pub fn claimed_sessions(cola: &[Task]) -> Vec<Value> {
    cola.iter()
        .filter(|t| !t.node.trim().is_empty())
        .map(tarea_json)
        .collect()
}

/// `list queued sessions`: lo pendiente de ejecutar y sin dueño.
pub fn queued_sessions(cola: &[Task]) -> Vec<Value> {
    cola.iter()
        .filter(|t| t.state == State::Pending && t.node.trim().is_empty())
        .map(tarea_json)
        .collect()
}

/// `list outposts`: los puestos con trabajo en vuelo (**concepto NOT MEASURED**).
///
// / Conservative interpretation (see module header): an "outpost" is
// / a node that **has work in flight**:
/// * tareas en estado `running`, o
/// * tareas con un **lease vivo** (`lease_expira` en el futuro).
///
/// Las tareas sin `node` se agrupan bajo el nodo sintético [`NODO_LOCAL`].
pub fn outposts(cola: &[Task]) -> Vec<Value> {
    let t0 = ahora();
    let mut grupos: BTreeMap<String, Vec<&Task>> = BTreeMap::new();
    for t in cola {
        let en_vuelo = t.state == State::Running;
        let lease_vivo = t.lease_expira.map(|e| e > t0).unwrap_or(false);
        if !en_vuelo && !lease_vivo {
            continue;
        }
        let nodo = if t.node.trim().is_empty() {
            nodo_local()
        } else {
            t.node.clone()
        };
        grupos.entry(nodo.clone()).or_default().push(t);
    }
    grupos
        .into_iter()
        .map(|(nodo, tareas)| {
            let lease = tareas.iter().filter_map(|t| t.lease_expira).max();
            json!({
                "node": nodo,
                "local": nodo == nodo_local(),
                "count": tareas.len(),
                "lease_expira": lease,
                "sessions": tareas
                    .iter()
                    .map(|t| json!({
                        "id": t.id,
                        "kind": t.kind,
                        "state": t.state.as_str(),
                        "lease_expira": t.lease_expira,
                    }))
                    .collect::<Vec<Value>>(),
            })
        })
        .collect()
}

// / Builds the complete response of an RPC (Pure).
pub fn construir_respuesta(comando: Comando, cola: &[Task]) -> Value {
    match comando {
        Comando::ListClaimedSessions => {
            let s = claimed_sessions(cola);
            json!({
                "ok": true,
                "command": CMD_CLAIMED,
                "result": {
                    "count": s.len(),
                    "definition": DEF_CLAIMED,
                    "sessions": s,
                }
            })
        }
        Comando::ListQueuedSessions => {
            let s = queued_sessions(cola);
            json!({
                "ok": true,
                "command": CMD_QUEUED,
                "result": {
                    "count": s.len(),
                    "definition": DEF_QUEUED,
                    "sessions": s,
                }
            })
        }
        Comando::ListOutposts => {
            let o = outposts(cola);
            json!({
                "ok": true,
                "command": CMD_OUTPOSTS,
                "result": {
                    "count": o.len(),
                    "definition": DEF_OUTPOSTS,
                    "outposts": o,
                }
            })
        }
    }
}

// ---------------------------------------------------------------------------
// TRANSPORTS: line by line (NDJSON)
// ---------------------------------------------------------------------------

/// Lee una línea (sin el `\n`), con tope de tamaño. `None` = EOF.
///
/// Acepta `EINTR` (se reintenta: una señal no es un error) y convierte el
/// fin del tiempo allotted en [`DaemonError::Timeout`] (nunca una espera
// /infinite).
fn leer_linea(
    r: &mut impl BufRead,
    max: usize,
    limite: Duration,
) -> Result<Option<String>, DaemonError> {
    let mut buf: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = match r.read(&mut byte) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::WouldBlock =>
            {
                return Err(DaemonError::Timeout {
                    leidos: buf.len(),
                    limite,
                })
            }
            Err(e) => return Err(DaemonError::io(None, e)),
        };
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        if buf.len() >= max {
            return Err(DaemonError::Malformed(format!(
                "linea de mas de {max} bytes"
            )));
        }
        buf.push(byte[0]);
    }
    Ok(Some(
        String::from_utf8_lossy(&buf)
            .trim_end_matches('\r')
            .trim()
            .to_string(),
    ))
}

// / Parse a frame: must be a JSON object.
fn parsear_frame(linea: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(linea).map_err(|e| format!("json invalido: {e}"))?;
    if !v.is_object() {
        return Err("la trama no es un objeto json".to_string());
    }
    Ok(v)
}

// / Writes a frame (a JSON line) and empties it.
fn escribir_json(w: &mut impl Write, v: &Value) -> Result<(), DaemonError> {
    writeln!(w, "{v}").map_err(|e| DaemonError::io(None, e))?;
    w.flush().map_err(|e| DaemonError::io(None, e))
}

// / Generic error (no clues about the credential).
fn error_json(code: &str, msg: &str) -> Value {
    json!({ "ok": false, "error": { "code": code, "message": msg } })
}

// / RPC error (includes the requested command).
fn error_comando(comando: &str, code: &str, msg: &str) -> Value {
    json!({
        "ok": false,
        "command": comando.trim(),
        "error": { "code": code, "message": msg },
    })
}

// ---------------------------------------------------------------------------
// EL DAEMON
// ---------------------------------------------------------------------------

// / The daemon: instance lock + Unix socket + state credential.
pub struct DaemonSocket {
    state_dir: PathBuf,
    socket_path: PathBuf,
    lock: InstanceLock,
    listener: UnixListener,
    credencial: String,
    cola: FuenteCola,
    timeout_lectura: Duration,
}

impl DaemonSocket {
    /// Levanta el daemon sobre un `state_dir` (cola real del proceso).
    ///
    // / Important order: **lock first** (only one daemon per state) and
    // / **after** the socket. If the socket already exists, it is from a daemon that
    // / died (the lock guarantees that no one is alive) ⇒ is replaced.
    pub fn bind(state_dir: &Path) -> Result<DaemonSocket, DaemonError> {
        Self::bind_con_fuente(state_dir, fuente_cola_real())
    }

    /// Igual que [`DaemonSocket::bind`] pero con la **fuente de la cola**
    // /injected (for tests: test state is isolated per thread).
    pub fn bind_con_cola<F>(state_dir: &Path, fuente: F) -> Result<DaemonSocket, DaemonError>
    where
        F: Fn() -> Vec<Task> + Send + Sync + 'static,
    {
        Self::bind_con_fuente(state_dir, Arc::new(fuente))
    }

    /// Implementación común (la cola ya viene como `FuenteCola`).
    fn bind_con_fuente(state_dir: &Path, cola: FuenteCola) -> Result<DaemonSocket, DaemonError> {
        fs::create_dir_all(state_dir).map_err(|e| DaemonError::io(Some(state_dir), e))?;
        // 1) Instance lock (if it fails, the socket is not opened).
        let lock = InstanceLock::acquire(state_dir)?;
        // 2) State credential (if it fails, the lock releases itself).
        let credencial = credencial_del_estado(state_dir)?;
        // 3) Unix Socket: bind to a TEMPORARY name, leave it at 0600 and
        // is renamed to the final name. So the socket is **never** visible
        // with open permissions (not even a microsecond window) and the
        // rename atomically replaces the socket of a dead daemon.
        let socket_path = state_dir.join(fichero_socket());
        let tmp = socket_temporal(state_dir);
        limpiar_sockets_temporales(state_dir, &tmp);
        let listener = UnixListener::bind(&tmp).map_err(|e| DaemonError::io(Some(&tmp), e))?;
        if let Err(e) = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&tmp);
            return Err(DaemonError::io(Some(&tmp), e));
        }
        if let Err(e) = fs::rename(&tmp, &socket_path) {
            let _ = fs::remove_file(&tmp);
            return Err(DaemonError::io(Some(&socket_path), e));
        }
        Ok(DaemonSocket {
            state_dir: state_dir.to_path_buf(),
            socket_path,
            lock,
            listener,
            credencial,
            cola,
            timeout_lectura: timeout_lectura(),
        })
    }

    // / Socket path.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    // /Lock path.
    pub fn lock_path(&self) -> &Path {
        self.lock.path()
    }

    /// `state_dir` del daemon.
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    // / The credential that must be presented in the handshake.
    ///
    // / It is not recorded in any log: it is delivered to the client by the means indicated
    /// el llamante elija (mismo `state_dir`, permisos 0600).
    pub fn credencial(&self) -> &str {
        &self.credencial
    }

    // / The listener (for tests and to integrate with other loops).
    pub fn listener(&self) -> &UnixListener {
        &self.listener
    }

    // / Reading timeout per connection (25 s by default).
    ///
    // / Bounding time is what prevents an inactive peer from retaining the
    // /daemon forever: upon timing out, the connection is severed with
    /// [`DaemonError::Timeout`].
    pub fn timeout_lectura(&self) -> Duration {
        self.timeout_lectura
    }

    // / Change the read timeout per connection.
    pub fn set_timeout_lectura(&mut self, t: Duration) {
        self.timeout_lectura = t;
    }

    // /Service loop: accepts and serves each connection in its thread.
    ///
    // / It never ends (except listener error): it is what **is** a
    // /daemon. Everything that waits *within* a connection is bounded by
    /// [`DaemonSocket::timeout_lectura`].
    pub fn serve(self: &Arc<Self>) -> Result<(), DaemonError> {
        loop {
            let (stream, _addr) = self
                .listener
                .accept()
                .map_err(|e| DaemonError::io(Some(&self.socket_path), e))?;
            let d = Arc::clone(self);
            let _ = std::thread::spawn(move || {
                let _ = d.handle(stream);
            });
        }
    }

    // / Serves **a** connection and returns (for tests without infinite loop).
    pub fn serve_once(self: &Arc<Self>) -> Result<(), DaemonError> {
        let (stream, _addr) = self
            .listener
            .accept()
            .map_err(|e| DaemonError::io(Some(&self.socket_path), e))?;
        self.handle(stream)
    }

    // / Serves a connection: handshake and then looped RPC.
    pub fn handle(&self, stream: UnixStream) -> Result<(), DaemonError> {
        let limite = self.timeout_lectura;
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(limite));
        let _ = stream.set_write_timeout(Some(limite));
        let mut lector = BufReader::new(stream.try_clone().map_err(|e| DaemonError::io(None, e))?);
        let mut escritor = stream;

        // --- 1) HANDSHAKE (fail-closed) -------------------------------------
        let Some(linea) = leer_linea(&mut lector, max_linea(), limite)? else {
            // EOF before handshake: no response (fail-closed).
            return Err(DaemonError::Closed);
        };
        let frame = match parsear_frame(&linea) {
            Ok(f) => f,
            Err(msg) => {
                let _ = escribir_json(&mut escritor, &error_json("malformed_request", &msg));
                return Err(DaemonError::Malformed(msg));
            }
        };
        let presentada = frame
            .get("auth")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if !token_valido(&self.credencial, presentada) {
            // GENERIC error and closure: it is not said what was missing nor is anything served.
            let _ = escribir_json(
                &mut escritor,
                &error_json("unauthorized", "handshake rechazado"),
            );
            return Err(DaemonError::Unauthorized);
        }
        escribir_json(
            &mut escritor,
            &json!({ "ok": true, "event": "handshake", "protocol": protocolo() }),
        )?;
        // Tolerance: if the handshake already had a command, it responds.
        if let Some(cmd) = frame.get("command").and_then(|v| v.as_str()) {
            let resp = self.respuesta_para(cmd);
            escribir_json(&mut escritor, &resp)?;
        }

        // --- 2) Loop RPC -------------------------------------------------
        loop {
            let Some(linea) = leer_linea(&mut lector, max_linea(), limite)? else {
                break; // EOF: el cliente se fue.
            };
            if linea.is_empty() {
                continue;
            }
            let resp = match parsear_frame(&linea) {
                Ok(frame) => match frame.get("command").and_then(|v| v.as_str()) {
                    Some(cmd) => self.respuesta_para(cmd),
                    None => error_comando("", "malformed_request", "falta el campo 'command'"),
                },
                Err(msg) => error_comando("", "malformed_request", &msg),
            };
            escribir_json(&mut escritor, &resp)?;
        }
        Ok(())
    }

    // / Responds to an RPC (queries the actual queue and serializes).
    pub fn respuesta_para(&self, comando: &str) -> Value {
        match Comando::parse(comando) {
            Ok(c) => {
                let cola = (self.cola)();
                construir_respuesta(c, &cola)
            }
            Err(DaemonError::UnknownCommand(_)) => error_comando(
                comando,
                "unknown_command",
                &format!("comando desconocido: {}", comando.trim()),
            ),
            Err(_) => error_comando(
                comando,
                "malformed_request",
                "no se pudo clasificar la peticion",
            ),
        }
    }
}

impl Drop for DaemonSocket {
    fn drop(&mut self) {
        // The socket is deleted when the daemon is dropped (and the lock, in its own Drop).
        let _ = fs::remove_file(&self.socket_path);
    }
}

/// `Debug` **manual**: la credencial es un secreto y **no** se imprime
/// (un `derive(Debug)` la volcaría en cualquier log de un `{:?}`).
impl std::fmt::Debug for DaemonSocket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonSocket")
            .field("state_dir", &self.state_dir)
            .field("socket_path", &self.socket_path)
            .field("lock_path", &self.lock.path())
            .field("credencial", &"<oculta>")
            .finish()
    }
}

// / Temporary name of the socket (unique per process).
fn socket_temporal(state_dir: &Path) -> PathBuf {
    state_dir.join(format!(".{}.{}", fichero_socket(), std::process::id()))
}

// / Clears temporary sockets left by a previous run.
///
// / It is safe because the **lock** guarantees that there is no other daemon alive: yes
// / there is a temporary, it is from a dead daemon.
fn limpiar_sockets_temporales(state_dir: &Path, propio: &Path) {
    let Ok(entradas) = fs::read_dir(state_dir) else {
        return;
    };
    for e in entradas.flatten() {
        let ruta = e.path();
        if ruta == propio {
            continue;
        }
        let Some(nombre) = ruta.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if nombre.starts_with(&format!(".{}.", fichero_socket())) {
            let _ = fs::remove_file(&ruta);
        }
    }
}

// ---------------------------------------------------------------------------
// THE CUSTOMER
// ---------------------------------------------------------------------------

// / Socket client: does the handshake and launches RPC.
pub struct DaemonClient {
    lector: BufReader<UnixStream>,
    escritor: UnixStream,
}

impl DaemonClient {
    // / Connect to the socket (not yet authenticated).
    pub fn connect(socket_path: &Path) -> Result<DaemonClient, DaemonError> {
        let s =
            UnixStream::connect(socket_path).map_err(|e| DaemonError::io(Some(socket_path), e))?;
        let r = s
            .try_clone()
            .map_err(|e| DaemonError::io(Some(socket_path), e))?;
        Ok(DaemonClient {
            lector: BufReader::new(r),
            escritor: s,
        })
    }

    // / Connects **and** does the handshake (fail-closed: if not valid, error).
    pub fn connect_handshake(
        socket_path: &Path,
        credencial: &str,
    ) -> Result<DaemonClient, DaemonError> {
        let mut c = DaemonClient::connect(socket_path)?;
        c.handshake(credencial)?;
        Ok(c)
    }

    /// Presenta la credencial. Si el daemon no la acepta ⇒ `Unauthorized`.
    pub fn handshake(&mut self, credencial: &str) -> Result<(), DaemonError> {
        self.escribir(&json!({ "auth": credencial }))?;
        let resp = self.leer()?;
        if resp.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return Err(DaemonError::Unauthorized);
        }
        Ok(())
    }

    // / Launches an RPC and returns the raw response (JSON).
    pub fn call(&mut self, comando: &str) -> Result<Value, DaemonError> {
        self.escribir(&json!({ "command": comando }))?;
        self.leer()
    }

    // / Write a plot.
    fn escribir(&mut self, v: &Value) -> Result<(), DaemonError> {
        writeln!(self.escritor, "{v}").map_err(|e| DaemonError::io(None, e))?;
        self.escritor.flush().map_err(|e| DaemonError::io(None, e))
    }

    // / Read a plot.
    fn leer(&mut self) -> Result<Value, DaemonError> {
        let mut linea = String::new();
        let n = self
            .lector
            .read_line(&mut linea)
            .map_err(|e| DaemonError::io(None, e))?;
        if n == 0 {
            return Err(DaemonError::Closed);
        }
        serde_json::from_str(linea.trim())
            .map_err(|e| DaemonError::Malformed(format!("respuesta no json: {e}")))
    }
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

# [cfg(test)]
mod tests {
    use super::*;
    use crate::task_scheduler::Resources;
    use std::sync::atomic::{AtomicU64, Ordering};

    static CONTADOR: AtomicU64 = AtomicU64::new(0);

    /// Directorio temporal ÚNICO por test (sin `tempfile`).
    fn dir_de_test(nombre: &str) -> PathBuf {
        let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "megadaemon-daemon-sock-{}-{}-{}",
            std::process::id(),
            n,
            nombre
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("crear el directorio del test");
        dir
    }

    // / Clears the temporary one at the end of the test.
    struct Limpiador(PathBuf);

    impl Drop for Limpiador {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // / Mode of a file (permission bits only).
    fn modo(ruta: &Path) -> u32 {
        fs::metadata(ruta).expect("metadatos").permissions().mode() & 0o777
    }

    /// Tarea de prueba con el tipo REAL (`task_scheduler::Task`).
    fn tarea(id: &str, estado: State, node: &str, lease: Option<u64>) -> Task {
        Task {
            id: id.to_string(),
            kind: "test.daemon".to_string(),
            priority: 1,
            payload: json!({ "x": 1 }),
            state: estado,
            attempts: 0,
            max_attempts: 2,
            deps: vec![],
            res: Resources::default(),
            created_at: 1,
            started_at: None,
            finished_at: None,
            error: None,
            result: None,
            node: node.to_string(),
            resume_after: None,
            lease_expira: lease,
            motivo_pausa: None,
            redistributions: 0,
            previous_node: String::new(),
            redistribution_reason: String::new(),
        }
    }

    // / Raise a daemon with the REAL queue captured in this thread.
    ///
    /// `state_dir::state_dir_de_test()` aísla la cola **por hilo** ⇒ el hilo
    // / that serves the socket would see an empty queue. That is why it is injected here
    /// la cola real (misma API `task_scheduler`) como proveedor.
    fn daemon_con_cola_real(dir: &Path) -> Arc<DaemonSocket> {
        let cola = crate::task_scheduler::list();
        Arc::new(DaemonSocket::bind_con_cola(dir, move || cola.clone()).expect("bind del daemon"))
    }

    // --- Criterion 1: two daemons on the same state_dir ------------------

    # [test]
    fn el_segundo_daemon_no_arranca_sobre_el_mismo_state_dir() {
        let dir = dir_de_test("lock");
        let _limpieza = Limpiador(dir.clone());

        let _l1 = InstanceLock::acquire(&dir).expect("el primer daemon toma el lock");
        let e = InstanceLock::acquire(&dir).expect_err("el segundo daemon NO debe arrancar");
        match &e {
            DaemonError::LockTaken { .. } => {}
            otro => panic!("se esperaba LockTaken, se obtuvo {otro:?}"),
        }
        let msg = e.to_string();
        assert!(
            msg.contains("otro daemon"),
            "el error debe ser claro: {msg}"
        );
    }

    # [test]
    fn el_segundo_daemon_no_puede_abrir_el_socket() {
        let dir = dir_de_test("lock-socket");
        let _limpieza = Limpiador(dir.clone());

        let _d1 = DaemonSocket::bind(&dir).expect("el primer daemon arranca");
        let e = DaemonSocket::bind(&dir).expect_err("el segundo daemon NO debe arrancar");
        assert!(matches!(e, DaemonError::LockTaken { .. }), "{e:?}");
    }

    # [test]
    fn el_lock_se_libera_al_soltar_el_guard() {
        let dir = dir_de_test("lock-drop");
        let _limpieza = Limpiador(dir.clone());

        let l = InstanceLock::acquire(&dir).expect("lock");
        assert!(l.path().exists(), "el fichero de lock debe existir");
        drop(l);
        assert!(
            !dir.join(LOCK_FILE).exists(),
            "al soltar el guard el lock debe desaparecer"
        );
        // And another daemon can take over.
        let _l2 = InstanceLock::acquire(&dir).expect("el lock queda libre");
    }

    # [test]
    fn un_lock_caducado_se_puede_tomar_el_relevo() {
        let dir = dir_de_test("lock-stale");
        let _limpieza = Limpiador(dir.clone());

        // Lock of a DEAD daemon (asked that it does not exist).
        fs::write(
            dir.join(LOCK_FILE),
            json!({ "pid": 4294967u32, "started_at": 0 }).to_string(),
        )
        .expect("escribir lock caducado");
        let l = InstanceLock::acquire(&dir).expect("un lock caducado no debe bloquear");
        assert_eq!(l.pid(), std::process::id());
    }

    // --- The socket is cleaned ---------------------------------------------

    # [test]
    fn el_socket_se_limpia_al_soltar_el_daemon() {
        let dir = dir_de_test("socket-drop");
        let _limpieza = Limpiador(dir.clone());

        let d = DaemonSocket::bind(&dir).expect("bind");
        assert!(d.socket_path().exists(), "el socket debe existir");
        let socket = d.socket_path().to_path_buf();
        drop(d);
        assert!(
            !socket.exists(),
            "al soltar el daemon el socket debe desaparecer"
        );
        assert!(
            !dir.join(LOCK_FILE).exists(),
            "el lock también debe soltarse"
        );
    }

    # [test]
    fn un_socket_heredado_de_un_daemon_muerto_se_reemplaza() {
        let dir = dir_de_test("socket-stale");
        let _limpieza = Limpiador(dir.clone());

        fs::write(dir.join(SOCKET_FILE), b"resto de un daemon muerto").expect("fichero sucio");
        let d = DaemonSocket::bind(&dir).expect("bind sobre un socket heredado");
        assert!(d.socket_path().exists());
    }

    # [test]
    fn el_socket_no_deja_restos_temporales() {
        let dir = dir_de_test("socket-temporal");
        let _limpieza = Limpiador(dir.clone());

        let d = DaemonSocket::bind(&dir).expect("bind");
        let restos: Vec<String> = fs::read_dir(&dir)
            .expect("leer el dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(&format!(".{SOCKET_FILE}.")))
            .collect();
        assert!(
            restos.is_empty(),
            "el socket temporal no debe quedar en el estado: {restos:?}"
        );
        drop(d);
    }

    // --- Criterion 2: no credential, no API ----------------------------

    # [test]
    fn un_cliente_sin_credencial_es_rechazado() {
        let dir = dir_de_test("sin-credencial");
        let _limpieza = Limpiador(dir.clone());

        let daemon = Arc::new(DaemonSocket::bind(&dir).expect("bind"));
        let h = {
            let d = Arc::clone(&daemon);
            std::thread::spawn(move || d.serve_once())
        };

        let mut c = DaemonClient::connect(daemon.socket_path()).expect("conectar");
        let e = c
            .handshake("")
            .expect_err("sin credencial no debe pasar el handshake");
        assert!(matches!(e, DaemonError::Unauthorized), "{e:?}");

        // And also you can't use the API: the connection is closed.
        let r = c.call(CMD_QUEUED).expect_err("no debe poder hacer RPC");
        assert!(
            matches!(r, DaemonError::Closed | DaemonError::Io { .. }),
            "{r:?}"
        );
        // The client is closed BEFORE joining the server thread: otherwise, the
        // server stays reading until its timeout.
        drop(c);
        let _ = h.join();
    }

    # [test]
    fn un_cliente_con_una_credencial_equivocada_es_rechazado() {
        let dir = dir_de_test("credencial-mala");
        let _limpieza = Limpiador(dir.clone());

        let daemon = Arc::new(DaemonSocket::bind(&dir).expect("bind"));
        let h = {
            let d = Arc::clone(&daemon);
            std::thread::spawn(move || d.serve_once())
        };

        let mut c = DaemonClient::connect(daemon.socket_path()).expect("conectar");
        let e = c
            .handshake("esta-no-es-la-credencial-del-estado")
            .expect_err("una credencial falsa no debe pasar");
        assert!(matches!(e, DaemonError::Unauthorized), "{e:?}");
        drop(c);
        let _ = h.join();
    }

    # [test]
    fn un_cliente_con_credencial_hace_handshake_y_puede_hacer_rpc() {
        let dir = dir_de_test("con-credencial");
        let _limpieza = Limpiador(dir.clone());

        let daemon = Arc::new(DaemonSocket::bind(&dir).expect("bind"));
        let h = {
            let d = Arc::clone(&daemon);
            std::thread::spawn(move || d.serve_once())
        };

        let mut c = DaemonClient::connect_handshake(daemon.socket_path(), daemon.credencial())
            .expect("handshake");
        let resp = c.call(CMD_QUEUED).expect("la RPC debe responder");
        assert_eq!(resp["ok"], json!(true));
        assert_eq!(resp["command"], json!(CMD_QUEUED));
        assert!(resp["result"]["sessions"].is_array());
        drop(c);
        let _ = h.join();
    }

    // --- Criterion 3: All three RPCs return the REAL queue -------------------

    # [test]
    fn list_claimed_sessions_devuelve_la_cola_real() {
        let dir = dir_de_test("claimed");
        let _limpieza = Limpiador(dir.clone());

        // Cola real: se encola y se reparte (nodo asignado => "claimed").
        let id = crate::task_scheduler::submit(
            "test.daemon.claimed",
            json!({ "n": 1 }),
            5,
            vec![],
            Resources::default(),
        );
        let repartidas = crate::task_scheduler::repartir_por_nodo("nodo-a", 10, 600);
        assert!(repartidas.contains(&id), "la tarea debe quedar repartida");

        let cola = crate::task_scheduler::list();
        let resp = construir_respuesta(Comando::ListClaimedSessions, &cola);
        assert_eq!(resp["ok"], json!(true));
        assert_eq!(resp["result"]["count"], json!(1));
        assert_eq!(resp["result"]["sessions"][0]["id"], json!(id));
        assert_eq!(resp["result"]["sessions"][0]["node"], json!("nodo-a"));
        assert_eq!(resp["result"]["sessions"][0]["state"], json!("pending"));
    }

    # [test]
    fn list_queued_sessions_devuelve_la_cola_real() {
        let dir = dir_de_test("queued");
        let _limpieza = Limpiador(dir.clone());

        let id = crate::task_scheduler::submit(
            "test.daemon.queued",
            json!({ "n": 2 }),
            3,
            vec![],
            Resources::default(),
        );
        let cola = crate::task_scheduler::list();
        let resp = construir_respuesta(Comando::ListQueuedSessions, &cola);
        assert_eq!(resp["ok"], json!(true));
        assert_eq!(resp["result"]["count"], json!(1));
        assert_eq!(resp["result"]["sessions"][0]["id"], json!(id));
        assert_eq!(resp["result"]["sessions"][0]["state"], json!("pending"));
        assert_eq!(resp["result"]["sessions"][0]["node"], json!(""));
    }

    # [test]
    fn list_outposts_devuelve_las_tareas_en_vuelo() {
        let dir = dir_de_test("outposts");
        let _limpieza = Limpiador(dir.clone());

        let id = crate::task_scheduler::submit(
            "test.daemon.outpost",
            json!({ "n": 3 }),
            3,
            vec![],
            Resources::default(),
        );
        crate::task_scheduler::repartir_por_nodo("nodo-b", 10, 600);

        let cola = crate::task_scheduler::list();
        let resp = construir_respuesta(Comando::ListOutposts, &cola);
        assert_eq!(resp["ok"], json!(true));
        assert_eq!(resp["result"]["count"], json!(1));
        let outpost = &resp["result"]["outposts"][0];
        assert_eq!(outpost["node"], json!("nodo-b"));
        assert_eq!(outpost["count"], json!(1));
        assert_eq!(outpost["sessions"][0]["id"], json!(id));
        // The definition travels in the response: the consumer knows what he reads.
        assert!(resp["result"]["definition"]
            .as_str()
            .unwrap()
            .contains("NOT MEASURED"));
    }

    # [test]
    fn por_el_socket_llega_la_cola_real() {
        let dir = dir_de_test("e2e");
        let _limpieza = Limpiador(dir.clone());

        let id = crate::task_scheduler::submit(
            "test.daemon.e2e",
            json!({ "n": 7 }),
            4,
            vec![],
            Resources::default(),
        );
        crate::task_scheduler::repartir_por_nodo("nodo-e2e", 10, 600);

        let daemon = daemon_con_cola_real(&dir);
        let h = {
            let d = Arc::clone(&daemon);
            std::thread::spawn(move || d.serve_once())
        };

        let mut c = DaemonClient::connect_handshake(daemon.socket_path(), daemon.credencial())
            .expect("handshake");
        let resp = c.call(CMD_CLAIMED).expect("RPC por el socket");
        assert_eq!(resp["ok"], json!(true));
        assert_eq!(resp["command"], json!(CMD_CLAIMED));
        assert_eq!(resp["result"]["count"], json!(1));
        assert_eq!(resp["result"]["sessions"][0]["id"], json!(id));
        assert_eq!(resp["result"]["sessions"][0]["node"], json!("nodo-e2e"));
        drop(c);
        let _ = h.join();
    }

    # [test]
    fn las_tres_consultas_particionan_la_cola() {
        let cola = vec![
            tarea("t-running", State::Running, "nodo-a", Some(ahora() + 600)),
            tarea(
                "t-claimed-pending",
                State::Pending,
                "nodo-b",
                Some(ahora() + 600),
            ),
            tarea("t-queued", State::Pending, "", None),
            tarea("t-done", State::Done, "nodo-a", None),
        ];

        let claimed = claimed_sessions(&cola);
        let queued = queued_sessions(&cola);
        let out = outposts(&cola);

        // claimed = the 'node' column as is (not filtered by status): the
        // Finished task keeps its node, so that counts too.
        assert_eq!(claimed.len(), 3, "claimed = todo lo que tiene nodo");
        assert!(
            claimed.iter().any(|s| s["id"] == json!("t-done")),
            "una tarea terminada conserva su nodo"
        );
        // queued = pending WITHOUT node: the waiting queue.
        assert_eq!(queued.len(), 1, "queued = pending sin nodo");
        assert_eq!(queued[0]["id"], json!("t-queued"));
        // outposts = the nodes with work IN FLIGHT: 'running' or live lease.
        // 'node-a' has the one that is in progress; 'node-b' has the distribution
        // with live lease (it hasn't booted yet, but its node supports it).
        assert_eq!(out.len(), 2, "outposts = los nodos con trabajo en vuelo");
        let a = out
            .iter()
            .find(|o| o["node"] == json!("nodo-a"))
            .expect("el puesto de nodo-a");
        assert_eq!(a["count"], json!(1));
        assert_eq!(a["sessions"][0]["id"], json!("t-running"));
        let b = out
            .iter()
            .find(|o| o["node"] == json!("nodo-b"))
            .expect("el puesto de nodo-b");
        assert_eq!(b["count"], json!(1));
        assert_eq!(b["sessions"][0]["id"], json!("t-claimed-pending"));
    }

    # [test]
    fn un_trabajo_local_sin_nodo_cuenta_como_outpost_local() {
        let cola = vec![tarea("t-local", State::Running, "", None)];
        let out = outposts(&cola);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["node"], json!(NODO_LOCAL));
        assert_eq!(out[0]["local"], json!(true));
    }

    // --- Unknown request: type error, no panic -------------------

    # [test]
    fn una_peticion_desconocida_da_error_tipado() {
        let e = Comando::parse("list banana sessions").expect_err("debe fallar");
        assert!(matches!(e, DaemonError::UnknownCommand(_)), "{e:?}");
        assert!(e.to_string().contains("banana"), "{e}");
    }

    # [test]
    fn una_peticion_desconocida_por_el_socket_da_error_tipado() {
        let dir = dir_de_test("desconocido");
        let _limpieza = Limpiador(dir.clone());

        let daemon = Arc::new(DaemonSocket::bind(&dir).expect("bind"));
        let h = {
            let d = Arc::clone(&daemon);
            std::thread::spawn(move || d.serve_once())
        };

        let mut c = DaemonClient::connect_handshake(daemon.socket_path(), daemon.credencial())
            .expect("handshake");
        let resp = c.call("create outpost").expect("respuesta");
        assert_eq!(resp["ok"], json!(false));
        assert_eq!(resp["error"]["code"], json!("unknown_command"));
        assert_eq!(resp["command"], json!("create outpost"));
        // The daemon is still alive: it does not panic.
        let resp2 = c.call(CMD_OUTPOSTS).expect("respuesta");
        assert_eq!(resp2["ok"], json!(true));
        drop(c);
        let _ = h.join();
    }

    // --- The state credential -----------------------------------------

    # [test]
    fn la_credencial_reutiliza_el_token_del_cockpit() {
        let dir = dir_de_test("credencial-cockpit");
        let _limpieza = Limpiador(dir.clone());

        let token = "cockpit-token-del-estado-0001";
        fs::write(dir.join(COCKPIT_TOKEN_FILE), token).expect("escribir token");
        let c = credencial_del_estado(&dir).expect("credencial");
        assert_eq!(c, token);
    }

    # [test]
    fn la_credencial_propia_se_genera_con_permisos_0600() {
        let dir = dir_de_test("credencial-propia");
        let _limpieza = Limpiador(dir.clone());

        let c = credencial_del_estado(&dir).expect("credencial");
        assert_eq!(c.len(), 64, "32 bytes en hex");
        let ruta = dir.join(DAEMON_TOKEN_FILE);
        assert!(ruta.exists(), "la credencial propia debe guardarse");
        assert_eq!(modo(&ruta), 0o600, "la credencial propia debe ser 0600");
        // And it's stable between calls.
        assert_eq!(credencial_del_estado(&dir).expect("credencial"), c);
    }

    # [test]
    fn la_comparacion_de_credenciales_es_exacta() {
        assert!(token_valido("abcdef", "abcdef"));
        assert!(!token_valido("abcdef", "abcdeg"));
        assert!(!token_valido("abcdef", "abcde"));
        assert!(!token_valido("abcdef", ""));
        assert!(!token_valido("", ""));
    }

    // --- QUALITY: disk, permissions and symlinks (boss directive) ----------

    # [test]
    fn el_lock_se_crea_en_0600_y_sin_ventana() {
        let dir = dir_de_test("lock-modo");
        let _limpieza = Limpiador(dir.clone());

        let l = InstanceLock::acquire(&dir).expect("lock");
        assert_eq!(
            modo(l.path()),
            0o600,
            "el lock debe ser 0600 desde el principio"
        );
    }

    # [test]
    fn un_enlace_simbolico_en_el_lock_no_se_sigue() {
        let dir = dir_de_test("lock-symlink");
        let _limpieza = Limpiador(dir.clone());

        // A symbolic link CANNOT hijack the lock.
        let victima = dir.join("victima");
        fs::write(&victima, b"no es un lock").expect("fichero victima");
        std::os::unix::fs::symlink(&victima, dir.join(LOCK_FILE)).expect("crear symlink");

        let e = InstanceLock::acquire(&dir).expect_err("el symlink no debe servir de lock");
        assert!(
            matches!(e, DaemonError::Io { .. } | DaemonError::LockTaken { .. }),
            "{e:?}"
        );
        // And the victim's file has NOT been touched.
        assert_eq!(
            fs::read_to_string(&victima).expect("leer victima"),
            "no es un lock"
        );
    }

    # [test]
    fn un_enlace_simbolico_en_la_credencial_no_se_sigue() {
        let dir = dir_de_test("credencial-symlink");
        let _limpieza = Limpiador(dir.clone());

        let victima = dir.join("victima");
        fs::write(&victima, "secreto-de-otro-usuario-1234567890").expect("fichero victima");
        std::os::unix::fs::symlink(&victima, dir.join(COCKPIT_TOKEN_FILE)).expect("crear symlink");

        // The symlink credential is NOT used: your own is generated.
        let c = credencial_del_estado(&dir).expect("credencial");
        assert_ne!(c, "secreto-de-otro-usuario-1234567890");
        assert_eq!(modo(&dir.join(DAEMON_TOKEN_FILE)), 0o600);
    }

    # [test]
    fn el_socket_queda_en_0600() {
        let dir = dir_de_test("socket-modo");
        let _limpieza = Limpiador(dir.clone());

        let d = DaemonSocket::bind(&dir).expect("bind");
        assert_eq!(modo(d.socket_path()), 0o600, "el socket debe ser 0600");
    }

    # [test]
    fn un_peer_inactivo_no_retiene_al_daemon_para_siempre() {
        let dir = dir_de_test("timeout");
        let _limpieza = Limpiador(dir.clone());

        let mut daemon = DaemonSocket::bind(&dir).expect("bind");
        daemon.set_timeout_lectura(Duration::from_millis(200));
        let daemon = Arc::new(daemon);
        let h = {
            let d = Arc::clone(&daemon);
            std::thread::spawn(move || {
                // The client connects but does NOT send anything: the daemon has
                // than cutting it alone (never an infinite wait).
                d.serve_once()
            })
        };

        let _c = DaemonClient::connect(daemon.socket_path()).expect("conectar");
        let r = h.join().expect("hilo del servidor");
        assert!(
            matches!(r, Err(DaemonError::Timeout { .. })),
            "el timeout debe ser un error tipado: {r:?}"
        );
    }
}
