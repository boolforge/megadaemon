//! Guard de lectura: no leer un fichero entero por encima del umbral; se
//! dice COMO entrar (por rango de lineas) en lugar de tragarselo.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `Rubilax84/codeglance`,
//! `src/hook/read_guard.rs` — `ReadGuard`, `refusal`, `refusal_output`,
//! `whole_reads`.
//! DESTINO: `rust-core/src/hooks_bridge.rs`.
//!
//! LA IDEA (lo que se trasplanta): el hook que intercepta `PreToolUse`
//! puede NEGAR una lectura cuando el agente se va a tragar un fichero
//! largo de una vez, y la negativa dice cual es el camino corto (un rango de
//! lineas, o el indice del fichero). Solo se niega lo que se puede juzgar:
//! una lectura por rango, un `sed`, un fichero que no existe o un lenguaje
//! sin indice pasan sin tocar.
//!
//! ESTE MODULO NO EDITA `hooks_bridge.rs`: es pieza propia; el modulo
//! compartido la llama.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Un fichero de este tamaño o mas se lee por partes.
pub const LINEAS_MAXIMAS: usize = 150;

/// Lo que una llamada de herramienta va a leer desde el principio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LecturaEntera {
    /// Ruta (ya resuelta contra el directorio de trabajo).
    pub ruta: PathBuf,
    /// Limite de lineas que puso la llamada, si puso alguno.
    pub limite: Option<usize>,
}

/// Un segmento de una linea de shell, con su texto y si recibe de una
/// tuberia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segmento {
    /// Texto del segmento.
    pub texto: String,
    /// Si el segmento recibe de una tuberia.
    pub canalizado: bool,
}

/// ¿El texto es plano (sin expansiones que el daemon no pueda seguir)?
pub fn es_plano(texto: &str) -> bool {
    !texto.chars().any(|c| {
        matches!(
            c,
            '$' | '*' | '?' | '~' | '[' | '`' | '\\' | '>' | '<' | '\n'
        )
    })
}

/// Las palabras de un comando, respetando comillas simples y dobles.
pub fn palabras(texto: &str) -> Vec<String> {
    let mut resultado: Vec<String> = Vec::new();
    let mut actual = String::new();
    let mut caracteres = texto.chars().peekable();
    while let Some(c) = caracteres.next() {
        match c {
            c if c.is_whitespace() => {
                if !actual.is_empty() {
                    resultado.push(std::mem::take(&mut actual));
                }
            }
            '\'' | '"' => {
                for dentro in caracteres.by_ref() {
                    if dentro == c {
                        break;
                    }
                    actual.push(dentro);
                }
            }
            _ => actual.push(c),
        }
    }
    if !actual.is_empty() {
        resultado.push(actual);
    }
    resultado
}

/// Los segmentos de una linea de shell (`;`, `&&`, `||` y `|`).
pub fn segmentos(comando: &str) -> Vec<Segmento> {
    let mut resultado: Vec<Segmento> = Vec::new();
    let mut actual = String::new();
    let mut canalizado = false;
    let mut caracteres = comando.chars().peekable();
    while let Some(c) = caracteres.next() {
        match c {
            ';' => {
                resultado.push(Segmento {
                    texto: std::mem::take(&mut actual),
                    canalizado,
                });
                canalizado = false;
            }
            '&' if caracteres.peek() == Some(&'&') => {
                caracteres.next();
                resultado.push(Segmento {
                    texto: std::mem::take(&mut actual),
                    canalizado,
                });
                canalizado = false;
            }
            '|' => {
                if caracteres.peek() == Some(&'|') {
                    caracteres.next();
                    resultado.push(Segmento {
                        texto: std::mem::take(&mut actual),
                        canalizado,
                    });
                    canalizado = false;
                } else {
                    resultado.push(Segmento {
                        texto: std::mem::take(&mut actual),
                        canalizado,
                    });
                    canalizado = true;
                }
            }
            '\'' | '"' => {
                actual.push(c);
                for dentro in caracteres.by_ref() {
                    actual.push(dentro);
                    if dentro == c {
                        break;
                    }
                }
            }
            _ => actual.push(c),
        }
    }
    resultado.push(Segmento {
        texto: actual,
        canalizado,
    });
    resultado
}

/// Los ficheros que un comando imprime entero con un `cat` a secas.
///
/// Un `cat` con opcion, con tuberia, con redireccion o con expansion no se
/// juzga; y tras un `cd` que no se puede seguir, tampoco.
pub fn objetivos_cat(comando: &str) -> Vec<PathBuf> {
    let partes = segmentos(comando);
    let mut directorio = PathBuf::new();
    let mut objetivos: Vec<PathBuf> = Vec::new();
    for (posicion, segmento) in partes.iter().enumerate() {
        let canalizado = partes
            .get(posicion + 1)
            .is_some_and(|siguiente| siguiente.canalizado);
        let plano = !canalizado && es_plano(&segmento.texto);
        let palabras_crudas = palabras(&segmento.texto);
        let palabras: Vec<&str> = palabras_crudas.iter().map(|p| p.as_str()).collect();
        match palabras.as_slice() {
            ["cd", destino] if plano && *destino != "-" => {
                directorio.push(destino);
            }
            ["cd", ..] => break,
            ["cat", ficheros @ ..] if plano && ficheros.iter().all(|f| !f.starts_with('-')) => {
                objetivos.extend(ficheros.iter().map(|f| directorio.join(f)));
            }
            _ => {}
        }
    }
    objetivos
}

/// Las lecturas enteras de una llamada de herramienta.
///
/// `entrada` es el `tool_input`: `file_path`/`offset`/`limit` para `Read` y
/// `command` para `Bash`.
pub fn lecturas_enteras(herramienta: &str, cwd: &Path, entrada: &Value) -> Vec<LecturaEntera> {
    match herramienta {
        "Read" => {
            let Some(fichero) = entrada.get("file_path").and_then(Value::as_str) else {
                return Vec::new();
            };
            if !entrada.get("offset").map(Value::is_null).unwrap_or(true) {
                return Vec::new();
            }
            let limite = entrada
                .get("limit")
                .and_then(Value::as_u64)
                .map(|l| l as usize);
            vec![LecturaEntera {
                ruta: cwd.join(fichero),
                limite,
            }]
        }
        "Bash" => {
            let Some(comando) = entrada.get("command").and_then(Value::as_str) else {
                return Vec::new();
            };
            objetivos_cat(comando)
                .into_iter()
                .map(|ruta| LecturaEntera { ruta, limite: None })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// ¿Este fichero es de los que hay que leer por partes?
pub fn es_fichero_largo(lineas: usize, limite: Option<usize>) -> bool {
    lineas > LINEAS_MAXIMAS && limite.is_none_or(|limite| limite >= lineas)
}

/// El texto de la negativa: dice cual es el camino corto.
pub fn motivo_de_negativa(archivos: &[(String, usize)]) -> String {
    let lista: Vec<String> = archivos
        .iter()
        .map(|(nombre, lineas)| format!("{nombre} tiene {lineas} lineas"))
        .collect();
    let primero = archivos
        .first()
        .map(|(nombre, _)| nombre.clone())
        .unwrap_or_default();
    format!(
        "{primero}. Leelo por partes: pide el rango de lineas que necesitas (offset + limit) o el indice del fichero, en vez de tragarte el fichero entero. Ficheros largos: {}.",
        lista.join(", ")
    )
}

/// La salida del hook que denies la llamada, con su motivo.
pub fn negativa(motivo: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": motivo,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objetivos(comando: &str) -> Vec<String> {
        objetivos_cat(comando)
            .iter()
            .map(|ruta| ruta.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn se_encuentran_los_cat_de_un_comando_compuesto() {
        assert_eq!(objetivos("cat a.ts"), ["a.ts"]);
        assert_eq!(objetivos("cat a.ts b.ts"), ["a.ts", "b.ts"]);
        assert_eq!(
            objetivos("cat REVIEW.md; grep -n x CLAUDE.md | head; cat a.ts"),
            ["REVIEW.md", "a.ts"]
        );
        assert_eq!(objetivos("ls | cat a.ts"), ["a.ts"]);
    }

    #[test]
    fn el_cat_se_resuelve_bajo_los_cd_anteriores() {
        assert_eq!(objetivos("cd /r && cat a.ts"), ["/r/a.ts"]);
        assert_eq!(
            objetivos("cd src && cat a.ts; cd lib && cat b.ts"),
            ["src/a.ts", "src/lib/b.ts"]
        );
        assert_eq!(objetivos("cat a.ts; cd /x; cat b.ts"), ["a.ts", "/x/b.ts"]);
    }

    #[test]
    fn tras_un_cd_que_no_se_puede_seguir_no_se_juzga() {
        assert!(objetivos("cd $(pwd) && cat a.ts").is_empty());
        assert!(objetivos("cd - && cat a.ts").is_empty());
        assert!(objetivos("cd && cat a.ts").is_empty());
        assert_eq!(objetivos("cat a.ts; cd $X; cat b.ts"), ["a.ts"]);
    }

    #[test]
    fn lo_que_no_es_un_cat_a_secas_no_se_juzga() {
        for otro in [
            "cat a.ts | head",
            "cat -n a.ts",
            "cat $F",
            "cat src/*.ts",
            "cat a.ts > b.ts",
            "sed -n 1,20p a.ts",
            "echo 'x && cat a.ts'",
            "cat",
        ] {
            assert!(objetivos(otro).is_empty(), "{otro}");
        }
    }

    #[test]
    fn las_palabras_con_comillas_son_palabras() {
        assert_eq!(
            objetivos("cd 'my dir' && cat 'a b.ts' 'c.ts'"),
            ["my dir/a b.ts", "my dir/c.ts"]
        );
    }

    #[test]
    fn una_lectura_desde_el_principio_es_entera_y_guarda_su_limite() {
        let entrada = json!({ "file_path": "/r/a.ts", "limit": 40 });
        let lecturas = lecturas_enteras("Read", Path::new("/r"), &entrada);
        assert_eq!(
            lecturas,
            vec![LecturaEntera {
                ruta: PathBuf::from("/r/a.ts"),
                limite: Some(40),
            }]
        );
    }

    #[test]
    fn una_lectura_con_offset_no_es_entera() {
        let entrada = json!({ "file_path": "/r/a.ts", "offset": 10 });
        assert!(lecturas_enteras("Read", Path::new("/r"), &entrada).is_empty());
    }

    #[test]
    fn otra_herramienta_no_se_juzga() {
        let entrada = json!({ "path": "/r/a.ts" });
        assert!(lecturas_enteras("Grep", Path::new("/r"), &entrada).is_empty());
    }

    #[test]
    fn un_fichero_largo_se_lee_por_partes() {
        assert!(es_fichero_largo(151, None));
        assert!(!es_fichero_largo(150, None));
        assert!(!es_fichero_largo(400, Some(40)));
        assert!(es_fichero_largo(400, Some(400)));
    }

    #[test]
    fn la_negativa_dice_el_camino_corto() {
        let motivo = motivo_de_negativa(&[("src/a.ts".to_string(), 900)]);
        assert!(motivo.contains("src/a.ts"));
        assert!(motivo.contains("900"));
        assert!(motivo.contains("offset + limit"));
    }

    #[test]
    fn la_negativa_del_hook_es_un_deny_con_motivo() {
        let salida = negativa("porque si");
        assert_eq!(
            salida["hookSpecificOutput"]["permissionDecision"],
            Value::String("deny".to_string())
        );
        assert_eq!(
            salida["hookSpecificOutput"]["permissionDecisionReason"],
            Value::String("porque si".to_string())
        );
    }
}
