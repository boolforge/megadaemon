// ! The DIFFERENTIAL GATE: the admission of the bodies that the free LLMs write.
// !
// ! WHAT IT IS
// ! ----------
// ! The parasite (the free external LLMs) writes the Rust body of a script
// ! that has to become native.  The admission of that body is MECHANICAL: the
// ! original script and the Rust body are run with the SAME fake inputs (a
// ! temporary directory, a fake PATH, a fake HOME) and their stdout, their
// ! stderr and their exit code are compared FILE BY FILE (byte by byte).
// !
// ! The rule is the one of the port of the original: a body is admitted only
// ! when it is EXACT.  There is no vote of a model and no reading of a diff by
// ! an agent: the bytes decide.
// !
// ! WHY IT IS A GATE (and not a script)
// ! ----------------------------------
// ! A gate that always passes is a BROKEN gate, so this one:
// !
// !   * has a SELF-TEST ("md-gates diferencial --self-test") that builds a
// !     fixture with a body that is WRONG and checks that the gate REJECTS it,
// !   * has a "--min-admitted" counter, so a run that admitted nothing fails
// !     instead of being green (the green that verified nothing is the
// !     failure that the "ui-chromium" job of 2026-12-03 was).
// !
// ! ZERO dependencies: the crate of the gates has to build in seconds and
// ! without network, because it is the gate that runs BEFORE the big crate
// ! compiles.
// !
// ! THE SPEC IT READS
// ! -----------------
// ! The spec of a script (the machine-readable description of its arguments,
// ! its texts, its files, its environment and its side effects) is written by
// ! "go2rust --nativo-spec".  The schema is
// ! "megadaemon/native-script-spec/1".

use crate::json_lite::{self, Valor};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// The schema of the spec that this gate reads.
pub const SPEC_SCHEMA: &str = "megadaemon/native-script-spec/1";

/// The name of the function that the body of a script has to implement.
///
/// The contract is the same for every script: the arguments are the ones of
/// the shell (the first one is args[0]), the body writes to stdout and to
/// stderr and it returns the exit code.
pub const FN_NAME: &str = "run";

/// The signature of that function.
pub const FN_SIGNATURE: &str = "(args: &[String]) -> i32";

// ===========================================================================
// THE READING OF THE SPEC
// ===========================================================================

/// The value of a key of an object (None when it is not there).
fn get<'a>(valor: &'a Valor, key: &str) -> Option<&'a Valor> {
    match valor {
        Valor::Obj(mapa) => mapa.get(key),
        _ => None,
    }
}

/// The text of a key ("" when it is not there).
fn texto(valor: &Valor, key: &str) -> String {
    match get(valor, key) {
        Some(Valor::Texto(t)) => t.clone(),
        Some(Valor::Num(n)) => format!("{n}"),
        _ => String::new(),
    }
}

/// The list of a key (empty when it is not there).
fn lista(valor: &Valor, key: &str) -> Vec<Valor> {
    match get(valor, key) {
        Some(Valor::Lista(items)) => items.clone(),
        _ => Vec::new(),
    }
}

/// The texts of a list of strings.
fn textos(valor: &Valor, key: &str) -> Vec<String> {
    lista(valor, key)
        .iter()
        .map(|item| match item {
            Valor::Texto(t) => t.clone(),
            Valor::Num(n) => format!("{n}"),
            other => format!("{other:?}"),
        })
        .collect()
}

/// The map of a key (empty when it is not there).
fn mapa(valor: &Valor, key: &str) -> BTreeMap<String, Valor> {
    match get(valor, key) {
        Some(Valor::Obj(m)) => m.clone(),
        _ => BTreeMap::new(),
    }
}

// ===========================================================================
// THE MODEL OF THE SPEC
// ===========================================================================

/// One stub of the fake PATH: the answer of a program that the script runs.
#[derive(Clone, Debug)]
struct Stub {
    /// The name of the program (git).
    name: String,
    /// The first argument that selects this answer (None: the default one).
    arg1: Option<String>,
    /// The exit code of the stub.
    code: i32,
    /// What the stub writes to stdout.
    stdout: String,
    /// What the stub writes to stderr.
    stderr: String,
    /// The body of the stub (when it is there, the other fields are ignored).
    script: Option<String>,
}

/// One scenario: the same fake inputs for the two sides.
#[derive(Clone, Debug)]
struct Escenario {
    /// The name of the scenario (it goes to the report).
    name: String,
    /// The arguments of the script.
    args: Vec<String>,
    /// The environment of the run.
    env: BTreeMap<String, String>,
    /// The files that are created before the run (relative to the work dir).
    files: Vec<(String, String)>,
}

/// One script of the spec.
#[derive(Clone, Debug)]
struct Guion {
    /// The path of the original, relative to the root of the repository.
    path: String,
    /// The name of the body inside the folder of the bodies.
    body: String,
    /// The path of the body inside the tree (when there is no folder).
    body_path: Option<String>,
    /// The program that runs the original (bash, python3, ...).
    runner: String,
    /// The PATH that the sandbox inherits after the fake one.
    path_real: String,
    /// The stubs of the fake PATH.
    stubs: Vec<Stub>,
    /// The files that every scenario starts with.
    files: Vec<(String, String)>,
    /// The scenarios.
    scenarios: Vec<Escenario>,
    /// The absolute paths that the script writes (outside the sandbox).
    writes: Vec<String>,
}

/// Reads the scripts of a spec bundle.
fn leer_guiones(bundle: &Valor) -> Vec<Guion> {
    let mut out = Vec::new();
    for fila in lista(bundle, "rows") {
        let sandbox = get(&fila, "sandbox").cloned().unwrap_or(Valor::Nulo);
        let mut stubs = Vec::new();
        for stub in lista(&sandbox, "stubs") {
            stubs.push(Stub {
                name: texto(&stub, "name"),
                arg1: match get(&stub, "arg1") {
                    Some(Valor::Texto(t)) => Some(t.clone()),
                    _ => None,
                },
                code: match get(&stub, "code") {
                    Some(Valor::Num(n)) => *n as i32,
                    _ => 0,
                },
                stdout: texto(&stub, "stdout"),
                stderr: texto(&stub, "stderr"),
                script: match get(&stub, "script") {
                    Some(Valor::Texto(t)) => Some(t.clone()),
                    _ => None,
                },
            });
        }
        let mut files = Vec::new();
        for file in lista(&sandbox, "files") {
            files.push((texto(&file, "path"), texto(&file, "content")));
        }
        let mut scenarios = Vec::new();
        for esc in lista(&fila, "scenarios") {
            let mut env = BTreeMap::new();
            for (k, v) in mapa(&esc, "env") {
                let valor = match v {
                    Valor::Texto(t) => t,
                    Valor::Num(n) => format!("{n}"),
                    other => format!("{other:?}"),
                };
                env.insert(k, valor);
            }
            let mut ficheros = Vec::new();
            for file in lista(&esc, "files") {
                ficheros.push((texto(&file, "path"), texto(&file, "content")));
            }
            scenarios.push(Escenario {
                name: texto(&esc, "name"),
                args: textos(&esc, "args"),
                env,
                files: ficheros,
            });
        }
        let kind = texto(&fila, "kind");
        let runner = {
            let r = texto(&fila, "runner");
            if r.is_empty() {
                if kind == "python" {
                    "python3".to_string()
                } else {
                    "bash".to_string()
                }
            } else {
                r
            }
        };
        out.push(Guion {
            path: texto(&fila, "path"),
            body: texto(&fila, "body"),
            body_path: match get(&fila, "body_path") {
                Some(Valor::Texto(t)) => Some(t.clone()),
                _ => None,
            },
            runner,
            path_real: {
                let p = texto(&sandbox, "path");
                if p.is_empty() {
                    "/usr/bin:/bin".to_string()
                } else {
                    p
                }
            },
            stubs,
            files,
            scenarios,
            writes: textos(&fila, "writes"),
        });
    }
    out
}

// ===========================================================================
// THE SANDBOX
// ===========================================================================

/// Creates the sandbox of one run.
fn crear_sandbox(raiz: &Path, guion: &Guion, escenario: &Escenario) -> std::io::Result<()> {
    let root = raiz.to_path_buf();
    let bin = root.join("bin");
    let home = root.join("home");
    let work = root.join("work");
    let tmp = root.join("tmp");
    for dir in [&root, &bin, &home, &work, &tmp] {
        fs::create_dir_all(dir)?;
    }
    // THE STUBS: the programs that the script runs are FAKE, so the two sides
    // see exactly the same answers and the run touches nothing real.
    for stub in &guion.stubs {
        let script = format!("#!/bin/sh\n{}\n", cuerpo_del_stub(stub, guion));
        let path = bin.join(&stub.name);
        fs::write(&path, script)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
        }
    }
    // THE FILES of the sandbox.
    for (path, content) in guion.files.iter().chain(escenario.files.iter()) {
        let destino = work.join(path);
        if let Some(padre) = destino.parent() {
            fs::create_dir_all(padre)?;
        }
        fs::write(&destino, content)?;
    }
    Ok(())
}

/// The body of the script of a stub.
fn cuerpo_del_stub(stub: &Stub, guion: &Guion) -> String {
    // The stubs of the SAME program are dispatched by their first argument.
    let mut out = String::new();
    let hermanos: Vec<&Stub> = guion
        .stubs
        .iter()
        .filter(|s| s.name == stub.name && s.arg1.is_some())
        .collect();
    let con_casos = hermanos.len() > 1;
    if con_casos {
        out.push_str("case \"$1\" in\n");
        for hermano in &hermanos {
            out.push_str(&format!(
                "'{}')\n",
                hermano.arg1.clone().unwrap_or_default()
            ));
            out.push_str(&cuerpo_simple(hermano));
            out.push_str("  ;;\n");
        }
        out.push_str("esac\n");
    }
    if !con_casos || stub.arg1.is_none() {
        out.push_str(&cuerpo_simple(stub));
    }
    out
}

/// The statements of a stub (what it writes and the code it returns).
fn cuerpo_simple(stub: &Stub) -> String {
    // A STUB WITH A BODY is used verbatim: it is the only way to fake a
    // program whose answer depends on the state of the scenario.
    if let Some(script) = &stub.script {
        return script.clone();
    }
    let mut out = String::new();
    if !stub.stdout.is_empty() {
        out.push_str(&format!(
            "printf '%b' \"{}\"\n",
            escapar_shell(&stub.stdout)
        ));
    }
    if !stub.stderr.is_empty() {
        out.push_str(&format!(
            "printf '%b' \"{}\" >&2\n",
            escapar_shell(&stub.stderr)
        ));
    }
    out.push_str(&format!("exit {}\n", stub.code));
    out
}

/// Escapes the text of a stub for the shell (the quotes and the backslashes).
fn escapar_shell(texto: &str) -> String {
    texto.replace('\\', "\\\\").replace('"', "\\\"")
}

// ===========================================================================
// THE RUN
// ===========================================================================

/// What one run produced.
#[derive(Clone, Debug, Default)]
struct Corrida {
    /// The exit code.
    code: i32,
    /// The bytes of stdout.
    stdout: Vec<u8>,
    /// The bytes of stderr.
    stderr: Vec<u8>,
    /// The files that the sandbox ended with (relative path -> bytes).
    arbol: BTreeMap<String, Vec<u8>>,
    /// The absolute paths that the run wrote (path -> bytes, or None when the
    /// file does not exist).
    externos: BTreeMap<String, Option<Vec<u8>>>,
}

/// The seconds that a run may take (a body that waits forever is a
/// body that does not pass).
pub const LIMITE_DE_SEGUNDOS: u64 = 60;

/// The result of a run with a limit.
struct CorridaLimitada {
    /// The exit code.
    code: i32,
    /// The bytes of stdout.
    stdout: Vec<u8>,
    /// The bytes of stderr.
    stderr: Vec<u8>,
    /// Whether the run had to be killed.
    timeout: bool,
}

/// Runs a program with a limit of seconds.
///
/// The pipes are read in two threads, so a program that writes a lot does
/// not block, and the child is killed when the limit is reached.
fn run_limitado(mut cmd: Command, limite_secs: u64) -> CorridaLimitada {
    let mut hijo: Child = match cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(salida) => salida,
        Err(error) => {
            return CorridaLimitada {
                code: -1,
                stdout: Vec::new(),
                stderr: format!("the program did not run: {error}\n").into_bytes(),
                timeout: false,
            }
        }
    };
    let lector_out = hijo.stdout.take().map(|mut tubo| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = tubo.read_to_end(&mut bytes);
            bytes
        })
    });
    let lector_err = hijo.stderr.take().map(|mut tubo| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = tubo.read_to_end(&mut bytes);
            bytes
        })
    });
    let limite = Instant::now() + Duration::from_secs(limite_secs);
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
        .map(|hilo| hilo.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = lector_err
        .map(|hilo| hilo.join().unwrap_or_default())
        .unwrap_or_default();
    CorridaLimitada {
        code,
        stdout,
        stderr,
        timeout,
    }
}

/// Runs one side (the original or the Rust body) in its own sandbox.
fn correr(
    sandbox: &Path,
    guion: &Guion,
    escenario: &Escenario,
    programa: &Path,
    argumentos: &[String],
) -> Corrida {
    let mut cmd = Command::new(programa);
    cmd.current_dir(sandbox.join("work"));
    // THE ENVIRONMENT IS MINIMAL: the same one for the two sides.
    cmd.env_clear();
    cmd.env(
        "PATH",
        format!("{}:{}", sandbox.join("bin").display(), guion.path_real),
    );
    cmd.env("HOME", sandbox.join("home"));
    cmd.env("TMPDIR", sandbox.join("tmp"));
    cmd.env("LANG", "C");
    cmd.env("LC_ALL", "C");
    for (clave, valor) in &escenario.env {
        cmd.env(clave, valor);
    }
    for argumento in argumentos {
        cmd.arg(argumento);
    }
    let salida = run_limitado(cmd, LIMITE_DE_SEGUNDOS);
    let mut corrida = Corrida::default();
    corrida.code = salida.code;
    corrida.stdout = salida.stdout;
    corrida.stderr = salida.stderr;
    if salida.timeout {
        corrida.stderr.extend_from_slice(
            format!("the run was killed after {LIMITE_DE_SEGUNDOS} seconds\n").as_bytes(),
        );
    }
    // THE TREE of the sandbox: the files that the run created.
    corrida.arbol = recorrer(sandbox);
    // THE ABSOLUTE PATHS that the script writes.
    for path in &guion.writes {
        let datos = fs::read(path).ok();
        corrida.externos.insert(path.clone(), datos);
    }
    corrida
}

/// The files of a tree, with their bytes (the relative path is the key).
fn recorrer(sandbox: &Path) -> BTreeMap<String, Vec<u8>> {
    let root = sandbox.to_path_buf();
    let mut out = BTreeMap::new();
    let mut pila = vec![root.clone()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let path = entrada.path();
            let nombre = entrada.file_name().to_string_lossy().to_string();
            if nombre == "bin" && dir == root {
                // The stubs are the same in the two sides: they are not part
                // of the comparison.
                continue;
            }
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.is_dir() {
                pila.push(path);
                continue;
            }
            let Ok(rel) = path.strip_prefix(&root) else {
                continue;
            };
            if let Ok(datos) = fs::read(&path) {
                out.insert(rel.to_string_lossy().replace('\\', "/"), datos);
            }
        }
    }
    out
}

// ===========================================================================
// THE COMPARISON
// ===========================================================================

/// The verdict of one scenario.
#[derive(Clone, Debug)]
struct Veredicto {
    /// The name of the scenario.
    name: String,
    /// Whether the two sides are the same.
    ok: bool,
    /// What differs (empty when they are the same).
    diferencias: Vec<String>,
}

/// Compares two runs and returns the differences.
fn comparar(shell: &Corrida, rust: &Corrida) -> Vec<String> {
    let mut out = Vec::new();
    if shell.code != rust.code {
        out.push(format!(
            "the exit code is {} in the original and {} in the body",
            shell.code, rust.code
        ));
    }
    if shell.stdout != rust.stdout {
        out.push(format!(
            "the stdout differs: {}",
            diferencia(&shell.stdout, &rust.stdout)
        ));
    }
    if shell.stderr != rust.stderr {
        out.push(format!(
            "the stderr differs: {}",
            diferencia(&shell.stderr, &rust.stderr)
        ));
    }
    // THE TREE of the sandbox.
    let mut claves: Vec<String> = shell.arbol.keys().cloned().collect();
    for clave in rust.arbol.keys() {
        if !claves.contains(clave) {
            claves.push(clave.clone());
        }
    }
    claves.sort();
    for clave in claves {
        match (shell.arbol.get(&clave), rust.arbol.get(&clave)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => out.push(format!(
                "the file {clave} differs: {}",
                diferencia(a, b)
            )),
            (Some(_), None) => out.push(format!(
                "the file {clave} exists in the original and NOT in the body"
            )),
            (None, Some(_)) => out.push(format!(
                "the file {clave} does NOT exist in the original and exists in the body"
            )),
            (None, None) => {}
        }
    }
    // THE ABSOLUTE PATHS that the script writes.
    for (path, a) in &shell.externos {
        let b = rust.externos.get(path).and_then(|v| v.clone());
        match (a, &b) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => out.push(format!(
                "the file {path} differs: {}",
                diferencia(x, y)
            )),
            (Some(_), None) => out.push(format!(
                "the file {path} exists after the original and NOT after the body"
            )),
            (None, Some(_)) => out.push(format!(
                "the file {path} does NOT exist after the original and exists after the body"
            )),
            (None, None) => {}
        }
    }
    out
}

/// The description of the difference of two byte strings (the first one).
fn diferencia(a: &[u8], b: &[u8]) -> String {
    let n = a.len().min(b.len());
    let mut at = n;
    for i in 0..n {
        if a[i] != b[i] {
            at = i;
            break;
        }
    }
    let ventana = |bytes: &[u8]| -> String {
        let desde = at.saturating_sub(12);
        let hasta = (at + 24).min(bytes.len());
        String::from_utf8_lossy(&bytes[desde..hasta]).replace('\n', "\\n")
    };
    format!(
        "at the byte {at}: the original has {:?} and the body has {:?}",
        ventana(a),
        ventana(b)
    )
}

// ===========================================================================
// THE COMPILATION OF THE BODY
// ===========================================================================

/// Compiles the body of a script into a binary.
///
/// The body is included VERBATIM: the harness only adds the main that calls
/// it, so what is compared is the body that the LLM wrote and not a rewrite
/// of it.
fn compilar(cuerpo: &Path, destino: &Path) -> Result<PathBuf, String> {
    let main = destino.join("main.rs");
    // THE PATH OF THE BODY IS ABSOLUTE: the include! of Rust resolves the
    // path against the file that carries it (the harness), not against the
    // working directory.
    let absoluto = std::fs::canonicalize(cuerpo).unwrap_or_else(|_| cuerpo.to_path_buf());
    let ruta = absoluto
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let texto = format!(
        "// The harness of the differential gate (it is NOT part of the body).\n\
use std::process::Command;\n\
use std::fs;\n\
use std::env;\n\
use std::io::Write;\n\
\n\
fn main() {{\n    \
let args: Vec<String> = std::env::args().skip(1).collect();\n    \
let code = {FN_NAME}(&args);\n    \
std::process::exit(code);\n}}\n\
include!(\"{ruta}\");\n"
    );
    fs::write(&main, texto).map_err(|e| format!("the harness could not be written: {e}"))?;
    let binario = destino.join("cuerpo");
    let salida = Command::new("rustc")
        .args(["--edition", "2021", "-O", "-o"])
        .arg(&binario)
        .arg(&main)
        .output()
        .map_err(|e| format!("rustc did not run: {e}"))?;
    if !salida.status.success() {
        let mensaje = String::from_utf8_lossy(&salida.stderr);
        let primera = mensaje
            .lines()
            .find(|line| line.contains("error"))
            .unwrap_or("the body does not compile");
        return Err(format!("the body does not compile: {primera}"));
    }
    Ok(binario)
}

// ===========================================================================
// THE ADMISSION OF ONE SCRIPT
// ===========================================================================

/// The verdict of one script.
#[derive(Clone, Debug)]
struct Resultado {
    /// The path of the script.
    path: String,
    /// Whether a body was found.
    hay_cuerpo: bool,
    /// Whether the body was admitted.
    admitido: bool,
    /// The verdict of every scenario.
    veredictos: Vec<Veredicto>,
    /// The error (when there is one).
    error: Option<String>,
}

/// Runs the original and the body of one script and compares them.
fn admitir(raiz: &Path, guion: &Guion, cuerpo: &Path, trabajo: &Path) -> Resultado {
    let mut resultado = Resultado {
        path: guion.path.clone(),
        hay_cuerpo: true,
        admitido: false,
        veredictos: Vec::new(),
        error: None,
    };
    let binario = match compilar(cuerpo, trabajo) {
        Ok(binario) => binario,
        Err(error) => {
            resultado.error = Some(error);
            return resultado;
        }
    };
    let original = raiz.join(&guion.path);
    if !original.exists() {
        resultado.error = Some(format!("the original {} is not there", guion.path));
        return resultado;
    }
    for (indice, escenario) in guion.scenarios.iter().enumerate() {
        let dir = trabajo.join(format!("escenario-{indice}"));
        let _ = fs::remove_dir_all(&dir);
        // THE TWO SANDBOXES: one for the original and one for the body.
        if let Err(error) = crear_sandbox(&dir.join("original"), guion, escenario) {
            resultado.error = Some(format!("the sandbox could not be created: {error}"));
            return resultado;
        }
        if let Err(error) = crear_sandbox(&dir.join("body"), guion, escenario) {
            resultado.error = Some(format!("the sandbox could not be created: {error}"));
            return resultado;
        }
        // THE ABSOLUTE PATHS that the script writes: they are restored
        // between the two runs, so the machine is left as it was.
        let antes: Vec<(String, Option<Vec<u8>>)> = guion
            .writes
            .iter()
            .map(|p| (p.clone(), fs::read(p).ok()))
            .collect();
        let corrida_shell = correr_original(
            &dir.join("original"),
            raiz,
            guion,
            escenario,
            &original,
        );
        restaurar(&antes);
        let corrida_rust = correr(
            &dir.join("body"),
            guion,
            escenario,
            &binario,
            &escenario.args,
        );
        restaurar(&antes);
        let diferencias = comparar(&corrida_shell, &corrida_rust);
        resultado.veredictos.push(Veredicto {
            name: escenario.name.clone(),
            ok: diferencias.is_empty(),
            diferencias,
        });
    }
    resultado.admitido = !resultado.veredictos.is_empty()
        && resultado.veredictos.iter().all(|v| v.ok)
        && resultado.error.is_none();
    resultado
}

/// Runs the ORIGINAL script in its sandbox.
///
/// The script is run by its runner (bash, python3, ...) and it receives the
/// arguments of the scenario, exactly like the body of the Rust.
fn correr_original(
    dir: &Path,
    raiz: &Path,
    guion: &Guion,
    escenario: &Escenario,
    original: &Path,
) -> Corrida {
    let sandbox = dir.to_path_buf();
    let mut cmd = Command::new(&guion.runner);
    cmd.current_dir(sandbox.join("work"));
    cmd.env_clear();
    cmd.env(
        "PATH",
        format!("{}:{}", sandbox.join("bin").display(), guion.path_real),
    );
    cmd.env("HOME", sandbox.join("home"));
    cmd.env("TMPDIR", sandbox.join("tmp"));
    cmd.env("LANG", "C");
    cmd.env("LC_ALL", "C");
    for (clave, valor) in &escenario.env {
        cmd.env(clave, valor);
    }
    cmd.arg(original);
    for argumento in &escenario.args {
        cmd.arg(argumento);
    }
    let _ = raiz;
    let salida = run_limitado(cmd, LIMITE_DE_SEGUNDOS);
    let mut corrida = Corrida::default();
    corrida.code = salida.code;
    corrida.stdout = salida.stdout;
    corrida.stderr = salida.stderr;
    if salida.timeout {
        corrida.stderr.extend_from_slice(
            format!("the run was killed after {LIMITE_DE_SEGUNDOS} seconds\n").as_bytes(),
        );
    }
    corrida.arbol = recorrer(dir);
    for path in &guion.writes {
        let datos = fs::read(path).ok();
        corrida.externos.insert(path.clone(), datos);
    }
    corrida
}

/// Restores the absolute paths that the run wrote.
fn restaurar(antes: &[(String, Option<Vec<u8>>)]) {
    for (path, contenido) in antes {
        match contenido {
            Some(datos) => {
                let _ = fs::write(path, datos);
            }
            None => {
                let _ = fs::remove_file(path);
            }
        }
    }
}

// ===========================================================================
// THE COMMAND
// ===========================================================================

/// The command: "md-gates diferencial".
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let mut spec: Option<PathBuf> = None;
    let mut bodies: Option<PathBuf> = None;
    let mut report: Option<PathBuf> = None;
    let mut admit_to: Option<PathBuf> = None;
    let mut only: Option<String> = None;
    let mut min_admitted = 0usize;
    let mut keep = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--spec" => {
                i += 1;
                spec = args.get(i).map(PathBuf::from);
            }
            "--bodies-dir" => {
                i += 1;
                bodies = args.get(i).map(PathBuf::from);
            }
            "--report" => {
                i += 1;
                report = args.get(i).map(PathBuf::from);
            }
            "--admit-to" => {
                i += 1;
                admit_to = args.get(i).map(PathBuf::from);
            }
            "--only" => {
                i += 1;
                only = args.get(i).cloned();
            }
            "--min-admitted" => {
                i += 1;
                min_admitted = args
                    .get(i)
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
            }
            "--keep" => keep = true,
            "--self-test" => {
                return if self_test() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                };
            }
            "-h" | "--help" => {
                println!("md-gates diferencial --spec <file> [--bodies-dir <dir>] [--admit-to <dir>]");
                println!("                       [--report <file>] [--only <path>] [--min-admitted N] [--keep]");
                println!("md-gates diferencial --self-test");
                return ExitCode::SUCCESS;
            }
            otro => {
                eprintln!("unknown option: {otro}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(spec) = spec else {
        eprintln!("md-gates diferencial: --spec is required");
        return ExitCode::from(2);
    };
    let texto_spec = match fs::read_to_string(&spec) {
        Ok(t) => t,
        Err(error) => {
            eprintln!(
                "md-gates diferencial: the spec {} could not be read: {error}",
                spec.display()
            );
            return ExitCode::from(1);
        }
    };
    let bundle = match json_lite::parse(&texto_spec) {
        Ok(v) => v,
        Err(error) => {
            eprintln!("md-gates diferencial: the spec is not JSON: {error}");
            return ExitCode::from(1);
        }
    };
    let guiones = leer_guiones(&bundle);
    if guiones.is_empty() {
        eprintln!("md-gates diferencial: the spec has no script in it");
        return ExitCode::from(1);
    }
    let trabajo = std::env::temp_dir().join(format!("md-diferencial-{}", std::process::id()));
    let _ = fs::remove_dir_all(&trabajo);
    if let Err(error) = fs::create_dir_all(&trabajo) {
        eprintln!("md-gates diferencial: the work directory failed: {error}");
        return ExitCode::from(1);
    }
    let mut resultados: Vec<Resultado> = Vec::new();
    for guion in &guiones {
        if let Some(solo) = &only {
            if &guion.path != solo {
                continue;
            }
        }
        // THE BODY: the folder of the parasite, or the tree.
        let cuerpo = match (&bodies, &guion.body_path) {
            (Some(dir), _) => Some(dir.join(&guion.body)),
            (None, Some(p)) => Some(raiz.join(p)),
            (None, None) => None,
        };
        let Some(cuerpo) = cuerpo else {
            resultados.push(Resultado {
                path: guion.path.clone(),
                hay_cuerpo: false,
                admitido: false,
                veredictos: Vec::new(),
                error: None,
            });
            continue;
        };
        // THE NEWEST ATTEMPT: the artifacts are NEVER overwritten, so the
        // attempts of the parasite are body.rs, body.rev2.rs, body.rev3.rs.
        let cuerpo = newest_attempt(&cuerpo);
        if !cuerpo.exists() {
            resultados.push(Resultado {
                path: guion.path.clone(),
                hay_cuerpo: false,
                admitido: false,
                veredictos: Vec::new(),
                error: None,
            });
            continue;
        }
        let trabajo_script = trabajo.join(guion.path.replace('/', "_"));
        let _ = fs::create_dir_all(&trabajo_script);
        let resultado = admitir(raiz, guion, &cuerpo, &trabajo_script);
        // THE ADMISSION: the body that passes is COPIED to the tree.
        if resultado.admitido {
            if let Some(destino) = &admit_to {
                let _ = fs::create_dir_all(destino);
                let archivo = destino.join(&guion.body);
                if fs::copy(&cuerpo, &archivo).is_err() {
                    eprintln!(
                        "md-gates diferencial: the body of {} could not be copied to {}",
                        guion.path,
                        archivo.display()
                    );
                }
            }
        }
        resultados.push(resultado);
    }
    // THE REPORT.
    let admitidos = resultados.iter().filter(|r| r.admitido).count();
    let rechazados = resultados.iter().filter(|r| r.hay_cuerpo && !r.admitido).count();
    let pendientes = resultados.iter().filter(|r| !r.hay_cuerpo).count();
    println!(
        "the differential gate: {admitidos} admitted, {rechazados} rejected, {pendientes} pending"
    );
    for resultado in &resultados {
        let estado = if resultado.admitido {
            "ADMITTED"
        } else if !resultado.hay_cuerpo {
            "PENDING"
        } else {
            "REJECTED"
        };
        println!("  {estado}: {}", resultado.path);
        if let Some(error) = &resultado.error {
            println!("      error: {error}");
        }
        for veredicto in &resultado.veredictos {
            println!(
                "      {} - the scenario {:?}",
                if veredicto.ok { "ok" } else { "DIFFERS" },
                veredicto.name
            );
            for diferencia in &veredicto.diferencias {
                println!("        - {diferencia}");
            }
        }
    }
    if let Some(ruta) = &report {
        let texto = informe_json(&resultados, &spec);
        if let Some(padre) = ruta.parent() {
            let _ = fs::create_dir_all(padre);
        }
        let _ = fs::write(ruta, texto);
    }
    if !keep {
        let _ = fs::remove_dir_all(&trabajo);
    }
    if rechazados > 0 {
        println!("DIFFERENTIAL BROKEN: {rechazados} body/bodies are not the original");
        return ExitCode::from(1);
    }
    if admitidos < min_admitted {
        println!(
            "DIFFERENTIAL EMPTY: {admitidos} bodies admitted and {min_admitted} were required"
        );
        return ExitCode::from(1);
    }
    if admitidos == 0 && pendientes > 0 {
        println!("::notice::the differential gate: no body to check yet");
    }
    println!("the differential gate is OK ({admitidos} admitted)");
    ExitCode::SUCCESS
}

/// The report of the gate, in JSON.
fn informe_json(resultados: &[Resultado], spec: &Path) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"schema\": \"{SPEC_SCHEMA}\",\n"));
    out.push_str(&format!(
        "  \"spec\": \"{}\",\n",
        spec.display().to_string().replace('"', "\\\"")
    ));
    out.push_str("  \"scripts\": [\n");
    for (indice, resultado) in resultados.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"path\": \"{}\",\n",
            resultado.path.replace('"', "\\\"")
        ));
        out.push_str(&format!("      \"admitted\": {},\n", resultado.admitido));
        out.push_str(&format!("      \"has_body\": {},\n", resultado.hay_cuerpo));
        match &resultado.error {
            Some(error) => out.push_str(&format!(
                "      \"error\": \"{}\",\n",
                error.replace('"', "\\\"")
            )),
            None => out.push_str("      \"error\": null,\n"),
        }
        out.push_str("      \"scenarios\": [\n");
        for (i, veredicto) in resultado.veredictos.iter().enumerate() {
            out.push_str(&format!(
                "        {{\"name\": \"{}\", \"ok\": {}, \"differences\": [",
                veredicto.name.replace('"', "\\\""),
                veredicto.ok
            ));
            for (j, diferencia) in veredicto.diferencias.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                out.push_str(&format!("\"{}\"", diferencia.replace('"', "\\\"")));
            }
            out.push_str("]}");
            if i + 1 < resultado.veredictos.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("      ]\n");
        out.push_str("    }");
        if indice + 1 < resultados.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ===========================================================================
// THE SELF-TEST
// ===========================================================================

/// The self-test of the gate: a gate that always passes is a BROKEN gate.
///
/// It builds a fixture with an original script and THREE bodies: one that is
/// the same, one that prints another text and one that does not compile.
/// The gate has to ADMIT the first and REJECT the other two.
pub fn self_test() -> bool {
    let base = std::env::temp_dir().join(format!("md-selftest-diferencial-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    if fs::create_dir_all(&base).is_err() {
        return false;
    }
    let raiz = base.join("raiz");
    let _ = fs::create_dir_all(&raiz);
    let original = raiz.join("original.sh");
    let bueno = base.join("bueno.rs");
    let malo = base.join("malo.rs");
    let roto = base.join("roto.rs");
    fs::write(&original, "#!/bin/sh\necho hola\nexit 3\n").unwrap_or_default();
    fs::write(
        &bueno,
        "fn run(args: &[String]) -> i32 {\n    print!(\"hola\\n\");\n    3\n}\n",
    )
    .unwrap_or_default();
    fs::write(
        &malo,
        "fn run(args: &[String]) -> i32 {\n    print!(\"adios\\n\");\n    0\n}\n",
    )
    .unwrap_or_default();
    fs::write(&roto, "fn run(args: &[String]) -> i32 {\n    this is not rust\n}\n")
        .unwrap_or_default();

    let bundle = format!(
        "{{
  \"schema\": \"{SPEC_SCHEMA}\",
  \"rows\": [
    {{
      \"path\": \"original.sh\",
      \"kind\": \"shell\",
      \"runner\": \"sh\",
      \"body\": \"body.rs\",
      \"writes\": [],
      \"sandbox\": {{ \"path\": \"/usr/bin:/bin\", \"stubs\": [], \"files\": [] }},
      \"scenarios\": [
        {{ \"name\": \"the only one\", \"args\": [], \"env\": {{}}, \"files\": [] }}
      ]
    }}
  ]
}}
"
    );
    let spec = base.join("spec.json");
    if fs::write(&spec, bundle).is_err() {
        return false;
    }
    let admitir_con = |cuerpo: &Path| -> Resultado {
        let guion = Guion {
            path: "original.sh".to_string(),
            body: "body.rs".to_string(),
            body_path: None,
            runner: "sh".to_string(),
            path_real: "/usr/bin:/bin".to_string(),
            stubs: Vec::new(),
            files: Vec::new(),
            scenarios: vec![Escenario {
                name: "the only one".to_string(),
                args: Vec::new(),
                env: BTreeMap::new(),
                files: Vec::new(),
            }],
            writes: Vec::new(),
        };
        let trabajo = base.join(format!(
            "trabajo-{}",
            cuerpo.file_name().unwrap().to_string_lossy()
        ));
        let _ = fs::create_dir_all(&trabajo);
        admitir(&raiz, &guion, cuerpo, &trabajo)
    };

    let ok = admitir_con(&bueno);
    let malo = admitir_con(&malo);
    let roto = admitir_con(&roto);
    let _ = fs::remove_dir_all(&base);
    ok.admitido && !malo.admitido && !roto.admitido
}

/// The NEWEST attempt of a body.
///
/// The artifacts of the parasite are never overwritten: the attempts of the
/// loop are body.rs, body.rev2.rs, body.rev3.rs...  The gate always checks
/// the newest one.
fn newest_attempt(cuerpo: &Path) -> PathBuf {
    let folder = cuerpo.parent().unwrap_or_else(|| Path::new("."));
    let nombre = cuerpo
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    if nombre.is_empty() {
        return cuerpo.to_path_buf();
    }
    let (stem, extension) = match nombre.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_string(), extension.to_string()),
        None => (nombre.clone(), String::new()),
    };
    let mut mejor: Option<(u32, PathBuf)> = None;
    for revision in 2..1000u32 {
        let candidato = if extension.is_empty() {
            folder.join(format!("{stem}.rev{revision}"))
        } else {
            folder.join(format!("{stem}.rev{revision}.{extension}"))
        };
        if !candidato.exists() {
            break;
        }
        mejor = Some((revision, candidato));
    }
    match mejor {
        Some((_, path)) => path,
        None => cuerpo.to_path_buf(),
    }
}

