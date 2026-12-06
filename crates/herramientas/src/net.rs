// ! The network of the tools: HTTP, TCP and DNS.
//!
// ! WHY CURL AND NOT A LIBRARY
//! --------------------------
// ! The crate has zero external dependencies, so there is no HTTP client in
// ! Item.  The daemon already solved this the same way: the crate
//! `megadaemon-webhttp` speaks plain HTTP/1.1 and the DEVICE plugs its own
//! transport (the `curl` of the phone, whose TLS fingerprint Cloudflare
//! accepts).  These tools run on the PC of the owner, where `curl` is always
//! there, so `curl` is the transport of TLS.
//!
// ! THE SECRETS
//! ------------
// ! A header may carry a credential (the API key of the daemon).  It NEVER
//! goes to the argv of a process (it would be visible in `ps`): it goes to
//! a file with mode 0600 that `curl` reads with `-K`, exactly like the
// ! installer and the mirrors do.

use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

// / The answer of an HTTP request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    // / The status code (0 when there was no connection at all).
    pub code: u32,
    // / The body of the answer (the first bytes of it).
    pub body: String,
}

impl Reply {
    /// A reply without connection.
    pub fn sin_conexion() -> Reply {
        Reply {
            code: 0,
            body: String::new(),
        }
    }
}

// / The maximum number of bytes of a body that are read (the same cap as the
// / Python tools: the doctor only needs the beginning of the answer).
pub const MAX_BODY: usize = 4096;

// /A GET request.  It follows the redirections (like the Python tools did).
pub fn get(url: &str, headers: &[(String, String)], timeout_s: u64) -> Reply {
    request("GET", url, None, headers, timeout_s, true)
}

// /A POST request.  It does NOT follow the redirections: the doctor has to
/// SEE them (a 301 of http to https is the answer it explains).
pub fn post(url: &str, body: &str, headers: &[(String, String)], timeout_s: u64) -> Reply {
    request("POST", url, Some(body), headers, timeout_s, false)
}

// /The HTTP request.
pub fn request(
    metodo: &str,
    url: &str,
    cuerpo: Option<&str>,
    headers: &[(String, String)],
    timeout_s: u64,
    seguir: bool,
) -> Reply {
    let cfg = match escribir_config(headers) {
        Ok(c) => c,
        Err(_) => return Reply::sin_conexion(),
    };
    let mut cmd = Command::new("curl");
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_s.to_string())
        .arg("-w")
        .arg("\n%{http_code}");
    if seguir {
        cmd.arg("-L");
    }
    if let Some(c) = &cfg {
        cmd.arg("-K").arg(c);
    }
    if metodo == "POST" {
        cmd.arg("-X").arg("POST");
        if let Some(b) = cuerpo {
            cmd.arg("--data-binary").arg(b);
        }
    }
    cmd.arg("--").arg(url);

    let salida = cmd.output();
    let cfg_limpia = cfg;
    let salida = match salida {
        Ok(s) => s,
        Err(_) => {
            if let Some(c) = cfg_limpia {
                let _ = std::fs::remove_file(c);
            }
            return Reply::sin_conexion();
        }
    };
    if let Some(c) = cfg_limpia {
        let _ = std::fs::remove_file(c);
    }
    // curl failed (no route, no DNS, no TLS): there is no connection.
    if !salida.status.success() {
        return Reply::sin_conexion();
    }
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    let (cuerpo, codigo) = match texto.rsplit_once('\n') {
        Some((c, k)) => (c.to_string(), k.trim().to_string()),
        None => (texto.clone(), String::new()),
    };
    let code = codigo.parse::<u32>().unwrap_or(0);
    let cuerpo = if cuerpo.len() > MAX_BODY {
        cuerpo.chars().take(MAX_BODY).collect()
    } else {
        cuerpo
    };
    Reply { code, body: cuerpo }
}

// / Writes the config file of curl (0600) with the headers.
// / It returns None when there are no headers (no file is needed).
fn escribir_config(headers: &[(String, String)]) -> Result<Option<PathBuf>, std::io::Error> {
    if headers.is_empty() {
        return Ok(None);
    }
    let dir = std::env::temp_dir();
    let ruta = dir.join(format!(".md-curl-{}.cfg", std::process::id()));
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&ruta)?;
    for (k, v) in headers {
        writeln!(f, "header = \"{}\": {}\"", escapar(k), escapar(v))?;
    }
    f.flush()?;
    Ok(Some(ruta))
}

// / Escapes the value of a header for the config file of curl.
fn escapar(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

// / Whether a TCP port answers (the LAN of the phone).
pub fn tcp_open(host: &str, port: u16, timeout_s: u64) -> bool {
    let addrs = match (host, port).to_socket_addrs() {
        Ok(a) => a.collect::<Vec<_>>(),
        Err(_) => return false,
    };
    for a in addrs {
        if let Ok(s) = TcpStream::connect_timeout(&a, Duration::from_secs(timeout_s)) {
            let _ = s.shutdown(std::net::Shutdown::Both);
            return true;
        }
    }
    false
}

// / Whether a host resolves (the DNS of the relay).
pub fn resolves(host: &str) -> bool {
    match (host, 0u16).to_socket_addrs() {
        Ok(mut it) => it.next().is_some(),
        Err(_) => false,
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_escape_de_la_cabecera() {
        assert_eq!(escapar("clave"), "clave");
        assert_eq!(escapar("a\"b"), "a\\\"b");
    }

    # [test]
    fn sin_conexion_es_cero() {
        let r = Reply::sin_conexion();
        assert_eq!(r.code, 0);
        assert!(r.body.is_empty());
    }

    # [test]
    fn un_puerto_cerrado_no_responde() {
        // The discard port of the loopback: nothing listens there.
        assert!(!tcp_open("127.0.0.1", 9, 1));
    }

    # [test]
    fn el_dns_de_localhost_resuelve() {
        assert!(resolves("localhost"));
    }
}
