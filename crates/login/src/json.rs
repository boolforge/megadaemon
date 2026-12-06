//! A minimal JSON reader (no dependencies).
//!
//! WHY NOT `serde_json`: this crate has to build in seconds, offline and
//! with nothing else, the same reason as `megadaemon-gates`.  The recipes
// ! are a small document and the reader only has to cover what they use:
//! objects, arrays, strings (with the escapes), numbers, `true`, `false`
//! and `null`.
//!
//! The order of the keys is kept: the reader returns a `Vec` of pairs, so
// ! The recipe document can be read and written back without reordering it.

// /A value of the JSON document.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` / `false`.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A string.
    Text(String),
    /// An array.
    Array(Vec<Value>),
    // / An object: the pairs keep the order of the document.
    Object(Vec<(String, Value)>),
}

impl Value {
    // / The value of a key of an object.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    // /The value as a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        }
    }

    // / The value as a boolean.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    // / The value as a number.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    // /The value as an array.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(l) => Some(l.as_slice()),
            _ => None,
        }
    }

    // / The value as a list of strings: a string is also a list of one.
    pub fn as_string_list(&self) -> Vec<String> {
        match self {
            Value::Text(t) => vec![t.clone()],
            Value::Array(l) => l
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect(),
            _ => vec![],
        }
    }
}

/// Reads a JSON document.
pub fn parse(text: &str) -> Result<Value, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Reader {
        c: chars,
        i: 0,
    };
    p.skip();
    let v = p.value()?;
    p.skip();
    if p.i != p.c.len() {
        return Err(format!("there is text after the document at {}", p.i));
    }
    Ok(v)
}


/// Writes a value as a JSON document.
pub fn to_string(value: &Value) -> Result<String, String> {
    let mut out = String::new();
    escribir(value, &mut out);
    Ok(out)
}

// / Writes a value (the helper of the writer).
fn escribir(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 9.0e15 {
                out.push_str(&format!("{}", *n as i64));
            } else {
                out.push_str(&format!("{}", n));
            }
        }
        Value::Text(t) => escribir_texto(t, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                escribir(item, out);
            }
            out.push(']');
        }
        Value::Object(pairs) => {
            out.push('{');
            for (i, (key, item)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                escribir_texto(key, out);
                out.push(':');
                escribir(item, out);
            }
            out.push('}');
        }
    }
}

// / Writes a string with its quotes and its escapes.
fn escribir_texto(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            otro => out.push(otro),
        }
    }
    out.push('"');
}

struct Reader {
    c: Vec<char>,
    i: usize,
}

impl Reader {
    fn skip(&mut self) {
        while self.i < self.c.len() && self.c[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip();
        match self.peek() {
            None => Err("the document is empty".to_string()),
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"') => Ok(Value::Text(self.string()?)),
            Some('t') => self.literal("true", Value::Bool(true)),
            Some('f') => self.literal("false", Value::Bool(false)),
            Some('n') => self.literal("null", Value::Null),
            Some(_) => self.number(),
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, String> {
        for (n, c) in word.chars().enumerate() {
            if self.c.get(self.i + n) != Some(&c) {
                return Err(format!("the literal {} does not match", word));
            }
        }
        self.i += word.chars().count();
        Ok(value)
    }

    fn object(&mut self) -> Result<Value, String> {
        self.i += 1; // '{'
        let mut pairs = Vec::new();
        self.skip();
        if self.peek() == Some('}') {
            self.i += 1;
            return Ok(Value::Object(pairs));
        }
        loop {
            self.skip();
            if self.peek() != Some('"') {
                return Err(format!("the key at {} is not a string", self.i));
            }
            let key = self.string()?;
            self.skip();
            if self.peek() != Some(':') {
                return Err(format!("the key {} has no colon", key));
            }
            self.i += 1;
            let value = self.value()?;
            pairs.push((key.clone(), value));
            self.skip();
            match self.peek() {
                Some(',') => {
                    self.i += 1;
                }
                Some('}') => {
                    self.i += 1;
                    return Ok(Value::Object(pairs));
                }
                _ => return Err(format!("the object of {} is not closed", key)),
            }
        }
    }

    fn array(&mut self) -> Result<Value, String> {
        self.i += 1; // '['
        let mut items = Vec::new();
        self.skip();
        if self.peek() == Some(']') {
            self.i += 1;
            return Ok(Value::Array(items));
        }
        loop {
            let value = self.value()?;
            items.push(value);
            self.skip();
            match self.peek() {
                Some(',') => {
                    self.i += 1;
                }
                Some(']') => {
                    self.i += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err("the array is not closed".to_string()),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // '"'
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err("the string is not closed".to_string());
            };
            self.i += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(e) = self.peek() else {
                        return Err("the escape is not closed".to_string());
                    };
                    self.i += 1;
                    match e {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'u' => {
                            let hex: String = self.c[self.i..(self.i + 4).min(self.c.len())].iter().collect();
                            if hex.len() < 4 {
                                return Err("the unicode escape is too short".to_string());
                            }
                            self.i += 4;
                            let n = u32::from_str_radix(&hex, 16)
                                .map_err(|_| "the unicode escape is not hexadecimal".to_string())?;
                            if let Some(c) = char::from_u32(n) {
                                out.push(c);
                            }
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }

    fn number(&mut self) -> Result<Value, String> {
        let start = self.i;
        while self.i < self.c.len() {
            let c = self.c[self.i];
            if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E' {
                self.i += 1;
            } else {
                break;
            }
        }
        let text: String = self.c[start..self.i].iter().collect();
        text.parse::<f64>()
            .map(Value::Number)
            .map_err(|_| format!("the number {} is not readable", text))
    }
}
