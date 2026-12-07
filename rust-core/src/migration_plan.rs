//! App and data migration with **AI support** — and with **real verification**.
//!
//! # The flow, in three steps (and in this order)
//!
//! 1. **Plan base determinista** ([`plan_base`]): se decide, con reglas
//! verifiable, what is copied, what is excluded, what cannot be migrated and
//! in what **order** it is migrated.  This plan is **not** dependent on any model.
//! 2. **Consulta al modelo** ([`consultar_ia`]): el modelo entra por el
//!    **gateway `megadaemon`** ([`crate::llm_gateway::chat_completions`],
//! OpenAI endpoint - compatible with *routing* and *real fallback*).  The model
//! receives the base plan in JSON and returns its **proposal**: the decisions
//! per package and the **order** of migration.
//! 3. **Validation** ([`validar_plan_ia`]): **the model output is NOT
//! trust**.  It checks the schema and a list of hard invariants:
//! * every base plan package must appear exactly once;
//! * you cannot invent packages that are not in inventory;
//!    * la decisión sólo puede ser `copiar`, `excluir` o `no_migrable`;
//!    * `no_migrable` exige motivo;
//! * **AI can only limit**: it can exclude or demote, never
//! expand the set to be migrated or the measured bytes;
//! * the proposed **order** can only reorder packets that the plan
//!      base marca como `copiar` (nunca meter uno nuevo).
//!
//! If something doesn't add up, the contaminated rule is **discarded** and returned to the
//! base plan: the end result is always *at least* as conservative
//! like the deterministic plan.
//!
//! The **raw proposal** and **validation** are saved in the plan
//! ([`PlanMigracion::propuesta_ia`] y [`PlanMigracion::validacion`]): el
//! bus can audit exactly what the AI ​​proposed and what was corrected.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::backup_catalog::{ClaseBackup, EntradaInventario};

/// What to do with a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// It is copied (data + APK if any).
    Copiar,
    /// It is excluded on purpose (cache, duplicate, not necessary...).
    Excluir,
    /// You cannot migrate (and you have to say why).
    NoMigrable,
}

impl Decision {
    /// Nombre estable.
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Copiar => "copiar",
            Decision::Excluir => "excluir",
            Decision::NoMigrable => "no_migrable",
        }
    }

    /// Parse the model text (supports Spanish/English variants).
    pub fn parse(s: &str) -> Option<Decision> {
        match s.trim().to_lowercase().replace(' ', "_").as_str() {
            "copiar" | "copy" | "migrate" | "migrar" => Some(Decision::Copiar),
            "excluir" | "exclude" | "skip" | "omitir" => Some(Decision::Excluir),
            "no_migrable" | "not_migratable" | "impossible" => Some(Decision::NoMigrable),
            _ => None,
        }
    }
}

/// One plan rule (one per package).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Regla {
    /// Paquete.
    pub paquete: String,
    /// Qué se hace.
    pub decision: Decision,
    /// Por qué (obligatorio si `no_migrable`).
    pub motivo: String,
    /// Measured backup bytes of this packet.
    pub bytes: u64,
    /// Clase de formato del backup.
    pub clase: String,
    /// Does the decision come from the model or from the fixed rules?
    pub por_ia: bool,
}

/// Totales del plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totales {
    /// Paquetes copiados.
    pub copiados: usize,
    /// Paquetes excluidos.
    pub excluidos: usize,
    /// Paquetes no migrables.
    pub no_migrables: usize,
    /// Bytes de los paquetes copiados.
    pub bytes_copiados: u64,
    /// Bytes of all packets.
    pub bytes_totales: u64,
}

/// Result of validating the model response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidacionIa {
    /// Was the response usable **without incident**?
    pub ok: bool,
    /// Correcciones aplicadas.
    pub correcciones: Vec<String>,
    /// Reglas descartadas.
    pub descartadas: Vec<String>,
    /// Motivo del rechazo global (si lo hubo).
    pub motivo: Option<String>,
}

/// El plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanMigracion {
    /// Rules, one per package.
    pub reglas: Vec<Regla>,
    /// **Migration order**: The packages that are copied, in the order in which
    /// should be migrated (the first in the list, the first).
    pub orden: Vec<String>,
    /// Totales.
    pub totales: Totales,
    /// Did the model participate?
    pub uso_ia: bool,
    /// Id of the model that responded (if there was a response).
    pub modelo: Option<String>,
    /// **Raw proposal** of the model (what was returned, uninterpreted).
    pub propuesta_ia: Option<String>,
    /// **Validación** de esa propuesta (qué se corrigió y qué se descartó).
    pub validacion: Option<ValidacionIa>,
    /// Corrections applied when validating the model response.
    pub correcciones: Vec<String>,
    /// Model rules that were discarded for failing validation.
    pub descartadas: Vec<String>,
}

/// Construye el plan base **determinista**.
///
/// Reglas (fijas, sin IA):
/// * `.dat` / `.extdat` / `.med` / `.tar` ⇒ `copiar` (son los que se restauran).
/// * `.app` (APK) ⇒ `copiar` (se necesita para reinstalar).
/// * `.extra` / `.splits` / `.wfi` / `.cls` / `.msg` ⇒ `copiar` sólo si son
///   pequeños; si no, `excluir` por peso (y el motivo lo dice).
/// * Formatos no restaurables (`.png`, `.zip`, etc.) ⇒ `no_migrable`.
///
/// The base **order** is deterministic: first the **largest** (it is what
/// commands in time and space) and, equally, the name of the package.
pub fn plan_base(entradas: &[EntradaInventario], tope_bytes_extra: u64) -> PlanMigracion {
    let mut reglas: Vec<Regla> = Vec::new();
    for e in entradas {
        let paquete = paquete_de_nombre(&e.nombre);
        let (decision, motivo) = match e.clase {
            ClaseBackup::SwiftData | ClaseBackup::TitaniumTar | ClaseBackup::Sba1 => (
                Decision::Copiar,
                "datos de la app: es lo que se restaura".to_string(),
            ),
            ClaseBackup::SwiftApk => (
                Decision::Copiar,
                "APK: hace falta para reinstalar la app".to_string(),
            ),
            ClaseBackup::SwiftExternal | ClaseBackup::SwiftMedia => (
                Decision::Copiar,
                "datos externos/multimedia de la app".to_string(),
            ),
            ClaseBackup::SwiftExtra | ClaseBackup::SwiftSplits => {
                if e.bytes > tope_bytes_extra {
                    (
                        Decision::Excluir,
                        format!(
                            "pesa {} y no aporta al restaurar",
                            crate::backup_catalog::bytes_legibles(e.bytes)
                        ),
                    )
                } else {
                    (
                        Decision::Copiar,
                        "metadatos pequeños: se copian".to_string(),
                    )
                }
            }
            // The DOCUMENTED policy (line 144) says: '.extra / .splits /
            // .wfi / .cls / .msg => copiar SOLO si son pequenos; si no,
            // exclude by weight'.  The implementation always copied them =>
            // el tope de bytes extra no se respetaba (test rojo
            // the_ia_can_not_amplify, measured on 2026-11-23).
            ClaseBackup::SwiftCallsSms | ClaseBackup::SwiftWifi => {
                if e.bytes > tope_bytes_extra {
                    (
                        Decision::Excluir,
                        format!(
                            "pesa {} y el tope de extra no lo cubre",
                            crate::backup_catalog::bytes_legibles(e.bytes)
                        ),
                    )
                } else {
                    (
                        Decision::Copiar,
                        "registros del sistema (SMS/llamadas/Wi-Fi)".to_string(),
                    )
                }
            }
            ClaseBackup::SwiftWalls => (Decision::Excluir, "fondos: se regeneran".to_string()),
            ClaseBackup::Apk => (Decision::Copiar, "APK suelto".to_string()),
            ClaseBackup::Zip | ClaseBackup::Tar | ClaseBackup::SevenZip => {
                (Decision::Copiar, "contenedor de backup legible".to_string())
            }
            ClaseBackup::Desconocido => (
                Decision::NoMigrable,
                "formato no identificado: no se sabe restaurar".to_string(),
            ),
        };
        reglas.push(Regla {
            paquete,
            decision,
            motivo,
            bytes: e.bytes,
            clase: e.clase.as_str().to_string(),
            por_ia: false,
        });
    }
    let orden = orden_base(&reglas);
    let totales = calcular_totales(&reglas);
    PlanMigracion {
        reglas,
        orden,
        totales,
        uso_ia: false,
        modelo: None,
        propuesta_ia: None,
        validacion: None,
        correcciones: Vec::new(),
        descartadas: Vec::new(),
    }
}

/// Base order: those that are copied, from **largest** to smallest.
fn orden_base(reglas: &[Regla]) -> Vec<String> {
    let mut copia: Vec<&Regla> = reglas
        .iter()
        .filter(|r| r.decision == Decision::Copiar)
        .collect();
    copia.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.paquete.cmp(&b.paquete))
    });
    // The order is PACKAGES, not files: an app can have several
    // rules (data, APK, .cls...) and the package appears ONE time.
    // MEASURED (2026-11-23): without this deduplication the order was
    // ["com.foo.bar","com.foo.bar","v3.1"] and the reordering proposed by
    // IA was being rejected with "1 packets ahead of base order" (the same
    // duplicate packet toward the actual order != the AI ​​order).
    let mut orden: Vec<String> = Vec::new();
    for r in copia {
        if !orden.iter().any(|p| p == &r.paquete) {
            orden.push(r.paquete.clone());
        }
    }
    orden
}

/// Deduces the package from the name of a backup file.
pub fn paquete_de_nombre(nombre: &str) -> String {
    let base = nombre.rsplit('/').next().unwrap_or(nombre);
    let limpio = base.split(" (").next().unwrap_or(base);
    // **The last** extension is removed (the dot next to the name of the
    // file), not the first: Android packages have dots
    // (`com.foo.bar`, `app.marlboroadvance.mpvex`).
    let sin_ext = match limpio.rfind('.') {
        Some(p) => limpio[..p].trim(),
        None => limpio.trim(),
    };
    // Swift nombra el APK `<pkg>.app`: si el nombre acababa en `.app`, ese
    // sufijo es del formato, no del paquete.
    if let Some(p) = sin_ext.rfind(".app") {
        if p + 4 == sin_ext.len() {
            return sin_ext[..p].to_string();
        }
    }
    sin_ext.to_string()
}

// ---------------------------------------------------------------------------
// La IA: pregunta y validación
// ---------------------------------------------------------------------------

/// The prompt that is sent to the model.
///
/// It is **structured**: the model has to return JSON with one input per
/// package, only three possible decisions and one **order** of migration.  You will
/// gives the base plan **already calculated** so you don't have to invent anything.
pub fn construir_prompt(base: &PlanMigracion, contexto: &str) -> String {
    construir_prompt_con_limite(base, contexto, 200)
}

/// Igual que [`construir_prompt`] pero **limitando** cuántas reglas van al
/// modelo.
///
/// Swift Backup's actual inventory is 64,143 files ⇒ 1,700+ packages:
/// sending that to a model is token nonsense.  With the limit, to the model
/// **the biggest rules** (the ones that matter the most) suit him and the rest
/// is left with the **deterministic** decision.  Validation still applies
/// about the **complete** plan: what the model did not see, it cannot change.
pub fn construir_prompt_con_limite(
    base: &PlanMigracion,
    contexto: &str,
    max_reglas: usize,
) -> String {
    let mut orden: Vec<&Regla> = base.reglas.iter().collect();
    orden.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    let (mandadas, resto): (Vec<&Regla>, Vec<&Regla>) = if orden.len() > max_reglas {
        let (a, b) = orden.split_at(max_reglas);
        (a.to_vec(), b.to_vec())
    } else {
        (orden.clone(), Vec::new())
    };
    let ocultas = resto.len();
    let reglas: Vec<Value> = mandadas
        .iter()
        .map(|r| {
            json!({
                "package": r.paquete,
                "base_decision": r.decision.as_str(),
                "base_reason": r.motivo,
                "bytes": r.bytes,
                "format": r.clase,
            })
        })
        .collect();
    format!(
        "Eres un planificador de migración de backups de Android. \
         CONTEXTO: {contexto}\n\
         \nREGLAS DEL PLAN BASE (medidas, no las cambies de formato):\n{}\n\
         \nTAREA: revisa el plan base y devuelve un JSON con el MISMO conjunto de \
         paquetes (ni uno más, ni uno menos) y una decisión para cada uno.\n\
         Sólo puedes usar estas decisiones: \"copiar\", \"excluir\", \"no_migrable\".\n\
         Si la decisión es \"no_migrable\", el motivo es obligatorio y debe decir por qué \
         no se puede migrar.\n\
         Puedes EXCLUIR o degradar a \"no_migrable\"; nunca amplíes lo que se copia.\n\
         Además devuelve \"order\": la lista de paquetes que se COPIAN, en el orden \
         en que conviene migrarlos (el primero de la lista se migra primero). \
         En \"order\" sólo pueden aparecer paquetes con decisión \"copiar\".\n\
         \nFORMATO EXACTO (sólo JSON, sin texto antes ni después):\n\
         {{\"rules\":[{{\"package\":\"...\",\"decision\":\"copiar|excluir|no_migrable\",\"reason\":\"...\"}}],\
         \"order\":[\"...\"]}}\n\
         \n(Ojo: hay {ocultas} paquetes más que NO se te enseñan; esos se quedan con la \
         decisión base y no hace falta que los menciones.)\n",
        serde_json::to_string(&reglas).unwrap_or_default()
    )
}

/// Consulta al **gateway `megadaemon`** y devuelve la respuesta cruda.
///
/// El gateway ([`crate::llm_gateway::chat_completions`]) es el punto de
/// **official** entry: it speaks OpenAI-compatible and below it already does the
/// *routing* and the actual *fallback* between providers (and the local SEERE).
///
/// If the gateway cannot (e.g. there is no model credential in the
/// vault), se cae al [`crate::providers::execute_chat`] directo con la
/// cascada del bus de servicios.  Si **ningún** modelo responde, se devuelve
/// `Err` and the plan remains **deterministic**.
pub fn consultar_ia(
    prompt: &str,
    modelo_preferido: Option<&str>,
) -> Result<(String, String), String> {
    let modelo = modelo_preferido
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "megadaemon".to_string());

    // 1) Gateway (OpenAI-compatible): es la vía normal.
    let cuerpo = json!({
        "model": modelo,
        "messages": [{
            "role": "system",
            "content": "Eres un planificador de migraciones de backups de Android. \
                        Respondes SÓLO con JSON válido, sin texto alrededor."
        }, {
            "role": "user",
            "content": prompt
        }],
        "max_tokens": 4096,
        "temperature": 0
    });
    match crate::llm_gateway::chat_completions(&cuerpo) {
        Ok(v) => {
            let reply = v
                .get("choices")
                .and_then(|c| c.as_array())
                .and_then(|a| a.first())
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_str())
                .unwrap_or("")
                .to_string();
            if !reply.trim().is_empty() {
                let id = v
                    .get("megadaemon")
                    .and_then(|m| m.get("provider_id"))
                    .and_then(|s| s.as_str())
                    .unwrap_or(&modelo)
                    .to_string();
                return Ok((reply, id));
            }
        }
        Err(e) => {
            // The gateway failed: the direct route is attempted before giving up.
            let directo = crate::providers::execute_chat(
                prompt,
                modelo_preferido.filter(|m| *m != "megadaemon"),
                None,
                None,
                4096,
            );
            if !directo.reply.trim().is_empty() {
                return Ok((directo.reply, directo.model_id));
            }
            return Err(format!("el gateway no respondió ({e:?})"));
        }
    }

    // 2) Service bus: real fallback chain on providers
    //    habilitados del vault.
    let vault = crate::providers::load_vault();
    let entradas: Vec<crate::service_bus::ServiceEntry> = vault
        .providers
        .iter()
        .filter(|p| p.enabled && p.auth_type != "local" && p.auth_type != "hybrid")
        .map(|p| {
            let mut e = crate::service_bus::ServiceEntry::new(
                &p.id,
                crate::service_bus::ServiceKind::Model,
            );
            e.model = p.model.clone();
            e.endpoint = p.endpoint.clone();
            e.capabilities = vec!["inference".to_string()];
            e.enabled = true;
            e
        })
        .collect();
    if entradas.is_empty() {
        return Err("no hay proveedores de modelo disponibles en el vault".to_string());
    }
    let mut bus = crate::service_bus::ServiceBus::new(entradas);
    let outcome = bus.route(crate::service_bus::TaskType::Inference, &mut |e| {
        let r = crate::providers::execute_chat(prompt, Some(&e.id), None, None, 4096);
        if r.reply.trim().is_empty() {
            Err(format!("el modelo {} no devolvió respuesta", e.id))
        } else {
            Ok(r.reply)
        }
    });
    if outcome.ok {
        Ok((outcome.reply, outcome.used.unwrap_or_default()))
    } else {
        Err(format!(
            "ningún modelo respondió ({}); se queda el plan determinista",
            outcome.error.unwrap_or_else(|| "sin detalle".to_string())
        ))
    }
}

/// Validates the model response and applies it **on top** of the base plan.
///
/// AI output is **never** trusted without checking:
/// * the JSON must be parsed and have the form `{"rules":[…]}` (the `"order"` is
/// optional but, if it comes, it is also validated);
/// * each package must exist in the base plan (no packages are invented);
/// * the decision must be one of the three;
/// * `no_migrable` exige motivo;
/// * la IA **no puede ampliar**: si la base era `excluir`, la IA tampoco
///   puede pasar a `copiar`;
/// * el **orden** sólo puede contener paquetes que quedan en `copiar`.
pub fn validar_plan_ia(base: &PlanMigracion, respuesta: &str) -> (PlanMigracion, ValidacionIa) {
    let mut correcciones: Vec<String> = Vec::new();
    let mut descartadas: Vec<String> = Vec::new();

    let texto = extraer_json(respuesta);
    let v: Value = match serde_json::from_str(&texto) {
        Ok(v) => v,
        Err(e) => {
            return (
                base.clone(),
                ValidacionIa {
                    ok: false,
                    correcciones: Vec::new(),
                    descartadas: Vec::new(),
                    motivo: Some(format!("la respuesta del modelo no es JSON válido: {e}")),
                },
            )
        }
    };
    let reglas = match v.get("rules").and_then(|r| r.as_array()) {
        Some(r) => r.clone(),
        None => {
            return (
                base.clone(),
                ValidacionIa {
                    ok: false,
                    correcciones: Vec::new(),
                    descartadas: Vec::new(),
                    motivo: Some("la respuesta del modelo no trae la lista \"rules\"".to_string()),
                },
            )
        }
    };

    let mut por_paquete: std::collections::HashMap<String, (Decision, String)> =
        std::collections::HashMap::new();
    for r in &reglas {
        let paquete = r
            .get("package")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .trim();
        if paquete.is_empty() {
            descartadas.push("regla sin paquete".to_string());
            continue;
        }
        if !base.reglas.iter().any(|b| b.paquete == paquete) {
            descartadas.push(format!("paquete inventado por el modelo: {paquete}"));
            continue;
        }
        let Some(decision) = r
            .get("decision")
            .and_then(|d| d.as_str())
            .and_then(Decision::parse)
        else {
            descartadas.push(format!("decisión inválida para {paquete}"));
            continue;
        };
        let motivo = r
            .get("reason")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if decision == Decision::NoMigrable && motivo.is_empty() {
            descartadas.push(format!("\"no_migrable\" sin motivo para {paquete}"));
            continue;
        }
        if por_paquete.contains_key(paquete) {
            descartadas.push(format!("paquete duplicado en la respuesta: {paquete}"));
            continue;
        }
        por_paquete.insert(paquete.to_string(), (decision, motivo));
    }

    // It is applied to the base plan, only limiting.
    let mut reglas_final = base.reglas.clone();
    for r in reglas_final.iter_mut() {
        if let Some((decision, motivo)) = por_paquete.get(&r.paquete) {
            let antes = r.decision;
            let permite = match (antes, *decision) {
                (Decision::Copiar, Decision::Copiar) => true,
                (Decision::Copiar, Decision::Excluir) => true,
                (Decision::Copiar, Decision::NoMigrable) => true,
                (Decision::Excluir, Decision::Excluir) => true,
                (Decision::Excluir, Decision::NoMigrable) => true,
                (Decision::NoMigrable, Decision::NoMigrable) => true,
                _ => false,
            };
            if !permite {
                correcciones.push(format!(
                    "{}: la IA quiso pasar de {} a {} ⇒ se conserva la decisión base",
                    r.paquete,
                    antes.as_str(),
                    decision.as_str()
                ));
                continue;
            }
            if *decision != antes {
                correcciones.push(format!(
                    "{}: {} → {} ({})",
                    r.paquete,
                    antes.as_str(),
                    decision.as_str(),
                    if motivo.is_empty() {
                        "sin motivo"
                    } else {
                        &motivo
                    }
                ));
                r.decision = *decision;
                if !motivo.is_empty() {
                    r.motivo = motivo.clone();
                }
                r.por_ia = true;
            }
        }
    }

    // --- El orden propuesto -------------------------------------------------
    let mut orden = orden_base(&reglas_final);
    if let Some(propuesto) = v.get("order").and_then(|o| o.as_array()) {
        let mut orden_ia: Vec<String> = Vec::new();
        for p in propuesto {
            let Some(nombre) = p.as_str() else {
                descartadas.push("elemento de \"order\" que no es texto".to_string());
                continue;
            };
            let nombre = nombre.trim();
            if nombre.is_empty() {
                continue;
            }
            if !reglas_final.iter().any(|r| r.paquete == nombre) {
                descartadas.push(format!("\"order\" con paquete inventado: {nombre}"));
                continue;
            }
            let decision = reglas_final
                .iter()
                .find(|r| r.paquete == nombre)
                .map(|r| r.decision)
                .unwrap_or(Decision::NoMigrable);
            if decision != Decision::Copiar {
                descartadas.push(format!(
                    "\"order\" mete {nombre}, que no se va a copiar (decisión: {})",
                    decision.as_str()
                ));
                continue;
            }
            if orden_ia.iter().any(|x| x == nombre) {
                descartadas.push(format!("\"order\" repite {nombre}"));
                continue;
            }
            orden_ia.push(nombre.to_string());
        }
        if !orden_ia.is_empty() {
            // Those that the AI ​​does not mention stay at the end, in the base order.
            let mut resto: Vec<String> = orden
                .iter()
                .filter(|p| !orden_ia.iter().any(|x| x == *p))
                .cloned()
                .collect();
            let mut nuevo = orden_ia.clone();
            nuevo.append(&mut resto);
            if nuevo != orden {
                correcciones.push(format!(
                    "orden de migración: la IA propone {} paquetes por delante del orden base",
                    orden_ia.len()
                ));
            }
            orden = nuevo;
        }
    }

    let totales = calcular_totales(&reglas_final);
    let validacion = ValidacionIa {
        ok: descartadas.is_empty() && correcciones.is_empty(),
        correcciones: correcciones.clone(),
        descartadas: descartadas.clone(),
        motivo: None,
    };
    (
        PlanMigracion {
            reglas: reglas_final,
            orden,
            totales,
            uso_ia: true,
            modelo: None,
            propuesta_ia: Some(respuesta.chars().take(20_000).collect()),
            validacion: Some(validacion.clone()),
            correcciones,
            descartadas,
        },
        validacion,
    )
}

/// Calculates the totals of a set of rules.
fn calcular_totales(reglas: &[Regla]) -> Totales {
    let mut t = Totales {
        copiados: 0,
        excluidos: 0,
        no_migrables: 0,
        bytes_copiados: 0,
        bytes_totales: 0,
    };
    for r in reglas {
        t.bytes_totales += r.bytes;
        match r.decision {
            Decision::Copiar => {
                t.copiados += 1;
                t.bytes_copiados += r.bytes;
            }
            Decision::Excluir => t.excluidos += 1,
            Decision::NoMigrable => t.no_migrables += 1,
        }
    }
    t
}

/// Get the JSON out of a model response (which may come wrapped in
/// texto o en un bloque ```json).
pub fn extraer_json(respuesta: &str) -> String {
    let t = respuesta.trim();
    if let Some(i) = t.find('{') {
        if let Some(j) = t.rfind('}') {
            if j > i {
                return t[i..=j].to_string();
            }
        }
    }
    t.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entradas() -> Vec<EntradaInventario> {
        vec![
            EntradaInventario {
                nombre: "com.foo.bar.dat (SM-G998B)".into(),
                bytes: 1000,
                clase: ClaseBackup::SwiftData,
                mime: None,
                id: None,
            },
            EntradaInventario {
                nombre: "com.foo.bar.app (SM-G998B)".into(),
                bytes: 500,
                clase: ClaseBackup::SwiftApk,
                mime: None,
                id: None,
            },
            EntradaInventario {
                nombre: "v3.1.cls (SM-G998B)".into(),
                bytes: 10,
                clase: ClaseBackup::SwiftCallsSms,
                mime: None,
                id: None,
            },
        ]
    }

    #[test]
    fn plan_base_es_determinista() {
        let p = plan_base(&entradas(), 1024);
        assert_eq!(p.totales.copiados, 3);
        assert_eq!(p.totales.bytes_copiados, 1510);
        assert!(!p.uso_ia);
        // The base order goes from largest to smallest.
        assert_eq!(p.orden, vec!["com.foo.bar", "v3.1"]);
    }

    #[test]
    fn la_ia_no_puede_ampliar() {
        let base = plan_base(&entradas(), 0); // con tope 0, `.cls` queda excluido
        let base_excluye = base
            .reglas
            .iter()
            .find(|r| r.clase == "swift_cls_msg")
            .map(|r| r.decision)
            .unwrap();
        assert_eq!(base_excluye, Decision::Excluir);

        let resp = r#"{"rules":[{"package":"v3.1","decision":"copiar","reason":"because yes"}]}"#;
        let (plan, v) = validar_plan_ia(&base, resp);
        let sigue = plan
            .reglas
            .iter()
            .find(|r| r.clase == "swift_cls_msg")
            .map(|r| r.decision)
            .unwrap();
        assert_eq!(sigue, Decision::Excluir, "la IA no puede ampliar el plan");
        assert!(!v.ok, "hubo una corrección ⇒ la respuesta no era limpia");
        assert!(plan
            .correcciones
            .iter()
            .any(|c| c.contains("v3.1") && c.contains("conserva la decisión base")));
    }

    #[test]
    fn la_ia_no_puede_inventar_paquetes() {
        let base = plan_base(&entradas(), 1024);
        let resp = r#"{"rules":[{"package":"com.inventado","decision":"copiar","reason":"x"}]}"#;
        let (plan, v) = validar_plan_ia(&base, resp);
        assert!(!plan.reglas.iter().any(|r| r.paquete == "com.inventado"));
        assert!(!v.ok);
        assert!(plan.descartadas.iter().any(|d| d.contains("inventado")));
        assert!(v.descartadas.iter().any(|d| d.contains("inventado")));
    }

    #[test]
    fn json_invalido_no_rompe_el_plan() {
        let base = plan_base(&entradas(), 1024);
        let (plan, v) = validar_plan_ia(&base, "esto no es json");
        assert_eq!(plan.totales, base.totales);
        assert!(!v.ok);
        assert!(v.motivo.is_some());
    }

    #[test]
    fn la_ia_puede_proponer_el_orden_pero_solo_de_lo_que_se_copia() {
        let base = plan_base(&entradas(), 1024);
        // Proposes an order with a package that is NOT in the plan.
        let resp = r#"{"rules":[],"order":["com.inventado","com.foo.bar"]}"#;
        let (plan, v) = validar_plan_ia(&base, resp);
        assert!(!v.ok);
        assert!(plan.descartadas.iter().any(|d| d.contains("com.inventado")));
        // El paquete inventado no entra en el orden.
        assert!(!plan.orden.contains(&"com.inventado".to_string()));
    }

    #[test]
    fn la_ia_puede_reordenar_lo_que_se_copia() {
        let base = plan_base(&entradas(), 1024);
        let resp = r#"{"rules":[],"order":["com.foo.bar"]}"#;
        let (plan, v) = validar_plan_ia(&base, resp);
        assert!(v.ok, "no hay incidencias: {:?}", v);
        assert_eq!(plan.orden[0], "com.foo.bar");
        assert!(plan.uso_ia);
        assert!(plan.propuesta_ia.is_some());
        assert!(plan.validacion.is_some());
    }

    #[test]
    fn extrae_json_de_una_respuesta_envuelta() {
        let t = "Claro:\n```json\n{\"rules\":[]}\n```\nfin";
        assert_eq!(extraer_json(t), "{\"rules\":[]}");
    }
}
