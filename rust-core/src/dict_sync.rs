// ! User dictionaries: synchronization between nodes and correction of typos.
//!
// ! # What solves
//!
// ! The mobile keyboard saves the words that the user types (the
//! "diccionario personal" de AOSP: `content://user_dictionary/words`).  En
// ! Various devices (mobile, tablet, PC) are **different** dictionaries:
// ! What you learn on the mobile does not appear on the other side.
//!
// ! In addition, the user writes typos ("hadia" for "hadía", "qeu" for
// ! "that", "according to" for "according to").  With your own dictionary you can
// ! **detect and correct** almost automatically, because typos
// ! fonts are 1-2 Levenshtein distance from the correct word.
//!
// ! # Scope
//!
// ! Only the **user's own** dictionary and **your** correction
// ! text.  No third-party dictionaries or writing by others.
//!
//! # Medido / no medido
//!
//! * El esquema del content provider (`word`, `shortcut`, `timestamp`) es el
// !   AOSP standard; the parser is **tolerant** (it does not fail if the mobile
// !   returns different columns) and the exact command to measure it in the
//!   móvil está en `docs/DICCIONARIOS.md`.
// ! *The application of the concealer on real text depends on how the
// !   keyboard deliver the text: here it is offered as **API** and as CLI, not
// !   as a hook to the keyboard (that requires its own IME or accessibility).

use std::collections::{BTreeMap, BTreeSet};

// / A personal dictionary entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrada {
    // / The learned word.
    pub palabra: String,
    /// Atajos associated (el usuario puede tener "qeu" -> "que").
    pub atajos: Vec<String>,
    /// Epoch de la última modificación.
    pub ts: u64,
    /// De dónde viene: "teclado", "sincronizado:<nodo>", "importado:<fichero>".
    pub origen: String,
}

impl Entrada {
    // / New entry with current timestamp.
    pub fn nueva(palabra: &str, ts: u64, origen: &str) -> Entrada {
        Entrada {
            palabra: palabra.trim().to_string(),
            atajos: Vec::new(),
            ts,
            origen: origen.to_string(),
        }
    }
}

// / Current epoch in seconds.
pub fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ── Content provider parsing ───────────────────── ─────────────────────

/// Extrae los campos `clave=valor` de una fila de `content query`.
///
// / Robust against bodies with commas and line breaks: only cuts in the
// / known keys, never in a comma of the text.
fn extract_fields(row: &str, keys: &[&str]) -> BTreeMap<String, String> {
    let mut posiciones: Vec<(usize, &str)> = Vec::new();
    for key in keys {
        let pat = format!("{key}=");
        let mut from = 0usize;
        while let Some(p) = row[from..].find(pat.as_str()) {
            let abs = from + p;
            let previo_ok = abs == 0
                || !matches!(
                    row.as_bytes()[abs - 1],
                    b'_' | b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9'
                );
            if previo_ok {
                posiciones.push((abs, key));
            }
            from = abs + pat.len();
        }
    }
    posiciones.sort_by_key(|p| p.0);
    let mut out = BTreeMap::new();
    for (i, (abs, key)) in posiciones.iter().enumerate() {
        let fin = posiciones.get(i + 1).map(|(p, _)| *p).unwrap_or(row.len());
        // `content query` separa con ", " => el valor arrastra la coma.
        let mut valor = row[abs + key.len() + 1..fin].trim().to_string();
        while valor.ends_with(',') {
            valor.pop();
            valor = valor.trim_end().to_string();
        }
        out.insert((*key).to_string(), valor);
    }
    out
}

/// Parsea la salida de `content query --uri content://user_dictionary/words`.
///
/// Acepta también un volcado JSON (`[{"word":..,"shortcut":..}]`), que es
// /what other tools export.  It is **tolerant**: a row that does not
// / it is understood that it is skipped, it does not break the rest.
pub fn parse_user_dictionary(stdout: &str) -> Vec<Entrada> {
    let texto = stdout.trim();
    if texto.is_empty() {
        return Vec::new();
    }
    // JSON format first.
    if texto.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(texto) {
            if let Some(arr) = v.as_array() {
                return arr
                    .iter()
                    .filter_map(|e| {
                        let palabra = e.get("word").and_then(|x| x.as_str())?.trim().to_string();
                        if palabra.is_empty() {
                            return None;
                        }
                        let atajos = e
                            .get("shortcut")
                            .and_then(|x| x.as_str())
                            .map(|s| {
                                s.split(',')
                                    .map(|x| x.trim().to_string())
                                    .filter(|x| !x.is_empty())
                                    .collect::<Vec<String>>()
                            })
                            .unwrap_or_default();
                        let ts = e.get("timestamp").and_then(|x| x.as_u64()).unwrap_or(0);
                        Some(Entrada {
                            palabra,
                            atajos,
                            ts,
                            origen: "teclado".to_string(),
                        })
                    })
                    .collect();
            }
        }
    }
    // Formato `content query`: filas separadas por líneas, campos clave=valor.
    let claves = ["word", "shortcut", "timestamp"];
    let mut out = Vec::new();
    for fila in texto.lines() {
        let fila = fila.trim();
        if fila.is_empty() || !fila.contains("word=") {
            continue;
        }
        let f = extract_fields(fila, &claves);
        let palabra = match f.get("word") {
            Some(w) if !w.trim().is_empty() => w.trim().to_string(),
            _ => continue,
        };
        let atajos = f
            .get("shortcut")
            .map(|s| {
                s.split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        let ts = f
            .get("timestamp")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        out.push(Entrada {
            palabra,
            atajos,
            ts,
            origen: "teclado".to_string(),
        });
    }
    out
}

// ── Sincronización ───────────────────────────────────────────────────────

// / Merges two sets of inputs **idempotently**.
///
/// Clave: la palabra (normalizada).  Gana la entrada con el `ts` mayor; si
// / tie, the entrant wins (so that synchronization propagates).  The
// /shortcuts join (ordered set, no duplicates).
pub fn merge(existentes: &[Entrada], entrantes: &[Entrada]) -> Vec<Entrada> {
    let mut mapa: BTreeMap<String, Entrada> = BTreeMap::new();
    for e in existentes.iter().chain(entrantes.iter()) {
        let clave = normalizar(&e.palabra);
        if clave.is_empty() {
            continue;
        }
        match mapa.get_mut(&clave) {
            Some(prev) => {
                let atajos: BTreeSet<String> =
                    prev.atajos.iter().chain(e.atajos.iter()).cloned().collect();
                prev.atajos = atajos.into_iter().collect();
                if e.ts >= prev.ts {
                    let origen = e.origen.clone();
                    let atajos = prev.atajos.clone();
                    *prev = e.clone();
                    prev.atajos = atajos;
                    prev.origen = origen;
                }
            }
            None => {
                mapa.insert(clave, e.clone());
            }
        }
    }
    mapa.into_values().collect()
}

// / Serialization format for an entry (NDJSON, one per line).
fn entry_to_json(e: &Entrada) -> serde_json::Value {
    serde_json::json!({
        "palabra": e.palabra,
        "atajos": e.atajos,
        "ts": e.ts,
        "origen": e.origen,
    })
}

// / Serializes inputs to NDJSON (append-only, one input per line).
pub fn to_ndjson(entradas: &[Entrada]) -> String {
    let mut s = String::new();
    for e in entradas {
        s.push_str(&entry_to_json(e).to_string());
        s.push('\n');
    }
    s
}

// / Reads NDJSON from inputs (tolerant: corrupted lines are skipped).
pub fn from_ndjson(ndjson: &str) -> Vec<Entrada> {
    let mut out = Vec::new();
    for linea in ndjson.lines() {
        let l = linea.trim();
        if l.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) {
            if let Some(palabra) = v.get("palabra").and_then(|x| x.as_str()) {
                let atajos = v
                    .get("atajos")
                    .and_then(|x| x.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(|x| x.to_string()))
                            .collect::<Vec<String>>()
                    })
                    .unwrap_or_default();
                out.push(Entrada {
                    palabra: palabra.to_string(),
                    atajos,
                    ts: v.get("ts").and_then(|x| x.as_u64()).unwrap_or(0),
                    origen: v
                        .get("origen")
                        .and_then(|x| x.as_str())
                        .unwrap_or("desconocido")
                        .to_string(),
                });
            }
        }
    }
    out
}

// /Dictionary package manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifiesto {
    // / Number of entries.
    pub entradas: usize,
    // / SHA-256 from NDJSON (about the exact bytes, with the final break).
    pub sha256: String,
    // / Size of the NDJSON in bytes.
    pub bytes: usize,
}

// / Calculates the NDJSON manifest.
pub fn manifiesto(ndjson: &str) -> Manifiesto {
    Manifiesto {
        entradas: ndjson.lines().filter(|l| !l.trim().is_empty()).count(),
        sha256: sha256_hex(ndjson.as_bytes()),
        bytes: ndjson.len(),
    }
}

// / Verify that the NDJSON corresponds to the manifest.
pub fn verificar(ndjson: &str, m: &Manifiesto) -> Result<(), String> {
    let real = manifiesto(ndjson);
    if real.sha256 != m.sha256 {
        return Err(format!(
            "el sha256 no cuadra: manifiesto {} real {}",
            m.sha256, real.sha256
        ));
    }
    if real.entradas != m.entradas {
        return Err(format!(
            "el numero de entradas no cuadra: manifiesto {} real {}",
            m.entradas, real.entradas
        ));
    }
    Ok(())
}

/// SHA-256 (hex).  El repo ya tiene `sha2`; se usa para no duplicar.
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ── Normalización y confusables ──────────────────────────────────────────

// / Normalizes a word to compare it: lowercase, without accents, without
// / punctuation marks and without extra spaces.
///
// / Used for comparison key, NOT for writing - user wants
// / that "HABÍA" and "hadia" are the SAME word.
pub fn normalizar(palabra: &str) -> String {
    let base: String = palabra
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '\'' || *c == '-')
        .collect();
    let sin_acentos: String = base
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            _ => c,
        })
        .collect();
    sin_acentos
}

// / Normalizes **confusing** (characters that look alike): 0↔o, 1↔l/i,
// / 5↔s, rn↔m, vv↔w.  It is used to suggest corrections when the error is
// / of "wrong key" and not of "changed letter".
pub fn confusables(palabra: &str) -> String {
    let n = normalizar(palabra);
    let mut s = String::with_capacity(n.len());
    let chars: Vec<char> = n.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == 'r' && i + 1 < chars.len() && chars[i + 1] == 'n' {
            s.push('m');
            i += 2;
            continue;
        }
        if c == 'v' && i + 1 < chars.len() && chars[i + 1] == 'v' {
            s.push('w');
            i += 2;
            continue;
        }
        s.push(match c {
            '0' => 'o',
            '1' => 'l',
            '5' => 's',
            '8' => 'b',
            '2' => 'z',
            _ => c,
        });
        i += 1;
    }
    s
}

// / Levenshtein distance with width run (2 rows).
pub fn levenshtein(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    if av.is_empty() {
        return bv.len();
    }
    if bv.is_empty() {
        return av.len();
    }
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut cur = vec![0usize; bv.len() + 1];
    for (i, ca) in av.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in bv.iter().enumerate() {
            let coste = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + coste);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[bv.len()]
}

// / Damerau-Levenshtein distance (transpositions).  serves the case
// / typical "qeu" instead of "que".
pub fn damerau(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    if av.is_empty() {
        return bv.len();
    }
    if bv.is_empty() {
        return av.len();
    }
    let n = av.len();
    let m = bv.len();
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=m {
        d[0][j] = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let coste = if av[i - 1] == bv[j - 1] { 0 } else { 1 };
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + coste);
            if i > 1 && j > 1 && av[i - 1] == bv[j - 2] && av[i - 2] == bv[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[n][m]
}

// ── Corrección de erratas ────────────────────────────────────────────────

// / A proposed correction.
#[derive(Debug, Clone, PartialEq)]
pub struct Sugerencia {
    // / The word as it is written.
    pub original: String,
    // / The corrected word.
    pub corregida: String,
    // / Confidence 0..1.
    pub confianza: f32,
    // / Why it is proposed (so that it is auditable, not a black box).
    pub motivo: String,
}

// / Are the two words an exchange of TWO ADJACENT CHARACTERS?
///
/// "qeu" vs "que" => sí.  "casa" vs "caso" => no (es una sustitución).
pub fn es_transposicion(a: &str, b: &str) -> bool {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    if av.len() != bv.len() || av.len() < 2 {
        return false;
    }
    if av == bv {
        return false;
    }
    // First index where they differ: the exchange must be there.
    let mut k = 0usize;
    while k < av.len() && av[k] == bv[k] {
        k += 1;
    }
    if k == av.len() {
        return false; // son iguales
    }
    if k + 1 >= av.len() {
        return false; // no hay par que intercambiar
    }
    av[k] == bv[k + 1] && av[k + 1] == bv[k] && av[k + 2..] == bv[k + 2..]
}

// / Confidence of a correction depending on the distance and type of error.
fn confianza_para(original: &str, candidata: &str) -> Option<(f32, String)> {
    let o = normalizar(original);
    let c = normalizar(candidata);
    if o.is_empty() || c.is_empty() || o == c {
        return None;
    }
    let lo = o.chars().count();
    let lc = c.chars().count();

    // 1) REAL transposition: two adjacent characters swapped
    //    ("qeu" -> "que").  Muy alta confianza.
    // NOTE: Damerau is NOT useful here because it includes substitution, and
    // "house"/"case" would come out as a transposition (and they are two words
    // real!).  You have to check the explicit adjacent exchange.
    if lo >= 3 && lc >= 3 && lo == lc && es_transposicion(&o, &c) {
        return Some((0.92, "transposicion".to_string()));
    }
    // 2) Confusables: "rn"->"m", "0"->"o".  Alta.
    if confusables(&o) == c {
        return Some((0.88, "caracteres_confusables".to_string()));
    }
    // 3) Caracteres repetidos: "aaa" -> "a".
    if o.chars()
        .collect::<Vec<char>>()
        .windows(3)
        .any(|w| w[0] == w[1] && w[1] == w[2])
        && lo > 3
        && levenshtein(&o, &c) == 1
    {
        return Some((0.75, "caracteres_repetidos".to_string()));
    }
    // 4) Distance 1 (one letter more, less or changed).
    //    La confianza BAJA con la longitud: "casa"->"caso" son dos palabras
    //    reales y autocorregirlo sería un error; "administracion"->
    // "administration" has no competitors.
    let d = levenshtein(&o, &c);
    if d == 1 {
        let conf = match lo {
            0..=3 => 0.40,
            4 => 0.55,
            5 => 0.75,
            _ => 0.95,
        };
        return Some((conf, "un_caracter".to_string()));
    }
    // 5) Distance 2 only with long words (otherwise there are false positives).
    if d == 2 && lo >= 6 && lc >= 6 {
        return Some((0.78, "dos_caracteres".to_string()));
    }
    None
}

// / Proposes corrections for the words of a text.
///
/// `diccionario` es la lista de palabras que el usuario ha aprendido
// / (internally normalized).  Returns suggestions **sorted by
// / descending trust** and no duplicates.
pub fn sugerir(texto: &str, diccionario: &[String]) -> Vec<Sugerencia> {
    if diccionario.is_empty() {
        return Vec::new();
    }
    let dict_norm: Vec<String> = diccionario
        .iter()
        .map(|w| normalizar(w))
        .filter(|w| !w.is_empty())
        .collect();
    let mut out: Vec<Sugerencia> = Vec::new();
    for palabra in tokenizar(texto) {
        let n = normalizar(&palabra);
        if n.is_empty() || n.chars().count() < 3 {
            continue;
        }
        if dict_norm.contains(&n) {
            continue; // ya está en el diccionario: no se toca
        }
        let mut mejor: Option<Sugerencia> = None;
        for d in &dict_norm {
            if d.chars().count() < 3 {
                continue;
            }
            if let Some((conf, motivo)) = confianza_para(&palabra, d) {
                let s = Sugerencia {
                    original: palabra.clone(),
                    corregida: d.clone(),
                    confianza: conf,
                    motivo,
                };
                let mejor_es_mayor = mejor
                    .as_ref()
                    .map(|b| s.confianza > b.confianza)
                    .unwrap_or(true);
                if mejor_es_mayor {
                    mejor = Some(s);
                }
            }
        }
        if let Some(s) = mejor {
            if !out.iter().any(|x| x.original == s.original) {
                out.push(s);
            }
        }
    }
    out.sort_by(|a, b| {
        b.confianza
            .partial_cmp(&a.confianza)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

// / Splits the text into words while preserving punctuation as separators.
pub fn tokenizar(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut actual = String::new();
    for c in texto.chars() {
        if c.is_alphanumeric() || c == '\'' || c == '-' {
            actual.push(c);
        } else if !actual.is_empty() {
            out.push(std::mem::take(&mut actual));
        }
    }
    if !actual.is_empty() {
        out.push(actual);
    }
    out
}

/// Aplica las sugerencias por encima de `umbral`.
///
// / Returns the corrected text and **applied** suggestions (so we can
// /undo or review).
pub fn aplicar(texto: &str, sugerencias: &[Sugerencia], umbral: f32) -> (String, Vec<Sugerencia>) {
    let aplicadas: Vec<Sugerencia> = sugerencias
        .iter()
        .filter(|s| s.confianza >= umbral)
        .cloned()
        .collect();
    if aplicadas.is_empty() {
        return (texto.to_string(), Vec::new());
    }
    let mut fuera = texto.to_string();
    for s in &aplicadas {
        fuera = reemplazar_palabra(&fuera, &s.original, &s.corregida);
    }
    (fuera, aplicadas)
}

// / Replaces a **whole** word (for word boundaries), without regex.
///
// / "qeu" should NOT change within "alqueusar": the limits are
// / alphanumeric, same as in the tokenizer.
pub fn reemplazar_palabra(texto: &str, original: &str, corregida: &str) -> String {
    if original.is_empty() {
        return texto.to_string();
    }
    let es_palabra = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
    let objetivo: Vec<char> = original.chars().collect();
    let fuente: Vec<char> = texto.chars().collect();
    let mut out = String::with_capacity(texto.len());
    let mut i = 0usize;
    while i < fuente.len() {
        let cabe =
            i + objetivo.len() <= fuente.len() && fuente[i..i + objetivo.len()] == objetivo[..];
        let antes_ok = i == 0 || !es_palabra(fuente[i - 1]);
        let despues_ok =
            i + objetivo.len() >= fuente.len() || !es_palabra(fuente[i + objetivo.len()]);
        if cabe && antes_ok && despues_ok {
            out.push_str(corregida);
            i += objetivo.len();
        } else {
            out.push(fuente[i]);
            i += 1;
        }
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn parsea_el_volcado_del_content_provider() {
        let salida = "Row: 0 word=habla, shortcut=habia, timestamp=1712345678\nRow: 1 word=megadaemon, shortcut=, timestamp=1712345680\n";
        let e = parse_user_dictionary(salida);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].palabra, "habla");
        assert_eq!(e[0].atajos, vec!["habia".to_string()]);
        assert_eq!(e[0].ts, 1712345678);
        assert_eq!(e[1].palabra, "megadaemon");
        assert!(e[1].atajos.is_empty());
    }

    # [test]
    fn parsea_el_volcado_json() {
        let salida = r#"[{"word":"habla","shortcut":"habia","timestamp":1712345678}]"#;
        let e = parse_user_dictionary(salida);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].palabra, "habla");
        assert_eq!(e[0].atajos, vec!["habia".to_string()]);
    }

    # [test]
    fn parseo_tolerante_ante_ruido() {
        let salida = "garbage\nRow: 0 word=ok, shortcut=, timestamp=1\n";
        let e = parse_user_dictionary(salida);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].palabra, "ok");
    }

    # [test]
    fn el_merge_es_idempotente() {
        let a = vec![Entrada::nueva("habla", 10, "teclado")];
        let b = vec![Entrada::nueva("habla", 10, "sincronizado:pc")];
        let m1 = merge(&a, &b);
        let m2 = merge(&m1, &b);
        assert_eq!(m1.len(), 1);
        assert_eq!(m2.len(), 1);
        assert_eq!(m1, m2);
    }

    # [test]
    fn el_merge_gana_el_ts_mayor() {
        let a = vec![Entrada::nueva("habla", 10, "viejo")];
        let b = vec![Entrada::nueva("habla", 20, "nuevo")];
        let m = merge(&a, &b);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].ts, 20);
    }

    # [test]
    fn ndjson_y_manifiesto_cuadran() {
        let e = vec![
            Entrada::nueva("habla", 1, "teclado"),
            Entrada::nueva("megadaemon", 2, "teclado"),
        ];
        let nd = to_ndjson(&e);
        let m = manifiesto(&nd);
        assert_eq!(m.entradas, 2);
        assert_eq!(m.sha256.len(), 64);
        assert!(verificar(&nd, &m).is_ok());
        // and detects manipulation
        let manipulado = nd.replace("habla", "habIz");
        assert!(verificar(&manipulado, &m).is_err());
    }

    # [test]
    fn el_round_trip_ndjson_conserva_los_datos() {
        let mut e = Entrada::nueva("habla", 7, "teclado");
        e.atajos.push("habia".to_string());
        let nd = to_ndjson(std::slice::from_ref(&e));
        let leida = from_ndjson(&nd);
        assert_eq!(leida.len(), 1);
        assert_eq!(leida[0].palabra, e.palabra);
        assert_eq!(leida[0].atajos, e.atajos);
        assert_eq!(leida[0].ts, e.ts);
        assert_eq!(leida[0].origen, e.origen);
    }

    # [test]
    fn normalizacion_quita_acentos_y_mayusculas() {
        assert_eq!(normalizar("HABÍA"), "habia");
        assert_eq!(normalizar("  Móvil  "), "movil");
        assert_eq!(normalizar("ñandú"), "nandu");
    }

    # [test]
    fn los_confusables_se_reconocen() {
        assert_eq!(confusables("rn"), "m");
        assert_eq!(confusables("0"), "o");
        assert_eq!(confusables("l1"), "ll");
    }

    # [test]
    fn la_transposicion_es_un_intercambio_real() {
        assert!(es_transposicion("qeu", "que"));
        assert!(es_transposicion("hte", "the"));
        assert!(
            !es_transposicion("casa", "caso"),
            "una sustitución no es transposición"
        );
        assert!(!es_transposicion("abc", "abc"));
        // "ab"/"ba" YES is an exchange, but with 2 letters the model
        // trust does not propose anything (requires 3+): "ab" and "ba" are words.
        assert!(es_transposicion("ab", "ba"));
        assert!(sugerir("ba", &["ab".to_string()]).is_empty());
    }

    # [test]
    fn detecta_una_transposicion() {
        let s = sugerir("qeu", &["que".to_string()]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].corregida, "que");
        assert!(s[0].confianza > 0.9, "confianza baja: {:?}", s[0]);
        assert_eq!(s[0].motivo, "transposicion");
    }

    # [test]
    fn detecta_una_letra_de_mas() {
        let s = sugerir("holaa", &["hola".to_string()]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].corregida, "hola");
    }

    # [test]
    fn no_propone_si_la_palabra_ya_esta() {
        let s = sugerir("hola", &["hola".to_string()]);
        assert!(s.is_empty());
    }

    # [test]
    fn no_propone_para_palabras_muy_cortas() {
        let s = sugerir("ab", &["abc".to_string()]);
        assert!(s.is_empty());
    }

    # [test]
    fn la_confianza_depende_de_la_longitud() {
        let s = sugerir("casa", &["caso".to_string()]);
        assert_eq!(s.len(), 1);
        // "casa"/"caso": distancia 1 pero palabra de 4 letras => confianza
        // medium: SUGGESTED but NOT self-correcting (threshold 0.9).
        assert!(s[0].confianza < 0.8, "no debería ser alta: {:?}", s[0]);
        assert!(
            s[0].confianza > 0.4,
            "pero debe ser una sugerencia: {:?}",
            s[0]
        );
    }

    # [test]
    fn detecta_confusables() {
        let s = sugerir("rnate", &["mate".to_string()]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].corregida, "mate");
    }

    # [test]
    fn el_tokenizador_respeta_la_puntuacion() {
        let t = tokenizar("Hola, mundo! qeu?");
        assert_eq!(t, vec!["Hola", "mundo", "qeu"]);
    }

    # [test]
    fn la_aplicacion_sustituye_palabras_completas() {
        let s = sugerir("qeu", &["que".to_string()]);
        let (txt, ap) = aplicar("qeu y qeu", &s, 0.9);
        assert_eq!(txt, "que y que");
        assert_eq!(ap.len(), 1);
    }

    # [test]
    fn no_aplica_por_debajo_del_umbral() {
        let s = vec![Sugerencia {
            original: "qeu".into(),
            corregida: "que".into(),
            confianza: 0.5,
            motivo: "prueba".into(),
        }];
        let (txt, ap) = aplicar("qeu", &s, 0.9);
        assert_eq!(txt, "qeu");
        assert!(ap.is_empty());
    }

    # [test]
    fn la_distancia_levenshtein_es_correcta() {
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("abc", ""), 3);
        assert_eq!(levenshtein("abc", "abc"), 0);
        assert_eq!(levenshtein("kitten", "sitting"), 3);
    }
}
