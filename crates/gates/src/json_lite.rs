//! A minimal JSON parser (no dependencies).
//!
// ! The gate has to build in seconds and without network, so it cannot be used
//! `serde_json`.  This parser covers what the i18n catalogs need: objects,
//! arrays, strings (with escapes), numbers, `true`, `false` and `null`.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Valor {
    Nulo,
    Bool(bool),
    Num(f64),
    Texto(String),
    Lista(Vec<Valor>),
    Obj(BTreeMap<String, Valor>),
}

pub fn parse(texto: &str) -> Result<Valor, String> {
    let c: Vec<char> = texto.chars().collect();
    let mut p = P { c, i: 0 };
    p.saltar();
    let v = p.valor()?;
    p.saltar();
    if p.i != p.c.len() {
        return Err(format!("sobra texto en la posicion {}", p.i));
    }
    Ok(v)
}

struct P {
    c: Vec<char>,
    i: usize,
}

impl P {
    fn saltar(&mut self) {
        while self.i < self.c.len() && self.c[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn ver(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn valor(&mut self) -> Result<Valor, String> {
        self.saltar();
        match self.ver() {
            None => Err("el JSON esta vacio".to_string()),
            Some('{') => self.objeto(),
            Some('[') => self.lista(),
            Some('"') => Ok(Valor::Texto(self.texto()?)),
            Some('t') => self.lit("true", Valor::Bool(true)),
            Some('f') => self.lit("false", Valor::Bool(false)),
            Some('n') => self.lit("null", Valor::Nulo),
            Some(_) => self.numero(),
        }
    }

    fn lit(&mut self, l: &str, v: Valor) -> Result<Valor, String> {
        for ch in l.chars() {
            if self.ver() != Some(ch) {
                return Err(format!("se esperaba {}", l));
            }
            self.i += 1;
        }
        Ok(v)
    }

    fn numero(&mut self) -> Result<Valor, String> {
        let ini = self.i;
        while let Some(ch) = self.ver() {
            if ch.is_ascii_digit() || "+-.eE".contains(ch) {
                self.i += 1;
            } else {
                break;
            }
        }
        let s: String = self.c[ini..self.i].iter().collect();
        s.parse::<f64>()
            .map(Valor::Num)
            .map_err(|_| format!("numero invalido: {:?}", s))
    }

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
                            out.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                        }
                        otro => out.push(otro),
                    }
                }
                otro => out.push(otro),
            }
        }
        Err("cadena sin cerrar".to_string())
    }

    fn objeto(&mut self) -> Result<Valor, String> {
        self.i += 1; // '{'
        let mut m = BTreeMap::new();
        self.saltar();
        if self.ver() == Some('}') {
            self.i += 1;
            return Ok(Valor::Obj(m));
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
            m.insert(k, v);
            self.saltar();
            match self.ver() {
                Some(',') => self.i += 1,
                Some('}') => {
                    self.i += 1;
                    return Ok(Valor::Obj(m));
                }
                _ => return Err(format!("se esperaba ',' o '}}' en la posicion {}", self.i)),
            }
        }
    }

    fn lista(&mut self) -> Result<Valor, String> {
        self.i += 1; // '['
        let mut v = Vec::new();
        self.saltar();
        if self.ver() == Some(']') {
            self.i += 1;
            return Ok(Valor::Lista(v));
        }
        loop {
            v.push(self.valor()?);
            self.saltar();
            match self.ver() {
                Some(',') => self.i += 1,
                Some(']') => {
                    self.i += 1;
                    return Ok(Valor::Lista(v));
                }
                _ => return Err(format!("se esperaba ',' o ']' en la posicion {}", self.i)),
            }
        }
    }
}
