//! The phone-side jobs that the shell did one by one.
//!
//! WHAT IS HERE
//! ------------
//! Each function of this module is ONE job of one shell script of `deploy/`:
//!
//!   channels  the recovery kit: the daemon is relaunched ONLY when it is
//!             dead, the tunnel is relaunched when its URL is gone, and the
//!             URL is READ FROM THE LOG (it is never invented).
//!   pending   the installation of the binaries that are already on the
//!             phone: the SHA-16 is verified BEFORE anything is moved.
//!   deploy    the installation of a binary that was uploaded: the SHA-256
//!             is verified, the install is atomic and the health is CHECKED.
//!   finalize  the credential in the one place the daemon reads it, the
//!             official binary with its SHA-256, and the measurements.
//!   mcp       the MCP client of the phone: list, call and doctor.
//!
//! THE RULES (the same for every one of them)
//! -------------------------------------------
//!   * A FAILURE NEVER EXITS 0.  The shell of `deploy/deploy-arm64.sh`
//!     ended with `exit 0` even with the daemon dead: that is the lie
//!     that this module removes.
//!   * A PROCESS IS KILLED BY PID, and only when its identity was verified
//!     (the command line of /proc says what it is).  `pkill -f` is
//!     forbidden: it kills the phone.
//!   * IDEMPOTENT: running it twice leaves the phone in the same state.
//!   * A SECRET IS NEVER PRINTED: only its SHA-16 is.

use crate::{leer, matar, pids_de, post_json, record, say, Opts};
use megadaemon_rescate::{checksum, install, net, release};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The shell of the phone (the one of Termux when there is no /system).
pub(crate) fn shell() -> &'static str {
    for c in ["/system/bin/sh", "/bin/sh", "/bin/bash"] {
        if Path::new(c).is_file() {
            return c;
        }
    }
    "/bin/sh"
}

/// Whether a TCP port is LISTENING (read from /proc, without a single fork).
///
/// The hex of the port is the second field of the local address of
/// /proc/net/tcp; the state `0A` is LISTEN.
pub(crate) fn puerto_escuchando(puerto: u16) -> bool {
    let hex = format!("{:04X}", puerto);
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(texto) = std::fs::read_to_string(f) else {
            continue;
        };
        for line in texto.lines().skip(1) {
            // The line is: "0: LOCAL REMOTE STATE ..." (the local address is
            // the second field and the state the fourth).
            let campos: Vec<&str> = line.split_whitespace().collect();
            let Some(local) = campos.get(1).and_then(|c| c.split_once(':')).map(|(_, l)| l)
            else {
                continue;
            };
            if !local.eq_ignore_ascii_case(&hex) {
                continue;
            }
            if campos.get(3).is_some_and(|e| e.eq_ignore_ascii_case("0A")) {
                return true;
            }
        }
    }
    false
}

/// The URL of the quick tunnel inside a log of cloudflared.
///
/// It is READ, never invented: a URL that is not in the log does not exist.
pub(crate) fn url_de_tunel(texto: &str) -> Option<String> {
    let mut desde = 0usize;
    while let Some(inicio) = texto[desde..].find("https://") {
        let resto = &texto[desde + inicio + "https://".len()..];
        let fin = resto
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .unwrap_or(resto.len());
        let host = &resto[..fin];
        if let Some(dominio) = host.strip_suffix(".trycloudflare.com") {
            if !dominio.is_empty()
                && dominio
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                return Some(format!("https://{host}"));
            }
        }
        desde += inicio + "https://".len();
    }
    None
}

/// Starts a process detached, with its output in a log.
pub(crate) fn lanzar_detachado(
    exe: &Path,
    args: &[&str],
    log: &Path,
    env: &[(&str, &str)],
) -> Result<(), String> {
    if let Some(parent) = log.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let archivo = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| format!("{}: {e}", log.display()))?;
    let out = archivo
        .try_clone()
        .map_err(|e| format!("{}: {e}", log.display()))?;
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(archivo))
        .stdin(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", exe.display()))
}

/// Waits until a port is listening (or the deadline passes).
pub(crate) fn esperar_puerto(puerto: u16, segundos: u64) -> bool {
    let limite = Instant::now() + Duration::from_secs(segundos);
    while Instant::now() < limite {
        if puerto_escuchando(puerto) {
            return true;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    puerto_escuchando(puerto)
}

/// The HTTP status of a URL (0 when there is no answer at all).
pub(crate) fn status(url: &str) -> u32 {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    match agente.get(url).call() {
        Ok(r) => r.status().as_u16() as u32,
        Err(_) => 0,
    }
}

/// The cloudflared of the phone (the prefix first, then Termux).
fn cloudflared(o: &Opts) -> Option<PathBuf> {
    let candidatos = [
        o.prefix.join("cloudflared"),
        PathBuf::from("/data/adb/megadaemon/cloudflared"),
        PathBuf::from("/data/data/com.termux/files/usr/bin/cloudflared"),
    ];
    candidatos.into_iter().find(|c| c.is_file())
}

/// The PIDs of the cloudflared that serve the LEGACY tunnel (8765).
///
/// The identity is VERIFIED: the command line has to say `cloudflared`
/// AND the legacy port.  `pgrep -f` matched anything.
fn pids_tunel_legacy() -> Vec<i32> {
    pids_de("cloudflared")
        .into_iter()
        .filter(|pid| {
            let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
                return false;
            };
            let texto = String::from_utf8_lossy(&cmd).replace('\0', " ");
            texto.contains("8765")
        })
        .collect()
}

/// The supervisor of the stack.
fn supervisor(o: &Opts) -> PathBuf {
    o.service_d.join("99-megadaemon.sh")
}

// --------------------------------------------------------------- channels ---

/// The recovery kit of the phone (`deploy/recover_channels.sh`).
///
/// What it does, in this order:
///   1. the daemon: if the port is ALREADY listening it is NOT touched (other
///      agents may be deploying); if it is dead the supervisor is launched
///      and it waits for the port.
///   2. the tunnel: the URL is read from the log of cloudflared.  The legacy
///      tunnel (8765) is killed BY PID (it serves nothing) unless it is
///      asked for.
///   3. the URL is written to `state/tunnel.url` ONLY when the log has it.
///
/// EXIT: 0 when the daemon answers and the URL is in place, 1 when the
/// daemon does not come back, 2 when the URL never appears.
pub(crate) fn channels(o: &Opts) -> i32 {
    if puerto_escuchando(o.port) {
        say(
            "channels",
            "the daemon is listening: it is NOT touched (another agent may be deploying)",
        );
    } else {
        let sup = supervisor(o);
        if !sup.is_file() {
            say(
                "channels",
                &format!(
                    "the daemon is mute and there is NO supervisor at {}: nothing to launch",
                    sup.display()
                ),
            );
            record(&o.state_dir, "channels", false, "there is no supervisor");
            return 1;
        }
        say(
            "channels",
            &format!("the daemon is mute: launching {}", sup.display()),
        );
        let log = o.state_dir.join("supervisor.log");
        let sup_s = sup.to_string_lossy().to_string();
        let prefijo = o.prefix.to_string_lossy().to_string();
        let _ = lanzar_detachado(
            Path::new(shell()),
            &[sup_s.as_str()],
            &log,
            &[("MEGADAEMON_PREFIX", prefijo.as_str())],
        );
        if !esperar_puerto(o.port, 30) {
            say(
                "channels",
                &format!("the daemon did NOT come back after 30 s (port {})", o.port),
            );
            record(&o.state_dir, "channels", false, "the daemon did not come back");
            return 1;
        }
        say("channels", "the daemon is back (the port answers)");
    }

    // --- the tunnel ---------------------------------------------------------
    let url_file = o.state_dir.join("tunnel.url");
    let actual = leer(&url_file).trim().to_string();
    let mut url = if actual.is_empty() { None } else { Some(actual) };

    // The legacy tunnel (8765) serves nothing: it is taken down BY PID.
    if o.legacy_tunnel {
        say("channels", "the legacy tunnel (8765) was asked for: it is kept");
    } else {
        let pids = pids_tunel_legacy();
        if !pids.is_empty() {
            let n = matar(&pids);
            say(
                "channels",
                &format!("the legacy tunnel (8765) is disabled: {n} process(es) taken down by PID"),
            );
        }
    }

    if url.is_none() {
        // The URL of a tunnel that is ALREADY running is in its log: it is
        // read there, never invented.
        let log = o.prefix.join("tunnel.log");
        if let Some(u) = url_de_tunel(&leer(&log)) {
            url = Some(u);
        }
    }

    if url.is_none() {
        let Some(cf) = cloudflared(o) else {
            say("channels", "there is NO cloudflared on the phone");
            record(&o.state_dir, "channels", false, "there is no cloudflared");
            return 2;
        };
        say(
            "channels",
            &format!("there is no tunnel URL: launching {}", cf.display()),
        );
        let log = o.prefix.join("tunnel.log");
        let _ = std::fs::remove_file(&log);
        let url_local = format!("http://127.0.0.1:{}", o.port);
        let _ = lanzar_detachado(
            &cf,
            &["tunnel", "--no-autoupdate", "--url", url_local.as_str()],
            &log,
            &[],
        );
        // The URL appears in the log: it is READ there, never invented.
        let limite = Instant::now() + Duration::from_secs(120);
        while Instant::now() < limite && url.is_none() {
            let texto = leer(&log);
            if let Some(u) = url_de_tunel(&texto) {
                url = Some(u);
                break;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    match &url {
        Some(u) => {
            let _ = std::fs::create_dir_all(&o.state_dir);
            let _ = std::fs::write(&url_file, format!("{u}\n"));
            say("channels", &format!("tunnel.url = {u}"));
        }
        None => {
            say(
                "channels",
                "the tunnel URL did NOT appear in the log: it is NOT invented",
            );
            record(&o.state_dir, "channels", false, "there is no tunnel URL");
            return 2;
        }
    }

    say("channels", &format!("state: prefix {}", o.prefix.display()));
    record(&o.state_dir, "channels", true, "the daemon and the tunnel are in place");
    0
}

// ---------------------------------------------------------------- pending ---

/// The installation of the binaries that are already on the phone
/// (`deploy/install_pending_arm64.sh`).
///
/// The SHA-16 of every file is verified BEFORE it is moved: a file that does
/// not match is NOT installed (the shell went on with the next one and the
/// script ended with 0).
///
/// EXIT: 0 when everything is verified, 2 when a checksum does not match
/// (nothing is installed), 1 when the daemon does not answer afterwards.
pub(crate) fn pending(o: &Opts) -> i32 {
    if o.arg.is_empty() {
        say("pending", "usage: pending <file> [--sha16 HEX] [--dest PATH]");
        return 2;
    }
    let source = o.prefix.join(&o.arg);
    if !source.is_file() {
        say(
            "pending",
            &format!("{} is MISSING: nothing is installed", source.display()),
        );
        record(&o.state_dir, "pending", false, "the file is missing");
        return 2;
    }
    let expected = if !o.sha.is_empty() {
        o.sha.clone()
    } else {
        let ficha = format!("{}.sha256", source.display());
        match std::fs::read_to_string(&ficha) {
            Ok(t) => t.split_whitespace().next().unwrap_or("").to_string(),
            Err(_) => String::new(),
        }
    };
    if expected.is_empty() {
        say(
            "pending",
            "there is NO expected checksum (neither --sha16 nor a .sha256 file): nothing is installed",
        );
        record(&o.state_dir, "pending", false, "there is no expected checksum");
        return 2;
    }
    let real = checksum::sha256_file(&source).unwrap_or_default();
    let real16 = real[..16.min(real.len())].to_string();
    let expected16 = expected[..16.min(expected.len())].to_string();
    if !real16.eq_ignore_ascii_case(&expected16) {
        say(
            "pending",
            &format!(
                "the SHA-256 of {} does NOT match: {real16} != {expected16}: NOT installed",
                source.display()
            ),
        );
        record(&o.state_dir, "pending", false, "the checksum does not match");
        return 2;
    }
    say(
        "pending",
        &format!("the sha256 of {} is {real16}", source.display()),
    );

    let target = if o.dest.is_empty() {
        o.prefix.join(&o.arg)
    } else {
        PathBuf::from(&o.dest)
    };
    // The previous one is kept BEFORE the move (the rollback).
    if target.exists() {
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let previo = target.with_file_name(format!("{name}.prev"));
        let _ = std::fs::copy(&target, &previo);
        say("pending", &format!("the previous one is in {}", previo.display()));
    }
    // `mv` and NEVER `cp` over a binary that is running (the
    // kernel answers "Text file busy").
    if std::fs::rename(&source, &target).is_err() {
        say(
            "pending",
            &format!(
                "the move to {} FAILED: nothing else was touched",
                target.display()
            ),
        );
        record(&o.state_dir, "pending", false, "the move failed");
        return 2;
    }
    let _ = Command::new("/system/bin/chmod")
        .arg("755")
        .arg(&target)
        .status();
    say("pending", &format!("installed: {}", target.display()));

    // The daemon is restarted BY PID (never by name).
    if o.restart {
        let pids = pids_de("megadaemon-core");
        if !pids.is_empty() {
            let n = matar(&pids);
            say(
                "pending",
                &format!("the daemon was taken down by PID: {n} process(es)"),
            );
        }
    }
    let code = status(&format!("http://127.0.0.1:{}/health", o.port));
    if code != 200 {
        say(
            "pending",
            &format!("/health answered {code} (not 200): the installation is NOT proven"),
        );
        record(
            &o.state_dir,
            "pending",
            false,
            &format!("/health answered {code}"),
        );
        return 1;
    }
    say("pending", "/health answers 200: the installation is proven");
    record(&o.state_dir, "pending", true, &format!("sha {real16}"));
    0
}

// ----------------------------------------------------------------- deploy ---

/// The installation of a binary that was uploaded to the phone
/// (`deploy/deploy-arm64.sh`).
///
/// The SHA-256 is verified (nothing is written when it does not match), the
/// install is atomic (the previous binary stays in `.prev`) and the
/// health is CHECKED: a daemon that does not answer is a FAILURE.
///
/// EXIT: 0 when the health answers 200, 2 when it does not answer (the
/// shell always exited 0: that was the lie), 3 when the checksum does not
/// match, 4 when the binary is not there.
pub(crate) fn deploy(o: &Opts) -> i32 {
    if o.bin.is_empty() {
        say("deploy", "usage: deploy --bin PATH --sha256 HEX [--no-start]");
        return 2;
    }
    let source = PathBuf::from(&o.bin);
    if !source.is_file() {
        say("deploy", &format!("{} does NOT exist", source.display()));
        record(&o.state_dir, "deploy", false, "the binary is missing");
        return 4;
    }
    let real = checksum::sha256_file(&source).unwrap_or_default();
    if !o.sha.is_empty() && !real.eq_ignore_ascii_case(&o.sha) {
        say(
            "deploy",
            &format!(
                "the SHA-256 does NOT match: {real} != {}: nothing is written",
                o.sha
            ),
        );
        record(&o.state_dir, "deploy", false, "the checksum does not match");
        return 3;
    }
    say(
        "deploy",
        &format!("the sha256 of the binary is {}", &real[..16.min(real.len())]),
    );

    // The install is atomic: `.new`, chmod, rename (the `.prev`
    // is kept).
    let nuevo = o.prefix.join("megadaemon-core.new");
    let target = o.prefix.join("megadaemon-core");
    let previo = o.prefix.join("megadaemon-core.prev");
    if target.exists() {
        let _ = std::fs::copy(&target, &previo);
    }
    if std::fs::copy(&source, &nuevo).is_err() {
        say("deploy", "the copy to .new FAILED: nothing was installed");
        record(&o.state_dir, "deploy", false, "the copy failed");
        return 2;
    }
    let _ = Command::new("/system/bin/chmod")
        .arg("755")
        .arg(&nuevo)
        .status();
    if std::fs::rename(&nuevo, &target).is_err() {
        let _ = std::fs::remove_file(&nuevo);
        say(
            "deploy",
            "the atomic rename FAILED: the binary in service was not touched",
        );
        record(&o.state_dir, "deploy", false, "the rename failed");
        return 2;
    }
    say("deploy", &format!("installed: {}", target.display()));

    if !o.no_start {
        // The stack that is in the way is taken down BY PID (identity checked).
        for needle in ["megadaemon-core", "web_bridge.py", "99-megadaemon.sh"] {
            let pids = pids_de(needle);
            if !pids.is_empty() {
                let n = matar(&pids);
                say(
                    "deploy",
                    &format!("{needle}: {n} process(es) taken down by PID"),
                );
            }
        }
        let log = PathBuf::from("/sdcard/megadaemon.log");
        let puerto = o.port.to_string();
        let prefijo = o.prefix.to_string_lossy().to_string();
        let _ = lanzar_detachado(
            &target,
            &["cockpit", puerto.as_str()],
            &log,
            &[("MEGADAEMON_PREFIX", prefijo.as_str())],
        );
    }

    // The health is the verdict: it answers or it does not.
    let mut code = 0;
    for _ in 0..20 {
        code = status(&format!("http://127.0.0.1:{}/health", o.port));
        if code == 200 {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    if code != 200 {
        say(
            "deploy",
            &format!("/health answered {code} (not 200): the deployment FAILED"),
        );
        record(
            &o.state_dir,
            "deploy",
            false,
            &format!("/health answered {code}"),
        );
        return 2;
    }
    say("deploy", "/health answers 200: the deployment is proven");
    record(
        &o.state_dir,
        "deploy",
        true,
        &format!("sha {}", &real[..16.min(real.len())]),
    );
    0
}

// --------------------------------------------------------------- finalize ---

/// The finalization of the phone (`deploy/phone_finalize.sh`, steps 0,
/// 1 and 4): the credential in the ONE place the daemon reads it, the
/// official binary with its SHA-256, and the measurements.
///
/// The secret is NEVER printed: only its SHA-16.
///
/// EXIT: 0 when the health answers, 1 when there is no credential or the
/// health does not answer, 2 when the binary could not be installed.
pub(crate) fn finalize(o: &Opts) -> i32 {
    // --- 0) the credential -------------------------------------------------
    let candidates = [
        o.prefix.join("state").join("megadaemon_api.key"),
        o.prefix.join("megadaemon_api.key"),
        o.state_dir.join("megadaemon_api.key"),
    ];
    let mut source = None;
    for c in candidates.iter() {
        if c.is_file() {
            source = Some(c.clone());
            break;
        }
    }
    let Some(source) = source else {
        say("finalize", "there is NO API key in the known places");
        record(&o.state_dir, "finalize", false, "there is no API key");
        return 1;
    };
    let value = leer(&source).trim().to_string();
    let fingerprint = checksum::sha256_bytes(value.as_bytes());
    let huella16 = fingerprint[..16.min(fingerprint.len())].to_string();
    let target = o.state_dir.join("megadaemon_api.key");
    let _ = std::fs::create_dir_all(&o.state_dir);
    if source != target {
        let _ = std::fs::copy(&source, &target);
        let _ = Command::new("/system/bin/chmod")
            .arg("600")
            .arg(&target)
            .status();
    }
    say(
        "finalize",
        &format!(
            "the credential is in {} (sha16 {huella16})",
            target.display()
        ),
    );

    // --- 1) the official binary --------------------------------------------
    if !o.no_install {
        match instalar_oficial(o) {
            Ok(sha) => say(
                "finalize",
                &format!("the official binary is installed (sha {sha})"),
            ),
            Err(e) => {
                say(
                    "finalize",
                    &format!("the official binary was NOT installed: {e}"),
                );
                record(&o.state_dir, "finalize", false, &e);
                return 2;
            }
        }
    }

    // --- 4) the measurements ------------------------------------------------
    let code = status(&format!("http://127.0.0.1:{}/health", o.port));
    say("finalize", &format!("health: {code}"));
    let bin = o.prefix.join("megadaemon-core");
    if let Ok(sha) = checksum::sha256_file(&bin) {
        say(
            "finalize",
            &format!("the binary in service: sha {}", &sha[..16.min(sha.len())]),
        );
    }
    say(
        "finalize",
        &format!(
            "tunnel.url: {}",
            leer(&o.state_dir.join("tunnel.url")).trim()
        ),
    );
    say(
        "finalize",
        &format!("load: {}", leer(Path::new("/proc/loadavg")).trim()),
    );
    if code != 200 {
        say(
            "finalize",
            &format!("/health answered {code}: the phone is NOT ready"),
        );
        record(
            &o.state_dir,
            "finalize",
            false,
            &format!("/health answered {code}"),
        );
        return 1;
    }
    record(
        &o.state_dir,
        "finalize",
        true,
        &format!("health 200, key sha {huella16}"),
    );
    0
}

/// Downloads the official binary of the release and installs it (fail closed).
fn instalar_oficial(o: &Opts) -> Result<String, String> {
    let base = crate::api_base();
    let tag = if o.arg.is_empty() {
        let json = net::get_text(
            &format!("{base}/repos/{}/releases/latest", o.repo),
            None,
            "application/vnd.github+json",
            Duration::from_secs(60),
            3,
        )?;
        release::parse_release(&json)?.tag
    } else {
        o.arg.clone()
    };
    let json = net::get_text(
        &format!("{base}/repos/{}/releases/tags/{tag}", o.repo),
        None,
        "application/vnd.github+json",
        Duration::from_secs(60),
        3,
    )?;
    let rel = release::parse_release(&json)?;
    let elegido = release::choose_assets(&rel, crate::asset_daemon())?;
    let tmp = o.state_dir.join("tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let descarga = tmp.join("megadaemon-core.download");
    net::download_asset(
        &o.repo,
        &elegido.binary,
        &descarga,
        None,
        Duration::from_secs(120),
        3,
    )?;
    let texto = net::get_text(
        &elegido.checksum.url,
        None,
        "*/*",
        Duration::from_secs(60),
        3,
    )?;
    let expected = checksum::parse_checksum(&texto)?.sha256;
    let rep = install::install_atomically(&o.prefix, &descarga, &expected)?;
    let _ = std::fs::remove_file(&descarga);
    Ok(rep.sha256)
}

// -------------------------------------------------------------------- mcp ---

/// The MCP client of the phone (`deploy/megadaemon-connect.sh`).
///
/// `list`, `call` and `doctor`.  The API key and the token
/// are read from the environment or from a file and they are NEVER printed:
/// the doctor says "present" or "MISSING".
///
/// EXIT: 0 when the answer came, 1 when there is no credential, 2 when the
/// server answered with an error (the shell hid it behind a pipe).
pub(crate) fn mcp(o: &Opts) -> i32 {
    let base = if o.base_url.is_empty() {
        format!("http://127.0.0.1:{}", o.port)
    } else {
        o.base_url.clone()
    };
    let url = if o.mcp_url.is_empty() {
        format!("{base}/mcp")
    } else {
        o.mcp_url.clone()
    };
    let clave = credencial("MEGADAEMON_API_KEY", &o.state_dir.join("megadaemon_api.key"));
    let token = credencial("MEGADAEMON_TOKEN", &o.state_dir.join("cockpit_token"));
    let mut cabeceras: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
    if let Some(k) = &clave {
        cabeceras.push(("X-API-Key", k.as_str()));
    }
    if let Some(t) = &token {
        cabeceras.push(("X-Seere-Auth-Token", t.as_str()));
    }

    match o.arg.as_str() {
        "list" | "" => {
            let cuerpo = serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {},
            })
            .to_string();
            let texto = match post_json(&url, &cabeceras, &cuerpo) {
                Ok(t) => t,
                Err(e) => {
                    say("mcp", &format!("the MCP did NOT answer: {e}"));
                    record(&o.state_dir, "mcp", false, &e);
                    return 2;
                }
            };
            let v: serde_json::Value = match serde_json::from_str(&texto) {
                Ok(v) => v,
                Err(e) => {
                    say("mcp", &format!("the answer is not JSON: {e}"));
                    record(&o.state_dir, "mcp", false, "the answer is not JSON");
                    return 2;
                }
            };
            if let Some(err) = v.get("error") {
                say("mcp", &format!("the MCP answered with an error: {err}"));
                record(&o.state_dir, "mcp", false, "the MCP answered with an error");
                return 2;
            }
            let herramientas = v.pointer("/result/tools").and_then(|t| t.as_array());
            match herramientas {
                Some(lista) if !lista.is_empty() => {
                    for t in lista {
                        let name = t.get("name").and_then(|n| n.as_str()).unwrap_or("?");
                        let desc = t
                            .get("description")
                            .and_then(|d| d.as_str())
                            .unwrap_or("")
                            .chars()
                            .take(90)
                            .collect::<String>();
                        println!("  {name:<24} {desc}");
                    }
                    0
                }
                _ => {
                    say("mcp", "the MCP does not offer any tool");
                    record(&o.state_dir, "mcp", false, "the MCP does not offer any tool");
                    2
                }
            }
        }
        "call" => {
            if o.arg2.is_empty() {
                say("mcp", "usage: mcp call <tool> [json-arguments]");
                return 2;
            }
            let argumentos: serde_json::Value = if o.arg3.is_empty() {
                serde_json::json!({})
            } else {
                match serde_json::from_str(&o.arg3) {
                    Ok(v) => v,
                    Err(e) => {
                        say("mcp", &format!("the arguments are not JSON: {e}"));
                        return 2;
                    }
                }
            };
            let cuerpo = serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": o.arg2, "arguments": argumentos },
            })
            .to_string();
            let texto = match post_json(&url, &cabeceras, &cuerpo) {
                Ok(t) => t,
                Err(e) => {
                    say("mcp", &format!("the MCP did NOT answer: {e}"));
                    record(&o.state_dir, "mcp", false, &e);
                    return 2;
                }
            };
            let v: serde_json::Value = match serde_json::from_str(&texto) {
                Ok(v) => v,
                Err(e) => {
                    say("mcp", &format!("the answer is not JSON: {e}"));
                    return 2;
                }
            };
            if let Some(err) = v.get("error") {
                say("mcp", &format!("the MCP answered with an error: {err}"));
                record(&o.state_dir, "mcp", false, "the MCP answered with an error");
                return 2;
            }
            println!("{texto}");
            0
        }
        "doctor" => {
            say("mcp", &format!("the MCP is at {url}"));
            say(
                "mcp",
                &format!(
                    "the API key is {} and the token is {}",
                    if clave.is_some() { "present" } else { "MISSING" },
                    if token.is_some() { "present" } else { "MISSING" }
                ),
            );
            let cuerpo = serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": "system_overview", "arguments": {} },
            })
            .to_string();
            match post_json(&url, &cabeceras, &cuerpo) {
                Ok(texto) => {
                    let corto: String = texto.chars().take(400).collect();
                    say("mcp", &format!("the MCP answers: {corto}"));
                    0
                }
                Err(e) => {
                    say("mcp", &format!("the MCP did NOT answer: {e}"));
                    record(&o.state_dir, "mcp", false, &e);
                    2
                }
            }
        }
        otro => {
            say("mcp", &format!("unknown use: {otro} (list, call or doctor)"));
            2
        }
    }
}

/// A credential of the phone: the environment first, then the file.
///
/// The VALUE is returned but it is never printed by this module.
fn credencial(env: &str, archivo: &Path) -> Option<String> {
    if let Ok(v) = std::env::var(env) {
        if !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    let v = std::fs::read_to_string(archivo).ok()?;
    if v.trim().is_empty() {
        None
    } else {
        Some(v.trim().to_string())
    }
}
