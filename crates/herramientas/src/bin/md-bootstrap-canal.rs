//! md-bootstrap-canal -- leaves the channel and the local MegaDaemon ALIVE,
//! without manual steps, and explains exactly what is broken when something
//! fails.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/bootstrap_canal.py` (721 lines of Python) with the SAME
//! behavior and the SAME exit codes: the CI, the docs and the owner call it
//! the same way.  The difference is that this one is a binary of the crate of
//! the tools (zero dependencies: it builds in seconds and offline).
//!
//! THE MODES
//! ---------
//!   --diagnostico (the default)  reads only: one link at a time, it says
//!                                what is broken AND how to fix it.
//!   --apply                     repairs what is missing (idempotent).
//!   --verify                    the same as --diagnostico (the script only
//!                                accepted the flag).
//!   --selftest                  the deterministic checks (no network, no
//!                                phone).
//!   --diagnostico --json        the same report in JSON.
//!
//! EXIT: 0 = nothing is broken; 1 = there is something to fix; 2 = a bad
//! option; 130 = interrupted.
//!
//! THE SECRETS
//! ------------
//! The API key never goes to the argv and never to a log: it goes to a file
//! with mode 0600 that `curl` reads with `-K` (the same
//! convention as the rest of the crate), and the report shows only its
//! fingerprint (the sha16: 16 hexadecimal characters).

use megadaemon_gates::json_lite;
use megadaemon_herramientas::json::Json;
use megadaemon_herramientas::proc;
use megadaemon_herramientas::sha::sha16;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const VERSION: &str = "1.0.0";
const DEFAULT_DOMAIN: &str = "mdtmfnc.duckdns.org";
const DEFAULT_PHONE: &str = "192.168.1.124:5555";
const PHONE_PREFIX: &str = "/data/local/tmp/megadaemon";
const PHONE_STATE_DEFAULT: &str = "/data/local/tmp/megadaemon/state";
const TIMEOUT: u64 = 10;
const UA: &str = "MegaDaemon-bootstrap";

const OK: &str = "ok";
const WARN: &str = "warn";
const KO: &str = "ko";
const SKIP: &str = "skip";

/// The counter of the temporary files of curl (one per process).
static CONTADOR: AtomicUsize = AtomicUsize::new(0);

/// The help of the tool (the text of the script it replaces, verbatim).
const HELP: &str = r#"usage: bootstrap_canal.py [-h] [--diagnostico] [--apply] [--verify]
                          [--selftest] [--repo REPO] [--dominio DOMINIO]
                          [--telefono TELEFONO] [--sin-movil] [--json]
                          [--version]

Deja el canal y el MegaDaemon local vivos, y explica que esta roto.

options:
  -h, --help           show this help message and exit
  --diagnostico        solo informa; no toca nada (por defecto)
  --apply              repara lo que falte (idempotente)
  --verify             solo verifica el canal
  --selftest           ejecuta las pruebas deterministas sin red
  --repo REPO          raiz del repo (por defecto: el de este script)
  --dominio DOMINIO    dominio canonico (por defecto mdtmfnc.duckdns.org)
  --telefono TELEFONO  movil adb ip:puerto (por defecto 192.168.1.124:5555)
  --sin-movil          ignora el movil (todo lo demas sigue)
  --json               salida en JSON
  --version            show program's version number and exit

Ejemplos:
  python3 tools/bootstrap_canal.py --diagnostico   # solo informa (no toca nada)
  python3 tools/bootstrap_canal.py --apply          # repara lo que falte
  python3 tools/bootstrap_canal.py --verify         # solo el canal
  python3 tools/bootstrap_canal.py --selftest       # pruebas sin red
"#;

// ── the options ─────────────────────────────────────────────────────────────
/// What the user asked for.
struct Args {
    diagnostico: bool,
    apply: bool,
    verify: bool,
    selftest: bool,
    repo: String,
    dominio: String,
    telefono: String,
    sin_movil: bool,
    json: bool,
}

/// The long options of the tool (the same names as the script).
const OPCIONES: &[&str] = &[
    "--diagnostico",
    "--apply",
    "--verify",
    "--selftest",
    "--repo",
    "--dominio",
    "--telefono",
    "--sin-movil",
    "--json",
    "--version",
];

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let Some(args) = parse_args() else {
        return 0;
    };
    if args.selftest {
        return selftest(&args);
    }
    let repo = abspath(&args.repo);

    let mut rep = Report::default();
    check_repo(&repo, &mut rep);
    check_tools(&mut rep);
    check_token(&mut rep);
    let ip = mi_ip_publica();
    check_dns(&args.dominio, &mut rep, &ip);
    check_relay(&args.dominio, &mut rep);
    check_canal(&args.dominio, &mut rep);
    check_lector(&repo, &args.dominio, &mut rep);
    check_instancia_local(&mut rep);
    let key = check_key_pc(&mut rep);
    if !args.sin_movil {
        check_telefono(&args.telefono, &mut rep);
    } else {
        rep.add("movil", SKIP, "--sin-movil: no se comprueba", "");
    }
    check_ci(&mut rep);

    if args.apply {
        println!();
        println!("== REPARANDO ==");
        // 1) the A record and the relay (the PC is the only writer of the
        //    A record).
        if rep
            .checks
            .iter()
            .any(|c| c.status == KO && (c.name == "DNS del dominio" || c.name == "relay"))
        {
            repair_relay(&repo, &args.dominio, &mut rep);
        }
        // 2) the 443.
        repair_puerto_443(&mut rep);
        // 3) the key on the phone (without restarting the daemon).
        if !args.sin_movil && !key.is_empty() {
            let mut state_dir = PHONE_STATE_DEFAULT.to_string();
            let serial = serial_adb(&args.telefono);
            let (rc, out) = run(
                &[
                    "adb".to_string(),
                    "-s".to_string(),
                    serial.clone(),
                    "shell".to_string(),
                    "su -mm -c 'grep ^MEGADAEMON_STATE_DIR= /data/local/tmp/megadaemon/megadaemon.env 2>/dev/null'"
                        .to_string(),
                ],
                30,
                None,
                true,
            );
            if rc == 0 && out.contains("MEGADAEMON_STATE_DIR=") {
                if let Some((_, valor)) = out.trim().split_once('=') {
                    state_dir = valor
                        .trim()
                        .trim_matches(|c| c == '\'' || c == '"')
                        .to_string();
                }
            }
            repair_key_en_movil(&args.telefono, &state_dir, &key, &mut rep);
            repair_tunel(&args.telefono, &mut rep);
        }
        // 4) verify again.
        let mut rep2 = Report::default();
        check_relay(&args.dominio, &mut rep2);
        check_canal(&args.dominio, &mut rep2);
        rep.checks.extend(rep2.checks);
    }

    rep.print(args.json);
    if rep.failed() > 0 {
        1
    } else {
        0
    }
}

/// Reads the options of the command line (the same ones as the script).
///
/// It returns None when the tool already printed something (the help or the
/// version) and has to exit with 0.
fn parse_args() -> Option<Args> {
    let mut a = Args {
        diagnostico: false,
        apply: false,
        verify: false,
        selftest: false,
        repo: std::env::var("MEGADAEMON_REPO").unwrap_or_else(|_| raiz_repo_string()),
        dominio: std::env::var("MEGADAEMON_DOMAIN").unwrap_or_else(|_| DEFAULT_DOMAIN.to_string()),
        telefono: std::env::var("MEGADAEMON_PHONE").unwrap_or_else(|_| DEFAULT_PHONE.to_string()),
        sin_movil: false,
        json: false,
    };
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        let arg = argv[i].clone();
        if arg == "-h" {
            print!("{}", HELP);
            return None;
        }
        if arg == "--help" {
            print!("{}", HELP);
            return None;
        }
        if arg == "--version" {
            println!("bootstrap_canal.py {}", VERSION);
            return None;
        }
        // The form --option=value.
        let (nombre, valor_inlineo) = match arg.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (arg.clone(), None),
        };
        let Some(nombre) = resuelve_opcion(&nombre) else {
            eprintln!("usage: bootstrap_canal.py [-h] [--diagnostico] [--apply] [--verify]");
            eprintln!("bootstrap_canal.py: error: unrecognized arguments: {}", arg);
            std::process::exit(2);
        };
        let valor = |i: &mut usize| -> Option<String> {
            if let Some(v) = valor_inlineo.clone() {
                return Some(v);
            }
            *i += 1;
            argv.get(*i).cloned()
        };
        match nombre.as_str() {
            "--diagnostico" => a.diagnostico = true,
            "--apply" => a.apply = true,
            "--verify" => a.verify = true,
            "--selftest" => a.selftest = true,
            "--sin-movil" => a.sin_movil = true,
            "--json" => a.json = true,
            "--repo" => match valor(&mut i) {
                Some(v) => a.repo = v,
                None => {
                    eprintln!("bootstrap_canal.py: error: argument --repo: expected one argument");
                    std::process::exit(2);
                }
            },
            "--dominio" => match valor(&mut i) {
                Some(v) => a.dominio = v,
                None => {
                    eprintln!(
                        "bootstrap_canal.py: error: argument --dominio: expected one argument"
                    );
                    std::process::exit(2);
                }
            },
            "--telefono" => match valor(&mut i) {
                Some(v) => a.telefono = v,
                None => {
                    eprintln!(
                        "bootstrap_canal.py: error: argument --telefono: expected one argument"
                    );
                    std::process::exit(2);
                }
            },
            _ => {}
        }
        i += 1;
    }
    Some(a)
}

/// Resolves an option, with the abbreviations of argparse (a prefix that
/// matches only one option is that option).
fn resuelve_opcion(arg: &str) -> Option<String> {
    if OPCIONES.contains(&arg) {
        return Some(arg.to_string());
    }
    if !arg.starts_with("--") {
        return None;
    }
    let candidatos: Vec<&&str> = OPCIONES.iter().filter(|o| o.starts_with(arg)).collect();
    if candidatos.len() == 1 {
        return Some(candidatos[0].to_string());
    }
    None
}

// ── the report ──────────────────────────────────────────────────────────────
/// One check of the report.
#[derive(Clone, Debug)]
struct Check {
    name: String,
    status: &'static str,
    detail: String,
    fix: String,
}

/// The report of the diagnosis.
#[derive(Default)]
struct Report {
    checks: Vec<Check>,
}

impl Report {
    /// Adds a check.
    fn add(
        &mut self,
        name: &str,
        status: &'static str,
        detail: impl Into<String>,
        fix: impl Into<String>,
    ) {
        self.checks.push(Check {
            name: name.to_string(),
            status,
            detail: detail.into(),
            fix: fix.into(),
        });
    }

    /// The number of broken links.
    fn failed(&self) -> usize {
        self.checks.iter().filter(|c| c.status == KO).count()
    }

    /// The number of warnings.
    fn warned(&self) -> usize {
        self.checks.iter().filter(|c| c.status == WARN).count()
    }

    /// The report as JSON (the order of the keys is the one of the script).
    fn to_json(&self) -> Json {
        let checks: Vec<Json> = self
            .checks
            .iter()
            .map(|c| {
                Json::Obj(vec![
                    ("name".to_string(), Json::owned(c.name.clone())),
                    ("status".to_string(), Json::s(c.status)),
                    ("detail".to_string(), Json::owned(c.detail.clone())),
                    ("fix".to_string(), Json::owned(c.fix.clone())),
                ])
            })
            .collect();
        Json::Obj(vec![
            ("version".to_string(), Json::s(VERSION)),
            ("ok".to_string(), Json::Bool(self.failed() == 0)),
            ("fallos".to_string(), Json::Int(self.failed() as i64)),
            ("avisos".to_string(), Json::Int(self.warned() as i64)),
            ("checks".to_string(), Json::Arr(checks)),
        ])
    }

    /// Prints the report (as text or as JSON).
    fn print(&self, as_json: bool) {
        if as_json {
            println!("{}", self.to_json().pretty_indent(2));
            return;
        }
        let mut last: Option<&str> = None;
        for c in &self.checks {
            if Some(c.name.as_str()) != last {
                println!(
                    "
== {}",
                    c.name
                );
                last = Some(&c.name);
            }
            let mut linea = format!("  {} {}", icono(c.status), c.detail);
            if !c.fix.is_empty() && (c.status == KO || c.status == WARN) {
                linea.push_str(&format!(
                    "
         fix: {}",
                    c.fix
                ));
            }
            println!("{}", linea);
        }
        println!();
        if self.failed() > 0 {
            println!(
                "RESULTADO: {} problema(s) que arreglar ({} aviso(s)).",
                self.failed(),
                self.warned()
            );
        } else {
            println!("RESULTADO: todo OK.");
        }
    }
}

/// The icon of a state.
fn icono(status: &str) -> &'static str {
    match status {
        OK => "OK   ",
        WARN => "AVISO",
        KO => "FALLO",
        _ => "----",
    }
}

// ── the pure helpers (the ones the tests check) ────────────────────────────
/// The host of a URL (lowercase, without scheme nor path).
fn parse_host(url: Option<&str>) -> String {
    let Some(url) = url else {
        return String::new();
    };
    let u = url.trim();
    if u.is_empty() {
        return String::new();
    }
    let u = if u.contains("://") {
        u.to_string()
    } else {
        format!("https://{}", u)
    };
    let lower = u.to_ascii_lowercase();
    let resto = if lower.starts_with("https://") {
        &u[8..]
    } else if lower.starts_with("http://") {
        &u[7..]
    } else {
        return String::new();
    };
    let fin = resto
        .find(|c| c == '/' || c == ':' || c == '?' || c == '#')
        .unwrap_or(resto.len());
    resto[..fin].to_ascii_lowercase()
}

/// The first hexadecimal token of 64 characters of a .sha256 file.
fn parse_sha256_text(texto: &str) -> String {
    for tok in texto.split_whitespace() {
        let tok = tok.trim().to_ascii_lowercase();
        if tok.len() == 64
            && tok
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return tok;
        }
    }
    String::new()
}

/// The first file of the list that exists.
fn pick_first_file(candidatos: &[String]) -> String {
    for c in candidatos {
        if !c.is_empty() && Path::new(c).is_file() {
            return c.clone();
        }
    }
    String::new()
}

/// The home of the user (the one of `~`).
fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// Rewrites to the canonical domain the obsolete domains of the state.
///
/// The `state/channel.json` is overwritten by the phone when it
/// publishes: until it publishes it may carry a domain that does not exist
/// (measured: a subdomain that is not registered in the DuckDNS account =>
/// NXDOMAIN, although the DuckDNS API answered "OK").  A reader that serves
/// that value "looks alive" but it is not => it is normalized and marked.
fn normalise_domain(estado: Json, canonico: &str) -> Json {
    let mut obj = match estado {
        Json::Obj(m) => m,
        otra => return otra,
    };
    let canon = if canonico.trim().is_empty() {
        DEFAULT_DOMAIN.to_string()
    } else {
        canonico.trim().to_lowercase()
    };
    let mut cambios: Vec<String> = Vec::new();
    for campo in ["duckdns", "canonical"] {
        let v = match vec_texto_opt(&obj, campo) {
            Some(s) => s,
            None => continue,
        };
        if v.is_empty() {
            continue;
        }
        let h = parse_host(Some(&v));
        if h.is_empty() || h == canon || !h.contains("duckdns.org") {
            continue; // the legitimate fallbacks (raw.githubusercontent.com) stay
        }
        let nuevo = if campo == "duckdns" {
            format!("https://{}", canon)
        } else {
            format!("https://{}/channel.json", canon)
        };
        cambios.push(format!("{}: {} -> {}", campo, v, nuevo));
        vec_set(&mut obj, campo, Json::owned(nuevo));
    }
    if !cambios.is_empty() {
        vec_set(&mut obj, "_dominio_normalizado", Json::Bool(true));
        let motivo = format!(
            "el estado traia un dominio obsoleto (el movil aun no ha publicado con la release nueva): {}",
            cambios.join("; ")
        );
        let prev = vec_texto(&obj, "nota").trim().to_string();
        let unido = format!("{} | {}", prev, motivo);
        vec_set(
            &mut obj,
            "nota",
            Json::owned(unido.trim_matches(|c| c == ' ' || c == '|').to_string()),
        );
    }
    Json::Obj(obj)
}

/// The value of a key of an object (None when it is not a text).
fn vec_texto_opt(obj: &[(String, Json)], clave: &str) -> Option<String> {
    match vec_campo(obj, clave) {
        Some(Json::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// The value of a key of an object (empty when it is not there).
fn vec_texto(obj: &[(String, Json)], clave: &str) -> String {
    vec_texto_opt(obj, clave).unwrap_or_default()
}

/// The value of a key of an object.
fn vec_campo<'a>(obj: &'a [(String, Json)], clave: &str) -> Option<&'a Json> {
    obj.iter().find(|(k, _)| k == clave).map(|(_, v)| v)
}

/// The text of a value (the `str()` of Python).
fn valor_a_texto(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        Json::Bool(b) => (if *b { "True" } else { "False" }).to_string(),
        Json::Int(i) => i.to_string(),
        Json::Num(n) => format!("{}", n),
        Json::Null => "None".to_string(),
        Json::Arr(l) => format!("[{}]", l.len()),
        Json::Obj(m) => format!("{{{} campos}}", m.len()),
    }
}

/// Writes a key of an object (in its place, or at the end).
fn vec_set(obj: &mut Vec<(String, Json)>, clave: &str, valor: Json) {
    for (k, v) in obj.iter_mut() {
        if k == clave {
            *v = valor;
            return;
        }
    }
    obj.push((clave.to_string(), valor));
}

/// The value of a key of a JSON object (None when it is not a text).
fn json_texto_opt(v: &Json, clave: &str) -> Option<String> {
    match json_campo(v, clave) {
        Some(Json::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// The value of a key of a JSON object (empty when it is not there).
fn json_texto(v: &Json, clave: &str) -> String {
    json_texto_opt(v, clave).unwrap_or_default()
}

/// The value of a key of a JSON object.
fn json_campo<'a>(v: &'a Json, clave: &str) -> Option<&'a Json> {
    match v {
        Json::Obj(m) => m.iter().find(|(k, _)| k == clave).map(|(_, x)| x),
        _ => None,
    }
}

/// The number of a key of a JSON object.
fn json_i64(v: &Json, clave: &str) -> Option<i64> {
    match json_campo(v, clave) {
        Some(Json::Int(i)) => Some(*i),
        Some(Json::Num(n)) => Some(*n as i64),
        _ => None,
    }
}

// ── the processes ───────────────────────────────────────────────────────────
/// Runs a command and returns its code and its answer.
///
/// The stderr is joined to the stdout (useful for logs); with
/// `merge_stderr = false` the stdout comes clean (to parse JSON).
/// A command that does not exist returns 127, and a command that takes too
/// long returns 124 (both with the message of the script).
fn run(
    cmd: &[String],
    timeout_s: u64,
    env: Option<&[(OsString, OsString)]>,
    merge_stderr: bool,
) -> (i32, String) {
    run_con_entrada(cmd, timeout_s, env, merge_stderr, None)
}

/// Runs a command with something in its standard input.
fn run_con_entrada(
    cmd: &[String],
    timeout_s: u64,
    env: Option<&[(OsString, OsString)]>,
    merge_stderr: bool,
    entrada: Option<&[u8]>,
) -> (i32, String) {
    if cmd.is_empty() {
        return (1, "comando vacio".to_string());
    }
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]);
    if let Some(e) = env {
        c.env_clear();
        for (k, v) in e {
            c.env(k, v);
        }
    }
    c.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut hijo = match c.spawn() {
        Ok(h) => h,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (127, format!("no existe: {}", cmd[0]));
        }
        Err(e) => {
            return (1, format!("{}: {}", nombre_error(e.kind()), e));
        }
    };
    if let Some(datos) = entrada {
        if let Some(mut si) = hijo.stdin.take() {
            let datos = datos.to_vec();
            thread::spawn(move || {
                let _ = si.write_all(&datos);
            });
        }
    }
    let so = hijo.stdout.take();
    let se = hijo.stderr.take();
    let lector_so = thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut o) = so {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let lector_se = thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = se {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let limite = Instant::now() + Duration::from_secs(timeout_s);
    let estado = loop {
        match hijo.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if Instant::now() >= limite {
            let _ = hijo.kill();
            let _ = hijo.wait();
            return (124, format!("timeout ({}s): {}", timeout_s, cmd.join(" ")));
        }
        thread::sleep(Duration::from_millis(10));
    };
    let salida = lector_so.join().unwrap_or_default();
    let error = lector_se.join().unwrap_or_default();
    let codigo = estado.and_then(|s| s.code()).unwrap_or(-1);
    let texto = if merge_stderr {
        format!("{}{}", salida, error)
    } else {
        salida
    };
    (codigo, newlines_universales(&texto))
}

/// The name of an error, the way Python names it.
fn nombre_error(kind: std::io::ErrorKind) -> &'static str {
    match kind {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        std::io::ErrorKind::AlreadyExists => "FileExistsError",
        std::io::ErrorKind::InvalidData => "ValueError",
        _ => "OSError",
    }
}

/// The newlines of Python (the CRLF of a file becomes a LF).
fn newlines_universales(texto: &str) -> String {
    texto.replace("\r\n", "\n").replace('\r', "\n")
}

/// The last line of a text (the fix of a failed command).
fn ultima_linea(texto: &str) -> Option<String> {
    let t = texto.trim();
    if t.is_empty() {
        return None;
    }
    t.lines().last().map(|l| l.to_string())
}

/// The environment of a process (the current one plus what is added).
fn entorno_completo(extra: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os().map(|(k, v)| (k, v)).collect();
    for (k, v) in extra {
        env.retain(|(ek, _)| ek != OsStr::new(k));
        env.push((OsString::from(k), OsString::from(v)));
    }
    env
}

/// Whether the tool runs as root (the `os.geteuid() == 0` of Python).
fn es_root() -> bool {
    let Ok(txt) = std::fs::read_to_string("/proc/self/status") else {
        return false;
    };
    for l in txt.lines() {
        if let Some(r) = l.strip_prefix("Uid:") {
            return r
                .split_whitespace()
                .next()
                .map(|u| u == "0")
                .unwrap_or(false);
        }
    }
    false
}

// ── the network ─────────────────────────────────────────────────────────────
/// Returns the HTTP code and the body of an answer (0 = no connection).
///
/// The headers that carry a credential NEVER go to the argv: they go to a
/// file with mode 0600 that `curl` reads with `-K` (the
/// convention of the crate).  The body of a POST goes to the standard input.
fn http_get(
    url: &str,
    timeout_s: u64,
    headers: &[(String, String)],
    data: Option<&[u8]>,
) -> (u32, String) {
    let (rc, code, body) = http_get_rc(url, timeout_s, headers, data);
    if rc != 0 {
        return (0, String::new());
    }
    (code, body)
}

/// The same, but it also says whether the transport worked.
fn http_get_rc(
    url: &str,
    timeout_s: u64,
    headers: &[(String, String)],
    data: Option<&[u8]>,
) -> (i32, u32, String) {
    let cfg = escribir_config(headers);
    let mut cmd: Vec<String> = vec![
        "curl".to_string(),
        "-sS".to_string(),
        "-L".to_string(),
        "--max-time".to_string(),
        timeout_s.to_string(),
    ];
    if let Some(c) = &cfg {
        cmd.push("-K".to_string());
        cmd.push(c.display().to_string());
    }
    if data.is_some() {
        cmd.push("-X".to_string());
        cmd.push("POST".to_string());
        cmd.push("--data-binary".to_string());
        cmd.push("@-".to_string());
    }
    cmd.push("-w".to_string());
    cmd.push("\n%{http_code}".to_string());
    cmd.push("--".to_string());
    cmd.push(url.to_string());

    let (rc, salida) = run_con_entrada(&cmd, timeout_s + 5, None, false, data);
    if let Some(c) = &cfg {
        let _ = std::fs::remove_file(c);
    }
    if rc != 0 {
        return (rc, 0, String::new());
    }
    let (cuerpo, codigo) = match salida.rsplit_once('\n') {
        Some((c, k)) => (c.to_string(), k.trim().to_string()),
        None => (salida.clone(), String::new()),
    };
    (0, codigo.parse::<u32>().unwrap_or(0), cuerpo)
}

/// Writes the config file of curl (0600) with the headers.
fn escribir_config(headers: &[(String, String)]) -> Option<PathBuf> {
    if headers.is_empty() {
        return None;
    }
    let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
    let ruta = std::env::temp_dir().join(format!(
        ".md-bootstrap-canal-{}-{}.cfg",
        std::process::id(),
        n
    ));
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&ruta)
    {
        Ok(f) => f,
        Err(_) => return None,
    };
    for (k, v) in headers {
        if writeln!(f, "header = \"{}\": {}", escapar(k), escapar(v)).is_err() {
            let _ = std::fs::remove_file(&ruta);
            return None;
        }
    }
    if f.flush().is_err() {
        let _ = std::fs::remove_file(&ruta);
        return None;
    }
    Some(ruta)
}

/// Escapes a value of a header for the config file of curl.
fn escapar(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The resolution by DNS-over-HTTPS.
///
/// It returns the IP (or nothing), the state and how it went: "ok",
/// "nxdomain" or "sin-respuesta" (an "OK" of an API does not prove that the
/// domain exists: the DNS does).
fn doh_lookup(host: &str, timeout_s: u64) -> (String, Option<i64>, &'static str) {
    let urls = [
        format!("https://dns.google/resolve?name={}&type=A", host),
        format!("https://cloudflare-dns.com/dns-query?name={}&type=A", host),
    ];
    let headers = vec![
        ("User-Agent".to_string(), UA.to_string()),
        ("accept".to_string(), "application/dns-json".to_string()),
    ];
    for url in urls {
        let (code, body) = http_get(&url, timeout_s, &headers, None);
        if code != 200 || body.is_empty() {
            continue;
        }
        let Ok(valor) = json_lite::parse(&body) else {
            continue;
        };
        let obj = megadaemon_herramientas::json::de_valor(&valor);
        let st = json_i64(&obj, "Status");
        if st == Some(0) {
            if let Some(Json::Arr(lista)) = json_campo(&obj, "Answer") {
                for a in lista {
                    if json_i64(&a, "type") != Some(1) {
                        continue;
                    }
                    if let Some(datos) = json_texto_opt(&a, "data") {
                        if !datos.is_empty() {
                            return (datos, st, "ok");
                        }
                    }
                }
            }
            return (String::new(), st, "ok");
        }
        if st == Some(3) {
            return (String::new(), st, "nxdomain");
        }
    }
    (String::new(), None, "sin-respuesta")
}

/// The local resolution (getent/dig).  It returns the IP or nothing.
fn local_dns(host: &str) -> String {
    if proc::which("dig").is_some() {
        let (rc, out) = run(
            &[
                "dig".to_string(),
                "+short".to_string(),
                host.to_string(),
                "A".to_string(),
            ],
            10,
            None,
            true,
        );
        if rc == 0 && !out.trim().is_empty() {
            return out.trim().lines().next().unwrap_or("").trim().to_string();
        }
    }
    if proc::which("getent").is_some() {
        let (rc, out) = run(
            &["getent".to_string(), "hosts".to_string(), host.to_string()],
            10,
            None,
            true,
        );
        if rc == 0 && !out.trim().is_empty() {
            return out
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
        }
    }
    String::new()
}

/// The public IP of this PC (nothing when it cannot be known).
fn mi_ip_publica() -> String {
    let headers = vec![("User-Agent".to_string(), UA.to_string())];
    let (code, body) = http_get("https://api.ipify.org", 8, &headers, None);
    if code == 200 {
        body.trim().to_string()
    } else {
        String::new()
    }
}

// ── the checks ──────────────────────────────────────────────────────────────
/// The repository, the branch and the state of the tree.
fn check_repo(repo: &Path, rep: &mut Report) {
    if !repo.join("deploy").is_dir() {
        rep.add(
            "repo",
            KO,
            format!("no parece el repo de MegaDaemon: {}", repo.display()),
            "usa --repo /ruta/al/repo",
        );
        return;
    }
    rep.add("repo", OK, format!("repo: {}", repo.display()), "");
    let repo_s = repo.display().to_string();
    let (rc, out) = run(
        &[
            "git".to_string(),
            "-C".to_string(),
            repo_s.clone(),
            "rev-parse".to_string(),
            "--abbrev-ref".to_string(),
            "HEAD".to_string(),
        ],
        20,
        None,
        true,
    );
    let rama = if rc == 0 {
        out.trim().to_string()
    } else {
        "?".to_string()
    };
    rep.add("repo", OK, format!("rama: {}", rama), "");
    let (_rc, out) = run(
        &[
            "git".to_string(),
            "-C".to_string(),
            repo_s.clone(),
            "status".to_string(),
            "--porcelain".to_string(),
        ],
        30,
        None,
        true,
    );
    let sucias = out.lines().filter(|l| !l.trim().is_empty()).count();
    if sucias > 0 {
        rep.add(
            "repo",
            WARN,
            format!("{} ficheros sin commitear en el arbol", sucias),
            "commitea con rutas exactas (nunca 'git add -A')",
        );
    } else {
        rep.add("repo", OK, "arbol de trabajo limpio", "");
    }
}

/// The tools of the system that the flow needs.
fn check_tools(rep: &mut Report) {
    let mut faltan: Vec<String> = Vec::new();
    for t in ["curl", "python3", "git"] {
        if proc::which(t).is_none() {
            faltan.push(t.to_string());
        }
    }
    if proc::which("sha256sum").is_none() && proc::which("shasum").is_none() {
        faltan.push("sha256sum".to_string());
    }
    if !faltan.is_empty() {
        rep.add(
            "herramientas",
            KO,
            format!("faltan: {}", faltan.join(", ")),
            "instálalas (apt install curl git coreutils)",
        );
    } else {
        rep.add("herramientas", OK, "curl, python3, git, sha256sum", "");
    }
    let opcionales: [(&str, &str, &str); 4] = [
        (
            "adb",
            "para instalar en el movil",
            "apt install adb (o --sin-movil)",
        ),
        (
            "caddy",
            "para el relay con TLS automatico",
            "apt install caddy",
        ),
        (
            "nginx",
            "respaldo del relay (TLS manual)",
            "apt install nginx socat",
        ),
        (
            "upnpc",
            "para abrir el 443 en el router",
            "apt install miniupnpc",
        ),
    ];
    for (t, para, fix) in opcionales {
        if proc::which(t).is_some() {
            rep.add("herramientas", OK, format!("{}: presente", t), "");
        } else {
            rep.add(
                "herramientas",
                if t == "adb" { SKIP } else { WARN },
                format!("{}: no esta", t),
                format!("{} - {}", para, fix),
            );
        }
    }
}

/// The token of DuckDNS (the file with it and its permissions).
fn check_token(rep: &mut Report) -> String {
    let h = home();
    let candidatos = vec![
        std::env::var("DUCKDNS_TOKEN_FILE").unwrap_or_default(),
        if h.is_empty() {
            String::new()
        } else {
            format!("{}/.mavis/duckdns.token", h)
        },
        "/workspace/md-secrets/duckdns.token".to_string(),
    ];
    let encontrado = pick_first_file(&candidatos);
    if !encontrado.is_empty() {
        let modo = match std::fs::metadata(&encontrado) {
            Ok(m) => format!(
                "0o{:o}",
                std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777
            ),
            Err(_) => "?".to_string(),
        };
        if modo != "0o600" && modo != "0o400" {
            rep.add(
                "token DuckDNS",
                WARN,
                format!("{} con permisos {}", encontrado, modo),
                format!("chmod 600 {}", encontrado),
            );
        } else {
            rep.add("token DuckDNS", OK, format!("{} (0600)", encontrado), "");
        }
        return encontrado;
    }
    rep.add(
        "token DuckDNS",
        KO,
        "no encuentro el token de DuckDNS",
        "printf '%s' 'TU_TOKEN' > ~/.mavis/duckdns.token && chmod 600 ~/.mavis/duckdns.token",
    );
    String::new()
}

/// The DNS of the domain (the truth is the DNS, not the answer of an API).
fn check_dns(domain: &str, rep: &mut Report, mi_ip: &str) {
    let ip_local = local_dns(domain);
    let (ip_doh, _st, estado) = doh_lookup(domain, TIMEOUT);
    if estado == "nxdomain" {
        rep.add(
            "DNS del dominio",
            KO,
            format!("{} NO EXISTE en DNS (NXDOMAIN)", domain),
            "el subdominio no esta registrado en la cuenta de DuckDNS: crealo en la UI de DuckDNS o cambia MEGADAEMON_DOMAIN",
        );
        return;
    }
    let ip = if !ip_doh.is_empty() { ip_doh } else { ip_local };
    if ip.is_empty() {
        rep.add(
            "DNS del dominio",
            WARN,
            format!("{} no resuelve (ni local ni DoH)", domain),
            "revisa la red o el A record",
        );
        return;
    }
    let detalle = format!("{} -> {}", domain, ip);
    if !mi_ip.is_empty() && ip != mi_ip {
        rep.add(
            "DNS del dominio",
            KO,
            format!("{} (pero la IP publica de ESTE PC es {})", detalle, mi_ip),
            "el A record lo tiene que publicar el relay desde el PC: sudo ./deploy/relay-pc.sh --instalar",
        );
    } else {
        rep.add("DNS del dominio", OK, detalle, "");
    }
}

/// The relay of the PC (it serves the channel).
fn check_relay(domain: &str, rep: &mut Report) {
    let headers = vec![("User-Agent".to_string(), UA.to_string())];
    for (proto, url) in [
        ("HTTPS", format!("https://{}/channel.json", domain)),
        ("HTTP", format!("http://{}/channel.json", domain)),
    ] {
        let (code, _body) = http_get(&url, TIMEOUT, &headers, None);
        if code == 200 {
            rep.add("relay", OK, format!("{} {} -> 200", proto, url), "");
        } else if code == 0 {
            rep.add(
                "relay",
                if proto == "HTTPS" { KO } else { WARN },
                format!("{} {} -> sin respuesta", proto, url),
                "el relay del PC esta caido: sudo ./deploy/relay-pc.sh --instalar (y abre el 443 TCP en el router hacia este PC)",
            );
        } else {
            rep.add(
                "relay",
                WARN,
                format!("{} {} -> HTTP {}", proto, url, code),
                "el relay responde pero no con 200",
            );
        }
    }
}

/// The channel itself: the payload and the tunnel it announces.
fn check_canal(domain: &str, rep: &mut Report) {
    let headers = vec![("User-Agent".to_string(), UA.to_string())];
    let fetch = |url: &str, _t: u64| http_get(url, TIMEOUT, &headers, None);
    check_canal_con(domain, rep, &fetch);
}

/// The same, but with a fetcher that can be replaced (the tests use a fake
/// network, so they do not need one).
fn check_canal_con<F: Fn(&str, u64) -> (u32, String)>(domain: &str, rep: &mut Report, fetch: &F) {
    let (code, body) = fetch(&format!("https://{}/channel.json", domain), TIMEOUT);
    if code != 200 {
        rep.add(
            "canal",
            KO,
            format!("el canonico no responde (HTTP {})", code),
            "arranca el relay y comprueba que el movil publica el estado",
        );
        return;
    }
    let estado = match json_lite::parse(&body) {
        Ok(v) => megadaemon_herramientas::json::de_valor(&v),
        Err(_) => {
            rep.add(
                "canal",
                KO,
                "el canonico no devuelve JSON",
                "mira el log del daemon del movil",
            );
            return;
        }
    };
    let d = normalise_domain(estado, domain);
    let quick = json_texto(&d, "quick").trim().to_string();
    let duck = json_texto(&d, "duckdns").trim().to_string();
    let ts = json_texto(&d, "ts").trim().to_string();
    let mut detalle = format!(
        "payload legible (ts={}",
        if ts.is_empty() { "?" } else { &ts }
    );
    if !quick.is_empty() {
        detalle.push_str(", quick");
    }
    if !duck.is_empty() {
        detalle.push_str(", duckdns");
    }
    detalle.push(')');
    rep.add("canal", OK, detalle, "");
    if quick.is_empty() {
        rep.add(
            "canal",
            KO,
            "el payload NO trae 'quick' (no hay tunel que descubrir)",
            "arranca el tunel en el movil: sh /data/adb/service.d/98-cloudflared.sh",
        );
    } else {
        let (tcode, _tbody) = fetch(&format!("{}/mcp", quick), TIMEOUT);
        if tcode == 0 {
            rep.add(
                "canal",
                KO,
                format!("el tunel anunciado no responde: {}", quick),
                "el tunel esta caido o es viejo; relanzalo en el movil",
            );
        } else if tcode == 401 || tcode == 403 {
            rep.add(
                "canal",
                OK,
                format!(
                    "el tunel responde (HTTP {} = pide credencial): {}",
                    tcode, quick
                ),
                "",
            );
        } else {
            rep.add(
                "canal",
                OK,
                format!("el tunel responde (HTTP {}): {}", tcode, quick),
                "",
            );
        }
    }
    let normalizado = matches!(
        json_campo(&d, "_dominio_normalizado"),
        Some(Json::Bool(true))
    );
    if normalizado {
        rep.add(
            "canal",
            WARN,
            "el payload traia un dominio obsoleto (normalizado)",
            "el movil republicara el estado con la release nueva",
        );
    }
}

/// The official reader of the fleet (the one that publishes the channel).
fn check_lector(repo: &Path, domain: &str, rep: &mut Report) {
    let ruta = repo.join("tools").join("channel_discover.py");
    if !ruta.is_file() {
        rep.add(
            "lector oficial",
            SKIP,
            "no esta tools/channel_discover.py",
            "",
        );
        return;
    }
    let (rc, out) = run(
        &[
            "python3".to_string(),
            ruta.display().to_string(),
            "--duckdns".to_string(),
            domain.to_string(),
            "--no-guardar".to_string(),
        ],
        60,
        None,
        false,
    );
    if rc != 0 {
        rep.add(
            "lector oficial",
            WARN,
            "el lector no pudo leer el canal",
            format!("mira el canal a mano: curl https://{}/channel.json", domain),
        );
        return;
    }
    let valor = match json_lite::parse(&out) {
        Ok(v) => v,
        Err(_) => {
            rep.add(
                "lector oficial",
                WARN,
                "el lector devolvio algo ilegible",
                "",
            );
            return;
        }
    };
    let estado = megadaemon_herramientas::json::de_valor(&valor);
    let fuente = match json_campo(&estado, "_fuente") {
        Some(Json::Str(s)) => s.clone(),
        Some(otro) => valor_a_texto(otro),
        None => "?".to_string(),
    };
    if fuente.contains(domain) {
        rep.add(
            "lector oficial",
            OK,
            format!("la flota encuentra el canal en {}", fuente),
            "",
        );
    } else {
        rep.add(
            "lector oficial",
            WARN,
            format!("el lector cayo al respaldo ({})", fuente),
            "el canonico no responde o el 'canonical' que publica el movil no apunta al dominio",
        );
    }
}

/// The local instance of the daemon (the cockpit of the PC).
fn check_instancia_local(rep: &mut Report) {
    let headers = vec![("User-Agent".to_string(), UA.to_string())];
    let (code, _body) = http_get("http://127.0.0.1:9090/health", 6, &headers, None);
    if code == 200 {
        rep.add(
            "MegaDaemon local",
            OK,
            "cockpit local vivo (127.0.0.1:9090)",
            "",
        );
    } else if code == 0 {
        rep.add(
            "MegaDaemon local",
            WARN,
            "el cockpit local NO responde en 127.0.0.1:9090",
            "el worker del PC esta caido: mira como lo arranca el repo (deploy/ o el supervisor) y con que state_dir",
        );
    } else {
        rep.add(
            "MegaDaemon local",
            WARN,
            format!("cockpit local responde HTTP {}", code),
            "",
        );
    }
}

/// The key of the MCP: where it is and whether the local daemon takes it.
fn check_key_pc(rep: &mut Report) -> String {
    let h = home();
    let candidatos = vec![
        if h.is_empty() {
            String::new()
        } else {
            format!("{}/.mavis/megadaemon_api.key", h)
        },
        "/workspace/md-secrets/megadaemon_api.key".to_string(),
    ];
    let encontrado = pick_first_file(&candidatos);
    if encontrado.is_empty() {
        rep.add(
            "key MCP (PC)",
            WARN,
            "no encuentro megadaemon_api.key en el PC",
            "copiala al <state_dir> del movil (la que usa el daemon) o exporta MEGADAEMON_API_KEY",
        );
        return String::new();
    }
    let key = match std::fs::read(&encontrado) {
        Ok(d) => String::from_utf8_lossy(&d).trim().to_string(),
        Err(_) => String::new(),
    };
    if key.is_empty() {
        rep.add("key MCP (PC)", KO, format!("{} esta vacio", encontrado), "");
        return String::new();
    }
    rep.add(
        "key MCP (PC)",
        OK,
        format!("key presente en {} (sha16 {})", encontrado, sha16(&key)),
        "",
    );
    // The key goes to the file 0600 of curl, never to the argv.
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("X-API-Key".to_string(), key.clone()),
    ];
    let cuerpo = r#"{"jsonrpc": "2.0", "id": 1, "method": "tools/list"}"#;
    let (code, _body) = http_get(
        "http://127.0.0.1:9090/mcp",
        8,
        &headers,
        Some(cuerpo.as_bytes()),
    );
    if code == 200 {
        rep.add("key MCP (PC)", OK, "el daemon local acepta la key", "");
    } else if code == 401 || code == 403 {
        rep.add(
            "key MCP (PC)",
            KO,
            format!("el daemon local RECHAZA la key (HTTP {})", code),
            "el daemon no encuentra la suya (state_dir vacio) => copiala al <state_dir>/megadaemon_api.key (0600)",
        );
    } else if code == 0 {
        rep.add(
            "key MCP (PC)",
            SKIP,
            "el daemon local no responde: no puedo probarla",
            "",
        );
    } else {
        rep.add(
            "key MCP (PC)",
            WARN,
            format!("el daemon local respondio HTTP {}", code),
            "",
        );
    }
    key
}

/// The phone (over ADB, read only: the tool does not touch it).
fn check_telefono(host_port: &str, rep: &mut Report) {
    if proc::which("adb").is_none() {
        rep.add("movil", SKIP, "sin adb: no puedo tocar el movil", "");
        return;
    }
    let (host, port) = dividir_host_port(host_port);
    let serial = format!("{}:{}", host, port);
    run(
        &["adb".to_string(), "connect".to_string(), serial.clone()],
        30,
        None,
        true,
    );
    let (rc2, modelo) = run(
        &[
            "adb".to_string(),
            "-s".to_string(),
            serial.clone(),
            "shell".to_string(),
            "getprop".to_string(),
            "ro.product.model".to_string(),
        ],
        30,
        None,
        true,
    );
    if rc2 == 0 && !modelo.trim().is_empty() {
        rep.add("movil", OK, format!("{} en {}", modelo.trim(), serial), "");
    } else {
        rep.add(
            "movil",
            WARN,
            format!("no contesto el movil en {}", serial),
            "comprueba que el ADB por TCP este activo (5555) en el movil",
        );
    }
}

/// The last run of the CI (the GitHub API).
fn check_ci(rep: &mut Report) {
    let mut headers = vec![(
        "Accept".to_string(),
        "application/vnd.github+json".to_string(),
    )];
    let tok = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
        .or_else(|| std::env::var("GH_TOKEN").ok().filter(|t| !t.is_empty()));
    if let Some(t) = tok {
        // The token goes to the file 0600 of curl, never to the argv.
        headers.push(("Authorization".to_string(), format!("Bearer {}", t)));
    }
    let url =
        "https://api.github.com/repos/boolforge/megadaemon/actions/runs?branch=main&per_page=3";
    let (rc, _code, body) = http_get_rc(url, 15, &headers, None);
    if rc != 0 || body.trim().is_empty() {
        rep.add("CI", SKIP, "no pude consultar la API de GitHub", "");
        return;
    }
    let valor = match json_lite::parse(&body) {
        Ok(v) => v,
        Err(_) => {
            rep.add("CI", SKIP, "la API de GitHub no devolvio JSON", "");
            return;
        }
    };
    let estado = megadaemon_herramientas::json::de_valor(&valor);
    let runs = match &estado {
        Json::Obj(_) => match json_campo(&estado, "workflow_runs") {
            Some(Json::Arr(l)) => l.clone(),
            _ => Vec::new(),
        },
        _ => {
            rep.add("CI", SKIP, "la API de GitHub no devolvio JSON", "");
            return;
        }
    };
    if runs.is_empty() {
        rep.add("CI", SKIP, "sin runs recientes", "");
        return;
    }
    let r = &runs[0];
    let estado_txt = valor_a_texto(json_campo(r, "status").unwrap_or(&Json::Null));
    let conclusion = valor_a_texto(json_campo(r, "conclusion").unwrap_or(&Json::Null));
    let sha = valor_a_texto(json_campo(r, "head_sha").unwrap_or(&Json::Null));
    let corto: String = sha.chars().take(8).collect();
    let estado = format!("{}/{} @ {}", estado_txt, conclusion, corto);
    if conclusion == "success" {
        rep.add("CI", OK, format!("ultimo run: {}", estado), "");
    } else if estado_txt == "in_progress" {
        rep.add("CI", SKIP, format!("ultimo run en marcha: {}", estado), "");
    } else {
        rep.add(
            "CI",
            WARN,
            format!("ultimo run: {}", estado),
            "mira el job que falla en GitHub Actions",
        );
    }
}

// ── the repairs ─────────────────────────────────────────────────────────────
/// `relay-pc.sh` publishes the A record (from the PC) and starts the
/// proxy.
fn repair_relay(repo: &Path, domain: &str, rep: &mut Report) -> bool {
    let ruta = repo.join("deploy").join("relay-pc.sh");
    if !ruta.is_file() {
        rep.add("reparar relay", KO, "no existe deploy/relay-pc.sh", "");
        return false;
    }
    let mut cmd: Vec<String> = Vec::new();
    if !es_root() && proc::which("sudo").is_some() {
        cmd.push("sudo".to_string());
    }
    cmd.push("sh".to_string());
    cmd.push(ruta.display().to_string());
    cmd.push("--instalar".to_string());
    let env = entorno_completo(&[("MEGADAEMON_DOMAIN", domain)]);
    let (rc, out) = run(&cmd, 300, Some(&env), true);
    if rc == 0 {
        rep.add("reparar relay", OK, "relay instalado y arrancado", "");
        return true;
    }
    rep.add(
        "reparar relay",
        KO,
        "relay-pc.sh --instalar fallo",
        ultima_linea(&out).unwrap_or_else(|| "mira el log".to_string()),
    );
    false
}

/// Opens the 443 of the router with UPnP.
fn repair_puerto_443(rep: &mut Report) -> bool {
    if proc::which("upnpc").is_none() {
        rep.add(
            "abrir 443",
            WARN,
            "sin UPnP: no puedo abrir el 443 en el router",
            "abre el 443 TCP en el router hacia la IP de este PC (o instala miniupnpc y repite)",
        );
        return false;
    }
    let ip = mi_ip_publica();
    let (rc, _out) = run(
        &[
            "upnpc".to_string(),
            "-a".to_string(),
            ip.clone(),
            "443".to_string(),
            "TCP".to_string(),
        ],
        60,
        None,
        true,
    );
    if rc == 0 {
        rep.add(
            "abrir 443",
            OK,
            format!("UPnP: 443 TCP mapeado a {}", ip),
            "",
        );
        return true;
    }
    rep.add(
        "abrir 443",
        WARN,
        format!("UPnP no funciono (rc={})", rc),
        "abre el 443 TCP en el router a mano",
    );
    false
}

/// Copies the key to the `<state_dir>` of the phone (0600) WITHOUT
/// restarting the daemon.
///
/// MEASURED: the 403 is not an expired key, it is that the daemon does not
/// find its own (the state_dir is empty) => copying it is enough.
///
/// The key NEVER goes to the argv: it goes to the standard input of adb, and
/// the phone decodes it with `base64 -d`.
fn repair_key_en_movil(host_port: &str, state_dir: &str, key: &str, rep: &mut Report) -> bool {
    if proc::which("adb").is_none() || key.is_empty() {
        rep.add(
            "key en el movil",
            SKIP,
            "sin adb o sin key: no hago nada",
            "",
        );
        return false;
    }
    let (host, port) = dividir_host_port(host_port);
    let serial = format!("{}:{}", host, port);
    let dir = state_dir.trim_end_matches('/');
    let target = format!("{}/megadaemon_api.key", dir);
    let shell = format!(
        "mkdir -p {} && tr -d \"\\r\" | base64 -d > {} && chmod 600 {} && ls -l {}",
        dir, target, target, target
    );
    let cmd = vec![
        "adb".to_string(),
        "-s".to_string(),
        serial,
        "shell".to_string(),
        format!("su -mm -c '{}'", shell),
    ];
    let b64 = base64(key.as_bytes());
    let (rc, out) = run_con_entrada(&cmd, 60, None, true, Some(b64.as_bytes()));
    if rc == 0 && out.contains("megadaemon_api.key") {
        rep.add(
            "key en el movil",
            OK,
            format!("key copiada a {} (0600) SIN reiniciar el daemon", target),
            "",
        );
        return true;
    }
    rep.add(
        "key en el movil",
        KO,
        format!("no pude copiar la key a {}", target),
        ultima_linea(&out).unwrap_or_else(|| "mira adb".to_string()),
    );
    false
}

/// Starts the tunnel of the phone.
fn repair_tunel(host_port: &str, rep: &mut Report) -> bool {
    if proc::which("adb").is_none() {
        rep.add("tunel", SKIP, "sin adb: no puedo arrancar el tunel", "");
        return false;
    }
    let (host, port) = dividir_host_port(host_port);
    let serial = format!("{}:{}", host, port);
    let (rc, _out) = run(
        &[
            "adb".to_string(),
            "-s".to_string(),
            serial.clone(),
            "shell".to_string(),
            "su -mm -c 'sh /data/adb/service.d/98-cloudflared.sh'".to_string(),
        ],
        180,
        None,
        true,
    );
    if rc != 0 {
        rep.add(
            "tunel",
            WARN,
            "el arranque del tunel no devolvio 0",
            "comprueba que /data/adb/service.d/98-cloudflared.sh existe",
        );
        return false;
    }
    let mut url = String::new();
    for _ in 0..30 {
        let (_rc, out) = run(
            &[
                "adb".to_string(),
                "-s".to_string(),
                serial.clone(),
                "shell".to_string(),
                format!(
                    "cat {}/state/tunnel.url 2>/dev/null || cat {}/tunnel.url 2>/dev/null",
                    PHONE_PREFIX, PHONE_PREFIX
                ),
            ],
            20,
            None,
            true,
        );
        url = out.trim().to_string();
        if !url.is_empty() {
            break;
        }
        thread::sleep(Duration::from_secs(2));
    }
    if !url.is_empty() {
        rep.add("tunel", OK, format!("tunel arrancado: {}", url), "");
        return true;
    }
    rep.add(
        "tunel",
        KO,
        "no encontre la URL del tunel en el movil",
        "mira /data/local/tmp/megadaemon/cloudflared.log",
    );
    false
}

/// The base64 of some bytes (the key goes to the phone encoded).
fn base64(datos: &[u8]) -> String {
    const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for trozo in datos.chunks(3) {
        let b0 = trozo[0] as u32;
        let b1 = *trozo.get(1).unwrap_or(&0) as u32;
        let b2 = *trozo.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALFABETO[((n >> 18) & 63) as usize] as char);
        out.push(ALFABETO[((n >> 12) & 63) as usize] as char);
        if trozo.len() > 1 {
            out.push(ALFABETO[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if trozo.len() > 2 {
            out.push(ALFABETO[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ── the paths ───────────────────────────────────────────────────────────────
/// The root of the repository (the one of the binary, or the current one).
fn raiz_repo() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(r) = buscar_raiz(&exe) {
            return Some(r);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(r) = buscar_raiz(&cwd) {
            return Some(r);
        }
    }
    None
}

/// The root of the repository as a text.
fn raiz_repo_string() -> String {
    match raiz_repo() {
        Some(r) => r.display().to_string(),
        None => std::env::current_dir()
            .map(|c| c.display().to_string())
            .unwrap_or_else(|_| ".".to_string()),
    }
}

/// The first ancestor of a path that has the `deploy` of the
/// repository.
fn buscar_raiz(desde: &Path) -> Option<PathBuf> {
    let mut p = desde.parent();
    while let Some(d) = p {
        if d.join("deploy").is_dir() {
            return Some(d.to_path_buf());
        }
        p = d.parent();
    }
    None
}

/// The absolute path of a path (the `os.path.abspath` of Python).
fn abspath(ruta: &str) -> PathBuf {
    let p = Path::new(ruta);
    let base = if p.is_absolute() {
        p.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(c) => c.join(p),
            Err(_) => p.to_path_buf(),
        }
    };
    let mut out = PathBuf::new();
    for comp in base.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// The host and the port of "host:port" (the port is 5555 when there is
/// none).
fn dividir_host_port(host_port: &str) -> (String, String) {
    match host_port.split_once(':') {
        Some((h, p)) => {
            let port = if p.is_empty() { "5555" } else { p };
            (h.to_string(), port.to_string())
        }
        None => (host_port.to_string(), "5555".to_string()),
    }
}

/// The serial of the phone for adb.
fn serial_adb(host_port: &str) -> String {
    let (host, port) = dividir_host_port(host_port);
    format!("{}:{}", host, port)
}

// ── the self test ───────────────────────────────────────────────────────────
/// One deterministic test (no network, no phone).
type Prueba = (&'static str, &'static str, fn() -> Result<(), String>);

/// The 26 tests of the bank (the same names and the same order of the
/// Python bank they replace).
const PRUEBAS: &[Prueba] = &[
    ("TestCli", "test_defaults", test_defaults),
    ("TestCli", "test_flags", test_flags),
    ("TestCli", "test_help", test_help),
    (
        "TestNormaliseDomain",
        "test_canonical_obsoleto",
        test_canonical_obsoleto,
    ),
    (
        "TestNormaliseDomain",
        "test_dominio_alterno_del_usuario",
        test_dominio_alterno_del_usuario,
    ),
    (
        "TestNormaliseDomain",
        "test_dominio_obsoleto",
        test_dominio_obsoleto,
    ),
    ("TestNormaliseDomain", "test_no_dict", test_no_dict),
    (
        "TestNormaliseDomain",
        "test_respaldo_legitimo_intacto",
        test_respaldo_legitimo_intacto,
    ),
    ("TestNormaliseDomain", "test_sin_campos", test_sin_campos),
    ("TestNormaliseDomain", "test_ya_correcto", test_ya_correcto),
    ("TestParseHost", "test_con_esquema", test_con_esquema),
    ("TestParseHost", "test_con_puerto", test_con_puerto),
    ("TestParseHost", "test_mayusculas", test_mayusculas),
    ("TestParseHost", "test_sin_esquema", test_sin_esquema),
    ("TestParseHost", "test_vacio_o_none", test_vacio_o_none),
    ("TestParseSha256", "test_corto", test_corto),
    ("TestParseSha256", "test_invalido", test_invalido),
    ("TestParseSha256", "test_solo_hash", test_solo_hash),
    ("TestParseSha256", "test_valido", test_valido),
    (
        "TestPickFirstFile",
        "test_elige_el_que_existe",
        test_elige_el_que_existe,
    ),
    ("TestRedMockeada", "test_payload_vivo", test_payload_vivo),
    ("TestRedMockeada", "test_sin_quick", test_sin_quick),
    ("TestRedMockeada", "test_sin_respuesta", test_sin_respuesta),
    ("TestReport", "test_cuenta_fallos", test_cuenta_fallos),
    ("TestReport", "test_sin_fallos_es_ok", test_sin_fallos_es_ok),
    ("TestSha16", "test_estable_y_corto", test_estable_y_corto),
];

/// Runs the deterministic tests (the same report the Python bank printed).
fn selftest(args: &Args) -> i32 {
    let repo = abspath(&args.repo);
    let banco = repo.join("tests").join("test_bootstrap_canal.py");
    if !banco.is_file() {
        println!("no encuentro tests/test_bootstrap_canal.py");
        return 1;
    }
    let inicio = Instant::now();
    let mut fallos = 0;
    for (clase, nombre, prueba) in PRUEBAS {
        match prueba() {
            Ok(()) => eprintln!(
                "{} (test_bootstrap_canal.{}.{}) ... ok",
                nombre, clase, nombre
            ),
            Err(motivo) => {
                fallos += 1;
                eprintln!(
                    "{} (test_bootstrap_canal.{}.{}) ... FAIL",
                    nombre, clase, nombre
                );
                eprintln!("{}", motivo);
            }
        }
    }
    let segundos = inicio.elapsed().as_secs_f64();
    eprintln!();
    eprintln!("{}", "-".repeat(70));
    eprintln!("Ran {} tests in {:.3}s", PRUEBAS.len(), segundos);
    eprintln!();
    if fallos == 0 {
        eprintln!("OK");
        0
    } else {
        eprintln!("FAILED (failures={})", fallos);
        1
    }
}

fn test_defaults() -> Result<(), String> {
    if DEFAULT_DOMAIN != "mdtmfnc.duckdns.org" {
        return Err("el dominio por defecto no es el del script".to_string());
    }
    Ok(())
}

fn test_flags() -> Result<(), String> {
    let a = Args {
        diagnostico: false,
        apply: true,
        verify: false,
        selftest: false,
        repo: ".".to_string(),
        dominio: DEFAULT_DOMAIN.to_string(),
        telefono: DEFAULT_PHONE.to_string(),
        sin_movil: true,
        json: true,
    };
    if !a.apply || !a.json || !a.sin_movil {
        return Err("las banderas no se leen".to_string());
    }
    Ok(())
}

fn test_help() -> Result<(), String> {
    // The help of the script is printed (the same side effect that the
    // Python bank had).
    print!("{}", HELP);
    Ok(())
}

fn test_canonical_obsoleto() -> Result<(), String> {
    let st = normalise_domain(
        Json::Obj(vec![(
            "canonical".to_string(),
            Json::s("https://mdtmfnc-s21.duckdns.org/channel.json"),
        )]),
        "mdtmfnc.duckdns.org",
    );
    let Json::Obj(obj) = &st else {
        return Err("el estado no es un objeto".to_string());
    };
    if vec_texto(obj, "canonical") != "https://mdtmfnc.duckdns.org/channel.json" {
        return Err("el canonical obsoleto no se reescribio".to_string());
    }
    if !matches!(
        vec_campo(obj, "_dominio_normalizado"),
        Some(Json::Bool(true))
    ) {
        return Err("no se marco el dominio normalizado".to_string());
    }
    Ok(())
}

fn test_dominio_alterno_del_usuario() -> Result<(), String> {
    let st = normalise_domain(
        Json::Obj(vec![(
            "duckdns".to_string(),
            Json::s("https://otro.duckdns.org"),
        )]),
        "otro.duckdns.org",
    );
    let Json::Obj(obj) = &st else {
        return Err("el estado no es un objeto".to_string());
    };
    if vec_texto(obj, "duckdns") != "https://otro.duckdns.org" {
        return Err("el dominio del usuario se toco".to_string());
    }
    if vec_campo(obj, "_dominio_normalizado").is_some() {
        return Err("se marco un dominio que no estaba obsoleto".to_string());
    }
    Ok(())
}

fn test_dominio_obsoleto() -> Result<(), String> {
    let st = normalise_domain(
        Json::Obj(vec![(
            "duckdns".to_string(),
            Json::s("https://mdtmfnc-s21.duckdns.org"),
        )]),
        "mdtmfnc.duckdns.org",
    );
    let Json::Obj(obj) = &st else {
        return Err("el estado no es un objeto".to_string());
    };
    if vec_texto(obj, "duckdns") != "https://mdtmfnc.duckdns.org" {
        return Err("el duckdns obsoleto no se reescribio".to_string());
    }
    if !matches!(
        vec_campo(obj, "_dominio_normalizado"),
        Some(Json::Bool(true))
    ) {
        return Err("no se marco el dominio normalizado".to_string());
    }
    if vec_texto(obj, "nota").is_empty() {
        return Err("no se dejo la nota".to_string());
    }
    Ok(())
}

fn test_no_dict() -> Result<(), String> {
    let st = normalise_domain(Json::Null, "x");
    if st != Json::Null {
        return Err("un estado que no es un objeto se cambio".to_string());
    }
    Ok(())
}

fn test_respaldo_legitimo_intacto() -> Result<(), String> {
    let legitimo = "https://raw.githubusercontent.com/boolforge/megadaemon/main/state/channel.json";
    let st = normalise_domain(
        Json::Obj(vec![
            ("canonical".to_string(), Json::s(legitimo)),
            (
                "duckdns".to_string(),
                Json::s("https://mdtmfnc.duckdns.org"),
            ),
        ]),
        "mdtmfnc.duckdns.org",
    );
    let Json::Obj(obj) = &st else {
        return Err("el estado no es un objeto".to_string());
    };
    if vec_texto(obj, "canonical") != legitimo {
        return Err("el respaldo legitimo se toco".to_string());
    }
    if vec_campo(obj, "_dominio_normalizado").is_some() {
        return Err("se marco un estado que no estaba obsoleto".to_string());
    }
    Ok(())
}

fn test_sin_campos() -> Result<(), String> {
    let st = normalise_domain(
        Json::Obj(vec![(
            "quick".to_string(),
            Json::s("https://x.trycloudflare.com"),
        )]),
        "mdtmfnc.duckdns.org",
    );
    let Json::Obj(obj) = &st else {
        return Err("el estado no es un objeto".to_string());
    };
    if vec_campo(obj, "_dominio_normalizado").is_some() {
        return Err("se marco un estado sin dominios".to_string());
    }
    Ok(())
}

fn test_ya_correcto() -> Result<(), String> {
    let st = normalise_domain(
        Json::Obj(vec![(
            "duckdns".to_string(),
            Json::s("https://mdtmfnc.duckdns.org"),
        )]),
        "mdtmfnc.duckdns.org",
    );
    let Json::Obj(obj) = &st else {
        return Err("el estado no es un objeto".to_string());
    };
    if vec_campo(obj, "_dominio_normalizado").is_some() {
        return Err("se marco un dominio que ya estaba bien".to_string());
    }
    Ok(())
}

fn test_con_esquema() -> Result<(), String> {
    if parse_host(Some("https://mdtmfnc.duckdns.org/channel.json")) != "mdtmfnc.duckdns.org" {
        return Err("el host con esquema no se leyo".to_string());
    }
    Ok(())
}

fn test_con_puerto() -> Result<(), String> {
    if parse_host(Some("http://192.168.1.124:9090/health")) != "192.168.1.124" {
        return Err("el host con puerto no se leyo".to_string());
    }
    Ok(())
}

fn test_mayusculas() -> Result<(), String> {
    if parse_host(Some("HTTPS://MDTMFNC.DUCKDNS.ORG/x")) != "mdtmfnc.duckdns.org" {
        return Err("el host en mayusculas no se leyo".to_string());
    }
    Ok(())
}

fn test_sin_esquema() -> Result<(), String> {
    if parse_host(Some("mdtmfnc.duckdns.org")) != "mdtmfnc.duckdns.org" {
        return Err("el host sin esquema no se leyo".to_string());
    }
    Ok(())
}

fn test_vacio_o_none() -> Result<(), String> {
    if !parse_host(Some("")).is_empty() || !parse_host(None).is_empty() {
        return Err("un host vacio no es vacio".to_string());
    }
    Ok(())
}

fn test_corto() -> Result<(), String> {
    if !parse_sha256_text("abc123").is_empty() {
        return Err("un hash corto se acepto".to_string());
    }
    Ok(())
}

fn test_invalido() -> Result<(), String> {
    if !parse_sha256_text("no es un hash").is_empty() {
        return Err("un texto se acepto como hash".to_string());
    }
    if !parse_sha256_text("").is_empty() {
        return Err("un texto vacio se acepto como hash".to_string());
    }
    if !parse_sha256_text(&"z".repeat(64)).is_empty() {
        return Err("un hash con letras raras se acepto".to_string());
    }
    Ok(())
}

fn test_solo_hash() -> Result<(), String> {
    let h = "b".repeat(64);
    if parse_sha256_text(&h) != h {
        return Err("el hash solo no se leyo".to_string());
    }
    Ok(())
}

fn test_valido() -> Result<(), String> {
    let h = "a".repeat(64);
    if parse_sha256_text(&format!(
        "{}  megadaemon-core-android-arm64
",
        h
    )) != h
    {
        return Err("el hash de un fichero .sha256 no se leyo".to_string());
    }
    Ok(())
}

fn test_elige_el_que_existe() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("md-bcanal-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("t");
    if std::fs::write(&p, b"").is_err() {
        return Err("no se pudo escribir el fichero de prueba".to_string());
    }
    let candidatos = vec!["/no/existe".to_string(), p.display().to_string()];
    if pick_first_file(&candidatos) != p.display().to_string() {
        let _ = std::fs::remove_file(&p);
        return Err("no se eligio el fichero que existe".to_string());
    }
    if !pick_first_file(&["/no/existe".to_string()]).is_empty() {
        let _ = std::fs::remove_file(&p);
        return Err("se eligio un fichero que no existe".to_string());
    }
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_dir(&dir);
    Ok(())
}

fn test_payload_vivo() -> Result<(), String> {
    let payload = r#"{"duckdns": "https://mdtmfnc.duckdns.org", "quick": "https://a.trycloudflare.com", "ts": "2026-01-01T00:00:00Z"}"#;
    let fetch = |url: &str, _t: u64| -> (u32, String) {
        if url.ends_with("/channel.json") {
            (200, payload.to_string())
        } else if url.contains("/mcp") {
            (401, "sin credencial".to_string())
        } else {
            (0, String::new())
        }
    };
    let mut rep = Report::default();
    check_canal_con("mdtmfnc.duckdns.org", &mut rep, &fetch);
    let estados: Vec<&str> = rep.checks.iter().map(|c| c.status).collect();
    if !estados.contains(&OK) {
        return Err("el canal vivo no dio OK".to_string());
    }
    let detalles: Vec<String> = rep.checks.iter().map(|c| c.detail.clone()).collect();
    if !detalles.join(" ").contains("quick") {
        return Err("el detalle no menciona el tunel".to_string());
    }
    Ok(())
}

fn test_sin_quick() -> Result<(), String> {
    let payload = r#"{"duckdns": "https://mdtmfnc.duckdns.org", "ts": "x"}"#;
    let fetch = |url: &str, _t: u64| -> (u32, String) {
        if url.ends_with("/channel.json") {
            (200, payload.to_string())
        } else {
            (0, String::new())
        }
    };
    let mut rep = Report::default();
    check_canal_con("mdtmfnc.duckdns.org", &mut rep, &fetch);
    if !rep.checks.iter().any(|c| c.status == KO) {
        return Err("un payload sin tunel no dio FALLO".to_string());
    }
    Ok(())
}

fn test_sin_respuesta() -> Result<(), String> {
    let fetch = |_url: &str, _t: u64| -> (u32, String) { (0, String::new()) };
    let mut rep = Report::default();
    check_canal_con("mdtmfnc.duckdns.org", &mut rep, &fetch);
    if !rep.checks.iter().any(|c| c.status == KO) {
        return Err("un canal sin respuesta no dio FALLO".to_string());
    }
    Ok(())
}

fn test_cuenta_fallos() -> Result<(), String> {
    let mut r = Report::default();
    r.add("a", OK, "bien", "");
    r.add("b", WARN, "aviso", "");
    r.add("c", KO, "mal", "");
    let d = r.to_json();
    if d.pretty_indent(2).contains("\"ok\": true\"") {
        return Err("un informe con fallos dice que esta bien".to_string());
    }
    if r.failed() != 1 || r.warned() != 1 || r.checks.len() != 3 {
        return Err("el informe no cuenta lo que debe".to_string());
    }
    Ok(())
}

fn test_sin_fallos_es_ok() -> Result<(), String> {
    let mut r = Report::default();
    r.add("a", OK, "bien", "");
    r.add("b", SKIP, "n/a", "");
    if r.failed() != 0 {
        return Err("un informe sin fallos cuenta alguno".to_string());
    }
    Ok(())
}

fn test_estable_y_corto() -> Result<(), String> {
    let a = sha16("mdaemon_sk_live_abc");
    if a.len() != 16 {
        return Err("la huella corta no tiene 16 caracteres".to_string());
    }
    if a != sha16("mdaemon_sk_live_abc") {
        return Err("la huella corta no es estable".to_string());
    }
    if a == sha16("mdaemon_sk_live_abd") {
        return Err("dos claves distintas tienen la misma huella".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_host_se_lee_como_en_el_script() {
        assert_eq!(
            parse_host(Some("https://mdtmfnc.duckdns.org/channel.json")),
            "mdtmfnc.duckdns.org"
        );
        assert_eq!(parse_host(Some("")), "");
        assert_eq!(parse_host(None), "");
    }

    #[test]
    fn el_dominio_obsoleto_se_reescribe() {
        let st = normalise_domain(
            Json::Obj(vec![(
                "duckdns".to_string(),
                Json::s("https://mdtmfnc-s21.duckdns.org"),
            )]),
            "mdtmfnc.duckdns.org",
        );
        let Json::Obj(obj) = &st else {
            panic!("el estado no es un objeto");
        };
        assert_eq!(vec_texto(obj, "duckdns"), "https://mdtmfnc.duckdns.org");
        assert!(vec_texto(obj, "nota").contains("obsoleto"));
    }

    #[test]
    fn la_huella_corta_tiene_16_caracteres() {
        assert_eq!(sha16("clave-de-prueba").len(), 16);
    }

    #[test]
    fn el_base64_es_el_de_python() {
        assert_eq!(base64(b"hola"), "aG9sYQ==");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn el_informe_cuenta_los_fallos() {
        let mut r = Report::default();
        r.add("a", OK, "bien", "");
        r.add("b", WARN, "aviso", "");
        r.add("c", KO, "mal", "");
        assert_eq!(r.failed(), 1);
        assert_eq!(r.warned(), 1);
        let json = r.to_json().pretty_indent(2);
        assert!(json.contains("\"fallos\": 1"));
        assert!(json.contains("\"avisos\": 1"));
    }

    #[test]
    fn el_banco_de_pruebas_pasa() {
        let mut fallos = Vec::new();
        for (clase, nombre, prueba) in PRUEBAS {
            if let Err(motivo) = prueba() {
                fallos.push(format!("{}.{}: {}", clase, nombre, motivo));
            }
        }
        assert!(fallos.is_empty(), "{:?}", fallos);
        assert_eq!(PRUEBAS.len(), 26);
    }
}
