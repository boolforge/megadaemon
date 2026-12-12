//! The environment profile the agent LEARNS: what this device is and how
//! things were installed on it.
//!
//! MEASURED (2026-12-04, the boss): the agent has to be able to install what
//! it needs and to do it EFFICIENTLY.  Trying ten package managers on every
//! call is slow and noisy, so the profile is detected ONCE, persisted in
//! `<state>/agent_env.json` and enriched with every install that worked:
//! the next time the agent goes straight to the manager and the package
//! that already worked here.  That is the learning, applied to installs.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// The path of the learned profile.
fn ruta() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("agent_env.json")
}

static CACHE: Mutex<Option<Value>> = Mutex::new(None);

/// The package managers the agent knows, with their family.
///
/// The order is the order of preference when several exist: the system
/// manager first (it is the one that keeps the system coherent), then the
/// AUR helpers of Arch, then the language ecosystems.
pub const GESTORES: &[(&str, &str)] = &[
    ("pacman", "arch"),
    ("apt-get", "debian"),
    ("apk", "alpine"),
    ("dnf", "fedora"),
    ("yum", "rhel"),
    ("zypper", "suse"),
    ("emerge", "gentoo"),
    ("xbps-install", "void"),
    ("nix", "nix"),
    ("brew", "macos"),
    ("pkg", "termux"),
    ("yay", "aur"),
    ("paru", "aur"),
    ("pikaur", "aur"),
    ("trizen", "aur"),
    ("snap", "snap"),
    ("flatpak", "flatpak"),
    ("pip3", "python"),
    ("pip", "python"),
    ("pipx", "python"),
    ("uv", "python"),
    ("conda", "python"),
    ("npm", "node"),
    ("pnpm", "node"),
    ("yarn", "node"),
    ("bun", "node"),
    ("cargo", "rust"),
    ("rustup", "rust"),
    ("go", "go"),
    ("gem", "ruby"),
    ("composer", "php"),
];

/// Is this command on the PATH?
pub fn existe(cmd: &str) -> bool {
    std::process::Command::new("sh")
        .arg("-c")
        // MEASURED (2026-12-12, the audit): the command was interpolated raw in a
        // sh -c; today there is no caller, but it is a live sink for the next
        // one.  The repo quotes with crate::sync::shell_quote everywhere else.
        .arg(format!(
            "command -v {} >/dev/null 2>&1",
            crate::sync::shell_quote(cmd)
        ))
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// The version a command reports (its first line), or an empty string.
pub fn version(cmd: &str) -> String {
    let salida = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!(
            "{} --version 2>/dev/null | head -1",
            crate::sync::shell_quote(cmd)
        ))
        .output();
    match salida {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => String::new(),
    }
}

/// The distribution of this device (from `/etc/os-release`), or "unknown".
pub fn distribucion() -> String {
    let Ok(texto) = std::fs::read_to_string("/etc/os-release") else {
        return "unknown".to_string();
    };
    for linea in texto.lines() {
        if let Some(id) = linea.strip_prefix("ID=") {
            return id.trim().trim_matches('"').to_lowercase();
        }
    }
    "unknown".to_string()
}

/// The managers that really exist on this device, in order of preference.
pub fn gestores_disponibles() -> Vec<String> {
    GESTORES
        .iter()
        .filter(|(bin, _)| existe(bin))
        .map(|(bin, _)| bin.to_string())
        .collect()
}

/// The package that provides a command in a family (the name of the
/// package is NOT always the name of the command).
pub fn paquete_para(comando: &str, familia: &str) -> String {
    let c = comando.to_lowercase();
    let tabla: &[(&str, &str, &str)] = &[
        ("cargo", "arch", "rust"),
        ("cargo", "debian", "cargo"),
        ("rustc", "arch", "rust"),
        ("rustc", "debian", "rustc"),
        ("rustup", "arch", "rustup"),
        ("python", "arch", "python"),
        ("python", "debian", "python3"),
        ("python3", "arch", "python"),
        ("python3", "debian", "python3"),
        ("pip", "arch", "python-pip"),
        ("pip", "debian", "python3-pip"),
        ("pip3", "arch", "python-pip"),
        ("pip3", "debian", "python3-pip"),
        ("node", "arch", "nodejs"),
        ("node", "debian", "nodejs"),
        ("npm", "arch", "npm"),
        ("npm", "debian", "npm"),
        ("java", "arch", "jdk-openjdk"),
        ("java", "debian", "default-jre"),
        ("javac", "arch", "jdk-openjdk"),
        ("javac", "debian", "default-jdk"),
        ("ghidra", "arch", "ghidra"),
        ("radare2", "arch", "radare2"),
        ("r2", "arch", "radare2"),
        ("git", "arch", "git"),
        ("git", "debian", "git"),
        ("curl", "arch", "curl"),
        ("jq", "arch", "jq"),
        ("7z", "arch", "p7zip"),
        ("7z", "debian", "p7zip-full"),
        ("unzip", "arch", "unzip"),
        ("cmake", "arch", "cmake"),
        ("make", "arch", "make"),
        ("gcc", "arch", "gcc"),
        ("go", "arch", "go"),
        ("ruby", "arch", "ruby"),
        ("php", "arch", "php"),
        ("ffmpeg", "arch", "ffmpeg"),
        ("python3", "termux", "python"),
        ("node", "termux", "nodejs"),
    ];
    for (cmd, fam, paquete) in tabla {
        if *cmd == c && *fam == familia {
            return paquete.to_string();
        }
    }
    comando.to_string()
}

fn leer_fichero() -> Value {
    if let Ok(c) = CACHE.lock() {
        if let Some(v) = c.as_ref() {
            return v.clone();
        }
    }
    let v: Value = std::fs::read_to_string(ruta())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}));
    if let Ok(mut c) = CACHE.lock() {
        *c = Some(v.clone());
    }
    v
}

fn guardar(v: &Value) {
    let _ = std::fs::create_dir_all(crate::cockpit_server::state_dir());
    let _ = std::fs::write(ruta(), v.to_string());
    if let Ok(mut c) = CACHE.lock() {
        *c = Some(v.clone());
    }
}

/// The profile of this device: the detected environment plus what the agent
/// has LEARNED (the installs that worked).
pub fn perfil() -> Value {
    let mut v = leer_fichero();
    if !v.is_object() {
        v = json!({});
    }
    v["distribucion"] = json!(distribucion());
    v["gestores"] = json!(gestores_disponibles());
    if v.get("instalados").is_none() {
        v["instalados"] = json!({});
    }
    v
}

/// What the agent learned about how a command was installed here.
pub fn recordar(comando: &str) -> Option<Value> {
    let v = leer_fichero();
    v.get("instalados").and_then(|m| m.get(comando)).cloned()
}

/// Learns an install that WORKED: the next time it goes straight to it.
pub fn aprender(comando: &str, gestor: &str, paquete: &str, version: &str) {
    let mut v = leer_fichero();
    if !v.is_object() {
        v = json!({});
    }
    if v.get("instalados").is_none() {
        v["instalados"] = json!({});
    }
    v["instalados"][comando] = json!({
        "gestor": gestor,
        "paquete": paquete,
        "version": version,
        "ts": crate::webui::now_epoch(),
    });
    guardar(&v);
}

/// The whole learned profile (for the API and for the agent).
pub fn resumen() -> Value {
    let p = perfil();
    json!({
        "ok": true,
        "distribucion": p["distribucion"].clone(),
        "gestores": p["gestores"].clone(),
        "instalados": p["instalados"].clone(),
        "ruta": ruta().to_string_lossy(),
    })
}

// ========================================================================= //
// Installing: the learned mapping first, then the managers of this device
// (system, AUR helpers, language ecosystems) and the AUR by hand.
// ========================================================================= //

/// Am I root? (the system managers need it).
fn es_root() -> bool {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim() == "0")
        .unwrap_or(false)
}

/// The command that installs a package with a manager.
fn comando_instalar(gestor: &str, paquete: &str) -> Option<String> {
    let p = paquete;
    let base = match gestor {
        "pacman" => format!("pacman -S --noconfirm --needed {p}"),
        "yay" | "paru" | "pikaur" | "trizen" => format!("{gestor} -S --noconfirm --needed {p}"),
        "apt-get" => format!("apt-get install -y {p}"),
        "apk" => format!("apk add {p}"),
        "dnf" => format!("dnf install -y {p}"),
        "yum" => format!("yum install -y {p}"),
        "zypper" => format!("zypper install -y {p}"),
        "emerge" => format!("emerge {p}"),
        "xbps-install" => format!("xbps-install -y {p}"),
        "nix" => format!("nix profile install nixpkgs#{p}"),
        "brew" => format!("brew install {p}"),
        "pkg" => format!("pkg install -y {p}"),
        "snap" => format!("snap install {p}"),
        "flatpak" => format!("flatpak install -y {p}"),
        "pip3" | "pip" => format!("{gestor} install {p}"),
        "pipx" => format!("pipx install {p}"),
        "uv" => format!("uv tool install {p}"),
        "conda" => format!("conda install -y {p}"),
        "npm" => format!("npm install -g {p}"),
        "pnpm" => format!("pnpm add -g {p}"),
        "yarn" => format!("yarn global add {p}"),
        "bun" => format!("bun add -g {p}"),
        "cargo" => format!("cargo install {p}"),
        "rustup" => format!("rustup component add {p}"),
        "go" => format!("go install {p}@latest"),
        "gem" => format!("gem install {p}"),
        "composer" => format!("composer global require {p}"),
        _ => return None,
    };
    Some(base)
}

/// The command that SEARCHES a package with a manager.
fn comando_buscar(gestor: &str, paquete: &str) -> Option<String> {
    let p = paquete;
    // MEASURED (2026-12-04): the number of lines that the search of a
    // package manager showed was a constant; now the knobs decide.
    let paquetes = crate::effective_config::u64_de("agente.entorno_busqueda_paquetes", 20);
    let versiones = crate::effective_config::u64_de("agente.entorno_busqueda_versiones", 5);
    let npm = crate::effective_config::u64_de("agente.entorno_busqueda_npm", 3);
    let cargo_limite = crate::effective_config::u64_de("agente.entorno_busqueda_cargo_limite", 5);
    let cargo_cabecera =
        crate::effective_config::u64_de("agente.entorno_busqueda_cargo_cabecera", 10);
    Some(match gestor {
        "pacman" => format!("pacman -Ss {p} 2>&1 | head -{paquetes}"),
        "yay" | "paru" => format!("{gestor} -Ss {p} 2>&1 | head -{paquetes}"),
        "apt-get" => format!("apt-cache search {p} 2>&1 | head -{paquetes}"),
        "apk" => format!("apk search {p} 2>&1 | head -{paquetes}"),
        "dnf" | "yum" => format!("{gestor} search {p} 2>&1 | head -{paquetes}"),
        "zypper" => format!("zypper search {p} 2>&1 | head -{paquetes}"),
        "pip3" | "pip" => format!("{gestor} index versions {p} 2>&1 | head -{versiones}"),
        "npm" => format!("npm view {p} version 2>&1 | head -{npm}"),
        "cargo" => format!("cargo search {p} --limit {cargo_limite} 2>&1 | head -{cargo_cabecera}"),
        _ => return None,
    })
}

/// The AUR by hand, when there is no helper: clone + makepkg.
fn aur_a_mano(paquete: &str) -> String {
    format!(
        "set -e; d=$(mktemp -d); cd \"$d\"; git clone --depth 1 https://aur.archlinux.org/{}.git . && makepkg -si --noconfirm --needed",
        paquete
    )
}

/// With `sudo -n` when it is needed and it exists (never interactive: the
/// agent cannot answer a password prompt).
fn con_sudo(cmd: &str) -> String {
    if es_root() || !existe("sudo") {
        return cmd.to_string();
    }
    format!("sudo -n {cmd}")
}

/// Runs a command with a timeout and returns `(exit code, output)`.
fn ejecutar(cmd: &str, timeout_s: u64) -> (i32, String) {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let mut child = match Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return (-1, format!("could not spawn the shell: {}", e)),
    };
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let h1 = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut o) = out.take() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let h2 = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = err.take() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let deadline = Instant::now() + Duration::from_secs(timeout_s);
    let mut code = -1;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                code = status.code().unwrap_or(-1);
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    code = -2;
                    break;
                }
                // MEASURED (2026-12-04): the poll of the process was
                // every 50 ms; now the knob decides.
                let paso =
                    crate::effective_config::u64_de("agente.entorno_sondeo_paso_ms", 50).max(1);
                std::thread::sleep(Duration::from_millis(paso));
            }
            Err(_) => break,
        }
    }
    let a = h1.join().unwrap_or_default();
    let b = h2.join().unwrap_or_default();
    (code, format!("{}{}", a, b))
}

/// The tail of an output (the report stays readable).
fn cola(s: &str) -> String {
    // MEASURED (2026-12-04): the tail of the output was 600 characters;
    // now the knob decides.
    let max_caracteres =
        crate::effective_config::u64_de("agente.entorno_salida_cola_caracteres", 600) as usize;
    let total = s.chars().count();
    if total <= max_caracteres {
        return s.trim().to_string();
    }
    let desde = s
        .char_indices()
        .nth(total - max_caracteres)
        .map(|(i, _)| i)
        .unwrap_or(0);
    format!("...{}", s[desde..].trim())
}

/// The first package of a search output.
fn primer_paquete(salida: &str, gestor: &str) -> Option<String> {
    for linea in salida.lines() {
        let l = linea.trim();
        if l.is_empty() {
            continue;
        }
        let token = l.split_whitespace().next()?;
        let nombre = if gestor == "pacman" || gestor == "yay" || gestor == "paru" {
            token.rsplit('/').next().unwrap_or(token)
        } else {
            token
        };
        let limpio: String = nombre
            .chars()
            .filter(|c| c.is_alphanumeric() || "-_.+".contains(*c))
            .collect();
        // MEASURED (2026-12-04): the name of a package was accepted
        // between 2 and 60 characters; now the knobs decide.
        let minimo =
            crate::effective_config::u64_de("agente.entorno_paquete_nombre_min", 2) as usize;
        let maximo =
            crate::effective_config::u64_de("agente.entorno_paquete_nombre_max", 60) as usize;
        if limpio.len() >= minimo && limpio.len() <= maximo {
            return Some(limpio);
        }
    }
    None
}

/// Installs ONE command and LEARNS how it was done.
///
/// The order is the efficient one: what was learned first, then the managers
/// that really exist here (system, AUR helpers, language ecosystems) and, on
/// Arch without a helper, the AUR by hand (git + makepkg).  When a manager
/// does not know the package, its own search is used and the first hit is
/// tried.  Every attempt goes into the report.
pub fn instalar(comando: &str) -> Value {
    let limpio = comando.trim();
    if limpio.is_empty()
        || !limpio
            .chars()
            .all(|c| c.is_alphanumeric() || "-_.+".contains(c))
    {
        return json!({
            "comando": comando,
            "ok": false,
            "error": "the name must be a plain command (letters, digits, - _ . +)",
        });
    }
    if existe(limpio) {
        return json!({
            "comando": limpio,
            "ok": true,
            "estado": "ya_instalado",
            "version": version(limpio),
        });
    }
    let mut intentos: Vec<Value> = Vec::new();
    let mut candidatos: Vec<(String, String)> = Vec::new();
    // 1) What was LEARNED on this device.
    if let Some(a) = recordar(limpio) {
        if let (Some(g), Some(p)) = (a["gestor"].as_str(), a["paquete"].as_str()) {
            candidatos.push((g.to_string(), p.to_string()));
        }
    }
    // 2) The managers that really exist here, in order of preference.
    for (bin, familia) in GESTORES {
        if !existe(bin) {
            continue;
        }
        candidatos.push((bin.to_string(), paquete_para(limpio, familia)));
    }
    let mut instalado = false;
    let mut gestor_final = String::new();
    let mut paquete_final = String::new();
    for (gestor, paquete) in &candidatos {
        if !existe(gestor) {
            continue;
        }
        let Some(base) = comando_instalar(gestor, paquete) else {
            continue;
        };
        let cmd = con_sudo(&base);
        // MEASURED (2026-12-04): the timeout of the installation was a
        // constant; now the knob decides.
        let timeout_instalar =
            crate::effective_config::u64_de("agente.entorno_timeout_instalar_s", 900).max(1);
        let (code, salida) = ejecutar(&cmd, timeout_instalar);
        intentos.push(json!({
            "gestor": gestor,
            "paquete": paquete,
            "comando": cmd,
            "exit": code,
            "salida": cola(&salida),
        }));
        if code == 0 && existe(limpio) {
            instalado = true;
            gestor_final = gestor.clone();
            paquete_final = paquete.clone();
            break;
        }
        // The manager does not know that package: its own search, and the
        // first hit is tried.
        if let Some(buscar) = comando_buscar(gestor, paquete) {
            // MEASURED (2026-12-04): the timeout of the search was a
            // constant; now the knob decides.
            let timeout_busqueda =
                crate::effective_config::u64_de("agente.entorno_timeout_busqueda_s", 120).max(1);
            let (c2, s2) = ejecutar(&con_sudo(&buscar), timeout_busqueda);
            if c2 == 0 {
                if let Some(primer) = primer_paquete(&s2, gestor) {
                    if let Some(base2) = comando_instalar(gestor, &primer) {
                        let cmd2 = con_sudo(&base2);
                        let (c3, s3) = ejecutar(&cmd2, timeout_instalar);
                        intentos.push(json!({
                            "gestor": gestor,
                            "paquete": primer,
                            "comando": cmd2,
                            "exit": c3,
                            "salida": cola(&s3),
                            "origen": "busqueda",
                        }));
                        if c3 == 0 && existe(limpio) {
                            instalado = true;
                            gestor_final = gestor.clone();
                            paquete_final = primer;
                            break;
                        }
                    }
                }
            }
        }
    }
    // 3) Arch without an AUR helper: the AUR by hand.
    if !instalado
        && (distribucion() == "arch" || existe("pacman"))
        && existe("git")
        && existe("makepkg")
    {
        let paquete = paquete_para(limpio, "arch");
        let cmd = aur_a_mano(&paquete);
        // MEASURED (2026-12-04): the timeout of the AUR build was a
        // constant; now the knob decides.
        let timeout_aur =
            crate::effective_config::u64_de("agente.entorno_timeout_aur_s", 1800).max(1);
        let (code, salida) = ejecutar(&cmd, timeout_aur);
        intentos.push(json!({
            "gestor": "aur-makepkg",
            "paquete": paquete,
            "comando": cmd,
            "exit": code,
            "salida": cola(&salida),
        }));
        if code == 0 && existe(limpio) {
            instalado = true;
            gestor_final = "aur-makepkg".to_string();
            paquete_final = paquete;
        }
    }
    if instalado {
        let v = version(limpio);
        aprender(limpio, &gestor_final, &paquete_final, &v);
        json!({
            "comando": limpio,
            "ok": true,
            "estado": "instalado",
            "gestor": gestor_final,
            "paquete": paquete_final,
            "version": v,
            "intentos": intentos,
        })
    } else {
        let motivo = if intentos.is_empty() {
            "this device has NO package manager (none of pacman, apt-get, apk, dnf, yum, zypper, emerge, xbps-install, nix, brew, pkg, yay, paru, pip, npm, cargo, go, gem, composer)".to_string()
        } else {
            "every attempt failed: see the attempts for the exact output".to_string()
        };
        json!({
            "comando": limpio,
            "ok": false,
            "estado": "no_instalado",
            "motivo": motivo,
            "intentos": intentos,
        })
    }
}

/// Installs SEVERAL commands in one call (the efficient path for the agent).
pub fn instalar_varios(nombres: &[String]) -> Value {
    let mut resultados: Vec<Value> = Vec::new();
    let mut ok = 0usize;
    for n in nombres {
        let r = instalar(n);
        if r["ok"].as_bool().unwrap_or(false) {
            ok += 1;
        }
        resultados.push(r);
    }
    json!({
        "ok": ok == nombres.len(),
        "pedidos": nombres.len(),
        "resueltos": ok,
        "resultados": resultados,
        "perfil": resumen(),
    })
}
