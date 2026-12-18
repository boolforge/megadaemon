//! A small JSON writer (no dependencies).
//!
// ! WHY IT EXISTS
//! -------------
// ! The doctor prints his answer in JSON (--json) and the CI parses it.  The
// ! gate of the repository already has a JSON parser with zero dependencies
//! (megadaemon_gates::json_lite); this is its counterpart for writing: the
// ! objects keep the ORDER of their keys (the Python tools printed
// ! dictionaries, and dictionaries keep the order of their insertion), so the
// ! output of the native tool is byte for byte the output of the script it
//! replaces.

// / The value of a parsed JSON (the parser of the gates crate).
pub use megadaemon_gates::json_lite::Valor;

/// A value of JSON.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// null
    Null,
    // / true or false
    Bool(bool),
    /// A whole number.
    Int(i64),
    // / A number with decimals.
    Num(f64),
    /// A text.
    Str(String),
    /// A list.
    Arr(Vec<Json>),
    // / An object (the keys keep their order).
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// A text.
    pub fn s(v: &str) -> Json {
        Json::Str(v.to_string())
    }

    // / A text from an owned string.
    pub fn owned(v: String) -> Json {
        Json::Str(v)
    }

    // / The JSON of the value, with the indentation of the Python tools
    /// (indent=1).
    pub fn pretty(&self) -> String {
        self.pretty_indent(1)
    }

    // / The JSON of the value with the indentation asked for.
    pub fn pretty_indent(&self, ancho: usize) -> String {
        let mut out = String::new();
        self.write(&mut out, 0, ancho);
        out
    }

    // / The JSON of the value in one line (the separators of Python).
    pub fn compacto(&self) -> String {
        let mut out = String::new();
        self.write_compacto(&mut out, false);
        out
    }

    // / The JSON of the value in one line with the separators of Python
    // / (a comma and a space, a colon and a space).
    pub fn plano(&self) -> String {
        let mut out = String::new();
        self.write_compacto(&mut out, true);
        out
    }

    fn write(&self, out: &mut String, nivel: usize, ancho: usize) {
        let sangria = " ".repeat(ancho * nivel);
        let interior = " ".repeat(ancho * (nivel + 1));
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(i) => out.push_str(&i.to_string()),
            Json::Num(n) => out.push_str(&numero(*n)),
            Json::Str(s) => out.push_str(&escapar(s)),
            Json::Arr(v) => {
                if v.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (i, e) in v.iter().enumerate() {
                    out.push_str(&interior);
                    e.write(out, nivel + 1, ancho);
                    if i + 1 < v.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&sangria);
                out.push(']');
            }
            Json::Obj(m) => {
                if m.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                for (i, (k, v)) in m.iter().enumerate() {
                    out.push_str(&interior);
                    out.push_str(&escapar(k));
                    out.push_str(": ");
                    v.write(out, nivel + 1, ancho);
                    if i + 1 < m.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&sangria);
                out.push('}');
            }
        }
    }

    fn write_compacto(&self, out: &mut String, espacios: bool) {
        let sep = if espacios { ", " } else { "," };
        let dos = if espacios { ": " } else { ":" };
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(i) => out.push_str(&i.to_string()),
            Json::Num(n) => out.push_str(&numero(*n)),
            Json::Str(s) => out.push_str(&escapar(s)),
            Json::Arr(v) => {
                out.push('[');
                for (i, e) in v.iter().enumerate() {
                    if i > 0 {
                        out.push_str(sep);
                    }
                    e.write_compacto(out, espacios);
                }
                out.push(']');
            }
            Json::Obj(m) => {
                out.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 {
                        out.push_str(sep);
                    }
                    out.push_str(&escapar(k));
                    out.push_str(dos);
                    v.write_compacto(out, espacios);
                }
                out.push('}');
            }
        }
    }
}

// / Parses a JSON text (None when the text is not JSON).
pub fn leer(texto: &str) -> Option<Valor> {
    megadaemon_gates::json_lite::parse(texto).ok()
}

// / The value of a key of an object.
pub fn valor_de<'a>(v: &'a Valor, clave: &str) -> Option<&'a Valor> {
    match v {
        Valor::Obj(m) => m.get(clave),
        _ => None,
    }
}

// / The text of a key of an object (the parser of the gates).
//
// It is `texto_de_valor` and not `texto_de` because the crate has its own
// reader (`Json`, with the order of the keys) and THAT one is `texto_de`.
pub fn texto_de_valor(v: &Valor, clave: &str) -> Option<String> {
    match valor_de(v, clave) {
        Some(Valor::Texto(s)) => Some(s.clone()),
        _ => None,
    }
}

// / The list of a key of an object.
pub fn lista_de(v: &Valor, clave: &str) -> Option<Vec<Valor>> {
    match valor_de(v, clave) {
        Some(Valor::Lista(l)) => Some(l.clone()),
        _ => None,
    }
}

// / The number of a key of an object.
pub fn numero_de(v: &Valor, clave: &str) -> Option<f64> {
    match valor_de(v, clave) {
        Some(Valor::Num(n)) => Some(*n),
        _ => None,
    }
}

// / The JSON of a parsed value (the parser of the gates crate).
pub fn de_valor(v: &Valor) -> Json {
    match v {
        Valor::Nulo => Json::Null,
        Valor::Bool(b) => Json::Bool(*b),
        Valor::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 9.007199254740992e15 {
                Json::Int(*n as i64)
            } else {
                Json::Num(*n)
            }
        }
        Valor::Texto(s) => Json::Str(s.clone()),
        Valor::Lista(l) => Json::Arr(l.iter().map(de_valor).collect()),
        Valor::Obj(m) => Json::Obj(
            m.iter()
                .map(|(k, v)| (k.clone(), de_valor(v)))
                .collect(),
        ),
    }
}

// / The text of a JSON string (the escapes of the Python library).
pub fn escapar(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// / The text of a number (the Python prints 1.0 and not 1).
fn numero(n: f64) -> String {
    if !n.is_finite() {
        return "null".to_string();
    }
    if n.fract() == 0.0 && n.abs() < 1e16 {
        format!("{:.1}", n)
    } else {
        format!("{}", n)
    }
}

// ---------------------------------------------------------------------------
// THE READER (the order of the keys is the order of the text)
// ---------------------------------------------------------------------------

/// The JSON of a text, with the keys in the order they appear.
///
/// This is the counterpart of the writer above: the objects of the daemon
/// (and the dictionaries of Python) keep the order of their insertion, so a
/// tool that reprints an answer must NOT sort its keys.  The parser of the
/// gates crate (json_lite) uses a BTreeMap and loses that order: it is fine
/// for measuring, not for reprinting.
pub fn parse(texto: &str) -> Result<Json, String> {
    let c: Vec<char> = texto.chars().collect();
    let mut p = Lector { c, i: 0 };
    p.saltar();
    let v = p.valor()?;
    p.saltar();
    if p.i != p.c.len() {
        return Err(format!("sobra texto en la posicion {}", p.i));
    }
    Ok(v)
}

/// The state of the reader.
struct Lector {
    c: Vec<char>,
    i: usize,
}

impl Lector {
    /// Skips the white space.
    fn saltar(&mut self) {
        while self.i < self.c.len() && self.c[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    /// The character at the cursor.
    fn ver(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    /// One value.
    fn valor(&mut self) -> Result<Json, String> {
        self.saltar();
        match self.ver() {
            None => Err("el JSON esta vacio".to_string()),
            Some('{') => self.objeto(),
            Some('[') => self.lista(),
            Some('"') => Ok(Json::Str(self.texto()?)),
            Some('t') => self.literal("true", Json::Bool(true)),
            Some('f') => self.literal("false", Json::Bool(false)),
            Some('n') => self.literal("null", Json::Null),
            Some(_) => self.numero(),
        }
    }

    /// A literal (true, false, null).
    fn literal(&mut self, l: &str, v: Json) -> Result<Json, String> {
        for ch in l.chars() {
            if self.ver() != Some(ch) {
                return Err(format!("se esperaba {}", l));
            }
            self.i += 1;
        }
        Ok(v)
    }

    /// A number (a whole one stays whole: the Python prints 1 and not 1.0).
    fn numero(&mut self) -> Result<Json, String> {
        let ini = self.i;
        while let Some(ch) = self.ver() {
            if ch.is_ascii_digit() || "+-.eE".contains(ch) {
                self.i += 1;
            } else {
                break;
            }
        }
        let s: String = self.c[ini..self.i].iter().collect();
        if !s.contains('.') && !s.contains('e') && !s.contains('E') {
            if let Ok(i) = s.parse::<i64>() {
                return Ok(Json::Int(i));
            }
        }
        s.parse::<f64>()
            .map(Json::Num)
            .map_err(|_| format!("numero invalido: {:?}", s))
    }

    /// A text (with the escapes of the JSON).
    fn texto(&mut self) -> Result<String, String> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        while let Some(ch) = self.ver() {
            self.i += 1;
            match ch {
                '"' => return Ok(out),
                '\\' => {
                    let e = self.ver().ok_or_else(|| "escape sin cerrar".to_string())?;
                    self.i += 1;
                    match e {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'u' => {
                            let hex: String = self.c[self.i..(self.i + 4).min(self.c.len())]
                                .iter()
                                .collect();
                            self.i += 4;
                            let n = u32::from_str_radix(&hex, 16)
                                .map_err(|_| format!("escape unicode invalido: {:?}", hex))?;
                            // A surrogate pair is two escapes.
                            if (0xD800..0xDC00).contains(&n) {
                                if self.ver() == Some('\\') {
                                    self.i += 1;
                                    if self.ver() == Some('u') {
                                        self.i += 1;
                                        let hex2: String =
                                            self.c[self.i..(self.i + 4).min(self.c.len())]
                                                .iter()
                                                .collect();
                                        self.i += 4;
                                        let n2 = u32::from_str_radix(&hex2, 16).unwrap_or(0);
                                        let punto = 0x10000 + ((n - 0xD800) << 10) + (n2 - 0xDC00);
                                        out.push(char::from_u32(punto).unwrap_or('\u{fffd}'));
                                        continue;
                                    }
                                }
                                out.push('\u{fffd}');
                            } else {
                                out.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                            }
                        }
                        otro => out.push(otro),
                    }
                }
                otro => out.push(otro),
            }
        }
        Err("cadena sin cerrar".to_string())
    }

    /// An object (the keys keep the order of the text).
    fn objeto(&mut self) -> Result<Json, String> {
        self.i += 1; // the brace
        let mut m: Vec<(String, Json)> = Vec::new();
        self.saltar();
        if self.ver() == Some('}') {
            self.i += 1;
            return Ok(Json::Obj(m));
        }
        loop {
            self.saltar();
            if self.ver() != Some('"') {
                return Err(format!("se esperaba una clave en la posicion {}", self.i));
            }
            let k = self.texto()?;
            self.saltar();
            if self.ver() != Some(':') {
                return Err(format!("se esperaba ':' en la posicion {}", self.i));
            }
            self.i += 1;
            let v = self.valor()?;
            // A repeated key keeps its place and takes the last value.
            match m.iter_mut().find(|(clave, _)| *clave == k) {
                Some(slot) => slot.1 = v,
                None => m.push((k, v)),
            }
            self.saltar();
            match self.ver() {
                Some(',') => self.i += 1,
                Some('}') => {
                    self.i += 1;
                    return Ok(Json::Obj(m));
                }
                _ => return Err(format!("se esperaba ',' o '}}' en la posicion {}", self.i)),
            }
        }
    }

    /// A list.
    fn lista(&mut self) -> Result<Json, String> {
        self.i += 1; // the bracket
        let mut v = Vec::new();
        self.saltar();
        if self.ver() == Some(']') {
            self.i += 1;
            return Ok(Json::Arr(v));
        }
        loop {
            v.push(self.valor()?);
            self.saltar();
            match self.ver() {
                Some(',') => self.i += 1,
                Some(']') => {
                    self.i += 1;
                    return Ok(Json::Arr(v));
                }
                _ => return Err(format!("se esperaba ',' o ']' en la posicion {}", self.i)),
            }
        }
    }
}

/// The value of a key of an object (None when the key is not there).
pub fn campo<'a>(v: &'a Json, clave: &str) -> Option<&'a Json> {
    match v {
        Json::Obj(m) => m.iter().find(|(k, _)| k == clave).map(|(_, v)| v),
        _ => None,
    }
}

/// The text of a value, the way the Python prints it (the `%s`).
///
/// The Python prints `None` for a value that is not there and the number as
/// it is: the reports of the tools of the flow show that text.
pub fn como_python(v: Option<&Json>) -> String {
    match v {
        None => "None".to_string(),
        Some(Json::Str(s)) => s.clone(),
        Some(Json::Int(i)) => i.to_string(),
        Some(Json::Num(n)) => numero(*n),
        Some(Json::Bool(true)) => "True".to_string(),
        Some(Json::Bool(false)) => "False".to_string(),
        Some(Json::Null) => "None".to_string(),
        Some(Json::Arr(_)) | Some(Json::Obj(_)) => v.map(|x| x.plano()).unwrap_or_default(),
    }
}

/// The text of a key of an object (empty when it is not there).
///
/// WHY THE NAME: the module has TWO readers of JSON: the `Valor` of the
/// gates crate (the parser) and the `Json` of this module (the writer).  The
/// two helpers cannot have the same name, so the one of the `Json` is
/// `texto_de_json`.
pub fn texto_de_json(v: &Json, clave: &str) -> String {
    match campo(v, clave) {
        Some(Json::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_lector_conserva_el_orden_de_las_claves() {
        let j = parse("{\"z\": 1, \"a\": 2, \"m\": [1, 2]}").expect("json");
        assert_eq!(j.plano(), "{\"z\": 1, \"a\": 2, \"m\": [1, 2]}");
    }

    #[test]
    fn el_lector_distingue_los_enteros_de_los_decimales() {
        assert_eq!(parse("1").unwrap().plano(), "1");
        assert_eq!(parse("1.5").unwrap().plano(), "1.5");
        assert_eq!(parse("-3").unwrap().plano(), "-3");
    }

    #[test]
    fn el_lector_entiende_las_escapes() {
        let j = parse(r#"{"a":"a\n b\u00e9"}"#).expect("json");
        assert_eq!(texto_de_json(&j, "a"), "a\n bé");
    }

    #[test]
    fn el_lector_rechaza_el_texto_sobrante() {
        assert!(parse("{} extra").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn el_lector_de_los_campos() {
        let j = parse("{\"a\": {\"b\": \"c\"}}").expect("json");
        assert_eq!(texto_de_json(campo(&j, "a").unwrap(), "b"), "c");
        assert!(campo(&j, "no").is_none());
    }

    #[test]
    fn el_texto_se_escapa() {
        assert_eq!(escapar("hola"), "\"hola\"");
        assert_eq!(escapar("a\"b"), "\"a\\\"b\"");
        assert_eq!(escapar("a\nb"), "\"a\\nb\"");
    }

    #[test]
    fn el_objeto_conserva_el_orden() {
        let o = Json::Obj(vec![
            ("b".to_string(), Json::Int(1)),
            ("a".to_string(), Json::Int(2)),
        ]);
        assert_eq!(o.compacto(), "{\"b\":1,\"a\":2}");
    }

    #[test]
    fn la_lista_vacia_y_el_objeto_vacio() {
        assert_eq!(Json::Arr(vec![]).pretty(), "[]");
        assert_eq!(Json::Obj(vec![]).pretty(), "{}");
    }

    #[test]
    fn el_formato_es_el_de_python() {
        let o = Json::Obj(vec![
            ("link".to_string(), Json::s("dns")),
            ("code".to_string(), Json::Int(0)),
        ]);
        assert_eq!(o.pretty(), "{\n \"link\": \"dns\",\n \"code\": 0\n}");
        assert_eq!(o.pretty_indent(2), "{\n  \"link\": \"dns\",\n  \"code\": 0\n}");
        assert_eq!(o.plano(), "{\"link\": \"dns\", \"code\": 0}");
    }

    #[test]
    fn el_convertidor_toma_el_valor_parseado() {
        let v = megadaemon_gates::json_lite::parse("{\"a\": 1, \"b\": [true, null]}").unwrap();
        let j = de_valor(&v);
        assert_eq!(j.compacto(), "{\"a\":1,\"b\":[true,null]}");
    }
}
