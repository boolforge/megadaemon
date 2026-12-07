// ! md-watchdog-tunnel - the native watchdog of the public tunnel (CLI).
//!
// ! One round per invocation: probe the tunnel, count the consecutive
// ! failures and, when the tunnel is really dead, relaunch it.  It is meant
// ! to be run by the supervisor (or by a periodic job) on the phone.
//!
// ! The rules, the exit codes and the journal are documented in the library
// ! (see src/lib.rs).

use megadaemon_tunnel_watchdog::{Config, HttpProber, RealSystem, Watchdog};
use std::path::PathBuf;
use std::process::exit;
use std::time::Duration;

// / The version of the crate.
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    exit(run());
}

// / Parses the arguments, runs one round and returns the exit code.
fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = Config::default();

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].clone();
        match arg.as_str() {
            "--url" => match valor(&args, &mut i, "--url") {
                Some(v) => config.url = Some(v),
                None => return error_de_uso(""),
            },
            "--state-dir" => match valor(&args, &mut i, "--state-dir") {
                Some(v) => config.state_dir = PathBuf::from(v),
                None => return error_de_uso(""),
            },
            "--fallos" => match valor(&args, &mut i, "--fallos") {
                Some(v) => match v.parse::<u32>() {
                    Ok(n) if n >= 1 => config.failures = n,
                    _ => return error_de_uso("--fallos needs a number >= 1"),
                },
                None => return error_de_uso(""),
            },
            "--timeout" => match valor(&args, &mut i, "--timeout") {
                Some(v) => match v.parse::<u64>() {
                    Ok(n) if n >= 1 => config.timeout = Duration::from_secs(n),
                    _ => return error_de_uso("--timeout needs a number of seconds >= 1"),
                },
                None => return error_de_uso(""),
            },
            "--json" => config.json = true,
            "--dry-run" => config.dry_run = true,
            "-h" | "--help" => {
                print_help();
                return 0;
            }
            "-V" | "--version" => {
                println!("md-watchdog-tunel {VERSION}");
                return 0;
            }
            otra => return error_de_uso(&format!("unknown argument: {otra}")),
        }
        i += 1;
    }

    // The same environment variables the shell used, so the scripts that
    // installed the old watchdog keep working.
    if let Ok(v) = std::env::var("CF") {
        if !v.trim().is_empty() {
            config.cloudflared_bin = PathBuf::from(v.trim());
        }
    }
    if let Ok(v) = std::env::var("CFT_TARGET") {
        if !v.trim().is_empty() {
            config.tunnel_target = v.trim().to_string();
        }
    }

    let prober = HttpProber::new(config.timeout);
    let system = RealSystem::new(config.proc_root.clone());
    let watchdog = Watchdog::new(config, Box::new(prober), Box::new(system));
    let decision = watchdog.run_once();

    if watchdog.config.json {
        match serde_json::to_string_pretty(&decision) {
            Ok(texto) => println!("{texto}"),
            Err(e) => eprintln!("md-watchdog-tunel: the decision could not be printed: {e}"),
        }
    } else {
        println!("{}", resumen(&decision));
    }

    decision.exit_code()
}

// / The value of an option that takes one (and advances the cursor).
fn valor(args: &[String], i: &mut usize, nombre: &str) -> Option<String> {
    let siguiente = args.get(*i + 1)?;
    if siguiente.trim().is_empty() {
        eprintln!("md-watchdog-tunel: {nombre} needs a value");
        return None;
    }
    *i += 1;
    Some(siguiente.clone())
}

// / The human summary of a decision.
fn resumen(decision: &megadaemon_tunnel_watchdog::Decision) -> String {
    let mut lineas = Vec::new();
    let url = decision
        .url
        .as_deref()
        .map(|u| format!(" [{u}]"))
        .unwrap_or_default();
    lineas.push(format!(
        "watchdog-tunel: {}{url}: {}",
        decision.state, decision.detail
    ));
    if !decision.cloudflared_pids.is_empty() {
        lineas.push(format!(
            "watchdog-tunel: cloudflared processes found: {:?}",
            decision.cloudflared_pids
        ));
    }
    if !decision.stopped_pids.is_empty() {
        lineas.push(format!(
            "watchdog-tunel: stopped by PID: {:?}",
            decision.stopped_pids
        ));
    }
    if let Some(pid) = decision.new_pid {
        lineas.push(format!("watchdog-tunel: new cloudflared PID {pid}"));
    }
    if let Some(url) = decision.new_url.as_deref() {
        lineas.push(format!("watchdog-tunel: new public URL {url}"));
    }
    lineas.join("\n")
}

// / A usage error (exit code 2, like an inconclusive check).
fn error_de_uso(motivo: &str) -> i32 {
    if !motivo.is_empty() {
        eprintln!("md-watchdog-tunel: {motivo}");
    }
    eprintln!("md-watchdog-tunel: --help for the usage");
    2
}

// / The help of the binary.
fn print_help() {
    println!(
        "md-watchdog-tunel {VERSION} - the native watchdog of the public tunnel

USAGE:
    md-watchdog-tunel [OPTIONS]

OPTIONS:
    --url <URL>        The URL to probe (default: the one in <state-dir>/tunnel.url)
    --state-dir <DIR>  The state directory of the daemon (default: /data/adb/megadaemon/state)
    --fallos <N>       Consecutive failures that relaunch the tunnel (default: 3)
    --timeout <SECS>   How long the probe waits for the tunnel (default: 25)
    --json             Print the decision as JSON on stdout
    --dry-run          Decide but touch nothing (no kill, no spawn, no file)
    -h, --help         Print this help
    -V, --version      Print the version

ENVIRONMENT:
    CF                 The cloudflared binary (default: /data/adb/megadaemon/cloudflared)
    CFT_TARGET         The local origin of the tunnel (default: http://127.0.0.1:9090)

EXIT CODES:
    0  the tunnel answered: nothing to do
    1  the tunnel is dead (it was relaunched, or it is counting toward the threshold)
    2  the check was inconclusive: NOTHING was touched

The decisions are journaled as one JSON line per round in
<state-dir>/watchdog-tunel.log."
    );
}
