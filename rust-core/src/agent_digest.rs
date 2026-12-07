//! El agente LEE, PROCESA y CONSERVA lo que el jefe dice y lo que llega.
//!
//! MEDIDO (2026-12-03, el jefe): "el agente lee y conserva las
//! conversaciones y los envios de mensajes, los procesa ya".  El daemon ya
//! SABIA leerlos (`sync_chats` guarda el almacen; `messaging::ingest_all`
//! mete la mensajeria en el MISMO almacen), pero no habia nadie que los
//! PROCESSARA ni que los CONSERVARA: las conversaciones se acumulaban en
//! disco y nadie las miraba.
//!
//! Este modulo hace las tres cosas:
//!
//!   1. LEE: el almacen de conversaciones (que incluye la mensajeria
//!      ingestada como conversaciones).
//!   2. PROCESA: calcula el estado (quien esta esperando respuesta, que
//!      conversacion se ha movido, cuantos mensajes hay) y, si el jefe
//!      eligio un modelo, le pide un RESUMEN de verdad.
//!   3. CONSERVA: escribe el digest en disco (markdown + indice NDJSON +
//!      puntero al ultimo) para que no se pierda y se pueda releer.
//!
//! El texto que sale del movil pasa SIEMPRE por el redactor de secretos
//! (`voice_runtime::redact`): un digest se escribe en un fichero y puede
//! acabar en Drive; una key no puede.
//!
//! HONESTIDAD: si el modelo falla, el digest se genera igualmente (el
//! determinista) y dice EN EL RESULTADO que el modelo no se pudo usar y
//! por que.  Un digest nunca es "resumen del modelo" cuando no lo fue.

use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Una conversacion ya procesada (lo que el digest cuenta de ella).
#[derive(Clone, Debug)]
pub struct Resumen {
    /// Servicio (whatsapp, telegram, chatgpt, ...).
    pub service: String,
    /// Titulo legible (o el id si no lo hay).
    pub titulo: String,
    /// Identificador de la conversacion (dentro del servicio).
    pub conversation_id: String,
    /// Mensajes VERIFICADOS (los no verificados no cuentan).
    pub mensajes: usize,
    /// Interlocutores vistos (sin duplicados, ordenados).
    pub participantes: Vec<String>,
    /// Ultima actividad conocida (epoch).
    pub updated_at: i64,
    /// El ultimo mensaje lo escribio el otro: hay algo que responder.
    pub esperando: bool,
    /// Ultimo mensaje (texto, ya redactado y recortado).
    pub ultimo: String,
}

/// Estado agregado del almacen.
#[derive(Clone, Debug, Default)]
pub struct Estado {
    /// Conversaciones por servicio.
    pub por_servicio: BTreeMap<String, usize>,
    /// Conversaciones leidas.
    pub conversaciones: usize,
    /// Mensajes verificados, en total.
    pub mensajes: usize,
    /// Conversaciones donde el ultimo mensaje es del otro (nos esperan).
    pub esperando: usize,
    /// Conversaciones con al menos un mensaje.
    pub con_mensajes: usize,
}

/// Ahora (epoch).  Envuelto para poder probar sin reloj real.
fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Recorta un texto a `max` caracteres, con puntos suspensivos.
fn recortar(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    let cut: String = t.chars().take(max).collect();
    format!("{}...", cut.trim_end())
}

/// Fecha legible (UTC) para el digest.
pub fn fecha(epoch: i64) -> String {
    if epoch <= 0 {
        return "unknown".to_string();
    }
    // Sin chrono: se calcula el calendario a mano (UTC).
    let dias = epoch / 86_400;
    let seg = epoch % 86_400;
    let (h, m) = (seg / 3600, (seg % 3600) / 60);
    // 1970-01-01 + dias (ciclo de 400 anos con los anos bisiestos del
    // calendario gregoriano).
    let mut anio = 1970i64;
    let mut d = dias;
    loop {
        let bisiesto = (anio % 4 == 0 && anio % 100 != 0) || anio % 400 == 0;
        let largo = if bisiesto { 366 } else { 365 };
        if d < largo {
            break;
        }
        d -= largo;
        anio += 1;
    }
    let meses = [
        (31, "Jan"),
        (28, "Feb"),
        (31, "Mar"),
        (30, "Apr"),
        (31, "May"),
        (30, "Jun"),
        (31, "Jul"),
        (31, "Aug"),
        (30, "Sep"),
        (31, "Oct"),
        (30, "Nov"),
        (31, "Dec"),
    ];
    let bisiesto = (anio % 4 == 0 && anio % 100 != 0) || anio % 400 == 0;
    let mut mes = 0usize;
    let mut resto = d;
    for (i, (largo, _)) in meses.iter().enumerate() {
        let largo = if i == 1 && bisiesto { 29 } else { *largo };
        if resto < largo {
            mes = i;
            break;
        }
        resto -= largo;
    }
    format!(
        "{:04}-{} {:02} {:02}:{:02} UTC",
        anio,
        meses[mes].1,
        resto + 1,
        h,
        m
    )
}

/// Procesa el almacen de conversaciones en `resumenes`.
pub fn procesar(
    almacen: &BTreeMap<String, crate::sync_chats::Conversation>,
) -> (Estado, Vec<Resumen>) {
    let mut estado = Estado::default();
    let mut resumenes: Vec<Resumen> = Vec::new();
    for c in almacen.values() {
        estado.conversaciones += 1;
        *estado.por_servicio.entry(c.service.clone()).or_insert(0) += 1;
        let verificados: Vec<&crate::sync_chats::ChatMessage> =
            c.messages.iter().filter(|m| m.verified).collect();
        estado.mensajes += verificados.len();
        if !verificados.is_empty() {
            estado.con_mensajes += 1;
        }
        let ultimo = verificados.last().copied();
        // "user" = el jefe; cualquier otra cosa = el otro.
        let esperando = ultimo.map(|m| m.author != "user").unwrap_or(false);
        if esperando {
            estado.esperando += 1;
        }
        let mut participantes: Vec<String> = verificados
            .iter()
            .map(|m| m.author.clone())
            .filter(|a| !a.trim().is_empty())
            .collect();
        participantes.sort();
        participantes.dedup();
        let titulo = if c.title.trim().is_empty() {
            c.conversation_id.clone()
        } else {
            c.title.clone()
        };
        resumenes.push(Resumen {
            service: c.service.clone(),
            titulo,
            conversation_id: c.conversation_id.clone(),
            mensajes: verificados.len(),
            participantes,
            updated_at: if c.updated_at > 0 {
                c.updated_at
            } else {
                verificados.last().map(|m| m.ts).unwrap_or(0)
            },
            esperando,
            ultimo: ultimo
                .map(|m| crate::voice_runtime::redact(&m.text))
                .map(|t| recortar(&t, 240))
                .unwrap_or_default(),
        });
    }
    // Mas reciente primero; a igualdad, mas mensajes.
    resumenes.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(b.mensajes.cmp(&a.mensajes))
    });
    (estado, resumenes)
}

/// El markdown del digest (lo que se CONSERVA en disco).
fn markdown(kind: &str, estado: &Estado, resumenes: &[Resumen], modelo: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Digest: {}\n\n", kind));
    out.push_str(&format!("- generated: {}\n", fecha(ahora())));
    out.push_str(&format!("- model: {}\n", modelo));
    out.push_str(&format!(
        "- conversations: {} ({} with messages)\n",
        estado.conversaciones, estado.con_mensajes
    ));
    out.push_str(&format!("- messages: {}\n", estado.mensajes));
    out.push_str(&format!("- waiting for a reply: {}\n", estado.esperando));
    if !estado.por_servicio.is_empty() {
        out.push_str("\n## By service\n\n");
        for (svc, n) in &estado.por_servicio {
            out.push_str(&format!("- {}: {}\n", svc, n));
        }
    }
    if !resumenes.is_empty() {
        out.push_str("\n## Conversations\n\n");
        for r in resumenes {
            out.push_str(&format!("### {} ({})\n\n", r.titulo, r.service));
            out.push_str(&format!(
                "- id: {}\n- messages: {}\n- participants: {}\n- last activity: {}\n",
                r.conversation_id,
                r.mensajes,
                if r.participantes.is_empty() {
                    "-".to_string()
                } else {
                    r.participantes.join(", ")
                },
                fecha(r.updated_at)
            ));
            if r.esperando {
                out.push_str("- **waiting for a reply**\n");
            }
            if !r.ultimo.is_empty() {
                out.push_str(&format!("- last message: {}\n", r.ultimo));
            }
            out.push('\n');
        }
    }
    out
}

/// Escribe el digest en disco (CONSERVAR) y devuelve donde ha quedado.
pub fn guardar(kind: &str, md: &str, resumen: &Value) -> Value {
    let dir = crate::cockpit_server::state_dir() + "/agent/digests";
    let ts = ahora();
    let ruta = format!("{}/{}-{}.md", dir, ts, kind);
    let idx = format!("{}/index.ndjson", dir);
    let ultimo = format!("{}/latest.json", dir);
    let mut error: Option<String> = None;
    if let Err(e) = std::fs::create_dir_all(&dir) {
        error = Some(format!("could not create the digest directory: {}", e));
    } else {
        // El digest no lleva secretos (el texto va redactado), pero el
        // fichero se escribe 0600 igual: es material del jefe.
        match std::fs::File::create(&ruta) {
            Ok(mut f) => {
                use std::io::Write;
                if let Err(e) = f.write_all(md.as_bytes()) {
                    error = Some(format!("could not write the digest: {}", e));
                }
            }
            Err(e) => error = Some(format!("could not write the digest: {}", e)),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600));
        }
        // Indice: una linea por digest (append).  Solo si se escribio bien.
        let linea = json!({
            "ts": ts,
            "kind": kind,
            "path": ruta,
            "sha16": crate::secretos::sha16(md),
            "bytes": md.len(),
            "summary": resumen,
        });
        if error.is_none() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&idx)
            {
                use std::io::Write;
                let _ = writeln!(f, "{}", linea);
            }
            // Puntero al ultimo (lo lee la UI).
            let _ = std::fs::write(&ultimo, linea.to_string());
        }
    }
    json!({
        "saved": error.is_none(),
        "path": ruta,
        "index": idx,
        "latest": ultimo,
        "bytes": md.len(),
        "sha16": crate::secretos::sha16(md),
        "error": error,
    })
}

/// Pide al modelo un resumen de lo que hay pendiente.
///
/// Si el modelo no esta, no se puede usar o falla, se devuelve el motivo y
/// el digest sigue siendo valido (el determinista).
fn resumen_del_modelo(modelo: &str, pendientes: &[Resumen]) -> Result<String, String> {
    if modelo.is_empty() {
        return Err("no model was chosen".to_string());
    }
    let mut texto = String::new();
    // MEASURED (2026-12-04): the number of pending conversations that
    // the model sees was a constant; now the knob decides.
    let max_pendientes =
        crate::effective_config::u64_de("agente.digest_max_pendientes", 40).max(1) as usize;
    for r in pendientes.iter().take(max_pendientes) {
        texto.push_str(&format!(
            "- [{}] {}: {}\n",
            r.service,
            r.titulo,
            if r.ultimo.is_empty() {
                "(no text)"
            } else {
                &r.ultimo
            }
        ));
    }
    if texto.trim().is_empty() {
        return Err("there is nothing pending to summarize".to_string());
    }
    let prompt = format!(
        "These conversations are waiting for a reply. Summarize them in English, \
         in at most 5 bullet points, saying who needs an answer and what it is about.\n\n{}",
        texto
    );
    // MEASURED (2026-12-04): the ceiling of the tokens of the summary
    // was a constant; now the knob decides.
    let max_tokens = crate::effective_config::u64_de("agente.digest_max_tokens", 400).max(1) as u32;
    let res = if modelo == "local-seere" || modelo == "local" {
        crate::providers::execute_chat(&prompt, Some("local-seere"), None, None, max_tokens)
    } else {
        crate::providers::execute_chat_strict(&prompt, Some(modelo), None, None, max_tokens)
    };
    if res.reply.trim().is_empty() {
        return Err(format!("the model '{}' answered nothing", modelo));
    }
    if res.fallback_used {
        return Err(format!(
            "the model '{}' was not used (answered by {})",
            modelo, res.model_id
        ));
    }
    Ok(res.reply.trim().to_string())
}

/// Construye el digest de las conversaciones (y de la mensajeria, que vive
/// en el mismo almacen).
///
/// `modelo`: el proveedor elegido (o "" para el digest determinista).
/// `max_conversaciones`: cuantas conversaciones se detallan.
pub fn digest(modelo: &str, max_conversaciones: usize) -> Value {
    let almacen = crate::sync_chats::load_store();
    let (estado, resumenes) = procesar(&almacen);
    let pendientes: Vec<Resumen> = resumenes.iter().filter(|r| r.esperando).cloned().collect();
    // MEASURED (2026-12-04): the ceiling of the conversations of the
    // digest was a constant; now the knob decides.
    let techo =
        crate::effective_config::u64_de("agente.digest_max_conversaciones", 200).max(1) as usize;
    let max = max_conversaciones.clamp(1, techo);
    let detalle: Vec<Resumen> = resumenes.iter().take(max).cloned().collect();

    // El resumen del modelo es un EXTRA: si no se puede, el digest sigue.
    let (resumen_texto, error_modelo) = match resumen_del_modelo(modelo, &pendientes) {
        Ok(t) => (Some(t), None),
        Err(e) => (None, Some(e)),
    };

    let md = match &resumen_texto {
        Some(t) => {
            let mut m = markdown("conversations", &estado, &detalle, modelo);
            m.push_str("\n## Summary (model)\n\n");
            m.push_str(t);
            m.push('\n');
            m
        }
        None => markdown("conversations", &estado, &detalle, modelo),
    };

    let resumen = json!({
        "conversations": estado.conversaciones,
        "with_messages": estado.con_mensajes,
        "messages": estado.mensajes,
        "waiting": estado.esperando,
        "by_service": estado.por_servicio,
        "detailed": detalle.len(),
    });
    let guardado = guardar("conversations", &md, &resumen);

    json!({
        "ok": true,
        "kind": "conversations.digest",
        "model": modelo,
        "model_used": resumen_texto.is_some(),
        "model_error": error_modelo,
        "summary": resumen,
        "pending": pendientes.iter().take(max).map(|r| json!({
            "service": r.service,
            "title": r.titulo,
            "id": r.conversation_id,
            "messages": r.mensajes,
            "last_activity": r.updated_at,
            "last_message": r.ultimo,
        })).collect::<Vec<Value>>(),
        "model_summary": resumen_texto,
        "saved": guardado,
        "markdown": md,
    })
}

/// El digest guardado (el ultimo), para releerlo sin recalcularlo.
pub fn ultimo_digest() -> Value {
    let ruta = format!(
        "{}/agent/digests/latest.json",
        crate::cockpit_server::state_dir()
    );
    match std::fs::read_to_string(&ruta) {
        Ok(txt) => serde_json::from_str(&txt)
            .unwrap_or_else(|_| json!({ "ok": false, "error": "the last digest is corrupt" })),
        Err(_) => json!({ "ok": false, "error": "there is no digest yet" }),
    }
}

/// El indice de todos los digests (para ver la historia).
pub fn indice() -> Value {
    let ruta = format!(
        "{}/agent/digests/index.ndjson",
        crate::cockpit_server::state_dir()
    );
    match std::fs::read_to_string(&ruta) {
        Ok(txt) => {
            let items: Vec<Value> = txt
                .lines()
                .filter(|l| !l.trim().is_empty())
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .collect();
            json!({ "ok": true, "count": items.len(), "items": items })
        }
        Err(_) => json!({ "ok": true, "count": 0, "items": [] }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conversacion(
        servicio: &str,
        id: &str,
        autor: &str,
        texto: &str,
        ts: i64,
    ) -> crate::sync_chats::Conversation {
        crate::sync_chats::Conversation {
            service: servicio.to_string(),
            conversation_id: id.to_string(),
            account: String::new(),
            title: format!("Chat {}", id),
            messages: vec![crate::sync_chats::ChatMessage {
                id: format!("m{}", ts),
                ts,
                author: autor.to_string(),
                text: texto.to_string(),
                kind: "texto".to_string(),
                verified: true,
            }],
            origin: crate::sync_chats::Origin::Export,
            access: crate::sync_chats::AccessLevel::Completo,
            updated_at: ts,
            source: "test".to_string(),
            note: String::new(),
        }
    }

    #[test]
    fn procesa_el_almacen_y_cuenta_quien_espera() {
        let mut almacen = BTreeMap::new();
        let c1 = conversacion("telegram", "a", "peer", "hola", 100);
        let c2 = conversacion("whatsapp", "b", "user", "yo", 200);
        let c3 = conversacion("chatgpt", "c", "peer", "pregunta", 300);
        almacen.insert(c1.key(), c1);
        almacen.insert(c2.key(), c2);
        almacen.insert(c3.key(), c3);
        let (estado, resumenes) = procesar(&almacen);
        assert_eq!(estado.conversaciones, 3);
        assert_eq!(estado.mensajes, 3);
        // El ultimo mensaje de a y de c lo escribio el OTRO: esperan.
        assert_eq!(estado.esperando, 2);
        assert_eq!(estado.por_servicio.get("telegram"), Some(&1));
        // Mas reciente primero.
        assert_eq!(resumenes[0].conversation_id, "c");
    }

    #[test]
    fn un_mensaje_no_verificado_no_cuenta() {
        let mut c = conversacion("telegram", "a", "peer", "hola", 100);
        c.messages[0].verified = false;
        let mut almacen = BTreeMap::new();
        almacen.insert(c.key(), c);
        let (estado, resumenes) = procesar(&almacen);
        assert_eq!(estado.mensajes, 0);
        assert_eq!(estado.esperando, 0);
        assert_eq!(resumenes[0].mensajes, 0);
    }

    #[test]
    fn recorta_los_textos_largos() {
        assert_eq!(recortar("hola", 10), "hola");
        assert_eq!(recortar("abcdefghij", 4), "abcd...");
    }

    #[test]
    fn el_digest_no_tiene_secretos() {
        let mut c = conversacion(
            "telegram",
            "a",
            "peer",
            "mi key es ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            100,
        );
        c.messages[0].text = "mi key es ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".to_string();
        let mut almacen = BTreeMap::new();
        almacen.insert(c.key(), c);
        let (_estado, resumenes) = procesar(&almacen);
        assert!(!resumenes[0]
            .ultimo
            .contains("ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
    }
}
