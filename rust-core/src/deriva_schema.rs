//! Guarda del esquema de la base de datos: deriva y huella clavada.
//!
//! POR QUE EXISTE ESTE MODULO:
//!
//! El esquema de un almacen no es un fichero: es el resultado de una cadena
//! de migraciones, y cada modulo del daemon anade sus tablas. El fallo
//! clasico es que **una migracion se olvide de un paso**: el codigo nuevo
//! espera una columna que las bases de datos viejas no tienen, y el error
//! sale dos semanas despues, en una ruta que nadie probo ("column not
//! found"), en vez de en el arranque.
//!
//! LA IDEA 1: LA RESPUESTA ES "CORRE LAS MIGRACIONES EN UNA BASE DE DATOS
//! NUEVA", NO "ANOTA EL ESQUEMA A MANO".
//!
//! El upstream no guarda una lista del esquema: monta una base de datos
//! vacia en memoria, le corre las mismas migraciones y toma su catalogo como
//! **respuesta correcta**. Asi, cualquier objeto nuevo que cree cualquier
//! modulo queda cubierto sin que nadie tenga que registrarlo.
//!
//! LA IDEA 2: UNA HUELLA CLAVADA. EL ESQUEMA CAMBIA, LA VERSION TAMBIEN.
//!
//! El esquema tiene una huella (un hash de su forma). Esa huella se clava en
//! el historico de versiones del esquema. Si el esquema cambia y la version
//! no sube, el daemon esta abriendo una base de datos que no entiende: el
//! binario viejo decide "esta version la conozco" por numero de version y
//! abre una base con otro esquema. La comprobacion del historico obliga a
//! que la version suba, y obliga tambien a que el historico no se edite a
//! posteriori (las lineas viejas se quedan como estaban).
//!
//! LA IDEA 3: LAS TABLAS SE COMPARAN POR COLUMNAS, NO POR EL TEXTO.
//!
//! `ALTER TABLE ADD COLUMN` reescribe el texto de creacion que el motor
//! guarda, asi que una base ya actualizada tiene un texto distinto de una
//! recien creada **aunque sean equivalentes**. Comparar el texto entero
//! daria falso positivo en cada base actualizada. Por eso las tablas se
//! comparan por columnas (nombre, tipo, NOT NULL, valor por defecto, orden
//! de clave primaria); los indices, los triggers y las vistas si se comparan
//! por su texto normalizado.
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 2): `Eden-Sun/agents-manager`,
//! `crates/am-base/src/db/schema_guard.rs` (`check_drift_with`,
//! `constraint_defs`, `normalize_sql`, `fingerprint`, `check_pinned`).
//! DESTINO: `rust-core/src/deriva_schema.rs` (pieza nueva propia; este modulo
//! NO edita `store_manager.rs`, que es compartido).
//!
//! CONVENCIONES DEL DAEMON: nombres y documentacion en español, sin
//! `panic!` en la biblioteca, y test propio en el fichero.

/// Definicion de una columna, como la devuelve el catalogo del motor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinicionColumna {
    /// Nombre de la columna.
    pub nombre: String,
    /// Tipo declarado.
    pub tipo: String,
    /// `true` si es `NOT NULL`.
    pub no_nulo: bool,
    /// Valor por defecto, tal cual lo declara el motor.
    pub valor_por_defecto: Option<String>,
    /// Posicion dentro de la clave primaria (0 = no es clave).
    pub orden_clave: i64,
}

/// Un objeto del esquema creado por el programa (tabla, indice, trigger o vista).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjetoEsquema {
    /// Clase del objeto: `table`, `index`, `trigger` o `view`.
    pub clase: String,
    /// Nombre del objeto.
    pub nombre: String,
    /// Tabla a la que pertenece (para los objetos que cuelgan de una).
    pub tabla: String,
    /// Texto de creacion, ya normalizado.
    pub sql: String,
    /// Columnas de la tabla (vacio para los demas objetos).
    pub columnas: Vec<String>,
    /// Definicion de cada columna (vacio para los demas objetos).
    pub definiciones: Vec<DefinicionColumna>,
}

/// Lista las diferencias entre el esquema esperado y el real.
///
/// Devuelve una linea por problema, en castellano, lista para mostrar.
/// Los objetos que sobran (restos de funciones retiradas) **no** se
/// consideran deriva: sobrar no rompe, faltar si.
#[must_use]
pub fn deriva(esperado: &[ObjetoEsquema], actual: &[ObjetoEsquema]) -> Vec<String> {
    let mut problemas: Vec<String> = Vec::new();
    for objeto in esperado {
        let encontrado = actual
            .iter()
            .find(|o| o.clase == objeto.clase && o.nombre == objeto.nombre);
        let Some(real) = encontrado else {
            problemas.push(format!(
                "el programa crea {} {} y esta base de datos no lo tiene: `{}`",
                objeto.clase, objeto.nombre, objeto.sql
            ));
            continue;
        };
        if objeto.clase == "table" {
            problemas.extend(comparar_tabla(objeto, real));
        } else if objeto.sql != real.sql {
            problemas.push(format!(
                "{} {} esta definido de otra manera: el programa dice `{}` y la base de datos `{}`",
                objeto.clase, objeto.nombre, objeto.sql, real.sql
            ));
        }
    }
    problemas
}

/// Compara dos tablas por columnas y definiciones.
fn comparar_tabla(esperado: &ObjetoEsquema, real: &ObjetoEsquema) -> Vec<String> {
    let mut problemas: Vec<String> = Vec::new();
    for columna in &esperado.columnas {
        if !real
            .columnas
            .iter()
            .any(|c| c.eq_ignore_ascii_case(columna))
        {
            problemas.push(format!(
                "a la tabla {} le falta la columna {columna}",
                esperado.nombre
            ));
        }
    }
    for definicion in &esperado.definiciones {
        let counterpart = real
            .definiciones
            .iter()
            .find(|d| d.nombre.eq_ignore_ascii_case(&definicion.nombre));
        let Some(contraparte) = counterpart else {
            continue;
        };
        let tipo_esperado = definicion.tipo.to_ascii_uppercase();
        let tipo_real = contraparte.tipo.to_ascii_uppercase();
        let defecto_esperado = definicion.valor_por_defecto.as_deref().map(str::trim);
        let defecto_real = contraparte.valor_por_defecto.as_deref().map(str::trim);
        if tipo_esperado != tipo_real
            || definicion.no_nulo != contraparte.no_nulo
            || defecto_esperado != defecto_real
            || definicion.orden_clave != contraparte.orden_clave
        {
            problemas.push(format!(
                "la columna {}.{} esta definida de otra manera: la base de datos tiene tipo `{}`, NOT NULL {}, valor por defecto {:?} y orden de clave {}; el programa quiere tipo `{}`, NOT NULL {}, valor por defecto {:?} y orden de clave {}.\nCambiar el tipo o el valor por defecto exige rehacer la tabla: es una migracion no aditiva y hay que tratarla a mano.",
                esperado.nombre,
                definicion.nombre,
                contraparte.tipo,
                contraparte.no_nulo,
                contraparte.valor_por_defecto,
                contraparte.orden_clave,
                definicion.tipo,
                definicion.no_nulo,
                definicion.valor_por_defecto,
                definicion.orden_clave
            ));
        }
    }
    problemas
}

/// Vuelca el esquema, una linea por objeto, en orden estable.
///
/// Es la entrada de la huella: si el volcado es estable, la huella tambien.
/// De cada tabla se vuelcan tambien sus columnas con su tipo, su
/// ~NOT NULL~, su valor por defecto y su orden de clave, porque el texto
/// de creacion puede venir resumido y la huella tiene que notar un cambio
/// en cualquier columna (un tipo o un valor por defecto cambiados sin que
/// cambie el resto del esquema).
#[must_use]
pub fn volcar(objetos: &[ObjetoEsquema]) -> String {
    let mut salida = String::new();
    for o in objetos {
        salida.push_str(&format!(
            "{} {} ON {}: {}\n",
            o.clase, o.nombre, o.tabla, o.sql
        ));
        if o.clase == "table" {
            for definicion in &o.definiciones {
                salida.push_str(&format!(
                    "  col {} {} {} {:?} {}\n",
                    definicion.nombre,
                    definicion.tipo,
                    definicion.no_nulo,
                    definicion.valor_por_defecto,
                    definicion.orden_clave
                ));
            }
        }
    }
    salida
}

/// Huella del esquema: FNV-1a de 64 bits del volcado, en hexadecimal.
///
/// No se usa el hash de la biblioteca estandar porque no garantiza
/// estabilidad entre versiones: la huella se clava en el historico del
/// esquema y tiene que salir igual dentro de un ano.
#[must_use]
pub fn huella(objetos: &[ObjetoEsquema]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in volcar(objetos).bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Error de la comprobacion del historico clavado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorClavado {
    /// El historico de versiones esta vacio.
    HistoricoVacio,
    /// Las versiones del historico no suben de una en una.
    VersionDesordenada {
        /// Version anterior.
        anterior: i64,
        /// Version siguiente.
        siguiente: i64,
    },
    /// El esquema cambio y la version no subio.
    HuellaCambiada {
        /// Version clavada.
        version: i64,
        /// Huella que se clavo en esa version.
        clavada: String,
        /// Huella actual.
        actual: String,
    },
}

impl std::fmt::Display for ErrorClavado {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorClavado::HistoricoVacio => {
                write!(f, "el historico del esquema esta vacio")
            }
            ErrorClavado::VersionDesordenada { anterior, siguiente } => write!(
                f,
                "las versiones del historico tienen que subir de una en una: despues de {anterior} va {siguiente}"
            ),
            ErrorClavado::HuellaCambiada {
                version,
                clavada,
                actual,
            } => write!(
                f,
                "el esquema cambio pero la version sigue siendo {version} (esa version clavo la huella {clavada} y ahora es {actual}).\nAnade al final del historico una linea con la version siguiente y esta huella, y NO edites las lineas viejas: el binario viejo decide si conoce una base de datos por su numero de version, asi que si la version no se mueve abrira una base de datos con un esquema que no entiende (tambien pasa si solo cambian un indice, un trigger o una restriccion)."
            ),
        }
    }
}

impl std::error::Error for ErrorClavado {}

/// Comprueba que la huella actual sea la que tiene clavada la ultima version.
///
/// El historico es una lista de `(version, huella)` en orden. Se comprueba
/// ademas que las versiones suban de una en una: un historico con un salto
/// significa que alguien se salto una migracion.
pub fn comprobar_clavado(
    huella_actual: &str,
    historico: &[(i64, &str)],
) -> Result<(), ErrorClavado> {
    let Some(&(version, clavada)) = historico.last() else {
        return Err(ErrorClavado::HistoricoVacio);
    };
    for par in historico.windows(2) {
        if par[1].0 != par[0].0 + 1 {
            return Err(ErrorClavado::VersionDesordenada {
                anterior: par[0].0,
                siguiente: par[1].0,
            });
        }
    }
    if huella_actual != clavada {
        return Err(ErrorClavado::HuellaCambiada {
            version,
            clavada: clavada.to_owned(),
            actual: huella_actual.to_owned(),
        });
    }
    Ok(())
}

/// Extrae las clausulas de restriccion de un texto de creacion de tabla.
///
/// Se comparan **por conjunto de clausulas**, no por el texto entero: el
/// motor anade las columnas nuevas al final del texto que guarda, asi que el
/// texto completo no sirve para comparar. Se quedan las clausulas con
/// `CHECK`, `UNIQUE(...)`, `FOREIGN KEY(...)` y `REFERENCES`, y se
/// descartan las demas (de esas se ocupa la comparacion de columnas).
#[must_use]
pub fn definiciones_restriccion(sql: &str) -> Vec<String> {
    const CLAVES: [&str; 4] = ["CHECK", "UNIQUE(", "FOREIGN KEY(", "REFERENCES"];
    let Some(abre) = sql.find('(') else {
        return Vec::new();
    };
    let cuerpo = &sql[abre + 1..];
    let mut definiciones: Vec<&str> = Vec::new();
    let mut profundidad: i32 = 0;
    let mut inicio: usize = 0;
    let mut en_cita: Option<char> = None;
    let mut iter = cuerpo.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if let Some(cita) = en_cita {
            if c == cita {
                if iter.peek().map(|(_, n)| *n) == Some(cita) {
                    iter.next();
                } else {
                    en_cita = None;
                }
            }
            continue;
        }
        match c {
            '\'' | '"' => en_cita = Some(c),
            '(' => profundidad += 1,
            ')' if profundidad == 0 => {
                definiciones.push(&cuerpo[inicio..i]);
                break;
            }
            ')' => profundidad -= 1,
            ',' if profundidad == 0 => {
                definiciones.push(&cuerpo[inicio..i]);
                inicio = i + c.len_utf8();
            }
            _ => {}
        }
    }
    let mut salida: Vec<String> = definiciones
        .into_iter()
        .map(str::trim)
        .filter(|d| {
            let mayus = d.to_ascii_uppercase();
            CLAVES.iter().any(|k| mayus.contains(*k))
        })
        .map(str::to_string)
        .collect();
    salida.sort();
    salida
}

/// Normaliza un texto SQL para poder compararlo.
///
/// Quita los comentarios de linea, colapsa los espacios y quita los espacios
/// que sobran alrededor de los parentesis, las comas y los operadores. El
/// contenido entre comillas se deja tal cual.
#[must_use]
pub fn normalizar_sql(sql: &str) -> String {
    const PEGADO: &[char] = &['(', ')', ',', ';', '=', '<', '>', '!'];
    let mut salida = String::with_capacity(sql.len());
    let mut espacio = false;
    let mut caracteres = sql.chars().peekable();
    while let Some(c) = caracteres.next() {
        if c == '-' && caracteres.peek() == Some(&'-') {
            for c in caracteres.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            espacio = true;
            continue;
        }
        if c.is_whitespace() {
            espacio = true;
            continue;
        }
        if espacio && !salida.is_empty() && !salida.ends_with(PEGADO) && !PEGADO.contains(&c) {
            salida.push(' ');
        }
        espacio = false;
        salida.push(c);
    }
    salida.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columna(
        nombre: &str,
        tipo: &str,
        no_nulo: bool,
        defecto: Option<&str>,
        clave: i64,
    ) -> DefinicionColumna {
        DefinicionColumna {
            nombre: nombre.to_owned(),
            tipo: tipo.to_owned(),
            no_nulo,
            valor_por_defecto: defecto.map(str::to_owned),
            orden_clave: clave,
        }
    }

    fn tabla(
        nombre: &str,
        columnas: &[&str],
        definiciones: Vec<DefinicionColumna>,
    ) -> ObjetoEsquema {
        ObjetoEsquema {
            clase: "table".to_owned(),
            nombre: nombre.to_owned(),
            tabla: nombre.to_owned(),
            sql: format!("CREATE TABLE {nombre} (id TEXT PRIMARY KEY)"),
            columnas: columnas.iter().map(|n| (*n).to_owned()).collect(),
            definiciones,
        }
    }

    fn indice(nombre: &str, sql: &str) -> ObjetoEsquema {
        ObjetoEsquema {
            clase: "index".to_owned(),
            nombre: nombre.to_owned(),
            tabla: "cosas".to_owned(),
            sql: sql.to_owned(),
            columnas: Vec::new(),
            definiciones: Vec::new(),
        }
    }

    #[test]
    fn una_tabla_igual_no_da_deriva() {
        let esperado = vec![tabla(
            "cosas",
            &["id", "nombre"],
            vec![
                columna("id", "TEXT", true, None, 1),
                columna("nombre", "TEXT", false, None, 0),
            ],
        )];
        let real = vec![tabla(
            "cosas",
            &["id", "nombre"],
            vec![
                columna("id", "TEXT", true, None, 1),
                columna("nombre", "TEXT", false, None, 0),
            ],
        )];
        assert!(deriva(&esperado, &real).is_empty());
    }

    #[test]
    fn una_tabla_que_falta_da_deriva() {
        let esperado = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let problemas = deriva(&esperado, &[]);
        assert_eq!(problemas.len(), 1);
        assert!(problemas[0].contains("cosas"), "{:?}", problemas);
    }

    #[test]
    fn una_columna_que_falta_da_deriva() {
        let esperado = vec![tabla(
            "cosas",
            &["id", "extra"],
            vec![
                columna("id", "TEXT", true, None, 1),
                columna("extra", "TEXT", false, None, 0),
            ],
        )];
        let real = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let problemas = deriva(&esperado, &real);
        assert_eq!(problemas.len(), 1);
        assert!(
            problemas[0].contains("le falta la columna extra"),
            "{:?}",
            problemas
        );
    }

    #[test]
    fn una_columna_con_otra_definicion_da_deriva() {
        let esperado = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let real = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "INTEGER", false, None, 0)],
        )];
        let problemas = deriva(&esperado, &real);
        assert_eq!(problemas.len(), 1);
        assert!(
            problemas[0].contains("definida de otra manera"),
            "{:?}",
            problemas
        );
    }

    #[test]
    fn un_indice_con_otro_texto_da_deriva() {
        let esperado = vec![indice("idx_cosas", "CREATE INDEX idx_cosas ON cosas(id)")];
        let real = vec![indice(
            "idx_cosas",
            "CREATE INDEX idx_cosas ON cosas(nombre)",
        )];
        assert_eq!(deriva(&esperado, &real).len(), 1);
    }

    #[test]
    fn sobrar_no_es_deriva() {
        let esperado = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let real = vec![
            tabla("cosas", &["id"], vec![columna("id", "TEXT", true, None, 1)]),
            indice("idx_sobrante", "CREATE INDEX idx_sobrante ON cosas(id)"),
        ];
        assert!(deriva(&esperado, &real).is_empty());
    }

    #[test]
    fn la_huella_es_estable_y_cambia_con_el_esquema() {
        let objetos = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let h = huella(&objetos);
        assert_eq!(h, huella(&objetos));
        assert_eq!(h.len(), 16);
        let otros = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "INTEGER", true, None, 1)],
        )];
        assert_ne!(h, huella(&otros));
    }

    #[test]
    fn la_huella_clavada_que_cuadra_no_da_error() {
        let objetos = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let h = huella(&objetos);
        let historico = vec![(1_i64, "0000000000000000"), (2_i64, h.as_str())];
        assert_eq!(comprobar_clavado(&h, &historico), Ok(()));
    }

    #[test]
    fn un_esquema_cambiado_sin_subir_de_version_da_error() {
        let objetos = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let h = huella(&objetos);
        let historico = vec![(1_i64, "0000000000000000")];
        let error = comprobar_clavado(&h, &historico).expect_err("la huella no cuadra");
        assert!(matches!(
            error,
            ErrorClavado::HuellaCambiada { version: 1, .. }
        ));
        let texto = error.to_string();
        assert!(texto.contains("Anade al final del historico"), "{texto}");
    }

    #[test]
    fn un_historico_con_un_salto_da_error() {
        let objetos = vec![tabla(
            "cosas",
            &["id"],
            vec![columna("id", "TEXT", true, None, 1)],
        )];
        let h = huella(&objetos);
        let historico = vec![(1_i64, h.as_str()), (3_i64, h.as_str())];
        let error = comprobar_clavado(&h, &historico).expect_err("hay un salto de version");
        assert!(matches!(
            error,
            ErrorClavado::VersionDesordenada {
                anterior: 1,
                siguiente: 3
            }
        ));
    }

    #[test]
    fn un_historico_vacio_da_error() {
        let error = comprobar_clavado("abc", &[]).expect_err("el historico esta vacio");
        assert_eq!(error, ErrorClavado::HistoricoVacio);
    }

    #[test]
    fn el_sql_normalizado_ignora_comentarios_y_espacios() {
        let a = normalizar_sql("CREATE INDEX i ON t (a, b) -- un comentario\n");
        let b = normalizar_sql("CREATE INDEX i ON t(a,b)");
        assert_eq!(a, b);
    }

    #[test]
    fn las_restricciones_se_extraen_y_se_ordenan() {
        let sql = "CREATE TABLE t (id TEXT PRIMARY KEY, email TEXT UNIQUE(email), edad INT CHECK(edad > 0))";
        let definiciones = definiciones_restriccion(sql);
        assert!(
            definiciones.iter().any(|d| d.contains("CHECK")),
            "{:?}",
            definiciones
        );
        assert!(
            definiciones.iter().any(|d| d.contains("UNIQUE(")),
            "{:?}",
            definiciones
        );
        assert!(
            !definiciones.iter().any(|d| d.contains("PRIMARY KEY")),
            "la clave primaria la lleva el orden de las columnas: {:?}",
            definiciones
        );
    }

    #[test]
    fn las_restricciones_no_se_confunden_con_el_texto_entre_comillas() {
        let sql = "CREATE TABLE t (nota TEXT DEFAULT 'a, b')";
        assert!(definiciones_restriccion(sql).is_empty());
    }

    #[test]
    fn sin_parentesis_no_hay_restricciones() {
        assert!(definiciones_restriccion("CREATE TABLE t").is_empty());
    }
}
