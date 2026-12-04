//! Un documento de skills, troceado en secciones: lo que un lector (o un
//! recuperador) necesita para citar y leer.
//!
//! # ORIGEN (puerto directo, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `getployz/ployz` | `core/crates/ployz-agent-tools/src/docs/split.rs` | `Section` / `split` / `front` / `slug` / `plain` / `resolve_links` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. Un documento se trocea en sus `##` y `###`, y cada trozo lleva su
//!    ENCABEZADO ("Add a custom domain > Use Cloudflare") y su ANCLA de GitHub
//!    (`add-a-custom-domain`), que es como se cita una seccion.
//! 2. Un titulo repetido no pisa al anterior: el segundo es `faq-1`, el
//!    tercero `faq-2`.
//! 3. Un bloque de codigo NO se trocea: un `##` dentro de una valla es texto,
//!    no un encabezado.
//! 4. La fila de separacion de una tabla no se copia al texto plano.
//! 5. El texto plano es el que VE un lector: el enlace se queda con su texto
//!    (no con su destino), las imagenes se van, los asteriscos de enfasis se
//!    van, y lo que va entre acentos graves se queda entero.
//! 6. Los enlaces relativos se reescriben desde la raiz de la documentacion,
//!    para que quien lea una pagina pueda pedir la pagina que nombra un
//!    enlace.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * Sin `regex`: el troceado y la reescritura de enlaces son scanners
//!   explicitos (este modulo no puede depender de nada).
//! * Los `&'static str` del upstream son `String` aqui.
//! * Los nombres van en español, como el resto del daemon.

/// El acento grave, sin escribirlo a mano en el codigo.
const TIC: char = '\u{60}';
/// La valla de tres acentos graves que abre y cierra un bloque de codigo.
const VALLA: &str = "\u{60}\u{60}\u{60}";

/// Una seccion de un documento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seccion {
    /// El titulo del documento (el del front matter).
    pub titulo: String,
    /// El encabezado de la seccion ("H2" o "H2 > H3").
    pub encabezado: String,
    /// El ancla de la seccion (la de GitHub).
    pub ancla: String,
    /// El texto de la seccion, en texto plano.
    pub texto: String,
}

/// El titulo del front matter y el cuerpo del documento.
///
/// Si no hay front matter, el titulo vacio y el documento entero.
#[must_use]
pub fn front_matter(fuente: &str) -> (String, String) {
    let Some(resto) = fuente.strip_prefix("---\n") else {
        return (String::new(), fuente.to_string());
    };
    let Some((front, cuerpo)) = resto.split_once("\n---\n") else {
        return (String::new(), fuente.to_string());
    };
    let titulo = front
        .lines()
        .find_map(|linea| linea.strip_prefix("title:"))
        .map_or(String::new(), |t| t.trim().to_string());
    (titulo, cuerpo.to_string())
}

/// Trocea un documento en secciones.
///
/// `pagina` es la ruta del documento (para las anclas y para reescribir los
/// enlaces relativos).
#[must_use]
pub fn divide(_pagina: &str, fuente: &str) -> Vec<Seccion> {
    let (titulo, cuerpo) = front_matter(fuente);
    let mut anclas = Anclas::default();
    let mut secciones: Vec<Seccion> = Vec::new();
    let mut h2 = String::new();
    let mut seccion = Seccion {
        titulo: titulo.clone(),
        encabezado: String::new(),
        ancla: String::new(),
        texto: String::new(),
    };
    let mut en_valla = false;
    for linea in cuerpo.lines() {
        if linea.trim_start().starts_with(VALLA) {
            en_valla = !en_valla;
        } else if !en_valla {
            let encabezado = if let Some(h2_texto) = linea.strip_prefix("## ") {
                h2 = texto_plano(h2_texto.trim());
                Some((h2.clone(), anclas.siguiente(&h2)))
            } else if let Some(h3_texto) = linea.strip_prefix("### ") {
                let h3 = texto_plano(h3_texto.trim());
                let ancla = anclas.siguiente(&h3);
                Some((format!("{h2} > {h3}"), ancla))
            } else {
                None
            };
            if let Some((encabezado, ancla)) = encabezado {
                let siguiente = Seccion {
                    titulo: titulo.clone(),
                    encabezado,
                    ancla,
                    texto: String::new(),
                };
                let anterior = std::mem::replace(&mut seccion, siguiente);
                empuja(&mut secciones, anterior);
                continue;
            }
            if es_fila_de_tabla(linea) {
                continue;
            }
            seccion.texto.push_str(&texto_plano(linea));
            seccion.texto.push('\n');
            continue;
        }
        seccion.texto.push_str(linea);
        seccion.texto.push('\n');
    }
    empuja(&mut secciones, seccion);
    secciones
}

fn empuja(secciones: &mut Vec<Seccion>, mut seccion: Seccion) {
    let recortado = seccion.texto.trim();
    if recortado.is_empty() && seccion.encabezado.is_empty() {
        return;
    }
    seccion.texto = recortado.to_string();
    secciones.push(seccion);
}

/// La fila de separacion de una tabla (`|---|---|`).
#[must_use]
pub fn es_fila_de_tabla(linea: &str) -> bool {
    let linea = linea.trim();
    linea.starts_with('|') && linea.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// El ancla de GitHub de un encabezado.
///
/// Minusculas, digitos, `-` y `_`; los espacios son guiones. Un encabezado
/// repetido en la misma pagina anade `-1`, `-2`, ...
#[must_use]
pub fn ancla(encabezado: &str) -> String {
    encabezado
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Las anclas de una pagina: un encabezado repetido no pisa al anterior.
#[derive(Debug, Default)]
struct Anclas(std::collections::HashMap<String, usize>);

impl Anclas {
    fn siguiente(&mut self, encabezado: &str) -> String {
        let base = ancla(encabezado);
        let visto = self.0.entry(base.clone()).or_insert(0);
        let resultado = match *visto {
            0 => base.clone(),
            repeticion => format!("{base}-{repeticion}"),
        };
        *visto = visto.saturating_add(1);
        resultado
    }
}

/// Una linea de Markdown como las palabras que ve un lector.
///
/// El enlace se queda con su texto (no con su destino), las imagenes se van,
/// los asteriscos de enfasis se van, y lo que va entre acentos graves se
/// conserva entero.
#[must_use]
pub fn texto_plano(linea: &str) -> String {
    let linea = linea.trim_start();
    let linea = linea.strip_prefix('>').map_or(linea, str::trim_start);
    let mut salida = String::with_capacity(linea.len());
    let mut resto = linea;
    while let Some(c) = resto.chars().next() {
        if c == TIC {
            let cuerpo = resto.trim_start_matches(TIC);
            let valla = TIC
                .to_string()
                .repeat(resto.chars().count() - cuerpo.chars().count());
            let Some((codigo, despues)) = cuerpo.split_once(valla.as_str()) else {
                salida.push_str(cuerpo);
                break;
            };
            salida.push_str(codigo);
            resto = despues;
            continue;
        }
        if let Some((_, despues)) = resto.strip_prefix('!').and_then(enlace) {
            resto = despues;
            continue;
        }
        if let Some((texto, despues)) = enlace(resto) {
            salida.push_str(&texto_plano(texto));
            resto = despues;
            continue;
        }
        if c != '*' {
            salida.push(c);
        }
        resto = resto.get(c.len_utf8()..).unwrap_or_default();
    }
    salida
}

/// Un `[texto](destino)` al principio de `resto`: su texto y lo que viene
/// despues.
fn enlace(resto: &str) -> Option<(&str, &str)> {
    let (texto, despues) = resto.strip_prefix('[')?.split_once(']')?;
    let (_, despues) = despues.strip_prefix('(')?.split_once(')')?;
    Some((texto, despues))
}

/// El destino de un enlace, escrito en `pagina`, como ruta desde la raiz.
#[must_use]
pub fn resuelve_enlace(pagina: &str, destino: &str) -> String {
    if destino.contains("://") || destino.starts_with('/') || destino.starts_with("mailto:") {
        return destino.to_string();
    }
    let (fichero, ancla) = destino
        .split_once('#')
        .map_or((destino, None), |(f, a)| (f, Some(a)));
    let mut partes: Vec<&str> = pagina.split('/').collect();
    if !fichero.is_empty() {
        partes.pop();
        for parte in fichero.split('/') {
            match parte {
                "" | "." => {}
                ".." => {
                    partes.pop();
                }
                p => partes.push(p),
            }
        }
    }
    let ruta = partes.join("/");
    match ancla {
        Some(ancla) => format!("{ruta}#{ancla}"),
        None => ruta,
    }
}

/// Reescribe los enlaces relativos de un cuerpo, desde la raiz de la
/// documentacion.
#[must_use]
pub fn resuelve_enlaces(pagina: &str, cuerpo: &str) -> String {
    let mut salida = String::with_capacity(cuerpo.len());
    let mut resto = cuerpo;
    while let Some(pos) = resto.find("](") {
        let (antes, despues) = resto.split_at(pos);
        salida.push_str(antes);
        let dentro = &despues[2..];
        match dentro.find(')') {
            None => {
                salida.push_str(despues);
                return salida;
            }
            Some(fin) => {
                let destino = &dentro[..fin];
                if destino.contains(char::is_whitespace) {
                    salida.push_str(despues);
                    return salida;
                }
                salida.push_str("](");
                salida.push_str(&resuelve_enlace(pagina, destino));
                salida.push(')');
                resto = &dentro[fin + 1..];
            }
        }
    }
    salida.push_str(resto);
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGINA: &str = "---\ntitle: Domains\ndescription: x\n---\n\nIntro with a [link](scaling.md#x).\n\n## Add a custom domain\n\nPoint `*.example.com` at **your** server.\n\n### Use Cloudflare\n\nTurn off the proxy.\n\n## FAQ\n\n```bash\n## not a heading\nployz deploy *\n```\n\n## FAQ\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n";

    #[test]
    fn trocea_en_encabezados_con_anclas_de_github() {
        let secciones = divide("services/domains.md", PAGINA);
        let forma: Vec<(&str, &str)> = secciones
            .iter()
            .map(|s| (s.encabezado.as_str(), s.ancla.as_str()))
            .collect();
        assert_eq!(
            forma,
            [
                ("", ""),
                ("Add a custom domain", "add-a-custom-domain"),
                ("Add a custom domain > Use Cloudflare", "use-cloudflare"),
                ("FAQ", "faq"),
                ("FAQ", "faq-1"),
            ]
        );
        assert!(secciones.iter().all(|s| s.titulo == "Domains"));
    }

    #[test]
    fn los_bloques_de_codigo_no_se_trocean() {
        let secciones = divide("services/domains.md", PAGINA);
        assert_eq!(secciones[1].texto, "Point *.example.com at your server.");
        assert_eq!(
            secciones[3].texto,
            "```bash\n## not a heading\nployz deploy *\n```"
        );
        assert_eq!(secciones[4].texto, "| a | b |\n| 1 | 2 |");
    }

    #[test]
    fn el_front_matter_da_el_titulo() {
        let (titulo, cuerpo) = front_matter(PAGINA);
        assert_eq!(titulo, "Domains");
        assert!(cuerpo.starts_with("\nIntro with a"));
        let (titulo, cuerpo) = front_matter("sin front matter");
        assert_eq!(titulo, "");
        assert_eq!(cuerpo, "sin front matter");
    }

    #[test]
    fn las_filas_de_tabla_no_se_copian() {
        assert!(es_fila_de_tabla("|---|---|"));
        assert!(es_fila_de_tabla(" |---|:-:| "));
        assert!(!es_fila_de_tabla("| a | b |"));
        assert!(!es_fila_de_tabla("texto"));
    }

    #[test]
    fn los_enlaces_relativos_se_resuelven_desde_la_raiz() {
        assert_eq!(
            resuelve_enlace("services/domains.md", "scaling.md#x"),
            "services/scaling.md#x"
        );
        assert_eq!(
            resuelve_enlace("services/domains.md", "../api/keys.md"),
            "api/keys.md"
        );
        assert_eq!(
            resuelve_enlace("services/domains.md", "#ancla"),
            "services/domains.md#ancla"
        );
        assert_eq!(
            resuelve_enlace("services/domains.md", "https://ejemplo.test/x"),
            "https://ejemplo.test/x"
        );
        assert_eq!(resuelve_enlace("services/domains.md", "/abs.md"), "/abs.md");
        let cuerpo = "mira el [link](scaling.md#x) y el [otro](../api/keys.md)";
        assert_eq!(
            resuelve_enlaces("services/domains.md", cuerpo),
            "mira el [link](services/scaling.md#x) y el [otro](api/keys.md)"
        );
    }

    #[test]
    fn el_texto_plano_es_el_que_ve_un_lector() {
        assert_eq!(
            texto_plano("Intro with a [link](scaling.md#x)."),
            "Intro with a link."
        );
        assert_eq!(texto_plano("![una imagen](x.png)"), "");
        assert_eq!(texto_plano("**negrita**"), "negrita");
        assert_eq!(texto_plano("> citada"), "citada");
    }
}
