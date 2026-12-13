// md-energia -- the energy policy of MegaDaemon, with the bank that proves it.
//
// WHY: the policy lived in TWO copies with NO test that covered both (the
// shell of the Magisk service and the daemon).  This binary runs the bank of
// the canonical crate and answers the class of a set of measures.
//
// USES:
//   md-energia check                    the bank of the scenarios
//   md-energia classify <pct> <temp_c> <ram_kb> <Charging|Discharging> <prev>
//   md-energia comprobar <...> <esperado>  like classify + the expectation
//
// EXIT: 0 green; 1 a failure (a failure NEVER exits 0).

use megadaemon_energia::{classify, verificar_escenarios, ClaseEnergia, Umbrales};
use std::process::ExitCode;

fn num(v: Option<&String>) -> Option<i64> {
    v.and_then(|s| s.parse().ok())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let u = Umbrales::default();
    match args.first().map(|s| s.as_str()) {
        Some("check") => {
            let fallos = verificar_escenarios(&u);
            for f in &fallos {
                println!("FALLO {}: the class came out {}", f.nombre, f.obtenido);
            }
            println!("RESULT: {} failure(s)", fallos.len());
            if fallos.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Some("classify") | Some("comprobar") => {
            let clase = classify(
                &u,
                num(args.get(1)),
                num(args.get(2)),
                num(args.get(3)),
                args.get(4).map(|s| s == "Charging").unwrap_or(false),
                args.get(5).and_then(|s| ClaseEnergia::de_codigo(s)),
            );
            if args[0] == "classify" {
                println!("{}", clase.codigo());
                return ExitCode::SUCCESS;
            }
            let esperado = args.get(6).map(|s| s.as_str()).unwrap_or("");
            if clase.codigo() == esperado {
                println!("OK: {}", clase.codigo());
                ExitCode::SUCCESS
            } else {
                println!(
                    "FALLO: the class is {} and the expectation is {}",
                    clase.codigo(),
                    esperado
                );
                ExitCode::from(1)
            }
        }
        _ => {
            println!("usos: check | classify <pct> <temp_c> <ram_kb> <Charging|Discharging> <prev>");
            println!("      comprobar <...> <esperado>");
            ExitCode::from(2)
        }
    }
}
