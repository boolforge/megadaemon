// ! **Vendor Prompt Cache Keepalive** (Pattern 2)
//! `docs/DISENO_PATRONES_CLI_RUST.md`).
//!
//! MEASURED en el producto de referencia (`affogato/cache_keepalive*.rs`, 5
// ! files): keep the provider's **prompt cache** alive between turns.
// ! A model with *prompt caching* charges much less if the prefix does not change;
// ! an agent that cuts context or switches models loses the cache.
//!
//! La pieza clave (medida) es `cache_keepalive_inputs.rs`: **qué entradas
// ! they form the prefix cacheable**.  From there comes the *stability policy of
// ! prefix*: do not reorder prompt blocks, do not change the system prompt
// ! between turns, do not override by dynamic tools.
//!
// ! Why here and not in a script: the rule of the project is that all
// ! new capability lives in Rust within the daemon and is exposed by CLI and by
// ! MCP tool.  This module does NOT depend on anything external (neither the network nor
// ! Drive): is a local and deterministic policy.
//!
// ! MEASURED 2026-11-28: own implementation; the product file
// ! reference is proprietary material and has NOT been copied (only the
// ! architecture).

use serde_json::{json, Value};

// / Role of a prompt entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rol {
    // / The system prompt (the stable head of the prompt).
    Sistema,
    // / One turn of the user.
    Usuario,
    // / One turn of the assistant.
    Asistente,
    // / The result of a tool (changes EVERY turn).
    Herramienta,
}

impl Rol {
    // / Can this role be part of a **cacheable** prefix?
    ///
    // /MEASURED: the result of a tool is injected between turns ⇒
    // /invalidates cache.  That's why it's *volatile*.
    pub fn es_estable(self) -> bool {
        !matches!(self, Rol::Herramienta)
    }
}

// / A prompt entry (a block that is sent to the supplier).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub rol: Rol,
    pub contenido: String,
    // / Is the content dependent on the shift (tools, dates, status)?
    ///
    // /MEASURED: a "dynamic" tool invalidates the cache even though the role
    // / be stable.
    pub dinamica: bool,
}

impl Entrada {
    // / STABLE entry (cacheable if it is in the head of the prompt).
    pub fn estable(rol: Rol, contenido: impl Into<String>) -> Self {
        Entrada {
            rol,
            contenido: contenido.into(),
            dinamica: false,
        }
    }

    // / VOLATILE entry: depends on the turn ⇒ cuts the cacheable prefix.
    pub fn volatil(rol: Rol, contenido: impl Into<String>) -> Self {
        Entrada {
            rol,
            contenido: contenido.into(),
            dinamica: true,
        }
    }

    // / Length in characters (which measures the provider's budget).
    pub fn chars(&self) -> usize {
        self.contenido.chars().count()
    }
}

// / The **cacheable prefix** of a request: the*initial streak* of entries
// / stable.
///
// /MEASURED: The provider cache covers a PREFIX.  As soon as one appears
// /volatile input (tool result, dynamic content), everything
// / that comes after is no longer cached ⇒ the prefix ends there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefijo {
    // / The entries that form the prefix (in order).
    pub entradas: Vec<Entrada>,
    // / Prefix characters.
    pub chars: usize,
    // / Was the prefix cut off by a volatile entry?
    pub cortado_por_volatil: bool,
}

impl Prefijo {
    // / Calculates the cacheable prefix of a list of entries.
    pub fn calcular(entradas: &[Entrada]) -> Prefijo {
        let mut out = Prefijo::default();
        for e in entradas {
            if !e.rol.es_estable() || e.dinamica {
                out.cortado_por_volatil = true;
                break;
            }
            out.chars += e.chars();
            out.entradas.push(e.clone());
        }
        out
    }

    // / Does the prefix have something to cache?
    ///
    // /MEASURED: a prefix below the minimum does not compensate (the first
    // / call with cache is usually more expensive).
    pub fn es_util(&self, minimo_chars: usize) -> bool {
        self.chars >= minimo_chars
    }
}

/// Política de keepalive (cuándo se refresca el prefijo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Politica {
    // / Seconds of life of the prefix cached at the provider.
    pub ttl_s: u64,
    // / Minimum characters for the cache to compensate.
    pub minimo_chars: usize,
    // /Maximum budget for characters that are kept "hot".
    pub presupuesto_chars: usize,
}

impl Default for Politica {
    // / MEASURED (2026-11-28): default values.  The 5 minute TTL is the
    // / common in providers with prompt cache; the minimum of 1,024
    // /characters is the threshold below which the cache usually does not
    // / compensate.
    fn default() -> Self {
        Politica {
            ttl_s: 300,
            minimo_chars: 1_024,
            presupuesto_chars: 32_000,
        }
    }
}

// / Status of the prefix cached at the provider (what is remembered between
// / shifts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Estado {
    // / Prefix signature (changes if a single byte of the prefix changes).
    pub firma: String,
    // / Characters of the cached prefix.
    pub chars: usize,
    // / When it was last used (seconds since epoch).
    pub ultimo_uso_s: u64,
}

impl Estado {
    // / Empty state (nothing cached yet).
    pub fn vacio() -> Self {
        Estado {
            firma: String::new(),
            chars: 0,
            ultimo_uso_s: 0,
        }
    }
}

// / What to do with the prefix this turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    // / Prefix is ​​still alive: cache is reused (prefix is ​​not paid
    // / complete).
    Reutilizar,
    // / The prefix changed (or was not there): the cache was lost; the supplier
    // / charges the entire prefix.
    Invalidado,
    // / The prefix remains the same but has expired: you have to make a call
    // /cheap "warm-up" to re-live it.
    Refrescar,
}

// / The result of evaluating the policy in one turn.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub decision: Decision,
    // / Why that decision was made (readable text).
    pub motivo: String,
    // / Characters that the supplier would charge at FULL price.
    pub chars_completos: usize,
    // / Characters that would be charged at the CACHE price (or 0 if there is no cache).
    pub chars_cacheados: usize,
    // / Estimated savings in characters (not money: the price per character
    // / it is decided by the supplier).
    pub ahorro_chars: usize,
}

// / Stable prefix signature.
///
// /MEASURED: what decides whether the cache is still alive is whether the PREFIX is identical
// / byte by byte.  The signature is an FNV-1a hash (no external dependencies).
pub fn firma(entradas: &[Entrada]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for e in entradas {
        // The discriminant of role and content is mixed.
        h ^= e.rol as u8 as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
        for b in e.contenido.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h ^= 0xFF;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{:016x}", h)
}

// / Evaluate the keepalive policy for a shift.
///
/// * `prev` — lo que se recuerda del turno anterior (`None` = primera vez).
/// * `entradas` — las entradas del prompt de ESTE turno.
/// * `ahora_s` — el reloj del turno (segundos; lo inyecta el llamante para
// / that the module is deterministic and testable).
pub fn evaluar(
    prev: Option<&Estado>,
    entradas: &[Entrada],
    ahora_s: u64,
    politica: &Politica,
) -> Plan {
    let prefijo = Prefijo::calcular(entradas);
    let f = firma(&prefijo.entradas);
    let chars_completos = prefijo.chars;

    // No useful prefix: there is nothing to cache.
    if !prefijo.es_util(politica.minimo_chars) {
        return Plan {
            decision: Decision::Invalidado,
            motivo: format!(
                "prefijo cacheable de {} caracteres < minimo {}: no compensa",
                prefijo.chars, politica.minimo_chars
            ),
            chars_completos,
            chars_cacheados: 0,
            ahorro_chars: 0,
        };
    }

    // The prefix does not fit in the budget: it is cut (and warned).
    if prefijo.chars > politica.presupuesto_chars {
        return Plan {
            decision: Decision::Invalidado,
            motivo: format!(
                "prefijo de {} caracteres > presupuesto {}: el cache se pierde",
                prefijo.chars, politica.presupuesto_chars
            ),
            chars_completos,
            chars_cacheados: 0,
            ahorro_chars: 0,
        };
    }

    match prev {
        None => Plan {
            decision: Decision::Invalidado,
            motivo: "primera vez: el prefijo se cachea al enviarlo".to_string(),
            chars_completos,
            chars_cacheados: 0,
            ahorro_chars: 0,
        },
        Some(e) if e.firma != f => Plan {
            decision: Decision::Invalidado,
            motivo: format!(
                "el prefijo cambio (firma {} -> {}): el cache se perdio",
                e.firma, f
            ),
            chars_completos,
            chars_cacheados: 0,
            ahorro_chars: 0,
        },
        Some(e) => {
            let transcurrido = ahora_s.saturating_sub(e.ultimo_uso_s);
            if transcurrido >= politica.ttl_s {
                Plan {
                    decision: Decision::Refrescar,
                    motivo: format!(
                        "el prefijo sigue igual pero hace {} s (ttl {}): hay que calentarlo",
                        transcurrido, politica.ttl_s
                    ),
                    chars_completos,
                    chars_cacheados: 0,
                    ahorro_chars: 0,
                }
            } else {
                Plan {
                    decision: Decision::Reutilizar,
                    motivo: format!(
                        "prefijo identico hace {} s (ttl {}): el cache sigue vivo",
                        transcurrido, politica.ttl_s
                    ),
                    chars_completos,
                    chars_cacheados: prefijo.chars,
                    ahorro_chars: prefijo.chars,
                }
            }
        }
    }
}

// / NEW status that must be remembered for the next turn.
///
/// MEASURED: si la decisión es `Invalidado`, el estado anterior ya no vale
// / (cache was lost) ⇒ start from scratch with the current signature.
pub fn estado_siguiente(plan: &Plan, entradas: &[Entrada], ahora_s: u64) -> Estado {
    let prefijo = Prefijo::calcular(entradas);
    match plan.decision {
        Decision::Reutilizar | Decision::Refrescar => Estado {
            firma: firma(&prefijo.entradas),
            chars: prefijo.chars,
            ultimo_uso_s: ahora_s,
        },
        Decision::Invalidado => Estado {
            firma: firma(&prefijo.entradas),
            chars: prefijo.chars,
            ultimo_uso_s: ahora_s,
        },
    }
}

// =============================================================================
// CLI
// =============================================================================
/// `megadaemon-core cache-keepalive <prefijo|evaluar|politica>`
pub fn run_cli(args: &[String]) -> i32 {
    match run_cli_res(args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("cache-keepalive error: {}", e);
            1
        }
    }
}

fn run_cli_res(args: &[String]) -> Result<Value, String> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "prefijo" => {
            let entradas = leer_entradas(args.get(1).map(|s| s.as_str()).unwrap_or(""))?;
            let p = Prefijo::calcular(&entradas);
            Ok(json!({
                "chars": p.chars,
                "cortado_por_volatil": p.cortado_por_volatil,
                "entradas": p.entradas.len(),
                "firma": firma(&p.entradas),
            }))
        }
        "evaluar" => {
            let entradas = leer_entradas(args.get(1).map(|s| s.as_str()).unwrap_or(""))?;
            let ahora: u64 = args.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let politica = Politica::default();
            let plan = evaluar(None, &entradas, ahora, &politica);
            Ok(json!({
                "decision": format!("{:?}", plan.decision),
                "motivo": plan.motivo,
                "chars_completos": plan.chars_completos,
                "chars_cacheados": plan.chars_cacheados,
                "ahorro_chars": plan.ahorro_chars,
            }))
        }
        "politica" => {
            let p = Politica::default();
            Ok(json!({
                "ttl_s": p.ttl_s,
                "minimo_chars": p.minimo_chars,
                "presupuesto_chars": p.presupuesto_chars,
            }))
        }
        "" => {
            Err("uso: cache-keepalive <prefijo|evaluar|politica> [entradas] [ahora_s]".to_string())
        }
        otro => Err(format!("subcomando desconocido: {}", otro)),
    }
}

// / Read the input of a prompt from a line of the form
/// `sistema:texto|usuario:texto|herramienta:texto`.
///
/// El separador `|` es el que no puede aparecer en el contenido (si aparece,
// / the block is divided into several).
pub fn leer_entradas(spec: &str) -> Result<Vec<Entrada>, String> {
    if spec.trim().is_empty() {
        return Err("no hay entradas que leer".to_string());
    }
    let mut out = Vec::new();
    for bloque in spec.split('|') {
        let (rol, texto) = bloque
            .split_once(':')
            .ok_or_else(|| format!("bloque sin ':' -> '{}'", bloque))?;
        let (rol, dinamica) = match rol.trim() {
            "sistema" => (Rol::Sistema, false),
            "usuario" => (Rol::Usuario, false),
            "asistente" => (Rol::Asistente, false),
            "herramienta" => (Rol::Herramienta, true),
            "dinamico" => (Rol::Usuario, true),
            otro => return Err(format!("rol desconocido: '{}'", otro)),
        };
        out.push(Entrada {
            rol,
            contenido: texto.to_string(),
            dinamica,
        });
    }
    Ok(out)
}

// =============================================================================
// TESTS
// =============================================================================
# [cfg(test)]
mod tests {
    use super::*;

    fn prompt_largo() -> Vec<Entrada> {
        vec![
            Entrada::estable(Rol::Sistema, "eres un agente que ayuda".repeat(60)),
            Entrada::estable(Rol::Usuario, "hola"),
        ]
    }

    # [test]
    fn el_prefijo_termina_en_la_primera_entrada_volatil() {
        let es = vec![
            Entrada::estable(Rol::Sistema, "a".repeat(2_000)),
            Entrada::volatil(Rol::Herramienta, "salida de la herramienta"),
            Entrada::estable(Rol::Usuario, "esto ya no cuenta"),
        ];
        let p = Prefijo::calcular(&es);
        assert_eq!(p.entradas.len(), 1);
        assert!(p.cortado_por_volatil);
        assert_eq!(p.chars, 2_000);
    }

    # [test]
    fn una_herramienta_corta_el_prefijo_aunque_el_rol_no_sea_dinamico() {
        let es = vec![
            Entrada::estable(Rol::Sistema, "a".repeat(2_000)),
            Entrada::estable(Rol::Herramienta, "x"),
        ];
        let p = Prefijo::calcular(&es);
        assert_eq!(p.entradas.len(), 1);
        assert!(p.cortado_por_volatil);
    }

    # [test]
    fn la_firma_no_cambia_si_el_prefijo_es_identico() {
        let a = prompt_largo();
        let b = prompt_largo();
        assert_eq!(
            firma(&Prefijo::calcular(&a).entradas),
            firma(&Prefijo::calcular(&b).entradas)
        );
    }

    # [test]
    fn la_firma_cambia_si_cambia_un_byte_del_prefijo() {
        let a = prompt_largo();
        let mut b = prompt_largo();
        b[0].contenido.push('X');
        assert_ne!(
            firma(&Prefijo::calcular(&a).entradas),
            firma(&Prefijo::calcular(&b).entradas)
        );
    }

    # [test]
    fn la_firma_cambia_si_cambia_el_orden_de_las_entradas() {
        let a = vec![
            Entrada::estable(Rol::Sistema, "uno"),
            Entrada::estable(Rol::Usuario, "dos"),
        ];
        let b = vec![
            Entrada::estable(Rol::Usuario, "dos"),
            Entrada::estable(Rol::Sistema, "uno"),
        ];
        assert_ne!(
            firma(&Prefijo::calcular(&a).entradas),
            firma(&Prefijo::calcular(&b).entradas)
        );
    }

    # [test]
    fn el_primer_turno_invalida_y_deja_el_prefijo_listo() {
        let es = prompt_largo();
        let pol = Politica::default();
        let plan = evaluar(None, &es, 100, &pol);
        assert_eq!(plan.decision, Decision::Invalidado);
        assert_eq!(plan.ahorro_chars, 0);
        let est = estado_siguiente(&plan, &es, 100);
        assert!(!est.firma.is_empty());
        assert_eq!(est.chars, Prefijo::calcular(&es).chars);
    }

    # [test]
    fn el_segundo_turno_reutiliza_el_cache() {
        let es = prompt_largo();
        let pol = Politica::default();
        let p1 = evaluar(None, &es, 100, &pol);
        let e1 = estado_siguiente(&p1, &es, 100);
        let p2 = evaluar(Some(&e1), &es, 150, &pol);
        assert_eq!(p2.decision, Decision::Reutilizar);
        assert!(p2.ahorro_chars > 0);
        assert_eq!(p2.chars_cacheados, p2.chars_completos);
    }

    # [test]
    fn si_el_prefijo_cambia_el_cache_se_pierde() {
        let es = prompt_largo();
        let pol = Politica::default();
        let p1 = evaluar(None, &es, 100, &pol);
        let e1 = estado_siguiente(&p1, &es, 100);
        let mut es2 = prompt_largo();
        es2[0].contenido.push('Y');
        let p2 = evaluar(Some(&e1), &es2, 150, &pol);
        assert_eq!(p2.decision, Decision::Invalidado);
        assert_eq!(p2.ahorro_chars, 0);
    }

    # [test]
    fn si_pasa_el_ttl_hay_que_refrescar() {
        let es = prompt_largo();
        let pol = Politica {
            ttl_s: 60,
            ..Politica::default()
        };
        let p1 = evaluar(None, &es, 100, &pol);
        let e1 = estado_siguiente(&p1, &es, 100);
        let p2 = evaluar(Some(&e1), &es, 200, &pol);
        assert_eq!(p2.decision, Decision::Refrescar);
    }

    # [test]
    fn un_prefijo_muy_corto_no_compensa() {
        let es = vec![Entrada::estable(Rol::Usuario, "hola")];
        let pol = Politica::default();
        let plan = evaluar(None, &es, 0, &pol);
        assert_eq!(plan.decision, Decision::Invalidado);
        assert!(plan.motivo.contains("minimo"));
    }

    # [test]
    fn un_prefijo_por_encima_del_presupuesto_se_descarta() {
        let es = vec![Entrada::estable(Rol::Sistema, "a".repeat(5_000))];
        let pol = Politica {
            presupuesto_chars: 1_000,
            minimo_chars: 10,
            ..Politica::default()
        };
        let plan = evaluar(None, &es, 0, &pol);
        assert_eq!(plan.decision, Decision::Invalidado);
        assert!(plan.motivo.contains("presupuesto"));
    }

    # [test]
    fn la_lectura_de_entradas_entiende_los_roles() {
        let es = leer_entradas("sistema:eres un agente|usuario:hola|herramienta:ls").unwrap();
        assert_eq!(es.len(), 3);
        assert_eq!(es[0].rol, Rol::Sistema);
        assert_eq!(es[2].rol, Rol::Herramienta);
        assert!(es[2].dinamica);
        assert!(leer_entradas("").is_err());
        assert!(leer_entradas("sin_rol").is_err());
        assert!(leer_entradas("inventado:x").is_err());
    }
}
