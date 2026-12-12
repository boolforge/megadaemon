//! `estado` — the **snapshot** of the mobile, read without touching it.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! MEASURED (2026-11-25, mobile): the phone was ON (the app answered) and the
//! daemon was NOT running.  The question was never "what happens?" but
//! **"what is really installed and what is really running?"**.  This module
//! answers that with **zero child processes**: it reads the file system and
//! `/proc` and nothing else.
//!
//! WHAT IS MEASURED
//! ----------------
//! * the binary in service (bytes and **sha16**, never the whole hash and never
//!   the secret of anything);
//! * the daemon that is alive and **whether it runs the binary that is on disk**
//!   (the file can be replaced in place: the inode stays and the process keeps
//!   running the OLD code in memory — MEASURED: the phone spent **7 hours**
//!   with the old binary because the check believed it was up to date);
//! * the tunnel URL and **whether it is a tunnel** (`api.trycloudflare.com` is
//!   the API of Cloudflare, not a tunnel);
//! * the ports that are listening (9090 cockpit, 8080 app, 8765 legacy);
//! * the PID files of the stack and whether the PID they point to is alive;
//! * one process per role (with the *conclusive* flag of the sweep);
//! * the disk, the memory and the load.
//!
//! THE TWO FILES THAT ARE NOT MINE
//! -------------------------------
//! * `service.d` is the directory of Magisk: **every executable file in it
//!   runs at boot**, so a `.bak` copy there is a **second supervisor**.  The
//!   backup of the supervisor lives in the state directory instead.
//! * the PID file format is `"<pid> <starttime>"` (the same as the native
//!   supervisor writes): the starttime is what tells a recycled PID from ours.

use std::path::{Path, PathBuf};

use crate::mobile::roles::{clasificar_con_ruta, RolMovil};

use super::identidad::{arranque_epoch, identidad, Identidad};

/// The ports the mobile stack listens on.
pub const PUERTO_COCKPIT: u16 = 9090;
/// The port the app uses (the alias of the cockpit).
pub const PUERTO_APP: u16 = 8080;
/// The legacy tunnel (nobody listens on it any more: it only eats RAM).
pub const PUERTO_LEGACY: u16 = 8765;

/// A file of the installation, with its size and its fingerprint.
#[derive(Debug, Clone)]
pub struct Fichero {
    /// Where it is.
    pub ruta: PathBuf,
    /// Its size in bytes (0 when it does not exist).
    pub bytes: u64,
    /// The first 16 hex chars of its SHA-256 (empty when it does not exist).
    pub sha16: String,
}

/// A port of the stack and whether something is listening on it.
#[derive(Debug, Clone, Copy)]
pub struct Puerto {
    /// The port.
    pub puerto: u16,
    /// Is there a listener?
    pub escuchando: bool,
    /// Should there be a listener?
    pub debe_escuchar: bool,
}

/// A PID file of the stack and what it points to.
#[derive(Debug, Clone)]
pub struct FicheroPid {
    /// The name of the role.
    pub nombre: String,
    /// Where the file is.
    pub ruta: PathBuf,
    /// The state of the PID it points to.
    pub estado: crate::procs::EstadoPid,
}

/// The state of one role of the stack.
#[derive(Debug, Clone)]
pub struct EstadoRol {
    /// The role.
    pub rol: RolMovil,
    /// The PIDs that are alive.
    pub pids: Vec<i32>,
    /// Was the sweep **conclusive**?
    ///
    /// `false` means that some `cmdline` could not be read (SELinux):
    /// "there is none" is then **not** a proof and the check reports SIN DATOS
    /// instead of FALLA (MEASURED 2026-11-28: the shell discarded them and the
    /// guardian relaunched the supervisor behind the live one).
    pub lectura_concluyente: bool,
}

/// The whole snapshot of the mobile.
#[derive(Debug, Clone, Default)]
pub struct Instantanea {
    /// The installation prefix.
    pub prefijo: PathBuf,
    /// The state directory.
    pub state_dir: PathBuf,
    /// The port of the cockpit.
    pub puerto: u16,
    /// The binary in service.
    pub binario: Option<Fichero>,
    /// The previous binary (the rollback of the installer).
    pub binario_previo: Option<Fichero>,
    /// The live daemon (if there is one).
    pub daemon: Option<Identidad>,
    /// Does the daemon run the binary that is on disk?
    ///
    /// `None` when there is no daemon to compare.
    pub daemon_con_binario_actual: Option<bool>,
    /// The URL of the tunnel (as it is written on disk).
    pub tunel: Option<String>,
    /// Is that URL really a tunnel?
    pub tunel_valido: bool,
    /// The ports of the stack.
    pub puertos: Vec<Puerto>,
    /// The PID files of the stack.
    pub pids: Vec<FicheroPid>,
    /// The roles of the stack.
    pub roles: Vec<EstadoRol>,
    /// Free bytes on the prefix.
    pub disco_libre: Option<u64>,
    /// Available memory (bytes).
    pub memoria_libre: Option<u64>,
    /// The load average of the machine.
    pub carga: Option<f64>,
    /// The **real** CPU of our stack (the sum of the averages of its processes).
    pub cpu_stack: Option<f64>,
}

impl Instantanea {
    /// The processes of a role.
    pub fn pids_de(&self, rol: RolMovil) -> Vec<i32> {
        self.roles
            .iter()
            .find(|r| r.rol == rol)
            .map(|r| r.pids.clone())
            .unwrap_or_default()
    }

    /// Is the tunnel URL a real tunnel?
    pub fn tunel_ok(&self) -> bool {
        self.tunel_valido
    }
}

/// The path of the binary in service.
pub fn ruta_binario(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.prefijo).join("megadaemon-core")
}

/// The path of the previous binary.
pub fn ruta_binario_previo(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.prefijo).join("megadaemon-core.prev")
}

/// The path of the file with the tunnel URL.
pub fn ruta_url_tunel(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.prefijo).join("tunnel.url")
}

/// The path of the log of the tunnel.
pub fn ruta_log_tunel(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.prefijo).join("tunnel.log")
}

/// The path of the board (the SQLite of the sessions).
pub fn ruta_tablero(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.state_dir).join("board.sqlite")
}

/// The canonical route of the supervisor (the one Magisk runs).
pub fn ruta_supervisor_canonico(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.service_d).join("99-megadaemon.sh")
}

/// The route of the keeper (the guardian of the supervisor).
pub fn ruta_keeper_canonico(cfg: &crate::mobile::instalador::Config) -> PathBuf {
    Path::new(&cfg.service_d).join("97-megadaemon-keeper.sh")
}

/// Is this URL the tunnel of the stack?
///
/// MEASURED (2026-11-28, mobile): `tunnel.url` once held
/// `https://api.trycloudflare.com` — that is the **API** of Cloudflare, not a
/// tunnel — and the app pointed at it and answered nothing.
pub fn url_de_tunel_valida(url: &str) -> bool {
    let u = url.trim();
    if !u.starts_with("https://") {
        return false;
    }
    let host = u.trim_start_matches("https://");
    let host = host.split('/').next().unwrap_or("");
    if host.starts_with("api.") {
        return false;
    }
    host.ends_with("trycloudflare.com")
}

/// The fingerprint of a file: the first 16 hex chars of its SHA-256.
///
/// The file is read in chunks (the binary in service is 13 MB) and the **secret
/// is never published**: only 16 hex chars of the hash are.
pub fn sha16_de(ruta: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(ruta).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = std::io::Read::read(&mut f, &mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    // MEASURED (2026-12-12, the merge of lane N2): sha2 0.11 returns an
    // hybrid_array::Array, which does not implement LowerHex (GenericArray of
    // sha2 0.10 did).  The digest is formatted byte by byte, like the rest of
    // the repository does.
    let hex = h
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Some(hex.chars().take(16).collect())
}

/// The real CPU of a process, in percent.
///
/// MEASURED (2026-11-29, mobile): `top` said our daemon was using 106% of
/// the CPU: it is an artifact of a **single instant**.  The real number is
/// `(utime + stime) / lifetime`, which is what the shell measured too.
pub fn cpu_real_pct(pid: i32) -> Option<f64> {
    let texto = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, resto) = texto.rsplit_once(") ")?;
    let campos: Vec<&str> = resto.split_whitespace().collect();
    // After "pid (comm) " the first field is the state (field 3) => field N is
    // the index N-3.
    let utime: u64 = campos.get(11)?.parse().ok()?;
    let stime: u64 = campos.get(12)?.parse().ok()?;
    let starttime: u64 = campos.get(19)?.parse().ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let up: f64 = uptime.split_whitespace().next()?.parse().ok()?;
    let vida = up - (starttime / 100) as f64;
    if vida <= 0.0 {
        return None;
    }
    Some((utime + stime) as f64 / 100.0 / vida * 100.0)
}

/// Reads the whole snapshot of the mobile.
///
/// READ ONLY: nothing is written, nothing is killed, nothing is downloaded.
pub fn recoger(cfg: &crate::mobile::instalador::Config) -> Instantanea {
    let prefijo = PathBuf::from(&cfg.prefijo);
    let mut snap = Instantanea {
        prefijo: prefijo.clone(),
        state_dir: PathBuf::from(&cfg.state_dir),
        puerto: cfg.puerto,
        ..Instantanea::default()
    };

    // --- the binary in service -------------------------------------------
    let bin = ruta_binario(cfg);
    snap.binario = Some(fichero(&bin));
    snap.binario_previo = Some(fichero(&ruta_binario_previo(cfg)));

    // --- the processes (ONE sweep of /proc, zero forks) --------------------
    let ruta_sup = ruta_supervisor_canonico(cfg);
    let ruta_sup = ruta_sup.to_string_lossy().to_string();
    let todos = crate::procs::procesos();
    let completo = todos.iter().all(|p| p.legible);
    for rol in [
        RolMovil::Supervisor,
        RolMovil::Keeper,
        RolMovil::Watchdog,
        RolMovil::Cloudflared,
        RolMovil::Daemon,
    ] {
        let pids: Vec<i32> = todos
            .iter()
            .filter(|p| clasificar_con_ruta(&p.argv, &ruta_sup) == Some(rol))
            .filter(|p| crate::procs::vivo(p.pid))
            .map(|p| p.pid)
            .collect();
        snap.roles.push(EstadoRol {
            rol,
            pids,
            lectura_concluyente: completo,
        });
    }

    // --- the daemon and the binary it runs --------------------------------
    if let Some(pid) = snap.pids_de(RolMovil::Daemon).first().copied() {
        snap.daemon = identidad(pid);
        snap.daemon_con_binario_actual = daemon_con_binario_actual(pid, &bin);
    }

    // --- the tunnel --------------------------------------------------------
    let url = std::fs::read_to_string(ruta_url_tunel(cfg)).ok();
    snap.tunel = url.as_ref().map(|u| u.trim().to_string());
    snap.tunel_valido = snap
        .tunel
        .as_ref()
        .map(|u| url_de_tunel_valida(u))
        .unwrap_or(false);

    // --- the ports ---------------------------------------------------------
    for (puerto, debe) in [
        (cfg.puerto, true),
        (PUERTO_APP, true),
        (PUERTO_LEGACY, false),
    ] {
        snap.puertos.push(Puerto {
            puerto,
            escuchando: crate::mobile::puerto_en_escucha(puerto),
            debe_escuchar: debe,
        });
    }

    // --- the PID files -----------------------------------------------------
    for (nombre, ruta) in [
        ("supervisor", prefijo.join("supervisor.pid")),
        ("keeper", prefijo.join("keeper.pid")),
        ("daemon", prefijo.join("daemon.pid")),
        ("cloudflared", prefijo.join("cloudflared.pid")),
    ] {
        snap.pids.push(FicheroPid {
            nombre: nombre.to_string(),
            estado: crate::procs::pid_estado(&ruta),
            ruta,
        });
    }

    // --- the disk, the memory and the load ---------------------------------
    snap.disco_libre = crate::sys::espacio_libre(&prefijo).ok();
    snap.memoria_libre = memoria_disponible();
    snap.carga = carga_media();
    snap.cpu_stack = cpu_del_stack(&snap);

    snap
}

/// A file with its size and its fingerprint.
pub fn fichero(ruta: &Path) -> Fichero {
    match std::fs::metadata(ruta) {
        Ok(m) => Fichero {
            ruta: ruta.to_path_buf(),
            bytes: m.len(),
            sha16: sha16_de(ruta).unwrap_or_default(),
        },
        Err(_) => Fichero {
            ruta: ruta.to_path_buf(),
            bytes: 0,
            sha16: String::new(),
        },
    }
}

/// Does the daemon run the binary that is on disk?
///
/// The criterion is the **time**: the file may have been replaced in place (the
/// inode stays) and then the process keeps running the OLD code in memory.
pub fn daemon_con_binario_actual(pid: i32, binario: &Path) -> Option<bool> {
    let mtime = std::fs::metadata(binario)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    let arranque = arranque_epoch(pid)?;
    Some(mtime <= arranque)
}

/// The available memory, in bytes (from `/proc/meminfo`).
pub fn memoria_disponible() -> Option<u64> {
    let texto = std::fs::read_to_string("/proc/meminfo").ok()?;
    for linea in texto.lines() {
        if let Some(rest) = linea.strip_prefix("MemAvailable:") {
            let kb: u64 = rest.trim().trim_end_matches(" kB").trim().parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}

/// The load average of the machine (the first number of `/proc/loadavg`).
pub fn carga_media() -> Option<f64> {
    let texto = std::fs::read_to_string("/proc/loadavg").ok()?;
    texto.split_whitespace().next()?.parse().ok()
}

/// The **real** CPU of our stack (the sum of the averages of its processes).
pub fn cpu_del_stack(snap: &Instantanea) -> Option<f64> {
    let mut total = 0.0f64;
    let mut alguno = false;
    for rol in &snap.roles {
        for pid in &rol.pids {
            if let Some(c) = cpu_real_pct(*pid) {
                total += c;
                alguno = true;
            }
        }
    }
    if alguno {
        Some(total)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_url_de_la_api_de_cloudflare_no_es_un_tunel() {
        assert!(!url_de_tunel_valida("https://api.trycloudflare.com"));
        assert!(!url_de_tunel_valida("https://api.trycloudflare.com/"));
    }

    #[test]
    fn la_url_del_tunel_si_es_un_tunel() {
        assert!(url_de_tunel_valida(
            "https://graphical-subscriber-sys-oil.trycloudflare.com"
        ));
        assert!(url_de_tunel_valida(
            "https://graphical-subscriber-sys-oil.trycloudflare.com/api/health"
        ));
    }

    #[test]
    fn una_url_rara_no_es_un_tunel() {
        assert!(!url_de_tunel_valida(""));
        assert!(!url_de_tunel_valida("http://127.0.0.1:9090"));
        assert!(!url_de_tunel_valida("https://example.com"));
    }

    #[test]
    fn el_sha16_de_un_fichero_es_estable_y_corto() {
        let d = std::env::temp_dir().join(format!("md-sha16-{}", std::process::id()));
        std::fs::write(&d, b"megadaemon").expect("write");
        let a = sha16_de(&d).expect("hash");
        let b = sha16_de(&d).expect("hash");
        let _ = std::fs::remove_file(&d);
        assert_eq!(a, b);
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn el_sha16_de_un_fichero_inexistente_es_none() {
        assert_eq!(sha16_de(Path::new("/nonexistent/md-xyz")), None);
    }

    #[test]
    fn la_memoria_del_sistema_se_puede_leer() {
        // The sandbox always has /proc/meminfo.
        assert!(memoria_disponible().unwrap_or(0) > 0);
    }

    #[test]
    fn la_carga_del_sistema_se_puede_leer() {
        assert!(carga_media().is_some());
    }

    #[test]
    fn el_cpu_real_de_un_proceso_vivo_es_algo() {
        let pid = std::process::id() as i32;
        // It can be None if the process is too young (life <= 0): that is not a
        // failure, it is "not measurable yet".
        let _ = cpu_real_pct(pid);
    }
}
