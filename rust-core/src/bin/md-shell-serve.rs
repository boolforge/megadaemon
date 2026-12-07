//! F3 — servicio de **shell root persistente**.
//!
//! El bucle agéntico no puede abrir un `su` por llamada: en el móvil cada
//! call creates 2+ processes and the machine goes to the limit (load 17.65 876
//! processes).  This binary raises **a** live root shell and talks to it for
//! a unix socket (0600), so loop calls cost **0
//! procesos**.
//!
//! Usage (on mobile, with root):
//! ```sh
//! su -mm -c '/data/local/tmp/megadaemon/md-shell-serve \
//!             /data/local/tmp/megadaemon/state/shell.sock'
//! ```
//!
//! El supervisor (`99-megadaemon.sh`) es quien lo relanza si muere.

use megadaemon_core::persistent_shell::PersistentShell;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

/// Default socket path.
pub const DEFAULT_SOCKET: &str = "/data/local/tmp/megadaemon/state/shell.sock";
/// Command with which the root shell is armed on the mobile.
pub const DEFAULT_SHELL_CMD: &str = "su -mm -c sh -s";

fn main() {
    let mut args = std::env::args().skip(1);
    let socket = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SOCKET));
    let shell_cmd = args.next().unwrap_or_else(|| DEFAULT_SHELL_CMD.to_string());

    let shell = match PersistentShell::start(&socket, &shell_cmd) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("md-shell-serve: no se pudo arrancar el shell: {}", e);
            std::process::exit(1);
        }
    };
    eprintln!(
        "md-shell-serve: shell persistente en {} (cmd: {})",
        socket.display(),
        shell_cmd
    );

    // The service lives until it is killed: the supervisor watches over it.
    loop {
        thread::sleep(Duration::from_secs(30));
        if shell.is_broken() {
            // The internal shell died (timeout): it is reset so that the next
            // client does not find the socket dead.
            if let Err(e) = shell.rearm() {
                eprintln!("md-shell-serve: rearme fallo: {}", e);
            }
        }
    }
}
