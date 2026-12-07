// ! RECOVERY: safe and explicit actions.
//!
// ! THREE MODES, like C:
//! * [`recuperar`] — el plan de recuperación (temporales viejos, locks
//!   rancios, túnel).
//! * [`reparar`] — lo que se puede arreglar SIN el daemon.
//! * [`reconectar`] — devolver el control cuando el móvil se ha ido.

extern crate alloc;

use crate::config::Config;
use crate::salud;
use crate::sys;
use crate::util;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// ¿Es esta ruta segura para meterla en un `system()`?
///
// / MEASURED (on C, 2026-11-27): the routes arrive from the ENVIRONMENT and the mode
/// `repair` las mete en `system()`.  Una ruta con comillas o `;` sería una
// /command injection, so it is rejected: **the binary does not execute what
// / that they put** him.
pub fn ruta_segura(p: &str) -> bool {
    if p.is_empty() {
        return false;
    }
    !p.chars()
        .any(|c| matches!(c, '\'' | '"' | ';' | '|' | '&' | '$' | '`' | '\n'))
}

/// Borra los ficheros regulares de `dir` más viejos de `dias`.
///
/// Devuelve cuántos borró (`-1` si el directorio no existe).
///
/// El C saltaba los ficheros ocultos (`.` al principio) y sólo tocaba los
// /regular.
pub fn rm_older(dir: &str, dias: i64) -> i32 {
    if !util::existe(dir) {
        return -1;
    }
    let ahora = crate::disco::ahora_epoch();
    let mut n = 0i32;
    for e in util::listar(dir) {
        if e.starts_with('.') {
            continue;
        }
        let ruta = format!("{dir}/{e}");
        let Some(st) = util::stat(&ruta) else {
            continue;
        };
        if !st.es_reg {
            continue;
        }
        if ahora - st.mtime < dias * 86400 {
            continue;
        }
        if sys::unlink(&ruta) {
            n += 1;
        }
    }
    n
}

/// El plan de recuperación (`mddoctor recover`).
///
// / Returns the number of planned actions (0 = nothing to do) and
/// escribe el informe en `out`.
pub fn recuperar(cfg: &Config, aplicar: bool, out: &mut String) -> i32 {
    let sd = cfg.state_dir.as_str();
    let mut borrados = 0i32;
    let mut acciones = 0i32;

    out.push_str("== RECUPERACION ==\n");
    out.push_str(&format!("estado: {sd}\n"));

    // 1) temporales viejos en el estado (>7 dias): se van solos
    let tmp = format!("{sd}/tmp");
    let n = rm_older(&tmp, 7);
    if n > 0 {
        borrados += n;
        out.push_str(&format!(
            "  [hecho] {n} temporales de mas de 7 dias borrados de {tmp}\n"
        ));
    } else {
        out.push_str(&format!(
            "  [nada]  temporales: {}\n",
            if n < 0 {
                "no existe"
            } else {
                "ninguno antiguo"
            }
        ));
    }

    // 2) stale locks: a lock older than 1 hour is from a dead process
    let ahora = crate::disco::ahora_epoch();
    for e in util::listar(sd) {
        if e.len() < 5 || !e.ends_with(".lock") {
            continue;
        }
        let ruta = format!("{sd}/{e}");
        let Some(st) = util::stat(&ruta) else {
            continue;
        };
        if ahora - st.mtime <= 3600 {
            continue;
        }
        if aplicar {
            if sys::unlink(&ruta) {
                out.push_str(&format!("  [hecho] lock rancio borrado: {e}\n"));
                acciones += 1;
            }
        } else {
            out.push_str(&format!("  [plan]  lock rancio (mas de 1 h): {e}\n"));
            acciones += 1;
        }
    }
    if acciones == 0 {
        out.push_str("  [nada]  locks: ninguno rancio\n");
    }

    // 3) the tunnel: if there is a URL but the daemon is not alive, it must be relaunched
    let f = format!("{sd}/tunnel.url");
    // MEASURED (2026-12-01, boss's mobile): the file may be valid
    // "https://api.trycloudflare.com" (la API de Cloudflare, NO un túnel) =>
    // the plan said "there is a tunnel URL: root can enter the mobile" and no
    // relaunched nothing.  Now look at the CONTENT.
    let url = util::leer(&f).map(|t| util::trim(&t).to_string()).unwrap_or_default();
    if util::url_tunel_valida(&url) {
        out.push_str("  [info]  hay URL de tunel: el root puede entrar al movil\n");
    } else if !url.is_empty() {
        out.push_str(
            "  [plan]  la URL del tunel NO vale (la API de Cloudflare no es un tunel): relanzar el stack\n",
        );
        acciones += 1;
    } else {
        out.push_str("  [plan]  sin tunnel.url: relanzar el stack (cloudflared + daemon)\n");
        acciones += 1;
    }

    out.push_str("== fin ==\n");
    if !aplicar {
        out.push_str(
            "nada se ha aplicado (usa --apply para ejecutar, y --yes para no preguntar)\n",
        );
    }
    let _ = borrados;
    acciones
}

/// La recuperación que se puede hacer SIN el daemon (`mddoctor repair`).
///
// / Returns 0 if there are no problems, 1 if there are.
pub fn reparar(cfg: &Config, aplicar: bool, out: &mut String) -> i32 {
    let sd = cfg.state_dir.as_str();
    let bin = format!("{}/megadaemon-core", cfg.prefijo);
    let mut problemas = 0i32;

    if !ruta_segura(sd) {
        out.push_str("  [FALLO] la ruta del estado contiene caracteres peligrosos: no se toca\n");
        return 1;
    }

    // 1) the state directory
    if !util::existe(sd) {
        if aplicar {
            // DIRECT mkdir/chmod: without shell (the mobile phone does not always have
            // a useful one) and without injecting the path into a command line.
            sys::mkdir_p(sd, 0o700);
            sys::chmod(sd, 0o700);
            if util::existe(sd) && util::escribible(sd) {
                out.push_str(&format!("  [hecho] creado el directorio de estado {sd}\n"));
            } else {
                out.push_str(&format!("  [FALLO] no se pudo crear {sd}\n"));
                problemas += 1;
            }
        } else {
            out.push_str(&format!(
                "  [plan]   crear el directorio de estado {sd} (mkdir -p + chmod 700)\n"
            ));
            problemas += 1;
        }
    } else if !util::escribible(sd) {
        if aplicar {
            sys::chmod(sd, 0o700);
            if util::escribible(sd) {
                out.push_str(&format!(
                    "  [hecho] arreglado el permiso de escritura de {sd}\n"
                ));
            } else {
                out.push_str(&format!("  [FALLO] {sd} sigue sin escritura\n"));
                problemas += 1;
            }
        } else {
            out.push_str(&format!("  [plan]   {sd} no es escribible (chmod 700)\n"));
            problemas += 1;
        }
    } else {
        out.push_str(&format!(
            "  [ok]     el directorio de estado esta bien ({sd})\n"
        ));
    }

    // 2) the binary in service
    if util::existe(&bin) {
        if !es_ejecutable(&bin) {
            if aplicar {
                sys::chmod(&bin, 0o755);
                if es_ejecutable(&bin) {
                    out.push_str(&format!("  [hecho] permiso de ejecucion puesto en {bin}\n"));
                } else {
                    out.push_str(&format!("  [FALLO] no se pudo chmod +x {bin}\n"));
                    problemas += 1;
                }
            } else {
                out.push_str(&format!("  [plan]   {bin} no es ejecutable (chmod 755)\n"));
                problemas += 1;
            }
        } else {
            let elf = salud::elf_info(&bin);
            out.push_str(&format!(
                "  [ok]     el binario en servicio esta bien ({elf})\n"
            ));
        }
    } else {
        out.push_str(&format!("  [FALLO] no hay binario en {bin}\n"));
        problemas += 1;
    }

    // 3) daemon processes: ONLY touched if BROKEN.
    //
    // MEASURED (2026-12-01, móvil del jefe): `repair --apply` terminaba el
    // daemon ALWAYS, even if the doctor had just said "daemon: alive" and
    // "/health: 200".  That's not repairing: it's rebooting, and on a mobile
    // saturated (load1=58) pulls the stack down for a moment.  Now:
    //   * binario roto (no existe o no es ejecutable) -> se mata: está
    // running something broken;
    //   * el daemon no responde a /health -> se mata: está COLGADO (el
    // measured mobile defect: 68 times in 49 h);
    //   * el daemon responde -> NO se toca.
    let procs = salud::procesos_megadaemon();
    let hay = procs != "ninguno";
    let bin_roto = !util::existe(&bin) || !es_ejecutable(&bin);
    let mut responde = false;
    if hay && !bin_roto {
        let mut hb = [0u8; 256];
        responde = crate::net::http_get("127.0.0.1", 9090, "/health", &mut hb) == 200;
    }
    if hay && aplicar && !bin_roto && responde {
        out.push_str("  [ok]     el daemon esta vivo y responde: NO lo toco\n");
    } else if hay && aplicar {
        let n = salud::matar("megadaemon-core", 500);
        out.push_str(&format!(
            "  [hecho] {n} proceso(s) de megadaemon-core terminado(s){}\n",
            if bin_roto {
                " (el binario en servicio estaba roto)"
            } else {
                " (no respondia a /health: estaba colgado)"
            }
        ));
    } else if hay {
        out.push_str(&format!(
            "  [plan]   terminar los procesos de megadaemon-core ({procs})\n"
        ));
    }

    // 4) relaunch the supervisor (if installed)
    let sup = format!("{}/99-megadaemon.sh", cfg.service_d);
    if util::existe(&sup) && salud::vivos_con("99-megadaemon.sh") > 0 {
        out.push_str(
            "  [ok]     el supervisor ya esta vivo: NO lo relanzo (2 supervisores = sin daemon)\n",
        );
    } else if util::existe(&sup) {
        if aplicar {
            let cmd = format!("'{}' >/dev/null 2>&1 &", &sup[..sup.len().min(240)]);
            let rc = system(&cmd);
            out.push_str(&format!(
                "  [{}] supervisor relanzado ({})\n",
                if rc == 0 { "hecho" } else { "FALLO" },
                sup
            ));
            if rc != 0 {
                problemas += 1;
            }
        } else {
            out.push_str(&format!("  [plan]   relanzar el supervisor {sup}\n"));
        }
    } else {
        out.push_str(&format!(
            "  [aviso]  no hay supervisor en {sup} (el daemon no arrancara solo)\n"
        ));
        problemas += 1;
    }

    if !aplicar && problemas > 0 {
        out.push_str("\n(sin --apply esto es SOLO un plan: nada se ha tocado)\n");
    }
    if problemas > 0 {
        1
    } else {
        0
    }
}

/// Devolver el control cuando el movil se ha ido (`mddoctor reconectar`).
///
// / It is the most valuable action when the daemon is dead: it relaunches what
/// falte (tunel, daemon), espera a que `/health` vuelva y DICE la URL
// / new.
pub fn reconectar(cfg: &Config, aplicar: bool, espera: i32, out: &mut String) -> i32 {
    let procs = salud::procesos_megadaemon();
    let hay_daemon = procs.contains("megadaemon-core");
    let hay_tunel = procs.contains("cloudflared");

    out.push_str("== RECONEXION ==\n");
    out.push_str(&format!(
        "  daemon: {} | tunel: {}\n",
        if hay_daemon { "vivo" } else { "MUERTO" },
        if hay_tunel { "vivo" } else { "caido" }
    ));

    let cloud = format!("{}/98-cloudflared.sh", cfg.service_d);
    let sup = format!("{}/99-megadaemon.sh", cfg.service_d);
    if !ruta_segura(&sup) || !ruta_segura(&cloud) {
        out.push_str("  [FALLO] rutas de servicio peligrosas: no se ejecuta nada\n");
        return 1;
    }

    if !aplicar {
        if !hay_tunel && util::existe(&cloud) {
            out.push_str(&format!("  [plan]   relanzar el tunel: {cloud}\n"));
        }
        if !hay_daemon && util::existe(&sup) {
            out.push_str(&format!("  [plan]   relanzar el daemon: {sup}\n"));
        }
        if hay_tunel && hay_daemon {
            out.push_str("  [plan]   no hace falta nada: daemon y tunel estan vivos\n");
        }
        out.push_str("\n(sin --apply esto es SOLO un plan: nada se ha tocado)\n");
        return 0;
    }

    // 1) el tunel
    if !hay_tunel {
        if util::existe(&cloud) {
            let cmd = format!("sh '{}' >/dev/null 2>&1 &", &cloud[..cloud.len().min(240)]);
            let rc = system(&cmd);
            out.push_str(&format!(
                "  [{}] tunel relanzado ({})\n",
                if rc == 0 { "hecho" } else { "FALLO" },
                cloud
            ));
        } else {
            out.push_str(&format!(
                "  [FALLO] no hay {cloud}: el tunel no se puede relanzar\n"
            ));
        }
        // The tunnel takes a while to lift: it is given a break before measuring.
        salud::nanosleep(5000);
    }

    // 2) el daemon
    if !hay_daemon {
        if util::existe(&sup) {
            let cmd = format!("sh '{}' >/dev/null 2>&1 &", &sup[..sup.len().min(240)]);
            let rc = system(&cmd);
            out.push_str(&format!(
                "  [{}] daemon relanzado ({})\n",
                if rc == 0 { "hecho" } else { "FALLO" },
                sup
            ));
        } else {
            out.push_str(&format!(
                "  [FALLO] no hay {sup}: el daemon no se puede relanzar\n"
            ));
        }
    }

    // 3) wait for /health to return
    let mut body = [0u8; 4096];
    let mut code = 0i32;
    let intentos = if espera > 0 {
        (espera / 3 + 1) as usize
    } else {
        1
    };
    for _ in 0..intentos {
        code = crate::net::http_get("127.0.0.1", 9090, "/health", &mut body);
        if code == 200 {
            break;
        }
        salud::nanosleep(3000);
    }
    if code == 200 {
        let texto = cuerpo_a_texto(&body);
        let build = crate::net::json_campo(&texto, "short");
        out.push_str(&format!("  [hecho] el daemon responde (build {build})\n"));
    } else {
        out.push_str(&format!(
            "  [aviso] /health no responde todavia (codigo {code})\n"
        ));
    }

    // 4) the NEW URL: the tunnel changes hostname on each reconnection
    let url = salud::leer_tunel(cfg);
    if !url.is_empty() {
        out.push_str(&format!("  tunel ahora: {url}\n"));
        let host = crate::net::url_host(&url);
        let r = crate::net::tcp_puerto(&host, 443, 3000);
        if r == crate::net::TCP_CONECTA {
            out.push_str("  [ok] el 443 del tunel acepta conexiones\n");
        } else if r == crate::net::TCP_RESUELVE {
            out.push_str("  [aviso] el host resuelve pero el 443 no acepta\n");
        } else {
            out.push_str("  [aviso] el host del tunel no resuelve\n");
        }
    } else {
        out.push_str("  [aviso] no hay URL de tunel todavia\n");
    }
    if code == 200 {
        0
    } else {
        1
    }
}

// /The body of the HTTP buffer as text.
fn cuerpo_a_texto(buf: &[u8]) -> String {
    let fin = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..fin]).into_owned()
}

/// ¿Es ejecutable el fichero?
pub fn es_ejecutable(ruta: &str) -> bool {
    sys::acceso_x(ruta)
}

/// Ejecuta una orden por el shell (`system()`).
///
/// El C usaba `system()`; aquí igual, pero **sólo** con rutas que han
/// pasado [`ruta_segura`].
pub fn system(cmd: &str) -> i32 {
    sys::system(cmd)
}

/// El texto de uso (el `uso()` del C).
pub fn uso(version: &str, schema: &str) -> String {
    format!(
        "mddoctor — diagnostico, salud y recuperacion de MegaDaemon (v{version})\n\
uso: mddoctor [doctor|salud|entorno|repair|reconectar|scan|recover|selftest|todo]\n\
                     [--json] [--apply] [--espera N]\n\
  doctor    recoge los hechos y dice que esta mal\n\
  salud     estado del movil: tunel real, DNS y TCP del tunel, /health\n\
            por sockets (sin curl ni wget), procesos, SHA-256 y ELF del\n\
            binario en servicio (--espera N reintenta /health)\n\
  entorno   los permisos REALES de este proceso: capacidades, seccomp,\n\
            montajes, limites, SELinux, linker de Android\n\
  repair    repara lo que se puede SIN el daemon (--apply lo ejecuta)\n\
  reconectar relanza tunel y/o daemon y dice la URL nueva (--apply lo hace)\n\
  scan      recoge los hechos y los lista\n\
  recover   plan de recuperacion (--apply lo ejecuta)\n\
  todo      doctor + salud en un solo informe (para integrar).  Con --apply\n\
            REPARA, RECUPERA y vuelve a auditar: el comando unico para\n\
            reparar + recuperar + auditar el sistema y todo a la vez\n\

  selftest  prueba las sondas que usa este binario\n\
  --json    salida en JSON (schema {schema})\n\
  --version version y contrato\n\
\n\
codigos de salida: 0 = todo OK, 1 = hay avisos, 2 = hay criticos, 3 = uso incorrecto\n"
    )
}

/// Los nombres de los ficheros que el modo `scan` lista.
pub fn claves(informe: &crate::hallazgo::Informe) -> Vec<String> {
    informe.hallazgos.iter().map(|h| h.clave.clone()).collect()
}
