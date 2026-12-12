//! The KNOBS declared once: the section, the typed accessor, the validation
//! and the audit come from ONE declaration.
//!
//! MEASURED (2026-12-04, the boss): "declare every knob once (type, value,
//! range, description, who can write it) and derive the section, the typed
//! accessor, the validation and the catalog from it".
//!
//! Before this, a knob was written THREE times: the value in the section, the
//! range in the table of `validar()` and the default in every read; the gate
//! verified that the three agreed, but nothing derived them.  Now:
//!
//! ```ignore
//! seccion_knobs! {
//!     seccion_proveedores, mod proveedores {
//!         /// Timeout of ONE call to a provider, in seconds.
//!         timeout_s: u64 = 45, rango 5..=600, motor;
//!         /// Retries per provider (only 429/5xx/transport/timeout).
//!         reintentos: u64 = 2, rango 0..=10, motor;
//!     }
//! }
//! ```
//!
//! generates the function of the section (the factory values), the module of
//! typed accessors (`proveedores::timeout_s() -> u64`) and the table of
//! metadata (`proveedores::KNOBS`) that the validation and the catalog read.
//! The gates understand the declaration too.

use serde_json::Value;

/// The type of a knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    /// A whole number.
    U64,
    /// A decimal number.
    F64,
    /// A boolean.
    Bool,
    /// A text.
    Str,
    /// A list of texts.
    Lista,
    /// A map of texts.
    Mapa,
}

impl Tipo {
    /// The name of the type (for the catalog).
    pub fn nombre(self) -> &'static str {
        match self {
            Tipo::U64 => "u64",
            Tipo::F64 => "f64",
            Tipo::Bool => "bool",
            Tipo::Str => "str",
            Tipo::Lista => "lista",
            Tipo::Mapa => "mapa",
        }
    }
}

/// Who can write a knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Autor {
    /// Only the owner of the instance.
    Usuario,
    /// The engine of self-tuning (with its guards).
    Motor,
    /// Both.
    Ambos,
}

impl Autor {
    /// The name of the author (for the catalog).
    pub fn nombre(self) -> &'static str {
        match self {
            Autor::Usuario => "usuario",
            Autor::Motor => "motor",
            Autor::Ambos => "ambos",
        }
    }
}

/// The metadata of ONE knob: the audit.
#[derive(Clone, Debug)]
pub struct Knob {
    /// The section (`proveedores`).
    pub seccion: &'static str,
    /// The key (`timeout_s`).
    pub clave: &'static str,
    /// The type.
    pub tipo: Tipo,
    /// The factory value, as it is written in the declaration.
    pub por_defecto: &'static str,
    /// The lowest value it can take (when it has a range).
    pub min: Option<f64>,
    /// The highest value it can take (when it has a range).
    pub max: Option<f64>,
    /// What it is for (the lines of its documentation).
    pub descripcion: &'static [&'static str],
    /// Who can write it.
    pub autor: Autor,
}

impl Knob {
    /// The dotted path of the knob.
    pub fn ruta(&self) -> String {
        format!("{}.{}", self.seccion, self.clave)
    }

    /// Whether a value is inside the range of the knob.
    pub fn dentro_del_rango(&self, valor: f64) -> bool {
        match (self.min, self.max) {
            (Some(a), Some(b)) => valor >= a && valor <= b,
            _ => true,
        }
    }
}

/// The type of a declared knob.
#[macro_export]
macro_rules! knob_tipo {
    (u64) => {
        $crate::knobs::Tipo::U64
    };
    (f64) => {
        $crate::knobs::Tipo::F64
    };
    (bool) => {
        $crate::knobs::Tipo::Bool
    };
    (str) => {
        $crate::knobs::Tipo::Str
    };
    (lista) => {
        $crate::knobs::Tipo::Lista
    };
    (mapa) => {
        $crate::knobs::Tipo::Mapa
    };
}

/// Who can write a declared knob (the owner by default).
#[macro_export]
macro_rules! knob_autor {
    () => {
        $crate::knobs::Autor::Usuario
    };
    (usuario) => {
        $crate::knobs::Autor::Usuario
    };
    (motor) => {
        $crate::knobs::Autor::Motor
    };
    (ambos) => {
        $crate::knobs::Autor::Ambos
    };
}

/// The lowest value of a declared knob (none when it has no range).
///
/// MEASURED (2026-12-07): the literal of the range is typed as f64 HERE (not
/// with a cast): an integer literal without a type is inferred as i32 and the
/// range `0..=1099511627776` (1 TB) of `boveda.max_bytes` killed the build
/// with "literal out of range for i32".
#[macro_export]
macro_rules! knob_minimo {
    ($tipo:ident,) => {
        None
    };
    (u64, $v:literal) => {{
        let v: i64 = $v;
        Some(v as f64)
    }};
    (f64, $v:literal) => {{
        Some($v as f64)
    }};
    ($tipo:ident, $v:literal) => {{
        Some($v as f64)
    }};
}

/// The highest value of a declared knob (none when it has no range).
#[macro_export]
macro_rules! knob_maximo {
    ($tipo:ident,) => {
        None
    };
    (u64, $v:literal) => {{
        let v: i64 = $v;
        Some(v as f64)
    }};
    (f64, $v:literal) => {{
        Some($v as f64)
    }};
    ($tipo:ident, $v:literal) => {{
        Some($v as f64)
    }};
}

/// The value of a knob, with the type of its declaration.
///
/// MEASURED (2026-12-07): the default `8589934592` (8 GB) of
/// `boveda.max_bytes` does NOT fit in an i32, and a literal without a type is
/// inferred as i32: the build died with "literal out of range for i32".
/// Here the literal takes the type of the declaration (i64 for the whole
/// numbers, f64 for the decimals) and then it is converted.
#[macro_export]
macro_rules! knob_valor {
    (u64, $v:expr) => {{
        let v: i64 = $v;
        v as u64
    }};
    (f64, $v:expr) => {{
        let v: f64 = $v as f64;
        v
    }};
    (bool, $v:expr) => {
        $v
    };
    (str, $v:expr) => {
        $v
    };
    (lista, $v:expr) => {
        $v
    };
    (mapa, $v:expr) => {
        $v
    };
}

/// The type an accessor returns.
#[macro_export]
macro_rules! knob_retorno {
    (u64) => { u64 };
    (f64) => { f64 };
    (bool) => { bool };
    (str) => { String };
    (lista) => { Option<Vec<String>> };
    (mapa) => { Option<std::collections::BTreeMap<String, String>> };
}

/// The read of a declared knob with the getter of its type.
#[macro_export]
macro_rules! knob_leer {
    (u64, $ruta:expr, $v:expr) => {
        $crate::effective_config::u64_de($ruta, $v)
    };
    (f64, $ruta:expr, $v:expr) => {
        $crate::effective_config::f64_de($ruta, $v)
    };
    (bool, $ruta:expr, $v:expr) => {
        $crate::effective_config::bool_de($ruta, $v)
    };
    (str, $ruta:expr, $v:expr) => {
        $crate::effective_config::string_de($ruta, $v)
    };
    (lista, $ruta:expr, $v:expr) => {{
        $crate::effective_config::vector_de($ruta)
    }};
    (mapa, $ruta:expr, $v:expr) => {{
        $crate::effective_config::pares_de($ruta)
    }};
}

/// Declares the knobs of ONE section (see the documentation of the module).
#[macro_export]
macro_rules! seccion_knobs {
    ($fn_seccion:ident, mod $modulo:ident {
        $( $(#[doc = $doc:literal])* $clave:ident : $tipo:ident = $valor:expr $(, rango $min:literal ..= $max:literal)? $(, por $autor:ident)? ; )*
    }) => {
        fn $fn_seccion() -> serde_json::Value {
            let mut m = serde_json::Map::new();
            $( m.insert(stringify!($clave).to_string(), serde_json::json!($crate::knob_valor!($tipo, $valor))); )*
            serde_json::Value::Object(m)
        }

        /// The typed accessors and the audit of the section.
        pub mod $modulo {
            /// The metadata of every knob of the section.
            pub const KNOBS: &[$crate::knobs::Knob] = &[$(
                $crate::knobs::Knob {
                    seccion: stringify!($modulo),
                    clave: stringify!($clave),
                    tipo: $crate::knob_tipo!($tipo),
                    por_defecto: stringify!($valor),
                    min: $crate::knob_minimo!($tipo, $($min)?),
                    max: $crate::knob_maximo!($tipo, $($max)?),
                    descripcion: &[$($doc),*],
                    autor: $crate::knob_autor!($($autor)?),
                },
            )*];
            $(
                $(#[doc = $doc])*
                /// The value of the knob, read from the configuration.
                pub fn $clave() -> $crate::knob_retorno!($tipo) {
                    $crate::knob_leer!($tipo, concat!(stringify!($modulo), ".", stringify!($clave)), $crate::knob_valor!($tipo, $valor))
                }
            )*
        }
    };
}

/// Every knob declared with `seccion_knobs!` (the registry).
///
/// MEASURED (2026-12-04): a section that is declared and is not in this list
/// would not be validated nor shown in the catalog; the gate checks that the
/// list has every declared section.
pub fn todas() -> Vec<&'static Knob> {
    let mut v: Vec<&'static Knob> = Vec::new();
    v.extend(crate::effective_config::red::KNOBS.iter());
    v.extend(crate::effective_config::protocolos::KNOBS.iter());
    v.extend(crate::effective_config::modelos::KNOBS.iter());
    v.extend(crate::effective_config::forense::KNOBS.iter());
    v.extend(crate::effective_config::movil::KNOBS.iter());
    v.extend(crate::effective_config::boveda::KNOBS.iter());
    v.extend(crate::effective_config::sistema::KNOBS.iter());
    v.extend(crate::effective_config::datos::KNOBS.iter());
    v.extend(crate::effective_config::backups::KNOBS.iter());
    v.extend(crate::effective_config::general::KNOBS.iter());
    v.extend(crate::effective_config::seguridad::KNOBS.iter());
    v.extend(crate::effective_config::instrumentacion_agy::KNOBS.iter());
    v.extend(crate::effective_config::auto_update::KNOBS.iter());
    v.extend(crate::effective_config::energia::KNOBS.iter());
    v.extend(crate::effective_config::proveedores::KNOBS.iter());
    v.extend(crate::effective_config::cuota::KNOBS.iter());
    v.extend(crate::effective_config::agente::KNOBS.iter());
    v.extend(crate::effective_config::delegacion::KNOBS.iter());
    v.extend(crate::effective_config::auto_mejora::KNOBS.iter());
    v.extend(crate::effective_config::cola::KNOBS.iter());
    v.extend(crate::effective_config::conversations::KNOBS.iter());
    v.extend(crate::effective_config::drive::KNOBS.iter());
    v.extend(crate::effective_config::tokens::KNOBS.iter());
    v.extend(crate::effective_config::gmail::KNOBS.iter());
    v.extend(crate::effective_config::re::KNOBS.iter());
    v.extend(crate::effective_config::tunel::KNOBS.iter());
    v.extend(crate::effective_config::ui::KNOBS.iter());
    v.extend(crate::effective_config::tuning::KNOBS.iter());
    v.extend(crate::effective_config::autorreparacion::KNOBS.iter());
    v.extend(crate::effective_config::bus::KNOBS.iter());
    v.extend(crate::effective_config::diagnostico::KNOBS.iter());
    v.extend(crate::effective_config::telemetria::KNOBS.iter());
    // MEASURED (2026-12-06): the knobs of the resurrected modules.
    v.extend(crate::effective_config::modulos_vivos::KNOBS.iter());
    v
}

/// The catalog of the declared knobs (for the API and the UI).
pub fn catalogo() -> Value {
    let lista: Vec<Value> = todas()
        .iter()
        .map(|k| {
            serde_json::json!({
                "ruta": k.ruta(),
                "seccion": k.seccion,
                "clave": k.clave,
                "tipo": k.tipo.nombre(),
                "por_defecto": k.por_defecto,
                "min": k.min,
                "max": k.max,
                "descripcion": k.descripcion.join(" "),
                "autor": k.autor.nombre(),
            })
        })
        .collect();
    serde_json::json!({"ok": true, "knobs": lista, "total": lista.len()})
}

/// Whether a change of configuration respects the ranges of the declared
/// knobs (it is called by `effective_config::validar`).
pub fn validar_cambios(cambios: &Value) -> Result<(), String> {
    fn get(cfg: &Value, ruta: &str) -> Option<Value> {
        let mut cur = cfg;
        for p in ruta.split('.') {
            cur = cur.get(p)?;
        }
        Some(cur.clone())
    }
    for k in todas() {
        if k.min.is_none() && k.max.is_none() {
            continue;
        }
        let Some(v) = get(cambios, &k.ruta()).and_then(|v| v.as_f64()) else {
            continue;
        };
        if !k.dentro_del_rango(v) {
            return Err(format!(
                "{} out of range ({}..{}): {}",
                k.ruta(),
                k.min.unwrap_or(f64::MIN),
                k.max.unwrap_or(f64::MAX),
                v
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_has_the_declared_sections() {
        let t = todas();
        assert!(t.iter().any(|k| k.ruta() == "proveedores.timeout_s"));
        assert!(t.iter().any(|k| k.ruta() == "tuning.auto_apply"));
        // The gate checks that every declared section is in this list; this
        // test checks that the list is not empty.
        assert!(t.len() >= 14, "the registry has {} knobs", t.len());
    }

    #[test]
    fn the_metadata_carries_the_type_the_range_and_the_author() {
        let t = todas();
        let timeout = t
            .iter()
            .find(|k| k.ruta() == "proveedores.timeout_s")
            .expect("the knob is declared");
        assert_eq!(timeout.tipo, Tipo::U64);
        assert_eq!(timeout.por_defecto, "45");
        assert_eq!(timeout.min, Some(5.0));
        assert_eq!(timeout.max, Some(600.0));
        assert_eq!(timeout.autor, Autor::Motor);
        assert!(timeout.descripcion.join(" ").contains("Timeout"));
        assert!(timeout.dentro_del_rango(45.0));
        assert!(!timeout.dentro_del_rango(4.0));
        assert!(!timeout.dentro_del_rango(601.0));
    }

    #[test]
    fn the_typed_accessor_reads_the_same_value_as_the_section() {
        let directa = crate::effective_config::u64_de("proveedores.timeout_s", 45);
        assert_eq!(crate::effective_config::proveedores::timeout_s(), directa);
        assert_eq!(
            crate::effective_config::proveedores::timeout_s(),
            45,
            "the accessor returns the factory value when nothing is configured"
        );
        assert!(crate::effective_config::tuning::auto_apply());
    }

    #[test]
    fn the_validation_rejects_a_value_out_of_the_declared_range() {
        assert!(validar_cambios(&serde_json::json!({"proveedores": {"timeout_s": 45}})).is_ok());
        assert!(validar_cambios(&serde_json::json!({"proveedores": {"timeout_s": 4}})).is_err());
        assert!(validar_cambios(&serde_json::json!({"proveedores": {"timeout_s": 601}})).is_err());
        assert!(validar_cambios(&serde_json::json!({"tuning": {"auto_apply": false}})).is_ok());
    }
}
