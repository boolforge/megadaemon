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

// / The text of a key of an object.
pub fn texto_de(v: &Valor, clave: &str) -> Option<String> {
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

# [cfg(test)]
mod tests {
    use super::*;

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
