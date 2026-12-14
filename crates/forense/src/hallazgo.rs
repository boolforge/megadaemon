// ! Findings: the forensic tool's output unit.
//!
// ! A FINDING = (key, value, verdict, reason). The C version stored them in
//! a static array of 96 (`MAXH`) using four `snprintf` calls that **truncate**:
// ! key to 64 bytes, value to 220, and reason to 180. We replicate that EXACT
//! truncation here so JSON consumed by the `doctor` MCP tool, Web UI, and
// ! scripts stays identical.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

// / Verdict of a finding.
///
/// The TEXT values are part of the contract (consumed by the `doctor` MCP tool
// / and Web UI) and must not be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Veredicto {
    // / Everything is healthy.
    #[default]
    Ok,
    // / Not broken, but warrants attention.
    Aviso,
    // / Broken / critical condition.
    Critico,
}

impl Veredicto {
    /// Verdict label (`OK` / `AVISO` / `CRITICO`).
    pub fn texto(&self) -> &'static str {
        match self {
            Veredicto::Ok => "OK",
            Veredicto::Aviso => "AVISO",
            Veredicto::Critico => "CRITICO",
        }
    }

    // / Exit code implied by this verdict (0/1/2).
    pub fn codigo(&self) -> i32 {
        match self {
            Veredicto::Ok => 0,
            Veredicto::Aviso => 1,
            Veredicto::Critico => 2,
        }
    }
}

/// Maximum number of findings stored (matching C's `MAXH`).
pub const MAX_HALLAZGOS: usize = 96;

// / Key length limit.
pub const MAX_CLAVE: usize = 64;
// / Value length limit.
pub const MAX_VALOR: usize = 220;
// / Reason length limit.
pub const MAX_MOTIVO: usize = 180;

// / A single finding.
#[derive(Debug, Clone)]
pub struct Hallazgo {
    /// Finding key (e.g. `"bateria"`).
    pub clave: String,
    /// Finding value (e.g. `"37% discharging"`).
    pub valor: String,
    // / Verdict.
    pub veredicto: Veredicto,
    // / Explanation / reason.
    pub motivo: String,
}

/// Truncates to `n` bytes without splitting a UTF-8 codepoint.
///
/// C's `snprintf` truncated by raw BYTES (which could split UTF-8 sequences
// / mid-character); here we stop at a valid UTF-8 boundary, which only differs
// / in that pathological case.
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

// / Report: ordered findings list plus the worst verdict.
#[derive(Debug, Clone, Default)]
pub struct Informe {
    // / Findings in collection order.
    pub hallazgos: Vec<Hallazgo>,
    // / Worst verdict (controls exit code).
    pub peor: Veredicto,
}

impl Informe {
    // / Creates an empty report.
    pub fn nuevo() -> Informe {
        Informe {
            hallazgos: Vec::new(),
            peor: Veredicto::Ok,
        }
    }

    // / Add a finding (with clipping, like C).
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
    // /MEASURED/DECIDED: C printed the values ​​**without escaping**, so
    /// un `cmdline` con comillas rompía el JSON.  Aquí se escapan de
    // / true: for any normal value the result is byte identical to
    // /byte, and for those that were broken it is now valid JSON.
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

// / Escapes a string for JSON (quotes, slashes, and controls).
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
