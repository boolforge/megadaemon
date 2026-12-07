//! `mobile::verificar` — comparar la foto REAL con la ESPERADA.
//!
//! POR QUÉ EXISTE
//! ---------------
//! MEASURED (2026-11-30, mobile SM-G998B): the daemon uploaded files to the mobile and
//! then **verified them separately**, without knowing if what was on disk
//! was what was uploaded.  A file that is half written or uploaded
//! interrupted, it stayed there, **without anyone finding out**.
//!
//! EL MODELO
//! ---------
//! * **manifiesto** = lo que *debería* haber: ruta relativa → SHA-256.
//! * **foto** = lo que *hay*: ruta relativa → SHA-256 ([`crate::mobile::local`]).
//!
//! La comparación da tres tipos de diferencia: [`Divergencia::Falta`],
//! [`Divergencia::Sobra`] y [`Divergencia::Cambiado`].
//!
//! WHY THE MANIFESTO IS TEXT
//! ------------------------------
//! Es un fichero de texto (`<sha256>  <ruta>`, como el de `sha256sum`) ⇒ se
//! puede **mirar con `cat`**, diffear, versionar y copiar por `adb` sin
//! ninguna herramienta del daemon.

use std::collections::BTreeMap;

/// A difference between what is expected and what is real.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Divergencia {
    /// A file is missing that should be there.
    Falta(String),
    /// There is a file left over that should not be there.
    Sobra(String),
    /// The file is there, but with OTHER content (different sha).
    Cambiado {
        /// La ruta relativa.
        ruta: String,
        /// El sha256 esperado.
        esperado: String,
        /// El sha256 real.
        real: String,
    },
}

/// El resultado de verificar.
#[derive(Debug, Clone, Default)]
pub struct Verificacion {
    /// How many files are exactly as expected.
    pub correctos: usize,
    /// Las diferencias.
    pub divergencias: Vec<Divergencia>,
}

impl Verificacion {
    /// Is everything as expected?
    pub fn es_buena(&self) -> bool {
        self.divergencias.is_empty()
    }

    /// El número de diferencias.
    pub fn divergences(&self) -> usize {
        self.divergencias.len()
    }

    /// The report: one line per difference (and one summary if that's okay).
    pub fn informe(&self) -> Vec<String> {
        let mut out = Vec::new();
        for d in &self.divergencias {
            match d {
                Divergencia::Falta(r) => out.push(format!("falta    {r}")),
                Divergencia::Sobra(r) => out.push(format!("sobra    {r}")),
                Divergencia::Cambiado {
                    ruta,
                    esperado,
                    real,
                } => out.push(format!(
                    "cambiado {ruta} (esperado {esperado}, real {real})"
                )),
            }
        }
        if self.es_buena() {
            out.push(format!("ok: {} fichero(s) íntegros", self.correctos));
        }
        out
    }
}

/// Compara lo esperado con lo real.
///
/// The two maps are relative path → SHA-256.  The result comes **sorted**
/// per path so that the report is stable between runs.
pub fn verificar(
    esperado: &BTreeMap<String, String>,
    real: &BTreeMap<String, String>,
) -> Verificacion {
    let mut v = Verificacion::default();
    for (ruta, sha_esperado) in esperado {
        match real.get(ruta) {
            None => v.divergencias.push(Divergencia::Falta(ruta.clone())),
            Some(sha_real) => {
                if sha_esperado == sha_real {
                    v.correctos += 1;
                } else {
                    v.divergencias.push(Divergencia::Cambiado {
                        ruta: ruta.clone(),
                        esperado: sha_esperado.clone(),
                        real: sha_real.clone(),
                    });
                }
            }
        }
    }
    for ruta in real.keys() {
        if !esperado.contains_key(ruta) {
            v.divergencias.push(Divergencia::Sobra(ruta.clone()));
        }
    }
    v.divergencias.sort_by(|a, b| ruta_de(a).cmp(ruta_de(b)));
    v
}

/// The path of a divergence (for sorting only).
fn ruta_de(d: &Divergencia) -> &str {
    match d {
        Divergencia::Falta(r) | Divergencia::Sobra(r) => r,
        Divergencia::Cambiado { ruta, .. } => ruta,
    }
}

/// El manifiesto en **TEXTO**: una línea por fichero, `<sha256>  <ruta>`.
///
/// El separador son **dos espacios** (como `sha256sum`) ⇒ el formato se lee
/// with the usual tools.
pub fn manifiesto(esperado: &BTreeMap<String, String>) -> String {
    let mut s = String::new();
    for (ruta, sha) in esperado {
        s.push_str(sha);
        s.push_str("  ");
        s.push_str(ruta);
        s.push('\n');
    }
    s
}

/// Lee un manifiesto en texto.
///
/// Las líneas vacías y las que empiezan por `#` se saltan; una línea que no
/// have sha/path separation is skipped **too** (a broken manifest does not
/// can knock down the entire verification: one line is lost, not the whole).
pub fn leer_manifiesto(texto: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.splitn(2, char::is_whitespace);
        let sha = match partes.next() {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };
        let ruta = match partes.next() {
            Some(r) => r.trim(),
            None => continue,
        };
        if ruta.is_empty() {
            continue;
        }
        out.insert(ruta.to_string(), sha.to_string());
    }
    out
}

/// ¿Es una ruta relativa segura (sin `..` ni ruta absoluta)?
///
/// Se usa al **restaurar** un árbol: un manifiesto con `../..` podría
/// escribir fuera del destino ⇒ se rechaza.
pub fn ruta_segura(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') {
        return false;
    }
    !rel.split('/').any(|c| c == ".." || c.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapa(pares: &[(&str, &str)]) -> BTreeMap<String, String> {
        pares
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn verifica_detecta_falta_cambio_y_sobra() {
        let esperado = mapa(&[("a.txt", "aa"), ("b.txt", "bb")]);
        let real = mapa(&[("b.txt", "xx"), ("c.txt", "cc")]);
        let v = verificar(&esperado, &real);
        assert!(!v.es_buena());
        assert_eq!(v.divergences(), 3);
        assert_eq!(v.correctos, 0);
        let lineas = v.informe();
        assert_eq!(lineas.len(), 3);
        assert!(lineas.iter().any(|l| l.contains("falta    a.txt")));
        assert!(lineas.iter().any(|l| l.contains("cambiado b.txt")));
        assert!(lineas.iter().any(|l| l.contains("sobra    c.txt")));
    }

    #[test]
    fn verifica_acepta_el_arbol_identico() {
        let esperado = mapa(&[("a.txt", "aa"), ("b.txt", "bb")]);
        let real = mapa(&[("a.txt", "aa"), ("b.txt", "bb")]);
        let v = verificar(&esperado, &real);
        assert!(v.es_buena());
        assert_eq!(v.correctos, 2);
        assert!(v.informe()[0].starts_with("ok:"));
    }

    #[test]
    fn el_manifiesto_va_y_vuelve() {
        let esperado = mapa(&[("a.txt", "aa"), ("sub/b.txt", "bb")]);
        let texto = manifiesto(&esperado);
        assert!(texto.contains("aa  a.txt"));
        assert_eq!(leer_manifiesto(&texto), esperado);
    }

    #[test]
    fn el_manifiesto_salta_las_lineas_raras() {
        let texto = "# comentario\n\naa  a.txt\nlinea_sin_sha\n  \n";
        let m = leer_manifiesto(texto);
        assert_eq!(m.len(), 1);
        assert_eq!(m.get("a.txt").map(String::as_str), Some("aa"));
    }

    #[test]
    fn las_rutas_inseguras_se_rechazan() {
        assert!(ruta_segura("a/b.txt"));
        assert!(!ruta_segura("../escape"));
        assert!(!ruta_segura("/absoluta"));
        assert!(!ruta_segura("a/../../b"));
        assert!(!ruta_segura(""));
    }
}
