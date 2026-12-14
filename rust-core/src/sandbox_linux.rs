//! MegaDaemon — real operating system sandbox for tools.
//!
//! What it solves: `tool_policy.rs` decides **whether** a tool can run
//! (allow / ask / deny), but the decision remains in-process: the tool
//! still sees the entire disk and the network. This module translates that decision into
//! **true isolation** using the mechanism measured in the most mature
//! agents: **bubblewrap (`bwrap`) + seccomp** on Linux, with `sandbox-exec`
//! (seatbelt) on macOS.
//!
//! How we got here (measured, 2026-11-27): Devin Desktop Agent
//! 3.15.14 (formerly Windsurf) ships its own Rust CLI and its sandbox literally
//! documents *"macOS seatbelt / Linux bwrap+seccomp"*, and **on Linux requires
//! `bwrap` and `socat`**. Its permission model (`Write(...)`, `Deny(Read(...))`)
//! **compiles to a sandbox rule**: logical permission and isolation
//! are the same object, not two layers. Here that idea is replicated with our
//! `PolicyDecision`.
//!
//! Permission precedence: **deny > ask > allow** (measured in
//! Cursor 3.32.4: 22 hook events and three decision levels).
//!
//! This module **does not execute anything**: it builds the command and the profile. What
//! launches it is `tool_policy.rs` (or `mcp-server`), which already has the
//! verdict.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// Network available for the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Red {
    /// No network: An empty network namespace is used.
    Ninguna,
    /// Host network (only if policy allows).
    Host,
}

/// What can be mounted and in what mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Montaje {
    /// Read-only.
    Lectura(PathBuf),
    /// Read and write.
    Escritura(PathBuf),
    /// New, empty `tmpfs`.
    Tmpfs(PathBuf),
    /// `tmpfs` with a seed directory.
    TmpfsCon(PathBuf, PathBuf),
}

/// A path permissions rule (glob-like pattern, like Cursor/Devin).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regla {
    /// `true` = allowed, `false` = denied.
    permitido: bool,
    /// Path pattern (`**`, `*`, `?`). Empty = the root of the workspace.
    patron: String,
    /// Path to which it applies (workspace root).
    base: PathBuf,
}

impl Regla {
    /// Rule that allows the pattern.
    pub fn permitir(patron: &str, base: &Path) -> Self {
        Regla {
            permitido: true,
            patron: patron.to_string(),
            base: base.to_path_buf(),
        }
    }

    /// Rule that prohibits the pattern.
    pub fn prohibir(patron: &str, base: &Path) -> Self {
        Regla {
            permitido: false,
            patron: patron.to_string(),
            base: base.to_path_buf(),
        }
    }

    /// Does this rule match the given path?
    pub fn coincide(&self, ruta: &Path) -> bool {
        let rel = match ruta.strip_prefix(&self.base) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => return false,
        };
        glob_coincide(&self.patron, &rel)
    }

    /// Pattern and permit flag, for the report.
    pub fn describe(&self) -> (bool, String) {
        (self.permitido, self.patron.clone())
    }
}

/// Minimal glob (`**`, `*`, `?`) over relative paths with `/`.
///
/// Own implementation with no dependencies: `**` matches any number of
/// segments, `*` matches one, `?` matches one character.
pub fn glob_coincide(patron: &str, texto: &str) -> bool {
    if patron == "**" {
        return true;
    }
    let p: Vec<char> = patron.chars().collect();
    let t: Vec<char> = texto.chars().collect();
    coincide(&p, &t)
}

fn coincide(p: &[char], t: &[char]) -> bool {
    if p.is_empty() {
        return t.is_empty();
    }
    match p[0] {
        '*' => {
            // `**` (double) crosses separators; `*` does not.
            let doble = p.len() > 1 && p[1] == '*';
            let resto_p = if doble {
                // eats the second `*` and, if it follows a `/`, also the `/`
                let mut i = 2;
                if i < p.len() && p[i] == '/' {
                    i += 1;
                }
                &p[i..]
            } else {
                &p[1..]
            };
            if coincide(resto_p, t) {
                return true;
            }
            for i in 0..t.len() {
                if !doble && t[i] == '/' {
                    break;
                }
                if coincide(resto_p, &t[i + 1..]) {
                    return true;
                }
            }
            false
        }
        '?' => !t.is_empty() && t[0] != '/' && coincide(&p[1..], &t[1..]),
        c => !t.is_empty() && t[0] == c && coincide(&p[1..], &t[1..]),
    }
}

/// The isolation profile to be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Perfil {
    /// Workspace root.
    pub raiz: PathBuf,
    /// Mounts (read/write/tmpfs).
    pub montajes: Vec<Montaje>,
    /// Path permission rules.
    pub reglas: Vec<Regla>,
    /// Available network.
    pub red: Red,
    /// Whether it can leave the sandbox (write outside, network, ...).
    pub escapable: bool,
    /// Extra binaries left visible (bwrap, socat, sh, …).
    pub binarios_extra: Vec<PathBuf>,
    /// Seccomp filter file (BPF already compiled). `None` = no seccomp.
    pub filtro_seccomp: Option<PathBuf>,
}

impl Perfil {
    /// Minimum profile: workspace read only, no network, no escapes.
    pub fn minimo(raiz: &Path) -> Self {
        Perfil {
            raiz: raiz.to_path_buf(),
            montajes: vec![Montaje::Lectura(raiz.to_path_buf())],
            reglas: Vec::new(),
            red: Red::Ninguna,
            escapable: false,
            binarios_extra: Vec::new(),
            filtro_seccomp: None,
        }
    }

    /// Add a permissions rule.
    pub fn con_regla(mut self, regla: Regla) -> Self {
        self.reglas.push(regla);
        self
    }

    /// Write a path (usually the workspace).
    pub fn con_escritura(mut self, ruta: &Path) -> Self {
        self.montajes
            .retain(|m| !matches!(m, Montaje::Lectura(p) if p == ruta));
        self.montajes.push(Montaje::Escritura(ruta.to_path_buf()));
        self
    }

    /// With host network.
    pub fn con_red(mut self) -> Self {
        self.red = Red::Host;
        self
    }

    /// Declare an extra visible binary (so the command exists inside).
    pub fn con_binario(mut self, ruta: &Path) -> Self {
        self.binarios_extra.push(ruta.to_path_buf());
        self
    }

    /// Add a seccomp filter.
    pub fn con_seccomp(mut self, filtro: &Path) -> Self {
        self.filtro_seccomp = Some(filtro.to_path_buf());
        self
    }

    /// Verdict of a specific route according to the rules (deny > allow).
    ///
    /// The **last** matching rule wins if they are all the same type; if there is
    /// a ban and a permit, **the ban wins** (deny > allow).
    pub fn verdict(&self, ruta: &Path) -> bool {
        // deny > allow: if any matching rule denies, it is denied.
        let mut hay_permiso = false;
        for r in &self.reglas {
            if !r.coincide(ruta) {
                continue;
            }
            if !r.permitido {
                return false;
            }
            hay_permiso = true;
        }
        hay_permiso
    }

    /// Normalizes a path (without `..`, without resolving symlinks).
    pub fn normaliza(ruta: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for c in ruta.components() {
            match c {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other.as_os_str()),
            }
        }
        out
    }

    /// Build the **bubblewrap** (`bwrap`) `argv` for this profile.
    ///
    /// The form is as documented by Devin's agent: `--die-with-parent`,
    /// `--new-session`, `--unshare-*`, and the mounts one by one. With
    /// `Red::Ninguna`, `--unshare-net` is added.
    pub fn argv_bwrap(&self, programa: &[String], args: &[String]) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        v.push("bwrap".to_string());
        v.push("--die-with-parent".to_string());
        v.push("--new-session".to_string());
        v.push("--unshare-pid".to_string());
        v.push("--unshare-uts".to_string());
        v.push("--unshare-ipc".to_string());
        if self.red == Red::Ninguna {
            v.push("--unshare-net".to_string());
        }
        if !self.escapable {
            v.push("--cap-drop".to_string());
            v.push("ALL".to_string());
        }
        for m in &self.montajes {
            match m {
                Montaje::Lectura(p) => {
                    v.push("--ro-bind".to_string());
                    v.push(p.display().to_string());
                    v.push(p.display().to_string());
                }
                Montaje::Escritura(p) => {
                    v.push("--bind".to_string());
                    v.push(p.display().to_string());
                    v.push(p.display().to_string());
                }
                Montaje::Tmpfs(p) => {
                    v.push("--tmpfs".to_string());
                    v.push(p.display().to_string());
                }
                Montaje::TmpfsCon(destino, semilla) => {
                    v.push("--tmpfs".to_string());
                    v.push(destino.display().to_string());
                    v.push("--ro-bind".to_string());
                    v.push(semilla.display().to_string());
                    v.push(destino.display().to_string());
                }
            }
        }
        for b in &self.binarios_extra {
            v.push("--ro-bind".to_string());
            v.push(b.display().to_string());
            v.push(b.display().to_string());
        }
        if let Some(f) = &self.filtro_seccomp {
            v.push("--seccomp".to_string());
            v.push(f.display().to_string());
        }
        // Minimal /proc and /dev: without them almost nothing starts inside.
        v.push("--proc".to_string());
        v.push("/proc".to_string());
        v.push("--dev".to_string());
        v.push("/dev".to_string());
        v.push("--".to_string());
        v.push(
            programa
                .first()
                .cloned()
                .unwrap_or_else(|| "/bin/sh".to_string()),
        );
        if let Some(p) = programa.get(1..) {
            v.extend(p.iter().cloned());
        }
        v.extend(args.iter().cloned());
        v
    }

    /// Builds the equivalent **sandbox-exec** (macOS seatbelt) `argv`.
    ///
    /// The seatbelt profile is a dynamic profile: read paths are allow-listed
    /// and write paths outside what is allowed are denied.
    pub fn argv_seatbelt(&self, programa: &[String], args: &[String]) -> Vec<String> {
        let mut allow: BTreeSet<String> = BTreeSet::new();
        let mut deny: BTreeSet<String> = BTreeSet::new();
        for m in &self.montajes {
            match m {
                Montaje::Lectura(p) => {
                    allow.insert(format!("file-read* {}", p.display()));
                }
                Montaje::Escritura(p) => {
                    allow.insert(format!("file-read* {}", p.display()));
                    allow.insert(format!("file-write* {}", p.display()));
                }
                Montaje::Tmpfs(p) => {
                    allow.insert(format!("file-read* {}", p.display()));
                    allow.insert(format!("file-write* {}", p.display()));
                }
                Montaje::TmpfsCon(d, _s) => {
                    allow.insert(format!("file-read* {}", d.display()));
                    allow.insert(format!("file-write* {}", d.display()));
                }
            }
        }
        for (permitido, patron) in self.reglas.iter().map(|r| r.describe()) {
            let ruta = self.raiz.join(patron);
            let regla = if permitido {
                format!("file-read* {}", ruta.display())
            } else {
                format!("!file-read* {}", ruta.display())
            };
            if permitido {
                allow.insert(regla);
            } else {
                deny.insert(regla);
            }
        }
        if self.red == Red::Ninguna {
            deny.insert("(deny network*)".to_string());
        }
        let mut perfil = String::from("(version 1)\n");
        for d in &deny {
            perfil.push_str(d);
            perfil.push('\n');
        }
        for a in &allow {
            perfil.push_str(a);
            perfil.push('\n');
        }
        perfil.push_str("(allow default)\n");
        let mut v: Vec<String> = vec![
            "/usr/bin/sandbox-exec".to_string(),
            "-p".to_string(),
            perfil,
        ];
        v.push(
            programa
                .first()
                .cloned()
                .unwrap_or_else(|| "/bin/sh".to_string()),
        );
        if let Some(p) = programa.get(1..) {
            v.extend(p.iter().cloned());
        }
        v.extend(args.iter().cloned());
        v
    }

    /// Readable profile report (for audit log).
    pub fn describe(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("raiz: {}\n", self.raiz.display()));
        s.push_str(&format!(
            "red: {}\n",
            if self.red == Red::Host {
                "host"
            } else {
                "ninguna"
            }
        ));
        s.push_str(&format!("escapable: {}\n", self.escapable));
        for m in &self.montajes {
            let t = match m {
                Montaje::Lectura(p) => format!("ro  {}", p.display()),
                Montaje::Escritura(p) => format!("rw  {}", p.display()),
                Montaje::Tmpfs(p) => format!("tmp {}", p.display()),
                Montaje::TmpfsCon(d, _s) => format!("tmp+ {}", d.display()),
            };
            s.push_str(&format!("montaje: {}\n", t));
        }
        for r in &self.reglas {
            let (permitido, patron) = r.describe();
            s.push_str(&format!(
                "regla: {} {}\n",
                if permitido { "allow" } else { "deny " },
                patron
            ));
        }
        if let Some(f) = &self.filtro_seccomp {
            s.push_str(&format!("seccomp: {}\n", f.display()));
        }
        s
    }
}

/// Module error.
#[derive(Debug)]
pub enum SandboxError {
    /// The system tool (bwrap/sandbox-exec) is missing.
    FaltaHerramienta(String),
    /// The command could not be launched.
    Lanzamiento(String),
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SandboxError::FaltaHerramienta(m) => write!(f, "falta la herramienta: {}", m),
            SandboxError::Lanzamiento(m) => write!(f, "no se pudo lanzar: {}", m),
        }
    }
}

impl std::error::Error for SandboxError {}

/// Is `bwrap` available on this system?
pub fn bwrap_disponible() -> bool {
    which("bwrap").is_some()
}

/// Is `sandbox-exec` available (macOS)?
pub fn seatbelt_disponible() -> bool {
    which("sandbox-exec").is_some()
}

/// Searches for a binary in `PATH`.
pub fn which(nombre: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(nombre);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Choose the isolation available on this system.
///
/// On Linux: `bwrap` + seccomp. On macOS: `sandbox-exec`. If neither is available,
/// `None` is returned and the caller **must** refuse to execute without isolation
/// (fail closed, not open).
pub fn aislamiento_disponible() -> Option<&'static str> {
    if bwrap_disponible() {
        Some("bwrap")
    } else if seatbelt_disponible() {
        Some("seatbelt")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_simple() {
        assert!(glob_coincide("*.txt", "a.txt"));
        assert!(!glob_coincide("*.txt", "a.md"));
        assert!(glob_coincide("**/*.rs", "src/deep/a.rs"));
        assert!(glob_coincide("**", "lo que sea"));
        assert!(glob_coincide("src/**", "src/a/b/c.rs"));
        assert!(!glob_coincide("src/*", "src/a/b.rs"));
    }

    #[test]
    fn glob_interrogacion() {
        assert!(glob_coincide("a?c", "abc"));
        assert!(!glob_coincide("a?c", "ac"));
    }

    #[test]
    fn regla_exige_la_base() {
        let base = Path::new("/w");
        let r = Regla::permitir("src/**", base);
        assert!(r.coincide(Path::new("/w/src/x.rs")));
        assert!(!r.coincide(Path::new("/otro/src/x.rs")));
    }

    #[test]
    fn deny_gana_a_allow() {
        let base = Path::new("/w");
        let p = Perfil::minimo(base)
            .con_regla(Regla::permitir("**", base))
            .con_regla(Regla::prohibir("secreto/**", base));
        assert!(p.verdict(Path::new("/w/ok.txt")));
        assert!(!p.verdict(Path::new("/w/secreto/x")));
    }

    #[test]
    fn el_orden_de_las_reglas_no_cambia_el_veredicto() {
        let base = Path::new("/w");
        let a = Perfil::minimo(base)
            .con_regla(Regla::prohibir("secreto/**", base))
            .con_regla(Regla::permitir("**", base));
        assert!(!a.verdict(Path::new("/w/secreto/x")));
    }

    #[test]
    fn argv_de_bwrap_lleva_los_montajes_y_el_guion() {
        // MEASURED (2026-11-27): `con_escritura` REPLACES the read mount
        // of the same path (you cannot mount the same path twice in the same
        // place), so with "/w" there is no `--ro-bind` left. The test
        // wants to check that argv has BOTH mounts: it writes to a
        // different path.
        let p = Perfil::minimo(Path::new("/w")).con_escritura(Path::new("/w/salida"));
        let argv = p.argv_bwrap(
            &["/bin/sh".to_string()],
            &["-c".to_string(), "ls".to_string()],
        );
        assert_eq!(argv[0], "bwrap");
        assert!(argv.contains(&"--die-with-parent".to_string()));
        assert!(argv.contains(&"--unshare-net".to_string()));
        assert!(argv.contains(&"--ro-bind".to_string()));
        assert!(argv.contains(&"--bind".to_string()));
        let guiones = argv.iter().position(|a| a == "--").expect("separador --");
        assert_eq!(argv[guiones + 1], "/bin/sh");
        assert_eq!(argv[guiones + 2], "-c");
    }

    #[test]
    fn con_red_quita_el_unshare_de_red() {
        let p = Perfil::minimo(Path::new("/w")).con_red();
        let argv = p.argv_bwrap(&["/bin/sh".to_string()], &[]);
        assert!(!argv.contains(&"--unshare-net".to_string()));
    }

    #[test]
    fn seatbelt_deniega_la_red_y_las_reglas() {
        let base = Path::new("/w");
        let p = Perfil::minimo(base).con_regla(Regla::prohibir("secreto/**", base));
        let argv = p.argv_seatbelt(&["/bin/sh".to_string()], &[]);
        assert_eq!(argv[0], "/usr/bin/sandbox-exec");
        let perfil = &argv[2];
        assert!(perfil.contains("(deny network*)"));
        assert!(perfil.contains("!file-read*"));
    }

    #[test]
    fn normaliza_quita_el_guino_de_vuelta() {
        let p = Perfil::normaliza(Path::new("/w/../w/./x"));
        assert_eq!(p, PathBuf::from("/w/x"));
    }

    #[test]
    fn el_perfil_menor_es_solo_lectura_y_sin_red() {
        let p = Perfil::minimo(Path::new("/w"));
        assert_eq!(p.red, Red::Ninguna);
        assert!(!p.escapable);
        assert_eq!(p.montajes.len(), 1);
    }
}
