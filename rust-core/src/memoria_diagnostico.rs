//! **Diagnóstico del gasto de memoria y CPU** del móvil.
//!
//! MEASURED (2026-12-05, el jefe): el móvil se quedaba sin responder y nadie
//! sabía quién gastaba.  Este informe lo dice en una llamada: los mayores
//! consumidores de RAM y de CPU, los zombis, la presión y el propio daemon.

use serde_json::{json, Value};
use std::fs;

struct Proc {
    pid: i32,
    nombre: String,
    estado: String,
    ppid: i32,
    rss_kb: i64,
    cpu_pct: f64,
    hilos: i64,
}

fn uptime_s() -> f64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn meminfo() -> Value {
    let mut v = json!({});
    let Ok(texto) = fs::read_to_string("/proc/meminfo") else {
        return v;
    };
    for linea in texto.lines() {
        let mut c = linea.split_whitespace();
        let clave = c.next().unwrap_or("").trim_end_matches(':');
        let valor: i64 = c.next().and_then(|x| x.parse().ok()).unwrap_or(-1);
        match clave {
            "MemTotal" | "MemFree" | "MemAvailable" | "Cached" | "SwapTotal" | "SwapFree"
            | "Slab" => {
                v[clave] = json!(valor);
            }
            _ => {}
        }
    }
    v
}

fn carga() -> Vec<f64> {
    fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|t| {
            t.split_whitespace()
                .take(3)
                .filter_map(|x| x.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn procesos() -> Vec<Proc> {
    let ahora = uptime_s();
    let mut out = Vec::new();
    let Ok(entradas) = fs::read_dir("/proc") else {
        return out;
    };
    for e in entradas.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(e.path().join("stat")) else {
            continue;
        };
        let Some(corte) = stat.rfind(')') else {
            continue;
        };
        let nombre = stat[..corte]
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .trim()
            .trim_matches(|c| c == '(' || c == ')')
            .to_string();
        let c: Vec<&str> = stat[corte + 1..].split_whitespace().collect();
        if c.len() < 20 {
            continue;
        }
        let estado = c[0].to_string();
        let ppid: i32 = c[1].parse().unwrap_or(-1);
        let ticks: f64 = c[11].parse::<f64>().unwrap_or(0.0) + c[12].parse::<f64>().unwrap_or(0.0);
        let inicio: f64 = c[19].parse::<f64>().unwrap_or(0.0) / 100.0;
        let vivo = (ahora - inicio).max(0.001);
        let cpu_pct = if estado == "Z" {
            0.0
        } else {
            (ticks / 100.0) / vivo * 100.0
        };
        let hilos: i64 = c[17].parse().unwrap_or(0);
        let rss_kb = fs::read_to_string(e.path().join("status"))
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmRSS:"))
                    .and_then(|l| l.split_whitespace().nth(1)?.parse::<i64>().ok())
            })
            .unwrap_or(0);
        out.push(Proc {
            pid,
            nombre,
            estado,
            ppid,
            rss_kb,
            cpu_pct,
            hilos,
        });
    }
    out
}

/// El informe completo del gasto del móvil.
pub fn informe() -> Value {
    let procs = procesos();
    let mut por_mem: Vec<&Proc> = procs.iter().collect();
    por_mem.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb));
    let mut por_cpu: Vec<&Proc> = procs.iter().collect();
    por_cpu.sort_by(|a, b| {
        b.cpu_pct
            .partial_cmp(&a.cpu_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let yo = std::process::id() as i32;
    let zombis = procs.iter().filter(|p| p.estado == "Z").count();
    let mios = procs
        .iter()
        .filter(|p| p.estado == "Z" && p.ppid == yo)
        .count();
    let daemon = procs.iter().find(|p| p.pid == yo);
    let estado = crate::presion::medir();
    json!({
        "ok": true,
        "memoria": meminfo(),
        "carga": carga(),
        "presion": { "nivel": estado.nivel.as_str(), "motivo": estado.motivo },
        "daemon": daemon.map(|p| json!({
            "pid": p.pid, "rss_kb": p.rss_kb,
            "cpu_pct": (p.cpu_pct * 10.0).round() / 10.0, "hilos": p.hilos,
        })),
        "zombis": {
            "total": zombis,
            "hijos_de_este_proceso": mios,
            "recogidos_ahora": crate::sys::reaper::recolectar_zombis(300),
        },
        "top_memoria": por_mem.iter().take(8).map(|p| json!({
            "pid": p.pid, "nombre": p.nombre, "rss_kb": p.rss_kb,
        })).collect::<Vec<_>>(),
        "top_cpu": por_cpu.iter().take(8).map(|p| json!({
            "pid": p.pid, "nombre": p.nombre,
            "cpu_pct": (p.cpu_pct * 10.0).round() / 10.0,
        })).collect::<Vec<_>>(),
    })
}
