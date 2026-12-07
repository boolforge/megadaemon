// ! The agent READS, PROCESSES and KEEPS what the boss says and what arrives.
//!
// ! MEASURED (2026-12-03, the boss): "the agent reads and keeps the
// ! conversations and message sending, it processes them now." The daemon already
//! SABIA leerlos (`sync_chats` guarda el almacen; `messaging::ingest_all`
// ! puts the courier in the SAME warehouse), but there was no one to
// ! PROCESS or KEEP them: the conversations accumulated in
// ! disk and nobody was looking at them.
//!
// ! This module does all three things:
//!
// !   1. READ: the conversation store (which includes messaging
// !      ingested as conversations).
// !   2. PROCESS: calculates the status (who is waiting for a response, what
// !      conversation has moved, how many messages there are) and, if the boss
// !      I chose a model, it asks for a true SUMMARY.
// !   3. PRESERVE: write the digest to disk (markdown + NDJSON index +
// !      pointer to the last one) so that it is not lost and can be reread.
//!
// ! The text that comes out of the cell phone ALWAYS goes through the secrets editor
//! (`voice_runtime::redact`): un digest se escribe en un fichero y puede
// ! end in Drive; a key cannot.
//!
// ! HONESTY: if the model fails, the digest is generated anyway (the
// ! deterministic) and says IN THE RESULT that the model could not be used and
// ! because.  A digest is never a "model summary" when it was not.

use serde_json::{json, Value};
use std::collections::BTreeMap;

// / A conversation already processed (what the digest tells about it).
#[derive(Clone, Debug)]
pub struct Resumen {
    // / Service (whatsapp, telegram, chatgpt, ...).
    pub service: String,
    // / Legible title (or the id if there is none).
    pub titulo: String,
    // / Conversation identifier (within the service).
    pub conversation_id: String,
    // / VERIFIED messages (unverified ones do not count).
    pub mensajes: usize,
    // / Interlocutors seen (no duplicates, ordered).
    pub participantes: Vec<String>,
    // / Last known activity (epoch).
    pub updated_at: i64,
    // / The last message was written by the other: there is something to answer.
    pub esperando: bool,
    // / Last message (text, already written and cut).
    pub ultimo: String,
}

// / Aggregated warehouse status.
#[derive(Clone, Debug, Default)]
pub struct Estado {
    // / Conversations by service.
    pub por_servicio: BTreeMap<String, usize>,
    // / Read conversations.
    pub conversaciones: usize,
    // /Verified messages, in total.
    pub mensajes: usize,
    // / Conversations where the last message is from the other (they are waiting for us).
    pub esperando: usize,
    // / Conversations with at least one message.
    pub con_mensajes: usize,
}

// / Now (epoch).  Wrapped so you can test without real watch.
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

// / Readable date (UTC) for the digest.
pub fn fecha(epoch: i64) -> String {
    if epoch <= 0 {
        return "unknown".to_string();
    }
    // Without chrono: the calendar is calculated by hand (UTC).
    let dias = epoch / 86_400;
    let seg = epoch % 86_400;
    let (h, m) = (seg / 3600, (seg % 3600) / 60);
    // 1970-01-01 + days (400 year cycle with leap years)
    // Gregorian calendar).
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
        // "user" = the boss; anything else = the other.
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
    // Most recent first; equal, more messages.
    resumenes.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(b.mensajes.cmp(&a.mensajes))
    });
    (estado, resumenes)
}

// / The markdown of the digest (what is KEPT on disk).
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

// / Writes the digest to disk (KEEP) and returns where it left off.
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
        // The digest does not carry secrets (the text is redacted), but the
        // file is written 0600 the same: it is the boss's material.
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
        // Index: one line per digest (append).  Only if it was written well.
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
            // Pointer to the last one (read by the UI).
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

// / Ask the model for a summary of what is pending.
///
// / If the model is not there, cannot be used or fails, the reason is returned and
// / the digest is still valid (the deterministic one).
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

// / Build the digest of the conversations (and the messaging, which lives
// / in the same warehouse).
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

    // The summary of the model is an EXTRA: if it is not possible, the digest continues.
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

// / The saved digest (the last one), to reread it without recalculating it.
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

// / The index of all digests (to see the history).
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

# [cfg(test)]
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

    # [test]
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
        // The last message from a and c was written by the OTHER: wait.
        assert_eq!(estado.esperando, 2);
        assert_eq!(estado.por_servicio.get("telegram"), Some(&1));
        // Most recent first.
        assert_eq!(resumenes[0].conversation_id, "c");
    }

    # [test]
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

    # [test]
    fn recorta_los_textos_largos() {
        assert_eq!(recortar("hola", 10), "hola");
        assert_eq!(recortar("abcdefghij", 4), "abcd...");
    }

    # [test]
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
