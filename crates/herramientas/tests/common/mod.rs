//! The DIFFERENTIAL harness of the native twins of the scripts of `deploy/`.
//!
//! WHAT IT PROVES
//! ---------------
//! A native twin of a shell script only counts when a test proves that it
//! BEHAVES like the original: the same arguments, the same stdout, the same
//! stderr, the same exit code and the same files written, byte by byte.
//! A test that only proves the happy path is a broken test, so every script
//! gets at least three scenarios: the happy path, a failure path and a
//! hostile path.
//!
//! THE SANDBOX
//! -----------
//! Both sides run in the SAME sandbox (the same absolute paths, so the bytes
//! that mention a path are comparable), one after the other, with the
//! sandbox rebuilt in between:
//!
//!   * a fake PATH: the stubs of the programs that the script runs come
//!     FIRST, so the script never touches the network nor the real tools,
//!   * a fake HOME and a fake TMPDIR,
//!   * a fixed environment (LANG, LC_ALL and TZ are fixed: the locale and
//!     the clock cannot make the two sides differ),
//!   * a fake repository: the script is copied into `deploy/` of the
//!     sandbox, so its `dirname/..` is the sandbox and NOT the real tree
//!     (the real tree is never written by a test).
//!
//! The environment of the run is the SAME for the two sides: the harness
//! builds it once and hands it to both.
//!
//! ZERO dependencies: the crate of the tools has to build offline, in
//! seconds, in a job with no registry cache.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static SEQ: AtomicU64 = AtomicU64::new(1);

/// The seconds that one side may take (a script that waits for ever is a
/// script that does not pass).
pub const LIMITE_DE_SEGUNDOS: u64 = 60;

/// A stub of the fake PATH: the program that the script runs is FAKE.
pub struct Stub {
    /// The name of the program (the file of the fake PATH).
    pub nombre: &'static str,
    /// The body of the stub (a shell script).
    pub cuerpo: &'static str,
}

/// One scenario: the same fake inputs for the two sides.
pub struct Escenario {
    /// The name of the scenario (it goes to the verdict).
    pub nombre: String,
    /// The arguments of the script.
    pub args: Vec<String>,
    /// The environment of the run (the same for the two sides).
    pub env: Vec<(String, String)>,
    /// The stubs of the fake PATH.
    pub stubs: Vec<Stub>,
    /// The files that the sandbox starts with (relative to the sandbox).
    pub ficheros: Vec<(String, String)>,
    /// The directories that the sandbox starts with (relative).
    pub dirs: Vec<String>,
    /// The files of the sandbox that can be run (the mode 0755).
    pub ejecutables: Vec<String>,
    /// The seconds that one side may take (the default is the limit of the
    /// harness; the daemons need less).
    pub limite: u64,
}

impl Escenario {
    /// A scenario with nothing else.
    pub fn nuevo(nombre: &str) -> Self {
        Escenario {
            nombre: nombre.to_string(),
            args: Vec::new(),
            env: Vec::new(),
            stubs: Vec::new(),
            ficheros: Vec::new(),
            dirs: Vec::new(),
            ejecutables: Vec::new(),
            limite: LIMITE_DE_SEGUNDOS,
        }
    }

    /// One argument.
    pub fn arg(mut self, valor: &str) -> Self {
        self.args.push(valor.to_string());
        self
    }

    /// One variable of the environment.
    pub fn env(mut self, clave: &str, valor: &str) -> Self {
        self.env.push((clave.to_string(), valor.to_string()));
        self
    }

    /// One stub of the fake PATH.
    pub fn stub(mut self, nombre: &'static str, cuerpo: &'static str) -> Self {
        self.stubs.push(Stub { nombre, cuerpo });
        self
    }

    /// One file of the sandbox.
    pub fn fichero(mut self, ruta: &str, contenido: &str) -> Self {
        self.ficheros.push((ruta.to_string(), contenido.to_string()));
        self
    }

    /// One directory of the sandbox.
    pub fn dir(mut self, ruta: &str) -> Self {
        self.dirs.push(ruta.to_string());
        self
    }

    /// One file of the sandbox that can be run (the mode 0755).
    pub fn fichero_exec(mut self, ruta: &str, contenido: &str) -> Self {
        self.ficheros.push((ruta.to_string(), contenido.to_string()));
        self.ejecutables.push(ruta.to_string());
        self
    }

    /// The seconds that one side may take.
    pub fn limite(mut self, segundos: u64) -> Self {
        self.limite = segundos;
        self
    }
}

/// The script under test and the native twin that replaces it.
pub struct Guion {
    /// The path of the original, relative to the root of the repository.
    pub ruta: String,
    /// The name of the native binary (in `crates/herramientas`).
    pub nativo: String,
    /// The arguments that the native twin needs BEFORE the ones of the
    /// script (the subcommand of the daemon: `antigravity run`, ...).
    pub args_nativo: Vec<String>,
}

impl Guion {
    /// A pair (the original, the native twin).
    pub fn nuevo(ruta: &str, nativo: &str) -> Self {
        Guion {
            ruta: ruta.to_string(),
            nativo: nativo.to_string(),
            args_nativo: Vec::new(),
        }
    }

    /// A pair with the arguments of the subcommand of the native twin.
    pub fn con_subcomando(ruta: &str, nativo: &str, args: &[&str]) -> Self {
        Guion {
            ruta: ruta.to_string(),
            nativo: nativo.to_string(),
            args_nativo: args.iter().map(|a| a.to_string()).collect(),
        }
    }
}

/// What one side produced.
#[derive(Clone, Default)]
struct Lado {
    /// The exit code.
    code: i32,
    /// The bytes of stdout.
    stdout: Vec<u8>,
    /// The bytes of stderr.
    stderr: Vec<u8>,
    /// The files that the sandbox ended with (relative path -> bytes).
    arbol: BTreeMap<String, Vec<u8>>,
    /// Whether the run had to be killed.
    timeout: bool,
}

/// The verdict of one comparison.
pub struct Veredicto {
    /// The original.
    pub guion: String,
    /// The native twin.
    pub nativo: String,
    /// The scenario.
    pub escenario: String,
    /// Whether the two sides are byte for byte the same.
    pub igual: bool,
    /// The first difference (empty when there is none).
    pub diferencia: String,
}

impl Veredicto {
    /// The line of the verdict (it goes to the log and to the report).
    pub fn linea(&self) -> String {
        if self.igual {
            format!(
                "OK   {} vs {} [{}]: identical (stdout, stderr, exit code and files)",
                self.guion, self.nativo, self.escenario
            )
        } else {
            format!(
                "FAIL {} vs {} [{}]: {}",
                self.guion, self.nativo, self.escenario, self.diferencia
            )
        }
    }
}

/// The root of the repository (the parent of the crate).
pub fn raiz_repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The binary of a native twin (the name of the environment variable that
/// Cargo sets is the name of the binary with the dashes turned into
/// underscores).
pub fn binario(nombre: &str) -> Result<PathBuf, String> {
    // The twin that is NOT a bin of this crate (the megadaemon-core of
    // rust-core): the CI points at it with an environment variable.
    if nombre == "megadaemon-core" {
        if let Ok(v) = std::env::var("MD_CORE_BIN") {
            if !v.is_empty() {
                let p = PathBuf::from(v);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    let clave = format!("CARGO_BIN_EXE_{}", nombre.replace('-', "_"));
    if let Ok(v) = std::env::var(&clave) {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Ok(p);
        }
    }
    let mut candidatas = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidatas.push(dir.join(nombre));
            if let Some(padre) = dir.parent() {
                candidatas.push(padre.join(nombre));
            }
        }
    }
    for base in [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap_or(Path::new("."))
            .join("herramientas/target"),
    ] {
        candidatas.push(base.join("release").join(nombre));
        candidatas.push(base.join("debug").join(nombre));
    }
    for c in candidatas {
        if c.is_file() {
            return Ok(c);
        }
    }
    Err(format!("missing native binary '{nombre}'"))
}

/// The sandbox of one comparison: a directory of the temporary directory
/// whose name only depends on the script, the scenario and the process.
fn ruta_sandbox(guion: &Guion, escenario: &Escenario) -> PathBuf {
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let etiqueta = guion
        .ruta
        .rsplit('/')
        .next()
        .unwrap_or(&guion.ruta)
        .replace(['.', '-'], "_");
    std::env::temp_dir().join(format!(
        "md_dif_{etiqueta}_{}_{}",
        std::process::id(),
        id
    ))
}

/// Builds the sandbox: the fake PATH (the stubs), the fake HOME, the fake
/// TMPDIR, the work directory and the fake repository (the copy of the
/// script in `deploy/`).
fn preparar(sandbox: &Path, guion: &Guion, escenario: &Escenario) -> Result<(), String> {
    // The sandbox is rebuilt from scratch on every side: the files that the
    // shell wrote are not there when the native twin runs.
    if sandbox.exists() {
        let _ = fs::remove_dir_all(sandbox);
    }
    for dir in ["bin", "home", "tmp", "work", "deploy"] {
        fs::create_dir_all(sandbox.join(dir))
            .map_err(|e| format!("the sandbox is not created: {e}"))?;
    }
    // The stubs of the fake PATH.
    for stub in &escenario.stubs {
        let ruta = sandbox.join("bin").join(stub.nombre);
        fs::write(&ruta, format!("#!/bin/sh\n{}\n", stub.cuerpo))
            .map_err(|e| format!("the stub {} is not written: {e}", stub.nombre))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755));
        }
    }
    // The files of the scenario.
    for (ruta, contenido) in &escenario.ficheros {
        let destino = sandbox.join(ruta);
        if let Some(padre) = destino.parent() {
            fs::create_dir_all(padre)
                .map_err(|e| format!("the directory of {} is not created: {e}", ruta))?;
        }
        fs::write(&destino, contenido)
            .map_err(|e| format!("the file {} is not written: {e}", ruta))?;
    }
    // The files that can be run (the mode 0755).
    for ruta in &escenario.ejecutables {
        let destino = sandbox.join(ruta);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&destino, fs::Permissions::from_mode(0o755));
        }
        let _ = destino;
    }
    for dir in &escenario.dirs {
        fs::create_dir_all(sandbox.join(dir))
            .map_err(|e| format!("the directory {dir} is not created: {e}"))?;
    }
    // The copy of the original: its `dirname/..` is the sandbox.
    let original = raiz_repo().join(&guion.ruta);
    let bytes = fs::read(&original)
        .map_err(|e| format!("the original {} is not read: {e}", guion.ruta))?;
    fs::write(sandbox.join("deploy").join(nombre_archivo(&guion.ruta)), bytes)
        .map_err(|e| format!("the copy of the original is not written: {e}"))?;
    Ok(())
}

/// The name of the file of the copy of the original.
fn nombre_archivo(ruta: &str) -> String {
    ruta.rsplit('/').next().unwrap_or(ruta).to_string()
}

/// The environment of the run: the same for the two sides.
fn entorno(sandbox: &Path, escenario: &Escenario) -> Vec<(String, String)> {
    let path_real = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
    let mut env = vec![
        (
            "PATH".to_string(),
            format!("{}:{}", sandbox.join("bin").display(), path_real),
        ),
        ("HOME".to_string(), sandbox.join("home").display().to_string()),
        ("TMPDIR".to_string(), sandbox.join("tmp").display().to_string()),
        ("LANG".to_string(), "C".to_string()),
        ("LC_ALL".to_string(), "C".to_string()),
        ("TZ".to_string(), "UTC".to_string()),
        // The fake repository: the native twin resolves the root with it
        // (the shell resolves it with the directory of the script).
        (
            "MEGADAEMON_REPO".to_string(),
            sandbox.display().to_string(),
        ),
    ];
    for (clave, valor) in &escenario.env {
        env.retain(|(c, _)| c != clave);
        // The placeholder of the sandbox: the paths of the scenario are
        // written with it and they point at the sandbox of the run.
        let valor = valor.replace("{SANDBOX}", &sandbox.display().to_string());
        env.push((clave.clone(), valor));
    }
    env
}

/// Runs a program with a limit of seconds and reads its two streams.
fn correr(mut cmd: Command, limite_de_segundos: u64) -> (i32, Vec<u8>, Vec<u8>, bool) {
    let mut hijo = match cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(h) => h,
        Err(e) => {
            return (
                -1,
                Vec::new(),
                format!("the program did not run: {e}\n").into_bytes(),
                false,
            )
        }
    };
    let lector_out = hijo.stdout.take().map(|mut tubo| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            let _ = tubo.read_to_end(&mut bytes);
            bytes
        })
    });
    let lector_err = hijo.stderr.take().map(|mut tubo| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            let _ = tubo.read_to_end(&mut bytes);
            bytes
        })
    });
    let limite = Instant::now() + Duration::from_secs(limite_de_segundos);
    let mut timeout = false;
    let code = loop {
        match hijo.try_wait() {
            Ok(Some(estado)) => break estado.code().unwrap_or(-1),
            Ok(None) => {
                if Instant::now() >= limite {
                    timeout = true;
                    let _ = hijo.kill();
                    let _ = hijo.wait();
                    break -1;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break -1,
        }
    };
    let stdout = lector_out
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = lector_err
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    (code, stdout, stderr, timeout)
}

/// The files of the sandbox, with their bytes (the relative path is the key).
fn recorrer(sandbox: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut pila = vec![sandbox.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            let meta = match fs::symlink_metadata(&ruta) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.is_dir() {
                pila.push(ruta);
                continue;
            }
            let Ok(rel) = ruta.strip_prefix(sandbox) else {
                continue;
            };
            if let Ok(datos) = fs::read(&ruta) {
                out.insert(rel.to_string_lossy().replace('\\', "/"), datos);
            }
        }
    }
    out
}

/// Runs the original (the shell) in the sandbox.
fn lado_shell(sandbox: &Path, guion: &Guion, escenario: &Escenario) -> Lado {
    let mut cmd = Command::new("sh");
    cmd.arg(sandbox.join("deploy").join(nombre_archivo(&guion.ruta)));
    for a in &escenario.args {
        cmd.arg(a);
    }
    cmd.current_dir(sandbox.join("work"));
    cmd.env_clear();
    for (clave, valor) in entorno(sandbox, escenario) {
        cmd.env(clave, valor);
    }
    let (code, stdout, stderr, timeout) = correr(cmd, escenario.limite);
    Lado {
        code,
        stdout,
        stderr,
        arbol: recorrer(sandbox),
        timeout,
    }
}

/// Runs the native twin in the sandbox.
fn lado_nativo(sandbox: &Path, guion: &Guion, escenario: &Escenario) -> Result<Lado, String> {
    let binario = binario(&guion.nativo)?;
    let mut cmd = Command::new(&binario);
    for a in &guion.args_nativo {
        cmd.arg(a);
    }
    for a in &escenario.args {
        cmd.arg(a);
    }
    cmd.current_dir(sandbox.join("work"));
    cmd.env_clear();
    for (clave, valor) in entorno(sandbox, escenario) {
        cmd.env(clave, valor);
    }
    let (code, stdout, stderr, timeout) = correr(cmd, escenario.limite);
    Ok(Lado {
        code,
        stdout,
        stderr,
        arbol: recorrer(sandbox),
        timeout,
    })
}

/// The first difference between the two sides ("" when there is none).
fn diferencia(shell: &Lado, nativo: &Lado) -> String {
    if shell.code != nativo.code {
        return format!(
            "the exit code is not the same: the shell ends with {} and the native with {}",
            shell.code, nativo.code
        );
    }
    if shell.stdout != nativo.stdout {
        return format!(
            "stdout is not the same:\n  the shell:  {}\n  the native: {}",
            muestra(&shell.stdout),
            muestra(&nativo.stdout)
        );
    }
    if shell.stderr != nativo.stderr {
        return format!(
            "stderr is not the same:\n  the shell:  {}\n  the native: {}",
            muestra(&shell.stderr),
            muestra(&nativo.stderr)
        );
    }
    let claves: Vec<&String> = shell
        .arbol
        .keys()
        .chain(nativo.arbol.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    for clave in claves {
        match (shell.arbol.get(clave), nativo.arbol.get(clave)) {
            (Some(a), Some(b)) if a != b => {
                return format!(
                    "the file {clave} is not the same:\n  the shell:  {}\n  the native: {}",
                    muestra(a),
                    muestra(b)
                );
            }
            (Some(_), None) => return format!("the native does not write the file {clave}"),
            (None, Some(_)) => return format!("the native writes the file {clave} and the shell does not"),
            _ => {}
        }
    }
    String::new()
}

/// A readable sample of the bytes (the first 400).
fn muestra(datos: &[u8]) -> String {
    let texto = String::from_utf8_lossy(datos);
    let recortado: String = texto.chars().take(400).collect();
    format!("{:?}", recortado)
}

/// Compares the original and its native twin with the fake inputs of one
/// scenario.
pub fn comparar(guion: &Guion, escenario: &Escenario) -> Veredicto {
    let sandbox = ruta_sandbox(guion, escenario);
    let mut veredicto = Veredicto {
        guion: guion.ruta.clone(),
        nativo: guion.nativo.clone(),
        escenario: escenario.nombre.clone(),
        igual: false,
        diferencia: String::new(),
    };
    // The original.
    if let Err(e) = preparar(&sandbox, guion, escenario) {
        veredicto.diferencia = e;
        return veredicto;
    }
    let shell = lado_shell(&sandbox, guion, escenario);
    // The native twin (the sandbox is rebuilt: it sees nothing of the shell).
    if let Err(e) = preparar(&sandbox, guion, escenario) {
        veredicto.diferencia = e;
        return veredicto;
    }
    let nativo = match lado_nativo(&sandbox, guion, escenario) {
        Ok(l) => l,
        Err(e) => {
            veredicto.diferencia = e;
            return veredicto;
        }
    };
    if shell.timeout && nativo.timeout {
        // The two sides are daemons: they run until the limit.  Their
        // output until the limit is compared (it is the only thing that
        // can be compared).
        let d = diferencia(&shell, &nativo);
        veredicto.igual = d.is_empty();
        veredicto.diferencia = if d.is_empty() {
            String::new()
        } else {
            format!("(both sides ran until the limit) {d}")
        };
    } else if shell.timeout || nativo.timeout {
        veredicto.diferencia = format!(
            "a run was killed after {} seconds (shell: {}, native: {})",
            escenario.limite, shell.timeout, nativo.timeout
        );
    } else {
        let d = diferencia(&shell, &nativo);
        veredicto.igual = d.is_empty();
        veredicto.diferencia = d;
    }
    let _ = fs::remove_dir_all(&sandbox);
    veredicto
}
