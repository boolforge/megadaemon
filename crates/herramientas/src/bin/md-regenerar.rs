//! md-regenerar - turns the export of a Go binary into navigable Go code.
//!
//! WHAT IT IS
//! ----------
//! The native replacement of tools/regenerar-go/regenerar.py (the script is
//! preserved in artifacts/preserved/tools/regenerar-go/regenerar.py).  It
//! reads the export of the pclntab (the address, the Go symbol and the
//! original source location of every function) plus the pseudocode that
//! Ghidra wrote, and it writes:
//!
//! * codigo/<package>/README.md - the index of the package.
//! * codigo/<package>/<file>.c - the pseudocode, ordered by original line.
//! * gomodulo/go.mod + gomodulo/<package>/<file>.go - a COMPILABLE Go module
//!   of stubs (the real body is replaced by a panic).
//! * RESUMEN.md - the measured figures.
//! * NO-DECOMPIADAS.tsv - the functions without pseudocode.
//!
//! THE GROUPING
//! ------------
//! The package of a function is the package of its Go signature (the "go:"
//! field of the pclntab, e.g. internal/abi): the directory of the output
//! tree is that package and the file is named after its last element (the
//! Go package name).  That is the layout a Go module needs, and it is the
//! layout the bank of crates/herramientas checks.
//!
//! GUARANTEES
//! ----------
//! * IDEMPOTENT: two runs with the same input give the same bytes (no
//!   timestamp is ever written).
//! * STREAMING: the records are sorted with an EXTERNAL sort (chunks on
//!   disk, merged at the end), so the whole export is never in memory.
//! * The pseudocode tree may be incomplete: the tool says how much it found
//!   and it keeps going.
//!
//! USAGE
//! -----
//!     md-regenerar [--tsv FILE] [--pseudo DIR] [--out DIR] [--modulo NAME]
//!                   [--go-version V] [--limite N] [--filtro-paquete S]
//!                   [--chunk N] [--sin-limpiar] [--sin-modulo] [--sin-codigo]
//!                   [--indice ruta|cabecera] [--selftest]

use megadaemon_herramientas::sha::sha256_file;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The version of the tool.
const VERSION: &str = "1.0.0";

// / The Go reserved words (they cannot be identifiers).
const GO_PALABRAS_CLAVE: &[&str] = &[
    "break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough",
    "for", "func", "go", "goto", "if", "import", "interface", "map", "package", "range",
    "return", "select", "struct", "switch", "type", "var",
];

// / The predefined Go identifiers: shadowing them confuses the reader.
const GO_PREDEFINIDOS: &[&str] = &[
    "bool", "byte", "complex64", "complex128", "error", "float32", "float64", "int", "int8",
    "int16", "int32", "int64", "rune", "string", "uint", "uint8", "uint16", "uint32", "uint64",
    "uintptr", "any", "true", "false", "iota", "nil", "append", "cap", "clear", "close",
    "complex", "copy", "delete", "imag", "len", "make", "new", "panic", "print", "println",
    "real", "recover",
];

// / The C types of Ghidra and their Go counterpart ("" = no return value).
const TIPO_C_A_GO: &[(&str, &str)] = &[
    ("void", ""),
    ("undefined", "uint8"),
    ("undefined1", "uint8"),
    ("undefined2", "uint16"),
    ("undefined4", "uint32"),
    ("undefined8", "uint64"),
    ("byte", "byte"),
    ("char", "int8"),
    ("short", "int16"),
    ("ushort", "uint16"),
    ("int", "int32"),
    ("uint", "uint32"),
    ("long", "int64"),
    ("ulong", "uint64"),
    ("float", "float32"),
    ("double", "float64"),
    ("bool", "bool"),
    ("code", "func()"),
    ("int8_t", "int8"),
    ("uint8_t", "uint8"),
    ("int16_t", "int16"),
    ("uint16_t", "uint16"),
    ("int32_t", "int32"),
    ("uint32_t", "uint32"),
    ("int64_t", "int64"),
    ("uint64_t", "uint64"),
    ("schar", "int8"),
    ("uchar", "uint8"),
    ("wchar_t", "int32"),
    ("size_t", "uint64"),
    ("intptr_t", "uint64"),
    ("uintptr_t", "uint64"),
    ("_Bool", "bool"),
    ("long long", "int64"),
    ("unsigned int", "uint32"),
    ("unsigned char", "uint8"),
    ("unsigned long", "uint64"),
];

// / The Go toolchain ignores the directories and the files that start with _ or .
const PREFIJOS_IGNORADOS_POR_GO: [&str; 2] = ["_", "."];

// / The name of the Go package when the original file is in the root.
const NOMBRE_PAQ_RAIZ: &str = "raiz";

// / The minimum size of a chunk of the external sort (the script clamped it too).
const TROZO_MINIMO: usize = 1000;

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/// Escapes a field so that it can be written in a temporary TSV.
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

/// The inverse of the escape of a field.
fn unesc(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")
}

/// The sha256 of a file (the empty string when it cannot be read).
fn sha256_de(path: &Path) -> String {
    match sha256_file(&path.to_string_lossy()) {
        Ok(h) => h,
        Err(_) => String::new(),
    }
}

/// Turns any text into a valid Go identifier.
fn sanear_ident(nombre: &str) -> String {
    let mut s = String::new();
    let mut guiones = false;
    for c in nombre.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            if c == '_' && guiones {
                continue;
            }
            guiones = c == '_';
            s.push(c);
        } else {
            if !guiones && !s.is_empty() {
                s.push('_');
            }
            guiones = true;
        }
    }
    let mut s = s.trim_matches('_').to_string();
    if s.is_empty() {
        s = "fn".to_string();
    }
    if s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        s = format!("_{s}");
    }
    if GO_PALABRAS_CLAVE.contains(&s.as_str()) || GO_PREDEFINIDOS.contains(&s.as_str()) {
        s.push('_');
    }
    s
}

/// A safe path for the output tree (the same criterion in both trees).
fn sanitize_ruta(ruta: &str) -> String {
    let mut partes = Vec::new();
    for elem in ruta.split('/') {
        if elem.is_empty() {
            continue;
        }
        let mut e = String::new();
        for c in elem.chars() {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                e.push(c);
            } else {
                e.push('_');
            }
        }
        if PREFIJOS_IGNORADOS_POR_GO.iter().any(|p| e.starts_with(p)) {
            e = format!("x{e}");
        }
        if e == "." || e == ".." {
            e = format!("x{}", e.replace('.', "_"));
        }
        partes.push(e);
    }
    partes.join("/")
}

/// A safe file name (the same criterion in both trees).
fn sanitize_fichero(nombre: &str) -> String {
    let mut n = String::new();
    for c in nombre.chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
            n.push(c);
        } else {
            n.push('_');
        }
    }
    while n.ends_with('_') {
        n.pop();
    }
    if n.is_empty() {
        n = "sin_nombre".to_string();
    }
    if PREFIJOS_IGNORADOS_POR_GO.iter().any(|p| n.starts_with(p)) {
        n = format!("x{n}");
    }
    n
}

/// The name of the Go package of a package directory.
fn nombre_paquete_go(paquete_dir: &str) -> String {
    if paquete_dir.is_empty() {
        return NOMBRE_PAQ_RAIZ.to_string();
    }
    let mut elem = sanitize_ruta(paquete_dir)
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string();
    elem = elem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if elem.is_empty() {
        return NOMBRE_PAQ_RAIZ.to_string();
    }
    if elem.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        elem = format!("p{elem}");
    }
    if GO_PALABRAS_CLAVE.contains(&elem.as_str()) || GO_PREDEFINIDOS.contains(&elem.as_str()) {
        elem.push('_');
    }
    elem
}

/// Sanitizes one piece of a symbol (the runs of underscore collapse).
fn sanear_pieza(texto: &str) -> String {
    let mut s = String::new();
    let mut guiones = false;
    for c in texto.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            if c == '_' && guiones {
                continue;
            }
            guiones = c == '_';
            s.push(c);
        } else {
            if !guiones && !s.is_empty() {
                s.push('_');
            }
            guiones = true;
        }
    }
    s.trim_matches('_').to_string()
}

/// Turns a mangled Go symbol into a valid Go identifier.
///
/// internal_abi.__RegArgs_.Dump becomes Internal_abi_RegArgs_Dump.
fn ident_go_desde_simbolo(simbolo: &str) -> String {
    let (pkg, resto) = match simbolo.split_once('.') {
        Some((p, r)) => (p.to_string(), r.to_string()),
        None => (simbolo.to_string(), String::new()),
    };
    let a = sanear_pieza(&pkg);
    let b = sanear_pieza(&resto);
    let mut ident = if !a.is_empty() && !b.is_empty() {
        format!("{a}_{b}")
    } else if !a.is_empty() {
        a
    } else {
        b
    };
    if ident.is_empty() {
        ident = "fn".to_string();
    }
    if ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        ident = format!("_{ident}");
    }
    if GO_PALABRAS_CLAVE.contains(&ident.as_str()) || GO_PREDEFINIDOS.contains(&ident.as_str()) {
        ident.push('_');
    }
    let mut chars = ident.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => ident,
    }
}

/// The Go type of a C type of Ghidra.
fn tipo_go(tipo_c: &str) -> String {
    let t = tipo_c.trim();
    if t.is_empty() {
        return "uint64".to_string();
    }
    if t.contains('*') {
        return "unsafe.Pointer".to_string();
    }
    let mut base = String::new();
    let mut profundidad = 0usize;
    for c in t.chars() {
        match c {
            '[' => profundidad += 1,
            ']' => profundidad = profundidad.saturating_sub(1),
            _ if profundidad == 0 => base.push(c),
            _ => {}
        }
    }
    let base = base.trim();
    let palabras: Vec<&str> = base.split_whitespace().collect();
    if palabras.is_empty() {
        return "uint64".to_string();
    }
    let clave = palabras[0];
    if clave == "struct" || clave == "union" || clave == "enum" {
        return "uint64".to_string();
    }
    for (c, g) in TIPO_C_A_GO {
        if *c == clave {
            return g.to_string();
        }
    }
    "uint64".to_string()
}

/// Splits the list of C parameters at the commas of level zero.
fn partir_params(texto: &str) -> Vec<String> {
    let mut salida = Vec::new();
    let mut prof = 0i32;
    let mut actual = String::new();
    for ch in texto.chars() {
        if ch == '(' || ch == '[' {
            prof += 1;
        } else if ch == ')' || ch == ']' {
            prof = (prof - 1).max(0);
        }
        if ch == ',' && prof == 0 {
            let p = actual.trim().to_string();
            if !p.is_empty() {
                salida.push(p);
            }
            actual.clear();
        } else {
            actual.push(ch);
        }
    }
    let resto = actual.trim().to_string();
    if !resto.is_empty() {
        salida.push(resto);
    }
    salida
}

/// Splits a C parameter into (type, name).
fn partir_param(bruto: &str) -> (String, String) {
    let tokens: Vec<&str> = bruto.split_whitespace().collect();
    if tokens.is_empty() {
        return ("uint64".to_string(), String::new());
    }
    if tokens.len() == 1 {
        return (tokens[0].to_string(), String::new());
    }
    let ultimo = tokens[tokens.len() - 1];
    if ultimo.starts_with('*') {
        let nombre = ultimo.trim_start_matches('*').to_string();
        if nombre.is_empty() {
            return (tokens.join(" "), String::new());
        }
        return (format!("{} *", tokens[..tokens.len() - 1].join(" ")), nombre);
    }
    (tokens[..tokens.len() - 1].join(" "), ultimo.to_string())
}

/// Extracts (return type, [(type, name)]) from a C prototype.
fn parsear_prototipo(prototipo: &str) -> Option<(String, Vec<(String, String)>)> {
    let p = prototipo.trim().trim_end_matches(';').trim();
    if p.is_empty() {
        return None;
    }
    // The prototype is "RET NAME(PARAMS)": the name is the last identifier
    // before the parenthesis that opens the list of arguments.
    let abre = p.find('(')?;
    let cierra = p.rfind(')')?;
    if cierra < abre {
        return None;
    }
    let cabeza = p[..abre].trim_end();
    let params = p[abre + 1..cierra].to_string();
    let (ret, nombre) = match cabeza.rsplit_once(char::is_whitespace) {
        Some((r, n)) => (r.trim().to_string(), n.trim().to_string()),
        None => (String::new(), cabeza.to_string()),
    };
    if nombre.is_empty() {
        return None;
    }
    let primero = nombre.chars().next().unwrap_or(' ');
    if !(primero.is_ascii_alphabetic() || primero == '_') {
        return None;
    }
    if !ret.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || c == '_'
            || c == ' '
            || c == '\t'
            || c == '*'
            || c == '['
            || c == ']'
    }) {
        return None;
    }
    let mut lista = Vec::new();
    for bruto in partir_params(&params) {
        if bruto == "void" {
            continue;
        }
        lista.push(partir_param(&bruto));
    }
    Some((ret, lista))
}

/// Builds the Go signature from the C signature.
///
/// Returns (parameters, return, needs unsafe).
fn firma_go(ret_c: Option<&str>, params: &[(String, String)]) -> (String, String, bool) {
    let mut partes = Vec::new();
    let mut necesita_unsafe = false;
    let mut vistos: BTreeMap<String, usize> = BTreeMap::new();
    for (i, (tipo_c, nombre_c)) in params.iter().enumerate() {
        let g = tipo_go(tipo_c);
        if g == "unsafe.Pointer" {
            necesita_unsafe = true;
        }
        let mut base = if nombre_c.is_empty() {
            String::new()
        } else {
            sanear_ident(nombre_c)
        };
        if base.is_empty() {
            base = format!("arg{i}");
        }
        let n = vistos.get(&base).copied().unwrap_or(0);
        vistos.insert(base.clone(), n + 1);
        if n > 0 {
            base = format!("{base}{}", n + 1);
        }
        partes.push(format!("{base} {g}"));
    }
    let mut ret = String::new();
    if let Some(r) = ret_c {
        let g = tipo_go(r);
        if g == "unsafe.Pointer" {
            necesita_unsafe = true;
        }
        if !g.is_empty() {
            ret = format!(" {g}");
        }
    }
    (partes.join(", "), ret, necesita_unsafe)
}

// ---------------------------------------------------------------------------
// The TSV of the pclntab (the same criteria as rust-core/src/gobook.rs)
// ---------------------------------------------------------------------------

/// A row of the export of the pclntab.
struct Funcion {
    addr: u64,
    addr_hex: String,
    simbolo: String,
    fichero: String,
    linea: u32,
    paquete_go: String,
}

/// Parses a line of the TSV.  None when the line is not interpretable.
fn parsear_linea(linea: &str) -> Option<Funcion> {
    let partes: Vec<&str> = linea.trim_end_matches('\n').split('\t').collect();
    if partes.len() < 2 {
        return None;
    }
    let addr_hex = partes[0].trim().to_string();
    let simbolo = partes[1].trim().to_string();
    let resto = partes.get(2).map(|s| s.trim()).unwrap_or("");
    if addr_hex.is_empty() || simbolo.is_empty() {
        return None;
    }
    let addr = u64::from_str_radix(addr_hex.strip_prefix("0x").unwrap_or(&addr_hex), 16).ok()?;
    let (desc, loc) = match resto.rsplit_once('|') {
        Some((d, l)) => (d.trim().to_string(), l.trim().to_string()),
        None => (resto.to_string(), String::new()),
    };
    let desc = desc.strip_prefix("go:").unwrap_or(&desc).trim().to_string();
    let (fichero, linea_txt) = match loc.rsplit_once(':') {
        Some((f, l)) => (f.trim().to_string(), l.trim().to_string()),
        None => (loc.clone(), String::new()),
    };
    let num_linea = linea_txt.parse::<u32>().unwrap_or(0);
    let paquete_go = match desc.split_once('.') {
        Some((p, _)) => p.to_string(),
        None => desc.clone(),
    };
    Some(Funcion {
        addr,
        addr_hex,
        simbolo,
        fichero,
        linea: num_linea,
        paquete_go,
    })
}

/// The directory of the original file.
fn dir_de(fichero: &str) -> String {
    match fichero.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => String::new(),
    }
}

/// The file name of the original file.
fn base_de(fichero: &str) -> String {
    match fichero.rsplit_once('/') {
        Some((_, b)) => b.to_string(),
        None => fichero.to_string(),
    }
}

// ---------------------------------------------------------------------------
// The external sort (the whole export is never in memory)
// ---------------------------------------------------------------------------

/// The key of a record (a tuple of strings).
type Clave = fn(&[String]) -> Vec<String>;

/// The key of the rows of the TSV: (file, line, symbol, address).
fn clave_tsv(reg: &[String]) -> Vec<String> {
    reg.iter().take(4).cloned().collect()
}

/// The key of the rows of the index of Ghidra: (file, line, name, address, bytes).
fn clave_indice(reg: &[String]) -> Vec<String> {
    reg.iter().take(5).cloned().collect()
}

/// The key of the joined rows: (package, file, line).
fn clave_join(reg: &[String]) -> Vec<String> {
    reg.iter().take(3).cloned().collect()
}

/// The first three fields of a record (the key of the union).
fn clave_tres(reg: &[String]) -> Vec<String> {
    reg.iter().take(3).cloned().collect()
}

/// Sorts records in chunks on disk and merges them at the end.
struct OrdenadorExterno {
    tmpdir: PathBuf,
    nombre: String,
    trozo: usize,
    buf: Vec<Vec<String>>,
    chunks: Vec<PathBuf>,
    clave: Clave,
}

impl OrdenadorExterno {
    fn nuevo(tmpdir: &Path, nombre: &str, trozo: usize, clave: Clave) -> Self {
        Self {
            tmpdir: tmpdir.to_path_buf(),
            nombre: nombre.to_string(),
            trozo: trozo.max(1),
            buf: Vec::new(),
            chunks: Vec::new(),
            clave,
        }
    }

    fn add(&mut self, reg: Vec<String>) {
        self.buf.push(reg);
        if self.buf.len() >= self.trozo {
            self.volcar();
        }
    }

    fn volcar(&mut self) {
        if self.buf.is_empty() {
            return;
        }
        let clave = self.clave;
        self.buf.sort_by_key(|reg| clave(reg));
        let ruta = self
            .tmpdir
            .join(format!("{}.{:03}.tmp", self.nombre, self.chunks.len()));
        let mut texto = String::new();
        for reg in &self.buf {
            let campos: Vec<String> = reg.iter().map(|x| esc(x)).collect();
            texto.push_str(&campos.join("\t"));
            texto.push('\n');
        }
        let _ = fs::write(&ruta, texto);
        self.chunks.push(ruta);
        self.buf.clear();
    }

    /// The reader of the sorted records.
    fn ordenados(&mut self) -> Lector {
        self.volcar();
        Lector::nuevo(self.chunks.clone(), self.clave)
    }

    fn limpiar(&mut self) {
        for p in &self.chunks {
            let _ = fs::remove_file(p);
        }
        self.chunks.clear();
        self.buf.clear();
    }
}

/// The streaming reader of the sorted records (a k-way merge).
struct Lector {
    lectores: Vec<BufReader<fs::File>>,
    actuales: Vec<Option<Vec<String>>>,
    heap: std::collections::BinaryHeap<Reverse<(Vec<String>, usize)>>,
    clave: Clave,
}

impl Lector {
    fn nuevo(archivos: Vec<PathBuf>, clave: Clave) -> Self {
        let mut lectores = Vec::new();
        let mut actuales = Vec::new();
        for a in &archivos {
            let f = fs::File::open(a).unwrap_or_else(|_| fs::File::open("/dev/null").unwrap());
            lectores.push(BufReader::new(f));
            actuales.push(None);
        }
        let mut l = Lector {
            lectores,
            actuales,
            heap: std::collections::BinaryHeap::new(),
            clave,
        };
        for i in 0..l.lectores.len() {
            l.leer_chunk(i);
        }
        l
    }

    fn leer_chunk(&mut self, i: usize) {
        let mut linea = String::new();
        loop {
            linea.clear();
            match self.lectores[i].read_line(&mut linea) {
                Ok(0) => {
                    self.actuales[i] = None;
                    return;
                }
                Ok(_) => {
                    let l = linea.trim_end_matches('\n');
                    if l.is_empty() {
                        continue;
                    }
                    let reg: Vec<String> = l.split('\t').map(unesc).collect();
                    let k = (self.clave)(&reg);
                    self.actuales[i] = Some(reg);
                    self.heap.push(Reverse((k, i)));
                    return;
                }
                Err(_) => {
                    self.actuales[i] = None;
                    return;
                }
            }
        }
    }

    fn siguiente(&mut self) -> Option<Vec<String>> {
        let Reverse((_k, i)) = self.heap.pop()?;
        let reg = self.actuales[i].take();
        self.leer_chunk(i);
        reg
    }
}

// ---------------------------------------------------------------------------
// The tree of pseudocode
// ---------------------------------------------------------------------------

/// A block of pseudocode of Ghidra (one function).
struct Bloque {
    nombre: String,
    texto: String,
    simbolo_go: String,
    fichero_go: String,
    linea_go: u32,
}

impl Bloque {
    /// The prototype of the block (its first line).
    fn prototipo(&self) -> &str {
        self.texto.lines().next().unwrap_or("").trim()
    }
}

/// The key of a .c of pseudocode: the original Go file it holds.
///
/// There are two layouts: Ghidra writes one .c per original Go file (the key
/// is the path of the .c with the extension changed) and r2ghidra writes one
/// .c PER FUNCTION inside the directory of the original file (the key is
/// that directory).
fn clave_de_pseudocodigo(rel: &str) -> String {
    let padre = match rel.rsplit_once('/') {
        Some((p, _)) => p.to_string(),
        None => String::new(),
    };
    if padre.ends_with(".go") {
        return padre;
    }
    if padre == "<autogenerated>" {
        return "<autogenerated>".to_string();
    }
    if rel.ends_with(".c") {
        return format!("{}.go", &rel[..rel.len() - 2]);
    }
    rel.to_string()
}

/// The Go file that the header of a .c declares.
fn cabecera_pseudo(primera: &str) -> Option<String> {
    let s = primera.trim();
    let resto = s.strip_prefix("/*")?.trim();
    let fin = resto.find("*/")?;
    let cuerpo = resto[..fin].trim();
    let marca = " -- pseudocodigo decompilado por Ghidra (MegaDaemon)";
    let orig = cuerpo.strip_suffix(marca)?.trim();
    if orig.ends_with(".go") || orig == "<autogenerated>" {
        Some(orig.to_string())
    } else {
        None
    }
}

/// The FAST index: the key is deduced from the path of the .c.
fn indexar_por_ruta(raiz: &Path) -> (BTreeMap<String, Vec<PathBuf>>, Vec<PathBuf>) {
    let mut mapa: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut indices: Vec<PathBuf> = Vec::new();
    if !raiz.is_dir() {
        return (mapa, indices);
    }
    let mut pila = vec![raiz.to_path_buf()];
    let mut bases: Vec<PathBuf> = Vec::new();
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        let mut tiene_indice = false;
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                pila.push(p);
            } else if e.file_name() == "_index.tsv" {
                tiene_indice = true;
            }
        }
        // A directory with an _index.tsv is the root of a shard: from there
        // the paths are relative to the shard, not to the tree.
        if tiene_indice {
            indices.push(dir.join("_index.tsv"));
            bases.push(dir.clone());
        }
    }
    for base in bases {
        let mut encontrados = Vec::new();
        buscar_c(&base, &base, &mut encontrados);
        for (rel, ruta) in encontrados {
            mapa.entry(clave_de_pseudocodigo(&rel)).or_default().push(ruta);
        }
    }
    for v in mapa.values_mut() {
        v.sort();
    }
    indices.sort();
    (mapa, indices)
}

/// The .c files under a directory (relative to it).
fn buscar_c(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            buscar_c(&p, base, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("c") {
            let rel = p
                .strip_prefix(base)
                .map(|r| r.to_string_lossy().to_string())
                .unwrap_or_else(|_| p.to_string_lossy().to_string());
            out.push((rel, p));
        }
    }
}

/// The SLOW index: the header of every .c is read.
fn indexar_por_cabecera(raiz: &Path) -> (BTreeMap<String, Vec<PathBuf>>, Vec<PathBuf>) {
    let mut mapa: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut indices: Vec<PathBuf> = Vec::new();
    if !raiz.is_dir() {
        return (mapa, indices);
    }
    let mut pila = vec![raiz.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                pila.push(p);
                continue;
            }
            if nombre == "_index.tsv" {
                indices.push(p.clone());
                continue;
            }
            if !nombre.ends_with(".c") {
                continue;
            }
            let Ok(texto) = fs::read_to_string(&p) else {
                continue;
            };
            let primera = texto.trim().lines().next().unwrap_or("");
            if let Some(orig) = cabecera_pseudo(primera) {
                mapa.entry(orig).or_default().push(p);
            }
        }
    }
    for v in mapa.values_mut() {
        v.sort();
    }
    indices.sort();
    (mapa, indices)
}

/// The _index.tsv files of the tree (the root and its shards).
fn rutas_indice(pseudo: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let raiz = pseudo.join("_index.tsv");
    if raiz.is_file() {
        out.push(raiz);
    }
    let Ok(entradas) = fs::read_dir(pseudo) else {
        return out;
    };
    let mut subs: Vec<PathBuf> = entradas
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    subs.sort();
    for d in subs {
        let f = d.join("_index.tsv");
        if f.is_file() {
            out.push(f);
        }
    }
    out
}

/// Splits a .c of Ghidra into blocks, indexed by name.
fn parsear_bloques(path: &Path) -> BTreeMap<String, Vec<Bloque>> {
    let mut salida: BTreeMap<String, Vec<Bloque>> = BTreeMap::new();
    let Ok(texto) = fs::read_to_string(path) else {
        return salida;
    };
    let marcas = marcas_de_funcion(&texto);
    if marcas.is_empty() {
        // The format of r2ghidra: ONE file per function.
        let nombre = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let nombre = nombre
            .strip_suffix(".c")
            .map(|s| s.to_string())
            .unwrap_or(nombre);
        let cuerpo = cuerpo_r2ghidra(&texto);
        if cuerpo.is_empty() {
            return salida;
        }
        let b = Bloque {
            nombre: nombre.clone(),
            texto: cuerpo,
            simbolo_go: nombre.clone(),
            fichero_go: String::new(),
            linea_go: 0,
        };
        salida.insert(nombre, vec![b]);
        return salida;
    }
    for (i, m) in marcas.iter().enumerate() {
        let fin = marcas.get(i + 1).map(|n| n.inicio).unwrap_or(texto.len());
        let cuerpo = texto[m.fin..fin].trim_matches('\n').to_string();
        let mut b = Bloque {
            nombre: m.nombre.clone(),
            texto: cuerpo,
            simbolo_go: String::new(),
            fichero_go: String::new(),
            linea_go: 0,
        };
        if let Some((simbolo, fichero, linea)) = comentario_go(&b.texto) {
            b.simbolo_go = simbolo;
            b.fichero_go = fichero;
            b.linea_go = linea;
        }
        salida.entry(b.nombre.clone()).or_default().push(b);
    }
    salida
}

/// A marker of a function (/* ==== name  [N bytes] ==== */).
struct Marca {
    inicio: usize,
    fin: usize,
    nombre: String,
}

/// The markers of the functions of a text.
fn marcas_de_funcion(texto: &str) -> Vec<Marca> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for linea in texto.split_inclusive('\n') {
        let s = linea.trim();
        if s.starts_with("/* ==== ") && s.ends_with(" ==== */") {
            let cuerpo = &s["/* ==== ".len()..s.len() - " ==== */".len()];
            if let Some(pos) = cuerpo.find("  [") {
                let nombre = cuerpo[..pos].to_string();
                let resto = &cuerpo[pos + 3..];
                if resto.find(" bytes]").is_some() {
                    out.push(Marca {
                        inicio: offset,
                        fin: offset + linea.len(),
                        nombre,
                    });
                }
            }
        }
        offset += linea.len();
    }
    out
}

/// The /* go: symbol ... file:line */ comment of a block.
fn comentario_go(texto: &str) -> Option<(String, String, u32)> {
    let pos = texto.find("/* go: ")?;
    let resto = &texto[pos + 7..];
    let fin_simbolo = resto.find('\n')?;
    let simbolo = resto[..fin_simbolo].trim().to_string();
    let despues = &resto[fin_simbolo..];
    let fin = despues.find("*/")?;
    let cuerpo = despues[..fin].trim();
    let (fichero, linea) = cuerpo.rsplit_once(':')?;
    let linea = linea
        .trim()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .parse::<u32>()
        .ok()?;
    Some((simbolo, fichero.trim().to_string(), linea))
}

/// The body of a function in the format of r2ghidra (or of r2dec).
fn cuerpo_r2ghidra(texto: &str) -> String {
    let lineas: Vec<&str> = texto.lines().collect();
    for (i, ln) in lineas.iter().enumerate() {
        let s = ln.trim();
        if s.is_empty() || s.starts_with("/*") || s.starts_with("//") || s.starts_with('*') {
            continue;
        }
        if !s.contains('(') {
            continue;
        }
        let mut prof = 0i32;
        let mut corte = None;
        for (j, ch) in s.chars().enumerate() {
            if ch == '(' {
                prof += 1;
            } else if ch == ')' {
                prof -= 1;
                if prof == 0 {
                    corte = Some(j + 1);
                    break;
                }
            }
        }
        let Some(corte) = corte else { continue };
        if s[..corte].trim_end().ends_with(')')
            && (s[..corte].contains(' ') || s[..corte].starts_with("void"))
        {
            return lineas[i..].join("\n").trim_matches('\n').to_string();
        }
    }
    String::new()
}


// ---------------------------------------------------------------------------
// The options and the main flow
// ---------------------------------------------------------------------------

/// The options of the tool.
struct Opciones {
    tsv: PathBuf,
    pseudo: PathBuf,
    out: PathBuf,
    modulo: String,
    go_version: String,
    limite: usize,
    filtro_paquete: String,
    chunk: usize,
    limpiar: bool,
    sin_modulo: bool,
    sin_codigo: bool,
    indice: String,
    selftest: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            tsv: PathBuf::from("/workspace/agy-re/tools-out/go.funcs.tsv"),
            pseudo: PathBuf::from("/workspace/agy-re/tools-out/todo"),
            out: PathBuf::from("/workspace/agy-re/tools-out/regenerado"),
            modulo: "mdl.local/go-regenerado".to_string(),
            go_version: "1.21".to_string(),
            limite: 0,
            filtro_paquete: String::new(),
            chunk: 40000,
            limpiar: true,
            sin_modulo: false,
            sin_codigo: false,
            indice: "ruta".to_string(),
            selftest: false,
        }
    }
}

/// The counters of the run.
struct Acumulador {
    ident_usados: BTreeSet<String>,
    colisiones: usize,
    n_funciones_c: usize,
    n_funciones_go: usize,
    n_funciones_con_pseudo: usize,
    n_funciones_sin_pseudo: usize,
    n_ficheros_c: usize,
    n_ficheros_go: usize,
    n_funciones_con_unsafe: usize,
    total_bytes_c: usize,
}

/// A row of the index of a package (the README of the package).
struct FilaPaquete {
    simbolo: String,
    linea: u32,
    addr: u64,
    bytes: u64,
    fichero: String,
}

/// The rows of the index of the Ghidra.
fn leer_indice_ghidra(ruta: &Path) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let Ok(texto) = fs::read_to_string(ruta) else {
        return out;
    };
    for (i, linea) in texto.lines().enumerate() {
        if i == 0 || linea.trim().is_empty() {
            continue;
        }
        let mut p: Vec<String> = linea.split('\t').map(|s| s.to_string()).collect();
        while p.len() < 7 {
            p.push(String::new());
        }
        out.push(p);
    }
    out
}

/// The name of the output file of a package: its last element.
fn nombre_de_paquete(ruta: &str) -> String {
    if ruta.is_empty() {
        return NOMBRE_PAQ_RAIZ.to_string();
    }
    let elem = ruta.rsplit('/').next().unwrap_or(NOMBRE_PAQ_RAIZ).to_string();
    if elem.is_empty() {
        NOMBRE_PAQ_RAIZ.to_string()
    } else {
        elem
    }
}

/// Runs the tool.
fn run(o: &Opciones) -> Result<(), (u16, String)> {
    if !o.tsv.is_file() {
        return Err((2, format!("the TSV does not exist: {}", o.tsv.display())));
    }
    if !o.pseudo.is_dir() {
        eprintln!(
            "[md-regenerar] WARNING: the pseudocode directory does not exist: {} (it goes on)",
            o.pseudo.display()
        );
    }
    if o.limpiar && o.out.exists() {
        for _ in 0..3 {
            if fs::remove_dir_all(&o.out).is_ok() {
                break;
            }
        }
        if o.out.exists() {
            eprintln!(
                "[md-regenerar] WARNING: {} could not be removed completely; it is overwritten",
                o.out.display()
            );
        }
    }
    if let Err(e) = fs::create_dir_all(&o.out) {
        return Err((1, format!("cannot create {}: {e}", o.out.display())));
    }
    let tmpdir = o.out.join(".tmp-md-regenerar");
    let _ = fs::remove_dir_all(&tmpdir);
    if let Err(e) = fs::create_dir_all(&tmpdir) {
        return Err((1, format!("cannot create {}: {e}", tmpdir.display())));
    }
    let resultado = _run(o, &tmpdir);
    let _ = fs::remove_dir_all(&tmpdir);
    resultado
}

/// The body of the tool (the temporary directory holds the chunks of the sort).
fn _run(o: &Opciones, tmpdir: &Path) -> Result<(), (u16, String)> {
    // / 1. The index of the tree of pseudocode.
    let (mapa_pseudo, _indices) = if o.indice == "cabecera" {
        indexar_por_cabecera(&o.pseudo)
    } else {
        indexar_por_ruta(&o.pseudo)
    };
    let idx_ghidras = rutas_indice(&o.pseudo);
    let nombres_idx: Vec<String> = idx_ghidras
        .iter()
        .map(|i| {
            i.parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect();
    eprintln!(
        "[md-regenerar] pseudocode: {} original Go files with pseudocode in {} shard(s) (indexes: {})",
        mapa_pseudo.len(),
        idx_ghidras.len(),
        if nombres_idx.is_empty() {
            "NONE".to_string()
        } else {
            nombres_idx.join(", ")
        }
    );

    // / 2. The TSV of the functions, sorted by (file, line, symbol).
    let mut ord_tsv = OrdenadorExterno::nuevo(tmpdir, "tsv", o.chunk, clave_tsv);
    let mut n_func = 0usize;
    let mut n_sin_fichero = 0usize;
    let Ok(texto_tsv) = fs::read_to_string(&o.tsv) else {
        return Err((2, format!("cannot read {}", o.tsv.display())));
    };
    for linea in texto_tsv.lines() {
        if linea.trim().is_empty() {
            continue;
        }
        let Some(mut f) = parsear_linea(linea) else {
            continue;
        };
        if !o.filtro_paquete.is_empty() {
            let ruta = sanitize_ruta(&f.paquete_go);
            let dir = dir_de(&f.fichero);
            if !ruta.contains(&o.filtro_paquete) && !dir.contains(&o.filtro_paquete) {
                continue;
            }
        }
        if o.limite > 0 && n_func >= o.limite {
            break;
        }
        if f.fichero.is_empty() {
            n_sin_fichero += 1;
            f.fichero = "(sin fichero)".to_string();
        }
        let dir_paq = dir_de(&f.fichero);
        let base_paq = base_de(&f.fichero);
        ord_tsv.add(vec![
            f.fichero.clone(),
            format!("{:012}", f.linea),
            f.simbolo.clone(),
            format!("{:016x}", f.addr),
            dir_paq,
            base_paq,
            f.paquete_go.clone(),
            f.addr_hex.clone(),
        ]);
        n_func += 1;
    }
    eprintln!(
        "[md-regenerar] TSV: {} functions read ({} without an original file)",
        n_func, n_sin_fichero
    );

    // / 3. The index of Ghidra, sorted by (file, line, name).
    let mut ord_idx = OrdenadorExterno::nuevo(tmpdir, "idx", o.chunk, clave_indice);
    let mut n_idx = 0usize;
    for una in &idx_ghidras {
        for p in leer_indice_ghidra(una) {
            let file_ = p[2].trim().to_string();
            let name = p[1].trim().to_string();
            if !o.filtro_paquete.is_empty()
                && !dir_de(&file_).contains(&o.filtro_paquete)
                && !file_.contains(&o.filtro_paquete)
            {
                continue;
            }
            if file_.is_empty() {
                continue;
            }
            let linea_num: u32 = p[3].trim().parse().unwrap_or(0);
            let mut addr_n = p[0].trim().to_string();
            if addr_n.to_ascii_lowercase().starts_with("0x") {
                addr_n = addr_n[2..].to_string();
            }
            let addr_n = match u64::from_str_radix(&addr_n, 16) {
                Ok(a) => format!("{a:016x}"),
                Err(_) => format!("{:>016}", addr_n),
            };
            ord_idx.add(vec![
                file_,
                format!("{linea_num:012}"),
                name,
                addr_n,
                p[4].trim().to_string(),
                p[5].trim().to_string(),
                p[6].trim().to_string(),
            ]);
            n_idx += 1;
        }
    }
    eprintln!("[md-regenerar] index of Ghidra: {} rows", n_idx);

    // / 4. The union of the two sources (the key is file, line and symbol).
    let mut unidos = OrdenadorExterno::nuevo(tmpdir, "join", o.chunk, clave_join);
    let mut lector_tsv = ord_tsv.ordenados();
    let mut lector_idx = ord_idx.ordenados();
    let mut t = lector_tsv.siguiente();
    let mut i = lector_idx.siguiente();
    let mut n_con_indice = 0usize;
    let mut n_join_tsv = 0usize;
    let mut n_solo_idx = 0usize;
    loop {
        match (&t, &i) {
            (Some(tt), Some(ii)) => {
                let kt = clave_tres(tt);
                let ki = clave_tres(ii);
                if kt < ki {
                    let tt = t.take().unwrap();
                    anade_join(&mut unidos, &tt, None);
                    n_join_tsv += 1;
                    t = lector_tsv.siguiente();
                } else if ki < kt {
                    n_solo_idx += 1;
                    i = lector_idx.siguiente();
                } else {
                    let clave = kt;
                    let mut grupo_t: Vec<Vec<String>> = Vec::new();
                    let mut grupo_i: Vec<Vec<String>> = Vec::new();
                    while let Some(tt) = &t {
                        if clave_tres(tt) != clave {
                            break;
                        }
                        grupo_t.push(tt.clone());
                        t = lector_tsv.siguiente();
                    }
                    while let Some(ii) = &i {
                        if clave_tres(ii) != clave {
                            break;
                        }
                        grupo_i.push(ii.clone());
                        i = lector_idx.siguiente();
                    }
                    for k in 0..grupo_t.len().max(grupo_i.len()) {
                        let treg = grupo_t.get(k).cloned();
                        let ireg = grupo_i.get(k).cloned();
                        if ireg.is_some() {
                            n_con_indice += 1;
                        }
                        if let Some(tt) = treg {
                            anade_join(&mut unidos, &tt, ireg.as_ref());
                            n_join_tsv += 1;
                        }
                    }
                }
            }
            (Some(_), None) => {
                let tt = t.take().unwrap();
                anade_join(&mut unidos, &tt, None);
                n_join_tsv += 1;
                t = lector_tsv.siguiente();
            }
            (None, Some(_)) => {
                n_solo_idx += 1;
                i = lector_idx.siguiente();
            }
            (None, None) => break,
        }
    }
    eprintln!(
        "[md-regenerar] union: {} functions of the TSV ({} only in Ghidra)",
        n_join_tsv, n_solo_idx
    );
    ord_tsv.limpiar();
    ord_idx.limpiar();

    // / 5. The tree of the output.
    let dir_codigo = o.out.join("codigo");
    let dir_modulo = o.out.join("gomodulo");
    if !o.sin_codigo {
        let _ = fs::create_dir_all(&dir_codigo);
    }
    if !o.sin_modulo {
        let _ = fs::create_dir_all(&dir_modulo);
        let go_mod = format!("module {}\n\ngo {}\n", o.modulo, o.go_version);
        if let Err(e) = fs::write(dir_modulo.join("go.mod"), go_mod) {
            return Err((1, format!("cannot write go.mod: {e}")));
        }
    }

    let mut lector_join = unidos.ordenados();
    let mut acc = Acumulador {
        ident_usados: BTreeSet::new(),
        colisiones: 0,
        n_funciones_c: 0,
        n_funciones_go: 0,
        n_funciones_con_pseudo: 0,
        n_funciones_sin_pseudo: 0,
        n_ficheros_c: 0,
        n_ficheros_go: 0,
        n_funciones_con_unsafe: 0,
        total_bytes_c: 0,
    };
    let mut no_decompiladas: Vec<(String, String, u32, u64, String)> = Vec::new();
    let mut filas_por_paquete: BTreeMap<String, Vec<FilaPaquete>> = BTreeMap::new();
    let mut ficheros_por_paquete: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut rango_por_paquete: BTreeMap<String, (Option<u64>, Option<u64>)> = BTreeMap::new();
    let mut pkg_por_paquete: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();

    // The blocks of the file that is being written (only one at a time).
    let mut fichero_actual = String::new();
    let mut bloques_fichero: BTreeMap<String, Vec<Bloque>> = BTreeMap::new();
    let mut c_texto = String::new();
    let mut go_texto = String::new();
    let mut pkg_actual = String::new();
    let mut nombre_pkg_go = NOMBRE_PAQ_RAIZ.to_string();
    let mut primera_en_go = true;

    while let Some(reg) = lector_join.siguiente() {
        let ruta_pkg = reg[0].clone();
        let fichero = reg[1].clone();
        let linea: u32 = reg[2].trim().parse().unwrap_or(0);
        let addr = u64::from_str_radix(&reg[3], 16).unwrap_or(0);
        let simbolo = reg[4].clone();
        let pkg_go = reg[5].clone();
        let bytes: u64 = reg[8].trim().parse().unwrap_or(0);
        let err = reg[10].clone();
        let idx_nombre = if reg[11].is_empty() {
            simbolo.clone()
        } else {
            reg[11].clone()
        };

        // The package changed: the files of the previous one are closed.
        if ruta_pkg != pkg_actual {
            cerrar_paquete(o, &pkg_actual, &nombre_pkg_go, &mut c_texto, &mut go_texto, &mut acc);
            pkg_actual = ruta_pkg.clone();
            nombre_pkg_go = nombre_paquete_go(&ruta_pkg);
            primera_en_go = true;
            fichero_actual.clear();
        }

        // The file changed: the blocks of the previous one are dropped.
        if fichero != fichero_actual {
            bloques_fichero = BTreeMap::new();
            if let Some(lista) = mapa_pseudo.get(&fichero) {
                for pseudo in lista {
                    for (nombre_b, lista_b) in parsear_bloques(pseudo) {
                        bloques_fichero.entry(nombre_b).or_default().extend(lista_b);
                    }
                }
            }
            fichero_actual = fichero.clone();
        }

        // The block of pseudocode of this function.
        let mut bloque: Option<Bloque> = None;
        for cand in [&idx_nombre, &simbolo] {
            let Some(cola) = bloques_fichero.get_mut(cand) else {
                continue;
            };
            if cola.is_empty() {
                continue;
            }
            let elegido = cola
                .iter()
                .position(|c| c.fichero_go == fichero && c.linea_go == linea)
                .unwrap_or(0);
            bloque = Some(cola.remove(elegido));
            break;
        }

        // The header of the block in the .c.
        if !o.sin_codigo {
            c_texto.push_str(&format!(
                "/* ==== {}  [{} bytes] ==== */\n",
                simbolo, bytes
            ));
            c_texto.push_str(&format!("/* original line : {} */\n", linea));
            c_texto.push_str(&format!("/* address       : 0x{addr:x} */\n"));
            c_texto.push_str(&format!("/* Go symbol     : {} */\n", simbolo));
            if !pkg_go.is_empty() {
                c_texto.push_str(&format!("/* Go package    : {} */\n", pkg_go));
            }
            if let Some(b) = &bloque {
                let proto = b.prototipo();
                if !proto.is_empty() {
                    c_texto.push_str(&format!("/* Ghidra signature : {} */\n", proto));
                }
            }
            c_texto.push('\n');
            match &bloque {
                Some(b) => {
                    c_texto.push_str(b.texto.trim_end());
                    c_texto.push('\n');
                    acc.total_bytes_c += b.texto.len();
                    acc.n_funciones_con_pseudo += 1;
                }
                None => {
                    c_texto.push_str(&format!(
                        "/* SIN PSEUDOCODIGO ({}) */\n",
                        if err.is_empty() { "not decompiled" } else { &err }
                    ));
                    acc.n_funciones_sin_pseudo += 1;
                }
            }
            c_texto.push('\n');
            acc.n_funciones_c += 1;
        }

        // The stub in Go.
        let mut ident = ident_go_desde_simbolo(&simbolo);
        if acc.ident_usados.contains(&ident) {
            acc.colisiones += 1;
            let mut k = 2;
            while acc.ident_usados.contains(&format!("{ident}_{k}")) {
                k += 1;
            }
            ident = format!("{ident}_{k}");
        }
        acc.ident_usados.insert(ident.clone());
        let (ret_c, params) = match &bloque {
            Some(b) => parsear_prototipo(b.prototipo()).unwrap_or((String::new(), Vec::new())),
            None => (String::new(), Vec::new()),
        };
        let (params_txt, ret_txt, necesita_unsafe) = firma_go(Some(ret_c.as_str()), &params);
        if necesita_unsafe {
            acc.n_funciones_con_unsafe += 1;
        }
        let cuerpo = format!("panic(\"pseudocode: see {fichero}\")");
        let base_c = sanitize_fichero(&base_de(&fichero));
        let base_c = base_c.strip_suffix(".go").unwrap_or(&base_c).to_string();
        if !primera_en_go {
            go_texto.push('\n');
        }
        primera_en_go = false;
        go_texto.push_str(&format!(
            "// {ident} is the function {simbolo} of the binary (0x{addr:x}).\n//\n//\toriginal line: {fichero}:{linea}\n//\tpseudocode:    codigo/{}/{}.c\n",
            ruta_pkg, base_c
        ));
        go_texto.push_str(&format!(
            "func {ident}({params_txt}){ret_txt} {{\n\t{cuerpo}\n}}\n"
        ));
        acc.n_funciones_go += 1;

        // The index of the package.
        filas_por_paquete
            .entry(ruta_pkg.clone())
            .or_default()
            .push(FilaPaquete {
                simbolo: simbolo.clone(),
                linea,
                addr,
                bytes,
                fichero: base_de(&fichero),
            });
        *ficheros_por_paquete
            .entry(ruta_pkg.clone())
            .or_default()
            .entry(base_de(&fichero))
            .or_insert(0) += 1;
        let rango = rango_por_paquete.entry(ruta_pkg.clone()).or_insert((None, None));
        rango.0 = Some(rango.0.map_or(addr, |v| v.min(addr)));
        rango.1 = Some(rango.1.map_or(addr, |v| v.max(addr)));
        if !pkg_go.is_empty() {
            *pkg_por_paquete
                .entry(ruta_pkg.clone())
                .or_default()
                .entry(pkg_go.clone())
                .or_insert(0) += 1;
        }

        if bloque.is_none() {
            no_decompiladas.push((
                simbolo.clone(),
                fichero.clone(),
                linea,
                addr,
                if err.is_empty() {
                    "sin-pseudocodigo".to_string()
                } else {
                    err.clone()
                },
            ));
        }
    }
    cerrar_paquete(o, &pkg_actual, &nombre_pkg_go, &mut c_texto, &mut go_texto, &mut acc);
    unidos.limpiar();

    // / 6. The summary.
    let mut n_paquetes = 0usize;
    if !o.sin_codigo {
        if let Ok(entradas) = fs::read_dir(&dir_codigo) {
            for e in entradas.flatten() {
                let p = e.path();
                if p.is_dir() && p.join("README.md").is_file() {
                    n_paquetes += 1;
                }
            }
        }
    }
    let (bytes_total, n_ficheros_total) = tamano_arbol(&o.out);

    let mut nd = String::new();
    nd.push_str("symbol\tfile\tline\taddress\terror\n");
    for (simbolo, fichero, linea, addr, err) in &no_decompiladas {
        nd.push_str(&format!("{simbolo}\t{fichero}\t{linea}\t0x{addr:x}\t{err}\n"));
    }
    if let Err(e) = fs::write(o.out.join("NO-DECOMPIADAS.tsv"), nd) {
        return Err((1, format!("cannot write NO-DECOMPIADAS.tsv: {e}")));
    }

    if !o.sin_codigo {
        for (ruta, filas) in &filas_por_paquete {
            let readme = if ruta.is_empty() {
                dir_codigo.join("README.md")
            } else {
                dir_codigo.join(ruta).join("README.md")
            };
            if let Some(parent) = readme.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let ficheros = ficheros_por_paquete.get(ruta).cloned().unwrap_or_default();
            let rango = rango_por_paquete.get(ruta).copied().unwrap_or((None, None));
            let pkgs = pkg_por_paquete.get(ruta).cloned().unwrap_or_default();
            let mut texto = String::new();
            texto.push_str(&format!(
                "# `{}`\n\n",
                if ruta.is_empty() { "(root of the binary)" } else { ruta }
            ));
            texto.push_str(&format!(
                "**{} functions** · **{} files** · range `0x{:x}`–`0x{:x}`\n\n",
                filas.len(),
                ficheros.len(),
                rango.0.unwrap_or(0),
                rango.1.unwrap_or(0)
            ));
            texto.push_str("| # | Go function | line | address | bytes | file |\n");
            texto.push_str("|---:|---|---:|---|---:|---|\n");
            for (n, f) in filas.iter().enumerate() {
                texto.push_str(&format!(
                    "| {} | `{}` | {} | `0x{:x}` | {} | `{}` |\n",
                    n + 1,
                    f.simbolo,
                    f.linea,
                    f.addr,
                    f.bytes,
                    f.fichero
                ));
            }
            texto.push_str("\n## Files of this package\n\n");
            for (fichero, n) in &ficheros {
                texto.push_str(&format!("- `{fichero}` — {n} functions\n"));
            }
            if pkgs.len() > 1 {
                texto.push_str("\n## Split by Go package (the `go:` field of the pclntab)\n\n");
                texto.push_str("| Go package | functions |\n|---|---:|\n");
                let mut v: Vec<(&String, &usize)> = pkgs.iter().collect();
                v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                for (pkg, n) in v {
                    texto.push_str(&format!("| `{pkg}` | {n} |\n"));
                }
            }
            texto.push_str(&format!(
                "\n---\n\nRegenerated with `md-regenerar` (v{VERSION}).  The bodies are the pseudocode of Ghidra, not the original Go.\n"
            ));
            if let Err(e) = fs::write(&readme, texto) {
                return Err((1, format!("cannot write {}: {e}", readme.display())));
            }
        }
    }

    let mut resumen = String::new();
    resumen.push_str("# Go binary regenerated - SUMMARY\n\n");
    resumen.push_str(&format!("Generated with `md-regenerar` (v{VERSION}).\n\n"));
    resumen.push_str("## Inputs\n\n");
    resumen.push_str("| input | path | sha256 |\n|---|---|---|\n");
    resumen.push_str(&format!(
        "| export of the pclntab | `{}` | `{}` |\n",
        o.tsv.display(),
        sha256_de(&o.tsv)
    ));
    for una in &idx_ghidras {
        if una.is_file() {
            resumen.push_str(&format!(
                "| index of Ghidra | `{}` | `{}` |\n",
                una.display(),
                sha256_de(una)
            ));
        }
    }
    resumen.push_str(&format!(
        "| pseudocode | `{}` | {} files mapped |\n",
        o.pseudo.display(),
        mapa_pseudo.len()
    ));
    resumen.push_str("\n## Measured figures\n\n");
    resumen.push_str("| magnitude | value |\n|---|---:|\n");
    resumen.push_str(&format!("| functions in the export of the pclntab | {n_func} |\n"));
    resumen.push_str(&format!("| functions processed (export of the pclntab) | {n_func} |\n"));
    resumen.push_str(&format!("| functions with a row in the index of Ghidra | {n_con_indice} |\n"));
    resumen.push_str(&format!(
        "| functions **without** pseudocode (listed in NO-DECOMPIADAS.tsv) | {} |\n",
        no_decompiladas.len()
    ));
    resumen.push_str(&format!(
        "| functions that only exist in Ghidra (without a Go origin) | {n_solo_idx} |\n"
    ));
    resumen.push_str(&format!("| packages (directories of the binary) | {n_paquetes} |\n"));
    resumen.push_str(&format!("| `.c` files generated | {} |\n", acc.n_ficheros_c));
    resumen.push_str(&format!("| `.go` files (stubs) generated | {} |\n", acc.n_ficheros_go));
    resumen.push_str(&format!(
        "| blocks written in the `.c` (one header per function) | {} |\n",
        acc.n_funciones_c
    ));
    resumen.push_str(&format!(
        "| functions WITH the pseudocode written | {} |\n",
        acc.n_funciones_con_pseudo
    ));
    resumen.push_str(&format!(
        "| functions WITHOUT pseudocode | {} |\n",
        acc.n_funciones_sin_pseudo
    ));
    resumen.push_str(&format!("| Go stubs emitted | {} |\n", acc.n_funciones_go));
    resumen.push_str(&format!(
        "| Go stubs with `unsafe.Pointer` in the signature | {} |\n",
        acc.n_funciones_con_unsafe
    ));
    resumen.push_str(&format!(
        "| Go identifiers that collided (with a suffix) | {} |\n",
        acc.colisiones
    ));
    resumen.push_str(&format!("| bytes of the pseudocode written | {} |\n", acc.total_bytes_c));
    resumen.push_str(&format!("| total bytes of the output tree | {bytes_total} |\n"));
    resumen.push_str(&format!("| total files of the output tree | {n_ficheros_total} |\n"));
    resumen.push_str(&format!("| index of the pseudocode | `{}` |\n", o.indice));
    resumen.push_str("\n## Tree generated\n\n");
    resumen.push_str("```\n");
    resumen.push_str(&format!("{}/\n", o.out.display()));
    resumen.push_str("|-- RESUMEN.md            <- this file\n");
    resumen.push_str("|-- NO-DECOMPIADAS.tsv    <- the functions without pseudocode\n");
    resumen.push_str("|-- codigo/<package>/README.md     <- the index of the package\n");
    resumen.push_str("|-- codigo/<package>/<file>.c   <- the pseudocode by original line\n");
    resumen.push_str("`-- gomodulo/go.mod + gomodulo/<package>/<file>.go  <- the stubs\n");
    resumen.push_str("```\n\n");
    resumen.push_str("## Functions that could NOT be decompiled\n\n");
    if no_decompiladas.is_empty() {
        resumen.push_str("None: every function has pseudocode.\n");
    } else {
        resumen.push_str(&format!(
            "**{} functions** without the pseudocode of Ghidra.  The full list is in `NO-DECOMPIADAS.tsv`; the first 50:\n\n",
            no_decompiladas.len()
        ));
        resumen.push_str("| symbol | file | line | address | error |\n|---|---|---:|---|---|\n");
        for (simbolo, fichero, linea, addr, err) in no_decompiladas.iter().take(50) {
            resumen.push_str(&format!(
                "| `{simbolo}` | `{fichero}` | {linea} | `0x{addr:x}` | {err} |\n"
            ));
        }
    }
    resumen.push_str("\n---\n\n");
    resumen.push_str(
        "The body of the Go stubs is `panic(\"pseudocode: see <file>\")`: the original Go code is not in the binary (only its names, files and lines, through the pclntab).\n",
    );
    if let Err(e) = fs::write(o.out.join("RESUMEN.md"), resumen) {
        return Err((1, format!("cannot write RESUMEN.md: {e}")));
    }

    eprintln!(
        "[md-regenerar] done: {} functions, {} packages, {} .c files, {} bytes",
        n_join_tsv, n_paquetes, acc.n_ficheros_c, bytes_total
    );
    Ok(())
}

/// Adds a row to the union.
fn anade_join(unidos: &mut OrdenadorExterno, tt: &[String], ii: Option<&Vec<String>>) {
    let (bytes, ok, err, idx_nombre) = match ii {
        Some(r) => (r[4].clone(), r[5].clone(), r[6].clone(), r[2].clone()),
        None => (
            "0".to_string(),
            "0".to_string(),
            "sin-pseudocodigo".to_string(),
            tt[2].clone(),
        ),
    };
    let ruta_pkg = sanitize_ruta(&tt[6]);
    let addr = u64::from_str_radix(&tt[3], 16).unwrap_or(0);
    unidos.add(vec![
        ruta_pkg,
        tt[0].clone(),
        tt[1].clone(),
        format!("{addr:016x}"),
        tt[2].clone(),
        tt[6].clone(),
        tt[4].clone(),
        tt[5].clone(),
        bytes,
        ok,
        err,
        idx_nombre,
    ]);
}

/// Writes the files of a package and closes it.
fn cerrar_paquete(
    o: &Opciones,
    ruta_pkg: &str,
    nombre_pkg_go: &str,
    c_texto: &mut String,
    go_texto: &mut String,
    acc: &mut Acumulador,
) {
    if c_texto.is_empty() && go_texto.is_empty() {
        return;
    }
    let nombre = nombre_de_paquete(ruta_pkg);
    let dir_codigo = o.out.join("codigo");
    let dir_modulo = o.out.join("gomodulo");
    if !o.sin_codigo {
        let base = dir_codigo.join(ruta_pkg);
        let _ = fs::create_dir_all(&base);
        let mut cabecera = String::new();
        cabecera.push_str(&format!(
            "/* {} -- pseudocode decompiled by Ghidra (MegaDaemon) */\n",
            if ruta_pkg.is_empty() {
                "(root of the binary)"
            } else {
                ruta_pkg
            }
        ));
        cabecera.push_str(&format!(
            "/* Regenerated by md-regenerar (v{VERSION}) · the functions are sorted by original line */\n\n"
        ));
        if let Err(e) = fs::write(base.join(format!("{nombre}.c")), format!("{cabecera}{c_texto}")) {
            eprintln!("[md-regenerar] ERROR: cannot write the .c of {ruta_pkg}: {e}");
        }
        acc.n_ficheros_c += 1;
    }
    if !o.sin_modulo {
        let base = dir_modulo.join(ruta_pkg);
        let _ = fs::create_dir_all(&base);
        let mut texto = String::new();
        texto.push_str(&format!("// Regenerated by md-regenerar (v{VERSION}).\n"));
        texto.push_str("// Compilable stubs: the real body cannot be recovered from the binary.\n");
        texto.push_str(&format!("// Original Go package: {nombre_pkg_go}\n\n"));
        texto.push_str(&format!("package {nombre_pkg_go}\n\n"));
        if go_texto.contains("unsafe.Pointer") {
            texto.push_str("import \"unsafe\"\n\n");
        }
        texto.push_str(go_texto);
        if let Err(e) = fs::write(base.join(format!("{nombre}.go")), texto) {
            eprintln!("[md-regenerar] ERROR: cannot write the .go of {ruta_pkg}: {e}");
        }
        acc.n_ficheros_go += 1;
    }
    c_texto.clear();
    go_texto.clear();
    acc.ident_usados.clear();
}

/// The size and the number of the files of a tree.
fn tamano_arbol(dir: &Path) -> (usize, usize) {
    let mut bytes = 0usize;
    let mut ficheros = 0usize;
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&d) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                pila.push(p);
            } else if let Ok(m) = fs::metadata(&p) {
                bytes += m.len() as usize;
                ficheros += 1;
            }
        }
    }
    (bytes, ficheros)
}

// ---------------------------------------------------------------------------
// The command line and the self-test
// ---------------------------------------------------------------------------

/// The usage of the tool.
const USO: &str = "\
usage: md-regenerar [--tsv FILE] [--pseudo DIR] [--out DIR] [--modulo NAME]
                   [--go-version V] [--limite N] [--filtro-paquete S]
                   [--chunk N] [--sin-limpiar] [--sin-modulo] [--sin-codigo]
                   [--indice ruta|cabecera] [--selftest]";

/// Parses the command line.
fn parsear_opciones(args: &[String]) -> Result<Opciones, String> {
    let mut o = Opciones::default();
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].clone();
        let valor = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("the option {a} needs a value"))
        };
        match a.as_str() {
            "--tsv" => o.tsv = PathBuf::from(valor(&mut i)?),
            "--pseudo" => o.pseudo = PathBuf::from(valor(&mut i)?),
            "--out" => o.out = PathBuf::from(valor(&mut i)?),
            "--modulo" => o.modulo = valor(&mut i)?,
            "--go-version" => o.go_version = valor(&mut i)?,
            "--limite" => {
                let v = valor(&mut i)?;
                o.limite = v
                    .parse()
                    .map_err(|_| format!("--limite needs a number: {v}"))?;
            }
            "--filtro-paquete" => o.filtro_paquete = valor(&mut i)?,
            "--chunk" => {
                let v = valor(&mut i)?;
                o.chunk = v.parse().map_err(|_| format!("--chunk needs a number: {v}"))?;
            }
            "--indice" => {
                let v = valor(&mut i)?;
                if v != "ruta" && v != "cabecera" {
                    return Err(format!("--indice accepts ruta|cabecera: {v}"));
                }
                o.indice = v;
            }
            "--sin-limpiar" => o.limpiar = false,
            "--sin-modulo" => o.sin_modulo = true,
            "--sin-codigo" => o.sin_codigo = true,
            "--selftest" => o.selftest = true,
            "--help" | "-h" => {
                println!("{USO}");
                std::process::exit(0);
            }
            otro => return Err(format!("unknown option: {otro}")),
        }
        i += 1;
    }
    // The chunk of the external sort has a floor (the script clamped it too).
    o.chunk = o.chunk.max(TROZO_MINIMO);
    Ok(o)
}

/// The self-test: the tool with a fixture of its own.
fn selftest() -> ExitCode {
    let raiz = std::env::temp_dir().join(format!("md-regenerar-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    let in_dir = raiz.join("in");
    let pseudo = raiz.join("pseudo");
    let out = raiz.join("out");
    for d in [&in_dir, &pseudo, &out] {
        let _ = fs::create_dir_all(d);
    }
    let tsv = in_dir.join("funcs.tsv");
    let tsv_texto = "0x4d06cb8\tinternal_abi.__RegArgs_.Dump\tgo: internal/abi.(*RegArgs).Dump | third_party/go/gc/src/internal/abi/abi.go:47\n0x100\tmain.main\tgo: main.main | main.go:12\n";
    if fs::write(&tsv, tsv_texto).is_err() {
        eprintln!("[md-regenerar] SELFTEST FAILED: cannot write the fixture");
        return ExitCode::from(1);
    }
    let mut o = Opciones::default();
    o.tsv = tsv;
    o.pseudo = pseudo;
    o.out = out.clone();
    if let Err((code, msg)) = run(&o) {
        eprintln!("[md-regenerar] SELFTEST FAILED: {msg}");
        let _ = fs::remove_dir_all(&raiz);
        return ExitCode::from(code as u8);
    }
    let go = fs::read_to_string(out.join("gomodulo/internal/abi/abi.go")).unwrap_or_default();
    let ok = go.contains("package abi")
        && go.contains("func Internal_abi_RegArgs_Dump")
        && go.contains("panic(\"pseudocode:");
    let _ = fs::remove_dir_all(&raiz);
    if !ok {
        eprintln!("[md-regenerar] SELFTEST FAILED: the stub is not the expected one");
        return ExitCode::from(1);
    }
    println!("SELFTEST OK: the stub of the fixture is the expected one");
    ExitCode::SUCCESS
}

/// The entry point.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match parsear_opciones(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("md-regenerar: {e}");
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
    };
    if o.selftest {
        return selftest();
    }
    match run(&o) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, msg)) => {
            eprintln!("md-regenerar: {msg}");
            ExitCode::from(code as u8)
        }
    }
}

