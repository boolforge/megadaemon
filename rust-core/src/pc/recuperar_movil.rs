//! FRONT 6 — `recuperar_movil.rs`: native PHONE RECOVERY.
//!
//! PORT OF
//! --------
//! * `tools/recuperar-en-movil.sh` (607 lines) — runs **ON the phone**.
//! * `tools/recuperar-movil-v2.sh` (276) — from the PC, with its own ADB client.
//! * `tools/recuperar-movil.sh` (261) — from the PC, with Google's `adb`.
//!
//! WHAT CHANGED FROM THE SHELL VERSION
//! -----------------------------
//! 1. **Does not walk `/proc` spawning a child per PID**: reads files
//!    directly (`std::fs`). Hard rule for this front.
//! 2. The criterion for "is the daemon running the new binary?" is the
//!    **MEASURED** version (2026-11-25): `/proc/<pid>/exe` with `(deleted)` is NOT
//!    enough, because **overwriting the file in place** (same inode)
//!    leaves the symlink without `(deleted)` while the process keeps running old code.
//!    The reliable criterion is **binary mtime > process start epoch**.
//! 3. Paths are configurable ([`crate::pc::Entorno`]): tests run
//!    against a temp directory, never against `/data`.
//! 4. Everything talking to the phone goes through the [`Movil`] trait: the phone
//!    is unreachable from the sandbox (ADB blocked at the `adbd` level).
//!
//! WHAT CANNOT BE PORTED (and why)
//! -------------------------------------
//! * Release download (`curl`/`wget` on phone): the phone has no
//!   `toybox wget` (MEASURED 2026-11-25: "toybox: Unknown command
//!   wget") and the native daemon does not ship an exported HTTP file
//!   downloader. Left as an injectable trait ([`Descarga`]) so root
//!   can wire it to the existing `http_transfer`.
//!

#![warn(missing_docs)]

use crate::pc::{Canal, Entorno, Salida};
use std::path::{Path, PathBuf};

/// Default cockpit port.
///
/// MEASURED (2026-11-25, phone): the daemon does **NOT** serve port 3000. The
/// supervisor (`deploy/99-megadaemon.sh`) starts it with `cockpit $PORT`, and its
/// default PORT is **9090**. With 3000 the script launched a daemon nobody
/// listened to and considered a live cockpit dead.
pub const PUERTO_COCKPIT_POR_DEFECTO: u16 = 9090;

/// Canonical persistent prefix.
///
/// MEASURED (2026-11-25, phone, supervisor log): the installed supervisor
/// was an OLD version whose PREFIX was the VOLATILE path
/// (`/data/local/tmp/megadaemon`), while the canonical binary lives in
/// `/data/adb/megadaemon` ⇒ the supervisor could not find it and COULD NOT
/// relaunch the daemon ⇒ the phone was left without a daemon and stuck in
/// a reboot loop.
pub const PREFIJO_CANONICO: &str = "/data/adb/megadaemon";

/// Mobile release asset.
pub const ASSET_ARM64: &str = "megadaemon-core-android-arm64";

/// GitHub releases base URL.
pub const REPO_RELEASE: &str = "https://github.com/boolforge/megadaemon/releases/latest/download";

/// GitHub raw base (for supervisor and keeper).
pub const REPO_RAW: &str = "https://raw.githubusercontent.com/boolforge/megadaemon";

// ─────────────────────────────────────────────────────────────────────────────
// PART A — recovery that runs ON mobile
// ─────────────────────────────────────────────────────────────────────────────

/// Reads the cockpit port from the supervisor environment file.
///
/// Exact replica of `recuperar-en-movil.sh`:
///
/// ```sh
/// p=$(sed -n 's/^MEGADAEMON_COCKPIT_PORT=//p' "$ENV_FILE" | head -1 | tr -d '\r"')
/// case "$p" in ''|*[!0-9]*) ;; *) PORT="$p";; esac
/// ```
///
/// MEASURED: **only the first** matching line is taken, `\r` and quotes are
/// stripped, and if the value is **not** purely numeric, the default is
/// kept (no port is invented).
pub fn puerto_del_env(contenido: &str) -> u16 {
    for linea in contenido.lines() {
        let Some(v) = linea.strip_prefix("MEGADAEMON_COCKPIT_PORT=") else {
            continue;
        };
        let limpio: String = v.chars().filter(|c| *c != '\r' && *c != '"').collect();
        let limpio = limpio.trim();
        if limpio.is_empty() || !limpio.chars().all(|c| c.is_ascii_digit()) {
            return PUERTO_COCKPIT_POR_DEFECTO;
        }
        return limpio.parse::<u16>().unwrap_or(PUERTO_COCKPIT_POR_DEFECTO);
    }
    PUERTO_COCKPIT_POR_DEFECTO
}

/// Reads the cockpit port of the real environment (file `megadaemon.env`).
pub fn puerto_del_entorno(e: &Entorno) -> u16 {
    match crate::pc::leer_si_existe(&e.env_file) {
        Some(c) => puerto_del_env(&c),
        None => PUERTO_COCKPIT_POR_DEFECTO,
    }
}

/// Reads the `cmdline` of all processes in a `/proc` **without forking**.
///
/// Files are read directly (`std::fs::read_dir` + `read`), so no child
/// process is spawned per PID (hard front rule).
pub fn cmdlines_de(proc_root: &Path) -> Vec<(i32, String)> {
    let mut out = Vec::new();
    let Ok(entradas) = std::fs::read_dir(proc_root) else {
        return out;
    };
    for e in entradas.flatten() {
        let nombre = e.file_name();
        let nombre = nombre.to_string_lossy();
        let Ok(pid) = nombre.parse::<i32>() else {
            continue;
        };
        let Ok(bytes) = std::fs::read(e.path().join("cmdline")) else {
            continue;
        };
        let texto = bytes
            .iter()
            .map(|b| if *b == 0 { ' ' } else { *b as char })
            .collect::<String>();
        out.push((pid, texto.trim().to_string()));
    }
    out.sort_by_key(|(p, _)| *p);
    out
}

/// First process whose `cmdline` contains the pattern.
///
/// Equivalent to the shell's `for p in /proc/[0-9]*` (without `echo $p` per PID).
pub fn buscar_proceso(proc_root: &Path, patron: &str) -> Option<i32> {
    cmdlines_de(proc_root)
        .into_iter()
        .find(|(_, c)| c.contains(patron))
        .map(|(p, _)| p)
}

/// Live daemon (`megadaemon-core`), if running.
pub fn daemon_vivo(proc_root: &Path) -> Option<i32> {
    buscar_proceso(proc_root, "megadaemon-core")
}

/// Live instrumented Language Server (`libloader.so`), if running.
///
/// MEASURED (2026-11-25, phone): the app RE-EXTRACTS `files/runtime/` on EVERY
/// startup ⇒ the patched `.so` is lost. What works is KILLING the LS
/// **after** the daemon reapplies the patch: the app relaunches it in
/// ~1 s and the new LS loads the patched `.so`.
pub fn ls_instrumentado_vivo(proc_root: &Path) -> Option<i32> {
    buscar_proceso(proc_root, "libloader.so")
}

/// `btime` of `/proc/stat` (system boot epoch, in seconds).
pub fn btime(proc_root: &Path) -> Option<u64> {
    let txt = std::fs::read_to_string(proc_root.join("stat")).ok()?;
    for linea in txt.lines() {
        if let Some(rest) = linea.strip_prefix("btime ") {
            return rest.trim().parse::<u64>().ok();
        }
    }
    None
}

/// Process start epoch (seconds), derived from `/proc/<pid>/stat`.
///
/// Replica of shell's `arranque_epoch`: `starttime` is field **22** of
/// `/proc/<pid>/stat` (jiffies since boot), combined with `btime` from
/// `/proc/stat` assuming **HZ=100**.
///
/// NOTE: the process name is in parentheses and may contain spaces ⇒
/// split on the **last** `") "`.
pub fn arranque_epoch(stat: &str, btime: u64) -> Option<u64> {
    let rest = stat.rsplit_once(") ")?.1;
    let campos: Vec<&str> = rest.split_whitespace().collect();
    // `rest` starts at field 3 (state); `starttime` is field 22 => index 19.
    let starttime: u64 = campos.get(19)?.parse().ok()?;
    Some(btime + starttime / 100)
}

/// Does the daemon run the binary that is now on disk?
///
/// MEASURED (2026-11-25, 23:19, phone): `readlink /proc/<pid>/exe` does **NOT**
/// show `(deleted)` when the binary is REPLACED in place (same inode):
/// the process keeps executing OLD code in memory while the symlink points
/// to the new binary. The script assumed the daemon was up to date and did
/// NOT restart it ⇒ the phone ran the old binary for **7 hours** (measured:
/// uptime 25439 s).
///
/// THE RELIABLE CRITERION: if the binary on disk is **newer** than the
/// process start time, the process is running old code ⇒ restart it.
///
///
/// Empty `exe` ⇒ can't tell ⇒ doesn't touch it (the shell did the same).
pub fn daemon_usa_binario_nuevo(exe: &str, mtime_bin: Option<u64>, arranque: Option<u64>) -> bool {
    if exe.ends_with("(deleted)") {
        return false;
    }
    if exe.is_empty() {
        return true;
    }
    let (Some(mtime), Some(arr)) = (mtime_bin, arranque) else {
        return true;
    };
    mtime <= arr
}

/// Is the port free (no one listening)?
///
/// Replica of the shell check:
/// `! grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp /proc/net/tcp6`
/// with `hp = printf '%04X' $PORT`.
///
/// Implemented by fields (not regex) because the format of `/proc/net/tcp`
/// is fixed: `sl local_address rem_address st …`.
pub fn puerto_libre(proc_net: &str, puerto: u16) -> bool {
    let hex = format!("{puerto:04X}");
    for linea in proc_net.lines() {
        let campos: Vec<&str> = linea.split_whitespace().collect();
        if campos.len() < 4 {
            continue;
        }
        let local = campos[1];
        let Some((_, puerto_hex)) = local.rsplit_once(':') else {
            continue;
        };
        if !puerto_hex.eq_ignore_ascii_case(&hex) {
            continue;
        }
        // `st` == 0A is LISTEN.
        if campos[3].eq_ignore_ascii_case("0A") {
            return false;
        }
    }
    true
}

/// Extracts the tunnel URL from a text (`cloudflared` log, etc.).
///
/// Replica of `grep -ao 'https://[a-z0-9-]*\.trycloudflare\.com'`.
pub fn urls_de_tunel(texto: &str) -> Vec<String> {
    const SUFIJO: &str = ".trycloudflare.com";
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = texto[pos..].find("https://") {
        let ini = pos + rel;
        let cola = &texto[ini + 8..];
        let Some(p) = cola.find(SUFIJO) else { break };
        // The host is the maximal run of [a-z0-9-] immediately BEFORE the suffix.
        let antes = &cola[..p];
        let host = antes
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
            .last()
            .map(|(i, _)| &antes[i..])
            .unwrap_or("");
        if !host.is_empty() {
            out.push(format!("https://{host}{SUFIJO}"));
        }
        pos = ini + 8;
    }
    out
}

/// The **last** text tunnel URL (the one that used `tail -1`).
pub fn url_de_tunel(texto: &str) -> Option<String> {
    urls_de_tunel(texto).pop()
}

/// Verifies the SHA-256 of a downloaded file.
///
/// Shell equivalent: `if [ "$got" != "$esperado" ]; then ... skip install`.
pub fn verificar_sha256(datos: &[u8], esperado: &str) -> bool {
    crate::pc::sha256_hex(datos).eq_ignore_ascii_case(esperado.trim())
}

/// Install a **verified** binary on the mobile, with a copy of the previous one.
///
/// Replica of `instalar_nuevo()`:
/// * SHA-256 is checked **before** touching anything;
/// * the previous binary is copied to `<bin>.prev` (for rollback);
/// * the new one is chmodded 755 and moved ATOMICALLY (`mv -f`).
///
/// Returns the installed SHA-256.
pub fn instalar_binario(ruta: &Path, datos: &[u8], esperado: &str) -> Result<String, String> {
    if !verificar_sha256(datos, esperado) {
        return Err(format!(
            "SHA-256 no coincide (esperado {esperado}, obtenido {})",
            crate::pc::sha256_hex(datos)
        ));
    }
    let padre = ruta.parent().ok_or("ruta sin directorio")?;
    std::fs::create_dir_all(padre).map_err(|e| format!("crear {}: {e}", padre.display()))?;
    if ruta.exists() {
        let _prev = ruta.with_extension(format!(
            "{}prev",
            ruta.extension().map(|_| ".").unwrap_or("")
        ));
        // Exact `.prev`: `megadaemon-core` -> `megadaemon-core.prev`
        let prev = PathBuf::from(format!("{}.prev", ruta.display()));
        let _ = prev;
        std::fs::copy(ruta, &prev).map_err(|e| format!("copia .prev: {e}"))?;
    }
    let tmp = ruta.with_extension("new");
    crate::pc::escribir_atomico(&tmp, datos, 0o755)?;
    std::fs::rename(&tmp, ruta).map_err(|e| format!("mv: {e}"))?;
    Ok(crate::pc::sha256_hex(datos))
}

/// Result of updating the supervisor.
#[derive(Debug, PartialEq)]
pub enum Supervisor {
    /// Already up to date: untouched.
    YaActual,
    /// A new version was installed (or reinstalled).
    Instalado,
    /// Downloaded version does NOT point to the persistent prefix: not installed.
    PrefijoIncorrecto,
    /// Could not download.
    SinDescarga,
}

/// Install the Magisk supervisor, with the backup OUTSIDE
/// `service.d`.
///
/// MEASURED (2026-11-28, phone): the backup **cannot** stay inside
/// `service.d/`: Magisk executes EVERYTHING executable in that directory ⇒
/// the `.bak` became a SECOND supervisor (measured:
/// `99-megadaemon.sh.bak-50k` alongside the canonical one) ⇒ two supervisors
/// fighting over the daemon and an `mcp-legacy` tunnel relaunched in a loop.
/// The backup goes into STATE (outside `service.d`).
pub fn instalar_supervisor(
    service_d: &Path,
    destino_backup: &Path,
    nombre: &str,
    contenido: &str,
) -> Supervisor {
    // The new supervisor MUST point to the persistent prefix.
    let apunta = contenido
        .lines()
        .any(|l| l.trim() == format!("PREFIX={PREFIJO_CANONICO}"));
    if !apunta {
        return Supervisor::PrefijoIncorrecto;
    }
    if std::fs::create_dir_all(service_d).is_err() {
        return Supervisor::SinDescarga;
    }
    let canonico = service_d.join(nombre);
    if canonico.exists() {
        if let Ok(existente) = std::fs::read(&canonico) {
            if existente == contenido.as_bytes() {
                return Supervisor::YaActual;
            }
        }
        let _ = std::fs::copy(&canonico, destino_backup);
    }
    if crate::pc::escribir_atomico(&canonico, contenido.as_bytes(), 0o755).is_err() {
        return Supervisor::SinDescarga;
    }
    Supervisor::Instalado
}

/// Cleans up backup copies left inside `service.d`.
///
/// MEASURED (2026-11-28): Magisk executes EVERYTHING executable in `service.d` ⇒
/// a `99-megadaemon.sh.bak-50k` is a SECOND supervisor. Must be deleted.
pub fn limpiar_backups_en_service_d(service_d: &Path, nombre: &str) -> usize {
    let Ok(entradas) = std::fs::read_dir(service_d) else {
        return 0;
    };
    let mut n = 0;
    for e in entradas.flatten() {
        let f = e.file_name().to_string_lossy().to_string();
        if f.starts_with(nombre) && f != nombre && f.contains(".bak") {
            if std::fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// What the mobile diagnosis says.
#[derive(Debug, Default)]
pub struct InformeMovil {
    /// PID of the live daemon (if any).
    pub daemon: Option<i32>,
    /// Daemon `cmdline`.
    pub cmdline: String,
    /// Binary size on disk.
    pub binario_bytes: u64,
    /// SHA-256 (first 16 chars) of the binary on disk.
    pub binario_sha16: String,
    /// Whether a `.prev` backup exists.
    pub hay_prev: bool,
    /// SHA-256 (first 16 chars) of the `.prev` backup.
    pub prev_sha16: String,
    /// Saved tunnel URL.
    pub tunnel_url: String,
    /// Contents of `megadaemon.state`.
    pub estado: String,
    /// Last lines of the log.
    pub log: Vec<String>,
    /// Last lines of the NDJSON of the shim.
    pub shim: Vec<String>,
    /// Whether the daemon is running the binary currently on disk.
    pub daemon_al_dia: bool,
}

/// Collects the mobile diagnostics (equivalent to `diagnostics()` of the shell).
pub fn diagnostics(e: &Entorno, proc_root: &Path) -> InformeMovil {
    let mut inf = InformeMovil::default();
    let cmdlines = cmdlines_de(proc_root);
    inf.daemon = cmdlines
        .iter()
        .find(|(_, c)| c.contains("megadaemon-core"))
        .map(|(p, _)| *p);
    inf.cmdline = inf
        .daemon
        .and_then(|p| {
            cmdlines
                .iter()
                .find(|(q, _)| *q == p)
                .map(|(_, c)| c.clone())
        })
        .unwrap_or_default();

    if let Ok(meta) = std::fs::metadata(&e.binario) {
        inf.binario_bytes = meta.len();
        if let Ok(datos) = std::fs::read(&e.binario) {
            let sha = crate::pc::sha256_hex(&datos);
            inf.binario_sha16 = sha[..16.min(sha.len())].to_string();
        }
    }
    let prev = PathBuf::from(format!("{}.prev", e.binario.display()));
    if prev.exists() {
        inf.hay_prev = true;
        if let Ok(datos) = std::fs::read(&prev) {
            let sha = crate::pc::sha256_hex(&datos);
            inf.prev_sha16 = sha[..16.min(sha.len())].to_string();
        }
    }
    inf.tunnel_url = crate::pc::leer_si_existe(&e.tunnel_url())
        .unwrap_or_default()
        .trim()
        .to_string();

    let estado_fichero = e.sdcard.join("megadaemon.state");
    inf.estado = crate::pc::leer_si_existe(&estado_fichero).unwrap_or_default();

    if let Some(log) = crate::pc::leer_si_existe(&e.log) {
        let lineas: Vec<&str> = log.lines().collect();
        let ini = lineas.len().saturating_sub(15);
        inf.log = lineas[ini..].iter().map(|s| s.to_string()).collect();
    }
    if let Some(shim) = crate::pc::leer_si_existe(&e.shim_ndjson()) {
        let lineas: Vec<&str> = shim.lines().collect();
        let ini = lineas.len().saturating_sub(12);
        inf.shim = lineas[ini..]
            .iter()
            .map(|s| s.chars().take(300).collect())
            .collect();
    }

    // Is the daemon running the binary on disk?
    if let Some(pid) = inf.daemon {
        let exe = std::fs::read_link(format!("{}/{pid}/exe", proc_root.display()))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let mtime = std::fs::metadata(&e.binario)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let stat = std::fs::read_to_string(format!("{}/{pid}/stat", proc_root.display()))
            .unwrap_or_default();
        let arr = btime(proc_root).and_then(|b| arranque_epoch(&stat, b));
        inf.daemon_al_dia = daemon_usa_binario_nuevo(&exe, mtime, arr);
    }
    inf
}

/// Decide whether to restart the daemon.
///
/// Returns `true` if it must be killed (running the old binary).
pub fn hay_que_reiniciar_daemon(e: &Entorno, proc_root: &Path) -> bool {
    let Some(pid) = daemon_vivo(proc_root) else {
        return false;
    };
    let exe = std::fs::read_link(format!("{}/{pid}/exe", proc_root.display()))
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let mtime = std::fs::metadata(&e.binario)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    let stat =
        std::fs::read_to_string(format!("{}/{pid}/stat", proc_root.display())).unwrap_or_default();
    let arr = btime(proc_root).and_then(|b| arranque_epoch(&stat, b));
    !daemon_usa_binario_nuevo(&exe, mtime, arr)
}

/// The tunnel URL **responds**.
///
/// MEASURED (2026-11-25, mobile): 200/401/403/502/503 mean "alive" (the
/// 401/403 is the credential, not death). `000` is DNS down.
pub fn codigo_sano(code: u16) -> bool {
    matches!(code, 200 | 401 | 403 | 502 | 503)
}

/// Checks `/health` of the local cockpit.
pub fn health(kanal: &mut dyn Canal, puerto: u16) -> Result<bool, String> {
    let url = format!("http://127.0.0.1:{puerto}/health");
    let (code, _cuerpo) = kanal.get(&url, &[])?;
    Ok(codigo_sano(code))
}

/// Decision on the tunnel: it should be relaunched or not.
#[derive(Debug, PartialEq)]
pub enum DecisionTunel {
    /// Already up and responding.
    Vivo(String),
    /// URL exists but does not respond ⇒ relaunch `cloudflared`.
    Relanzar(String),
    /// No URL present.
    SinUrl,
}

/// Decide what to do with the tunnel (without touching anything).
pub fn decision_tunel(url_guardada: &str, responde: bool) -> DecisionTunel {
    let u = url_guardada.trim();
    if !u.starts_with("https://") {
        return DecisionTunel::SinUrl;
    }
    if responde {
        DecisionTunel::Vivo(u.to_string())
    } else {
        DecisionTunel::Relanzar(u.to_string())
    }
}

/// Command to relaunch the tunnel (the one that was running the shell).
pub fn comando_relanzar_tunel(prefijo: &Path, puerto: u16) -> String {
    format!(
        "setsid nohup \"{}/cloudflared\" tunnel --no-autoupdate --url http://127.0.0.1:{puerto} >> \"{}/tunnel.log\" 2>&1 < /dev/null &",
        prefijo.display(),
        prefijo.display()
    )
}

/// Command to start the daemon by hand (only if the supervisor did not do so).
pub fn comando_arrancar_daemon(prefijo: &Path, bin: &Path, puerto: u16) -> String {
    format!(
        "cd \"{}\" && MEGADAEMON_BIN=\"{}\" MEGADAEMON_STATE_DIR=\"{}/state\" \
         MEGADAEMON_INSTANCE_NAME=samsung MEGADAEMON_INSTANCE_ROLE=primary \
         MEGADAEMON_COCKPIT_PORT={} setsid nohup \"{}\" cockpit {} >> \"{}/megadaemon.log\" 2>&1 < /dev/null &",
        prefijo.display(),
        bin.display(),
        prefijo.display(),
        puerto,
        bin.display(),
        puerto,
        prefijo.display()
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// PART B — recovery FROM PC (v1 and v2)
// ─────────────────────────────────────────────────────────────────────────────

/// ADB ports that are tested (those of the v2 shell).
pub const PUERTOS_ADB: &[u16] = &[5555, 37099, 37800, 41099];

/// Mobile IP candidates.
///
/// Reproduces `candidatos_ip()` from shell v2: forced IP, IPs found in
/// `tunnel.url` and `instance.env`, the one from `movil.ip`, and the
/// default gateway.
pub fn candidatos_ip(forzada: &str, textos: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut anota = |s: &str| {
        if s.is_empty() {
            return;
        }
        if !v.iter().any(|x| x == s) {
            v.push(s.to_string());
        }
    };
    anota(forzada.trim());
    for texto in textos {
        for ip in extraer_ips(texto) {
            anota(&ip);
        }
    }
    v
}

/// Extracts IPv4 addresses from text (equivalent to shell's `grep -oE`).
pub fn extraer_ips(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes: Vec<char> = texto.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let ini = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == '.') {
                i += 1;
            }
            let trozo: String = bytes[ini..i].iter().collect();
            if trozo.split('.').count() == 4
                && trozo
                    .split('.')
                    .all(|p| !p.is_empty() && p.parse::<u8>().is_ok())
            {
                if !out.contains(&trozo) {
                    out.push(trozo);
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Vector through which you speak with your mobile phone.
#[derive(Debug, Clone, PartialEq)]
pub enum Vector {
    /// ADB over our own socket (`ip:port`).
    Adb(String, u16),
    /// The cockpit answers via LAN.
    Lan(String, u16),
    /// The public tunnel responds.
    Tunel(String),
}

/// Probes the cockpit over LAN (shell v2's `sondear()`).
pub fn sondear_lan(kanal: &mut dyn Canal, ip: &str, puerto: u16) -> Option<String> {
    let url = format!("http://{ip}:{puerto}/health");
    match kanal.get(&url, &[]) {
        Ok((200, _)) => Some(format!("lan:{ip}:{puerto}")),
        _ => None,
    }
}

/// State of the public tunnel.
pub fn estado_tunel(kanal: &mut dyn Canal, url: &str) -> (u16, bool) {
    let h = format!("{}/health", url.trim_end_matches('/'));
    match kanal.get(&h, &[]) {
        Ok((code, _)) => (code, codigo_sano(code)),
        Err(_) => (0, false),
    }
}

/// Root commands to **repair the environment** on the mobile.
///
/// Replica of `reparar_entorno()` from shell v2. Everything inside the
/// persistent prefix; credentials at **0600**.
pub fn comandos_reparar_entorno(
    prefijo: &Path,
    estado: &Path,
    bin: &Path,
    env_file: &Path,
) -> Vec<String> {
    let prefijo = prefijo.display();
    let estado = estado.display();
    let bin = bin.display();
    let env_file = env_file.display();
    vec![
        format!("mkdir -p {prefijo} {estado} {prefijo}/bin"),
        format!("chmod 755 {bin} 2>/dev/null; chmod 700 {estado} 2>/dev/null"),
        // Credentials 0600 (never 0644).
        format!("[ -f '{estado}/config.json' ] && chmod 600 '{estado}/config.json'"),
        format!("[ -f '{estado}/agy_proxy.secret' ] && chmod 600 '{estado}/agy_proxy.secret'"),
        format!("[ -f '{prefijo}/gdrive_credentials.json' ] && chmod 600 '{prefijo}/gdrive_credentials.json'"),
        format!("touch {env_file}"),
        format!("grep -q MEGADAEMON_STATE_DIR {env_file} || echo 'MEGADAEMON_STATE_DIR={estado}' >> {env_file}"),
        format!("grep -q MEGADAEMON_PREFIX {env_file} || echo 'MEGADAEMON_PREFIX={prefijo}' >> {env_file}"),
    ]
}

/// Root commands to **start the daemon** on the mobile.
///
/// MEASURED (2026-11-22): the way that SURVIVES on Android is
/// `cd dir && nohup sh -c ... &` (not `setsid`, which does not exist in the phone
/// shell).
pub fn comandos_arrancar_daemon(prefijo: &Path, bin: &Path, puerto: u16) -> Vec<String> {
    let prefijo = prefijo.display();
    let bin = bin.display();
    vec![
        "pkill -9 -x megadaemon-core 2>/dev/null; sleep 1".to_string(),
        format!(
            "cd {prefijo} && nohup sh -c '{bin} cockpit {puerto} >> {prefijo}/megadaemon.log 2>&1' >/dev/null 2>&1 &"
        ),
    ]
}

/// Root commands to **lift the tunnel** on the mobile.
pub fn comandos_levantar_tunel(prefijo: &Path, puerto: u16) -> Vec<String> {
    let prefijo = prefijo.display();
    vec![
        "pkill -9 -x cloudflared 2>/dev/null; sleep 1".to_string(),
        format!(
            "cd {prefijo} && nohup sh -c './cloudflared tunnel --no-autoupdate --url http://127.0.0.1:{puerto} >> {prefijo}/tunnel.log 2>&1' >/dev/null 2>&1 &"
        ),
    ]
}

/// Downloading files to the mobile (injectable: the mobile does not have `wget`).
///
/// MEASURED (2026-11-25, phone): `toybox wget` **DOES NOT EXIST** on this phone
/// ("toybox: Unknown command wget"). The shell had to try curl, wget, and
/// `toybox wget`. Here the download is **injected** so root can wire it
/// to the existing `http_transfer` in the lib.
pub trait Descarga {
    /// Downloads `url` to `destino`. Returns `true` on success.
    fn descargar(&mut self, url: &str, destino: &Path) -> Result<(), String>;
}

/// Text download (for `.sha256` and supervisor).
pub trait DescargaTexto {
    /// Downloads `url` and returns its text.
    fn texto(&mut self, url: &str) -> Result<String, String>;
}

/// Parse the `.sha256` of a release (the first word is the hash).
///
/// Replica of `cut -d' ' -f1 | tr -d '\r\n'`.
pub fn parsear_sha256(texto: &str) -> Option<String> {
    let t = texto.trim();
    if t.is_empty() {
        return None;
    }
    let h = t.split_whitespace().next()?.to_string();
    let h = h.trim_matches(|c| c == '\r' || c == '\n').to_string();
    // The shell validated `[0-9a-f][0-9a-f]*` (>= 2 hex chars), not 64.
    if h.len() >= 2 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(h.to_lowercase())
    } else {
        None
    }
}

/// Complete diagnosis from the PC, without touching anything.
#[derive(Debug, Default)]
pub struct DiagnosticoPc {
    /// Responding vectors.
    pub vectores: Vec<Vector>,
    /// Candidate IPs considered.
    pub ips: Vec<String>,
    /// Tunnel URL found.
    pub tunnel_url: String,
    /// Tunnel HTTP code.
    pub tunnel_code: u16,
    /// Does the tunnel respond?
    pub tunnel_vivo: bool,
}

/// Diagnostics from the PC (equivalent to `diagnostics()` of the v2 shell).
pub fn diagnostico_pc(
    kanal: &mut dyn Canal,
    ip_forzada: &str,
    textos_ip: &[&str],
    tunnel_guaradada: &str,
    puerto_cockpit: u16,
) -> DiagnosticoPc {
    let mut d = DiagnosticoPc::default();
    d.ips = candidatos_ip(ip_forzada, textos_ip);
    for ip in &d.ips {
        if let Some(_v) = sondear_lan(kanal, ip, puerto_cockpit) {
            d.vectores.push(Vector::Lan(ip.clone(), puerto_cockpit));
        }
    }
    let url = if tunnel_guaradada.trim().is_empty() {
        url_de_tunel(
            &textos_ip
                .iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_default()
    } else {
        tunnel_guaradada.trim().to_string()
    };
    if !url.is_empty() {
        let (code, vivo) = estado_tunel(kanal, &url);
        d.tunnel_url = url;
        d.tunnel_code = code;
        d.tunnel_vivo = vivo;
    }
    d
}

/// The release download: Binary and `.sha256` URL.
pub fn urls_release(asset: &str) -> (String, String) {
    (
        format!("{REPO_RELEASE}/{asset}"),
        format!("{REPO_RELEASE}/{asset}.sha256"),
    )
}

/// The URL of the supervisor and the keeper in the GitHub raw.
pub fn urls_supervisor(ref_git: &str) -> (String, String) {
    (
        format!("{REPO_RAW}/{ref_git}/deploy/99-megadaemon.sh"),
        format!("{REPO_RAW}/{ref_git}/deploy/97-megadaemon-keeper.sh"),
    )
}

/// One-line log with timestamp (the shell's `log()`).
pub fn log_linea(salida: &mut dyn Salida, prefijo: &str, texto: &str) {
    salida.linea(&format!("{prefijo}: {texto}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::dobles::{CanalFalso, SalidaMem};
    use std::path::PathBuf;

    fn temporal(nombre: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("f6-recuperar-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn el_puerto_se_lee_del_env_y_se_ignora_lo_que_no_es_numero() {
        assert_eq!(puerto_del_env("MEGADAEMON_COCKPIT_PORT=3000\n"), 3000);
        assert_eq!(puerto_del_env("MEGADAEMON_COCKPIT_PORT=9090\r\n"), 9090);
        assert_eq!(puerto_del_env("MEGADAEMON_COCKPIT_PORT=\"9091\"\n"), 9091);
        // Non-numeric => keep default (9090), NOT 3000.
        assert_eq!(puerto_del_env("MEGADAEMON_COCKPIT_PORT=abc\n"), 9090);
        assert_eq!(puerto_del_env("MEGADAEMON_COCKPIT_PORT=\n"), 9090);
        // Missing variable => default.
        assert_eq!(puerto_del_env("OTRO=1\n"), 9090);
        // Only the FIRST line that matches.
        assert_eq!(
            puerto_del_env("MEGADAEMON_COCKPIT_PORT=7000\nMEGADAEMON_COCKPIT_PORT=8000\n"),
            7000
        );
    }

    #[test]
    fn el_arranque_epoch_usa_el_campo_22() {
        // Sample stat: pid, comm, ... field 22 = 250000 jiffies.
        // Fields 3..21 = 18 values; field 22 (starttime) = 250000 jiffies.
        let stat =
            "1234 (megadaemon-core) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 250000 0 0";
        // btime 1700000000 + 250000/100 = 1700000000 + 2500
        assert_eq!(arranque_epoch(stat, 1_700_000_000), Some(1_700_002_500));
    }

    #[test]
    fn el_arranque_epoch_aguanta_un_comm_con_espacios() {
        // The name is in parentheses and may contain ')': split on
        // the LAST ') '.
        let stat = "42 (weird ) name) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 5000 0";
        assert_eq!(arranque_epoch(stat, 1_000_000), Some(1_000_050));
    }

    #[test]
    fn el_daemon_que_usa_el_binario_viejo_se_detecta_por_el_mtime() {
        // MEASURED case (2026-11-25): binary on disk is newer than process
        // start => process is running OLD code.
        assert!(!daemon_usa_binario_nuevo(
            "/data/adb/megadaemon/megadaemon-core",
            Some(200),
            Some(100)
        ));
        // Conversely: already up to date.
        assert!(daemon_usa_binario_nuevo(
            "/data/adb/megadaemon/megadaemon-core",
            Some(100),
            Some(200)
        ));
        // (deleted) => old, always.
        assert!(!daemon_usa_binario_nuevo(
            "/data/adb/megadaemon/megadaemon-core (deleted)",
            Some(1),
            Some(2)
        ));
        // No information => leave untouched.
        assert!(daemon_usa_binario_nuevo("", None, None));
        assert!(daemon_usa_binario_nuevo("/otra/cosa", None, None));
    }

    #[test]
    fn el_puerto_libre_se_lee_de_proc_net_tcp() {
        // 9090 = 2382 in hex.
        let ocupado = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
   0: 0100007F:2382 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345 1 0000 100 0 0 10 0\n";
        assert!(!puerto_libre(ocupado, 9090));
        assert!(puerto_libre(ocupado, 3000));
        // The status must be 0A (LISTEN).
        let no_listen = "   0: 0100007F:2382 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 0 1 0000 100 0 0 10 0\n";
        assert!(puerto_libre(no_listen, 9090));
    }

    #[test]
    fn la_url_del_tunel_se_saca_del_log() {
        let log =
            "2026-11-25 ... INF |  https://graphical-subscriber-sys-oil.trycloudflare.com  |\n";
        assert_eq!(
            url_de_tunel(log).unwrap(),
            "https://graphical-subscriber-sys-oil.trycloudflare.com"
        );
        assert_eq!(url_de_tunel("nada que ver"), None);
        // The last one wins (the shell used `tail -1`).
        let dos = "https://a.trycloudflare.com x https://b.trycloudflare.com";
        assert_eq!(url_de_tunel(dos).unwrap(), "https://b.trycloudflare.com");
    }

    #[test]
    fn el_sha256_se_verifica_antes_de_instalar() {
        let datos = b"contenido";
        let sha = crate::pc::sha256_hex(datos);
        assert!(verificar_sha256(datos, &sha));
        assert!(!verificar_sha256(
            datos,
            "0000000000000000000000000000000000000000000000000000000000000000"
        ));
    }

    #[test]
    fn instalar_binario_hace_copia_prev_y_verifica() {
        let raiz = temporal("instalar");
        let bin = raiz.join("megadaemon-core");
        std::fs::write(&bin, b"viejo").unwrap();
        let nuevo = b"nuevo";
        let sha = crate::pc::sha256_hex(nuevo);
        let r = instalar_binario(&bin, nuevo, &sha);
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(std::fs::read(&bin).unwrap(), nuevo);
        // The copy of the previous one exists and is the OLD one.
        let prev = raiz.join("megadaemon-core.prev");
        assert_eq!(std::fs::read(&prev).unwrap(), b"viejo");
        // With a sha that doesn't fit, you don't touch anything.
        let bin2 = raiz.join("otro");
        std::fs::write(&bin2, b"intacto").unwrap();
        assert!(instalar_binario(&bin2, nuevo, "deadbeef").is_err());
        assert_eq!(std::fs::read(&bin2).unwrap(), b"intacto");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_supervisor_con_el_prefijo_volatil_no_se_instala() {
        let raiz = temporal("supervisor");
        let service_d = raiz.join("service.d");
        let estado = raiz.join("state");
        std::fs::create_dir_all(&service_d).unwrap();
        std::fs::create_dir_all(&estado).unwrap();
        // The VOLATILE supervisor (the MEASURED bug from 2026-11-25) is NOT installed.
        let malo = "#!/system/bin/sh\nPREFIX=/data/local/tmp/megadaemon\n";
        assert_eq!(
            instalar_supervisor(&service_d, &estado.join("bak.sh"), "99-megadaemon.sh", malo),
            Supervisor::PrefijoIncorrecto
        );
        assert!(!service_d.join("99-megadaemon.sh").exists());
        // The good one is installed.
        let bueno = "#!/system/bin/sh\nPREFIX=/data/adb/megadaemon\n";
        assert_eq!(
            instalar_supervisor(
                &service_d,
                &estado.join("bak.sh"),
                "99-megadaemon.sh",
                bueno
            ),
            Supervisor::Instalado
        );
        assert!(service_d.join("99-megadaemon.sh").exists());
        // Idempotent.
        assert_eq!(
            instalar_supervisor(
                &service_d,
                &estado.join("bak.sh"),
                "99-megadaemon.sh",
                bueno
            ),
            Supervisor::YaActual
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn los_backups_del_supervisor_se_borran_de_service_d() {
        // MEASURED (2026-11-28): Magisk executes EVERYTHING executable in
        // service.d => a .bak is a SECOND supervisor.
        let raiz = temporal("bak");
        let service_d = raiz.join("service.d");
        std::fs::create_dir_all(&service_d).unwrap();
        std::fs::write(service_d.join("99-megadaemon.sh"), "x").unwrap();
        std::fs::write(service_d.join("99-megadaemon.sh.bak-50k"), "x").unwrap();
        std::fs::write(service_d.join("99-megadaemon.sh.bak"), "x").unwrap();
        assert_eq!(
            limpiar_backups_en_service_d(&service_d, "99-megadaemon.sh"),
            2
        );
        assert!(!service_d.join("99-megadaemon.sh.bak-50k").exists());
        assert!(service_d.join("99-megadaemon.sh").exists());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_diagnostico_no_toca_nada_y_lee_el_yo() {
        let raiz = temporal("diag");
        let e = Entorno::bajo(&raiz);
        e.preparar().unwrap();
        std::fs::write(&e.binario, b"binario del daemon").unwrap();
        std::fs::write(e.tunnel_url(), "https://x.trycloudflare.com\n").unwrap();
        std::fs::write(&e.log, "linea 1\nlinea 2\n").unwrap();
        std::fs::write(e.shim_ndjson(), "{\"ruta\":\"/v1internal/\"}\n").unwrap();

        // A fake /proc with the daemon alive.
        let proc = raiz.join("proc");
        std::fs::create_dir_all(proc.join("77")).unwrap();
        std::fs::write(proc.join("77/cmdline"), "megadaemon-core\0cockpit\09090").unwrap();

        let inf = diagnostics(&e, &proc);
        assert_eq!(inf.daemon, Some(77));
        assert_eq!(inf.tunnel_url, "https://x.trycloudflare.com");
        assert_eq!(inf.log.len(), 2);
        assert_eq!(inf.shim.len(), 1);
        assert_eq!(inf.binario_bytes, 18);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn buscar_proceso_no_forkea_y_encuentra_el_daemon() {
        let raiz = temporal("proc");
        let proc = raiz.join("proc");
        std::fs::create_dir_all(proc.join("12")).unwrap();
        std::fs::create_dir_all(proc.join("34")).unwrap();
        std::fs::write(proc.join("12/cmdline"), "libloader.so\0--lang-server").unwrap();
        std::fs::write(proc.join("34/cmdline"), "megadaemon-core\0cockpit\09090").unwrap();
        assert_eq!(buscar_proceso(&proc, "megadaemon-core"), Some(34));
        assert_eq!(buscar_proceso(&proc, "libloader.so"), Some(12));
        assert_eq!(buscar_proceso(&proc, "nada"), None);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn health_acepta_401_y_403() {
        let mut c =
            CanalFalso::nuevo().con_respuesta("GET", "http://127.0.0.1:9090/health", 403, "{}");
        assert!(health(&mut c, 9090).unwrap());
        let mut c =
            CanalFalso::nuevo().con_respuesta("GET", "http://127.0.0.1:9090/health", 500, "{}");
        assert!(!health(&mut c, 9090).unwrap());
        let mut c = CanalFalso::nuevo().con_respuesta("GET", "http://127.0.0.1:9090/health", 0, "");
        assert!(!health(&mut c, 9090).unwrap());
    }

    #[test]
    fn la_decision_del_tunel_distingue_muerto_de_vivo() {
        assert_eq!(
            decision_tunel("https://a.trycloudflare.com", true),
            DecisionTunel::Vivo("https://a.trycloudflare.com".into())
        );
        assert_eq!(
            decision_tunel("https://a.trycloudflare.com", false),
            DecisionTunel::Relanzar("https://a.trycloudflare.com".into())
        );
        assert_eq!(decision_tunel("", false), DecisionTunel::SinUrl);
    }

    #[test]
    fn los_candidatos_a_ip_son_unicos_y_validos() {
        let ips = candidatos_ip(
            "10.0.0.9",
            &["url https://x.com 192.168.1.7 y", "1.2.3.4 1.2.3.4"],
        );
        assert_eq!(ips, vec!["10.0.0.9", "192.168.1.7", "1.2.3.4"]);
        // A version number is not an IP.
        let ips = candidatos_ip("", &["release 13.4.0"]);
        assert!(ips.is_empty());
    }

    #[test]
    fn el_sha256_de_release_se_parsea() {
        assert_eq!(
            parsear_sha256("abc123def456  megadaemon-core-android-arm64\n").unwrap(),
            "abc123def456"
        );
        assert_eq!(parsear_sha256("  0000  \n").unwrap(), "0000");
        assert!(parsear_sha256("no-es-un-hash").is_none());
        assert!(parsear_sha256("").is_none());
    }

    #[test]
    fn el_diagnostico_pc_encuentra_el_vector_lan() {
        let mut c =
            CanalFalso::nuevo().con_respuesta("GET", "http://192.168.1.7:9090/health", 200, "{}");
        let d = diagnostico_pc(&mut c, "", &["ip 192.168.1.7"], "", 9090);
        assert_eq!(d.vectores, vec![Vector::Lan("192.168.1.7".into(), 9090)]);
    }

    #[test]
    fn el_log_lleva_el_prefijo() {
        let mut s = SalidaMem::nuevo();
        log_linea(&mut s, "recuperar", "todo bien");
        assert!(s.contiene("recuperar: todo bien"));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SUBCOMMAND FOR ROOT
// ─────────────────────────────────────────────────────────────────────────────

/// Subcommands that root wires into `main.rs`.
///
/// ```text
/// megadaemon-core recuperar-movil diagnostico [--entorno DIR]
/// megadaemon-core recuperar-movil puerto        [--entorno DIR]
/// megadaemon-core recuperar-movil supervisor <FICHERO> [--entorno DIR]
/// megadaemon-core recuperar-movil limpiar-supervisor [--entorno DIR]
/// ```
///
/// **All are local and NON-destructive outside the prefix**: they do not kill
/// processes or touch the network. The full `recuperar-movil` subcommand (with
/// daemon restart and tunnel relaunch) is exposed by root with the real
/// `Movil`, because on the phone **it is the process itself**.
pub fn ejecutar(args: &[String]) -> i32 {
    let entorno = match crate::pc::opcion(args, "entorno") {
        Some(d) => crate::pc::Entorno::bajo(std::path::Path::new(&d)),
        None => crate::pc::Entorno::mobile(),
    };
    let pos = crate::pc::posicionales(args);
    match pos.first().map(|s| s.as_str()) {
        Some("diagnostico") => {
            let proc_root = std::path::Path::new("/proc");
            let inf = diagnostics(&entorno, proc_root);
            println!("== daemon");
            match inf.daemon {
                Some(pid) => println!("  vivo: {pid} ({})", inf.cmdline),
                None => println!("  NO CORRE"),
            }
            println!("== binario");
            if inf.binario_bytes > 0 {
                println!("  {} ({} B, sha16 {})", entorno.binario.display(), inf.binario_bytes, inf.binario_sha16);
            } else {
                println!("  FALTA {}", entorno.binario.display());
            }
            println!("== previous");
            if inf.hay_prev {
                println!("  hay .prev (sha16 {})", inf.prev_sha16);
            } else {
                println!("  no hay .prev");
            }
            println!("== tunel");
            if inf.tunnel_url.is_empty() {
                println!("  sin tunnel.url");
            } else {
                println!("  url: {}", inf.tunnel_url);
            }
            if !inf.estado.is_empty() {
                println!("== estado");
                println!("{}", inf.estado);
            }
            if !inf.log.is_empty() {
                println!("== ultimas lineas del log");
                for l in &inf.log {
                    println!("{l}");
                }
            }
            if !inf.shim.is_empty() {
                println!("== shim (ultimas rutas pedidas)");
                for l in &inf.shim {
                    println!("{l}");
                }
            }
            0
        }
        Some("puerto") => {
            println!("{}", puerto_del_entorno(&entorno));
            0
        }
        Some("supervisor") => {
            let Some(f) = pos.get(1) else {
                return crate::pc::uso("uso: recuperar-movil supervisor <FICHERO>");
            };
            let Ok(contenido) = std::fs::read_to_string(f) else {
                return crate::pc::error(&format!("no se puede leer {f}"));
            };
            let destino_backup = entorno.estado.join("99-megadaemon.sh.bak");
            match instalar_supervisor(
                &entorno.service_d,
                &destino_backup,
                "99-megadaemon.sh",
                &contenido,
            ) {
                Supervisor::Instalado => {
                    println!("supervisor actualizado en {}", entorno.service_d.join("99-megadaemon.sh").display());
                    0
                }
                Supervisor::YaActual => {
                    println!("el supervisor ya es el actual");
                    0
                }
                Supervisor::PrefijoIncorrecto => crate::pc::error(
                    "el supervisor no usa el prefijo persistente: no se instala",
                ),
                Supervisor::SinDescarga => crate::pc::error("no se pudo instalar el supervisor"),
            }
        }
        Some("limpiar-supervisor") => {
            let n = limpiar_backups_en_service_d(&entorno.service_d, "99-megadaemon.sh");
            println!("copias de supervisor borradas de service.d: {n}");
            0
        }
        _ => crate::pc::uso(
            "uso: recuperar-movil {diagnostico|puerto|supervisor FICHERO|limpiar-supervisor} [--entorno DIR]",
        ),
    }
}
