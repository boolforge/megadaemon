// md-cuota -- the burn of the fleet of agents, and the rate of the burn.
//
// WHY: the client shows a percentage of the quota but NOT the rate.  Without
// the rate you cannot tell whether a lane is worth sleeping or whether the
// whole fleet has to be parked to finish a release.
//
// MEASURED (2026-12-06): the quota of the fleet went from 81 % to 89 % in
// about 90 minutes with nine lanes running.  This tool turns that into
// something actionable: the tokens per hour, the share of every lane, and
// the time it takes to burn the same amount again.
//
// INPUT: a TSV dump with one line per session:
//   <title>\t<tokens>\t<unix_seconds>\t<quota_percent_seen>
// The fourth column is OPTIONAL: it is the percentage that the client showed
// when the dump was taken.  With two measurements the tool computes the
// tokens per point of quota and the ETA to 100 %.
//
// THE TOOL NEVER prints a credential: only the title of the lane, its share
// of the burn and the rate.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::process;

struct Medida {
    titulo: String,
    tokens: u64,
    ts: u64,
    pct: Option<f64>,
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let ruta = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "state/cuota-flotilla.tsv".to_string());
    let ventana: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3600);

    let texto = match fs::read_to_string(&ruta) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("md-cuota: cannot read {ruta}: {e}");
            process::exit(2);
        }
    };

    let mut medidas: Vec<Medida> = Vec::new();
    for linea in texto.lines() {
        let linea = linea.trim();
        if linea.is_empty() || linea.starts_with('#') {
            continue;
        }
        let p: Vec<&str> = linea.split('\t').collect();
        if p.len() < 3 {
            continue;
        }
        let tokens = match p[1].parse::<u64>() {
            Ok(t) => t,
            Err(_) => continue,
        };
        let ts = match p[2].parse::<u64>() {
            Ok(t) => t,
            Err(_) => continue,
        };
        let pct = p.get(3).and_then(|s| s.parse::<f64>().ok());
        medidas.push(Medida {
            titulo: p[0].to_string(),
            tokens,
            ts,
            pct,
        });
    }
    if medidas.is_empty() {
        eprintln!("md-cuota: {ruta} has no usable line");
        process::exit(2);
    }

    let ahora = medidas.iter().map(|m| m.ts).max().unwrap_or(0);
    let total: u64 = medidas.iter().map(|m| m.tokens).sum();
    let reciente: u64 = medidas
        .iter()
        .filter(|m| ahora.saturating_sub(m.ts) <= ventana)
        .map(|m| m.tokens)
        .sum();
    let por_hora = if ventana == 0 {
        0
    } else {
        reciente.saturating_mul(3600) / ventana
    };

    let mut por_titulo: HashMap<String, u64> = HashMap::new();
    for m in &medidas {
        *por_titulo.entry(m.titulo.clone()).or_insert(0) += m.tokens;
    }
    let mut ranking: Vec<(String, u64)> = por_titulo.into_iter().collect();
    ranking.sort_by(|a, b| b.1.cmp(&a.1));

    println!("md-cuota -- the burn of the fleet");
    println!("  dump            : {ruta}");
    println!("  sessions        : {}", medidas.len());
    println!("  total tokens    : {total}");
    println!("  last {ventana}s    : {reciente} tokens  ({por_hora} per hour)");
    if por_hora > 0 {
        let horas = total as f64 / por_hora as f64;
        println!("  doubling time   : {horas:.1} h at this rate");
    } else {
        println!("  doubling time   : n/a (no traffic in the window)");
    }

    println!("  top consumers:");
    for (titulo, tok) in ranking.iter().take(8) {
        let pct = if total == 0 {
            0.0
        } else {
            (*tok as f64 / total as f64) * 100.0
        };
        println!("    {pct:5.1} %  {tok:>10}  {titulo}");
    }

    // The ETA to 100 %: it needs TWO measurements with the observed percent.
    let con_pct: Vec<&Medida> = medidas.iter().filter(|m| m.pct.is_some()).collect();
    if con_pct.len() >= 2 {
        let primero = con_pct.first().expect("checked the length");
        let ultimo = con_pct.last().expect("checked the length");
        let (p1, p2) = (primero.pct.unwrap_or(0.0), ultimo.pct.unwrap_or(0.0));
        let (t1, t2) = (primero.tokens, ultimo.tokens);
        let d_pct = p2 - p1;
        let d_tok = t2 as f64 - t1 as f64;
        if d_pct.abs() > 0.01 && d_tok > 0.0 {
            let por_punto = d_tok / d_pct;
            let horas = (100.0 - p2) * por_punto / por_hora.max(1) as f64;
            println!("  calibration     : {d_tok:.0} tokens = {d_pct:.1} points");
            println!("  ETA to 100 %    : {horas:.1} h at this rate (last seen {p2:.0} %)");
        }
    } else {
        println!("  calibration     : n/a (need two dumps with the percent column)");
    }
}
