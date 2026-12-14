// ! **NDJSON** payload writer: one JSON line per event.
//!
// ! Hard rules:
//!
//! * **Never `std::fs`**: the writer is called INSIDE an interceptor (on the
//!   hooked app thread). `std::fs` can block and panic; here we use
//!   only `libc::open` + `libc::write` (one syscall per line).
// ! * **O_APPEND**: each line is appended at the end; concurrent threads
// !   never overwrite each other.
//! * **One line = one `write`**: the entire line (including `\n`) is written
// !   at once, keeping the file valid NDJSON.
//! * **Re-entry**: our own `open()` triggers the file hook =>
//!   a thread-local guard (`EN_ESCRITURA`) makes that hook ignore it.
//! * **Never deadlock**: the mutex only protects `fd` and counters; inside
// !   the critical section no hooked function is called except
//!   `open` (protected by the guard) and `write` (which we do not hook).

use std::cell::Cell;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

thread_local! {
    /// Re-entry guard: `true` while the writer is active
    // / (hooks check this flag and skip logging).
    static EN_ESCRITURA: Cell<bool> = Cell::new(false);
}

// / Returns whether we are currently inside the writer (checked by hooks).
pub fn en_escritura() -> bool {
    EN_ESCRITURA.with(|c| c.get())
}

// / Internal state of the writer.
#[derive(Default)]
struct Estado {
    /// Open `fd` in `O_APPEND` mode (or `None` if opening failed).
    fd: Option<i32>,
    // / Selected path (the first one that opened).
    ruta: Option<String>,
    // / Last error (for reporting without writing to NDJSON).
    error: Option<String>,
    // / Lines written.
    lineas: u64,
    // / Bytes written.
    bytes: u64,
}

// / The process-wide NDJSON writer.
pub struct Sink {
    estado: Mutex<Estado>,
}

impl Sink {
    fn nuevo() -> Self {
        Sink {
            estado: Mutex::new(Estado::default()),
        }
    }

    // / Returns the global writer instance.
    pub fn global() -> &'static Sink {
        static SINK: OnceLock<Sink> = OnceLock::new();
        SINK.get_or_init(Sink::nuevo)
    }

    // / Locks state without poisoning (a panic inside the writer must not
    // / leave the mutex poisoned for other threads).
    fn lock(&self) -> MutexGuard<'_, Estado> {
        match self.estado.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        }
    }

    // / Opens the NDJSON file: tries candidate paths **in order** and keeps
    // / the first writable one (creating parent directories as needed).
    // / Returns the chosen path.
    pub fn abrir(&self, candidatas: &[String]) -> Result<String, String> {
        let mut ultimo: Option<String> = None;
        for ruta in candidatas {
            if ruta.trim().is_empty() {
                continue;
            }
            let Some((dir, _archivo)) = ruta.rsplit_once('/') else {
                continue;
            };
            if !dir.is_empty() {
                mkdir_p(dir);
            }
            match abrir_append(ruta) {
                Ok(fd) => {
                    let mut e = self.lock();
                    e.fd = Some(fd);
                    e.ruta = Some(ruta.clone());
                    e.error = None;
                    return Ok(ruta.clone());
                }
                Err(err) => ultimo = Some(format!("{ruta}: {err}")),
            }
        }
        let msg = match ultimo {
            Some(u) => format!("no se pudo abrir el NDJSON ({u})"),
            None => "no se pudo abrir el NDJSON (sin rutas candidatas)".to_string(),
        };
        let mut e = self.lock();
        e.error = Some(msg.clone());
        Err(msg)
    }

    /// Writes a single line (already terminated with `\n`).
    pub fn escribir(&self, linea: &str) -> bool {
        EN_ESCRITURA.with(|c| c.set(true));
        let res = self.escribir_interno(linea);
        EN_ESCRITURA.with(|c| c.set(false));
        res
    }

    fn escribir_interno(&self, linea: &str) -> bool {
        let bytes = linea.as_bytes();
        let mut e = self.lock();
        let Some(fd) = e.fd else {
            return false;
        };
        if !write_all(fd, bytes) {
            // The descriptor was closed externally (or disk write failed):
            // record the error and stop writing (never retry in a loop on the
            // app thread).
            e.error = Some("write() falló".to_string());
            return false;
        }
        e.lineas += 1;
        e.bytes += bytes.len() as u64;
        true
    }

    /// Records an event: `cuerpo` contains JSON fields **without** braces
    /// (e.g. `"hook":"red","event":"connect"`).
    pub fn evento(&self, tid: u32, cuerpo: &str) {
        self.escribir(&linea_evento(tid, cuerpo));
    }

    /// Same as [`Sink::evento`], called OUTSIDE a hook: waits for the mutex
    // / if necessary.
    ///
    // / The STARTUP event (reporting the NDJSON path and installed hooks)
    // / must not be dropped, otherwise the payload looks silent even while
    // / actively writing.
    ///
    /// MEASURED (2026-11-23, CI): callers invoked `evento_bloqueante`, which
    /// did not exist => E0599 and the crate failed to compile.
    pub fn evento_bloqueante(&self, tid: u32, cuerpo: &str) {
        self.escribir(&linea_evento(tid, cuerpo));
    }

    // / Active output path (if opened).
    pub fn ruta(&self) -> Option<String> {
        self.lock().ruta.clone()
    }

    // / Last writer error.
    pub fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    // / Number of lines written.
    pub fn lineas(&self) -> u64 {
        self.lock().lineas
    }
}

// / Milliseconds since Unix epoch.
pub fn ahora_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Opens a file in `O_APPEND|O_CREAT|O_WRONLY|O_CLOEXEC` mode.
fn abrir_append(ruta: &str) -> Result<i32, String> {
    // MEASURED (2026-12-01): `open` lives in the BOUNDARY
    // ([`crate::sys::abrir_append`]).
    crate::sys::abrir_append(ruta)
}

/// Writes the entire buffer (retrying on `EINTR`).
fn write_all(fd: i32, buf: &[u8]) -> bool {
    // MEASURED (2026-12-01): `write` lives in the BOUNDARY
    // ([`crate::sys::write_all`]).
    crate::sys::write_all(fd, buf)
}

// / Creates the directory (and ancestors) with mode 0700. Failures are NOT
// / fatal: the writer tries the next candidate path.
fn mkdir_p(dir: &str) -> bool {
    let mut ok = true;
    let mut ruta = String::from("/");
    for parte in dir.split('/') {
        if parte.is_empty() {
            continue;
        }
        if !ruta.ends_with('/') {
            ruta.push('/');
        }
        ruta.push_str(parte);
        // MEASURED (2026-12-01): `mkdir` (and NUL-terminated `CString`) live
        // in the BOUNDARY ([`crate::sys::mkdir_p`]).
        if !crate::sys::mkdir_p(&ruta) {
            ok = false;
        }
    }
    ok
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_one_line_per_event() {
        let dir = format!("/tmp/megadaemon_sink_{}", std::process::id());
        let ruta = format!("{dir}/eventos.ndjson");
        let _ = std::fs::remove_file(&ruta);
        let sink = Sink::nuevo();
        let cand = vec![ruta.clone()];
        assert_eq!(sink.abrir(&cand).unwrap(), ruta);
        sink.evento(7, "\"hook\":\"red\",\"event\":\"connect\"");
        sink.evento(8, "\"hook\":\"sqlite\",\"event\":\"step\"");
        let txt = std::fs::read_to_string(&ruta).unwrap();
        let lineas: Vec<&str> = txt.lines().collect();
        assert_eq!(lineas.len(), 2, "{txt}");
        assert!(lineas[0].contains("\"hook\":\"red\""));
        assert!(lineas[0].contains("\"tid\":7"));
        assert!(lineas[1].contains("\"pid\":"));
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn una_ruta_imposible_da_error_explicito() {
        let sink = Sink::nuevo();
        let cand = vec!["/proc/esto-no-existe/x.ndjson".to_string()];
        assert!(sink.abrir(&cand).is_err());
    }
}

/// Builds the NDJSON event line (including `ts`, `pid`, and `tid`).
fn linea_evento(tid: u32, cuerpo: &str) -> String {
    let ts = ahora_ms();
    // MEASURED (2026-12-01): `getpid` lives in the BOUNDARY
    // ([`crate::sys::pid`]).
    let pid = crate::sys::pid();
    let mut linea = String::with_capacity(cuerpo.len() + 64);
    linea.push_str("{\"ts\":");
    linea.push_str(&ts.to_string());
    linea.push_str(",\"pid\":");
    linea.push_str(&pid.to_string());
    linea.push_str(",\"tid\":");
    linea.push_str(&tid.to_string());
    linea.push(',');
    linea.push_str(cuerpo);
    linea.push('}');
    linea.push('\n');
    linea
}
