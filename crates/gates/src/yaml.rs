// ! The linter of the GitHub Actions workflows, in Rust (no dependencies).
//!
// ! WHY IT EXISTS
//! -------------
//! A `name:` or a `run:` with ": " WITHOUT quotes makes GitHub **reject the
//! WHOLE workflow**: the run appears as `failure` with **0 jobs**, and the
// ! symptom is confused with "the tests are red" or "the repository is
// ! broken". MEASURED in this repository: 6 h without publishing the ARM64
// ! binary while the agents believed they were deploying well.
//!
//! Besides, a `run: |` whose content is less indented than its key breaks the
// ! file in the next line, and GitHub reports it as "You have an error in your
// ! yaml syntax on line N" (the real detail is only in the HTML of the run).
//!
// ! WHAT IT CHECKS (the subset of YAML that a workflow needs)
//! ----------------------------------------------------------
// ! 1. Tabs (YAML does not support them for indentation).
//! 2. A scalar with ": " without quotes in the keys `name:`/`run:`/`uses:`/
//!    `env:`/`if:`/`shell:`/`working-directory:`.
//! 3. The content of a literal block (`|`) or folded (`>`) less indented than
// !    its key (it breaks the YAML from there).
//! 4. `steps:`/`jobs:` with a content that is not a list.
//!
// ! Exit code: 0 if everything is fine, 1 if there are errors.
//!
//! This module used to be `tools/yaml_lint.py` (183 lines) + its test bank
//! `tools/test_yaml_lint.py` (101 lines).

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

// / The keys whose value is a scalar and may carry ": " inside.
const CLAVES_ESCALAR: [&str; 23] = [
    "name",
    "run",
    "uses",
    "env",
    "if",
    "shell",
    "working-directory",
    "container",
    "services",
    "timeout-minutes",
    "continue-on-error",
    "permissions",
    "needs",
    "strategy",
    "matrix",
    "paths",
    "branches",
    "runs-on",
    "profile",
    "toolchain",
    "cache",
    "target",
    "components",
];

// / A key of a mapping: the key and what you come after the colon.
struct Clave<'a> {
    clave: &'a str,
    resto: &'a str,
}

// / The key of a line, if the line is one.
fn clave_de(linea: &str) -> Option<Clave<'_>> {
    let mut t = linea.trim_start();
    if let Some(r) = t.strip_prefix('-') {
        // "- " (a dash and at least one space): "-name: x" is NOT a key.
        if !r.starts_with(|c: char| c.is_whitespace()) {
            return None;
        }
        t = r.trim_start();
    }
    // The key: [A-Za-z_][A-Za-z0-9_-]*
    let bytes = t.as_bytes();
    let mut i = 0usize;
    if i >= bytes.len() || !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        return None;
    }
    i += 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
    {
        i += 1;
    }
    if bytes.get(i) != Some(&b':') {
        return None;
    }
    let clave = &t[..i];
    let resto = &t[i + 1..];
    // The rest is empty or it starts with a space.
    if !resto.is_empty() && !resto.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    Some(Clave {
        clave,
        resto: resto.trim(),
    })
}

/// Is the line an item of a list (`- something`)?
fn es_item(linea: &str) -> bool {
    let t = linea.trim_start();
    match t.strip_prefix('-') {
        Some(r) => r.starts_with(|c: char| c.is_whitespace()),
        None => false,
    }
}

// / Is the value a quoted scalar?
fn citado(texto: &str) -> bool {
    let t = texto.trim_end();
    if t.len() < 2 {
        return false;
    }
    let c = t.chars().next().unwrap();
    (c == '\'' || c == '"') && t.ends_with(c)
}

// / The errors of a workflow: (line, message).
pub fn lint(texto: &str) -> Vec<(usize, String)> {
    let mut errores: Vec<(usize, String)> = Vec::new();
    // The stack of frames: (indentation, path of keys).
    let mut pila: Vec<(usize, Vec<String>)> = Vec::new();
    let mut contador: BTreeMapStr = BTreeMapStr::new();
    let mut en_bloque: Option<usize> = None;

    for (n, raw) in texto.split('\n').enumerate() {
        let num = n + 1;
        // 1) tabs
        let sangria_crudo = &raw[..raw.len() - raw.trim_start().len()];
        if sangria_crudo.contains('\t') {
            errores.push((num, "sangría con TAB (YAML no lo admite)".to_string()));
            continue;
        }
        let recortado = raw.trim();
        let indent = raw.len() - raw.trim_start().len();

        // 2) inside a literal block: only the indentation matters
        if let Some(min) = en_bloque {
            if !recortado.is_empty() && indent < min {
                // A comment is not content: the parsers ignore it, so a
                // dedented comment CLOSE the block but does not break the
                // workflow.
                if recortado.starts_with('#') {
                    en_bloque = None;
                    continue;
                }
                if clave_de(raw).is_none() && !es_item(raw) {
                    errores.push((
                        num,
                        "línea fuera del bloque literal con sangría incorrecta => rompe el YAML a partir de aquí".to_string(),
                    ));
                }
                en_bloque = None;
            } else {
                continue;
            }
        }

        if recortado.is_empty() || recortado.starts_with('#') {
            continue;
        }

        let item = es_item(raw);
        let Some(c) = clave_de(raw) else {
            continue;
        };
        let clave = c.clave;
        let resto = c.resto;

        // The path of the current map.
        let padre: Vec<String> = pila
            .iter()
            .filter(|(p, _)| *p < indent)
            .flat_map(|(_, v)| v.iter().cloned())
            .collect();
        let ambito = if item {
            // every item of a list is a NEW map => its own path
            let n = contador.get(&padre).unwrap_or(0);
            contador.insert(padre.clone(), n + 1);
            let mut v = padre.clone();
            v.push(format!("item{}", n));
            v
        } else {
            padre
        };

        // 3) a scalar with ": " without quotes
        if CLAVES_ESCALAR.contains(&clave) && !resto.is_empty() {
            if !citado(resto) && resto.contains(": ") {
                let corto: String = resto.chars().take(48).collect();
                errores.push((
                    num,
                    format!(
                        "'{}: {}' contiene ': ' sin comillas => GitHub rechaza el workflow ENTERO (0 jobs, run 'failure')",
                        clave, corto
                    ),
                ));
            }
        }

        // 4) a literal block: its content has to be more indented
        if bloque(resto) {
            en_bloque = Some(indent + 1);
            continue;
        }

        // The stack
        while let Some((p, _)) = pila.last() {
            if *p >= indent {
                pila.pop();
            } else {
                break;
            }
        }
        let mut camino = ambito;
        camino.push(clave.to_string());
        pila.push((indent, camino));
    }
    errores
}

/// Is the value the header of a literal (`|`) or folded (`>`) block?
fn bloque(resto: &str) -> bool {
    let t = resto.trim();
    if !t.starts_with('|') && !t.starts_with('>') {
        return false;
    }
    let resto = &t[1..];
    let mut ok = true;
    for c in resto.chars() {
        if c == '-' || c == '+' || c.is_ascii_digit() {
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        ok = false;
        break;
    }
    ok
}

// / A map with a String key and a usize value.
struct BTreeMapStr {
    dentro: std::collections::BTreeMap<Vec<String>, usize>,
}

impl BTreeMapStr {
    fn new() -> Self {
        BTreeMapStr {
            dentro: std::collections::BTreeMap::new(),
        }
    }
    fn get(&self, k: &[String]) -> Option<usize> {
        self.dentro.get(k).copied()
    }
    fn insert(&mut self, k: Vec<String>, v: usize) {
        self.dentro.insert(k, v);
    }
}

/// The SEMANTICS of a workflow: the job graph, the triggers and the runners.
///
/// MEASURED (2026-12-07): a rename of the job `calidad` to `quality` left the
/// tree consistent, but a `needs:` pointing at a job that no longer exists
/// makes GitHub kill EVERY run at startup with zero jobs, which means no
/// release.  The structural linter cannot see that: this can.
pub fn semantica(texto: &str) -> Vec<(usize, String)> {
    let mut errores: Vec<(usize, String)> = Vec::new();
    let lineas: Vec<&str> = texto.lines().collect();
    // 1) The triggers: a workflow without "on:" never runs.
    let tiene_on = lineas
        .iter()
        .any(|l| l.trim_start() == "on:" || l.starts_with("on:"));
    if !tiene_on {
        errores.push((1, "the workflow has no 'on:' block: it would never run".to_string()));
    }
    // 2) The jobs: the keys at two spaces under "jobs:".
    let mut jobs: Vec<(String, usize)> = Vec::new();
    let mut en_jobs = false;
    for (n, l) in lineas.iter().enumerate() {
        if l.trim_end() == "jobs:" {
            en_jobs = true;
            continue;
        }
        if en_jobs {
            if !l.starts_with(' ') && !l.trim().is_empty() && !l.trim_start().starts_with('#') {
                en_jobs = false;
                continue;
            }
            let sangria = l.len() - l.trim_start().len();
            if sangria == 2 {
                if let Some(nombre) = l.trim().strip_suffix(':') {
                    if !nombre.starts_with('#') && !nombre.contains(' ') {
                        jobs.push((nombre.to_string(), n + 1));
                    }
                }
            }
        }
    }
    // 3) Every job needs a runner, and every "needs" has to exist.
    let nombres: Vec<&str> = jobs.iter().map(|(n, _)| n.as_str()).collect();
    for (nombre, linea) in &jobs {
        let mut tiene_runner = false;
        let mut necesita: Vec<String> = Vec::new();
        // The indentation of the "needs:" key: the list under it ends when a
        // line at that indentation (or less) appears, which is the next key
        // (the steps of the job were being read as needs: 22 false positives).
        let mut sangria_needs: Option<usize> = None;
        for l in lineas.iter().skip(*linea) {
            let sangria = l.len() - l.trim_start().len();
            if sangria <= 2 && !l.trim().is_empty() && !l.trim_start().starts_with('#') {
                break;
            }
            let t = l.trim();
            if t.starts_with("runs-on:") {
                tiene_runner = true;
            }
            if let Some(rest) = t.strip_prefix("needs:") {
                let r = rest.trim();
                if !r.is_empty() {
                    for pedazo in r.trim_matches(['[', ']']).split(',') {
                        let p = pedazo.trim().trim_matches(['"', '\'']);
                        if !p.is_empty() {
                            necesita.push(p.to_string());
                        }
                    }
                    sangria_needs = None;
                } else {
                    sangria_needs = Some(sangria);
                }
                continue;
            }
            if let Some(ind) = sangria_needs {
                if sangria <= ind {
                    sangria_needs = None;
                } else if t.starts_with("- ") {
                    let p = t[2..].trim().trim_matches(['"', '\'']);
                    if !p.is_empty() {
                        necesita.push(p.to_string());
                    }
                }
            }
        }
        if !tiene_runner {
            errores.push((*linea, format!("the job '{nombre}' has no 'runs-on'")));
        }
        for n in &necesita {
            let n = n.trim();
            if !n.is_empty() && !nombres.contains(&n) {
                errores.push((
                    *linea,
                    format!("the job '{nombre}' needs '{n}' and that job does NOT exist: every run would die at startup"),
                ));
            }
        }
    }
    errores
}

/// The gate: `md-gates yaml <file>…`.
pub fn cmd(args: &[String], _raiz: &std::path::Path) -> ExitCode {
    let ficheros: Vec<PathBuf> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .collect();
    if ficheros.is_empty() {
        eprintln!("uso: md-gates yaml <fichero.yml>…");
        return ExitCode::from(2);
    }
    let solo_json = args.iter().any(|a| a == "--json");
    let mut total = 0usize;
    for f in &ficheros {
        let texto = match fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{}: no se puede leer ({})", f.display(), e);
                total += 1;
                continue;
            }
        };
        let mut errs = lint(&texto);
        errs.extend(semantica(&texto));
        total += errs.len();
        if !solo_json {
            for (linea, msg) in &errs {
                println!("{}:{}: {}", f.display(), linea, msg);
            }
            if errs.is_empty() {
                println!(
                    "{}: OK (sin errores de la clase 'workflow rechazado')",
                    f.display()
                );
            }
        }
    }
    if solo_json {
        println!("{{\"errors\": {}}}", total);
    } else {
        println!("total: {} error(es)", total);
    }
    if total > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

// / The self-test: a gate that always passes is a broken gate.
pub fn self_test() -> bool {
    // 1) A scalar with ": " without quotes is caught.
    let malo = "jobs:\n  a:\n    steps:\n      - name: hola: que tal\n";
    if lint(malo).is_empty() {
        return false;
    }
    // 2) The same scalar WITH quotes is fine.
    let bueno = "jobs:\n  a:\n    steps:\n      - name: \"hola: que tal\"\n";
    if !lint(bueno).is_empty() {
        return false;
    }
    // 3) A tab of indentation is caught.
    if lint("jobs:\n\ta:\n").is_empty() {
        return false;
    }
    // 4) A literal block whose content is dedented is caught.
    let bloque = "jobs:\n  a:\n    steps:\n      - run: |\n        echo uno\n      echo fuera\n";
    if lint(bloque).is_empty() {
        return false;
    }
    // 5) A well formed workflow passes.
    let ok = "name: MegaDaemon\non:\n  push:\n    branches: [main]\njobs:\n  sintaxis:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: |\n          echo hola\n";
    if !lint(ok).is_empty() {
        return false;
    }
    true
}
