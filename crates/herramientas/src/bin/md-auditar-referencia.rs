// md-auditar-referencia -- audit the file:line references of a report
// against a concrete build.
//
// MEASURED (2026-12-06): revision #2 of the phone cited its lines against
// the LANE (lane/calidad-20261206), not against the build the phone had in
// service (8e0f8914): all its references to supervisor.rs were displaced by
// +7.  This tool checks the references against the SHA it is given.
//
// USAGE: md-auditar-referencia [SHA]   (default: origin/main)
//
// EXIT: 0 always (the count of mismatches is in the last line).

use std::process::{self, Command};

/// One reference of the report: the file, the line and the needle.
struct Referencia {
    fichero: &'static str,
    linea: u32,
    aguja: &'static str,
}

/// The references of the revision #2 (the header of the script says 47; the
/// list of the script has 49).
const REFERENCIAS: [Referencia; 49] = [
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1883, aguja: "megadaemon no esta corriendo: relanzando" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1932, aguja: "no responde /health" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1940, aguja: "VIVO pero NO responde" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 2132, aguja: "daemon reiniciado" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 2115, aguja: "SIGKILL" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 2126, aguja: "SIGKILL" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 179, aguja: "p.id() as i32" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1291, aguja: ".spawn()" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1462, aguja: "local engine did not start" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1495, aguja: "fn arrancar_motor_local" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1508, aguja: "presion_parar_motor_aviso" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1511, aguja: "the memory pressure is at the warning level" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 464, aguja: "fn podar_caches" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1050, aguja: "pub fn asegurar_tunel" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1258, aguja: "fn arrancar_cloudflared" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1864, aguja: "asegurar_tunel(" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1948, aguja: "asegurar_tunel(" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 1973, aguja: "asegurar_tunel(" },
    Referencia { fichero: "rust-core/src/mobile/supervisor.rs", linea: 177, aguja: "setsid" },
    Referencia { fichero: "rust-core/src/mobile.rs", linea: 213, aguja: "interval_vigila" },
    Referencia { fichero: "rust-core/src/mobile.rs", linea: 472, aguja: "connect_timeout" },
    Referencia { fichero: "rust-core/src/mobile.rs", linea: 475, aguja: "set_read_timeout" },
    Referencia { fichero: "rust-core/src/mobile.rs", linea: 654, aguja: "CODIGO_PANIC" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 103, aguja: "presion_carga_aviso" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 111, aguja: "pub fn clasificar" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 303, aguja: "pub fn pids_de" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 318, aguja: "cmdline" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 401, aguja: "tunel_binario" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 443, aguja: "no_binario" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 490, aguja: "pub fn tunel" },
    Referencia { fichero: "rust-core/src/presion.rs", linea: 693, aguja: "presion_parar_motor_aviso" },
    Referencia { fichero: "rust-core/src/effective_config.rs", linea: 929, aguja: "tunel_binario" },
    Referencia { fichero: "rust-core/src/sys/reaper.rs", linea: 58, aguja: "ppid" },
    Referencia { fichero: "rust-core/src/mobile/sys.rs", linea: 62, aguja: "setsid" },
    Referencia { fichero: "rust-core/src/mobile/keeper.rs", linea: 382, aguja: "spawn" },
    Referencia { fichero: "rust-core/src/mobile/keeper.rs", linea: 399, aguja: "spawn" },
    Referencia { fichero: "rust-core/src/stack.rs", linea: 512, aguja: "h.wait()" },
    Referencia { fichero: "rust-core/src/attachments_vault.rs", linea: 51, aguja: "MAX_BYTES_POR_IMPORT" },
    Referencia { fichero: "rust-core/src/attachments_vault.rs", linea: 54, aguja: "MAX_POR_IMPORT" },
    Referencia { fichero: "rust-core/src/attachments_vault.rs", linea: 814, aguja: "limpia_temporales" },
    Referencia { fichero: "rust-core/src/sync.rs", linea: 255, aguja: "fn load_store" },
    Referencia { fichero: "rust-core/src/sync.rs", linea: 531, aguja: "stored_conversations" },
    Referencia { fichero: "rust-core/src/sync/conversation_hub.rs", linea: 382, aguja: "stored_conversations" },
    Referencia { fichero: "rust-core/src/android.rs", linea: 300, aguja: "fn audit" },
    Referencia { fichero: "rust-core/src/procs.rs", linea: 148, aguja: "fn procesos" },
    Referencia { fichero: "rust-core/src/bus_ejecutor.rs", linea: 345, aguja: "presion::tick" },
    Referencia { fichero: "deploy/99-megadaemon.sh", linea: 1817, aguja: "no está corriendo" },
    Referencia { fichero: "deploy/tunnel-watchdog.sh", linea: 21, aguja: "MAX_LOAD=" },
    Referencia { fichero: "deploy/98-cloudflared.sh", linea: 89, aguja: "MAX_LOAD=" },
];

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sha = args
        .first()
        .cloned()
        .unwrap_or_else(|| "origin/main".to_string());
    let mut fallos: u32 = 0;

    println!("=== referencias de la revision #2 contra {sha} ===");
    for r in REFERENCIAS.iter() {
        let real = primera_linea(&sha, r.fichero, r.aguja);
        match real {
            None => {
                println!(
                    "  {:<46} :{:<5} NO ENCONTRADO ({})",
                    r.fichero, r.linea, r.aguja
                );
                fallos += 1;
            }
            Some(n) if n == r.linea => {
                println!("  {:<46} :{:<5} OK", r.fichero, r.linea);
            }
            Some(n) => {
                println!(
                    "  {:<46} :{:<5} DESPLAZADO -> real {}  ({})",
                    r.fichero, r.linea, n, r.aguja
                );
                fallos += 1;
            }
        }
    }
    println!("desajustes: {fallos}");
    0
}

/// The first line of the file (at the SHA) that contains the needle.
///
/// The shell used `git show | grep -n | head -1 | cut -d: -f1`: the needle
/// was a BASIC REGULAR EXPRESSION, so the dot matched any character.  Only
/// the dot is special in the needles of this audit, and that is what this
/// matcher reproduces.
fn primera_linea(sha: &str, fichero: &str, aguja: &str) -> Option<u32> {
    let salida = Command::new("git")
        .arg("show")
        .arg(format!("{sha}:{fichero}"))
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    for (i, linea) in texto.lines().enumerate() {
        if coincide(linea, aguja) {
            return Some(i as u32 + 1);
        }
    }
    None
}

/// Whether the line matches the needle (BASIC REGULAR EXPRESSION, the subset
/// that the needles use: only the dot is a wildcard).
fn coincide(linea: &str, aguja: &str) -> bool {
    let h: Vec<char> = linea.chars().collect();
    let a: Vec<char> = aguja.chars().collect();
    if a.is_empty() {
        return true;
    }
    if a.len() > h.len() {
        return false;
    }
    for inicio in 0..=(h.len() - a.len()) {
        let mut vale = true;
        for (i, c) in a.iter().enumerate() {
            if *c == '.' {
                continue;
            }
            if h[inicio + i] != *c {
                vale = false;
                break;
            }
        }
        if vale {
            return true;
        }
    }
    false
}
