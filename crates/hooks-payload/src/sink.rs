// ! **NDJSON** payload writer: one JSON line per event.
//!
// ! Rules (hard):
//!
//! * **Nunca `std::fs`**: el escritor se llama DENTRO de un interceptor (el
//!   hilo de la app hookeada).  `std::fs` puede bloquear y paniquear; aquí
//!   sólo `libc::open` + `libc::write` (una llamada al sistema por línea).
// ! * **O_APPEND**: each line is appended at the end; two threads that write to the
// !   sometimes they don't step on each other.
//! * **Una línea = un `write`**: la línea completa (con su `\n`) se escribe
// !   at once, so the file is always a valid NDJSON.
//! * **Re-entrada**: nuestro propio `open()` dispara el hook de ficheros ⇒
//!   un guardián por hilo (`EN_ESCRITURA`) hace que ese hook se ignore.
//! * **Nunca deadlock**: el mutex sólo protege el `fd` y el contador; dentro
// !   of the critical section no hooked function is called except
//!   `open` (protegido por el guardian) y `write` (que no hookeamos).

use std::cell::Cell;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

thread_local! {
    /// Guardián de re-entrada: `true` mientras el escritor está trabajando
    // / (the hooks look at this flag and turn a deaf ear).
    static EN_ESCRITURA: Cell<bool> = Cell::new(false);
}

// / Are we inside the writer?  (the hooks consult it so as not to recurse)
pub fn en_escritura() -> bool {
    EN_ESCRITURA.with(|c| c.get())
}

// / Internal state of the writer.
#[derive(Default)]
struct Estado {
    /// `fd` abierto en modo `O_APPEND` (o `None` si no se pudo abrir).
    fd: Option<i32>,
    // / Chosen route (the one that could be opened).
    ruta: Option<String>,
    // / Last error (to be able to report it without writing it to the NDJSON).
    error: Option<String>,
    // / Written lines.
    lineas: u64,
    // / Bytes written.
    bytes: u64,
}

// / The NDJSON writer (only one in the entire process).
pub struct Sink {
    estado: Mutex<Estado>,
}

impl Sink {
    fn nuevo() -> Self {
        Sink {
            estado: Mutex::new(Estado::default()),
        }
    }

    // / The global writer.
    pub fn global() -> &'static Sink {
        static SINK: OnceLock<Sink> = OnceLock::new();
        SINK.get_or_init(Sink::nuevo)
    }

    // / Locks the state without poisoning (a panic within the writer does not
    // / can leave the mutex poisoned for the other threads).
    fn lock(&self) -> MutexGuard<'_, Estado> {
        match self.estado.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        }
    }

    // / Open the NDJSON: try the candidate routes **in order** and stay
    // / with the first one that can be opened (creating the directory if you do
    // / lack).  Returns the chosen route.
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

    /// Escribe una línea (ya terminada en `\n`).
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
            // The descriptor was closed from the outside (or the disk failed): it is noted
            // and the writing stops (it is not retried in the loop: the hook is
            // in the app thread).
            e.error = Some("write() falló".to_string());
            return false;
        }
        e.lineas += 1;
        e.bytes += bytes.len() as u64;
        true
    }

    /// Registra un evento: `cuerpo` son los campos JSON **sin** llaves
    /// (p.ej. `"hook":"red","event":"connect"`).
    pub fn evento(&self, tid: u32, cuerpo: &str) {
        self.escribir(&linea_evento(tid, cuerpo));
    }

    /// Igual que [`Sink::evento`] pero llamado FUERA de un hook: se queda
    // / waiting for the mutex if necessary.
    ///
    // / The STARTUP event (which tells which NDJSON path is used and which hooks
    // / were installed) cannot be lost: if it is discarded, the payload
    // / He seems mute even though he is writing.
    ///
    /// MEASURED (2026-11-23, CI): el llamador usaba `evento_bloqueante`, que
    /// no existia => E0599 y el crate no compilaba.
    pub fn evento_bloqueante(&self, tid: u32, cuerpo: &str) {
        self.escribir(&linea_evento(tid, cuerpo));
    }

    // / Path being written to (if any).
    pub fn ruta(&self) -> Option<String> {
        self.lock().ruta.clone()
    }

    // / Writer's last mistake.
    pub fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    // / Number of lines written.
    pub fn lineas(&self) -> u64 {
        self.lock().lineas
    }
}

// /Milliseconds since the Unix era.
pub fn ahora_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Abre un fichero en modo `O_APPEND|O_CREAT|O_WRONLY|O_CLOEXEC`.
fn abrir_append(ruta: &str) -> Result<i32, String> {
    // MEDIDO (2026-12-01): el `open` vive en la FRONTERA
    // ([`crate::sys::abrir_append`]).
    crate::sys::abrir_append(ruta)
}

/// Escribe todo el buffer (reintentando ante `EINTR`).
fn write_all(fd: i32, buf: &[u8]) -> bool {
    // MEDIDO (2026-12-01): el `write` vive en la FRONTERA
    // ([`crate::sys::write_all`]).
    crate::sys::write_all(fd, buf)
}

// / Creates the directory (and its ancestors) with mode 0700. Failures are NOT
// /fatal: The writer will try the next candidate route.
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
        // MEDIDO (2026-12-01): el `mkdir` (y el `CString` con su NUL) viven
        // en la FRONTERA ([`crate::sys::mkdir_p`]).
        if !crate::sys::mkdir_p(&ruta) {
            ok = false;
        }
    }
    ok
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn escribe_una_linea_por_evento() {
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

    # [test]
    fn una_ruta_imposible_da_error_explicito() {
        let sink = Sink::nuevo();
        let cand = vec!["/proc/esto-no-existe/x.ndjson".to_string()];
        assert!(sink.abrir(&cand).is_err());
    }
}

/// Construye la linea NDJSON de un evento (con `ts`, `pid` y `tid`).
fn linea_evento(tid: u32, cuerpo: &str) -> String {
    let ts = ahora_ms();
    // MEDIDO (2026-12-01): el `getpid` vive en la FRONTERA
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
