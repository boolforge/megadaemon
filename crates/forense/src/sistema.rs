// ! COLLECTION: battery, thermal, memory, disk, network, processes and device status
//! daemon.
//!
//! TODO sale de `/proc` y `/sys`: no hay `curl`, ni `jq`, ni `top`, ni
//! `df` (que en Androidusybox trae otro formato).

extern crate alloc;

use crate::disco;
use crate::hallazgo::{Informe, Veredicto};
use crate::util;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// El porcentaje de batería (`None` si no hay sensor).
///
/// Devuelve `(porcentaje, detalle)`, donde el detalle es `"37% discharging"`.
pub fn bateria() -> Option<(i32, String)> {
    for e in util::listar("/sys/class/power_supply") {
        let tipo = util::leer(&format!("/sys/class/power_supply/{e}/type"))?;
        if !tipo.starts_with("Battery") {
            continue;
        }
        let c = util::primer_entero(&format!("/sys/class/power_supply/{e}/capacity"))?;
        let mut st = util::leer(&format!("/sys/class/power_supply/{e}/status")).unwrap_or_default();
        st = util::trim(&st).to_string();
        return Some((c as i32, format!("{c}% {st}")));
    }
    None
}

/// La temperatura máxima en mili-grados (`None` si no hay sensor).
///
/// Devuelve `(milis, tipo)`.
pub fn temp_max() -> Option<(i64, String)> {
    let mut max: i64 = -1;
    let mut tipo = String::new();
    for e in util::listar("/sys/class/thermal") {
        if !e.starts_with("thermal_zone") {
            continue;
        }
        let Some(t) = util::primer_entero(&format!("/sys/class/thermal/{e}/temp")) else {
            continue;
        };
        if t > max {
            max = t;
            let ty = util::leer(&format!("/sys/class/thermal/{e}/type")).unwrap_or_default();
            tipo = util::trim(&ty).to_string();
        }
    }
    if max < 0 {
        None
    } else {
        Some((max, tipo))
    }
}

// / CPU load (1, 5 and 15 minutes).
pub fn loadavg() -> Option<(f64, f64, f64)> {
    let la = util::leer("/proc/loadavg")?;
    let mut nums: Vec<f64> = Vec::new();
    for parte in la.split_whitespace().take(3) {
        match parte.parse::<f64>() {
            Ok(v) => nums.push(v),
            Err(_) => return None,
        }
    }
    if nums.len() != 3 {
        return None;
    }
    Some((nums[0], nums[1], nums[2]))
}

// / CPU pressure (PSI): the fine indicator of "I'm going to die".
///
/// Devuelve el `some avg10` en tanto por ciento.
pub fn presion_cpu() -> Option<f64> {
    let psi = util::leer("/proc/pressure/cpu")?;
    let some = psi.split("some").nth(1)?;
    let p = some.split("avg10=").nth(1)?;
    let numero: String = p
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    numero.parse::<f64>().ok()
}

/// El estado de un proceso por su `/proc/<pid>/stat`.
///
/// C looked for the **LAST** `)` (the `comm` can have parentheses
// / inside) and looked at the character behind.
pub fn estado_proceso(pid: i32) -> Option<char> {
    let texto = util::leer_acotado(&format!("/proc/{pid}/stat"), 4096)?;
    let p = texto.rfind(')')?;
    let resto = texto.get(p + 1..)?;
    let mut ch = resto.chars();
    if ch.next() != Some(' ') {
        return None;
    }
    ch.next()
}

/// El `comm` de un proceso (el nombre corto).
pub fn comm(pid: i32) -> Option<String> {
    util::leer(&format!("/proc/{pid}/comm"))
}

/// El recuento de procesos: `(total, zombies, en_D, de_megadaemon)`.
pub fn recuento_procesos() -> (usize, usize, usize, usize) {
    let mut total = 0usize;
    let mut zomb = 0usize;
    let mut dstat = 0usize;
    let mut md = 0usize;
    for pid in util::pids() {
        total += 1;
        match estado_proceso(pid) {
            Some('Z') => zomb += 1,
            Some('D') => dstat += 1,
            _ => {}
        }
        if let Some(c) = comm(pid) {
            if c.contains("megadaemon") {
                md += 1;
            }
        }
    }
    (total, zomb, dstat, md)
}

/// Las interfaces de red: `(cuántas, cuántas arriba, lista)`.
///
/// `lo` is skipped (loopback does not count as "there is network").
pub fn interfaces_red() -> (usize, usize, String) {
    let mut ifaces = 0usize;
    let mut arriba = 0usize;
    let mut lista = String::new();
    for e in util::listar("/sys/class/net") {
        if e.starts_with('.') || e == "lo" {
            continue;
        }
        ifaces += 1;
        let st = util::leer(&format!("/sys/class/net/{e}/operstate")).unwrap_or_default();
        let st = util::trim(&st).to_string();
        if st == "up" || st == "unknown" {
            arriba += 1;
            if lista.len() < 400 {
                lista.push_str(&e);
            }
        }
    }
    (ifaces, arriba, lista)
}

/// Los hallazgos del sistema (la parte de `clasificar` que NO es del
// / environment or the state of the daemon).
pub fn hallazgos_sistema(informe: &mut Informe) {
    // --- batería -------------------------------------------------------
    match bateria() {
        None => {
            informe.add(
                "bateria",
                "sin sensor",
                Veredicto::Ok,
                "no aplica (no hay power_supply)",
            );
        }
        Some((pct, det)) => {
            if pct <= 15 {
                informe.add(
                    "bateria",
                    &det,
                    Veredicto::Critico,
                    &format!("bateria al {pct}%: el daemon puede morir en cualquier momento"),
                );
            } else if pct <= 25 {
                informe.add(
                    "bateria",
                    &det,
                    Veredicto::Aviso,
                    &format!("bateria al {pct}%: conviene modo ahorro y nada de trabajo pesado"),
                );
            } else {
                informe.add("bateria", &det, Veredicto::Ok, "carga suficiente");
            }
        }
    }

    // --- térmica --------------------------------------------------------
    match temp_max() {
        None => {
            informe.add("termica", "sin sensores", Veredicto::Ok, "no aplica");
        }
        Some((t, tipo)) => {
            let v = format!(
                "{:.1} C ({})",
                t as f64 / 1000.0,
                &tipo[..tipo.len().min(40)]
            );
            if t >= 45000 {
                informe.add(
                    "termica",
                    &v,
                    Veredicto::Critico,
                    ">=45 C: el SoC va a limitar o parar (el movil se apaga solo)",
                );
            } else if t >= 40000 {
                informe.add(
                    "termica",
                    &v,
                    Veredicto::Aviso,
                    ">=40 C: va-caliente, el trabajo pesado lo acorta",
                );
            } else {
                informe.add("termica", &v, Veredicto::Ok, "temperatura normal");
            }
        }
    }

    // --- memory --------------------------------------------------------
    let tot = util::meminfo_kb("MemTotal:");
    let av = util::meminfo_kb("MemAvailable:");
    let swt = util::meminfo_kb("SwapTotal:");
    let swf = util::meminfo_kb("SwapFree:");
    match (tot, av) {
        (Some(t), Some(a)) if t > 0 && a > 0 => {
            let v = format!("{} MiB total, {} MiB libres", t / 1024, a / 1024);
            let pctused = 100 - (a * 100 / t);
            if pctused >= 92 {
                informe.add(
                    "memoria",
                    &v,
                    Veredicto::Critico,
                    &format!("{pctused}% usada: el OOM killer esta a la vuelta de la esquina"),
                );
            } else if pctused >= 80 {
                informe.add(
                    "memoria",
                    &v,
                    Veredicto::Aviso,
                    &format!("{pctused}% usada: sin swap, roza el limite"),
                );
            } else {
                informe.add("memoria", &v, Veredicto::Ok, &format!("{pctused}% usada"));
            }
        }
        _ => {
            informe.add("memoria", "sin /proc/meminfo", Veredicto::Ok, "no aplica");
        }
    }
    match (swt, swf) {
        (Some(t), Some(f)) if t > 0 => {
            let v = format!("{} MiB swap, {} MiB libres", t / 1024, f / 1024);
            informe.add("swap", &v, Veredicto::Ok, "hay swap");
        }
        _ => {
            informe.add(
                "swap",
                "0 MiB",
                Veredicto::Aviso,
                "sin swap: un pico de RAM mata el proceso de golpe (no hay red de seguridad)",
            );
        }
    }

    // --- presión de CPU (PSI) -------------------------------------------
    if let Some(a10) = presion_cpu() {
        let v = format!("cpu some avg10={a10:.1}%");
        if a10 >= 40.0 {
            informe.add(
                "presion-cpu",
                &v,
                Veredicto::Critico,
                "la CPU esta ahogada: el scheduler va a matar procesos",
            );
        } else if a10 >= 15.0 {
            informe.add("presion-cpu", &v, Veredicto::Aviso, "CPU presionada");
        } else {
            informe.add("presion-cpu", &v, Veredicto::Ok, "sin presion");
        }
    }

    // --- burden ----------------------------------------------------------
    if let Some((l1, l5, l15)) = loadavg() {
        let v = format!("{l1:.2} {l5:.2} {l15:.2}");
        if l1 >= 4.0 {
            informe.add(
                "carga",
                &v,
                Veredicto::Critico,
                "load1 >= 4: todo va lento y en cola",
            );
        } else if l1 >= 2.0 {
            informe.add("carga", &v, Veredicto::Aviso, "load1 alto");
        } else {
            informe.add("carga", &v, Veredicto::Ok, "carga normal");
        }
    }

    // --- disk ----------------------------------------------------------
    for ruta in ["/data", "/storage/emulated/0", "/"] {
        let Some(mb) = util::disco_libre_mb(ruta) else {
            continue;
        };
        let v = format!("{mb} MiB libres");
        if mb < 200 {
            informe.add(
                "disco",
                &v,
                Veredicto::Critico,
                &format!("{ruta}: casi sin sitio; el daemon no puede escribir"),
            );
        } else if mb < 800 {
            informe.add(
                "disco",
                &v,
                Veredicto::Aviso,
                &format!("{ruta}: poco sitio"),
            );
        } else {
            informe.add(
                "disco",
                &v,
                Veredicto::Ok,
                &format!("{ruta}: sitio de sobra"),
            );
        }
    }

    // --- network: traffic by interface and state ------------------------------
    {
        let (ifaces, arriba, lista) = interfaces_red();
        if ifaces > 0 {
            let v = format!("{ifaces} iface, {arriba} arriba [{lista}]");
            if ifaces == 0 {
                informe.add(
                    "red",
                    &v,
                    Veredicto::Critico,
                    "sin interfaces: no hay red (ni movil ni wifi)",
                );
            } else if arriba == 0 {
                informe.add(
                    "red",
                    &v,
                    Veredicto::Critico,
                    "ninguna interfaz arriba: el daemon no puede publicar",
                );
            } else {
                informe.add("red", &v, Veredicto::Ok, "hay ConnectivityManager y tunel");
            }
        }
    }

    // --- processes: zombies and D state ------------------------------------
    {
        let (total, zomb, dstat, md) = recuento_procesos();
        let v = format!("{total} procesos, {zomb} zombie, {dstat} en D");
        if zomb >= 20 {
            informe.add(
                "procesos",
                &v,
                Veredicto::Aviso,
                &format!("{zomb} zombies: alguien no los esta recogiendo"),
            );
        } else {
            informe.add("procesos", &v, Veredicto::Ok, "sin acumulacion de zombies");
        }
        let v = format!("{md} procesos de MegaDaemon");
        if md == 0 {
            informe.add(
                "daemon-procesos",
                &v,
                Veredicto::Aviso,
                "no hay ningun proceso de MegaDaemon vivo",
            );
        } else {
            informe.add("daemon-procesos", &v, Veredicto::Ok, "el daemon esta vivo");
        }
    }
}

/// Los hallazgos del ESTADO del daemon (`instance.json`, canal, forense de
// /disk and tunnel URL).
pub fn hallazgos_estado(informe: &mut Informe, state_dir: &str) {
    if !util::existe(state_dir) {
        informe.add(
            "estado-dir",
            state_dir,
            Veredicto::Aviso,
            "el directorio de estado no existe: el daemon nunca arranco aqui",
        );
        return;
    }
    if util::existe(&format!("{state_dir}/instance.json")) {
        informe.add(
            "estado-dir",
            state_dir,
            Veredicto::Ok,
            "instance.json presente",
        );
    } else {
        informe.add(
            "estado-dir",
            state_dir,
            Veredicto::Aviso,
            "sin instance.json: el nodo no se ha registrado",
        );
    }
    if util::existe(&format!("{state_dir}/channel.json")) {
        informe.add(
            "canal",
            "channel.json presente",
            Veredicto::Ok,
            "el canal de publicacion esta",
        );
    } else {
        informe.add(
            "canal",
            "sin channel.json",
            Veredicto::Aviso,
            "sin canal: el root no sabe donde conectarse",
        );
    }
    disco::forense(informe, state_dir);

    let f = format!("{state_dir}/tunnel.url");
    if util::existe(&f) {
        let mut u = util::leer(&f).unwrap_or_default();
        if let Some(p) = u.find(['\r', '\n']) {
            u.truncate(p);
        }
        u = u.trim().to_string();
        // MEASURED (2026-12-01, boss mobile): "https://api.trycloudflare.com"
        // It is NOT a tunnel (it is the Cloudflare API) and the doctor assumed it
        // Well.  Now he comes out as CRITICAL with the reason.
        if util::url_tunel_valida(&u) {
            informe.add("tunel", &u, Veredicto::Ok, "URL del tunel publicada");
        } else if u.is_empty() {
            informe.add(
                "tunel",
                "sin tunnel.url",
                Veredicto::Aviso,
                "sin URL de tunel: el root no tiene entrada al movil",
            );
        } else {
            informe.add(
                "tunel",
                &u,
                Veredicto::Critico,
                "NO es una URL de tunel (la API de Cloudflare no lo es): hay que relanzar el tunel",
            );
        }
    } else {
        informe.add(
            "tunel",
            "sin tunnel.url",
            Veredicto::Aviso,
            "sin URL de tunel: el root no tiene entrada al movil",
        );
    }
}
