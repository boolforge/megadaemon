//! Language detection, comment extraction, corrupted-text (CJK/mojibake)
//! scanning, British-spelling checks, and i18n catalog validation.
//!
//! WHY PROFILES INSTEAD OF HARDCODED "IS THIS SPANISH" CHECKS
//! ----------------------------------------------------------
//! Each language is described as a data profile (strong proving words,
//! domain-specific words, ambiguous weak words, and orthographic marks).
//! Thresholds are intentionally conservative for single-token noise while
//! accurately catching Spanish prose and Spanish identifiers inside comments.

use crate::lex;
use std::collections::{BTreeMap, BTreeSet};

/// Target language of the project (code, identifiers, and comments).
pub const IDIOMA_PROYECTO: &str = "en";

/// A language scoring profile.
pub struct Perfil {
    /// Two-letter language code (`"en"`, `"es"`).
    pub codigo: &'static str,
    /// Unambiguous words that provide strong evidence for this language.
    pub fuertes: &'static [&'static str],
    /// Technical/domain words specific to this language.
    pub tecnico: &'static [&'static str],
    /// Short or cross-language words that provide no evidence on their own.
    pub debiles: &'static [&'static str],
    /// Language-specific orthographic characters (accents, inverted marks).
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
    "validate", "verify", "wait", "wake", "watch", "wipe", "wrap", "yield",
];

const EN_TECNICO: &[&str] = &[];

// Only short words that genuinely collide with Spanish or code abbreviations.
// Previously this erroneously duplicated ~25 unambiguous English words from
// EN_FUERTES (`and`, `not`, `other`, `more`, `most`, `some`, `very`, ...),
// silently zeroing them out during scoring.
const EN_DEBIL: &[&str] = &[
    "a", "an", "no", "so", "in", "on", "at", "as", "am", "do", "go", "up", "ten",
];

const EN_MARCAS: &[char] = &[];

// ---------------------------------------------------------------------------
// SPANISH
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

// Cross-language, locale, or technical-abbreviation words that should not
// count as Spanish evidence on their own. Unambiguous Spanish words (`para`,
// `por`, `que`, `una`, `unos`, `unas`, `hay`, `sus`) are NOT suppressed here.
const ES_DEBIL: &[&str] = &[
    "no", "o", "a", "y", "e", "u", "son", "sea", "era", "sin", "con", "uno", "dos", "un", "en",
    "de", "al", "lo", "le", "les", "ni", "ha", "he", "me", "te", "se", "su", "mi", "tu", "es",
    "va", "ir", "ver", "dar",
];

const ES_MARCAS: &[char] = &['á', 'é', 'í', 'ó', 'ú', 'ü', 'ñ', '¿', '¡'];

/// British spellings and their American English replacements.
///
/// MEASURED (2026-12-04): the repository targets American English exclusively.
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

/// Returns British spellings found in `texto` as `(1-based line, british, american)`.
///
/// Matching is whole-word and case-insensitive so longer words or identifiers
/// containing the spelling as a substring are not flagged.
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

/// Returns `true` if `texto` contains `palabra` on whole-word boundaries.
fn contiene_palabra(texto: &str, palabra: &str) -> bool {
    let mut desde = 0usize;
    while let Some(i) = texto[desde..].find(palabra) {
        let inicio = desde + i;
        let fin = inicio + palabra.len();
        let antes = texto[..inicio].chars().next_back();
        let despues = texto[fin..].chars().next();
        let limite_antes = antes.map(|c| !c.is_alphanumeric() && c != '_').unwrap_or(true);
        let limite_despues = despues
            .map(|c| !c.is_alphanumeric() && c != '_')
            .unwrap_or(true);
        if limite_antes && limite_despues {
            return true;
        }
        desde = fin;
    }
    false
}

/// Registered language profiles.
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

/// Classified language of a text fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idioma {
    En,
    Es,
    Otro,
}

impl Idioma {
    /// Two-letter code (or `"otro"` when inconclusive).
    pub fn codigo(&self) -> &'static str {
        match self {
            Idioma::En => "en",
            Idioma::Es => "es",
            Idioma::Otro => "otro",
        }
    }
}

/// Looks up a language profile by code.
pub fn perfil(codigo: &str) -> Option<&'static Perfil> {
    PERFILES.iter().find(|p| p.codigo == codigo)
}

/// Extracts lowercase alphabetic words from `texto`.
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

/// Splits an identifier (`snake_case`, `CamelCase`, `SCREAMING_SNAKE`, or
/// mixed) into lowercase alphabetic component words.
pub fn palabras_ident(ident: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = ident.chars().collect();
    for (idx, &c) in chars.iter().enumerate() {
        if !c.is_alphabetic() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let prev = idx.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(idx + 1).copied();
        let camel_boundary = if c.is_uppercase() {
            let after_lower = prev.map(|p| p.is_lowercase()).unwrap_or(false);
            let acronym_end = prev.map(|p| p.is_uppercase()).unwrap_or(false)
                && next.map(|n| n.is_lowercase()).unwrap_or(false);
            after_lower || acronym_end
        } else {
            false
        };
        if camel_boundary && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Scores `texto` against a language profile: `(points, distinct proving words, marks)`.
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

/// Detects the language of `texto`.
///
/// Returns `Idioma::Otro` when there is insufficient evidence (too short,
/// purely symbolic/technical, or evenly mixed). The gate never blocks on `Otro`.
pub fn detectar(texto: &str) -> Idioma {
    let mut puntuaciones: Vec<(&'static str, i64, usize, i64)> = Vec::new();
    for p in PERFILES {
        let (puntos, pruebas, marcas) = puntuar(texto, p);
        puntuaciones.push((p.codigo, puntos, pruebas, marcas));
    }
    puntuaciones.sort_by(|a, b| b.1.cmp(&a.1));
    let (codigo, puntos, pruebas, marcas) = puntuaciones[0];
    // Require at least two distinct proving words, or one plus two orthographic marks.
    let suficiente = pruebas >= 2 || (pruebas >= 1 && marcas >= 2);
    if !suficiente || puntos < 3 {
        return Idioma::Otro;
    }
    // If the runner-up is almost as strong, classify as mixed/inconclusive.
    if puntuaciones.len() > 1 && puntuaciones[1].1 * 4 >= puntos * 3 {
        return Idioma::Otro;
    }
    match codigo {
        "en" => Idioma::En,
        "es" => Idioma::Es,
        _ => Idioma::Otro,
    }
}

/// Returns `true` if `texto` contains CJK, Hangul, or Cyrillic characters.
pub fn tiene_cjk(texto: &str) -> bool {
    texto.chars().any(|c| {
        let n = c as u32;
        (0x3000..=0x303F).contains(&n)    // CJK punctuation
            || (0x3400..=0x4DBF).contains(&n) // CJK Extension A
            || (0x4E00..=0x9FFF).contains(&n) // CJK Unified Ideographs
            || (0xF900..=0xFAFF).contains(&n) // CJK Compatibility Ideographs
            || (0xAC00..=0xD7AF).contains(&n) // Hangul Syllables
            || (0x0400..=0x04FF).contains(&n) // Cyrillic
    })
}

/// Returns `true` if `texto` contains common UTF-8-as-Latin-1 mojibake sequences.
pub fn tiene_mojibake(texto: &str) -> bool {
    const SECUENCIAS: &[&str] = &[
        "Ã¡", "Ã©", "Ã­", "Ã³", "Ãº", "Ã±", "Â¿", "Â¡", "â€™", "â€œ", "â€", "Â«", "Â»",
        "ï¼Œ", "Â°", "â€¦", "Ã¯Â¿Â½",
    ];
    SECUENCIAS.iter().any(|s| texto.contains(s))
}

// ---------------------------------------------------------------------------
// COMMENT EXTRACTORS
// ---------------------------------------------------------------------------

/// Extracts all line, doc, and block comments from Rust source as
/// `(1-based line, trimmed comment text)`.
///
/// Uses [`lex::extract_rust_comments`] so lifetimes (`'static`, `'a`), char
/// literals, raw strings (`r#"..."#`, `br#"..."#`), multi-line normal strings,
/// nested block comments, and CRLF line endings never cause line-number drift.
pub fn comentarios_rust(texto: &str) -> Vec<(usize, String)> {
    lex::extract_rust_comments(texto)
        .into_iter()
        .map(|c| (c.line, c.text))
        .collect()
}

/// Extracts `#` comments from shell scripts (exact 1-based line numbers).
///
/// Properly handles multi-byte UTF-8 via `char_indices()`, matching single vs.
/// double quotes, backslash escapes inside double quotes, line-1 shebangs
/// (`#!/...`), and shell word-start rules so `$#`, `${#var}`, `${var#pat}`,
/// and `http://example#anchor` are not misparsed as comments.
pub fn comentarios_shell(texto: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (n, raw_line) in texto.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        // Skip line-1 shebang (`#!/usr/bin/env bash`).
        if n == 0 && line.starts_with("#!") {
            continue;
        }
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut prev_unquoted: Option<char> = None;
        let mut cut: Option<usize> = None;

        for (byte_idx, c) in line.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match quote {
                Some('\'') => {
                    // Single-quoted shell strings have no backslash escaping.
                    if c == '\'' {
                        quote = None;
                        prev_unquoted = Some(c);
                    }
                }
                Some('"') => match c {
                    '\\' => escaped = true,
                    '"' => {
                        quote = None;
                        prev_unquoted = Some(c);
                    }
                    _ => {}
                },
                Some(_) => unreachable!(),
                None => match c {
                    '\\' => {
                        escaped = true;
                        prev_unquoted = Some(c);
                    }
                    '\'' | '"' => {
                        quote = Some(c);
                    }
                    '#' => {
                        let starts_word = match prev_unquoted {
                            None => true,
                            Some(p) => {
                                p.is_whitespace() || matches!(p, ';' | '&' | '|' | '(' | ')')
                            }
                        };
                        if starts_word {
                            cut = Some(byte_idx);
                            break;
                        }
                        prev_unquoted = Some(c);
                    }
                    _ => {
                        prev_unquoted = Some(c);
                    }
                },
            }
        }
        if let Some(byte_idx) = cut {
            out.push((n + 1, line[byte_idx + 1..].trim().to_string()));
        }
    }
    out
}

/// Extracts `#` comments from Python source (exact 1-based line numbers).
///
/// Tracks single-line strings (`'...'`, `"..."` with `\` escapes) and
/// multi-line triple-quoted strings (`'''...'''`, `"""..."""`) so `#` inside
/// strings or docstrings is not mistaken for a `#` line comment, and safely
/// handles multi-byte UTF-8 characters.
pub fn comentarios_python(texto: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut triple_quote: Option<char> = None;

    for (n, raw_line) in texto.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if n == 0 && line.starts_with("#!") {
            continue;
        }
        let b = line.as_bytes();
        let len = b.len();
        let mut i = 0usize;
        let mut single_line_quote: Option<char> = None;
        let mut cut: Option<usize> = None;

        while i < len {
            if let Some(tq) = triple_quote {
                let q = tq as u8;
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if i + 2 < len && b[i] == q && b[i + 1] == q && b[i + 2] == q {
                    triple_quote = None;
                    i += 3;
                    continue;
                }
                i += 1;
                continue;
            }

            if let Some(sq) = single_line_quote {
                let q = sq as u8;
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if b[i] == q {
                    single_line_quote = None;
                }
                i += 1;
                continue;
            }

            match b[i] {
                b'"' | b'\'' => {
                    let q = b[i];
                    if i + 2 < len && b[i + 1] == q && b[i + 2] == q {
                        triple_quote = Some(q as char);
                        i += 3;
                    } else {
                        single_line_quote = Some(q as char);
                        i += 1;
                    }
                }
                b'#' => {
                    cut = Some(i);
                    break;
                }
                _ => {
                    i += 1;
                }
            }
        }

        if let Some(byte_idx) = cut {
            out.push((n + 1, line[byte_idx + 1..].trim().to_string()));
        }
    }
    out
}

/// Extracts `#` comments from hash-commented files (backward-compatible entry
/// point delegating to [`comentarios_shell`]).
pub fn comentarios_hash(texto: &str) -> Vec<(usize, String)> {
    comentarios_shell(texto)
}

// ---------------------------------------------------------------------------
// i18n CATALOGS
// ---------------------------------------------------------------------------

/// A translation catalog: key -> translated text.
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

/// Extracts `{name}` placeholders from a catalog entry.
///
/// Only identifier-like names (`[A-Za-z0-9_-]{1,32}`) count as placeholders;
/// prose examples in braces (`{action: apply|plan}`) are ignored.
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

/// Returns `true` if `nombre` looks like a placeholder name rather than prose.
fn es_nombre_de_hueco(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre.len() <= 32
        && nombre
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// Comparison result between a base catalog and a target locale catalog.
pub struct DiffCatalogos {
    pub faltan: Vec<String>,
    pub sobran: Vec<String>,
    pub huecos_distintos: Vec<(String, BTreeSet<String>, BTreeSet<String>)>,
}

/// Compares `destino` against reference catalog `base`.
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
// i18n KEY EXTRACTION FROM RUST CODE
// ---------------------------------------------------------------------------

/// Scans a normal string literal starting at opening `"` at `inicio`, returning
/// `(byte_index_after_closing_quote, newline_count)`.
fn fin_literal(texto: &str, inicio: usize) -> (usize, usize) {
    let bytes = texto.as_bytes();
    let mut j = inicio + 1;
    let mut nl = 0usize;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                j += 1;
                if j < bytes.len() {
                    if bytes[j] == b'\r' && bytes.get(j + 1) == Some(&b'\n') {
                        nl += 1;
                        j += 2;
                    } else if bytes[j] == b'\n' {
                        nl += 1;
                        j += 1;
                    } else {
                        j += 1;
                    }
                }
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

/// Finds the byte offset of the first real `#[cfg(test)]` outside comments and
/// string literals.
fn find_cfg_test_offset(texto: &str) -> Option<usize> {
    let masked = lex::sin_comentarios(texto);
    masked.find("#[cfg(test)]")
}

/// Extracts literal i18n keys called via `t("...")`, `t_con("...")`,
/// `t_with("...")`, and `text_in(locale, "...")` with exact 1-based line
/// numbers.
///
/// Skips comments (including nested block comments), string/raw-string
/// literals, char literals, and everything from `#[cfg(test)]` onward.
pub fn claves_i18n(texto: &str) -> Vec<(usize, String)> {
    const NOMBRES: [&str; 4] = ["t_with(", "t_con(", "text_in(", "t("];
    let texto = match find_cfg_test_offset(texto) {
        Some(i) => &texto[..i],
        None => texto,
    };
    let bytes = texto.as_bytes();
    let n = bytes.len();
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut linea = 1usize;
    let mut i = 0usize;

    while i < n {
        let b = bytes[i];
        if b == b'\n' {
            linea += 1;
            i += 1;
            continue;
        }
        // Skip line comments.
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Skip nested block comments.
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 1usize;
            i += 2;
            while i < n && depth > 0 {
                if bytes[i] == b'\n' {
                    linea += 1;
                    i += 1;
                } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        // Skip raw strings (`r#"..."#`, `br#"..."#`, `cr#"..."#`).
        if matches!(b, b'r' | b'b' | b'c') {
            if let Some((prefix_len, hashes)) = lex::raw_string_prefix(bytes, i) {
                i += prefix_len;
                let mut term = Vec::with_capacity(hashes + 1);
                term.push(b'"');
                term.extend(std::iter::repeat(b'#').take(hashes));
                let end = bytes[i..]
                    .windows(term.len())
                    .position(|w| w == term.as_slice())
                    .map(|p| i + p + term.len())
                    .unwrap_or(n);
                linea += bytes[i..end].iter().filter(|&&c| c == b'\n').count();
                i = end;
                continue;
            }
        }
        // Skip character literals (so `'"'` never opens a string).
        if b == b'\'' {
            if let Some(len) = lex::char_literal_len(&bytes[i..]) {
                i += len;
                continue;
            }
        }
        // Skip normal string literals.
        if b == b'"' {
            let (fin, nl) = fin_literal(texto, i);
            linea += nl;
            i = fin;
            continue;
        }

        let previo = if i == 0 { 0u8 } else { bytes[i - 1] };
        if lex::es_palabra(previo) {
            i += 1;
            continue;
        }

        let mut matched = false;
        for nombre in NOMBRES {
            if !bytes[i..].starts_with(nombre.as_bytes()) {
                continue;
            }
            let call_line = linea;
            let after_open = i + nombre.len();
            let body = &texto[after_open..];
            let trimmed = body.trim_start();
            let ws_len = body.len() - trimmed.len();
            let ws_nl = body[..ws_len].matches('\n').count();
            let q = after_open + ws_len;

            if nombre == "text_in(" {
                // First argument can be a string literal OR a variable/expr before `,`.
                let mut cursor = q;
                let mut extra_nl = ws_nl;
                if trimmed.starts_with('"') {
                    let (fin1, nl1) = fin_literal(texto, q);
                    cursor = fin1;
                    extra_nl += nl1;
                } else {
                    while cursor < n && bytes[cursor] != b',' && bytes[cursor] != b')' {
                        if bytes[cursor] == b'\n' {
                            extra_nl += 1;
                        }
                        cursor += 1;
                    }
                }
                // Advance to comma, then whitespace, then second argument literal.
                while cursor < n && bytes[cursor] != b',' && bytes[cursor] != b')' {
                    if bytes[cursor] == b'\n' {
                        extra_nl += 1;
                    }
                    cursor += 1;
                }
                if bytes.get(cursor) == Some(&b',') {
                    cursor += 1;
                    while cursor < n && bytes[cursor].is_ascii_whitespace() {
                        if bytes[cursor] == b'\n' {
                            extra_nl += 1;
                        }
                        cursor += 1;
                    }
                    if bytes.get(cursor) == Some(&b'"') {
                        let (fin2, nl2) = fin_literal(texto, cursor);
                        let clave = texto[cursor + 1..fin2.saturating_sub(1)].to_string();
                        if !clave.is_empty() {
                            out.push((call_line, clave));
                        }
                        linea += extra_nl + nl2;
                        i = fin2;
                        matched = true;
                        break;
                    }
                }
            } else if trimmed.starts_with('"') {
                let (fin, nl) = fin_literal(texto, q);
                let clave = texto[q + 1..fin.saturating_sub(1)].to_string();
                if !clave.is_empty() {
                    out.push((call_line, clave));
                }
                linea += ws_nl + nl;
                i = fin;
                matched = true;
                break;
            }
            break;
        }
        if !matched {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_spanish_and_english_prose() {
        assert_eq!(
            detectar("el tablero se busca en todas las candidatas"),
            Idioma::Es
        );
        assert_eq!(
            detectar("the board is looked for in all the candidates"),
            Idioma::En
        );
    }

    #[test]
    fn detects_spanish_with_accents_and_technical_terms() {
        assert_eq!(
            detectar("el movil se rompia porque no tenia cargador"),
            Idioma::Es
        );
        assert_eq!(
            detectar("la UI no muestra los nodos conectados"),
            Idioma::Es
        );
        // Previously missed because `para` and `una` were duplicated in ES_DEBIL.
        assert_eq!(detectar("para guardar una configuracion"), Idioma::Es);
    }

    #[test]
    fn pure_english_with_common_words_is_classified_english() {
        // Previously weakened because `all`, `other`, `not`, `or`, `out`, `of`,
        // `more`, `one` were erroneously duplicated in EN_DEBIL.
        assert_eq!(
            detectar("all other items are just not valid or out of range"),
            Idioma::En
        );
        assert_eq!(
            detectar("more than one entry is also available down here"),
            Idioma::En
        );
    }

    #[test]
    fn does_not_flag_short_ambiguous_tokens() {
        assert_eq!(detectar("ok"), Idioma::Otro);
        assert_eq!(detectar("no"), Idioma::Otro);
        assert_eq!(detectar("error"), Idioma::Otro);
    }

    #[test]
    fn detects_cjk_cyrillic_and_mojibake() {
        assert!(tiene_cjk("Pregunta,轨道射"));
        assert!(tiene_cjk("Привет"));
        assert!(!tiene_cjk("Hello, this is normal"));
        assert!(tiene_mojibake("Ã¡Ã©Ã­"));
        assert!(!tiene_mojibake("normal"));
    }

    #[test]
    fn rust_comments_ignore_strings_lifetimes_and_raw_strings() {
        let src = r##"let url = "http://ejemplo/x"; // esto es un comentario
fn f<'a>(s: &'a str) -> &'static str {
    let raw = r#"// not a comment inside raw string"#;
    let ch = '/';
    let _ = (raw, ch);
    s
}
// comment on line 8
"##;
        let c = comentarios_rust(src);
        assert_eq!(c.len(), 2, "{c:?}");
        assert_eq!(c[0].0, 1);
        assert!(c[0].1.contains("comentario"));
        assert_eq!(c[1].0, 8);
        assert_eq!(c[1].1, "comment on line 8");
    }

    #[test]
    fn hash_comments_handle_utf8_quotes_and_shell_syntax() {
        let sh = concat!(
            "#!/usr/bin/env bash\n",
            "echo \"café naïve\" # real comment after utf8\n",
            "echo \"don't # split inside double quotes\"\n",
            "echo 'literal \\' # trailing comment\n",
            "count=${#items[@]}\n",
            "url=https://example.com/page#anchor\n",
            "n=$# # comment after dollar-hash\n",
        );
        let c = comentarios_shell(sh);
        assert_eq!(c.len(), 3, "{c:?}");
        assert_eq!(c[0], (2, "real comment after utf8".to_string()));
        assert_eq!(c[1], (4, "trailing comment".to_string()));
        assert_eq!(c[2], (7, "comment after dollar-hash".to_string()));
    }

    #[test]
    fn python_comments_skip_triple_quoted_strings_and_preserve_lines() {
        let py = concat!(
            "#!/usr/bin/env python3\n",
            "DOC = \"\"\"\n",
            "# heading inside docstring, not a hash comment\n",
            "\"\"\"\n",
            "x = \"café\"  # real python comment on line 5\n",
        );
        let c = comentarios_python(py);
        assert_eq!(c, vec![(5, "real python comment on line 5".to_string())]);
    }

    #[test]
    fn splits_snake_and_camel_case_identifiers() {
        assert_eq!(
            palabras_ident("EstadoAprobacion"),
            vec!["estado", "aprobacion"]
        );
        assert_eq!(
            palabras_ident("leer_fichero_HTTPServer"),
            vec!["leer", "fichero", "http", "server"]
        );
    }

    #[test]
    fn detects_placeholders() {
        let h = huecos("hello {name} and {other}");
        assert_eq!(h.len(), 2);
        assert!(h.contains("name"));
        // Prose inside braces is NOT a placeholder.
        assert!(huecos("body: {action: apply|plan, limit?: n}").is_empty());
        // Multi-byte characters inside braces never panic.
        assert!(huecos("cuerpo {acción: activar|desactivar, oculto?: [ids]}").is_empty());
    }

    #[test]
    fn parses_and_compares_catalogs() {
        let a = parsear_catalogo(r#"{"k": "v {x}", "k2": "w"}"#).expect("catalog");
        let b = parsear_catalogo(r#"{"k": "other {x}"}"#).expect("catalog");
        let d = comparar_catalogos(&a, &b);
        assert!(d.faltan.contains(&"k2".to_string()));
        assert!(d.sobran.is_empty());
    }

    #[test]
    fn extracts_i18n_keys_with_exact_lines() {
        let src = r##"
fn a() { let x = t("routes.get.api.v2.dashboard"); }
fn b() { let y = crate::i18n::t_with(
    "ui.hint",
    &[],
); }
fn c(loc: &str) { let z = text_in(loc, "routes.get.api.v2.llm"); }
fn d() { let q = '"'; let w = print!("not a key"); let r = r#"t("fake.raw")"#; }
"##;
        let claves = claves_i18n(src);
        assert_eq!(
            claves,
            vec![
                (2, "routes.get.api.v2.dashboard".to_string()),
                (3, "ui.hint".to_string()),
                (7, "routes.get.api.v2.llm".to_string()),
            ]
        );
    }

    #[test]
    fn string_literal_text_is_not_i18n_call() {
        let src = r#"const NAMES: [&str; 2] = ["t_with(", "t("];"#;
        assert!(claves_i18n(src).is_empty());
    }

    #[test]
    fn comments_are_not_i18n_calls() {
        let src = "/// use t(\"routes.get.api.v2.dashboard\") here\nfn a() {}\n";
        assert!(claves_i18n(src).is_empty());
    }

    #[test]
    fn tests_module_is_skipped_for_i18n_keys() {
        let src = "fn a() { let x = t(\"routes.get.api.v2.dashboard\"); }\n\
                   #[cfg(test)]\nmod tests { fn b() { t(\"does.not.exist\"); } }\n";
        let claves: Vec<String> = claves_i18n(src).into_iter().map(|(_, k)| k).collect();
        assert_eq!(claves, vec!["routes.get.api.v2.dashboard".to_string()]);
    }
}
