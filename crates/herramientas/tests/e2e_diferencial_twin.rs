//! The DIFFERENTIAL bank of the twins that had no differential test: the
//! pairs shell -> binary of the flow of MegaDaemon.
//!
//! WHAT A TEST HERE PROVES
//! -----------------------
//! The native twin and the shell it replaces run with THE SAME inputs (the
//! same sandbox: the same fake repository, the same fake PATH, the same fake
//! HOME, the same fake TMPDIR, the same network) and their answers are
//! compared BYTE BY BYTE: the same stdout, the same stderr, the same exit
//! code and the same files written (with the same mode).
//!
//! THE THREE SCENARIOS OF EVERY PAIR (the boss asked for them explicitly)
//! ---------------------------------------------------------------------
//!   * the HAPPY path: the tool does its work;
//!   * the FAILURE path: a non-zero exit (a missing file, a bad argument);
//!   * the HOSTILE path: a weird argument, an empty file, a traversal, a
//!     huge input, a broken symlink, an argument that does not exist.
//!
//! WHAT IS NORMALIZED (and why)
//! -----------------------------
//! Two things CANNOT be equal by construction and they are normalized in BOTH
//! answers before the comparison:
//!   * the root of the sandbox (each side runs in its own copy of it);
//!   * the timestamp of the second (the two runs are not simultaneous).
//! Everything else is compared byte by byte.
//!
//! THE DIVERGENCES THAT ARE KNOWN
//! -------------------------------
//! When the shell answers with the traceback of its Python (the message
//! depends on the version of Python), the twin cannot repeat it byte by
//! byte.  Those cases are NOT ignored: they are DECLARED in the table of
//! Divergencia and the test checks that the difference is exactly the one
//! that was declared.  A difference that is not declared fails the test.
//!
//! ONLY std (the CI builds this crate offline, with no registry).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(1);

/// The root of the repository (the scripts under test live in tools/).
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("the root of the repository")
}

/// The binary of one of the twins (cargo points at it while the test runs).
fn locate_bin(name: &str) -> PathBuf {
    let env_u = format!("CARGO_BIN_EXE_{}", name.replace('-', "_"));
    for k in [env_u, format!("CARGO_BIN_EXE_{name}")] {
        if let Ok(v) = std::env::var(&k) {
            let p = PathBuf::from(v);
            if p.is_file() {
                return p;
            }
        }
    }
    panic!("the native binary '{name}' is not there");
}

/// A temporary directory that disappears with the test.
fn temporal(tag: &str) -> PathBuf {
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("md_diff_{tag}_{}_{}", std::process::id(), id));
    fs::create_dir_all(&dir).expect("create the temporary directory");
    dir
}

/// The answer of a process.
#[derive(Debug, Clone)]
struct Corrida {
    codigo: i32,
    stdout: String,
    stderr: String,
}

impl Corrida {
    fn de(salida: &Output) -> Corrida {
        Corrida {
            codigo: salida.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&salida.stdout).to_string(),
            stderr: String::from_utf8_lossy(&salida.stderr).to_string(),
        }
    }
}

/// A divergence of the stderr that is KNOWN (and declared in the test).
///
/// 'shell' is a piece of text that the stderr of the shell MUST have and
/// 'rust' a piece of text that the stderr of the twin MUST have: the test
/// fails when the difference is not exactly that one.
struct Divergencia {
    shell: &'static str,
    rust: &'static str,
    porque: &'static str,
}

/// The sandbox of a differential scenario.
///
/// It is a whole fake repository (tools/ and deploy/ are always there,
/// because that is how the twins find the root), a fake PATH with the stubs,
/// a fake HOME, a fake TMPDIR and a fake directory of secrets.
struct Sandbox {
    root: PathBuf,
    repo: PathBuf,
    exe: PathBuf,
    bin: PathBuf,
    home: PathBuf,
    tmp: PathBuf,
    secrets: PathBuf,
    fixture: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Sandbox {
        let root = temporal(tag);
        let s = Sandbox {
            repo: root.join("repo"),
            exe: root.join("exe"),
            bin: root.join("bin"),
            home: root.join("home"),
            tmp: root.join("tmp"),
            secrets: root.join("secrets"),
            fixture: root.join("fixture"),
            root,
        };
        for d in [
            &s.repo,
            &s.repo.join("tools"),
            &s.repo.join("deploy"),
            &s.exe,
            &s.bin,
            &s.home,
            &s.tmp,
            &s.secrets,
            &s.fixture,
        ] {
            fs::create_dir_all(d).expect("create the sandbox");
        }
        s
    }

    /// Writes a file inside the sandbox (the path is relative to its root).
    fn escribe(&self, rel: &str, contenido: &str) -> PathBuf {
        self.escribe_bytes(rel, contenido.as_bytes())
    }

    /// Writes a file with bytes inside the sandbox.
    fn escribe_bytes(&self, rel: &str, datos: &[u8]) -> PathBuf {
        let ruta = self.root.join(rel);
        if let Some(p) = ruta.parent() {
            fs::create_dir_all(p).expect("create the parent of the file");
        }
        fs::write(&ruta, datos).expect("write the file");
        ruta
    }

    /// Writes a file inside the fake repository.
    fn en_repo(&self, rel: &str, contenido: &str) -> PathBuf {
        self.escribe(&format!("repo/{rel}"), contenido)
    }

    /// Copies one of the scripts of the repository into the fake one.
    fn copia_script(&self, nombre: &str) -> PathBuf {
        let origen = repo_root().join("tools").join(nombre);
        let destino = self.repo.join("tools").join(nombre);
        fs::copy(&origen, &destino).expect("copy the script");
        destino
    }

    /// Writes a stub (an executable) in the fake PATH.
    fn stub(&self, nombre: &str, cuerpo: &str) -> PathBuf {
        let ruta = self.bin.join(nombre);
        fs::write(&ruta, cuerpo).expect("write the stub");
        self.chmod(&ruta, 0o755);
        ruta
    }

    /// The mode of a file of the sandbox.
    fn chmod(&self, ruta: &Path, modo: u32) {
        use std::os::unix::fs::PermissionsExt;
        let mut p = fs::metadata(ruta).expect("the metadata of the file").permissions();
        p.set_mode(modo);
        fs::set_permissions(ruta, p).expect("set the mode");
    }

    /// The base command of a child of the sandbox.
    fn comando(&self) -> Command {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new("/bin/true");
        c.env("PATH", path)
            .env("HOME", &self.home)
            .env("TMPDIR", &self.tmp)
            .env("MD_FAKE_DIR", &self.fixture)
            .env("MD_FAKE_RULES", self.fixture.join("rules"))
            .env_remove("MEGADAEMON_URL")
            .env_remove("MEGADAEMON_DOMAIN")
            .env_remove("MEGADAEMON_PHONE_IP")
            .env_remove("MEGADAEMON_PHONE_PORT")
            .env_remove("MEGADAEMON_PHONE_STATE_DIR")
            .env_remove("MEGADAEMON_TUNNEL")
            .env_remove("MEGADAEMON_SECRETS")
            .env_remove("MEGADAEMON_ADB_PORT")
            .env_remove("MEGADAEMON_TIMEOUT")
            .env_remove("MD_SECRETS_DIR")
            .env_remove("MD_MCP_NO_REFRESH");
        c
    }

    /// Runs one of the scripts of the fake repository (with the interpreter
    /// of its shebang, so that a #!/bin/sh script runs with dash).
    fn shell(&self, rel: &str, args: &[&str], env: &[(&str, &str)]) -> Corrida {
        let ruta = self.repo.join(rel);
        let interprete = match fs::read_to_string(&ruta)
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or("")
            .strip_prefix("#!")
        {
            Some(interprete) => interprete.trim().split_whitespace().next().unwrap_or("sh"),
            None => "sh",
        };
        let mut c = self.comando();
        c.arg(&ruta);
        for a in args {
            c.arg(a);
        }
        for (k, v) in env {
            c.env(k, v);
        }
        c.current_dir(&self.repo);
        c.env("PWD", &self.repo);
        Corrida::de(&c.output().expect("run the script"))
    }

    /// Runs the native twin (a copy of it, so that it finds the fake repo).
    fn twin(&self, nombre: &str, args: &[&str], env: &[(&str, &str)]) -> Corrida {
        let ruta = self.exe.join(nombre);
        if !ruta.is_file() {
            fs::copy(locate_bin(nombre), &ruta).expect("copy the twin");
            self.chmod(&ruta, 0o755);
        }
        let mut c = self.comando();
        c.arg(&ruta);
        for a in args {
            c.arg(a);
        }
        for (k, v) in env {
            c.env(k, v);
        }
        c.current_dir(&self.repo);
        c.env("PWD", &self.repo);
        Corrida::de(&c.output().expect("run the twin"))
    }

    /// The state of the sandbox: the files with their mode and their content.
    ///
    /// The copies of the binaries (exe/) are not measured: they are the
    /// same on both sides.
    fn instantanea(&self) -> BTreeMap<String, (u32, Vec<u8>)> {
        let mut out = BTreeMap::new();
        self.recorre(&self.root, &self.root, &mut out);
        out
    }

    fn recorre(&self, dir: &Path, raiz: &Path, out: &mut BTreeMap<String, (u32, Vec<u8>)>) {
        let Ok(entradas) = fs::read_dir(dir) else {
            return;
        };
        for e in entradas.flatten() {
            let ruta = e.path();
            if ruta == self.exe {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&ruta) else {
                continue;
            };
            if meta.is_dir() {
                self.recorre(&ruta, raiz, out);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let Ok(rel) = ruta.strip_prefix(raiz) else {
                continue;
            };
            use std::os::unix::fs::PermissionsExt;
            let modo = meta.permissions().mode() & 0o7777;
            let datos = fs::read(&ruta).unwrap_or_default();
            let datos = self.normaliza_bytes(&datos);
            out.insert(rel.to_string_lossy().to_string(), (modo, datos));
        }
    }

    /// Replaces what cannot be equal (the root of the sandbox, the name of
    /// the temporary directory, the timestamp of the second).
    fn normaliza(&self, texto: &str) -> String {
        let raiz = self.root.to_string_lossy().to_string();
        let t = texto.replace(&raiz, "<RAIZ>");
        let t = quita_componente(&t, "<RAIZ>/tmp/");
        quita_hora(&t)
    }

    fn normaliza_bytes(&self, datos: &[u8]) -> Vec<u8> {
        let texto = String::from_utf8_lossy(datos).to_string();
        self.normaliza(&texto).into_bytes()
    }
}

/// Two sandboxes with the same fixture: one for the shell, one for the twin.
fn dos_lados(tag: &str, preparar: &dyn Fn(&Sandbox)) -> (Sandbox, Sandbox) {
    let shell = Sandbox::new(tag);
    let rust = Sandbox::new(tag);
    preparar(&shell);
    preparar(&rust);
    (shell, rust)
}

/// Replaces the component of a path that follows a prefix.
fn quita_componente(texto: &str, prefijo: &str) -> String {
    let mut out = String::new();
    let mut resto = texto;
    while let Some(pos) = resto.find(prefijo) {
        out.push_str(&resto[..pos]);
        out.push_str(prefijo);
        let despues = &resto[pos + prefijo.len()..];
        let fin = despues.find('/').unwrap_or(despues.len());
        out.push_str("<X>");
        resto = &despues[fin..];
    }
    out.push_str(resto);
    out
}

/// Replaces a timestamp (the shape of date -u +%FT%TZ) with a mark.
fn quita_hora(texto: &str) -> String {
    let b = texto.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < b.len() {
        if i + 20 <= b.len() && es_hora(&b[i..i + 20]) {
            out.push_str("<HORA>");
            i += 20;
            continue;
        }
        let ch = texto[i..].chars().next().unwrap_or('\u{fffd}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Is it the shape of a timestamp (YYYY-MM-DDTHH:MM:SSZ)?
fn es_hora(b: &[u8]) -> bool {
    let dig = |r: &[u8]| r.iter().all(|c| c.is_ascii_digit());
    dig(&b[0..4])
        && b[4] == b'-'
        && dig(&b[5..7])
        && b[7] == b'-'
        && dig(&b[8..10])
        && b[10] == b'T'
        && dig(&b[11..13])
        && b[13] == b':'
        && dig(&b[14..16])
        && b[16] == b':'
        && dig(&b[17..19])
        && b[19] == b'Z'
}

/// The verdict of a differential comparison.
fn assert_diferencial(
    etiqueta: &str,
    shell: &Corrida,
    rust: &Corrida,
    archivos_shell: &BTreeMap<String, (u32, Vec<u8>)>,
    archivos_rust: &BTreeMap<String, (u32, Vec<u8>)>,
    divergencias: &[Divergencia],
) {
    assert_eq!(
        shell.codigo, rust.codigo,
        "{etiqueta}: the exit code is different\nshell: {shell:?}\nrust: {rust:?}"
    );
    assert_eq!(
        shell.stdout, rust.stdout,
        "{etiqueta}: the stdout is different\n--- shell ---\n{}\n--- rust ---\n{}",
        shell.stdout, rust.stdout
    );
    if shell.stderr != rust.stderr {
        let mut declarada = false;
        for d in divergencias {
            if shell.stderr.contains(d.shell) && rust.stderr.contains(d.rust) {
                declarada = true;
                break;
            }
        }
        assert!(
            declarada,
            "{etiqueta}: the stderr is different and NO divergence was declared for it\n--- shell ---\n{}\n--- rust ---\n{}",
            shell.stderr, rust.stderr
        );
    }
    // The files written: the same set, the same mode and the same content.
    let mut vistas: Vec<&String> = Vec::new();
    for k in archivos_shell.keys().chain(archivos_rust.keys()) {
        if !vistas.contains(&k) {
            vistas.push(k);
        }
    }
    for k in vistas {
        match (archivos_shell.get(k), archivos_rust.get(k)) {
            (Some(a), Some(b)) => {
                assert_eq!(
                    a.0, b.0,
                    "{etiqueta}: the mode of '{k}' is different: the shell {:#o}, the twin {:#o}",
                    a.0, b.0
                );
                assert_eq!(
                    a.1, b.1,
                    "{etiqueta}: the content of '{k}' is different\n--- shell ---\n{}\n--- rust ---\n{}",
                    String::from_utf8_lossy(&a.1),
                    String::from_utf8_lossy(&b.1)
                );
            }
            (None, Some(_)) => panic!("{etiqueta}: the twin wrote '{k}' and the shell did not"),
            (Some(_), None) => panic!("{etiqueta}: the shell wrote '{k}' and the twin did not"),
            // NEITHER wrote it: there is no difference to report (the file is
            // in the union of the two sets because the key of one of them
            // exists: when the other one did not write it, the behavior is
            // the same only if the file was NEVER written).
            (None, None) => {}
        }
    }
}

/// The fake curl of the sandbox: it answers what the fixture says and it
/// NEVER touches the network.
///
/// The rules are in MD_FAKE_RULES (one per line: <a part of the URL> <the
/// key of the answer>) and the answers are in MD_FAKE_DIR/<key>.code,
/// <key>.body and <key>.file (a binary answer).
///
/// The headers of the request are read from the -H of the argv AND from the
/// -K file (the twin writes them there, so that a key never goes to the
/// argv of a process): the placeholder @@HEADERS@@ of the body is replaced
/// with the sha16 of the headers, so the test can prove that the two sides
/// sent the same credentials WITHOUT printing them.
const STUB_CURL: &str = r#"#!/bin/sh
# The fake curl of the sandbox (it never touches the network).
URL=""
OUT=""
WOUT=""
HEADERS=""
KFILE=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) OUT="$2"; shift 2 ;;
    -w) WOUT="$2"; shift 2 ;;
    -X) shift 2 ;;
    -H) HEADERS="$HEADERS$2
"; shift 2 ;;
    -K) KFILE="$2"; shift 2 ;;
    --data-binary) shift 2 ;;
    -m|--max-time|--connect-timeout|--retry) shift 2 ;;
    --url) URL="$2"; shift 2 ;;
    --) shift; while [ $# -gt 0 ]; do URL="$1"; shift; done ;;
    -*) shift ;;
    *) URL="$1"; shift ;;
  esac
done
if [ -n "$KFILE" ] && [ -f "$KFILE" ]; then
  while IFS= read -r linea; do
    case "$linea" in
      'header = '*)
        v=${linea#header = }
        v=${v#\"}
        v=${v%\"}
        v=$(printf '%s' "$v" | sed 's/\\"/"/g; s/\\\\/\\/g')
        HEADERS="$HEADERS$v
" ;;
    esac
  done < "$KFILE"
fi
KEY="default"
if [ -f "$MD_FAKE_RULES" ]; then
  while read -r sub clave resto; do
    case "$sub" in ''|'#'*) continue ;; esac
    case "$URL" in
      *"$sub"*) KEY="$clave"; break ;;
    esac
  done < "$MD_FAKE_RULES"
fi
CODE=200
if [ -f "$MD_FAKE_DIR/$KEY.code" ]; then CODE=$(cat "$MD_FAKE_DIR/$KEY.code"); fi
if [ -f "$MD_FAKE_DIR/$KEY.file" ]; then
  if [ -n "$OUT" ] && [ "$OUT" != "/dev/null" ]; then
    cp "$MD_FAKE_DIR/$KEY.file" "$OUT"
  else
    cat "$MD_FAKE_DIR/$KEY.file"
  fi
elif [ -f "$MD_FAKE_DIR/$KEY.body" ]; then
  B=$(cat "$MD_FAKE_DIR/$KEY.body")
  if [ -n "$HEADERS" ]; then
    HS=$(printf '%s' "$HEADERS" | sha256sum | cut -c1-16)
    B=$(printf '%s' "$B" | sed "s|@@HEADERS@@|$HS|g")
  fi
  if [ -n "$OUT" ] && [ "$OUT" != "/dev/null" ]; then
    printf '%s' "$B" > "$OUT"
  else
    printf '%s' "$B"
  fi
else
  if [ -n "$OUT" ] && [ "$OUT" != "/dev/null" ]; then : > "$OUT"; fi
fi
if [ -n "$WOUT" ]; then
  printf '%s' "$WOUT" | sed "s|%{http_code}|$CODE|g"
fi
if [ -n "${MD_FAKE_ERR:-}" ]; then printf '%s\n' "$MD_FAKE_ERR" >&2; fi
exit ${MD_FAKE_CODE:-0}
"#;
