//! Integrated American English migration & audit tooling for MegaDaemon.
//!
//! Evaluates **everything** across the repository — comments, doc comments,
//! code identifiers (functions, structs, enums, traits, modules, variables,
//! fields, parameters, tests), user-facing string literals, documentation,
//! configuration, workflows, British spellings, CJK/mojibake, and
//! translation-damaged Rust doc-comment/attribute markers (`// !`, `// /`,
//! `# [cfg(test)]`) — so all non-English debt can be measured accurately and
//! reduced progressively with monotonic ratchets.
//!
//! Also provides integrated safe refactoring helpers:
//! * `md-gates audit-en` — full-spectrum audit, prioritized crate/file plan,
//!   JSON output, and progressive ceiling ratchet.
//! * `md-gates rename-plan <old> <new>` — lexer-accurate Rust identifier
//!   cross-reference planner and optional safe renamer with collision detection
//!   and syntax verification.
//! * `md-gates fix-docs` — detector and safe repair tool for whitespace-damaged
//!   Rust doc comments (`// !`, `// /`) and attributes (`# [cfg(test)]`,
//!   `# [must_use]`).

use crate::lang::{self, Idioma};
use crate::lex::{self, CommentKind};
use crate::walk::{self, WalkOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Directories excluded from full-repository English audits (build outputs and
/// third-party reverse-engineering corpora, matching `md-gates lang`).
pub const AUDIT_EXCLUDED_DIRS: &[&str] = &[
    ".git",
    "target",
    "target-test",
    "artifacts",
    "vendor",
    "node_modules",
    "uploads",
    "extracted",
    "dist",
    "state",
    "corpus",
    "daad",
    "lto-decomp",
    "reference",
    "re_pipeline",
    "core",
    "go-retool",
];

/// Relative path prefixes excluded from English audits.
pub const AUDIT_EXCLUDED_PREFIXES: &[&str] = &["docs/corpus/"];

/// Category of a non-English or doc-damage finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingKind {
    /// Non-English comment or doc comment in source code.
    Comment,
    /// Non-English identifier (function, type, variable, field, module, test).
    Identifier,
    /// Non-English prose inside a string literal.
    StringLit,
    /// Non-English prose line in documentation, config, web, or workflow files.
    Doc,
    /// British English spelling where American English is required.
    British,
    /// Corrupted text (CJK, Cyrillic, or UTF-8 mojibake).
    Corrupted,
    /// Translation-damaged Rust doc-comment or attribute marker (`// !`, `// /`).
    DamagedDoc,
}

impl FindingKind {
    /// Canonical lowercase label used in tables, JSON, and ratchet files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Comment => "comments",
            Self::Identifier => "idents",
            Self::StringLit => "strings",
            Self::Doc => "docs",
            Self::British => "british",
            Self::Corrupted => "corrupted",
            Self::DamagedDoc => "damaged_docs",
        }
    }

    /// All categories in canonical display order.
    pub const ALL: [FindingKind; 7] = [
        Self::Comment,
        Self::Identifier,
        Self::StringLit,
        Self::Doc,
        Self::British,
        Self::Corrupted,
        Self::DamagedDoc,
    ];
}

/// A single audit finding with exact 1-based file coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditFinding {
    /// Path relative to the repository root (using `/` separators).
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub col: usize,
    /// Finding category.
    pub kind: FindingKind,
    /// Sub-kind (e.g. `fn`, `struct`, `var`, `doc-comment`, `british`).
    pub subkind: String,
    /// Short evidence snippet or matched Spanish stem(s).
    pub detail: String,
}

/// Aggregated report produced by [`audit_tree`].
#[derive(Debug, Default)]
pub struct AuditReport {
    /// Number of files scanned.
    pub files_scanned: usize,
    /// All individual findings in deterministic `(file, line, col)` order.
    pub findings: Vec<AuditFinding>,
    /// Counts per [`FindingKind`].
    pub by_kind: BTreeMap<FindingKind, usize>,
    /// Counts per crate/top-level group.
    pub by_group: BTreeMap<String, usize>,
    /// Counts per file.
    pub by_file: BTreeMap<String, usize>,
    /// Distinct Spanish identifiers found: `ident -> occurrence count`.
    pub spanish_idents: BTreeMap<String, usize>,
}

/// Unambiguously Spanish identifier stems (lowercase, accent-stripped).
///
/// Every entry here is verified NOT to be a standard English word or computing
/// abbreviation (words like `error`, `plan`, `real`, `local`, `final`, `total`,
/// `actual`, `base`, `red`, `par`, `fin`, `solo`, `todo`, `via`, `pie`,
/// `decision`, `canal`, `disco`, `para`, `libre`, `nota` are deliberately
/// omitted so English code produces zero false positives).
const SPANISH_IDENT_STEMS: &[&str] = &[
    // Files, paths, trees, data structures
    "fichero", "ficheros", "archivo", "archivos", "carpeta", "carpetas", "directorio",
    "directorios", "ruta", "rutas", "camino", "caminos", "raiz", "arbol", "rama", "ramas",
    "hoja", "hojas", "tronco", "padre", "hijo", "hijos", "nieto", "lista", "listas", "mapa",
    "mapas", "tabla", "tablas", "fila", "filas", "columna", "columnas", "celda", "celdas",
    "pila", "cola", "bolsa", "paquete", "paquetes", "caja", "cajas", "conjunto", "conjuntos",
    "cadena", "cadenas", "texto", "textos", "linea", "lineas", "palabra", "palabras", "letra",
    "letras", "caracter", "caracteres", "frase", "frases", "prosa", "trozo", "trozos",
    "pedazo", "pedazos", "fragmento", "bloque", "bloques", "campo", "campos", "indice",
    "indices", "posicion", "posiciones", "rango", "rangos", "hueco", "huecos", "sangria",
    "profundidad", "longitud", "tamano", "anchura", "altura", "capacidad", "cantidad",
    "conteo", "cuenta", "cuentas", "clave", "claves", "valor", "valores", "nombre", "nombres",
    "tipo", "tipos", "clase", "clases", "forma", "formas", "patron", "patrones", "estado",
    "estados", "modo", "modos", "nivel", "niveles", "capa", "capas", "ambito", "alcance",
    "entorno", "entornos", "contexto", "escenario", "caso", "casos", "ejemplo", "ejemplos",
    "muestra", "muestras", "plantilla", "esquema", "contrato", "contratos", "formato",
    "versionado", "versionados",
    // Gates, ratchets, diagnostics, audits
    "techo", "techos", "suelo", "limite", "limites", "umbral", "margen", "tope", "cuota",
    "presupuesto", "gasto", "coste", "hallazgo", "hallazgos", "fallo", "fallos", "aviso",
    "avisos", "alerta", "alertas", "grave", "graves", "problema", "problemas", "riesgo",
    "riesgos", "peligro", "dano", "rotura", "descuadre", "descuadrados", "anidado",
    "anidamiento", "prueba", "pruebas", "banco", "arnes", "puerta", "frontera", "higiene",
    "limpieza", "salud", "forense", "auditoria", "inspeccion", "revision", "revisiones",
    "diagnostico", "medida", "medidas", "medido", "medicion", "medir", "incertidumbre",
    "proporcion", "diferencia", "intervalo", "cuantiles", "semilla", "dibujo", "dibujos",
    "huerfano", "huerfanos", "huerfanas", "fantasma", "aguja", "pajar", "cerrojo", "candado",
    "espejo", "sombra", "valla", "comilla", "comillas", "guion", "espacio", "espacios",
    "salto", "corte", "marca", "marcas", "marcador", "etiqueta", "etiquetas", "bandera",
    "banderas", "opcion", "opciones", "ajuste", "ajustes", "defecto", "defectos", "fabrica",
    // Language & i18n
    "idioma", "idiomas", "ingles", "espanol", "britanico", "britanicos", "britanismos",
    "traduccion", "traducir", "traducido", "catalogo", "catalogos", "diccionario", "perfil",
    "perfiles", "puntuar", "puntuaciones", "puntos", "fuerte", "fuertes", "debil", "debiles",
    "tecnico", "tecnicos",
    // Domain: MegaDaemon, mobile, network, approvals, fleet
    "movil", "telefono", "dispositivo", "energia", "bateria", "brillo", "pantalla", "boton",
    "botones", "tarjeta", "tarjetas", "tablero", "tablon", "vista", "vistas", "seccion",
    "secciones", "grupo", "grupos", "parte", "partes", "pieza", "piezas", "modulo",
    "modulos", "nucleo", "sistema", "herramienta", "herramientas", "coronel", "nativo",
    "nativizacion", "nativizado", "rescate", "recuperacion", "reparacion", "respaldo",
    "copia", "copias", "copiar", "puerto", "puertos", "enlace", "enlaces", "tunel",
    "servidor", "cliente", "nodo", "nodos", "pares", "flota", "enjambre", "agente", "agentes",
    "tarea", "tareas", "trabajo", "trabajos", "orden", "ordenes", "peticion", "peticiones",
    "solicitud", "respuesta", "respuestas", "mensaje", "mensajes", "evento", "eventos",
    "registro", "registros", "informe", "informes", "resumen", "detalle", "detalles",
    "motivo", "motivos", "razon", "descripcion", "regla", "reglas", "politica", "permiso",
    "permisos", "aprobacion", "aprobaciones", "decidir", "decidido", "usuario", "usuarios",
    "dueno", "propietario", "autor", "sesion", "credencial", "credenciales", "contrasena",
    "secreto", "secretos", "llave", "llaves", "firma", "firmar", "codigo", "fuente",
    "fuentes", "destino", "origen", "origenes", "paso", "pasos", "fase", "fases", "etapa",
    "ciclo", "turno", "ronda", "lote", "tanda", "frente", "objetivo", "objetivos",
    "resultado", "resultados", "entrada", "entradas", "salida", "salidas", "descarga",
    "descargas", "subida", "subidas", "bajada", "bajas", "envio", "recibo", "pedido",
    "pedidas", "pedidos", "carta", "cartas", "traspaso", "puente", "pasarela", "porton",
    "cierre", "apertura", "proceso", "procesos", "hilo", "hilos", "gancho", "ganchos",
    "puntero", "simbolo", "simbolos", "declaracion", "declaraciones", "declarado",
    "declarados", "llamada", "llamadas", "retorno", "parametro", "parametros", "argumento",
    "argumentos", "metodo", "metodos", "funcion", "funciones", "atributo", "atributos",
    "propiedad", "miembro", "elemento", "unidad", "parche", "arreglo", "mejora", "guardia",
    "vigilante", "escudo", "defensa", "protegido", "seguridad", "acceso", "pista", "carril",
    "campana", "avance", "progreso", "deuda", "comentario", "comentarios", "comentado",
    "comentados", "cabecera", "cuerpo", "direccion", "almacen", "consulta", "ejecutor",
    "generador", "instalador", "instalacion", "arranque", "configuracion", "reintento",
    "reintentos", "intento", "intentos", "espera", "tiempo", "fecha", "hora", "ahora",
    "antes", "despues", "pronto", "tarde", "temprano", "siempre", "nunca",
    // Common Spanish adjectives, adverbs, and numbers
    "nuevo", "nueva", "nuevos", "nuevas", "viejo", "vieja", "antiguo", "reciente", "proximo",
    "anterior", "siguiente", "primero", "primera", "segundo", "tercero", "terceros", "cuarto",
    "quinto", "ultimo", "ultima", "inicio", "largo", "corto", "cortos", "ancho", "alto",
    "bajo", "mayor", "menor", "mejor", "peor", "grande", "pequeno", "rapido", "lento",
    "seguro", "inseguro", "valido", "valida", "invalido", "bueno", "buena", "malo", "mala",
    "malos", "falso", "verdad", "cierto", "propio", "ajeno", "nuestro", "nuestra", "externo",
    "interno", "limpio", "limpia", "sucio", "crudo", "cruda", "roto", "rota", "rotos", "sano",
    "sana", "sanos", "vivo", "viva", "vivos", "muerto", "activo", "inactivo", "pendiente",
    "pendientes", "hecho", "listo", "vacio", "vacia", "lleno", "completo", "parcial", "unico",
    "duplicado", "duplicados", "repetido", "repetidos", "igual", "distinto", "distintos",
    "mismo", "misma", "otro", "otra", "otros", "otras", "todos", "todas", "ninguno",
    "ninguna", "alguno", "nada", "nulo", "nula", "viejos", "blanco", "negro", "rojo", "verde",
    "azul", "gris", "amarillo", "claro", "oscuro", "fijo", "volatil", "estable", "abierto",
    "cerrado", "encendido", "apagado", "apagados", "conectado", "montado", "cargado",
    "enviado", "recibido", "guardado", "borrado", "eliminado", "creado", "actualizado",
    "modificado", "cambiado", "migrado", "vendorizado", "izquierda", "derecha", "arriba",
    "abajo", "dentro", "fuera", "encima", "debajo", "cerca", "lejos", "resto", "previo",
    "cero", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve", "diez", "quince",
    "doble", "mitad", "entero", "numero", "numeros", "digito", "cifra", "porcentaje", "tasa",
    "promedio", "mediana", "minimo", "maximo", "suma", "resta", "producto", "cociente",
    "sin", "desde", "hasta", "entre", "hacia", "segun", "tras", "sobre", "contra", "durante",
    "mediante", "quien", "cuando", "donde", "como", "porque", "aunque", "sino", "mas",
    "menos", "muy", "poco", "mucho", "muchos", "cada", "aqui", "alli", "todavia",
    // Common Spanish verbs used in function/method/test names
    "buscar", "busca", "encontrar", "encuentra", "leer", "lee", "leido", "leidos", "lectura",
    "lecturas", "escribir", "escribe", "escritura", "guardar", "guarda", "cargar", "carga",
    "abrir", "abre", "cerrar", "cierra", "crear", "crea", "borrar", "borra", "eliminar",
    "quitar", "quita", "limpiar", "limpia", "comprobar", "comprueba", "verificar", "verifica",
    "validar", "valida", "revisar", "revisa", "auditar", "escanear", "escanea", "analizar",
    "analiza", "procesar", "filtrar", "ordenar", "agrupar", "agrupa", "clasificar",
    "etiquetar", "marcar", "enmascara", "enmascarar", "recortar", "recortado", "truncar",
    "normalizar", "normaliza", "escapar", "escapa", "parsear", "parsea", "formatear",
    "imprimir", "imprime", "mostrar", "ocultar", "oculto", "esconder", "mirar", "observar",
    "vigilar", "escuchar", "hablar", "decir", "dice", "preguntar", "pregunta", "responder",
    "responde", "respondida", "aprobar", "aprobada", "denegar", "denegada", "rechazar",
    "rechazada", "aplazar", "aplazada", "retirar", "retirada", "retiradas", "cancelar",
    "cancelada", "caducar", "caducada", "caducado", "expirar", "expira", "aparcar",
    "levantar", "bajar", "subir", "crecer", "crece", "encoger", "reducir", "aumentar",
    "cambiar", "cambio", "cambios", "actualizar", "actualiza", "renovar", "restaurar",
    "instalar", "compilar", "compila", "construir", "reconstruir", "generar", "genera",
    "regenerar", "extraer", "extrae", "inyectar", "enganchar", "adjuntar", "adjunta",
    "colgar", "colgado", "matar", "mata", "lanzar", "lanza", "ejecutar", "ejecuta", "correr",
    "caminar", "recorrer", "recoge", "recoger", "volcar", "vuelca", "pintar", "pinta",
    "devuelve", "devolver", "llamar", "llama", "invocar", "invoca", "pedir", "pide", "dar",
    "tomar", "poner", "dejar", "sacar", "meter", "mover", "pegar", "cortar", "unir", "une",
    "juntar", "separar", "partir", "saltar", "seguir", "sigue", "volver", "vuelve", "parar",
    "detener", "arrancar", "iniciar", "terminar", "acabar", "empezar", "empieza", "comenzar",
    "continuar", "continua", "repetir", "repite", "probar", "contar", "liberar", "soltar",
    "enviar", "recibir", "proteger", "sincronizar", "reconciliar", "fijar", "anotar",
    "reintentar", "necesita", "puede", "pueden", "debe", "deben", "tiene", "tienen", "esta",
    "estan", "son", "fue", "hace", "hacen", "hacer", "viene", "sobra", "sobran", "falta",
    "faltan", "queda", "quedan", "pasa", "existe", "existen", "contiene", "coincide",
    "depende", "permite", "prohibe", "rechaza", "acepta", "ignora", "omite", "falla",
    "rompe", "funciona", "sirve", "usa", "usar", "usado", "usadas", "visto", "vistos",
    "vistas", "hecha", "hechos", "sabido", "desconocido", "desconocida", "prohibido",
    "prohibidos", "permitido", "permitidos", "esperado", "esperada", "obtenido", "elegido",
    "anadir", "anade", "contiene", "empieza", "termina", "salta", "entra", "sale",
    "inventariar", "evalua", "redacta", "bloquea", "necesitan", "distingue", "rodea",
    "desaparecido", "resucita", "migra", "pide", "quiere", "creado", "decidido",
    "creada", "creados", "guardada", "guardados", "enviada", "enviados", "pedida",
    "perdida", "perdido", "oculta", "ocultos", "vacia", "vacios", "rotas", "vivas",
    "activas", "activos", "inactivos", "inactivas", "registrado", "registrados",
    "no_ingles", "sin_leer", "sin_declarar", "sin_registrar", "sin_decidir", "sin_version",
    "por_defecto", "en_linea", "de_pie",
];

/// Returns `true` if `word` (already lowercase) is an unambiguous Spanish
/// identifier component.
pub fn is_spanish_ident_word(word: &str) -> bool {
    if word.len() < 3 {
        return false;
    }
    if word
        .chars()
        .any(|c| matches!(c, 'á' | 'é' | 'í' | 'ó' | 'ú' | 'ü' | 'ñ'))
    {
        return true;
    }
    SPANISH_IDENT_STEMS.contains(&word)
}

/// Evaluates an identifier name (`snake_case` or `CamelCase`) and returns the
/// matched Spanish component words (empty when the identifier is English or
/// neutral/symbolic).
pub fn spanish_words_in_ident(ident: &str) -> Vec<String> {
    let parts = lang::palabras_ident(ident);
    let mut hits = Vec::new();
    for p in parts {
        if is_spanish_ident_word(&p) && !hits.contains(&p) {
            hits.push(p);
        }
    }
    hits
}

/// Checks whether a Rust source line has a translation-damaged doc comment or
/// attribute marker (outside strings and block comments).
///
/// Returns `Some((kind_label, fixed_line))` when a safe, unambiguous repair
/// exists.
pub fn detect_damaged_rust_doc_line(line: &str) -> Option<(&'static str, String)> {
    let raw = line.trim_end_matches('\r');
    let indent_len = raw.len() - raw.trim_start().len();
    let indent = &raw[..indent_len];
    let trimmed = &raw[indent_len..];

    // Damaged inner doc comment: `// ! ...` or bare `// !`
    if let Some(rest) = trimmed.strip_prefix("// !") {
        if rest.is_empty() || rest.starts_with(' ') {
            return Some(("damaged-inner-doc", format!("{indent}//!{rest}")));
        }
    }

    // Damaged outer doc comment: `// / ...` or bare `// /`
    // Does NOT touch paths like `// /etc/hosts` or `// /api/v2` because those
    // lack whitespace immediately after `/`.
    if let Some(rest) = trimmed.strip_prefix("// /") {
        if rest.is_empty() || rest.starts_with(' ') {
            return Some(("damaged-outer-doc", format!("{indent}///{rest}")));
        }
    }

    // Damaged Rust attribute with stray space between `#` and `[`:
    // `# [cfg(test)]`, `# [must_use]`, `# [inline(never)]`, `# [derive(...)]`,
    // `# [allow(...)]`, `# [deny(...)]`, `# [warn(...)]`, `# [no_mangle]`,
    // `# [repr(...)]`, `# [path = ...]`, `# [doc(...)]`.
    // Deliberately excludes `# [test]` so `tests-vivos` fixtures stay untouched.
    if let Some(after_hash) = trimmed.strip_prefix("# ") {
        let rest = after_hash.trim_start();
        const KNOWN_ATTRS: &[&str] = &[
            "[cfg(",
            "[must_use]",
            "[inline",
            "[derive(",
            "[allow(",
            "[deny(",
            "[warn(",
            "[no_mangle]",
            "[repr(",
            "[path",
            "[doc(",
        ];
        if KNOWN_ATTRS.iter().any(|p| rest.starts_with(p)) {
            return Some(("damaged-attr", format!("{indent}#{rest}")));
        }
    }

    None
}

/// Computes the 1-based line numbers whose leading tokens are inside a
/// multi-line Rust string or block comment (so `fix-docs` never touches
/// string literals or block-comment bodies).
fn lines_starting_in_string_or_block(source: &str) -> BTreeSet<usize> {
    let masked = lex::sin_comentarios(source);
    let mut inside = BTreeSet::new();
    let raw_lines: Vec<&str> = source.split('\n').collect();
    let masked_lines: Vec<&str> = masked.split('\n').collect();
    for (idx, (raw, mask)) in raw_lines.iter().zip(masked_lines.iter()).enumerate() {
        let r = raw.trim_start();
        let m = mask.trim_start();
        // If the raw line starts with `# [` or `// /` or `// !` AND is inside a
        // string/block comment, `masked` turns `# [` into spaces while real `# [`
        // remains `# [` in `masked`! For `// /` and `// !`, verify the line did
        // not start inside an already-open multiline string or block comment by
        // scanning up to line start.
        if r.starts_with("# ") && !m.starts_with("# ") {
            inside.insert(idx + 1);
        }
    }
    // Also mark any line whose first non-space byte is NOT a real comment start
    // because it sits inside a raw/normal string or block comment.
    let comment_lines: BTreeSet<usize> = lex::extract_rust_comments(source)
        .into_iter()
        .filter(|c| matches!(c.kind, CommentKind::Line | CommentKind::OuterDoc | CommentKind::InnerDoc))
        .map(|c| c.line)
        .collect();
    for (idx, raw) in raw_lines.iter().enumerate() {
        let t = raw.trim_start();
        if (t.starts_with("// !") || t.starts_with("// /")) && !comment_lines.contains(&(idx + 1)) {
            inside.insert(idx + 1);
        }
    }
    inside
}

/// Extracts Rust identifier declarations (`fn`, `struct`, `enum`, `trait`,
/// `type`, `const`, `static`, `mod`, `let`, and `fn` parameters/struct fields)
/// with exact 1-based `(line, col, subkind, ident_name)`.
pub fn extract_rust_declarations(source: &str) -> Vec<(usize, usize, &'static str, String)> {
    let masked = lex::sin_comentarios(source);
    let idents = lex::extract_rust_code_idents(source);
    let b = masked.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < idents.len() {
        let cur = &idents[i];
        let decl_kind: Option<&'static str> = match cur.name.as_str() {
            "fn" => Some("fn"),
            "struct" => Some("struct"),
            "enum" => Some("enum"),
            "trait" => Some("trait"),
            "type" => Some("type"),
            "const" => Some("const"),
            "static" => Some("static"),
            "mod" => Some("mod"),
            "let" => Some("var"),
            _ => None,
        };
        if let Some(kind) = decl_kind {
            let mut next_idx = i + 1;
            // Skip `mut` after `let` or `static`, and `fn` after `const` (`const fn`).
            if kind == "const"
                && idents
                    .get(next_idx)
                    .map(|x| x.name.as_str() == "fn")
                    .unwrap_or(false)
            {
                i += 1;
                continue;
            }
            if matches!(kind, "var" | "static")
                && idents
                    .get(next_idx)
                    .map(|x| x.name.as_str() == "mut")
                    .unwrap_or(false)
            {
                next_idx += 1;
            }
            if let Some(target) = idents.get(next_idx) {
                // Verify nothing other than whitespace separates keyword and name.
                let between = &b[cur.end..target.start.min(b.len())];
                if between.iter().all(|c| c.is_ascii_whitespace()) {
                    let subkind = if kind == "fn" {
                        // Distinguish unit tests if `#[test]` precedes closely.
                        let lookback_start = cur.start.saturating_sub(120);
                        let prefix = &masked[lookback_start..cur.start];
                        if prefix.contains("#[test]") || prefix.contains("::test]") {
                            "test"
                        } else {
                            "fn"
                        }
                    } else {
                        kind
                    };
                    out.push((target.line, target.col, subkind, target.name.clone()));
                    i = next_idx + 1;
                    continue;
                }
            }
        }

        // Detect `field: Type` or `param: Type` patterns (excluding `::` and
        // `pub`, `mut`, `ref`, `self`, `Self`, keywords).
        if !is_rust_keyword(&cur.name) {
            let mut k = cur.end;
            while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
                k += 1;
            }
            if b.get(k) == Some(&b':') && b.get(k + 1) != Some(&b':') {
                // Ensure the preceding non-whitespace byte is `,`, `(`, `{`, or
                // start of line (or preceded by `pub`/`mut`), avoiding label `foo: loop`.
                let prev_ws = masked[..cur.start].trim_end();
                let last_byte = prev_ws.as_bytes().last().copied();
                let is_field_or_param = matches!(
                    last_byte,
                    None | Some(b'{') | Some(b',') | Some(b'(') | Some(b'\n')
                ) || prev_ws.ends_with("pub")
                    || prev_ws.ends_with("mut")
                    || prev_ws.ends_with(')');
                if is_field_or_param {
                    out.push((cur.line, cur.col, "field/param", cur.name.clone()));
                }
            }
        }
        i += 1;
    }

    out
}

/// Returns `true` if `s` is a Rust keyword.
fn is_rust_keyword(s: &str) -> bool {
    matches!(
        s,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
    )
}

/// Extracts Python `def` / `class` names with exact 1-based line and col.
fn extract_python_declarations(source: &str) -> Vec<(usize, usize, &'static str, String)> {
    let mut out = Vec::new();
    for (idx, raw) in source.lines().enumerate() {
        let trimmed = raw.trim_start();
        let indent = raw.len() - trimmed.len();
        let (kind, rest) = if let Some(r) = trimmed.strip_prefix("def ") {
            ("fn", r)
        } else if let Some(r) = trimmed.strip_prefix("async def ") {
            ("fn", r)
        } else if let Some(r) = trimmed.strip_prefix("class ") {
            ("class", r)
        } else {
            continue;
        };
        let name: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            let col = indent + (trimmed.len() - rest.len()) + 1;
            out.push((idx + 1, col, kind, name));
        }
    }
    out
}

/// Extracts shell function definitions (`foo() {` or `function foo`) with exact
/// 1-based line and col.
fn extract_shell_declarations(source: &str) -> Vec<(usize, usize, &'static str, String)> {
    let mut out = Vec::new();
    for (idx, raw) in source.lines().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - trimmed.len();
        if let Some(rest) = trimmed.strip_prefix("function ") {
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if !name.is_empty() {
                out.push((idx + 1, indent + 10, "fn", name));
            }
            continue;
        }
        if let Some(pos) = trimmed.find("()") {
            let candidate = trimmed[..pos].trim();
            if !candidate.is_empty()
                && candidate
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                && !candidate.starts_with('-')
            {
                out.push((idx + 1, indent + 1, "fn", candidate.to_string()));
            }
        }
    }
    out
}

/// Loads `crates/gates/cjk-allowlist.txt` relative to `root`.
fn load_cjk_allowlist(root: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(text) = fs::read_to_string(root.join("crates/gates/cjk-allowlist.txt")) else {
        return out;
    };
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(rel) = l.split('|').next().map(str::trim) {
            if !rel.is_empty() {
                out.insert(rel.to_string());
            }
        }
    }
    out
}

/// Group name for a relative file path (matching `md-gates lang`).
fn group_of(rel: &str) -> String {
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["crates", c, ..] => format!("crates/{c}"),
        ["rust-core", "src", m, ..] => format!("rust-core/src/{m}"),
        ["rust-core", ..] => "rust-core".to_string(),
        [top, ..] => (*top).to_string(),
        [] => "(root)".to_string(),
    }
}

/// Truncates a string to at most `max_chars` UTF-8 scalar values.
fn trunc_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// Audits a single file and appends findings to `report`.
pub fn audit_file(
    path: &Path,
    rel: &str,
    cjk_allowlist: &BTreeSet<String>,
    report: &mut AuditReport,
) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() > 4 * 1024 * 1024 {
        return;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    report.files_scanned += 1;

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let allow_cjk = cjk_allowlist.contains(rel);

    // 1) Corrupted text (CJK/mojibake) and British spellings.
    if !allow_cjk {
        for (idx, line) in text.lines().enumerate() {
            if lang::tiene_cjk(line) {
                push_finding(
                    report,
                    AuditFinding {
                        file: rel.to_string(),
                        line: idx + 1,
                        col: 1,
                        kind: FindingKind::Corrupted,
                        subkind: "cjk".to_string(),
                        detail: trunc_chars(line.trim(), 80),
                    },
                );
            } else if lang::tiene_mojibake(line) {
                push_finding(
                    report,
                    AuditFinding {
                        file: rel.to_string(),
                        line: idx + 1,
                        col: 1,
                        kind: FindingKind::Corrupted,
                        subkind: "mojibake".to_string(),
                        detail: trunc_chars(line.trim(), 80),
                    },
                );
            }
        }
        for (line_no, br, us) in lang::britanismos(&text) {
            push_finding(
                report,
                AuditFinding {
                    file: rel.to_string(),
                    line: line_no,
                    col: 1,
                    kind: FindingKind::British,
                    subkind: "british".to_string(),
                    detail: format!("{br} -> {us}"),
                },
            );
        }
    }

    match ext {
        "rs" => {
            // 2a) Rust comments & doc comments.
            for c in lex::extract_rust_comments(&text) {
                if lang::detectar(&c.text) == Idioma::Es {
                    let subkind = match c.kind {
                        CommentKind::OuterDoc
                        | CommentKind::InnerDoc
                        | CommentKind::BlockOuterDoc
                        | CommentKind::BlockInnerDoc => "doc-comment",
                        CommentKind::Line | CommentKind::Block => "comment",
                    };
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line: c.line,
                            col: c.col,
                            kind: FindingKind::Comment,
                            subkind: subkind.to_string(),
                            detail: trunc_chars(&c.text, 90),
                        },
                    );
                }
            }

            // 2b) Rust identifiers (functions, structs, enums, traits, modules,
            // variables, fields, params, tests).
            let mut seen_decl_lines: BTreeSet<(usize, String)> = BTreeSet::new();
            for (line, col, subkind, name) in extract_rust_declarations(&text) {
                let stems = spanish_words_in_ident(&name);
                if !stems.is_empty() && seen_decl_lines.insert((line, name.clone())) {
                    *report.spanish_idents.entry(name.clone()).or_insert(0) += 1;
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line,
                            col,
                            kind: FindingKind::Identifier,
                            subkind: subkind.to_string(),
                            detail: format!("{name} (stems: {})", stems.join(", ")),
                        },
                    );
                }
            }

            // 2c) Spanish prose inside Rust string literals (skipping lang.rs
            // fixtures and test-only lexical wordlists).
            if !allow_cjk {
                for lit in lex::extract_rust_strings(&text) {
                    if lit.text.len() >= 8 && lang::detectar(&lit.text) == Idioma::Es {
                        push_finding(
                            report,
                            AuditFinding {
                                file: rel.to_string(),
                                line: lit.line,
                                col: lit.col,
                                kind: FindingKind::StringLit,
                                subkind: if lit.is_raw { "raw-str" } else { "str" }.to_string(),
                                detail: trunc_chars(lit.text.trim(), 90),
                            },
                        );
                    }
                }
            }

            // 2d) Translation-damaged doc comments and attributes (`// !`, `// /`,
            // `# [cfg(test)]`, etc.).
            let skip_lines = lines_starting_in_string_or_block(&text);
            for (idx, line) in text.split('\n').enumerate() {
                let line_no = idx + 1;
                if skip_lines.contains(&line_no) {
                    continue;
                }
                if let Some((kind_lbl, _)) = detect_damaged_rust_doc_line(line) {
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line: line_no,
                            col: 1,
                            kind: FindingKind::DamagedDoc,
                            subkind: kind_lbl.to_string(),
                            detail: trunc_chars(line.trim(), 90),
                        },
                    );
                }
            }
        }
        "py" => {
            for (line, txt) in lang::comentarios_python(&text) {
                if lang::detectar(&txt) == Idioma::Es {
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line,
                            col: 1,
                            kind: FindingKind::Comment,
                            subkind: "py-comment".to_string(),
                            detail: trunc_chars(&txt, 90),
                        },
                    );
                }
            }
            for (line, col, subkind, name) in extract_python_declarations(&text) {
                let stems = spanish_words_in_ident(&name);
                if !stems.is_empty() {
                    *report.spanish_idents.entry(name.clone()).or_insert(0) += 1;
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line,
                            col,
                            kind: FindingKind::Identifier,
                            subkind: format!("py-{subkind}"),
                            detail: format!("{name} (stems: {})", stems.join(", ")),
                        },
                    );
                }
            }
        }
        "sh" => {
            for (line, txt) in lang::comentarios_shell(&text) {
                if lang::detectar(&txt) == Idioma::Es {
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line,
                            col: 1,
                            kind: FindingKind::Comment,
                            subkind: "sh-comment".to_string(),
                            detail: trunc_chars(&txt, 90),
                        },
                    );
                }
            }
            for (line, col, subkind, name) in extract_shell_declarations(&text) {
                let stems = spanish_words_in_ident(&name);
                if !stems.is_empty() {
                    *report.spanish_idents.entry(name.clone()).or_insert(0) += 1;
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line,
                            col,
                            kind: FindingKind::Identifier,
                            subkind: format!("sh-{subkind}"),
                            detail: format!("{name} (stems: {})", stems.join(", ")),
                        },
                    );
                }
            }
        }
        "md" | "txt" | "rst" | "yml" | "yaml" | "toml" | "html" | "css" | "js" | "ts" => {
            for (idx, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.len() >= 4 && lang::detectar(t) == Idioma::Es {
                    push_finding(
                        report,
                        AuditFinding {
                            file: rel.to_string(),
                            line: idx + 1,
                            col: 1,
                            kind: FindingKind::Doc,
                            subkind: ext.to_string(),
                            detail: trunc_chars(t, 90),
                        },
                    );
                }
            }
        }
        _ => {}
    }
}

fn push_finding(report: &mut AuditReport, f: AuditFinding) {
    *report.by_kind.entry(f.kind).or_insert(0) += 1;
    *report.by_group.entry(group_of(&f.file)).or_insert(0) += 1;
    *report.by_file.entry(f.file.clone()).or_insert(0) += 1;
    report.findings.push(f);
}

/// Runs a full-spectrum American English audit over `target` (a file or
/// directory under `root`).
pub fn audit_tree(root: &Path, target: &Path, kind_filter: Option<FindingKind>) -> AuditReport {
    let opts = WalkOptions {
        extensions: &[
            "rs", "py", "sh", "md", "txt", "rst", "yml", "yaml", "toml", "html", "css", "js", "ts",
        ],
        excluded_dirs: AUDIT_EXCLUDED_DIRS,
        excluded_prefixes: AUDIT_EXCLUDED_PREFIXES,
        include_hidden_workflows: true,
        include_gitignore_file: false,
        respect_git: true,
    };
    let files = walk::discover_files(target, &opts);
    let cjk_allowlist = load_cjk_allowlist(root);
    let mut report = AuditReport::default();

    for f in &files {
        let rel = f
            .strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        audit_file(f, &rel, &cjk_allowlist, &mut report);
    }

    if let Some(wanted) = kind_filter {
        report.findings.retain(|f| f.kind == wanted);
        report.by_kind.clear();
        report.by_group.clear();
        report.by_file.clear();
        for f in &report.findings {
            *report.by_kind.entry(f.kind).or_insert(0) += 1;
            *report.by_group.entry(group_of(&f.file)).or_insert(0) += 1;
            *report.by_file.entry(f.file.clone()).or_insert(0) += 1;
        }
    }

    report
}

/// JSON string escaping helper (zero dependencies).
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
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
    out.push('"');
    out
}

/// Formats an [`AuditReport`] as JSON.
pub fn report_to_json(report: &AuditReport, include_findings: bool) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"files_scanned\": {},\n", report.files_scanned));
    out.push_str(&format!("  \"total_findings\": {},\n", report.findings.len()));
    out.push_str("  \"by_kind\": {");
    for (idx, k) in FindingKind::ALL.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        let n = report.by_kind.get(k).copied().unwrap_or(0);
        out.push_str(&format!("\"{}\": {}", k.as_str(), n));
    }
    out.push_str("},\n");

    let mut groups: Vec<(&String, &usize)> = report.by_group.iter().collect();
    groups.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    out.push_str("  \"top_groups\": [");
    for (idx, (g, n)) in groups.iter().take(25).enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!(
            "{{\"group\": {}, \"count\": {}}}",
            json_escape(g),
            n
        ));
    }
    out.push_str("],\n");

    let mut files: Vec<(&String, &usize)> = report.by_file.iter().collect();
    files.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    out.push_str("  \"top_files\": [");
    for (idx, (f, n)) in files.iter().take(25).enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!(
            "{{\"file\": {}, \"count\": {}}}",
            json_escape(f),
            n
        ));
    }
    out.push_str("]");

    if include_findings {
        out.push_str(",\n  \"findings\": [\n");
        for (idx, f) in report.findings.iter().enumerate() {
            let comma = if idx + 1 == report.findings.len() {
                ""
            } else {
                ","
            };
            out.push_str(&format!(
                "    {{\"file\": {}, \"line\": {}, \"col\": {}, \"kind\": {}, \"subkind\": {}, \"detail\": {}}}{comma}\n",
                json_escape(&f.file),
                f.line,
                f.col,
                json_escape(f.kind.as_str()),
                json_escape(&f.subkind),
                json_escape(&f.detail),
            ));
        }
        out.push_str("  ]\n");
    } else {
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

/// Reads a `category|ceiling` ratchet file.
pub fn load_ratchet_ceilings(path: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return out;
    };
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut parts = l.split('|');
        let Some(k) = parts.next().map(str::trim) else {
            continue;
        };
        let Some(v) = parts.next().and_then(|s| s.trim().parse::<usize>().ok()) else {
            continue;
        };
        out.insert(k.to_string(), v);
    }
    out
}

/// Checks current category counts against a ratchet ceiling file, returning
/// `(regressions, lowerable)` where each entry is `(category, ceiling, actual)`.
pub fn check_ratchet(
    report: &AuditReport,
    ceilings: &BTreeMap<String, usize>,
) -> (Vec<(String, usize, usize)>, Vec<(String, usize, usize)>) {
    let mut regressions = Vec::new();
    let mut lowerable = Vec::new();
    for (cat, &ceil) in ceilings {
        let actual = if cat == "total" {
            report.findings.len()
        } else {
            FindingKind::ALL
                .iter()
                .find(|k| k.as_str() == cat.as_str())
                .and_then(|k| report.by_kind.get(k).copied())
                .unwrap_or(0)
        };
        if actual > ceil {
            regressions.push((cat.clone(), ceil, actual));
        } else if actual < ceil {
            lowerable.push((cat.clone(), ceil, actual));
        }
    }
    (regressions, lowerable)
}

/// Monotonically writes or lowers a ratchet ceiling file (NEVER raises any
/// existing ceiling).
pub fn write_or_lower_ceiling(path: &Path, report: &AuditReport) -> Result<Vec<String>, String> {
    let existing = load_ratchet_ceilings(path);
    let mut next: BTreeMap<String, usize> = BTreeMap::new();
    let mut notes = Vec::new();

    for k in FindingKind::ALL {
        let key = k.as_str().to_string();
        let actual = report.by_kind.get(&k).copied().unwrap_or(0);
        match existing.get(&key).copied() {
            Some(prev) if actual > prev => {
                return Err(format!(
                    "refusing to raise ceiling for {key}: current {actual} > ceiling {prev}"
                ));
            }
            Some(prev) if actual < prev => {
                notes.push(format!("{key}: {prev} -> {actual}"));
                next.insert(key, actual);
            }
            Some(prev) => {
                next.insert(key, prev);
            }
            None => {
                notes.push(format!("{key}: (new baseline) {actual}"));
                next.insert(key, actual);
            }
        }
    }

    let mut content = String::from(
        "# American English progressive-reduction ceilings (md-gates audit-en).\n\
         # Format: category|ceiling  (monotonically non-increasing).\n",
    );
    for (k, v) in &next {
        content.push_str(&format!("{k}|{v}\n"));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(notes)
}

/// CLI entrypoint: `md-gates audit-en [OPTIONS]`.
pub fn cmd_audit(args: &[String], root: &Path) -> ExitCode {
    let mut target = root.to_path_buf();
    let mut kind_filter: Option<FindingKind> = None;
    let mut json = false;
    let mut list_all = false;
    let mut top_n = 20usize;
    let mut ratchet_file: Option<PathBuf> = None;
    let mut lower_file: Option<PathBuf> = None;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--list" | "--all" => list_all = true,
            "--path" | "--crate" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    let pb = PathBuf::from(p);
                    target = if pb.is_absolute() { pb } else { root.join(pb) };
                }
            }
            "--top" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse::<usize>().ok()) {
                    top_n = v;
                }
            }
            "--kind" => {
                i += 1;
                let Some(k) = args.get(i).map(String::as_str) else {
                    eprintln!("--kind requires a value");
                    return ExitCode::from(2);
                };
                kind_filter = match k {
                    "all" => None,
                    "comments" => Some(FindingKind::Comment),
                    "idents" | "identifiers" => Some(FindingKind::Identifier),
                    "strings" => Some(FindingKind::StringLit),
                    "docs" => Some(FindingKind::Doc),
                    "british" => Some(FindingKind::British),
                    "corrupted" => Some(FindingKind::Corrupted),
                    "damaged-docs" | "damaged_docs" => Some(FindingKind::DamagedDoc),
                    other => {
                        eprintln!("unknown --kind: {other}");
                        return ExitCode::from(2);
                    }
                };
            }
            "--ratchet" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    let pb = PathBuf::from(p);
                    ratchet_file = Some(if pb.is_absolute() { pb } else { root.join(pb) });
                }
            }
            "--lower-ceiling" | "--write-baseline" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    let pb = PathBuf::from(p);
                    lower_file = Some(if pb.is_absolute() { pb } else { root.join(pb) });
                }
            }
            "-h" | "--help" => {
                println!(
                    "md-gates audit-en [--path <dir|file>] [--crate <dir>] [--kind <all|comments|idents|strings|docs|british|corrupted|damaged-docs>] [--top N] [--list] [--json] [--ratchet <file>] [--lower-ceiling <file>]"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown option: {other}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let report = audit_tree(root, &target, kind_filter);

    if let Some(ref lf) = lower_file {
        match write_or_lower_ceiling(lf, &report) {
            Ok(notes) => {
                println!("audit-en ceiling updated: {}", lf.display());
                for note in notes {
                    println!("  {note}");
                }
            }
            Err(e) => {
                eprintln!("::error::audit-en: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if json {
        print!("{}", report_to_json(&report, list_all));
    } else {
        println!(
            "audit-en: {} findings across {} scanned files",
            report.findings.len(),
            report.files_scanned
        );
        println!("  category       count");
        for k in FindingKind::ALL {
            let n = report.by_kind.get(&k).copied().unwrap_or(0);
            println!("  {:<14} {:>7}", k.as_str(), n);
        }
        if !report.by_group.is_empty() {
            println!("\nTop groups to translate next:");
            let mut groups: Vec<(&String, &usize)> = report.by_group.iter().collect();
            groups.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (g, n) in groups.iter().take(top_n) {
                println!("  {:<36} {:>6}", g, n);
            }
        }
        if !report.by_file.is_empty() {
            println!("\nTop files to translate next:");
            let mut files: Vec<(&String, &usize)> = report.by_file.iter().collect();
            files.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (f, n) in files.iter().take(top_n) {
                println!("  {:<54} {:>6}", f, n);
            }
        }
        if !report.spanish_idents.is_empty() && !list_all {
            println!("\nTop Spanish identifiers (declarations):");
            let mut idents: Vec<(&String, &usize)> = report.spanish_idents.iter().collect();
            idents.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (name, n) in idents.iter().take(top_n) {
                println!("  {:<36} {:>6}", name, n);
            }
        }
        if list_all {
            println!("\nDetailed findings:");
            for f in &report.findings {
                println!(
                    "{}:{}:{} [{} / {}] {}",
                    f.file,
                    f.line,
                    f.col,
                    f.kind.as_str(),
                    f.subkind,
                    f.detail
                );
            }
        }
    }

    if let Some(ref rf) = ratchet_file {
        let ceilings = load_ratchet_ceilings(rf);
        let (regressions, lowerable) = check_ratchet(&report, &ceilings);
        for (cat, ceil, actual) in &regressions {
            println!(
                "::error::audit-en ratchet broken: {cat} has {actual} > ceiling {ceil}"
            );
        }
        for (cat, ceil, actual) in &lowerable {
            println!(
                "::warning::audit-en: {cat} dropped {ceil} -> {actual} (run --lower-ceiling {})",
                rf.display()
            );
        }
        if !regressions.is_empty() {
            return ExitCode::from(1);
        }
    }

    ExitCode::SUCCESS
}

// ---------------------------------------------------------------------------
// INTEGRATED TOOL 2: SAFE RUST IDENTIFIER RENAME PLANNER & APPLIER
// ---------------------------------------------------------------------------

/// A single cross-reference hit produced by [`plan_rename`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameHit {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub start: usize,
    pub end: usize,
    pub in_comment: bool,
}

/// Complete cross-reference plan for renaming `old_ident` -> `new_ident`.
#[derive(Debug, Default)]
pub struct RenamePlan {
    pub old_ident: String,
    pub new_ident: String,
    pub code_hits: Vec<RenameHit>,
    pub comment_hits: Vec<RenameHit>,
    /// Files where `new_ident` already appears as a code identifier.
    pub collisions: BTreeSet<String>,
}

/// Validates that `s` is a valid, non-keyword ASCII Rust identifier.
pub fn is_valid_rust_ident(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || is_rust_keyword(s) {
        return false;
    }
    if !(b[0].is_ascii_alphabetic() || b[0] == b'_') {
        return false;
    }
    b.iter().all(|&c| lex::es_palabra(c))
}

/// Scans Rust files under `target` for every exact code occurrence (and comment
/// mention) of `old_ident`, checking for collisions with `new_ident`.
pub fn plan_rename(root: &Path, target: &Path, old_ident: &str, new_ident: &str) -> RenamePlan {
    let opts = WalkOptions {
        extensions: &["rs"],
        excluded_dirs: &["target", "target-test", ".git", "artifacts", "vendor"],
        ..WalkOptions::default()
    };
    let files = walk::discover_files(target, &opts);
    let mut plan = RenamePlan {
        old_ident: old_ident.to_string(),
        new_ident: new_ident.to_string(),
        ..RenamePlan::default()
    };

    for f in files {
        let Ok(src) = fs::read_to_string(&f) else {
            continue;
        };
        let rel = f
            .strip_prefix(root)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");

        let idents = lex::extract_rust_code_idents(&src);
        let mut file_has_old = false;
        let mut file_has_new = false;
        for id in idents {
            if id.name == old_ident {
                file_has_old = true;
                plan.code_hits.push(RenameHit {
                    file: rel.clone(),
                    line: id.line,
                    col: id.col,
                    start: id.start,
                    end: id.end,
                    in_comment: false,
                });
            } else if id.name == new_ident {
                file_has_new = true;
            }
        }
        if file_has_old && file_has_new {
            plan.collisions.insert(rel.clone());
        }

        // Also locate whole-word mentions inside comments so doc references
        // stay in sync.
        for c in lex::extract_rust_comments(&src) {
            if lex::cuenta_palabra(&c.text, old_ident) > 0 {
                plan.comment_hits.push(RenameHit {
                    file: rel.clone(),
                    line: c.line,
                    col: c.col,
                    start: 0,
                    end: 0,
                    in_comment: true,
                });
            }
        }
    }

    plan
}

/// Applies code identifier replacements from `plan` in exact reverse byte order
/// (preserving every string literal and comment untouched unless
/// `include_comments` is `true`), returning the list of modified files.
pub fn apply_rename_plan(
    root: &Path,
    plan: &RenamePlan,
    include_comments: bool,
) -> Result<Vec<PathBuf>, String> {
    let mut by_file: BTreeMap<&str, Vec<&RenameHit>> = BTreeMap::new();
    for hit in &plan.code_hits {
        by_file.entry(hit.file.as_str()).or_default().push(hit);
    }

    let mut modified = Vec::new();
    for (rel, mut hits) in by_file {
        let full = root.join(rel);
        let original =
            fs::read_to_string(&full).map_err(|e| format!("read {}: {e}", full.display()))?;
        let mut updated = original.clone();

        // Replace from highest byte offset downward so earlier offsets stay valid.
        hits.sort_by(|a, b| b.start.cmp(&a.start));
        for h in hits {
            if updated.get(h.start..h.end) == Some(plan.old_ident.as_str()) {
                updated.replace_range(h.start..h.end, &plan.new_ident);
            }
        }

        if include_comments {
            updated = replace_word_in_rust_comments(&updated, &plan.old_ident, &plan.new_ident);
        }

        if lex::balance_llaves(&updated) != lex::balance_llaves(&original) {
            return Err(format!(
                "refusing to write {}: brace balance changed after rename",
                full.display()
            ));
        }
        if updated != original {
            fs::write(&full, &updated).map_err(|e| format!("write {}: {e}", full.display()))?;
            modified.push(full);
        }
    }

    Ok(modified)
}

/// Replaces whole-word occurrences of `old_ident` inside line comments only
/// (leaves code and strings untouched).
fn replace_word_in_rust_comments(source: &str, old_ident: &str, new_ident: &str) -> String {
    let masked = lex::sin_comentarios(source);
    let mut out = String::with_capacity(source.len());
    let raw_lines: Vec<&str> = source.split('\n').collect();
    let masked_lines: Vec<&str> = masked.split('\n').collect();

    for (idx, (raw, mask)) in raw_lines.iter().zip(masked_lines.iter()).enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        // Find where a real `//` comment begins on this line: the first `//`
        // whose bytes were blanked to spaces in `masked`.
        let mut comment_pos = None;
        let rb = raw.as_bytes();
        let mb = mask.as_bytes();
        let mut j = 0usize;
        while j + 1 < rb.len() && j + 1 < mb.len() {
            if rb[j] == b'/' && rb[j + 1] == b'/' && mb[j] == b' ' && mb[j + 1] == b' ' {
                comment_pos = Some(j);
                break;
            }
            j += 1;
        }
        match comment_pos {
            Some(pos) => {
                out.push_str(&raw[..pos]);
                out.push_str(&replace_whole_word(&raw[pos..], old_ident, new_ident));
            }
            None => out.push_str(raw),
        }
    }
    out
}

/// Replaces whole-word ASCII identifier matches in `text`.
fn replace_whole_word(text: &str, old: &str, new: &str) -> String {
    let ends = lex::posiciones_palabra(text, old);
    if ends.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for end in ends {
        let start = end - old.len();
        out.push_str(&text[last..start]);
        out.push_str(new);
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

/// CLI entrypoint: `md-gates rename-plan <old> <new> [OPTIONS]`.
pub fn cmd_rename_plan(args: &[String], root: &Path) -> ExitCode {
    let mut positional: Vec<String> = Vec::new();
    let mut target = root.to_path_buf();
    let mut json = false;
    let mut apply = false;
    let mut include_comments = false;
    let mut verify = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--apply" => apply = true,
            "--include-comments" => include_comments = true,
            "--verify" => verify = true,
            "--path" | "--crate" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    let pb = PathBuf::from(p);
                    target = if pb.is_absolute() { pb } else { root.join(pb) };
                }
            }
            "-h" | "--help" => {
                println!(
                    "md-gates rename-plan <old_ident> <new_ident> [--path <dir|file>] [--json] [--apply] [--include-comments] [--verify]"
                );
                return ExitCode::SUCCESS;
            }
            other if other.starts_with("--") => {
                eprintln!("unknown option: {other}");
                return ExitCode::from(2);
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }

    if positional.len() != 2 {
        eprintln!("usage: md-gates rename-plan <old_ident> <new_ident> [--path <dir>] [--apply] [--include-comments] [--verify] [--json]");
        return ExitCode::from(2);
    }
    let old_ident = &positional[0];
    let new_ident = &positional[1];
    if !is_valid_rust_ident(old_ident) || !is_valid_rust_ident(new_ident) {
        eprintln!("both <old_ident> and <new_ident> must be valid non-keyword Rust identifiers");
        return ExitCode::from(2);
    }

    let plan = plan_rename(root, &target, old_ident, new_ident);

    if json {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!("  \"old\": {},\n", json_escape(&plan.old_ident)));
        out.push_str(&format!("  \"new\": {},\n", json_escape(&plan.new_ident)));
        out.push_str(&format!("  \"code_hits\": {},\n", plan.code_hits.len()));
        out.push_str(&format!(
            "  \"comment_hits\": {},\n",
            plan.comment_hits.len()
        ));
        out.push_str("  \"collisions\": [");
        for (idx, c) in plan.collisions.iter().enumerate() {
            if idx > 0 {
                out.push_str(", ");
            }
            out.push_str(&json_escape(c));
        }
        out.push_str("],\n  \"locations\": [\n");
        for (idx, h) in plan.code_hits.iter().enumerate() {
            let comma = if idx + 1 == plan.code_hits.len() {
                ""
            } else {
                ","
            };
            out.push_str(&format!(
                "    {{\"file\": {}, \"line\": {}, \"col\": {}}}{comma}\n",
                json_escape(&h.file),
                h.line,
                h.col
            ));
        }
        out.push_str("  ]\n}\n");
        print!("{out}");
    } else {
        println!(
            "rename-plan: `{}` -> `{}` ({} code hit(s), {} comment mention(s), {} potential collision file(s))",
            plan.old_ident,
            plan.new_ident,
            plan.code_hits.len(),
            plan.comment_hits.len(),
            plan.collisions.len()
        );
        for c in &plan.collisions {
            println!("  WARNING: `{}` already exists in {}", plan.new_ident, c);
        }
        for h in &plan.code_hits {
            println!("  {}:{}:{}  [code]", h.file, h.line, h.col);
        }
        for h in &plan.comment_hits {
            println!("  {}:{}:{}  [comment]", h.file, h.line, h.col);
        }
    }

    if apply {
        if !plan.collisions.is_empty() {
            eprintln!(
                "::error::refusing --apply due to {} collision file(s) already defining `{}`",
                plan.collisions.len(),
                plan.new_ident
            );
            return ExitCode::from(1);
        }
        let modified = match apply_rename_plan(root, &plan, include_comments) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("::error::rename-plan --apply failed: {e}");
                return ExitCode::from(1);
            }
        };
        println!("applied rename to {} file(s)", modified.len());

        if verify {
            for f in &modified {
                let out = Command::new("rustfmt")
                    .args(["--edition", "2021", "--emit", "stdout", "--quiet"])
                    .arg(f)
                    .output();
                match out {
                    Ok(o) if o.status.success() => {}
                    Ok(o) => {
                        eprintln!(
                            "::error file={}::syntax check failed after rename:\n{}",
                            f.display(),
                            String::from_utf8_lossy(&o.stderr)
                        );
                        return ExitCode::from(1);
                    }
                    Err(e) => {
                        eprintln!("::warning::rustfmt unavailable for --verify: {e}");
                    }
                }
            }
            println!("verified {} modified file(s) with rustfmt", modified.len());
        }
    }

    ExitCode::SUCCESS
}

// ---------------------------------------------------------------------------
// INTEGRATED TOOL 3: DAMAGED DOC-COMMENT & ATTRIBUTE FIXER
// ---------------------------------------------------------------------------

/// Scans (and optionally repairs) translation-damaged Rust doc comments
/// (`// ! `, `// / `) and attributes (`# [cfg(test)]`, `# [must_use]`, ...).
pub fn scan_or_fix_docs(
    root: &Path,
    target: &Path,
    apply: bool,
) -> Result<Vec<(String, usize, &'static str)>, String> {
    let opts = WalkOptions {
        extensions: &["rs"],
        excluded_dirs: &["target", "target-test", ".git", "artifacts", "vendor"],
        ..WalkOptions::default()
    };
    let files = walk::discover_files(target, &opts);
    let mut findings = Vec::new();

    for f in files {
        let Ok(src) = fs::read_to_string(&f) else {
            continue;
        };
        let rel = f
            .strip_prefix(root)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");
        let skip = lines_starting_in_string_or_block(&src);
        let mut changed = false;
        let mut rebuilt = Vec::new();

        for (idx, line) in src.split('\n').enumerate() {
            let line_no = idx + 1;
            let had_cr = line.ends_with('\r');
            if !skip.contains(&line_no) {
                if let Some((kind_lbl, mut fixed)) = detect_damaged_rust_doc_line(line) {
                    findings.push((rel.clone(), line_no, kind_lbl));
                    if had_cr {
                        fixed.push('\r');
                    }
                    rebuilt.push(fixed);
                    changed = true;
                    continue;
                }
            }
            rebuilt.push(line.to_string());
        }

        if apply && changed {
            let updated = rebuilt.join("\n");
            if lex::balance_llaves(&updated) != lex::balance_llaves(&src) {
                return Err(format!(
                    "refusing to write {}: brace balance changed",
                    f.display()
                ));
            }
            fs::write(&f, updated).map_err(|e| format!("write {}: {e}", f.display()))?;
        }
    }

    Ok(findings)
}

/// CLI entrypoint: `md-gates fix-docs [--path <dir|file>] [--apply] [--json]`.
pub fn cmd_fix_docs(args: &[String], root: &Path) -> ExitCode {
    let mut target = root.to_path_buf();
    let mut apply = false;
    let mut json = false;
    let mut i = 0usize;

    while i < args.len() {
        match args[i].as_str() {
            "--apply" => apply = true,
            "--json" => json = true,
            "--path" | "--crate" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    let pb = PathBuf::from(p);
                    target = if pb.is_absolute() { pb } else { root.join(pb) };
                }
            }
            "-h" | "--help" => {
                println!("md-gates fix-docs [--path <dir|file>] [--apply] [--json]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown option: {other}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let findings = match scan_or_fix_docs(root, &target, apply) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("::error::fix-docs: {e}");
            return ExitCode::from(1);
        }
    };

    if json {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!("  \"applied\": {},\n", apply));
        out.push_str(&format!("  \"count\": {},\n", findings.len()));
        out.push_str("  \"items\": [\n");
        for (idx, (file, line, kind)) in findings.iter().enumerate() {
            let comma = if idx + 1 == findings.len() { "" } else { "," };
            out.push_str(&format!(
                "    {{\"file\": {}, \"line\": {}, \"kind\": {}}}{comma}\n",
                json_escape(file),
                line,
                json_escape(kind)
            ));
        }
        out.push_str("  ]\n}\n");
        print!("{out}");
    } else {
        let verb = if apply { "fixed" } else { "found" };
        println!("fix-docs: {verb} {} damaged doc/attribute line(s)", findings.len());
        for (file, line, kind) in findings.iter().take(60) {
            println!("  {file}:{line} [{kind}]");
        }
        if findings.len() > 60 {
            println!("  ... and {} more", findings.len() - 60);
        }
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_spanish_identifiers_without_false_positives_on_english() {
        assert!(!spanish_words_in_ident("leer_fichero_movil").is_empty());
        assert!(!spanish_words_in_ident("EstadoAprobacion").is_empty());
        assert!(!spanish_words_in_ident("PuertaDePlanes").is_empty());
        assert!(!spanish_words_in_ident("cuenta_bloques_unsafe").is_empty());

        for english in [
            "read_config_file",
            "HttpClient",
            "retry_count",
            "error_code",
            "actual_value",
            "final_status",
            "local_plan",
            "red_color",
            "todo_item",
            "parse_header",
            "format_output",
            "decision_engine",
            "base_dir",
            "socket_addr",
        ] {
            assert!(
                spanish_words_in_ident(english).is_empty(),
                "false positive on English identifier `{english}`: {:?}",
                spanish_words_in_ident(english)
            );
        }
    }

    #[test]
    fn extracts_spanish_declarations_with_exact_lines() {
        let src = "\
/// English doc.
pub struct EstadoAprobacion {
    pub fichero: String,
    pub count: usize,
}

pub fn guardar_datos(ruta: &str) {
    let salida = ruta;
    let _ = salida;
}
";
        let decls = extract_rust_declarations(src);
        let names: Vec<(&str, usize, &str)> = decls
            .iter()
            .map(|(l, _, k, n)| (n.as_str(), *l, *k))
            .collect();
        assert!(names.contains(&("EstadoAprobacion", 2, "struct")), "{names:?}");
        assert!(names.contains(&("fichero", 3, "field/param")), "{names:?}");
        assert!(names.contains(&("guardar_datos", 7, "fn")), "{names:?}");
        assert!(names.contains(&("ruta", 7, "field/param")), "{names:?}");
        assert!(names.contains(&("salida", 8, "var")), "{names:?}");
    }

    #[test]
    fn detects_and_repairs_damaged_doc_lines_without_touching_paths() {
        assert_eq!(
            detect_damaged_rust_doc_line("// ! Module header"),
            Some(("damaged-inner-doc", "//! Module header".to_string()))
        );
        assert_eq!(
            detect_damaged_rust_doc_line("    // / Item doc"),
            Some(("damaged-outer-doc", "    /// Item doc".to_string()))
        );
        assert_eq!(
            detect_damaged_rust_doc_line("# [cfg(test)]"),
            Some(("damaged-attr", "#[cfg(test)]".to_string()))
        );
        // Real Unix paths and `# [test]` test-damage fixtures are preserved.
        assert_eq!(detect_damaged_rust_doc_line("// /etc/hosts"), None);
        assert_eq!(detect_damaged_rust_doc_line("// !important"), None);
        assert_eq!(detect_damaged_rust_doc_line("# [test]"), None);
    }

    #[test]
    fn rename_plan_and_apply_preserve_strings_and_detect_collisions() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "md-gates-rename-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.rs");
        fs::write(
            &file,
            "// calls guardar_archivo once\nfn guardar_archivo() -> &'static str {\n    \"guardar_archivo\"\n}\nfn main() { let _ = guardar_archivo(); }\n",
        )
        .unwrap();

        let plan = plan_rename(&dir, &dir, "guardar_archivo", "save_file");
        assert_eq!(plan.code_hits.len(), 2);
        assert_eq!(plan.comment_hits.len(), 1);
        assert!(plan.collisions.is_empty());

        let modified = apply_rename_plan(&dir, &plan, true).unwrap();
        assert_eq!(modified.len(), 1);
        let after = fs::read_to_string(&file).unwrap();
        assert!(after.contains("// calls save_file once"), "{after}");
        assert!(after.contains("fn save_file()"), "{after}");
        assert!(after.contains("\"guardar_archivo\""), "{after}");
        assert!(after.contains("let _ = save_file();"), "{after}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ratchet_refuses_ceiling_increase_and_allows_monotonic_decrease() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let ceiling_path = std::env::temp_dir().join(format!(
            "md-gates-ratchet-{}-{nanos}.txt",
            std::process::id()
        ));

        let mut rep1 = AuditReport::default();
        rep1.by_kind.insert(FindingKind::Comment, 10);
        rep1.by_kind.insert(FindingKind::Identifier, 20);
        write_or_lower_ceiling(&ceiling_path, &rep1).unwrap();

        let mut rep_worse = AuditReport::default();
        rep_worse.by_kind.insert(FindingKind::Comment, 12);
        rep_worse.by_kind.insert(FindingKind::Identifier, 20);
        assert!(write_or_lower_ceiling(&ceiling_path, &rep_worse).is_err());

        let mut rep_better = AuditReport::default();
        rep_better.by_kind.insert(FindingKind::Comment, 7);
        rep_better.by_kind.insert(FindingKind::Identifier, 15);
        let notes = write_or_lower_ceiling(&ceiling_path, &rep_better).unwrap();
        assert!(notes.iter().any(|n| n.contains("comments: 10 -> 7")));
        assert!(notes.iter().any(|n| n.contains("idents: 20 -> 15")));

        let _ = fs::remove_file(&ceiling_path);
    }
}
