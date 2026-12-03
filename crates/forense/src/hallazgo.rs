//! Los hallazgos: la unidad de salida del forense.
//!
//! UN HALLAZGO = (clave, valor, veredicto, motivo).  El C los guardaba en
//! un array estático de 96 (`MAXH`) con cuatro `snprintf` que **truncan**:
//! la clave a 64 bytes, el valor a 220 y el motivo a 180.  Aquí se replica
//! ese recorte EXACTO, porque el JSON que consume el tool MCP `doctor`, la
//! Web UI y los scripts tienen que seguir siendo el mismo.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// El veredicto de un hallazgo.
///
/// Los TEXTOS son parte del contrato (los consume el tool MCP `doctor` y
/// la Web UI): no se cambian.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Veredicto {
    /// Todo bien.
    #[default]
    Ok,
    /// Algo que no está roto pero conviene mirar.
    Aviso,
    /// Algo roto.
    Critico,
}

impl Veredicto {
    /// El texto del veredicto (`OK` / `AVISO` / `CRITICO`).
    pub fn texto(&self) -> &'static str {
        match self {
            Veredicto::Ok => "OK",
            Veredicto::Aviso => "AVISO",
            Veredicto::Critico => "CRITICO",
        }
    }

    /// El código de salida que este veredicto impone (0/1/2).
    pub fn codigo(&self) -> i32 {
        match self {
            Veredicto::Ok => 0,
            Veredicto::Aviso => 1,
            Veredicto::Critico => 2,
        }
    }
}

/// Cuántos hallazgos caben (el `MAXH` del C).
pub const MAX_HALLAZGOS: usize = 96;

/// Recorte de la clave.
pub const MAX_CLAVE: usize = 64;
/// Recorte del valor.
pub const MAX_VALOR: usize = 220;
/// Recorte del motivo.
pub const MAX_MOTIVO: usize = 180;

/// Un hallazgo.
#[derive(Debug, Clone)]
pub struct Hallazgo {
    /// La clave (p. ej. `"bateria"`).
    pub clave: String,
    /// El valor (p. ej. `"37% discharging"`).
    pub valor: String,
    /// El veredicto.
    pub veredicto: Veredicto,
    /// El motivo (por qué).
    pub motivo: String,
}

/// Recorta a `n` bytes sin partir un carácter UTF-8.
///
/// El `snprintf` del C cortaba por BYTES (puede partir un UTF-8 a la
/// mitad); aquí se recorta por caracteres, que es lo correcto y sólo
/// cambia el caso patológico.
pub fn corta(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut fin = n;
    while fin > 0 && !s.is_char_boundary(fin) {
        fin -= 1;
    }
    s[..fin].to_string()
}

/// El informe: la lista de hallazgos y el peor veredicto.
#[derive(Debug, Clone, Default)]
pub struct Informe {
    /// Los hallazgos, en el orden en que se recogieron.
    pub hallazgos: Vec<Hallazgo>,
    /// El peor veredicto (el que manda en el código de salida).
    pub peor: Veredicto,
}

impl Informe {
    /// Un informe vacío.
    pub fn nuevo() -> Informe {
        Informe {
            hallazgos: Vec::new(),
            peor: Veredicto::Ok,
        }
    }

    /// Añade un hallazgo (con recorte, como el C).
    ///
    /// Si ya hay [`MAX_HALLAZGOS`], se **ignora** (igual que el C: `add`
    /// comprobaba `NH >= MAXH` y salía).
    pub fn add(&mut self, clave: &str, valor: &str, veredicto: Veredicto, motivo: &str) {
        if self.hallazgos.len() >= MAX_HALLAZGOS {
            return;
        }
        self.hallazgos.push(Hallazgo {
            clave: corta(clave, MAX_CLAVE),
            valor: corta(valor, MAX_VALOR),
            veredicto,
            motivo: corta(motivo, MAX_MOTIVO),
        });
        if veredicto > self.peor {
            self.peor = veredicto;
        }
    }

    /// El recuento: `(ok, avisos, críticos)`.
    pub fn recuento(&self) -> (usize, usize, usize) {
        let mut nok = 0;
        let mut nwa = 0;
        let mut ncr = 0;
        for h in &self.hallazgos {
            match h.veredicto {
                Veredicto::Ok => nok += 1,
                Veredicto::Aviso => nwa += 1,
                Veredicto::Critico => ncr += 1,
            }
        }
        (nok, nwa, ncr)
    }

    /// La tabla de texto (el `imprimir_tabla` del C).
    pub fn tabla(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "{:<16} {:<44} {:<8} {}\n",
            "CLAVE", "VALOR", "VEREDICTO", "MOTIVO"
        ));
        s.push_str(&format!("{}\n", "-".repeat(112)));
        for h in &self.hallazgos {
            s.push_str(&format!(
                "{:<16} {:<44} {:<8} {}\n",
                h.clave,
                h.valor,
                h.veredicto.texto(),
                h.motivo
            ));
        }
        s.push_str(&format!("{}\n", "-".repeat(112)));
        let (nok, nwa, ncr) = self.recuento();
        s.push_str(&format!(
            "resumen: {nok} OK, {nwa} avisos, {ncr} criticos\n"
        ));
        s
    }

    /// El JSON (el `imprimir_json` del C).
    ///
    /// MEASURED/DECIDIDO: el C imprimía los valores **sin escapar**, así que
    /// un `cmdline` con comillas rompía el JSON.  Aquí se escapan de
    /// verdad: para cualquier valor normal el resultado es idéntico byte a
    /// byte, y para los que estaban rotos ahora es JSON válido.
    pub fn json(&self, version: &str, schema: &str, host: &str, memoria_kb: i64) -> String {
        let mut s = String::new();
        s.push_str("{\n");
        s.push_str(&format!("  \"schema\": \"{}\",\n", escape(schema)));
        s.push_str(&format!("  \"version\": \"{}\",\n", escape(version)));
        s.push_str(&format!("  \"host\": \"{}\",\n", escape(host)));
        s.push_str(&format!("  \"memoria_kb\": {memoria_kb},\n"));
        s.push_str(&format!("  \"veredicto\": \"{}\",\n", self.peor.texto()));
        s.push_str("  \"hallazgos\": [\n");
        for (i, h) in self.hallazgos.iter().enumerate() {
            s.push_str(&format!(
                "    {{\"clave\": \"{}\", \"valor\": \"{}\", \"veredicto\": \"{}\", \"motivo\": \"{}\"}}{}\n",
                escape(&h.clave),
                escape(&h.valor),
                h.veredicto.texto(),
                escape(&h.motivo),
                if i + 1 < self.hallazgos.len() { "," } else { "" }
            ));
        }
        s.push_str("  ]\n}\n");
        s
    }
}

/// Escapa una cadena para JSON (comillas, barras y controles).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
