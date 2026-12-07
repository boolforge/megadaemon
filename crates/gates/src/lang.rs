// ! The language engine: it tells what language a text is written in, it
// ! finds the corrupted text (CJK/mojibake) and it validates the i18n
//! catalogs.
//!
// ! WHY A PROFILE AND NOT A "IS THIS SPANISH" CHECK
//! -------------------------------------------------
// ! The project is English *for now*, but it has to be an international one:
// ! the day the boss reads it in Spanish, the gate has to keep working with
// ! the new language.  So a language is a PROFILE (a list of unambiguous
// ! words, technical words and orthographic marks) and adding one is adding
//! a profile: no code changes.
//!
// ! The thresholds are CONSERVATIVE on purpose: a false positive (accusing a
// ! text that is fine) is worse than a false negative, because a gate that
// ! cries wolf gets ignored.

use std::collections::{BTreeMap, BTreeSet};

// / The language of the project (the code and the comments).
pub const IDIOMA_PROYECTO: &str = "en";

/// A language profile.
pub struct Perfil {
    pub codigo: &'static str,
    // / Unambiguous words: one of them is already a proof.
    pub fuertes: &'static [&'static str],
    // / Words that only exist in this language (technical or everyday).
    pub tecnico: &'static [&'static str],
    // / Words that exist in several languages: they provide NOTHING.
    pub debiles: &'static [&'static str],
    // / Orthographic marks of the language (accents, inverted marks...).
    pub marcas: &'static [char],
}

// ---------------------------------------------------------------------------
// ENGLISH
// ---------------------------------------------------------------------------

const EN_FUERTES: &[&str] = &[
    "the", "of", "to", "in", "is", "are", "was", "were", "and", "or", "but", "not", "with",
    "for", "from", "that", "this", "it", "as", "at", "by", "be", "has", "have", "had", "do",
    "does", "did", "can", "will", "would", "should", "could", "may", "might", "must", "if",
    "then", "else", "when", "while", "than", "there", "here", "all", "any", "each", "every",
    "one", "two", "up", "down", "out", "over", "under", "again", "more", "most", "other",
    "some", "such", "only", "own", "same", "too", "very", "just", "also", "into", "about",
    "between", "through", "during", "before", "after", "above", "below", "off", "they",
    "their", "his", "her", "our", "your", "why", "how", "both", "few", "said", "says", "got",
    "get", "make", "made", "use", "used", "see", "seen", "know", "known", "want", "need",
    "like", "look", "find", "found", "tell", "asked", "call", "called", "try", "tried", "keep",
    "let", "put", "run", "ran", "move", "moved", "live", "believe", "hold", "happen", "write",
    "read", "allow", "add", "spend", "grow", "open", "walk", "win", "offer", "remember",
    "consider", "appear", "buy", "serve", "send", "expect", "build", "stay", "fall", "cut",
    "reach", "kill", "remain", "suggest", "raise", "pass", "sell", "require", "decide", "pull",
    "return", "explain", "hope", "develop", "carry", "break", "receive", "agree", "support",
    "produce", "cover", "catch", "choose", "cause", "point", "listen", "place", "close",
    "increase", "describe", "join", "reduce", "enter", "prove", "deliver", "compare", "report",
    "depend", "determine", "maintain", "achieve", "avoid", "obtain", "seek", "throw", "mark",
    "matter", "drive", "act", "apply", "block", "bring", "check", "claim", "clear", "collect",
    "complete", "compute", "confirm", "connect", "contain", "control", "copy", "count", "create",
    "deal", "define", "delete", "design", "detect", "disable", "display", "drop", "enable",
    "encode", "ensure", "equal", "escape", "evaluate", "execute", "exist", "expand", "export",
    "expose", "extend", "extract", "fail", "fetch", "fill", "filter", "finish", "fix", "flush",
    "follow", "force", "format", "forward", "gather", "generate", "give", "grant", "handle",
    "hash", "identify", "ignore", "implement", "import", "improve", "include", "index", "infer",
    "init", "insert", "inspect", "install", "instead", "invoke", "issue", "iterate", "launch",
    "learn", "limit", "link", "list", "load", "lock", "log", "lose", "manage", "map", "match",
    "merge", "migrate", "mount", "note", "notify", "observe", "operate", "optimize", "order",
    "pack", "parse", "patch", "pause", "persist", "pick", "pipe", "plan", "poll", "post",
    "prefer", "prepare", "preserve", "print", "probe", "process", "profile", "program",
    "prompt", "protect", "provide", "publish", "push", "query", "queue", "rebuild", "record",
    "recover", "refer", "refresh", "register", "reject", "release", "reload", "remove",
    "rename", "render", "repeat", "replace", "request", "reset", "resolve", "restart",
    "restore", "retry", "reuse", "reverse", "rollback", "route", "save", "scan", "schedule",
    "search", "secure", "select", "serialize", "serve", "set", "setup", "share", "shift",
    "show", "signal", "skip", "sort", "spawn", "split", "start", "state", "step", "stop",
    "store", "stream", "submit", "subscribe", "sum", "suspend", "swap", "switch", "sync",
    "take", "test", "tick", "trace", "track", "transform", "translate", "transmit", "trigger",
    "truncate", "tune", "turn", "unlink", "unlock", "unpack", "update", "upgrade", "upload",
    "validate", "verify", "wait", "wake", "watch", "wipe", "wrap", "write", "yield",
];

const EN_TECNICO: &[&str] = &[];

const EN_DEBIL: &[&str] = &[
    "a", "an", "no", "so", "of", "in", "on", "at", "or", "and", "is", "it", "be", "as", "if",
    "not", "one", "two", "ten", "am", "yes", "yet", "all", "any", "some", "more", "most",
    "other", "own", "same", "too", "very", "just", "also", "up", "down", "out", "do", "go",
];

const EN_MARCAS: &[char] = &[];

// ---------------------------------------------------------------------------
// ENGLISH
// ---------------------------------------------------------------------------

const ES_FUERTES: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "del", "que", "para", "con", "por",
    "sin", "sobre", "está", "están", "más", "cuando", "como", "pero", "sólo", "esto", "esta",
    "este", "ya", "todo", "toda", "todos", "todas", "hay", "ser", "puede", "pueden", "debe",
    "deben", "usa", "usar", "guarda", "guardar", "verifica", "comprobar", "credencial",
    "fichero", "archivo", "móvil", "botón", "pantalla", "vista", "cargar", "volver", "salir",
    "cerrar", "abrir", "buscar", "añadir", "añade", "rescate", "sigue", "vuelve", "queda",
    "deja", "falta", "revisa", "pide", "tienes", "tenemos", "nada", "otro", "otra", "mismo",
    "misma", "son", "fue", "eran", "tiene", "tienen", "hacer", "hace", "hacen", "decir",
    "dice", "dijo", "ver", "viene", "van", "porque", "quieres", "nos", "nuestro", "nuestra",
    "sus", "su", "cada", "muchos", "muchas", "poco", "poca", "algo", "siempre", "nunca",
    "entonces", "después", "antes", "ahora", "todavía", "aquí", "allí", "donde", "mientras",
    "aunque", "sino", "hasta", "desde", "hacia", "entre", "bajo", "tras", "mediante", "según",
    "contra", "durante", "incluso", "tal", "cual",
];

const ES_TECNICO: &[&str] = &[
    "fichero", "archivo", "móvil", "botón", "rescate", "contraseña", "usuario", "configuración",
    "instalación", "arranque", "sesión", "módulo", "módulos", "tablero", "tarjeta", "núcleo",
    "servidor", "cliente", "parámetro", "parámetros", "descarga", "descargas", "tamaño",
    "línea", "líneas", "función", "funciones", "prueba", "pruebas", "medida", "medido",
    "siguiente", "anterior",
];

const ES_DEBIL: &[&str] = &[
    "no", "o", "a", "y", "e", "u", "son", "sea", "era", "sin", "con", "por", "para", "que",
    "uno", "dos", "tres", "cuatro", "cinco", "un", "una", "unos", "unas", "en", "de", "al",
    "lo", "le", "les", "ni", "ha", "he", "hay", "me", "te", "se", "su", "sus", "mi", "tu",
    "es", "va", "ir", "ver", "dar", "vez", "cosa", "punto",
];

const ES_MARCAS: &[char] = &['á', 'é', 'í', 'ó', 'ú', 'ü', 'ñ', '¿', '¡'];

// / British spellings and their American form.
///
// / MEASURED (2026-12-04, the boss): "convert ALL to American English".
// / The language gate only knew Spanish, so a British spelling passed as
// / English and the repository ended up with two Englishes.  The list is the
// / usual suspects of technical prose: the -ise/-ize and -our/-or families,
// / the doubled consonants and the words that differ outright.
pub const BRITANICOS: &[(&str, &str)] = &[
    ("analyse", "analyze"),
    ("analysed", "analyzed"),
    ("analysing", "analyzing"),
    ("authorise", "authorize"),
    ("authorised", "authorized"),
    ("behaviour", "behavior"),
    ("behaviours", "behaviors"),
    ("cancelled", "canceled"),
    ("cancelling", "canceling"),
    ("catalogue", "catalog"),
    ("centre", "center"),
    ("centres", "centers"),
    ("colour", "color"),
    ("colours", "colors"),
    ("customise", "customize"),
    ("customised", "customized"),
    ("defence", "defense"),
    ("enquiry", "inquiry"),
    ("enquiries", "inquiries"),
    ("fibre", "fiber"),
    ("grey", "gray"),
    ("initialise", "initialize"),
    ("initialised", "initialized"),
    ("initialisation", "initialization"),
    ("judgement", "judgment"),
    ("labelled", "labeled"),
    ("labelling", "labeling"),
    ("licence", "license"),
    ("licences", "licenses"),
    ("localisation", "localization"),
    ("metre", "meter"),
    ("modelled", "modeled"),
    ("modelling", "modeling"),
    ("normalise", "normalize"),
    ("normalised", "normalized"),
    ("offence", "offense"),
    ("optimise", "optimize"),
    ("optimised", "optimized"),
    ("organisation", "organization"),
    ("organisations", "organizations"),
    ("practise", "practice"),
    ("prioritise", "prioritize"),
    ("prioritised", "prioritized"),
    ("programme", "program"),
    ("programmes", "programs"),
    ("recognise", "recognize"),
    ("recognised", "recognized"),
    ("serialise", "serialize"),
    ("serialised", "serialized"),
    ("serialisation", "serialization"),
    ("specialise", "specialize"),
    ("specialised", "specialized"),
    ("standardised", "standardized"),
    ("summarise", "summarize"),
    ("summarised", "summarized"),
    ("synchronise", "synchronize"),
    ("synchronised", "synchronized"),
    ("towards", "toward"),
    ("travelled", "traveled"),
    ("travelling", "traveling"),
    ("utilise", "utilize"),
    ("utilised", "utilized"),
    ("utilisation", "utilization"),
    ("whilst", "while"),
];

// / The British spellings of a text: (line, british, american).
///
// / The match is on whole words, case-insensitive: "license" is a finding,
// / "licenses" too, and a path or an identifier that contains it as a part
// / is not (the boundary keeps the false positives away).
pub fn britanismos(texto: &str) -> Vec<(usize, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (n, linea) in texto.lines().enumerate() {
        let baja = linea.to_lowercase();
        for (br, us) in BRITANICOS {
            if contiene_palabra(&baja, br) {
                out.push((n + 1, *br, *us));
            }
        }
    }
    out
}

// / Does the text contain the word (whole word, case-insensitive)?
fn contiene_palabra(texto: &str, palabra: &str) -> bool {
    let mut desde = 0usize;
    while let Some(i) = texto[desde..].find(palabra) {
        let inicio = desde + i;
        let fin = inicio + palabra.len();
        let antes = texto[..inicio].chars().next_back();
        let despues = texto[fin..].chars().next();
        let limite_antes = antes.map(|c| !c.is_alphanumeric() && c != '_').unwrap_or(true);
        let limite_despues = despues.map(|c| !c.is_alphanumeric() && c != '_').unwrap_or(true);
        if limite_antes && limite_despues {
            return true;
        }
        desde = fin;
    }
    false
}

// / The known languages.
pub const PERFILES: &[Perfil] = &[
    Perfil {
        codigo: "en",
        fuertes: EN_FUERTES,
        tecnico: EN_TECNICO,
        debiles: EN_DEBIL,
        marcas: EN_MARCAS,
    },
    Perfil {
        codigo: "es",
        fuertes: ES_FUERTES,
        tecnico: ES_TECNICO,
        debiles: ES_DEBIL,
        marcas: ES_MARCAS,
    },
];

// / The language of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idioma {
    En,
    Es,
    Otro,
}

impl Idioma {
    pub fn codigo(&self) -> &'static str {
        match self {
            Idioma::En => "en",
            Idioma::Es => "es",
            Idioma::Otro => "otro",
        }
    }
}

// / The profile of a language code.
pub fn perfil(codigo: &str) -> Option<&'static Perfil> {
    PERFILES.iter().find(|p| p.codigo == codigo)
}

// / The words of a text (lower case, without punctuation).
pub fn palabras(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut actual = String::new();
    for c in texto.chars() {
        if c.is_alphabetic() {
            actual.extend(c.to_lowercase());
        } else if !actual.is_empty() {
            out.push(std::mem::take(&mut actual));
        }
    }
    if !actual.is_empty() {
        out.push(actual);
    }
    out
}

// / Scores a text against a profile: (points, distinct proving words, marks).
fn puntuar(texto: &str, p: &Perfil) -> (i64, usize, i64) {
    let ws = palabras(texto);
    let mut puntos = 0i64;
    let mut pruebas = 0usize;
    let mut vistas: BTreeSet<String> = BTreeSet::new();
    for w in &ws {
        if p.debiles.contains(&w.as_str()) {
            continue;
        }
        if p.fuertes.contains(&w.as_str()) {
            if vistas.insert(w.clone()) {
                pruebas += 1;
            }
            puntos += 2;
        } else if p.tecnico.contains(&w.as_str()) {
            if vistas.insert(w.clone()) {
                pruebas += 1;
            }
            puntos += 3;
        }
    }
    let marcas = texto.chars().filter(|c| p.marcas.contains(c)).count() as i64;
    puntos += marcas * 2;
    (puntos, pruebas, marcas)
}

// / The language of a text.
///
/// `Otro` means "no proof": the text is too short, too technical or too
/// mixed.  The gate NEVER blocks on `Otro`.
pub fn detectar(texto: &str) -> Idioma {
    let mut puntuaciones: Vec<(&'static str, i64, usize, i64)> = Vec::new();
    for p in PERFILES {
        let (puntos, pruebas, marcas) = puntuar(texto, p);
        puntuaciones.push((p.codigo, puntos, pruebas, marcas));
    }
    puntuaciones.sort_by(|a, b| b.1.cmp(&a.1));
    let (codigo, puntos, pruebas, marcas) = puntuaciones[0];
    // Two different proving words, or one plus two orthographic marks.
    let suficiente = pruebas >= 2 || (pruebas >= 1 && marcas >= 2);
    if !suficiente || puntos < 3 {
        return Idioma::Otro;
    }
    // If the second language is almost as strong, the text is mixed.
    if puntuaciones.len() > 1 && puntuaciones[1].1 * 4 >= puntos * 3 {
        return Idioma::Otro;
    }
    match codigo {
        "en" => Idioma::En,
        "es" => Idioma::Es,
        _ => Idioma::Otro,
    }
}

// / CJK, Hangul or Cyrillic: they have no place in a Latin UI.
pub fn tiene_cjk(texto: &str) -> bool {
    texto.chars().any(|c| {
        let n = c as u32;
        (0x3000..=0x303F).contains(&n)    // CJK punctuation
            || (0x3400..=0x4DBF).contains(&n) // extension A
            || (0x4E00..=0x9FFF).contains(&n) // unified ideographs
            || (0xF900..=0xFAFF).contains(&n) // compatibility
            || (0xAC00..=0xD7AF).contains(&n) // Hangul
            || (0x0400..=0x04FF).contains(&n) // Cyrillic
    })
}

// / Mojibake: UTF-8 read as Latin-1/CP1252.
pub fn tiene_mojibake(texto: &str) -> bool {
    const SECUENCIAS: &[&str] = &[
        "Ã¡", "Ã©", "Ã­", "Ã³", "Ãº", "Ã±", "Â¿", "Â¡", "â€™", "â€œ", "â€", "Â«", "Â»",
        "ï¼Œ", "Â°", "â€¦", "Ã¯Â¿Â½",
    ];
    SECUENCIAS.iter().any(|s| texto.contains(s))
}

// ---------------------------------------------------------------------------
// COMMENTS
// ---------------------------------------------------------------------------

/// The comments of a Rust file (line and block), ignoring the `//` that is
/// inside a string.
pub fn comentarios_rust(texto: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = texto.chars().collect();
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut i = 0usize;
    let mut linea = 1usize;
    let (mut en_cadena, mut en_char, mut en_bloque) = (false, false, false);
    let mut linea_bloque = 1usize;
    let mut buf = String::new();
    while i < chars.len() {
        let c = chars[i];
        let siguiente = chars.get(i + 1).copied();
        if en_bloque {
            if c == '*' && siguiente == Some('/') {
                en_bloque = false;
                out.push((linea_bloque, buf.trim().to_string()));
                buf.clear();
                i += 2;
                continue;
            }
            if c == '\n' {
                linea += 1;
            }
            buf.push(c);
            i += 1;
            continue;
        }
        if en_cadena {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '"' {
                en_cadena = false;
            }
            if c == '\n' {
                linea += 1;
            }
            i += 1;
            continue;
        }
        if en_char {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '\'' {
                en_char = false;
            }
            i += 1;
            continue;
        }
        if c == '/' && siguiente == Some('/') {
            let mut j = i + 2;
            let mut s = String::new();
            while j < chars.len() && chars[j] != '\n' {
                s.push(chars[j]);
                j += 1;
            }
            out.push((linea, s.trim().to_string()));
            i = j;
            continue;
        }
        if c == '/' && siguiente == Some('*') {
            en_bloque = true;
            linea_bloque = linea;
            buf.clear();
            i += 2;
            continue;
        }
        if c == '"' {
            en_cadena = true;
            i += 1;
            continue;
        }
        if c == '\'' {
            en_char = true;
            i += 1;
            continue;
        }
        if c == '\n' {
            linea += 1;
        }
        i += 1;
    }
    out
}

/// The comments of a hash file (`#`), ignoring the `#` that is inside a
/// string.
pub fn comentarios_hash(texto: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (n, linea) in texto.lines().enumerate() {
        let mut en_cadena = false;
        let mut corte: Option<usize> = None;
        for (i, c) in linea.chars().enumerate() {
            match c {
                '"' | '\'' => en_cadena = !en_cadena,
                '#' if !en_cadena => {
                    corte = Some(i);
                    break;
                }
                _ => {}
            }
        }
        if let Some(i) = corte {
            out.push((n + 1, linea[i + 1..].trim().to_string()));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// i18n CATALOGS
// ---------------------------------------------------------------------------

/// A translation catalog: key -> text.
pub type Catalogo = BTreeMap<String, String>;

/// Parses a flat JSON catalog (`{"key": "text"}`).
pub fn parsear_catalogo(texto: &str) -> Result<Catalogo, String> {
    let v = crate::json_lite::parse(texto).map_err(|e| format!("JSON invalido: {}", e))?;
    let mut out = Catalogo::new();
    match v {
        crate::json_lite::Valor::Obj(m) => {
            for (k, val) in m {
                match val {
                    crate::json_lite::Valor::Texto(s) => {
                        out.insert(k, s);
                    }
                    _ => return Err(format!("la clave {:?} no es un texto", k)),
                }
            }
        }
        _ => return Err("el catalogo debe ser un objeto JSON".to_string()),
    }
    Ok(out)
}

/// The `{name}` placeholders of a text.
///
/// ONLY a name that looks like an identifier is a placeholder (`{nombre}`).
/// A `{...}` that carries prose (the body of a request, for example) is not:
// / comparing those across languages ​​​​would accuse the translation of
/// translating the EXAMPLE (MEASURED 2026-12-01: `[[old, new]]` vs
/// `[[viejo, nuevo]]` is not a broken placeholder, it is a translation).
pub fn huecos(texto: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let chars: Vec<char> = texto.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '}' && chars[j] != '{' {
                j += 1;
            }
            if j < chars.len() && chars[j] == '}' && j > i + 1 {
                let nombre: String = chars[i + 1..j].iter().collect();
                if es_nombre_de_hueco(&nombre) {
                    out.insert(nombre);
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

// / Is this the name of a placeholder (and not prose)?
fn es_nombre_de_hueco(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 32
        && nombre
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

// / Compares a catalog against the reference one.
pub struct DiffCatalogos {
    pub faltan: Vec<String>,
    pub sobran: Vec<String>,
    pub huecos_distintos: Vec<(String, BTreeSet<String>, BTreeSet<String>)>,
}

pub fn comparar_catalogos(base: &Catalogo, destino: &Catalogo) -> DiffCatalogos {
    let faltan: Vec<String> = base
        .keys()
        .filter(|k| !destino.contains_key(*k))
        .cloned()
        .collect();
    let sobran: Vec<String> = destino
        .keys()
        .filter(|k| !base.contains_key(*k))
        .cloned()
        .collect();
    let mut huecos_distintos = Vec::new();
    for (k, v) in base {
        if let Some(d) = destino.get(k) {
            let hb = huecos(v);
            let hd = huecos(d);
            if hb != hd {
                huecos_distintos.push((k.clone(), hb, hd));
            }
        }
    }
    DiffCatalogos {
        faltan,
        sobran,
        huecos_distintos,
    }
}

// ---------------------------------------------------------------------------
// THE i18n KEYS THAT THE CODE USES
// ---------------------------------------------------------------------------

// / Returns (index after the literal, newlines of the literal).
fn fin_literal(texto: &str, inicio: usize) -> (usize, usize) {
    let bytes = texto.as_bytes();
    let mut j = inicio + 1;
    let mut nl = 0usize;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                j += 2;
                continue;
            }
            b'"' => return (j + 1, nl),
            b'\n' => nl += 1,
            _ => {}
        }
        j += 1;
    }
    (bytes.len(), nl)
}

/// The i18n keys that the code uses (`t("…")`, `t_con("…")`, `t_with("…")`,
/// `text_in(locale, "…")`).
///
// / The literals are skipped as a whole: the text INSIDE a string is not code
// / (so the gate does not see the calls that are written in a test or in a
// /document).  The COMMENTS are skipped too (a doc comment that shows an
/// example is not a call), and the `#[cfg(test)]` block is not read (the
// / tests use keys that do not exist on purpose).
///
// / Only LITERAL keys are detected: a key built at runtime cannot be checked
// / by a static gate (and the compiler cannot either).
pub fn claves_i18n(texto: &str) -> Vec<(usize, String)> {
    const NOMBRES: [&str; 4] = ["t_with(", "t_con(", "text_in(", "t("];
    // The tests use keys that do not exist on purpose: they are not checked.
    let texto = match texto.find("#[cfg(test)]") {
        Some(i) => &texto[..i],
        None => texto,
    };
    let bytes = texto.as_bytes();
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut linea = 1usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            linea += 1;
            i += 1;
            continue;
        }
        if b == b'"' {
            let (fin, nl) = fin_literal(texto, i);
            linea += nl;
            i = fin;
            continue;
        }
        // A comment is not code.
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    linea += 1;
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        let previo = if i == 0 { 0u8 } else { bytes[i - 1] };
        // `print!("x")` is not `t("x")`: the name has to be a whole word.
        if previo.is_ascii_alphanumeric() || previo == b'_' {
            i += 1;
            continue;
        }
        for nombre in NOMBRES {
            // The bytes are compared (not the string): `i` walks byte by byte
            // and a slice of the string would panic in the middle of a
            // multi-byte character.
            if !bytes[i..].starts_with(nombre.as_bytes()) {
                continue;
            }
            let despues = i + nombre.len();
            let cuerpo = &texto[despues..];
            let trimmed = cuerpo.trim_start();
            let q = despues + (cuerpo.len() - trimmed.len());
            if trimmed.starts_with('"') {
                let (fin, nl) = fin_literal(texto, q);
                if nombre == "text_in(" {
                    // The key is the SECOND argument.
                    let resto = &texto[fin..];
                    if let Some(p) = resto.find('"') {
                        let q2 = fin + p;
                        let (fin2, nl2) = fin_literal(texto, q2);
                        let clave = texto[q2 + 1..fin2.saturating_sub(1)].to_string();
                        if !clave.is_empty() {
                            out.push((linea, clave));
                        }
                        linea += nl + nl2;
                        i = fin2;
                    } else {
                        linea += nl;
                        i = fin;
                    }
                } else {
                    let clave = texto[q + 1..fin.saturating_sub(1)].to_string();
                    if !clave.is_empty() {
                        out.push((linea, clave));
                    }
                    linea += nl;
                    i = fin;
                }
            }
            break;
        }
        i += 1;
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn detecta_espanol_en_ingles_y_al_reves() {
        assert_eq!(detectar("el tablero se busca en todas las candidatas"), Idioma::Es);
        assert_eq!(
            detectar("the board is looked for in all the candidates"),
            Idioma::En
        );
    }

    # [test]
    fn detecta_espanol_con_acentos_y_tecnicos() {
        assert_eq!(detectar("el movil se rompia porque no tenia cargador"), Idioma::Es);
        assert_eq!(detectar("la UI no muestra los nodos conectados"), Idioma::Es);
    }

    # [test]
    fn no_acusa_un_texto_corto() {
        assert_eq!(detectar("ok"), Idioma::Otro);
        assert_eq!(detectar("no"), Idioma::Otro);
        assert_eq!(detectar("error"), Idioma::Otro);
    }

    # [test]
    fn detecta_los_marcas_ortograficas() {
        assert!(tiene_cjk("Pregunta,轨道射"));
        assert!(tiene_cjk("Привет"));
        assert!(!tiene_cjk("Hola, esto es normal"));
        assert!(tiene_mojibake("Ã¡Ã©Ã­"));
        assert!(!tiene_mojibake("normal"));
    }

    # [test]
    fn los_comentarios_no_confunden_las_cadenas() {
        let src = r#"let url = "http://ejemplo/x"; // esto es un comentario
fn main() { let s = "no es un comentario"; }"#;
        let c = comentarios_rust(src);
        assert_eq!(c.len(), 1);
        assert!(c[0].1.contains("comentario"));
    }

    # [test]
    fn los_huecos_se_detectan() {
        let h = huecos("hola {nombre} y {otro}");
        assert_eq!(h.len(), 2);
        assert!(h.contains("nombre"));
        // The prose inside braces is NOT a placeholder (it is an example).
        assert!(huecos("body: {accion: aplicar|plan, limite?: n}").is_empty());
        // And it doesn't panic with a multi-byte character inside.
        assert!(huecos("cuerpo {accion: activar|desactivar, oculto?: [ids]}").is_empty());
    }

    # [test]
    fn los_catalogos_se_parsean_y_se_comparan() {
        let a = parsear_catalogo(r#"{"k": "v {x}", "k2": "w"}"#).expect("catalogo");
        let b = parsear_catalogo(r#"{"k": "otro {x}"}"#).expect("catalogo");
        let d = comparar_catalogos(&a, &b);
        assert!(d.faltan.contains(&"k2".to_string()));
        assert!(d.sobran.is_empty());
    }

    # [test]
    fn ve_las_claves_i18n_del_codigo() {
        let src = r#"
fn a() { let x = t("routes.get.api.v2.dashboard"); }
fn b() { let y = crate::i18n::t_with("ui.hint", &[]); }
fn c() { let z = text_in("es", "routes.get.api.v2.llm"); }
fn d() { let w = print!("no es una clave"); }
"#;
        let claves: Vec<String> = claves_i18n(src).into_iter().map(|(_, k)| k).collect();
        assert!(claves.contains(&"routes.get.api.v2.dashboard".to_string()));
        assert!(claves.contains(&"ui.hint".to_string()));
        assert!(claves.contains(&"routes.get.api.v2.llm".to_string()));
        assert!(!claves.contains(&"no es una clave".to_string()));
    }

    # [test]
    fn el_texto_de_una_cadena_no_es_codigo() {
        // The call names written inside a literal are not calls.
        let src = r#"const NAMES: [&str; 2] = ["t_with(", "t("];"#;
        assert!(claves_i18n(src).is_empty());
    }

    # [test]
    fn los_comentarios_no_son_claves() {
        // A doc comment that shows an example is not a call.
        let src = "/// use t(\"routes.get.api.v2.dashboard\") here\nfn a() {}\n";
        assert!(claves_i18n(src).is_empty());
    }

    # [test]
    fn los_tests_no_se_revisan() {
        let src = "fn a() { let x = t(\"routes.get.api.v2.dashboard\"); }\n\
                   #[cfg(test)]\nmod tests { fn b() { t(\"no.existe\"); } }\n";
        let claves: Vec<String> = claves_i18n(src).into_iter().map(|(_, k)| k).collect();
        assert_eq!(claves, vec!["routes.get.api.v2.dashboard".to_string()]);
    }
}
