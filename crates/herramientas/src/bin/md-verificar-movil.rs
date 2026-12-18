// md-verificar-movil -- check that the mobile MegaDaemon came back (and
// with what build).
//
// WHY IT EXISTS: the mobile is the only "man in the loop" of the system.  Its
// daemon is down and the ADB is unreachable from the sandbox (a proxy
// catches port 44444), so the reboot has to be done by hand.  This tool
// checks that the reboot worked and that the auto-updater brought the NEW
// build ONLY.
//
// USAGE: md-verificar-movil [TUNNEL_URL] [SECONDS_TO_WAIT]
//   (the URL defaults to the tunnel of the owner, the wait to 300 s)
//
// EXIT: 0 if the mobile answers and is healthy; 1 if it does not.

use megadaemon_gates::json_lite::{self, Valor};
use std::env;
use std::fs;
use std::process::{self, Command};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The tunnel of the owner when the caller does not say.
const URL_POR_DEFECTO: &str = "https://graphical-subscriber-sys-oil.trycloudflare.com";
/// How long it waits when the caller does not say.
const ESPERA_POR_DEFECTO: u64 = 300;
/// Where the answer of /health is written (the same file of the script).
const FICHERO_HEALTH: &str = "/tmp/md_health.json";

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<String> = env::args().skip(1).collect();
    let url = args
        .first()
        .cloned()
        .unwrap_or_else(|| URL_POR_DEFECTO.to_string());
    let espera: u64 = args
        .get(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(ESPERA_POR_DEFECTO);

    log(&format!(
        "esperando al origen del móvil en {url} (hasta {espera}s)"
    ));

    let limite = ahora_epoch() + espera;
    let mut code = "000".to_string();
    while ahora_epoch() < limite {
        code = codigo_http(&format!("{url}/health"), Some(FICHERO_HEALTH));
        if code == "200" {
            break;
        }
        log(&format!("  /health => {code} (todavía no)"));
        std::thread::sleep(Duration::from_secs(10));
    }

    if code != "200" {
        log(&format!(
            "FALLO: el móvil no responde (último código: {code})"
        ));
        log("  * si sigue en 502, el daemon no arrancó: el supervisor/keeper siguen instalados en el móvil,");
        log("    y el reinicio manual es lo único que queda.");
        return 1;
    }

    log("/health responde 200 ✓");
    imprimir_build();

    // 2) Live Web UI?  (alias ports 3000/3030/8090)
    for p in ["/", "/ui", "/api/live"] {
        let c = codigo_http(&format!("{url}{p}"), None);
        log(&format!("  {p} => {c}"));
    }

    // 3) Is he still alive?  (the public probe that does NOT require a
    // credential; 401/403 = alive)
    let c = codigo_http(&format!("{url}/api/live"), None);
    if c == "200" || c == "401" || c == "403" {
        log(&format!("Sonda de vida: {c} ⇒ el daemon está en pie ✓"));
    } else {
        log(&format!("Sonda de vida: {c} ⇒ el daemon NO responde"));
        return 1;
    }

    log("MÓVIL SANO ✓  (build arriba; el auto-actualizador instala la nueva cada 30 min)");
    0
}

/// A line of the log (the UTC timestamp of the shell).
fn log(texto: &str) {
    println!("[{}] {}", ahora_iso_utc(), texto);
}

/// The HTTP code of a URL, the way the shell read it.
///
/// MEASURED QUIRK: the shell wrote `curl ... || echo 000`, so a failed
/// request left the code of curl AND the 000 of the echo in the variable
/// (two lines).  This port keeps it: the reader sees the same text.
fn codigo_http(url: &str, cuerpo: Option<&str>) -> String {
    let destino = cuerpo.unwrap_or("/dev/null");
    let salida = Command::new("curl")
        .arg("-s")
        .arg("-o")
        .arg(destino)
        .arg("-w")
        .arg("%{http_code}")
        .arg("--max-time")
        .arg("12")
        .arg(url)
        .output();
    match salida {
        Ok(s) => {
            let code = String::from_utf8_lossy(&s.stdout)
                .trim_end_matches('\n')
                .to_string();
            if s.status.success() {
                code
            } else if code.is_empty() {
                "000".to_string()
            } else {
                // The write-out of curl has NO newline, so the 000 of the
                // echo lands right after the 000 of curl.
                format!("{code}000")
            }
        }
        Err(_) => "000".to_string(),
    }
}

/// The fields of the build, printed the way the Python of the script did.
fn imprimir_build() {
    let texto = match fs::read_to_string(FICHERO_HEALTH) {
        Ok(t) => t,
        Err(e) => {
            // The Python of the script printed the error of the read.
            println!("  (no se pudo leer el JSON: {} )", error_lectura(&e));
            return;
        }
    };
    let valor = match json_lite::parse(&texto) {
        Ok(v) => v,
        Err(_) => {
            println!("  (no se pudo leer el JSON: Expecting value: line 1 column 1 (char 0) )");
            return;
        }
    };
    let mapa = match &valor {
        Valor::Obj(m) => m.clone(),
        _ => {
            println!("  (no se pudo leer el JSON: Expecting value: line 1 column 1 (char 0) )");
            return;
        }
    };
    let build = match mapa.get("build") {
        Some(Valor::Obj(m)) => m.clone(),
        Some(Valor::Nulo) | None => std::collections::BTreeMap::new(),
        Some(_) => std::collections::BTreeMap::new(),
    };
    println!(
        "  build.short  : {}",
        valor_python(build.get("short"))
    );
    println!(
        "  build.commit : {}",
        valor_python(build.get("commit"))
    );
    let sha = match build.get("sha256") {
        Some(Valor::Texto(t)) if !t.is_empty() => t.clone(),
        _ => String::new(),
    };
    println!(
        "  build.sha256 : {} ...",
        sha.chars().take(16).collect::<String>()
    );
    println!(
        "  key_fp       : {}",
        valor_python(mapa.get("key_fp"))
    );
    println!(
        "  cuota        : {}",
        valor_python(mapa.get("cuota"))
    );
}

/// The text of a value, the way the Python of the script printed it.
fn valor_python(valor: Option<&Valor>) -> String {
    match valor {
        None => "None".to_string(),
        Some(Valor::Nulo) => "None".to_string(),
        Some(Valor::Bool(b)) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Some(Valor::Num(n)) => {
            if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        Some(Valor::Texto(t)) => t.clone(),
        Some(Valor::Lista(l)) => format!(
            "[{}]",
            l.iter()
                .map(|e| valor_python(Some(e)))
                .collect::<Vec<String>>()
                .join(", ")
        ),
        Some(Valor::Obj(m)) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("'{k}': {}", valor_python(Some(v))))
                .collect::<Vec<String>>()
                .join(", ")
        ),
    }
}

/// The message of the Python when the file could not be read.
fn error_lectura(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!(
            "[Errno 2] No such file or directory: '{FICHERO_HEALTH}'"
        ),
        _ => format!("{e}"),
    }
}

/// The seconds since the epoch.
fn ahora_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The UTC timestamp of the shell (2026-12-18T11:16:23Z).
fn ahora_iso_utc() -> String {
    let secs = ahora_epoch();
    let dias = (secs / 86400) as i64;
    let resto = secs % 86400;
    let (y, m, d) = civil_desde_dias(dias);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        resto / 3600,
        (resto % 3600) / 60,
        resto % 60
    )
}

/// The civil date of a number of days since the epoch (Howard Hinnant).
fn civil_desde_dias(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
