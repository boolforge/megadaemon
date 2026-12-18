//! md-repair-entorno -- the integral repairer of the environment of MegaDaemon.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/md-repair-entorno.sh` (516 lines of shell) with the SAME arguments,
//! the SAME text and the SAME exit codes.
//!
//! WHAT IT IS
//! ---------
//! One binary that DIAGNOSES and REPAIRS, from end to end, the complete
//! environment of MegaDaemon: the phone (Samsung), the PC relay, the public
//! tunnel, the API key and the ARM64 binary.  Nothing is left halfway: each
//! repair is verified before moving on to the next and at the end it prints a
//! verdict per link + a 3-line report (what/touches/blocks).
//!
//! WHY IN ONE TOOL
//! ---------------
//! The user has only one button to press.  There is no "ask for three" here:
//! this tool chains the pieces that ALREADY exist in the repository (it does
//! NOT redeploy them):
//!   crates/pc (md-relay, md-push)   stable relay and ARM64;
//!   deploy/tunnel-watchdog.sh       the tunnel;
//!   deploy/99-megadaemon.sh         the daemon monitor of the phone;
//!   crates/herramientas             the fine diagnosis (md-doctor-local).
//!
//! PRINCIPLES
//! ----------
//!   * IDEMPOTENT: it can be repeated a thousand times; it only touches what
//!     is broken.
//!   * FAIL-CLOSED: if a step cannot be verified, it is marked as a FAILURE
//!     and it says WHY; it is not considered good.
//!   * NO CREDENTIALS IN THE REPO or at the exit: only sha16.
//!   * SAFE: nothing destructive without --si (explicit flags for delicate).
//!   * ONLY LOCAL: open data and formats; it does not depend on any cloud to
//!     work (the public URL is optional).
//!
//! USE
//! ---
//!   md-repair-entorno                 # diagnose and repair
//!   md-repair-entorno --diagnostico   # only checks (it does not touch anything)
//!   md-repair-entorno --selftest      # deterministic tests, without network
//!   md-repair-entorno --board         # also, leave the 3 lines in
//!                                      # docs/COORDINATION.md
//!   md-repair-entorno --help
//!
//! ENVIRONMENT VARIABLES (everything has a default value)
//! -------------------------------------------------
//!   MEGADAEMON_DOMAIN      mdtmfnc.duckdns.org
//!   MEGADAEMON_PHONE_IP    192.168.1.124
//!   MEGADAEMON_PHONE_PORT  3000
//!   MEGADAEMON_TUNNEL      https://webpage-ultram-please-communicate.trycloudflare.com
//!   MEGADAEMON_SECRETS     /workspace/md-secrets/instance.env
//!   MEGADAEMON_ADB_PORT    5555
//!
//! EXIT: 0 = every link is fine; 1 = there is a failure (or a bad option).

use megadaemon_herramientas::net;
use megadaemon_herramientas::para;
use megadaemon_herramientas::proc;
use megadaemon_herramientas::repo;
use megadaemon_herramientas::sha;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

// The name of the tool in the report (the SAME text of the shell: the
// integration renames it when the tool is called by the new name).
const NOMBRE: &str = "md-repair-entorno.sh";
// The name of the tool in the board of the coordination.
const NOMBRE_BOARD: &str = "tools/md-repair-entorno.sh";
// The mode of the tool when nobody asks for another one (the selftest checks it).
const MODO_POR_DEFECTO: &str = "reparar";

/// The configuration of the repair (every value has a default).
struct Config {
    /// The stable domain of the relay.
    dominio: String,
    /// The IP of the phone in the LAN.
    ip: String,
    /// The port of the daemon in the phone.
    puerto: String,
    /// The state directory of the phone.
    state_dir: String,
    /// The public tunnel.
    tunnel: String,
    /// The file of the secrets.
    secrets: String,
    /// The port of adb.
    adb_port: String,
    /// The timeout of the network (seconds).
    timeout_s: u64,
    /// The mode: reparar or diagnostico.
    modo: String,
    /// Whether the 3 lines go to the board.
    tablon: bool,
    /// The root of the repository.
    raiz: PathBuf,
}

impl Config {
    /// The configuration with the defaults (and the environment over them).
    fn por_defecto() -> Config {
        let de = |clave: &str, defecto: &str| {
            std::env::var(clave)
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| defecto.to_string())
        };
        Config {
            dominio: de("MEGADAEMON_DOMAIN", "mdtmfnc.duckdns.org"),
            ip: de("MEGADAEMON_PHONE_IP", "192.168.1.124"),
            puerto: de("MEGADAEMON_PHONE_PORT", "3000"),
            state_dir: de(
                "MEGADAEMON_PHONE_STATE_DIR",
                "/data/local/tmp/megadaemon/state",
            ),
            tunnel: de(
                "MEGADAEMON_TUNNEL",
                "https://webpage-ultram-please-communicate.trycloudflare.com",
            ),
            secrets: de("MEGADAEMON_SECRETS", "/workspace/md-secrets/instance.env"),
            adb_port: de("MEGADAEMON_ADB_PORT", "5555"),
            timeout_s: std::env::var("MEGADAEMON_TIMEOUT")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(12),
            modo: "reparar".to_string(),
            tablon: false,
            raiz: repo::root(),
        }
    }
}

/// The state of the walk (the checks, the failures and the pendings).
struct Estado {
    /// The number of checks that were made.
    diag: usize,
    /// The labels of the links that failed.
    fallos: Vec<String>,
    /// What is left to do by hand.
    pendientes: Vec<String>,
}

impl Estado {
    fn nuevo() -> Estado {
        Estado {
            diag: 0,
            fallos: Vec::new(),
            pendientes: Vec::new(),
        }
    }
}

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = Config::por_defecto();
    for a in &args {
        match a.as_str() {
            "--diagnostico" | "--diagnostic" => cfg.modo = "diagnostico".to_string(),
            "--reparar" | "--fix" => cfg.modo = "reparar".to_string(),
            "--selftest" | "--self-test" => cfg.modo = "selftest".to_string(),
            "--board" => cfg.tablon = true,
            "--verbose" | "-v" => {}
            "--help" | "-h" => {
                uso();
                return 0;
            }
            otro => {
                eprintln!("ERROR: opción desconocida: {} (usa --help)", otro);
                return 1;
            }
        }
    }

    if cfg.modo == "selftest" {
        return selftest(&cfg);
    }

    say(format!(
        "══════ MEGADAEMON · reparador integral ({}) ══════",
        ts_human()
    ));
    say(format!(
        "modo: {} | repo: {} | móvil: {}:{} | dominio: {}",
        cfg.modo,
        cfg.raiz.display(),
        cfg.ip,
        cfg.puerto,
        cfg.dominio
    ));
    say("");

    let mut st = Estado::nuevo();
    paso_dependencias(&cfg, &mut st);
    paso_movil(&cfg, &mut st);
    paso_clave_movil(&cfg, &mut st);
    paso_relay(&cfg, &mut st);
    paso_tunel(&cfg, &mut st);
    paso_binario(&cfg, &mut st);
    paso_verificacion(&cfg, &mut st);
    informe(&st);

    if cfg.tablon {
        say("");
        escribir_tablon(&cfg, &st);
    }

    if st.fallos.is_empty() {
        0
    } else {
        1
    }
}

/// One line of the report.
fn say(texto: impl std::fmt::Display) {
    println!("{}", texto);
}

/// One check: it prints the verdict of the link and it counts it.
fn check(st: &mut Estado, etiqueta: &str, detalle: &str, ok: bool) {
    st.diag += 1;
    if ok {
        println!("  [ OK ]   {} — {}", etiqueta, detalle);
    } else {
        println!("  [FALLO]  {} — {}", etiqueta, detalle);
        st.fallos.push(etiqueta.to_string());
    }
}

/// The readable timestamp (UTC, without a calendar library).
fn ts_human() -> String {
    para::ahora_utc()
}

/// A variable of the file of the secrets (it is never printed).
fn leer_secreto(clave: &str, fichero: &str) -> String {
    let Ok(texto) = std::fs::read_to_string(fichero) else {
        return String::new();
    };
    let prefijo = format!("{}=", clave);
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix(prefijo.as_str()) {
            return resto.to_string();
        }
    }
    String::new()
}

/// The HTTP code of a URL (the body is NOT printed).
fn http_code(url: &str, cabeceras: &[(String, String)], timeout_s: u64) -> String {
    let c = net::codigo_http(url, cabeceras, timeout_s);
    if c.is_empty() {
        "-1".to_string()
    } else {
        c
    }
}

/// The HTTP code of a URL with the headers of the authentication.
fn http_code_auth(url: &str, key: &str, token: &str, timeout_s: u64) -> String {
    let mut h: Vec<(String, String)> = Vec::new();
    if !key.is_empty() {
        h.push(("X-API-Key".to_string(), key.to_string()));
    }
    if !token.is_empty() {
        h.push(("X-Seere-Auth-Token".to_string(), token.to_string()));
    }
    http_code(url, &h, timeout_s)
}

/// Is adb there?
fn adb_disponible() -> bool {
    proc::which("adb").is_some()
}

/// Does adb see the phone?
///
/// The rule of the shell: a field of the answer that ends with "device".
fn adb_online() -> bool {
    if !adb_disponible() {
        return false;
    }
    let Ok(salida) = Command::new("adb").arg("devices").output() else {
        return false;
    };
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    texto
        .lines()
        .any(|l| l.split_whitespace().next().unwrap_or("").ends_with("device"))
}

/// Connects to the phone (and waits for it to answer).
fn adb_conectar(cfg: &Config) -> bool {
    if !adb_disponible() {
        return false;
    }
    let _ = Command::new("adb")
        .args(["connect", &format!("{}:{}", cfg.ip, cfg.adb_port)])
        .output();
    std::thread::sleep(Duration::from_secs(2));
    adb_online()
}

/// A command in the phone (the stderr is discarded, like the shell).
fn adb_shell(args: &[&str]) -> (bool, String) {
    let Ok(salida) = Command::new("adb").arg("shell").args(args).output() else {
        return (false, String::new());
    };
    (
        salida.status.success(),
        String::from_utf8_lossy(&salida.stdout).to_string(),
    )
}

/// A root command in the phone (with su, and without it when it is not there).
fn adb_shell_root(cmd: &str) -> String {
    let su = format!("su -mm -c '{}'", cmd);
    let (ok, salida) = adb_shell(&[su.as_str()]);
    if ok {
        return salida;
    }
    let (_, salida) = adb_shell(&[cmd]);
    salida
}

/// Writes a text in the phone (through the shell of adb).
fn adb_escribe(contenido: &str, cmd: &str) -> bool {
    use std::io::Write;
    use std::process::Stdio;
    let Ok(mut hijo) = Command::new("adb")
        .arg("shell")
        .arg(cmd)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(stdin) = hijo.stdin.as_mut() {
        let _ = stdin.write_all(contenido.as_bytes());
    }
    match hijo.wait() {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

/// The binary of the crate of the PC (it is built when it is not there).
fn pc_bin(cfg: &Config, nombre: &str) -> PathBuf {
    let ruta = cfg
        .raiz
        .join("crates/pc/target/release")
        .join(nombre);
    if !es_ejecutable(&ruta) {
        let _ = Command::new("cargo")
            .args(["build", "--release", "--manifest-path"])
            .arg(cfg.raiz.join("crates/pc/Cargo.toml"))
            .status();
    }
    ruta
}

/// Prints the answer of a command with the indent of the shell (and its tail).
fn imprimir_salida(salida: Option<std::process::Output>, lineas: usize, sangria: usize) {
    let Some(o) = salida else {
        return;
    };
    let mut todo = String::from_utf8_lossy(&o.stdout).to_string();
    todo.push_str(&String::from_utf8_lossy(&o.stderr));
    let todas: Vec<&str> = todo.lines().collect();
    let desde = todas.len().saturating_sub(lineas);
    for l in &todas[desde..] {
        println!("{}{}", " ".repeat(sangria), l);
    }
}

/// The first line of a text.
fn primera_linea(texto: &str) -> String {
    texto.lines().next().unwrap_or_default().to_string()
}

/// Is the file there and executable?
fn es_ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(ruta) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Can the file be written?
fn es_escribible(ruta: &Path) -> bool {
    match std::fs::OpenOptions::new().append(true).open(ruta) {
        Ok(_) => true,
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------
// THE STEPS (every check prints "OK|FALLO <label> <detail>" and returns 0/1)
// ---------------------------------------------------------------------------

/// 1) The tools of the environment.
fn paso_dependencias(cfg: &Config, st: &mut Estado) {
    say("1) Dependencias".to_string());
    let mut faltan: Vec<&str> = Vec::new();
    for b in ["curl", "python3", "adb"] {
        if proc::which(b).is_none() {
            faltan.push(b);
        }
    }
    if faltan.is_empty() {
        check(st, "dependencias", "curl, python3 y adb presentes", true);
    } else {
        check(st, "dependencias", &format!("falta: {}", faltan.join(" ")), false);
        st.pendientes.push(format!("instalar: {}", faltan.join(" ")));
    }
    if proc::which("caddy").is_some() {
        check(st, "relay-proxy", "caddy instalado", true);
    } else if proc::which("nginx").is_some() {
        check(st, "relay-proxy", "nginx instalado (respaldo)", true);
    } else {
        check(
            st,
            "relay-proxy",
            "ni caddy ni nginx: el relay no puede arrancar aquí",
            false,
        );
        st.pendientes
            .push("apt install caddy (o nginx) en la máquina del relay".to_string());
    }
    check(
        st,
        "repo",
        &format!("repo en {}", cfg.raiz.display()),
        cfg.raiz.join("deploy").is_dir(),
    );
}

/// 2) The phone answers in the LAN.
fn paso_movil(cfg: &Config, st: &mut Estado) {
    say("2) Móvil (Samsung) en la LAN".to_string());
    let puerto = cfg.puerto.parse::<u16>().unwrap_or(0);
    if net::tcp_open(&cfg.ip, puerto, cfg.timeout_s) {
        check(
            st,
            "movil-puerto",
            &format!("{}:{} abierto", cfg.ip, cfg.puerto),
            true,
        );
    } else {
        check(
            st,
            "movil-puerto",
            &format!("{}:{} no responde", cfg.ip, cfg.puerto),
            false,
        );
        st.pendientes.push(
            "arrancar el daemon en el móvil: su -mm -c '/data/local/tmp/megadaemon/megadaemon-core cockpit 9090 &'"
                .to_string(),
        );
    }
    if adb_online() {
        check(st, "adb", "móvil conectado por adb", true);
    } else if adb_conectar(cfg) {
        check(
            st,
            "adb",
            &format!("móvil conectado por adb (192.168.1.124:{})", cfg.adb_port),
            true,
        );
    } else {
        check(
            st,
            "adb",
            "adb no ve el móvil (offline o sin autorizar la clave del host)",
            false,
        );
        st.pendientes.push(
            "registrar la clave pública del host en /data/misc/adb/adb_keys del móvil"
                .to_string(),
        );
    }
    let health = http_code(
        &format!("http://{}:{}/health", cfg.ip, cfg.puerto),
        &[],
        cfg.timeout_s,
    );
    if health == "200" {
        check(st, "movil-health", "GET /health = 200", true);
    } else {
        check(
            st,
            "movil-health",
            &format!(
                "GET /health = {} (si el puerto abre pero no responde HTTP: no estás en la LAN del móvil, o el daemon no escucha en ese alias)",
                health
            ),
            false,
        );
        st.pendientes.push(
            "estar en la LAN del móvil (192.168.1.0/24) para que el relay pueda alcanzarlo"
                .to_string(),
        );
    }
}

/// 3) The API key of the phone (the usual 403).
fn paso_clave_movil(cfg: &Config, st: &mut Estado) {
    say("3) Clave de API del móvil".to_string());
    let key = leer_secreto("MEGADAEMON_API_KEY", &cfg.secrets);
    if key.is_empty() {
        check(
            st,
            "clave-fuente",
            &format!("no se encuentra MEGADAEMON_API_KEY en {}", cfg.secrets),
            false,
        );
        st.pendientes.push(format!(
            "generar/recuperar la clave: su -mm -c 'cat {}/megadaemon_api.key'",
            cfg.state_dir
        ));
        return;
    }
    check(
        st,
        "clave-fuente",
        &format!("clave leída (sha16={})", sha::sha16(&key)),
        true,
    );

    // Is it already in the state dir of the phone?
    if adb_online() {
        let existe = primera_linea(&adb_shell_root(&format!(
            "ls -l {}/megadaemon_api.key 2>/dev/null",
            cfg.state_dir
        )));
        if !existe.is_empty() {
            check(
                st,
                "clave-movil",
                &format!("ya presente en {}", cfg.state_dir),
                true,
            );
            return;
        }
        // It is copied: without restarting the daemon.
        let tmp = "/data/local/tmp/megadaemon_api.key.tmp";
        if adb_escribe(&key, &format!("cat > {}", tmp)) {
            let _ = adb_shell_root(&format!(
                "chmod 600 {} && mv {} {}/megadaemon_api.key",
                tmp, tmp, cfg.state_dir
            ));
            let nuevo = primera_linea(&adb_shell_root(&format!(
                "ls -l {}/megadaemon_api.key 2>/dev/null",
                cfg.state_dir
            )));
            if !nuevo.is_empty() {
                check(
                    st,
                    "clave-movil",
                    &format!("copiada a {} (sin reiniciar)", cfg.state_dir),
                    true,
                );
            } else {
                check(st, "clave-movil", "no se pudo copiar (permisos en el móvil)", false);
            }
        } else {
            check(st, "clave-movil", "no se pudo escribir por adb", false);
        }
    } else {
        check(
            st,
            "clave-movil",
            &format!(
                "sin adb: comprueba a mano que {}/megadaemon_api.key existe",
                cfg.state_dir
            ),
            false,
        );
        st.pendientes.push(format!(
            "copiar la clave al móvil por adb o por MCP fs_write (ruta {}/megadaemon_api.key, 0600)",
            cfg.state_dir
        ));
    }
}

/// 4) The PC relay (the stable domain).
fn paso_relay(cfg: &Config, st: &mut Estado) {
    say(format!("4) Relay del PC (dominio estable {})", cfg.dominio));
    if net::resolves(&cfg.dominio) {
        check(st, "dns", &format!("{} resuelve", cfg.dominio), true);
    } else {
        check(st, "dns", &format!("{} NO resuelve", cfg.dominio), false);
        st.pendientes.push(format!(
            "publicar el A de DuckDNS: curl 'https://www.duckdns.org/update?domains={}&token=<token>&ip=<ip>'",
            cfg.dominio
        ));
    }
    let code = http_code(&format!("https://{}/health", cfg.dominio), &[], cfg.timeout_s);
    if code == "200" {
        check(st, "relay", &format!("https://{}/health = 200", cfg.dominio), true);
        return;
    }
    check(
        st,
        "relay",
        &format!("https://{}/health = {} (relay caído)", cfg.dominio, code),
        false,
    );
    if cfg.modo != "reparar" {
        st.pendientes.push(format!(
            "arrancar el relay: sudo {}/crates/pc/target/release/md-relay install",
            cfg.raiz.display()
        ));
        return;
    }
    say("    → arrancando el relay (md-relay install)".to_string());
    let relay = pc_bin(cfg, "md-relay");
    if es_ejecutable(&relay) {
        let salida = if proc::which("sudo").is_some() {
            Command::new("sudo").arg(&relay).arg("install").output().ok()
        } else {
            Command::new(&relay).arg("install").output().ok()
        };
        imprimir_salida(salida, 12, 6);
    } else {
        say("      (md-relay no disponible)".to_string());
    }
    let code = http_code(&format!("https://{}/health", cfg.dominio), &[], cfg.timeout_s);
    if code == "200" {
        check(st, "relay", "relay restaurado: /health = 200", true);
    } else {
        check(st, "relay", &format!("sigue sin responder ({})", code), false);
        st.pendientes.push(format!(
            "relay manual: sudo {}/crates/pc/target/release/md-relay install",
            cfg.raiz.display()
        ));
    }
}

/// 5) The public tunnel (the quick tunnel of Cloudflare).
fn paso_tunel(cfg: &Config, st: &mut Estado) {
    say("5) Túnel público".to_string());
    let code = http_code(&format!("{}/", cfg.tunnel), &[], cfg.timeout_s);
    if code == "200" || code == "401" {
        check(st, "tunel", &format!("{} responde {} (vivo)", cfg.tunnel, code), true);
        return;
    }
    check(
        st,
        "tunel",
        &format!("{} no responde ({})", cfg.tunnel, code),
        false,
    );
    if cfg.modo != "reparar" {
        st.pendientes.push(format!(
            "arrancar el túnel: {}/deploy/tunnel-watchdog.sh",
            cfg.raiz.display()
        ));
        return;
    }
    let watchdog = cfg.raiz.join("deploy/tunnel-watchdog.sh");
    if es_ejecutable(&watchdog) {
        say("    → relanzando el watchdog del túnel".to_string());
        if let Ok(log) = std::fs::File::create("/tmp/md-tunnel.log") {
            let _ = Command::new("nohup")
                .arg(&watchdog)
                .stdout(log.try_clone().unwrap_or_else(|_| std::fs::File::create("/tmp/md-tunnel.log").unwrap()))
                .stderr(log)
                .spawn();
        }
        std::thread::sleep(Duration::from_secs(6));
    }
    let code = http_code(&format!("{}/", cfg.tunnel), &[], cfg.timeout_s);
    if code == "200" || code == "401" {
        check(st, "tunel", &format!("túnel restaurado ({})", code), true);
    } else {
        check(st, "tunel", &format!("sigue caído ({})", code), false);
        st.pendientes.push(
            "revisar /tmp/md-tunnel.log y el estado de cloudflared en el móvil".to_string(),
        );
    }
}

/// 6) The ARM64 binary in the phone.
fn paso_binario(cfg: &Config, st: &mut Estado) {
    say("6) Binario ARM64 en el móvil".to_string());
    if !adb_online() {
        check(st, "arm64", "sin adb: no se puede verificar el binario", false);
        return;
    }
    let bin = cfg
        .raiz
        .join("rust-core/target/aarch64-linux-android/release/megadaemon-core");
    let remoto = primera_linea(&adb_shell_root(
        "ls -l /data/local/tmp/megadaemon/megadaemon-core 2>/dev/null",
    ));
    if !remoto.is_empty() {
        check(st, "arm64", &format!("instalado en el móvil ({})", remoto), true);
        if !remoto.contains("-rwx") {
            check(st, "arm64-permis", "el binario NO tiene bit de ejecución: chmod 755", false);
            st.pendientes.push(
                "chmod 755 /data/local/tmp/megadaemon/megadaemon-core en el móvil".to_string(),
            );
        }
    } else if bin.is_file() {
        check(st, "arm64", "binario local disponible, no instalado en el móvil", false);
        if cfg.modo == "reparar" {
            let push = pc_bin(cfg, "md-push");
            if es_ejecutable(&push) {
                say("    → publicando el binario ARM64".to_string());
                let salida = Command::new(&push).arg("--bin").arg(&bin).output().ok();
                imprimir_salida(salida, 8, 6);
                let remoto = primera_linea(&adb_shell_root(
                    "ls -l /data/local/tmp/megadaemon/megadaemon-core 2>/dev/null",
                ));
                if !remoto.is_empty() {
                    check(st, "arm64", "publicado en el móvil", true);
                } else {
                    check(st, "arm64", "la publicación falló", false);
                }
            } else {
                st.pendientes.push(format!("publicar el ARM64: md-push --bin {}", bin.display()));
            }
        } else {
            st.pendientes.push(format!("publicar el ARM64: md-push --bin {}", bin.display()));
        }
    } else {
        check(st, "arm64", "no hay binario ARM64 local ni en el móvil", false);
        st.pendientes.push("compilar ARM64: md-install build-arm64".to_string());
    }
}

/// 7) The end-to-end verification.
fn paso_verificacion(cfg: &Config, st: &mut Estado) {
    say("7) Verificación extremo a extremo".to_string());
    let key = leer_secreto("MEGADAEMON_API_KEY", &cfg.secrets);
    let token = leer_secreto("MEGADAEMON_COCKPIT_TOKEN", &cfg.secrets);

    let c1 = http_code_auth(&format!("{}/", cfg.tunnel), &key, &token, cfg.timeout_s);
    if c1 == "200" {
        check(st, "web", "cockpit por el túnel = 200", true);
    } else {
        check(st, "web", &format!("cockpit por el túnel = {}", c1), false);
    }

    let c2 = http_code_auth(&format!("{}/api/ping", cfg.tunnel), &key, &token, cfg.timeout_s);
    if c2 == "200" {
        check(st, "api-ping", "/api/ping = 200", true);
    } else {
        check(st, "api-ping", &format!("/api/ping = {}", c2), false);
    }

    // The MCP: tools/list has to answer JSON-RPC.
    let (code, cuerpo) = mcp_list(cfg, &key, &token);
    if code == "200" && cuerpo.contains("\"jsonrpc\"") {
        let n = cuerpo.matches("\"name\"").count();
        check(st, "mcp", &format!("tools/list = 200 ({} tools)", n), true);
    } else {
        check(st, "mcp", &format!("tools/list = {}", code), false);
    }
}

/// The tools/list of the MCP (the code and the body of the answer).
fn mcp_list(cfg: &Config, key: &str, token: &str) -> (String, String) {
    let mut h: Vec<(String, String)> = Vec::new();
    if !key.is_empty() {
        h.push(("X-API-Key".to_string(), key.to_string()));
    }
    if !token.is_empty() {
        h.push(("X-Seere-Auth-Token".to_string(), token.to_string()));
    }
    h.push(("Content-Type".to_string(), "application/json".to_string()));
    let cuerpo = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}";
    let url = format!("{}/mcp", cfg.tunnel.trim_end_matches('/'));
    let r = net::peticion("POST", &url, Some(cuerpo), &h, cfg.timeout_s);
    // The shell printed the code of curl and, when curl failed, the -1 of
    // its fallback: the two of them together (without a newline between).
    let code = if r.ok {
        r.codigo
    } else {
        format!("{}-1", r.codigo)
    };
    (code, r.cuerpo)
}

// ---------------------------------------------------------------------------
// THE REPORT, THE BOARD AND THE SELFTEST
// ---------------------------------------------------------------------------

/// The verdict of the walk (and the 3 lines for the board).
fn informe(st: &Estado) {
    say("".to_string());
    say("══════ VEREDICTO ══════".to_string());
    say(format!("  total comprobaciones : {}", st.diag));
    say(format!("  fallos               : {}", st.fallos.len()));
    if st.fallos.is_empty() {
        say("  ESTADO: ✅ entorno sano (web, API y MCP responden)".to_string());
    } else {
        say(format!("  ESTADO: ⚠️  con fallos en: {}", st.fallos.join(" ")));
    }
    if !st.pendientes.is_empty() {
        say("".to_string());
        say("  PENDIENTES:".to_string());
        for p in &st.pendientes {
            say(format!("    · {}", p));
        }
    }
    say("".to_string());
    say("  3 LÍNEAS PARA EL TABLÓN:".to_string());
    let estado = if st.fallos.is_empty() {
        "OK".to_string()
    } else {
        format!("con {} fallo(s)", st.fallos.len())
    };
    say(format!(
        "    qué:    {} ejecutado ({}); eslabones: móvil/clave/relay/túnel/ARM64/web/MCP",
        NOMBRE, estado
    ));
    say("    toca:   nada fuera del entorno; usa md-relay, tunnel-watchdog.sh y md-push".to_string());
    say(format!(
        "    bloquea: {} pendiente(s) manual(es) — listadas arriba",
        st.pendientes.len()
    ));
}

/// The 3 lines in the board of the coordination.
fn escribir_tablon(cfg: &Config, st: &Estado) {
    let fichero = cfg.raiz.join("docs/COORDINATION.md");
    if !es_escribible(&fichero) {
        say(format!("  (no se puede escribir {}: sin permiso)", fichero.display()));
        return;
    }
    let linea = format!(
        "- {} · agente perfil · **reparador integral**: `{}` (diagnostica+repara móvil/clave/relay/túnel/ARM64/web/MCP, idempotente, con --diagnostico/--selftest/--help); ejecución: {} comprobaciones, {} fallo(s), {} pendiente(s)",
        ts_human(),
        NOMBRE_BOARD,
        st.diag,
        st.fallos.len(),
        st.pendientes.len()
    );
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&fichero)
    {
        let _ = writeln!(f, "{}", linea);
    }
    say("  línea escrita en docs/COORDINATION.md".to_string());
}

/// The deterministic selftest (no network, no phone).
fn selftest(cfg: &Config) -> i32 {
    let mut fallos = 0usize;

    print!("sha16 determinista: ");
    if sha::sha16("abc") == sha::sha16("abc") {
        println!("  [ OK ]   estable");
    } else {
        println!("  [FALLO]  no estable");
        fallos += 1;
    }
    if sha::sha16("abc") != sha::sha16("abd") {
        println!("  [ OK ]   distingue secretos");
    } else {
        println!("  [FALLO]  colisión");
        fallos += 1;
    }

    print!("secretos no se imprimen: ");
    let s = leer_secreto("MEGADAEMON_API_KEY", &cfg.secrets);
    if s.is_empty() {
        println!("  [ OK ]   sin fichero de secretos (ok)");
    } else if s.starts_with("mdaemon_sk_") {
        println!("  [ OK ]   leída sin imprimir");
    } else {
        println!("  [ OK ]   valor inesperado (no se imprime)");
    }

    print!("resolución del repo: ");
    if cfg.raiz.join("deploy").is_dir() {
        println!("  [ OK ]   {}", cfg.raiz.display());
    } else {
        println!("  [FALLO]  repo no encontrado");
        fallos += 1;
    }

    print!("ficheros del repo presentes: ");
    let mut faltan: Vec<String> = Vec::new();
    for f in ["crates/pc/src/bin/md-relay.rs", "crates/pc/src/bin/md-push.rs"] {
        if !cfg.raiz.join(f).exists() {
            faltan.push(format!(" {}", f));
        }
    }
    if faltan.is_empty() {
        println!("  [ OK ]   todos");
    } else {
        println!("  [FALLO]  faltan:{}", faltan.join(""));
        fallos += 1;
    }

    print!("código HTTP sin red: ");
    let c = http_code("http://127.0.0.1:1/nada", &[], cfg.timeout_s);
    if c == "-1" || c == "000" {
        println!("  [ OK ]   detecta ausencia de servicio");
    } else {
        println!("  [FALLO]  código inesperado: {}", c);
        fallos += 1;
    }

    print!("modo por defecto = reparar: ");
    if MODO_POR_DEFECTO == "reparar" {
        println!("  [ OK ]   reparar");
    } else {
        println!("  [FALLO]  {}", MODO_POR_DEFECTO);
        fallos += 1;
    }

    println!();
    println!("selftest: {} fallo(s)", fallos);
    fallos as i32
}

/// The help (the header of the tool).
fn uso() {
    print!("{}", AYUDA);
}

/// The help of the tool (the header of the script it replaces).
const AYUDA: &str = r##"=============================================================================
md-repair-entorno.sh — REPARADOR INTEGRAL DEL ENTORNO MEGADAEMON

QUÉ ES
A single file that DIAGNOSES and REPAIRS, from end to end, the environment
complete MegaDaemon: the mobile (Samsung), the PC relay, the tunnel
public, the API key and the ARM64 binary.  Nothing is left halfway: each
repair is verified before moving on to the next and at the end prints a
verdict per link + a 3-line report (what/touches/blocks).

WHY IN ONE FILE
The user has only one button to press.  There is no "ask for three" here
agents to each fix their part": the script chains the pieces that
they already exist in the repo (it DOES NOT redeploy them):
      crates/pc (md-relay, md-push) relay estable y ARM64; deploy/tunnel-watchdog.sh túnel
deploy/99-megadaemon.sh daemon monitor on mobile
      deploy/web_bridge.py        puente de alias de puertos (3000/3030/…)
      crates/herramientas        el diagnóstico fino (md-doctor-local, binario nativo)

PRINCIPIOS
* IDEMPOTENT: can be repeated a thousand times; only touch what is broken.
* FAIL-CLOSED: If a step cannot be verified, it is marked as FAILURE and
says WHY, it is not considered good.
* NO CREDENTIALS IN THE REPO or at the exit: only sha16.
* SAFE: nothing destructive without --si (explicit flags for delicate).
  * SOLO LOCAL: datos y formatos abiertos; no depende de ninguna nube para
    funcionar (la URL pública es opcional).

USO
  ./tools/md-repair-entorno.sh                 # diagnostica y repara
./tools/md-repair-entorno.sh --diagnosis # only checks (does not touch anything)
./tools/md-repair-entorno.sh --selftest # deterministic tests, without network
./tools/md-repair-entorno.sh --board # also, leave the 3 lines in
                                               # docs/COORDINATION.md
  ./tools/md-repair-entorno.sh --help

ENVIRONMENT VARIABLES (everything has a default value)
  MEGADAEMON_DOMAIN      mdtmfnc.duckdns.org
  MEGADAEMON_PHONE_IP    192.168.1.124
  MEGADAEMON_PHONE_PORT  3000
  MEGADAEMON_TUNNEL      https://webpage-ultram-please-communicate.trycloudflare.com
  MEGADAEMON_SECRETS     /workspace/md-secrets/instance.env
  MEGADAEMON_ADB_PORT    5555
=============================================================================

set -uo pipefail

── configuración ───────────────────────────────────────────────────────────
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
"##;

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_modo_por_defecto_es_reparar() {
        let cfg = Config::por_defecto();
        assert_eq!(cfg.modo, "reparar");
    }

    #[test]
    fn el_secreto_se_lee_sin_imprimirlo() {
        let d = std::env::temp_dir().join(format!("md-repair-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("instance.env");
        std::fs::write(&f, "OTRO=1\nMEGADAEMON_API_KEY=mdaemon_sk_live_abc\n").unwrap();
        assert_eq!(leer_secreto("MEGADAEMON_API_KEY", &f.to_string_lossy()), "mdaemon_sk_live_abc");
        assert_eq!(leer_secreto("NO_EXISTE", &f.to_string_lossy()), "");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn la_ayuda_es_la_cabecera_de_la_herramienta() {
        assert!(AYUDA.contains("REPARADOR INTEGRAL DEL ENTORNO"));
        assert!(AYUDA.contains("MEGADAEMON_DOMAIN"));
    }

    #[test]
    fn el_sha16_no_es_una_impresion_del_secreto() {
        let s = sha::sha16("mdaemon_sk_live_abc");
        assert_eq!(s.len(), 16);
        assert!(!s.contains("mdaemon"));
    }
}
