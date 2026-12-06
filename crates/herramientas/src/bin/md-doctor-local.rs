// ! md-doctor-local -- the diagnosis of the local chain of MegaDaemon.
//!
// ! It answers the question that costs half an hour: what is down, the phone,
// ! the network, the relay or the credential?
//!
// ! The key distinction (measured on 2026-11-20/21, when the fleet lost time
// ! chasing the wrong phone):
//!
//!   * 000 / no connection  => there is no route: the phone is off without
//! ```text
// !     wifi, the tunnel is dead, or the relay is down.  The phone may be
//!     perfectly alive.
//! ```
//!   * 502/503/504          => the ORIGIN (the daemon) does not answer: the
//! ```text
// !     phone IS on the network, but the process is not.
//! ```
//!   * 530                  => the Cloudflare tunnel is NOT connected to the
//! ```text
// !     edge: the process exists but it does not reach the Internet.
//! ```
//!   * 403 + a JSON body
//! ```text
//!     {"error":"forbidden","hint":"API key invalida"}
//!                           => the CREDENTIAL, NOT the phone.
//! ```
//!   * 401                  => the write token is missing (or the Bearer).
//!
// ! This tool NEVER prints the value of a credential: of the key it only
// ! takes the sha16 (16 hex) and the length, so it can be compared without
//! leaking it.
//!
// ! USE:
//! ```text
// !     md-doctor-local # the whole diagnosis
// !     md-doctor-local --json # the answer in JSON
// !     md-doctor-local --selftest # the deterministic tests (no network)
//! ```
//!
// ! EXIT: 0 = everything is green; 1 = there are red links (with the detail).

use megadaemon_herramientas::json::Json;
use megadaemon_herramientas::net;
use megadaemon_herramientas::proc::{self, Output};
use megadaemon_herramientas::sha::sha16;
use megadaemon_gates::json_lite::{self, Valor};
use std::path::Path;

const DOMINIO_POR_DEFECTO: &str = "mdtmfnc.duckdns.org";
const MOVIL_POR_DEFECTO: &str = "192.168.1.124";
const CLAVE_POR_DEFECTO: &str = "/workspace/md-secrets/instance.env";
// / The state of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estado {
    Verde,
    Amarillo,
    Rojo,
}

impl Estado {
    // / The name of the state (the one of the JSON and of the report).
    fn codigo(&self) -> &'static str {
        match self {
            Estado::Verde => "verde",
            Estado::Amarillo => "amarillo",
            Estado::Rojo => "rojo",
        }
    }

    // / The icon of the report.
    fn icono(&self) -> &'static str {
        match self {
            Estado::Verde => "OK  ",
            Estado::Amarillo => "WARN",
            Estado::Rojo => "FALLO",
        }
    }
}

// / One link of the chain.
struct Check {
    link: String,
    target: String,
    estado: Estado,
    causa: String,
    arreglo: String,
    code: i64,
    key_sha16: Option<String>,
}

impl Check {
    // / The JSON of the check (the order of the keys is the one of the
    /// Python script).
    fn json(&self) -> Json {
        let mut campos = vec![
            ("link".to_string(), Json::owned(self.link.clone())),
            ("target".to_string(), Json::owned(self.target.clone())),
            ("state".to_string(), Json::s(self.estado.codigo())),
            ("cause".to_string(), Json::owned(self.causa.clone())),
            ("fix".to_string(), Json::owned(self.arreglo.clone())),
            ("code".to_string(), Json::Int(self.code)),
        ];
        if let Some(k) = &self.key_sha16 {
            campos.push(("key_sha16".to_string(), Json::owned(k.clone())));
        }
        Json::Obj(campos)
    }
}

// / The options of the tool.
struct Args {
    domain: String,
    phone: String,
    tunnel: String,
    key_file: String,
    adb_check: bool,
    json: bool,
    selftest: bool,
}

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args = parse_args();
    if args.selftest {
        return selftest();
    }
    let checks = run_doctor(&args);
    if args.json {
        let lista = Json::Arr(checks.iter().map(|c| c.json()).collect());
        println!("{}", lista.pretty());
        return if checks.iter().any(|c| c.estado == Estado::Rojo) {
            1
        } else {
            0
        };
    }
    print_report(&checks)
}

// / The options (the same names and the same defaults of the script).
fn parse_args() -> Args {
    let mut a = Args {
        domain: std::env::var("MD_DOMAIN").unwrap_or_else(|_| DOMINIO_POR_DEFECTO.to_string()),
        phone: std::env::var("MD_PHONE").unwrap_or_else(|_| MOVIL_POR_DEFECTO.to_string()),
        tunnel: std::env::var("MD_TUNNEL").unwrap_or_default(),
        key_file: CLAVE_POR_DEFECTO.to_string(),
        adb_check: false,
        json: false,
        selftest: false,
    };
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        let arg = argv[i].clone();
        let valor = |i: &mut usize| -> String {
            *i += 1;
            argv.get(*i).cloned().unwrap_or_default()
        };
        match arg.as_str() {
            "--domain" => a.domain = valor(&mut i),
            "--phone" => a.phone = valor(&mut i),
            "--tunnel" => a.tunnel = valor(&mut i),
            "--key-file" => a.key_file = valor(&mut i),
            "--adb-check" => a.adb_check = true,
            "--json" => a.json = true,
            "--selftest" => a.selftest = true,
            "-h" | "--help" => {
                println!(
                    "usage: md-doctor-local [--domain DOMAIN] [--phone IP] [--tunnel URL]"
                );
                println!(
                    "        [--key-file FILE] [--adb-check] [--json] [--selftest]"
                );
                std::process::exit(0);
            }
            otra => {
                eprintln!("opción desconocida: {}", otra);
                std::process::exit(2);
            }
        }
        i += 1;
    }
    a
}

// / The diagnosis.
fn run_doctor(args: &Args) -> Vec<Check> {
    let mut checks: Vec<Check> = Vec::new();
    let domain = args.domain.clone();
    let phone = args.phone.clone();
    let tunnel = args.tunnel.clone();
    let key = read_key_from_file(&args.key_file);

    // 1. DNS
    let ok = net::resolves(&domain);
    checks.push(Check {
        link: "dns".to_string(),
        target: domain.clone(),
        estado: if ok { Estado::Verde } else { Estado::Rojo },
        causa: if ok {
            "resuelve".to_string()
        } else {
            "NO resuelve".to_string()
        },
        arreglo: if ok {
            String::new()
        } else {
            "el dominio no existe: DuckDNS no tiene el registro (o el token caducó)".to_string()
        },
        code: 0,
        key_sha16: None,
    });

    // 2/3. Relay (http/https)
    for (scheme, label) in [("http", "relay_http"), ("https", "relay_https")] {
        if !ok {
            checks.push(Check {
                link: label.to_string(),
                target: domain.clone(),
                estado: Estado::Rojo,
                causa: "sin DNS no se puede probar".to_string(),
                arreglo: "arregla el DNS antes".to_string(),
                code: 0,
                key_sha16: None,
            });
            continue;
        }
        let url = format!("{}://{}/", scheme, domain);
        let reply = net::get(&url, &[], 12);
        let (estado, causa, arreglo) = classify(reply.code as i64, &reply.body, scheme);
        checks.push(Check {
            link: label.to_string(),
            target: url,
            estado,
            causa,
            arreglo,
            code: reply.code as i64,
            key_sha16: None,
        });
    }

    // 4.Phone over the LAN
    for (port, label) in [
        (3000u16, "phone_web"),
        (8080u16, "phone_bridge"),
        (9090u16, "phone_cockpit"),
    ] {
        let target = format!("{}:{}", phone, port);
        if net::tcp_open(&phone, port, 4) {
            let url = format!("http://{}/health", target);
            let reply = net::get(&url, &[], 6);
            let (estado, causa, arreglo) = classify(reply.code as i64, &reply.body, "http");
            checks.push(Check {
                link: label.to_string(),
                target,
                estado,
                causa,
                arreglo,
                code: reply.code as i64,
                key_sha16: None,
            });
        } else {
            checks.push(Check {
                link: label.to_string(),
                target,
                estado: Estado::Rojo,
                causa: format!("el puerto {} no acepta conexiones desde aquí", port),
                arreglo:
                    "el móvil está en la red pero sin ese servicio: si es el puente web, \
                     el supervisor puede haberlo dejado caído (comprueba el log)"
                        .to_string(),
                code: 0,
                key_sha16: None,
            });
        }
    }

    // 5. Tunnel + authentication of the MCP
    if !tunnel.is_empty() {
        let base = tunnel.trim_end_matches('/').to_string();
        let url = format!("{}/health", base);
        let reply = net::get(&url, &[], 12);
        let (estado, causa, arreglo) = classify(reply.code as i64, &reply.body, "http");
        checks.push(Check {
            link: "tunnel".to_string(),
            target: tunnel.clone(),
            estado,
            causa,
            arreglo,
            code: reply.code as i64,
            key_sha16: None,
        });

        let mcp = format!("{}/mcp", base);
        let mut cabeceras = vec![(
            "Content-Type".to_string(),
            "application/json".to_string(),
        )];
        if !key.is_empty() {
            cabeceras.push(("X-API-Key".to_string(), key.clone()));
        }
        let reply = net::post(
            &mcp,
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}",
            &cabeceras,
            20,
        );
        let (estado, causa, arreglo) = classify(reply.code as i64, &reply.body, "http");
        checks.push(Check {
            link: "mcp_auth".to_string(),
            target: mcp,
            estado,
            causa,
            arreglo,
            code: reply.code as i64,
            key_sha16: if key.is_empty() {
                None
            } else {
                Some(sha16(&key))
            },
        });
    } else {
        checks.push(Check {
            link: "mcp_auth".to_string(),
            target: "(sin --tunnel)".to_string(),
            estado: Estado::Amarillo,
            causa: "no se ha pasado --tunnel".to_string(),
            arreglo: "pásalo para probar el MCP".to_string(),
            code: 0,
            key_sha16: None,
        });
    }

    // 6. The credential of the phone (if there is adb): only the sha16
    if args.adb_check {
        let (ok, texto) = adb_read(
            &phone,
            "/data/user/0/com.agy/files/megadaemon/state/megadaemon_api.key",
        );
        if ok {
            checks.push(Check {
                link: "phone_key".to_string(),
                target: "state_dir/megadaemon_api.key".to_string(),
                estado: Estado::Verde,
                causa: "la key del móvil está presente".to_string(),
                arreglo: String::new(),
                code: 0,
                key_sha16: Some(sha16(&texto)),
            });
        } else {
            checks.push(Check {
                link: "phone_key".to_string(),
                target: "state_dir/megadaemon_api.key".to_string(),
                estado: Estado::Rojo,
                causa: format!("no se pudo leer: {}", texto),
                arreglo: "copia la key al state_dir del móvil (sin reiniciar el daemon)"
                    .to_string(),
                code: 0,
                key_sha16: None,
            });
        }
    }

    checks
}

// / The report.
fn print_report(checks: &[Check]) -> i32 {
    println!("{}", "=".repeat(78));
    println!("MegaDaemon local — diagnóstico de la cadena");
    println!("{}", "=".repeat(78));
    for c in checks {
        println!(
            "{} {} {} {}",
            pad(c.estado.icono(), 6),
            pad(&c.link, 14),
            pad(&c.target, 34),
            c.causa
        );
        if !c.arreglo.is_empty() {
            println!("       └─ arreglo: {}", c.arreglo);
        }
        if let Some(k) = &c.key_sha16 {
            println!("       └─ key sha16: {} (nunca el valor)", k);
        }
    }
    let rojos: Vec<&Check> = checks.iter().filter(|c| c.estado == Estado::Rojo).collect();
    let amarillos = checks.iter().filter(|c| c.estado == Estado::Amarillo).count();
    let verdes = checks.len() - rojos.len() - amarillos;
    println!("{}", "-".repeat(78));
    println!(
        "{} rojos, {} amarillos, {} verdes",
        rojos.len(),
        amarillos,
        verdes
    );
    if !rojos.is_empty() {
        println!("\nPRIORIDAD (rojo):");
        for c in &rojos {
            println!("  · {} — {}", c.link, c.causa);
        }
    }
    println!(
        "\nRecuerda: 403 'API key invalida' = la CREDENCIAL, no el móvil. 000 = no hay ruta. \
         502/503/504 = el móvil está en la red pero el daemon no responde."
    );
    if rojos.is_empty() {
        0
    } else {
        1
    }
}

/// Pads a text to the left (the %-Ns of Python).
fn pad(texto: &str, ancho: usize) -> String {
    let n = texto.chars().count();
    if n >= ancho {
        texto.to_string()
    } else {
        let mut s = texto.to_string();
        s.push_str(&" ".repeat(ancho - n));
        s
    }
}

// / The diagnosis of a (code, body) pair.
///
// / It is deterministic and it does not touch the network: it is what the
/// selftest checks.
fn classify(code: i64, body: &str, transport: &str) -> (Estado, String, String) {
    let body_l = body.to_lowercase();
    if code == 0 {
        if transport == "tcp" {
            return (
                Estado::Rojo,
                "no hay ruta (el puerto no escucha o no hay red)".to_string(),
                "comprueba que el móvil tiene red y que el proceso sirve ese puerto".to_string(),
            );
        }
        return (
            Estado::Rojo,
            "sin conexión: no hay ruta hacia el destino".to_string(),
            "mira el DNS y el enlace de red; si es el móvil, su wifi".to_string(),
        );
    }
    if code == 403 && body_l.contains("api key") {
        return interpret_403(body);
    }
    if code == 403 {
        return (
            Estado::Rojo,
            "403 del daemon: la credencial (no el movil)".to_string(),
            "mira el JSON: reason / sent_key_fp / key_rotated_at".to_string(),
        );
    }
    if code == 401 {
        return (
            Estado::Amarillo,
            "falta el token de escritura (o el Bearer)".to_string(),
            "añade X-Seere-Auth-Token / Authorization".to_string(),
        );
    }
    if code == 530 {
        return (
            Estado::Amarillo,
            "el túnel no está conectado al edge de Cloudflare".to_string(),
            "reinicia cloudflared; si es el móvil, mira su wifi".to_string(),
        );
    }
    if code == 502 || code == 503 || code == 504 {
        return (
            Estado::Rojo,
            "el origen (daemon) no responde: el móvil está en la red".to_string(),
            "reinicia el daemon en el móvil y mira su log".to_string(),
        );
    }
    if code == 200 {
        return (Estado::Verde, "ok".to_string(), String::new());
    }
    if code == 301 || code == 302 || code == 307 || code == 308 {
        return (
            Estado::Amarillo,
            "redirección (¿http→https?)".to_string(),
            "usa el esquema y el host correctos".to_string(),
        );
    }
    if code == 404 {
        return (
            Estado::Amarillo,
            "ruta inexistente en el servidor".to_string(),
            "revisa la ruta".to_string(),
        );
    }
    (
        Estado::Amarillo,
        format!("respuesta inesperada ({})", code),
        "mira el cuerpo de la respuesta".to_string(),
    )
}

// / The 403 of the daemon carries the diagnosis of the runbook:
// / reason + key_path + sent_key_fp (the fingerprint of the key the client
// /sent) + key_rotated_at (the mtime of the key in force).  With that it is
// / known whether the credential is the one in force, whether it is expired,
// / or whether the daemon has none at all.
fn interpret_403(body: &str) -> (Estado, String, String) {
    let j = match json_lite::parse(body) {
        Ok(v) => v,
        Err(_) => {
            return (
                Estado::Rojo,
                "403 sin JSON del daemon: no es el daemon (hay un proxy por delante)".to_string(),
                "mira el proxy/relay; el daemon siempre responde con JSON".to_string(),
            )
        }
    };
    let reason = campo(&j, "reason", "");
    let fp = campo(&j, "sent_key_fp", "-");
    let rot = campo(&j, "key_rotated_at", "-");
    let key_path = campo(&j, "key_path", "");
    let reason_l = reason.to_lowercase();
    if reason_l.contains("no tiene") && reason_l.contains("key") {
        return (
            Estado::Rojo,
            "el daemon NO tiene ninguna key configurada (su state_dir esta vacio)".to_string(),
            "copia la key al state_dir real del movil: cp -f <state_dir>/megadaemon_api.key \
             <STATE_DIR>/ && chmod 600 (sin reiniciar)"
                .to_string(),
        );
    }
    if fp != "-" && rot != "-" {
        return (
            Estado::Rojo,
            format!("la key que mandas NO es la vigente (fp {} vs rot {})", fp, rot),
            "copia la key vigente del movil (solo sha16 al tablero)".to_string(),
        );
    }
    if !key_path.is_empty() {
        return (
            Estado::Amarillo,
            format!(
                "403 con key_path={}: el daemon tiene key, la tuya no llega",
                key_path
            ),
            "mira si el daemon que responde es el que think (otro movil, otro state_dir)"
                .to_string(),
        );
    }
    // The body of the OLD binary: the hint says it is the key, but there is
    // no fine diagnosis => the credential is the problem (NOT the phone).
    if body.to_lowercase().contains("api key") {
        return (
            Estado::Rojo,
            "la CREDENCIAL: el daemon responde y rechaza la key (binario viejo: sin sent_key_fp \
             => no se puede saber si esta caducada)"
                .to_string(),
            "refresca la key en el movil (state_dir) y en tu fichero local; sube el ARM64 nuevo \
             para que el 403 lo diga diagnostico"
                .to_string(),
        );
    }
    (
        Estado::Rojo,
        "403 del daemon sin diagnostico util".to_string(),
        "sube el ARM64 nuevo: el 403 con sent_key_fp/key_rotated_at lo hace diagnosticable"
            .to_string(),
    )
}

// / A field of a JSON object, as a text (the Python str() of the value).
fn campo(j: &Valor, nombre: &str, por_defecto: &str) -> String {
    let Valor::Obj(m) = j else {
        return por_defecto.to_string();
    };
    match m.get(nombre) {
        None => por_defecto.to_string(),
        Some(Valor::Texto(t)) => t.clone(),
        Some(Valor::Nulo) => "None".to_string(),
        Some(Valor::Bool(b)) => if *b { "True" } else { "False" }.to_string(),
        Some(Valor::Num(n)) => {
            if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        Some(otro) => megadaemon_herramientas::json::de_valor(otro).compacto(),
    }
}

// / The API key of a file (KEY=value, 0600, outside the repository).
fn read_key_from_file(path: &str) -> String {
    if path.is_empty() || !Path::new(path).exists() {
        return String::new();
    }
    let Ok(texto) = std::fs::read_to_string(path) else {
        return String::new();
    };
    for linea in texto.lines() {
        let l = linea.trim();
        for nombre in ["MEGADAEMON_API_KEY", "X-API-Key", "API_KEY"] {
            if let Some(v) = l.strip_prefix(&format!("{}=", nombre)) {
                return v.trim().trim_matches('"').trim_matches('\'').trim().to_string();
            }
        }
    }
    String::new()
}

// / Reads a file of the phone through adb (if there is adb).
fn adb_read(phone: &str, path: &str) -> (bool, String) {
    if proc::which("adb").is_none() {
        return (false, "adb no instalado".to_string());
    }
    let destino = format!("{}:5037", phone);
    let o: Output = match proc::run_timeout(
        Path::new("."),
        "adb",
        &[
            "-s",
            &destino,
            "shell",
            "su",
            "-mm",
            "-c",
            &format!("cat {}", path),
        ],
        25_000,
    ) {
        Some(o) => o,
        None => return (false, "adb no se pudo ejecutar".to_string()),
    };
    if o.code == 0 && !o.stdout.trim().is_empty() {
        return (true, o.stdout.trim().to_string());
    }
    let err = o.stderr.trim().to_string();
    let recortada: String = err.chars().take(120).collect();
    (false, recortada)
}

// / The deterministic tests (no network).
fn selftest() -> i32 {
    let mut fails: Vec<String> = Vec::new();
    let eq = |a: &str, b: &str, msg: &str, fails: &mut Vec<String>| {
        if a != b {
            fails.push(format!("{}: {:?} != {:?}", msg, a, b));
        }
    };

    let (st, _cause, _fix) = classify(0, "", "http");
    eq(st.codigo(), "rojo", "sin conexión => rojo", &mut fails);
    let (st, causa, _fix) = classify(403, "{\"error\":\"forbidden\",\"hint\":\"API key invalida\"}", "http");
    eq(st.codigo(), "rojo", "key inválida => rojo", &mut fails);
    if !causa.to_uppercase().contains("CREDENCIAL") {
        fails.push(format!(
            "la causa de 403 debe decir que es la credencial: {:?}",
            causa
        ));
    }
    eq(classify(401, "", "http").0.codigo(), "amarillo", "401 => amarillo", &mut fails);
    eq(classify(530, "", "http").0.codigo(), "amarillo", "530 => amarillo", &mut fails);
    eq(classify(502, "", "http").0.codigo(), "rojo", "502 => rojo", &mut fails);
    eq(classify(200, "", "http").0.codigo(), "verde", "200 => verde", &mut fails);
    eq(
        classify(0, "", "tcp").0.codigo(),
        "rojo",
        "puerto cerrado => rojo",
        &mut fails,
    );

    let huella = sha16("clave-de-prueba");
    eq(&huella, &sha16("clave-de-prueba"), "sha16 es estable", &mut fails);
    if huella.len() != 16 {
        fails.push("sha16 debe tener 16 caracteres".to_string());
    }
    if huella.contains("clave-de-prueba") {
        fails.push("sha16 no debe contener el secreto".to_string());
    }

    // The three cases of the runbook (RUNBOOK_PRODUCCION.md 2.2)
    let (st, _causa, arreglo) = interpret_403(
        "{\"reason\":\"el daemon no tiene ninguna key configurada\",\"key_path\":\"/data/user/0/com.agy/files/megadaemon/state\"}",
    );
    eq(st.codigo(), "rojo", "daemon sin key => rojo", &mut fails);
    if !arreglo.contains("state_dir") {
        fails.push(format!(
            "el arreglo del daemon sin key debe mencionar el state_dir: {:?}",
            arreglo
        ));
    }
    let (st, causa, _fix) = interpret_403(
        "{\"reason\":\"API key invalida\",\"sent_key_fp\":\"aaaa1111\",\"key_rotated_at\":\"bbbb2222\"}",
    );
    eq(st.codigo(), "rojo", "key caducada => rojo", &mut fails);
    if !causa.contains("NO es la vigente") {
        fails.push(format!(
            "la causa debe decir que la key no es la vigente: {:?}",
            causa
        ));
    }
    let (st, _c, _f) = interpret_403("no soy json");
    eq(st.codigo(), "rojo", "403 sin JSON => rojo (no es el daemon)", &mut fails);

    let key = read_key_from_file("/nonexistent/fichero.env");
    eq(&key, "", "fichero inexistente => key vacía", &mut fails);

    // The check of the url has to answer 0 (no connection) and not crash.
    let reply = net::get("http://127.0.0.1:9/", &[], 2);
    eq(
        &reply.code.to_string(),
        "0",
        "puerto cerrado => código 0",
        &mut fails,
    );

    if !fails.is_empty() {
        println!("SELFTEST ROJO:");
        for f in &fails {
            println!("  · {}", f);
        }
        return 1;
    }
    println!("SELFTEST VERDE (20 aserciones)");
    0
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn la_clasificacion_es_la_del_script() {
        assert_eq!(classify(0, "", "http").0, Estado::Rojo);
        assert_eq!(classify(0, "", "tcp").0, Estado::Rojo);
        assert_eq!(classify(200, "", "http").0, Estado::Verde);
        assert_eq!(classify(401, "", "http").0, Estado::Amarillo);
        assert_eq!(classify(404, "", "http").0, Estado::Amarillo);
        assert_eq!(classify(530, "", "http").0, Estado::Amarillo);
        assert_eq!(classify(502, "", "http").0, Estado::Rojo);
        assert_eq!(classify(503, "", "http").0, Estado::Rojo);
        assert_eq!(classify(504, "", "http").0, Estado::Rojo);
        assert_eq!(classify(301, "", "http").0, Estado::Amarillo);
        assert_eq!(classify(999, "", "http").0, Estado::Amarillo);
    }

    # [test]
    fn el_403_dice_que_es_la_credencial() {
        let (st, causa, _f) = classify(403, "{\"hint\":\"API key invalida\"}", "http");
        assert_eq!(st, Estado::Rojo);
        assert!(causa.to_uppercase().contains("CREDENCIAL"));
    }

    # [test]
    fn el_403_sin_json_no_es_el_daemon() {
        let (st, causa, _f) = interpret_403("no soy json");
        assert_eq!(st, Estado::Rojo);
        assert!(causa.contains("proxy"));
    }

    # [test]
    fn el_daemon_sin_key_dice_el_state_dir() {
        let (st, _c, arreglo) =
            interpret_403("{\"reason\":\"el daemon no tiene ninguna key configurada\"}");
        assert_eq!(st, Estado::Rojo);
        assert!(arreglo.contains("state_dir"));
    }

    # [test]
    fn la_key_caducada_lo_dice() {
        let (st, causa, _f) = interpret_403(
            "{\"reason\":\"API key invalida\",\"sent_key_fp\":\"aaaa\",\"key_rotated_at\":\"bbbb\"}",
        );
        assert_eq!(st, Estado::Rojo);
        assert!(causa.contains("NO es la vigente"));
    }

    # [test]
    fn el_relleno_es_el_de_python() {
        assert_eq!(pad("OK", 6), "OK    ");
        assert_eq!(pad("FALLO", 6), "FALLO ");
        assert_eq!(pad("abc", 2), "abc");
    }

    # [test]
    fn el_campo_de_un_json_se_toma_como_texto() {
        let j = json_lite::parse("{\"reason\":\"hola\",\"n\":3,\"b\":true}").unwrap();
        assert_eq!(campo(&j, "reason", ""), "hola");
        assert_eq!(campo(&j, "n", "-"), "3");
        assert_eq!(campo(&j, "b", "-"), "True");
        assert_eq!(campo(&j, "no", "-"), "-");
    }
}
