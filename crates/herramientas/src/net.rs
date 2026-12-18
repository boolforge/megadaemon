// ! The network of the tools: HTTP, TCP and DNS.
//!
//! WHY CURL AND NOT A LIBRARY
//! --------------------------
// ! The crate has zero external dependencies, so there is no HTTP client in
// ! Item.  The daemon already solved this the same way: the crate
//! `megadaemon-webhttp` speaks plain HTTP/1.1 and the DEVICE plugs its own
//! transport (the `curl` of the phone, whose TLS fingerprint Cloudflare
//! accepts).  These tools run on the PC of the owner, where `curl` is always
//! there, so `curl` is the transport of TLS.
//!
//! THE SECRETS
//! ------------
//! A header may carry a credential (the API key of the daemon).  It NEVER
//! goes to the argv of a process (it would be visible in `ps`): it goes to
//! a file with mode 0600 that `curl` reads with `-K`, exactly like the
//! installer and the mirrors do.
//!
//! THE BODY OF A BIG REQUEST
//! -------------------------
//! MEASURED (2026-11-22, the S21 Ultra): Linux caps every ARGUMENT at
//! 128 KB (`MAX_ARG_STRLEN`).  The upload of a binary to the phone sends a
//! command of ~110 KB, so its body CANNOT travel in the argv: it goes in a
//! FILE and `curl` reads it with `--data-binary @file`.  The HTTP body
//! itself has no such limit.

use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

// / The counter of the temporary config files (one per process and call).
static CONTADOR: AtomicU64 = AtomicU64::new(0);

// / The answer of an HTTP request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    // / The status code (0 when there was no connection at all).
    pub code: u32,
    // / What the process wrote to stdout.
    pub body: String,
    // / The headers of the answer (the `Location` of a Drive upload session).
    pub headers: String,
}

impl Reply {
    /// A reply without connection.
    pub fn sin_conexion() -> Reply {
        Reply {
            code: 0,
            body: String::new(),
            headers: String::new(),
        }
    }

    /// Whether the answer is a 2xx.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.code)
    }
}

// / The body of a request.
#[derive(Clone, Copy, Debug)]
pub enum Body<'a> {
    /// No body at all.
    Empty,
    /// A text body.
    Text(&'a str),
    /// The body is the content of a file (it has no size limit).
    File(&'a Path),
    /// A form (`application/x-www-form-urlencoded`).
    Form(&'a [(String, String)]),
}

// / The maximum number of bytes of a body that are read (the same cap as the
// Python tools: the doctor only needs the beginning of the answer).
pub const MAX_BODY: usize = 4096;

// /A GET request.  It follows the redirections (like the Python tools did).
pub fn get(url: &str, headers: &[(String, String)], timeout_s: u64) -> Reply {
    recortar(request("GET", url, Body::Empty, headers, timeout_s, true))
}

// /A POST request.  It does NOT follow the redirections: the doctor has to
/// SEE them (a 301 of http to https is the answer it explains).
pub fn post(url: &str, body: &str, headers: &[(String, String)], timeout_s: u64) -> Reply {
    recortar(request("POST", url, Body::Text(body), headers, timeout_s, false))
}

// /A GET request with the WHOLE body (the Drive listing does not fit in the cap).
pub fn get_completo(url: &str, headers: &[(String, String)], timeout_s: u64) -> Reply {
    request("GET", url, Body::Empty, headers, timeout_s, true)
}

// /A POST request with the WHOLE body.
pub fn post_completo(url: &str, body: &str, headers: &[(String, String)], timeout_s: u64) -> Reply {
    request("POST", url, Body::Text(body), headers, timeout_s, false)
}

// /A POST request whose body is a FILE (the limit of the argv does not apply).
pub fn post_fichero(
    url: &str,
    ruta: &Path,
    headers: &[(String, String)],
    timeout_s: u64,
) -> Reply {
    request("POST", url, Body::File(ruta), headers, timeout_s, false)
}

// /A PUT request whose body is a FILE (a chunk of a Drive upload).
pub fn put_fichero(url: &str, ruta: &Path, headers: &[(String, String)], timeout_s: u64) -> Reply {
    request("PUT", url, Body::File(ruta), headers, timeout_s, false)
}

// /A PUT request whose body are BYTES (a chunk of a Drive upload).
///
/// The bytes travel by the stdin of curl (`--data-binary @-`): the phone
/// has no room for a temporary file of 8 MiB per piece.
pub fn put_bytes(
    url: &str,
    datos: &[u8],
    headers: &[(String, String)],
    timeout_s: u64,
) -> Reply {
    let cfg = match escribir_config(headers) {
        Ok(c) => c,
        Err(_) => return Reply::sin_conexion(),
    };
    let cabeceras = match escribir_cabeceras() {
        Ok(c) => c,
        Err(_) => {
            if let Some(c) = cfg {
                let _ = std::fs::remove_file(c);
            }
            return Reply::sin_conexion();
        }
    };
    let mut cmd = Command::new("curl");
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_s.to_string())
        .arg("-w")
        .arg("\n%{http_code}")
        .arg("--dump-header")
        .arg(&cabeceras)
        .arg("-X")
        .arg("PUT")
        .arg("--data-binary")
        .arg("@-");
    if let Some(c) = &cfg {
        cmd.arg("-K").arg(c);
    }
    cmd.arg("--").arg(url);
    let mut hijo = match cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
        Ok(h) => h,
        Err(_) => {
            if let Some(c) = cfg {
                let _ = std::fs::remove_file(c);
            }
            let _ = std::fs::remove_file(&cabeceras);
            return Reply::sin_conexion();
        }
    };
    if let Some(mut entrada) = hijo.stdin.take() {
        let _ = entrada.write_all(datos);
    }
    let salida = hijo.wait_with_output();
    if let Some(c) = cfg {
        let _ = std::fs::remove_file(c);
    }
    let cab = std::fs::read_to_string(&cabeceras).unwrap_or_default();
    let _ = std::fs::remove_file(&cabeceras);
    let salida = match salida {
        Ok(s) => s,
        Err(_) => return Reply::sin_conexion(),
    };
    if !salida.status.success() {
        return Reply::sin_conexion();
    }
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    let (cuerpo, codigo) = match texto.rsplit_once('\n') {
        Some((c, k)) => (c.to_string(), k.trim().to_string()),
        None => (texto.clone(), String::new()),
    };
    Reply {
        code: codigo.parse::<u32>().unwrap_or(0),
        body: cuerpo,
        headers: cab,
    }
}

// /A POST request with a form body (the OAuth refresh of a token).
pub fn post_formulario(
    url: &str,
    campos: &[(String, String)],
    headers: &[(String, String)],
    timeout_s: u64,
) -> Reply {
    request("POST", url, Body::Form(campos), headers, timeout_s, false)
}

// /The HTTP request.
///
/// The answer keeps the HEADERS too: the Drive upload session is opened with
/// a POST whose answer carries the `Location` of the session.
pub fn request(
    metodo: &str,
    url: &str,
    cuerpo: Body<'_>,
    headers: &[(String, String)],
    timeout_s: u64,
    seguir: bool,
) -> Reply {
    let cfg = match escribir_config(headers) {
        Ok(c) => c,
        Err(_) => return Reply::sin_conexion(),
    };
    let cabeceras = match escribir_cabeceras() {
        Ok(c) => c,
        Err(_) => {
            if let Some(c) = cfg {
                let _ = std::fs::remove_file(c);
            }
            return Reply::sin_conexion();
        }
    };
    let mut cmd = Command::new("curl");
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_s.to_string())
        .arg("-w")
        .arg("\n%{http_code}")
        .arg("--dump-header")
        .arg(&cabeceras);
    if seguir {
        cmd.arg("-L");
    }
    if let Some(c) = &cfg {
        cmd.arg("-K").arg(c);
    }
    if metodo != "GET" {
        cmd.arg("-X").arg(metodo);
    }
    match cuerpo {
        Body::Empty => {}
        Body::Text(b) => {
            cmd.arg("--data-binary").arg(b);
        }
        Body::File(ruta) => {
            cmd.arg("--data-binary").arg(format!("@{}", ruta.display()));
        }
        Body::Form(campos) => {
            let datos = urlencode(campos);
            cmd.arg("--data-binary").arg(datos);
        }
    }
    cmd.arg("--").arg(url);

    let salida = cmd.output();
    let limpiar = |ruta: &Option<PathBuf>| {
        if let Some(r) = ruta {
            let _ = std::fs::remove_file(r);
        }
    };
    let salida = match salida {
        Ok(s) => s,
        Err(_) => {
            limpiar(&cfg);
            limpiar(&Some(cabeceras));
            return Reply::sin_conexion();
        }
    };
    limpiar(&cfg);
    let cab = std::fs::read_to_string(&cabeceras).unwrap_or_default();
    limpiar(&Some(cabeceras));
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
    Reply {
        code,
        body: cuerpo,
        headers: cab,
    }
}

// /Downloads a file (with `curl -C -`: a big file is NOT restarted from zero).
///
/// It returns the error of curl when the download fails.
pub fn descarga(
    url: &str,
    destino: &Path,
    headers: &[(String, String)],
    timeout_s: u64,
    reanudar: bool,
) -> Result<(), String> {
    let cfg = match escribir_config(headers) {
        Ok(c) => c,
        Err(e) => return Err(format!("{e}")),
    };
    let mut cmd = Command::new("curl");
    cmd.arg("-sS")
        .arg("-L")
        .arg("--max-time")
        .arg(timeout_s.to_string())
        .arg("-o")
        .arg(destino);
    if reanudar {
        cmd.arg("-C").arg("-");
    }
    if let Some(c) = &cfg {
        cmd.arg("-K").arg(c);
    }
    cmd.arg("--").arg(url);
    let salida = cmd.output();
    if let Some(c) = cfg {
        let _ = std::fs::remove_file(c);
    }
    match salida {
        Ok(s) if s.status.success() => Ok(()),
        Ok(s) => Err(format!(
            "curl devolvió {}: {}",
            s.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&s.stderr).trim()
        )),
        Err(e) => Err(format!("{e}")),
    }
}

// / The HTTP status of a URL (the body is thrown away).
pub fn estado(url: &str, headers: &[(String, String)], timeout_s: u64) -> u32 {
    request("GET", url, Body::Empty, headers, timeout_s, true).code
}

// / Encodes a form (`application/x-www-form-urlencoded`).
pub fn urlencode(campos: &[(String, String)]) -> String {
    let mut out = String::new();
    for (k, v) in campos {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(&escapar_form(k));
        out.push('=');
        out.push_str(&escapar_form(v));
    }
    out
}

// / Escapes one value of a form (the rules of the `application/x-www-form-urlencoded`).
fn escapar_form(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for b in v.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// / Cuts the body of an answer to the cap of the module.
fn recortar(mut r: Reply) -> Reply {
    if r.body.len() > MAX_BODY {
        r.body = r.body.chars().take(MAX_BODY).collect();
    }
    r
}

// / Writes the config file of curl (0600) with the headers.
/// It returns None when there are no headers (no file is needed).
fn escribir_config(headers: &[(String, String)]) -> Result<Option<PathBuf>, std::io::Error> {
    if headers.is_empty() {
        return Ok(None);
    }
    let dir = std::env::temp_dir();
    let ruta = dir.join(format!(
        ".md-curl-{}-{}.cfg",
        std::process::id(),
        CONTADOR.fetch_add(1, Ordering::Relaxed)
    ));
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&ruta)?;
    for (k, v) in headers {
        writeln!(f, "header = \"{}\": {}", escapar(k), escapar(v))?;
    }
    f.flush()?;
    Ok(Some(ruta))
}

// / Writes the file where the headers of the answer are dumped.
fn escribir_cabeceras() -> Result<PathBuf, std::io::Error> {
    let dir = std::env::temp_dir();
    let ruta = dir.join(format!(
        ".md-curl-h-{}-{}.txt",
        std::process::id(),
        CONTADOR.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::File::create(&ruta)?;
    Ok(ruta)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_escape_de_la_cabecera() {
        assert_eq!(escapar("clave"), "clave");
        assert_eq!(escapar("a\"b"), "a\\\"b");
    }

    #[test]
    fn sin_conexion_es_cero() {
        let r = Reply::sin_conexion();
        assert_eq!(r.code, 0);
        assert!(r.body.is_empty());
    }

    #[test]
    fn un_puerto_cerrado_no_responde() {
        // The discard port of the loopback: nothing listens there.
        assert!(!tcp_open("127.0.0.1", 9, 1));
    }

    #[test]
    fn el_dns_de_localhost_resuelve() {
        assert!(resolves("localhost"));
    }

    #[test]
    fn el_formulario_se_escapa() {
        let campos = vec![
            ("client_id".to_string(), "a b".to_string()),
            ("refresh_token".to_string(), "x/y+z".to_string()),
        ];
        assert_eq!(
            urlencode(&campos),
            "client_id=a+b&refresh_token=x%2Fy%2Bz"
        );
    }
}
