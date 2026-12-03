//! SALUD DEL MÓVIL: `estado-movil.sh` + `verificar-movil.sh` en Rust.
//!
//! POR QUÉ EN RUST Y NO EN SHELL
//! -----------------------------
//! MEASURED: el shell de Android NO tiene `curl` ni `wget`.  Los scripts de
//! estado tenían que traer `toybox wget` o resignarse a no mirar `/health`.
//! Aquí el chequeo HTTP va con sockets POSIX: sin `curl`, sin `wget`, sin
//! binario externo.
//!
//! MEASURED: el `tunnel.log` puede traer `api.trycloudflare.com`, que NO es
//! un túnel (es la API de Cloudflare).  Aquí se filtra en código.

extern crate alloc;

use crate::config::Config;
use crate::hallazgo::{Informe, Veredicto};
use crate::net;
use crate::sha256::sha256_hex;
use crate::sys;
use crate::util;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// La URL REAL del túnel: la última del `tunnel.log` que NO sea `api.*`, y
/// si no hay, el fichero `tunnel.url`.
///
/// Es lo que pedía `estado-movil.sh`.
pub fn leer_tunel(cfg: &Config) -> String {
    let prefs = [cfg.prefijo.as_str(), "/data/adb/megadaemon"];
    let mut mejor = String::new();
    for pre in prefs.iter() {
        let log = format!("{pre}/tunnel.log");
        let Some(texto) = util::leer_acotado(&log, 1024 * 1024) else {
            continue;
        };
        let bytes = texto.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'h' && i + 8 <= bytes.len() && &texto[i..i + 8] == "https://" {
                let mut j = i + 8;
                let mut host = String::new();
                while j < bytes.len() {
                    let c = bytes[j];
                    if c == b'/' || c == b'"' || c == b' ' || c == b'\n' {
                        break;
                    }
                    host.push(c as char);
                    j += 1;
                }
                // `api.trycloudflare.com` es la API de Cloudflare, NO el
                // túnel (MEASURED: el `grep` del shell lo cogía).
                if host.contains(".trycloudflare.com") && !host.starts_with("api.") {
                    mejor = format!("https://{host}");
                }
                i = j;
            } else {
                i += 1;
            }
        }
    }
    if !mejor.is_empty() {
        return mejor.chars().take(400).collect();
    }
    for pre in prefs.iter() {
        let u = format!("{pre}/tunnel.url");
        if let Some(b) = util::leer(&u) {
            let b = util::trim(&b).to_string();
            // MEASURED (2026-12-01, móvil del jefe): el fichero llegó a valer
            // "https://api.trycloudflare.com" (la API de Cloudflare, NO un
            // túnel) y el forense lo daba por bueno.
            if !b.is_empty() && util::url_tunel_valida(&b) {
                return b.chars().take(400).collect();
            }
        }
    }
    String::new()
}

/// Los procesos de MegaDaemon, leídos de `/proc` (sin `pgrep`: `pgrep` no
/// existe en todos los Android).
///
/// El texto es `"<pid> <argv0>"` por línea (como el C).  MEASURED: el C
/// leía el `cmdline` CRUDO y lo imprimía con `%.400s`, que corta en el
/// primer NUL ⇒ sólo sale el `argv[0]`.  Aquí es lo mismo.
pub fn procesos_megadaemon() -> String {
    let mut out = String::new();
    let mut n = 0usize;
    for pid in util::pids() {
        let Some(cmd) = util::cmdline_primero(pid) else {
            continue;
        };
        if !cmd.contains("megadaemon") && !cmd.contains("cloudflared") {
            continue;
        }
        let item = format!("{} {}", pid, &cmd[..cmd.len().min(400)]);
        if out.len() + item.len() + 2 >= 1024 {
            break;
        }
        out.push_str(&item);
        out.push('\n');
        n += 1;
        if n >= 8 {
            break;
        }
    }
    if n == 0 {
        "ninguno".to_string()
    } else {
        out
    }
}

/// Cuántos procesos vivos hay cuyo `argv[0]` contiene `patron`.
///
/// MEASURED (2026-11-30, móvil): el mddoctor relanzaba el supervisor
/// INCONDICIONALMENTE ⇒ con uno ya vivo quedaban DOS, el segundo no podía
/// coger el puerto del daemon (EADDRINUSE) y el móvil se quedaba SIN
/// daemon (el verificador: "supervisor: 2 procesos" y "daemon: NINGUN
/// proceso").  Antes de relanzar hay que preguntar si ya hay uno.
pub fn vivos_con(patron: &str) -> usize {
    let self_pid = sys::getpid();
    let mut n = 0usize;
    for pid in util::pids() {
        if pid == self_pid {
            continue;
        }
        if let Some(cmd) = util::cmdline_primero(pid) {
            if cmd.contains(patron) {
                n += 1;
            }
        }
    }
    n
}

/// Termina los procesos cuyo `argv[0]` contiene `patron`.
///
/// `SIGTERM` primero y `SIGKILL` si hace falta.  Devuelve cuántos ha
/// terminado.
///
/// CERO FORKS: se recorren los PIDs y se mandan señales; no se lanza
/// ningún proceso hijo (el bug que tumbó el móvil el 2026-11-30 era
/// justamente forquear en el barrido).
pub fn matar(patron: &str, espera_ms: i32) -> i32 {
    let self_pid = sys::getpid();
    let mut pids: Vec<i32> = Vec::new();
    for pid in util::pids() {
        if pid == self_pid {
            continue;
        }
        if let Some(cmd) = util::cmdline_primero(pid) {
            if cmd.contains(patron) {
                pids.push(pid);
                if pids.len() >= 64 {
                    break;
                }
            }
        }
    }
    for pid in &pids {
        sys::kill(*pid, libc::SIGTERM);
    }
    if !pids.is_empty() && espera_ms > 0 {
        nanosleep(espera_ms);
    }
    let mut n = 0i32;
    for pid in &pids {
        if sys::kill(*pid, 0) {
            sys::kill(*pid, libc::SIGKILL);
        } else {
            n += 1;
        }
    }
    n
}

/// Duerme `ms` milisegundos.
pub fn nanosleep(ms: i32) {
    sys::dormir_ms(ms);
}

/// Las últimas `n` líneas de un fichero.
///
/// El C usaba una ventana estática de 16 líneas × 256 bytes (sin `malloc`);
/// aquí se lee el fichero y se cogen las últimas líneas, con el mismo tope
/// de 16 líneas y 255 bytes por línea.
pub fn tail_file(path: &str, n: usize) -> String {
    let mut out = String::new();
    if n == 0 {
        return out;
    }
    let n = n.min(16);
    let Some(texto) = util::leer_acotado(path, 1024 * 1024) else {
        return out;
    };
    let lineas: Vec<&str> = texto.lines().collect();
    let inicio = lineas.len().saturating_sub(n);
    for l in &lineas[inicio..] {
        let l = &l[..l.len().min(255)];
        if out.len() + l.len() + 2 >= 1024 {
            break;
        }
        out.push_str(l);
        if !l.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// El binario en servicio: es un ELF válido y de qué arquitectura.
pub fn elf_info(path: &str) -> String {
    let Some(h) = util::leer_acotado(path, 20) else {
        return "no se puede leer".to_string();
    };
    let b = h.as_bytes();
    if b.len() < 20 || b[0] != 0x7f || b[1] != b'E' || b[2] != b'L' || b[3] != b'F' {
        return "NO es un ELF (fichero roto o no es un binario)".to_string();
    }
    let clase = match b[4] {
        2 => "64-bit",
        1 => "32-bit",
        _ => "??",
    };
    let ma = (b[18] as u16) | ((b[19] as u16) << 8);
    let arch = match ma {
        0x3e => "x86-64",
        0xb7 => "aarch64",
        0x03 => "x86",
        0x28 => "arm",
        _ => "desconocida",
    };
    format!("ELF {clase} {arch}")
}

/// El binario en servicio (el primero que exista).
pub fn binario_en_servicio(cfg: &Config) -> Option<String> {
    let candidatos = [
        format!("{}/megadaemon-core", cfg.prefijo),
        "/data/adb/megadaemon/megadaemon-core".to_string(),
    ];
    candidatos.into_iter().find(|c| util::existe(c))
}

/// El estado del móvil (la función `salud` del C).
///
/// `espera` son segundos de espera por `/health` (el bucle de espera de
/// `verificar-movil.sh`, contra el ORIGEN local: la parte que funciona
/// sin TLS).
pub fn salud(cfg: &Config, informe: &mut Informe, espera: i32) {
    let url = leer_tunel(cfg);
    if !url.is_empty() {
        informe.add("tunel", &url, Veredicto::Ok, "la URL publica del movil");
    } else {
        informe.add(
            "tunel",
            "NO ENCONTRADO",
            Veredicto::Aviso,
            "ni tunnel.log ni tunnel.url: el tunel no esta levantado",
        );
    }

    // ¿El túnel está vivo?  DNS + TCP, sin curl.  Esto dice SI el corte
    // está en el DNS, en el túnel o más abajo.
    if !url.is_empty() {
        let host = net::url_host(&url);
        let r = net::tcp_puerto(&host, 443, 3000);
        if r == net::TCP_CONECTA {
            informe.add(
                "tunel-tcp",
                &host,
                Veredicto::Ok,
                "el tunel acepta conexiones en el 443",
            );
        } else if r == net::TCP_RESUELVE {
            informe.add(
                "tunel-tcp",
                &host,
                Veredicto::Critico,
                "el host resuelve pero el 443 NO acepta: el tunel esta caido",
            );
        } else {
            informe.add(
                "tunel-tcp",
                &host,
                Veredicto::Critico,
                "el host del tunel NO resuelve: el corte esta en el DNS",
            );
        }
    }

    let mut body = [0u8; 4096];
    let mut code = 0i32;
    let limite = crate::disco::ahora_epoch() + if espera > 0 { espera as i64 } else { 0 };
    loop {
        code = net::http_get("127.0.0.1", 9090, "/health", &mut body);
        if code == 200 || espera <= 0 || crate::disco::ahora_epoch() >= limite {
            break;
        }
        sys::dormir_ms(3000);
    }

    if code == 200 {
        let cuerpo = util::leer_acotado("/dev/null", 1).unwrap_or_default();
        let _ = cuerpo;
        let texto = cuerpo_de(&body);
        let build = net::json_campo(&texto, "short");
        let v = format!("HTTP 200 (build {build})");
        informe.add(
            "daemon-health",
            &v,
            Veredicto::Ok,
            "el daemon responde en 127.0.0.1:9090",
        );
    } else if code > 0 {
        let v = format!("HTTP {code}");
        informe.add(
            "daemon-health",
            &v,
            Veredicto::Critico,
            "el daemon contesta pero con error",
        );
    } else {
        informe.add(
            "daemon-health",
            "sin respuesta",
            Veredicto::Critico,
            "el daemon NO responde en 127.0.0.1:9090: muerto o el puerto esta ocupado",
        );
    }

    let procs = procesos_megadaemon();
    let v: String = procs.chars().take(200).collect();
    let hay = procs.contains("megadaemon-core");
    informe.add(
        "procesos-mv",
        &v,
        if hay { Veredicto::Ok } else { Veredicto::Aviso },
        if hay {
            "el daemon esta en ejecucion"
        } else {
            "no hay ningun megadaemon-core vivo"
        },
    );

    let svc_sup = format!("{}/99-megadaemon.sh", cfg.service_d);
    let svc_kep = format!("{}/97-megadaemon-keeper.sh", cfg.service_d);
    let hay_sup = util::existe(&svc_sup);
    let hay_kep = util::existe(&svc_kep);
    let v = format!(
        "supervisor={} keeper={}",
        if hay_sup { "si" } else { "no" },
        if hay_kep { "si" } else { "no" }
    );
    informe.add(
        "autoarranque",
        &v,
        if hay_sup {
            Veredicto::Ok
        } else {
            Veredicto::Critico
        },
        if hay_sup {
            "el supervisor esta instalado: el daemon arranca solo"
        } else {
            "NO hay supervisor: el daemon no se levanta tras un reinicio"
        },
    );

    match binario_en_servicio(cfg) {
        Some(binpath) => {
            let hex = sha256_hex(&binpath);
            let v: String = hex.chars().take(64).collect();
            informe.add(
                "sha-servicio",
                &v,
                Veredicto::Ok,
                "sha256 del binario en servicio",
            );
            let elf = elf_info(&binpath);
            informe.add(
                "elf-servicio",
                &elf,
                if elf.starts_with("ELF") {
                    Veredicto::Ok
                } else {
                    Veredicto::Critico
                },
                "cabecera ELF del binario en servicio (arquitectura y validez)",
            );
        }
        None => {
            informe.add(
                "sha-servicio",
                "sin binario",
                Veredicto::Aviso,
                "no se encuentra megadaemon-core en el movil",
            );
        }
    }

    let autolog = format!("{}/state/auto_update.log", cfg.prefijo);
    let ult = util::trim(&tail_file(&autolog, 1)).to_string();
    if !ult.is_empty() {
        let v: String = ult.chars().take(200).collect();
        informe.add(
            "auto-update",
            &v,
            Veredicto::Ok,
            "ultima linea del log del auto-actualizador",
        );
    }
}

/// El cuerpo del buffer HTTP como texto.
fn cuerpo_de(buf: &[u8]) -> String {
    let fin = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..fin]).into_owned()
}

/// Texto extra del modo salud (sólo modo texto): las colas de log.
pub fn salud_tails(cfg: &Config) -> String {
    let mut s = String::new();
    let autolog = format!("{}/state/auto_update.log", cfg.prefijo);
    let daemonlog = "/sdcard/megadaemon.log";
    s.push_str("\n--- ultimo estado del auto-actualizador ---\n");
    s.push_str(&tail_file(&autolog, 6));
    s.push_str("--- ultimas lineas del log del daemon ---\n");
    s.push_str(&tail_file(daemonlog, 12));
    s.push_str("--- cuerpo de /health (primeros 600 bytes) ---\n");
    let mut body = [0u8; 4096];
    if net::http_get("127.0.0.1", 9090, "/health", &mut body) != 0 {
        let texto = cuerpo_de(&body);
        s.push_str(&texto.chars().take(600).collect::<String>());
        s.push('\n');
    }
    s
}

/// EL AUTOTEST: el propio diagnóstico se prueba a sí mismo.
///
/// Comprueba que responden las sondas que usa este binario.
/// Las sondas del autotest (públicas: el banco las usa para saber cuántas
/// DEBERÍAN fallar en una plataforma que no tiene esa sonda).
pub const SONDAS: [(&str, &str); 10] = [
        ("meminfo", "/proc/meminfo"),
        ("loadavg", "/proc/loadavg"),
        ("uptime", "/proc/uptime"),
        ("self-status", "/proc/self/status"),
        ("mounts", "/proc/mounts"),
        ("pressure-cpu", "/proc/pressure/cpu"),
        ("power_supply", "/sys/class/power_supply"),
        ("thermal", "/sys/class/thermal"),
        ("class-net", "/sys/class/net"),
    ("self-limits", "/proc/self/limits"),
];

pub fn autotest() -> (usize, usize, usize) {
    let sondas = SONDAS;
    let mut ok = 0usize;
    let mut total = 0usize;
    let mut fallos = 0usize;
    for (_n, r) in sondas.iter() {
        total += 1;
        // MEASURED: el C abría los DIRECTORIOS (/sys/class/thermal,
        // /sys/class/net, /sys/class/power_supply) con open+read; en un
        // directorio `read` falla con EISDIR => declaraba 3 sondas
        // "rotas" SIEMPRE en un móvil real.  Un directorio EXISTE; lo que
        // tiene que poder leerse es un FICHERO.
        let bien = if crate::sys::es_dir(r) {
            true
        } else {
            util::leer_acotado(r, 64).is_some()
        };
        if bien {
            ok += 1;
        } else {
            fallos += 1;
        }
    }
    (ok, total, fallos)
}
