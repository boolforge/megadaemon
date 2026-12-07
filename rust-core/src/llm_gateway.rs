//! MegaDaemon's **OpenAI-compatible** Gateway: "model" is ALWAYS
//! MegaDaemon.
//!
//! IDEA (decided by user, 2026-11-22)
//! ----------------------------------------------------
//! * El cliente (Antigravity u otro) habla con **un** modelo: `megadaemon`.
//! * **MegaDaemon enruta**: elige proveedor, hace fallback real y devuelve
//! the response with traceability (which supplier served, if there was
//!   fallback, latencia, tokens).
//! * **MegaDaemon powers with tools**: the tools that arrive in the
//! request are passed to the provider when it supports them, and those that
//!   usa quedan en `tools_used`.
//! * **MegaDaemon se auto-actualiza** (ver `self_update`).
//!
//! POR QUÉ EXISTE
//! -------------
//! * `providers::execute_chat` YA hace la cascada (pedido → otros cloud
//!   habilitados → SEERE local) con **fallback real** y presupuesto.
//! * What was missing was the **HTTP wrapper** in OpenAI format, so that
//! any client (the Antigravity GUI among others) can point to
//!   `http://127.0.0.1:9090/v1/chat/completions` y hablar con **toda** la
//! fleet (models + tools) instead of with a loose supplier.
//!
//! MEASURED 2026-11-22 (móvil S21 Ultra, build v13.1):
//! * `megadaemon-core chat minimax-m3.1-flash "..."` ⇒ `{"vendor":"MiniMax",
//!   "latency_ms":1232, "fallback_used":false, "reply":"MINIMAX_OK"}` ⇒ el
//!   camino a MiniMax funciona y **no** hay fallback.
//! * La GUI de Antigravity (language server en `127.0.0.1:45157`, gRPC) NO
//! you can call a third-party provider directly: your catalog of
//!   modelos es cerrado y sus ids vienen ofuscados (`MODEL_PLACEHOLDER_*`).
//! A BYOK that points to this gateway is the clean way.
//!
//! v16 —endurecimiento (AUDIT_LLM_V16)
//! ------------------------------------
//! * La respuesta tiene **EXACTAMENTE** la forma OpenAI (`id`, `object`,
//!   `created`, `model`, `choices`, `usage`).  La trazabilidad de MegaDaemon
//!   va en `"megadaemon"` **sólo si el cliente la pide**
//!   (`"include_trace": true`), y el razonamiento **sólo** si pide
//!   `"include_reasoning": true` (antes el CoT del modelo sefiltraba al
//! client in the message).
//! * `messages` vacíos / inválidos ⇒ **400** (no 200 con cuerpo de error).
//! * `model: "megadaemon"` ⇒ routing COMPLETO: **no** se llama a un
//! specific provider, the default model of the vault is used and its
//!   cascada.
//! * Todo el enrutado es **inyectable** (`chat_completions_with`) para que
//! the suite is deterministic and **networkless**.

use serde_json::{json, Value};

/// Alias ​​meaning "the model is MegaDaemon" (full routing).
pub const MEGADAEMON_ALIASES: &[&str] = &["megadaemon", "auto", "default", "megadaemon/router"];

/// The canonical model (the alias meaning "full routing").
pub const MODELO_CANONICO: &str = "megadaemon";

/// Is this name an alias for "model is MegaDaemon"?
pub fn es_alias_megadaemon(m: &str) -> bool {
    let t = m.trim();
    if t.is_empty() {
        return false;
    }
    MEGADAEMON_ALIASES.iter().any(|a| a.eq_ignore_ascii_case(t))
}

/// **MODEL Traceability**: what the client asked for and what they really answered.
///
/// MEASURED (2026-11-23): the response said WHICH provider served
/// (`provider_id`) pero no decía qué pidió el cliente ⇒ con el alias
/// `megadaemon` el cliente creía estar hablando con "megadaemon" y de
/// MiniMax had actually spoken to him, without anyone knowing.
///
/// Añade al bloque `megadaemon`:
/// * `requested_model`: lo que pidió el cliente.
/// * `real_model`: el id del modelo que contestó.
/// * `substituted`: `true` si el que contestar **no** era el pedido
///   (con el alias `megadaemon` SIEMPRE es `true`: el alias no es un
///   modelo real, es el router).
pub fn anotar_traza(v: &mut Value, requested_model: &str) {
    let req = requested_model.trim();
    let real = v
        .pointer("/megadaemon/provider_id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let alias = es_alias_megadaemon(req);
    let sustituido = if real.is_empty() {
        false
    } else if alias {
        true
    } else {
        !real.eq_ignore_ascii_case(req)
    };
    if let Some(m) = v.get_mut("megadaemon").and_then(|m| m.as_object_mut()) {
        m.insert("requested_model".into(), json!(req));
        m.insert("real_model".into(), json!(real));
        m.insert("substituted".into(), json!(sustituido));
    }
}

/// Gateway error with its HTTP code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayError {
    pub status: u16,
    pub message: String,
    /// Etiqueta estable (`invalid_request`, `upstream`, …).
    pub kind: String,
}

impl GatewayError {
    /// Error 400 (invalid client request).
    pub fn bad(msg: impl Into<String>) -> Self {
        GatewayError {
            status: 400,
            message: msg.into(),
            kind: "invalid_request_error".to_string(),
        }
    }

    /// Error 502 (el proveedor falló).
    pub fn upstream(msg: impl Into<String>) -> Self {
        GatewayError {
            status: 502,
            message: msg.into(),
            kind: "upstream_error".to_string(),
        }
    }

    /// JSON body with OpenAI error form.
    pub fn to_json(&self) -> Value {
        json!({
            "error": {
                "message": self.message,
                "type": self.kind,
                "code": self.status,
            }
        })
    }
}

impl std::fmt::Display for GatewayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {}: {}", self.status, self.message)
    }
}

/// Conversation already parsed from an OpenAI request.
///
/// MEASURED (2026-11-28): el snapshot v16 (`da1cf89`) cambió `parse_messages`
/// to return this STRUCTURE instead of a tuple, but **never
/// definió**: el crate no compilaba (E0412, "cannot find type
/// `ParsedConversation`").  Aquí se define con los campos que los propios
/// tests del fichero ya exigían (`user_text`, `system`, `messages`).
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedConversation {
    /// El prompt de sistema, si el cliente lo mandó (`role` = system/developer).
    pub system: Option<String>,
    /// NORMALIZED messages, preserving the exchange of tools
    /// OpenAI (`assistant.tool_calls` + `tool_call_id`). El contenido
    /// multimodal se aplana a texto.
    pub messages: Vec<Value>,
    /// El texto del usuario (los trozos de usuario unidos con `\n\n`).
    ///
    /// It is what goes to the provider as a prompt: MEASURED, the previous version
    /// (`parse_messages` → tupla) mandaba exactamente estos trozos.
    pub user_text: String,
}

/// Extracts the prompt and system prompt from an OpenAI request.
///
/// Acepta:
/// * `content` como **string**;
/// * `content` como **array** de partes (`{"type":"text","text":"…"}`);
/// * roles `system`, `developer`, `user` y `assistant`.
///
/// v16: before the assistant was concatenated with the user and the model received
/// your own previous answer as if it had been said by the user.
pub fn parse_messages(messages: &Value) -> Result<ParsedConversation, GatewayError> {
    let arr = messages
        .as_array()
        .ok_or_else(|| GatewayError::bad("'messages' debe ser una lista"))?;
    if arr.is_empty() {
        return Err(GatewayError::bad("'messages' esta vacia"));
    }
    let mut system: Option<String> = None;
    let mut out: Vec<Value> = Vec::new();
    let mut user_parts: Vec<String> = Vec::new();
    for m in arr {
        let role = m
            .get("role")
            .and_then(|r| r.as_str())
            .unwrap_or("user")
            .trim()
            .to_lowercase();
        let content = content_to_text(m.get("content"));
        match role.as_str() {
            "system" | "developer" => {
                if !content.trim().is_empty() {
                    system = Some(content.clone());
                    out.push(json!({"role": "system", "content": content}));
                }
            }
            "user" | "assistant" | "tool" | "function" => {
                let tiene_llamadas = role == "assistant"
                    && (m.get("tool_calls").is_some() || m.get("function_call").is_some());
                let tiene_resultado = (role == "tool" && m.get("tool_call_id").is_some())
                    || (role == "function" && m.get("name").is_some());
                if content.trim().is_empty() && !tiene_llamadas && !tiene_resultado {
                    continue;
                }
                if role == "user" {
                    user_parts.push(content.clone());
                }
                let mut normalized = m.clone();
                normalized["role"] = json!(role);
                if m.get("content").is_some_and(Value::is_null) && tiene_llamadas {
                    normalized["content"] = Value::Null;
                } else {
                    normalized["content"] = json!(content);
                }
                out.push(normalized);
            }
            // Unknown role: Treated as user (as before).
            _ => {
                if !content.trim().is_empty() {
                    user_parts.push(content.clone());
                    out.push(json!({"role": "user", "content": content}));
                }
            }
        }
    }
    if out.is_empty() || user_parts.is_empty() {
        return Err(GatewayError::bad(
            "no hay ningun mensaje de usuario en 'messages'",
        ));
    }
    Ok(ParsedConversation {
        system,
        messages: out,
        user_text: user_parts.join("\n\n"),
    })
}

/// Convierte el `content` de un mensaje a texto plano.
///
/// Acepta string y array de partes (multimodal).
pub fn content_to_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| {
                if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                    Some(t.to_string())
                } else if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                    p.get("text")
                        .and_then(|t| t.as_str())
                        .map(|t| t.to_string())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Translates an OpenAI request to the MegaDaemon call and returns the
/// respuesta en **formato OpenAI**.
///
/// `model`:
///
/// * `"megadaemon"` (o alias) ⇒ **routing completo**: se pide el proveedor
/// default of the vault and, if it fails, it falls to the next one (the fallback already
///   lo hace `providers::execute_chat`).  **No** se llama a un proveedor
///   concreto.
/// * un id concreto (`"minimax-m3.1-flash"`, `"groq-free"`, ...) ⇒ ese
/// provider first, with the same backup cascade.
///
/// `tools`: se acepta y se registra; su ejecución la hace el proveedor si
/// lo soporta y, si no, la respuesta lo dice en `tools_used` (nunca se
/// finge que se usaron).
pub fn chat_completions(body: &Value) -> Result<Value, GatewayError> {
    // v16: la variante de producción (vault de disco + transporte real).
    let vault = crate::providers::load_vault();
    let transport = crate::providers::UreqTransport::default();
    let deps = crate::providers::ChatDeps::new(&vault, &transport);
    chat_completions_with(body, &deps)
}

/// Variante **inyectable** de [`chat_completions`].
///
/// v16: the gateway is tested without a network (same format, different vault).
/// The tools the CHAT offers the model (in OpenAI format), from the daemon's
/// own catalog: the ones that let it act (plan and run an objective,
/// delegate, read the state, look at the queue and the conversations).
///
/// MEASURED (2026-12-04): passing all 209 was impossible for the context of
/// the local engine; these are the ones a conversation needs to DO something.
pub fn tools_para_el_chat() -> Vec<Value> {
    const NOMBRES: &[&str] = &[
        "agent",
        "delegate",
        "job_queue",
        "task_queue",
        "alerts",
        "system_overview",
        "quota_status",
        "search_conversations",
        "list_conversations",
        "list_accounts",
        "conversation_stats",
    ];
    let defs = crate::mcp_ext::tool_definitions();
    let mut out = Vec::new();
    if let Some(arr) = defs.as_array() {
        for t in arr {
            let nombre = t.get("name").and_then(|n| n.as_str()).unwrap_or_default();
            if !NOMBRES.contains(&nombre) {
                continue;
            }
            out.push(json!({
                "type": "function",
                "function": {
                    "name": nombre,
                    "description": t.get("description").cloned().unwrap_or(Value::Null),
                    "parameters": t.get("inputSchema").cloned()
                        .unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
                },
            }));
        }
    }
    out
}

/// The name of a tool as the model wrote it, without the namespace some
/// models add.
///
/// MEASURED (2026-12-04, phone): the model answered
/// `{"tool": "functions.alerts", ...}`: with the prefix the name is not one
/// of the offered tools and the call was dropped.
fn normalizar_nombre_tool(nombre: &str) -> String {
    let n = nombre.trim();
    for prefijo in ["functions.", "tools.", "tool.", "default_api:"] {
        if let Some(resto) = n.strip_prefix(prefijo) {
            return resto.trim().to_string();
        }
    }
    n.to_string()
}

/// The tool call a model wrote as TEXT (for the models that do not speak
/// structured tool calling): the first balanced JSON object with a
/// `tool`/`name` that is one of the offered tools, and its arguments.
fn tool_call_de_texto(texto: &str, permitidos: &[String]) -> Option<(String, Value)> {
    let bytes = texto.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        let mut nivel = 0i32;
        let mut en_cadena = false;
        let mut escape = false;
        let mut fin: Option<usize> = None;
        for j in i..bytes.len() {
            let c = bytes[j];
            if en_cadena {
                if escape {
                    escape = false;
                } else if c == b'\\' {
                    escape = true;
                } else if c == b'"' {
                    en_cadena = false;
                }
                continue;
            }
            match c {
                b'"' => en_cadena = true,
                b'{' => nivel += 1,
                b'}' => {
                    nivel -= 1;
                    if nivel == 0 {
                        fin = Some(j + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(fin) = fin else { break };
        if let Ok(v) = serde_json::from_str::<Value>(&texto[i..fin]) {
            let nombre = normalizar_nombre_tool(
                v.get("tool")
                    .or_else(|| v.get("name"))
                    .and_then(|x| x.as_str())
                    .unwrap_or(""),
            );
            if !nombre.is_empty() && permitidos.iter().any(|p| p == &nombre) {
                let args = v
                    .get("arguments")
                    .or_else(|| v.get("args"))
                    .or_else(|| v.get("parameters"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                return Some((nombre, args));
            }
        }
        i = fin;
    }
    None
}

pub fn chat_completions_with(
    body: &Value,
    deps: &crate::providers::ChatDeps<'_>,
) -> Result<Value, GatewayError> {
    let model = body
        .get("model")
        .and_then(|m| m.as_str())
        .unwrap_or("megadaemon")
        .trim()
        .to_string();
    let conv = parse_messages(body.get("messages").unwrap_or(&Value::Null))?;
    // MEASURED (2026-11-28): `parse_messages` devuelve una ESTRUCTURA
    // (`ParsedConversation`), no una tupla como antes ⇒ el prompt y el
    // system salen de sus campos.  `user_text` es EXACTAMENTE lo que antes
    // devolvía la tupla (los trozos de usuario unidos con "\n\n"), así que
    // behavior toward the supplier does NOT change.
    let prompt = conv.user_text;
    let system = conv.system;
    let max_tokens = body.get("max_tokens").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let include_trace = body
        .get("include_trace")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let include_reasoning = body
        .get("include_reasoning")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // v16: `"megadaemon"` (y sus alias) ⇒ routing COMPLETO.  No se pide un
    // specific provider: let the waterfall decide.
    let requested = if MEGADAEMON_ALIASES
        .iter()
        .any(|a| a.eq_ignore_ascii_case(&model))
    {
        None
    } else {
        // MEASURED (2026-11-28): `execute_chat_with` pide `Option<&str>`, no
        // `Option<String>` ⇒ `Some(model.clone())` no compila (E0308).
        Some(model.as_str())
    };

    // MEASURED 2026-11-28 (CI run 46106444833, test `acepta_system_user_assistant`):
    // este camino mandaba al proveedor SÓLO `[system, user_text]` ⇒ el
    // assistant history was **LOST**: v16 stopped pasting it to the user
    // (good: the model no longer received its own response as if it had
    // said the user) but he did not keep it as his own turn either.  A
    // OpenAI client that sends 5 shifts expected the provider to see them.
    //
    // Now the **complete normalized** conversation is sent, just like before
    // hacía la ruta Gemini (`gemini_generate_content_con_modelo_with`): el
    // system goes first (the client's or, if not sent, the daemon's) and
    // Behind them are the turns with their role.
    let mut msgs: Vec<Value> = Vec::new();
    msgs.push(json!({
        "role": "system",
        "content": system
            .clone()
            .unwrap_or_else(|| crate::providers::default_re_system_prompt().to_string())
    }));
    for m in conv.messages.iter() {
        // `parse_messages` ya metió el system en `conv.messages` ⇒ no se
        // duplicate (the one above is the same).
        if m.get("role").and_then(|r| r.as_str()) == Some("system") {
            continue;
        }
        msgs.push(m.clone());
    }

    let tools: &[Value] = match body.get("tools") {
        Some(value) => value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| GatewayError::bad("'tools' debe ser una lista"))?,
        None => &[],
    };
    // MEASURED (2026-12-04, the boss: "the chat and the agent should be the same
    // same"): the chat did NOT pass any tools to the model, so it said
    // "I can't send messages" and the "tools" that the UI painted were prose
    // suya.  Con `usar_tools: true` el chat le da las tools del daemon (las
    // of the MCP, in OpenAI format) and EXECUTES the ones you request, returning the
    // result so that you answer with the real data.
    let quiere_tools = body
        .get("usar_tools")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tools_chat: Vec<Value> = if quiere_tools {
        tools_para_el_chat()
    } else {
        Vec::new()
    };
    let tools_efectivas: &[Value] = if tools_chat.is_empty() {
        tools
    } else {
        &tools_chat
    };
    // MEASURED (2026-12-04, el jefe: "estaba en espanol y luego se tradujo
    // solo"): the model answered in the language of whatever message it got,
    // so the same conversation changed language when a suggestion chip (in
    // English) was sent.  The rule is now explicit: answer in the language of
    // the LAST message of the user.
    if quiere_tools && system.is_none() {
        // MEASURED (2026-12-04, phone): a provider can DROP the `tools` field
        // silently (the model then says "I do not have that tool"), so the
        // list of the offered tools also travels in the system prompt: with
        // it the model can always write the call as text.
        let lista: String = tools_chat
            .iter()
            .filter_map(|t| {
                let f = t.get("function")?;
                let n = f.get("name")?.as_str()?;
                let d = f.get("description").and_then(|x| x.as_str()).unwrap_or("");
                Some(format!("- {}: {}", n, d))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let ejemplo = "{\"tool\": \"<name>\", \"arguments\": {}}";
        let contenido = format!(
            "You are MegaDaemon, the agent of the phone. Answer in the SAME language as the last message of the user (Spanish if they write in Spanish). You have tools: use them when the user asks for something that needs them, and answer with the real data they return. Do not invent tools that are not in the list. If you cannot use the tool-calling interface, answer ONLY with a JSON object like {} and nothing else: the daemon executes it and gives you the result.\n\nTools available:\n{}",
            ejemplo, lista
        );
        msgs.insert(0, json!({ "role": "system", "content": contenido }));
    }
    let mut res = crate::providers::execute_chat_con_tools_with(
        &prompt,
        requested,
        None,
        system.as_deref(),
        max_tokens,
        tools_efectivas,
        Some(&msgs),
        deps,
    );
    let mut tools_ejecutadas: Vec<Value> = Vec::new();
    // MEASURED (2026-12-04, phone): the default provider does NOT speak
    // structured tool calling, so the tools travel in the system prompt and
    // the model ANSWERED IN PROSE ("I do not have that tool").  The call it
    // writes as text is parsed here, so the chat is agentic with ANY model.
    let mut llamada_texto: Option<(String, Value)> = None;
    if res.tool_calls.is_empty() && quiere_tools && !tools_chat.is_empty() {
        let permitidos: Vec<String> = tools_chat
            .iter()
            .filter_map(|t| {
                t.get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(|n| n.as_str())
                    .map(|s| s.to_string())
            })
            .collect();
        llamada_texto = tool_call_de_texto(&res.reply, &permitidos);
    }
    if !res.tool_calls.is_empty() {
        // The model asked for tools: they are executed (one round) and the
        // result so that you answer with the truth.
        let mut msgs2 = msgs.clone();
        let mut calls = Vec::new();
        for tc in &res.tool_calls {
            calls.push(json!({
                "id": tc.id,
                "type": "function",
                "function": { "name": tc.name, "arguments": tc.arguments.to_string() },
            }));
        }
        msgs2.push(json!({
            "role": "assistant",
            "content": res.reply,
            "tool_calls": calls,
        }));
        for tc in &res.tool_calls {
            let salida = crate::mcp_ext::dispatch(&tc.name, &tc.arguments)
                .unwrap_or_else(|| json!({ "error": "unknown tool" }));
            tools_ejecutadas
                .push(json!({ "name": tc.name, "arguments": tc.arguments, "output": salida }));
            msgs2.push(json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "name": tc.name,
                "content": salida.to_string(),
            }));
        }
        res = crate::providers::execute_chat_con_tools_with(
            &prompt,
            requested,
            None,
            system.as_deref(),
            max_tokens,
            &[],
            Some(&msgs2),
            deps,
        );
    } else if let Some((nombre, args)) = llamada_texto {
        // The model wrote the call as TEXT: it is executed the same way and
        // the real output goes back so the answer carries data, not prose.
        let salida = crate::mcp_ext::dispatch(&nombre, &args)
            .unwrap_or_else(|| json!({ "error": "unknown tool" }));
        tools_ejecutadas.push(json!({ "name": nombre, "arguments": args, "output": salida }));
        let mut msgs2 = msgs.clone();
        msgs2.push(json!({ "role": "assistant", "content": res.reply }));
        msgs2.push(json!({
            "role": "user",
            "content": format!(
                "Tool result of {}: {}\n\nNow answer the user with the real data of that result (do not say that you do not have the tool).",
                nombre, salida
            ),
        }));
        res = crate::providers::execute_chat_con_tools_with(
            &prompt,
            requested,
            None,
            system.as_deref(),
            max_tokens,
            &[],
            Some(&msgs2),
            deps,
        );
    }

    // MEASURED (2026-11-27): el proveedor reporta tokens de entrada y de salida
    // por separado (`res.prompt_tokens`/`res.completion_tokens`); `tokens_used`
    // is the exit counter of LOCAL roads (SEERE), where
    // `completion_tokens` viene a 0 porque no hay `usage` del proveedor.
    // That is why whichever of the two is used: 0 = "does not say" (it is not
    // invent a number), but if there is real data, the real one is used.
    let completion_tokens = if res.completion_tokens > 0 {
        res.completion_tokens
    } else {
        res.tokens_used
    };
    let usage = json!({
        // INPUT tokens are not always reported by the provider; 0 = "not
        // says the supplier" (a number is not invented).
        "prompt_tokens": res.prompt_tokens,
        "completion_tokens": completion_tokens,
        "total_tokens": res.prompt_tokens + completion_tokens,
    });
    let mut message = json!({
        "role": "assistant",
        "content": res.reply,
    });
    if include_reasoning && !res.reasoning.trim().is_empty() {
        message["reasoning_content"] = Value::String(res.reasoning.clone());
    }
    if include_trace && !res.tools_used.is_empty() {
        message["megadaemon_tools_used"] = json!(res.tools_used);
    }
    // MEASURED (2026-12-04): the tools the chat REALLY executed (name,
    // arguments and output) travel with the answer, so the UI paints real
    // tools and not the model's prose.
    if !tools_ejecutadas.is_empty() {
        message["megadaemon_tools_executed"] = json!(tools_ejecutadas);
    }
    // MEASURED (2026-11-26, mobile): Provider tool calls are
    // They were returned as text and the client painted them instead of executing them.
    //
    // MEASURED (2026-11-27): If the provider CUT OFF the response (for
    // `max_tokens` o por filtro), el motivo REAL seAnnuncia como "stop" =>
    // the client (Antigravity) saw a response finished normally
    // when the end of the sentence was missing.  Now send the reason for the
    // supplier; If you don't say it, you fall into tool calls.
    let finish_reason = if !res.finish_reason.trim().is_empty() {
        res.finish_reason.clone()
    } else if res.tool_calls.is_empty() {
        "stop".to_string()
    } else {
        "tool_calls".to_string()
    };
    if !res.tool_calls.is_empty() {
        message["tool_calls"] = json!(res
            .tool_calls
            .iter()
            .map(|tc| json!({
                "id": tc.id,
                "type": "function",
                "function": {
                    "name": tc.name,
                    "arguments": tc.arguments.to_string(),
                }
            }))
            .collect::<Vec<_>>());
    }
    let mut out = json!({
        "id": format!("chatcmpl-mgd-{}", now_millis()),
        "object": "chat.completion",
        "created": now_secs(),
        // HONESTY (2026-11-22/23): 'model' says the model that **really**
        // answered, NOT the one the customer requested (before he returned the order and the
        // client would think he was talking to someone else).  The order travels in
        // 'megadaemon.requested_model' y 'megadaemon.substituted'.
        "model": if res.model_name.trim().is_empty() {
            model.clone()
        } else {
            res.model_name.clone()
        },
        "choices": [{
            "index": 0,
            "message": message,
            // MEASURED (2026-11-27): the REAL reason for the ending (not "stop" to
            // pelo): si el proveedor cortó por `max_tokens`, el cliente lo
            // look at the answer instead of believing it ended well.
            "finish_reason": finish_reason,
        }],
        "usage": usage,
    });

    if include_trace {
        // MegaDaemon's own traceability (opt-in: by default the
        // respuesta es OpenAI *pura*).
        out["megadaemon"] = json!({
            "provider_id": res.model_id,
            "provider_name": res.model_name,
            "vendor": res.vendor,
            "latency_ms": res.latency_ms,
            // What the customer requested and whether it was replaced (the gateway NOT
            // suplanta a nadie).
            "requested_model": model.clone(),
            "substituted": !res.model_id.eq_ignore_ascii_case(&model)
                && !MEGADAEMON_ALIASES
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(&model)),
            "fallback_used": res.fallback_used,
            "tokens_used": res.tokens_used,
            // v16: quién respondió y a quién se saltó (retirado, cuota en
            // pausa, sin credencial).  Sin esto el `fallback_used` no
            // It explained NOTHING of what happened.
            "provider_trace": res.provider_trace,
            // v16: quota status travels INSIDE the response.
            "quota": res.quota,
            // MEASURED (2026-11-28): how many standardized messages did the
            // petición (el `messages` de `ParsedConversation`).
            "mensajes": conv.messages.len(),
        });
    }

    Ok(out)
}

/// La misma respuesta de [`chat_completions_with`] pero con la
/// **trazabilidad del modelo** escrita (`requested_model`/`real_model`/
/// `substituted`).
pub fn chat_completions_con_traza(body: &Value) -> Result<Value, GatewayError> {
    let mut v = chat_completions(body)?;
    let requested = body
        .get("model")
        .and_then(|m| m.as_str())
        .unwrap_or(MODELO_CANONICO)
        .trim()
        .to_string();
    let requested = if requested.is_empty() {
        MODELO_CANONICO.to_string()
    } else {
        requested
    };
    anotar_traza(&mut v, &requested);
    Ok(v)
}

// =========================================================================
// GEMINI / BYOM: the language spoken by the Antigravity language server
// =========================================================================
//
// MEASURED 2026-11-22 (Samsung del usuario, binario `liblanguage_server.so`
// de 181.358.800 B, strings del binario):
//
//   * `google3/third_party/jetski/models/model_config/model_config.WithAllowBYOM`
//     ⇒ el "Bring Your Own Model" es el camino de los modelos personalizados.
//   * `google3/third_party/golang/google_golang_org/genai/v/v0/google/genai/genai.Models.generateContent`
//     ⇒ el language server habla el **protocolo Gemini** (`genai` SDK de Google),
//       NO el de OpenAI.
//   * `/v1internal:generateContent` y `/v1internal:streamGenerateContent`
//     ⇒ las rutas concretas que usa el proveedor `API_PROVIDER_GOOGLE_EVERGREEN`
// (the one that the GUI assigns to custom models).
//   * La GUI construye el modelo así (`main.js`, 9.902.890 B):
//     `{modelId: GOOGLE_GEMINI_INTERNAL_BYOM (=326),
//       apiProvider: API_PROVIDER_GOOGLE_EVERGREEN (=30),
//       chatModelName: <etiqueta>, modelName: <URL base>, maxTokens, modelFeatures}`
//     y lo manda al servidor con `JetboxWriteState`.
//
// ⇒ For Antigravity to **ALWAYS** use MegaDaemon, the gateway must
//   hablar ALSO el idioma de Antigravity.  OpenAI (`/v1/chat/completions`) se
// remains as is (it is what the rest of the clients use) and the
//   dialecto Gemini.

/// Gemini dialect routes that the gateway understands.
pub const GEMINI_GENERATE_PATH: &str = "/v1internal:generateContent";
/// Ruta del dialecto Gemini en modo *streaming* (SSE).
pub const GEMINI_STREAM_PATH: &str = "/v1internal:streamGenerateContent";
/// Prefijo `v1beta` (variante pública del SDK `genai`).
pub const GEMINI_V1BETA_PREFIX: &str = "/v1beta/models/";

/// Which Gemini route the customer has requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiRoute {
    /// The requested model (empty ⇒ "whatever", is decided by the router).
    pub model: String,
    /// ¿Es la variante de streaming (SSE)?
    pub stream: bool,
}

/// Recognizes a Gemini path and returns the model and mode.
///
/// Acepta:
/// * `/v1internal:generateContent`
/// * `/v1internal:streamGenerateContent`
/// * `/v1beta/models/{model}:generateContent`
/// * `/v1beta/models/{model}:streamGenerateContent`
/// Normalizes a Gemini path to canonical form (with two dots).
///
/// MEASURED (2026-11-24, S21 Ultra): Antigravity language server asks
/// las rutas Gemini **con barra** (`/v1internal/generateContent`) y nuestro
/// shim only recognized the shape with two dots ⇒ returned
/// `404 {"error":"the shim does not serve the path /v1internal/"}` ⇒ el LS se
/// gave up and the core exited with **exit 135**.
///
/// Normaliza:
/// * `/v1internal/generateContent`        ⇒ `/v1internal:generateContent`
/// * `/v1internal/streamGenerateContent`  ⇒ `/v1internal:streamGenerateContent`
/// * `/v1beta/models/<m>/generateContent` ⇒ `/v1beta/models/<m>:generateContent`
pub fn normalizar_ruta_gemini(p: &str) -> String {
    let mut s = p.to_string();
    if let Some(rest) = s.strip_prefix("/v1internal/") {
        if !rest.is_empty() && !rest.contains(':') && !rest.contains('/') {
            s = format!("/v1internal:{rest}");
        }
    }
    if let Some(cuerpo) = s.strip_prefix("/v1beta/models/") {
        if let Some(i) = cuerpo.rfind('/') {
            let (cabeza, cola) = cuerpo.split_at(i);
            let cola = &cola[1..];
            if !cola.is_empty() && !cola.contains(':') && !cola.contains('/') {
                s = format!("/v1beta/models/{cabeza}:{cola}");
            }
        }
    }
    s
}

pub fn gemini_route(path: &str) -> Option<GeminiRoute> {
    let p = normalizar_ruta_gemini(path.trim());
    let (rest, stream) = if let Some(r) = p.strip_suffix(":streamGenerateContent") {
        (r, true)
    } else if let Some(r) = p.strip_suffix(":generateContent") {
        (r, false)
    } else {
        return None;
    };
    let model = if let Some(m) = rest.strip_prefix(GEMINI_V1BETA_PREFIX) {
        m.to_string()
    } else if rest == "/v1internal" {
        String::new()
    } else {
        return None;
    };
    Some(GeminiRoute { model, stream })
}

/// Petición Gemini ya entendida.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeminiPrompt {
    /// User text (concatenated text parts).
    pub prompt: String,
    /// `systemInstruction` (si lo hay).
    pub system: Option<String>,
    /// `generationConfig.maxOutputTokens` (acotado).
    pub max_tokens: u32,
    /// Number of function declarations requested by the client (informative).
    pub tools_requested: usize,
    /// The client tools, already translated into OpenAI format.
    ///
    /// MEASURED (2026-11-26, móvil): el LS manda 18 `functionDeclarations`
    /// (`view_file`, `run_command`, …) y el proveedor SÓLO devuelve tool
    /// calls estructuradas si la petición lleva `tools`.
    pub tools: Vec<Value>,
    /// The customer's conversation, in OpenAI format (messages).
    ///
    /// MEASURED (2026-11-26, mobile): so the agent can CONTINUE
    /// after running a tool you have to call it back
    /// (`assistant.tool_calls`) y el resultado (`role:"tool"`), no sólo el
    /// texto.
    pub mensajes: Vec<Value>,
    /// ORIGINAL size of the prompt (before cropping).
    pub bytes_prompt: usize,
    /// ¿Se recortó el prompt por [`MAX_PROMPT_CHARS`]?
    pub truncado: bool,
}

/// Top of the prompt that leaves the gateway toward the provider.
///
/// MEASURED (2026-11-26, mobile): the language server sends the context
/// COMPLETO de la conversación: 758 KB en un solo POST (`b937b` bytes de
/// chunk).  Ningún proveedor aguanta eso (y el motor local SEERE tampoco):
/// you have to narrow it down.  The **tail** is preserved (the most recent is what
/// importa) y se deja constancia en la traza (`prompt_truncado`).
pub const MAX_PROMPT_CHARS: usize = 120_000;

/// The EFFECTIVE prompt budget of the gateway (characters).
///
/// MEASURED (2026-12-04): the budget was a constant (120.000).  Now the
/// knob `modelos.max_prompt_chars` decides it.
pub fn max_prompt_chars() -> usize {
    crate::effective_config::u64_de("modelos.max_prompt_chars", MAX_PROMPT_CHARS as u64) as usize
}

/// The EFFECTIVE ceiling of the output tokens asked to a model.
///
/// MEASURED (2026-12-04): the ceiling was the constant 32.768.  Now the
/// knob `modelos.max_output_tokens` decides it.
pub fn max_output_tokens() -> u32 {
    crate::effective_config::u64_de("modelos.max_output_tokens", 32_768).min(u32::MAX as u64) as u32
}

// ==================================================================
// ENVOLTORIO v1internal (MEASURED 2026-11-26, móvil)
// ==================================================================
//
// MEASURED (2026-11-26, mobile): REAL capture of language server traffic
// (`tcpdump -i lo -w` sobre el puerto 9090 del daemon):
//
// ```text
// POST /mda/<token>/v1internal:streamGenerateContent?alt=sse HTTP/1.1
// Host: 127.0.0.1:9090
// User-Agent: antigravity/hub/2.11.0 (aidev_client; os_type=linux; arch=arm64)
// Transfer-Encoding: chunked
// Content-Type: application/json
//
// {"project":"aicode-consumers","requestId":"agent/…",
//  "request":{"contents":[{"role":"user","parts":[{"text":"…"}]}]}}
// ```
//
// Y el esquema extraído del PROPIO `.so`
// (`tools/proto-schema/extraer_esquema.py`) confirma la forma:
//
// ```proto
// // google/internal/cloud/code/v1internal/prediction_service.proto
// message GenerateContentRequest {
//   string project = 1;
//   string request_id = 2;
//   google.cloud.aiplatform.master.GenerateContentRequest request = 3;
//   string model = 4;
//   ...
// }
// message GenerateContentResponse {
//   google.cloud.aiplatform.master.GenerateContentResponse response = 1;
//   string trace_id = 2;
//   ...
// }
// ```
//
// ⇒ el LS **NO** envía el `GenerateContentRequest` pelado: lo envía
// ENVUELTO en `request`.  Antes el gateway leía `contents` en la raíz, no
// lo encontraba y devolvía 502:
//
// ```text
// Run: attempt 1 failed (SHIM_PROXY_ERROR (code 502):
// Gemini gateway: 'contents' must be a list), retrying in 4s
// ```

/// ¿El cuerpo es el ENVOLTORIO v1internal (`GenerateContentRequest`)?
///
/// MEASURED (2026-11-26, móvil): el LS manda `{"project":…,"request":{…}}`.
pub fn es_envoltorio_v1internal(body: &Value) -> bool {
    body.get("request").map(|r| r.is_object()).unwrap_or(false)
}

/// The EFFECTIVE body of the Gemini petition: the inside of the wrapper.
///
/// If the body does not come wrapped (another customer speaks Gemini peeled), it
/// returns as is: the function is **total**.
pub fn cuerpo_gemini(body: &Value) -> &Value {
    match body.get("request") {
        Some(r) if r.is_object() => r,
        _ => body,
    }
}

/// The model requested by the BODY (the LS does not put it on the route).
///
/// MEASURED (2026-11-26, móvil): con `/v1internal:streamGenerateContent` la
/// ruta no nombra ningún modelo; el modelo va en `model` (envoltorio) o en
/// `request.model` (el interior).
pub fn modelo_del_cuerpo(body: &Value) -> Option<String> {
    let g = cuerpo_gemini(body);
    body.get("model")
        .or_else(|| g.get("model"))
        .and_then(|m| m.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The Gemini response with ONLY the proto fields.
///
/// MEASURED (2026-11-26): Go protojson **fails** before a field
/// desconocido ("unknown field") ⇒ nuestro bloque `megadaemon` (la
/// trazabilidad propia) NO puede viajar dentro de `response`.
pub fn gemini_solo_proto(v: &Value) -> Value {
    let mut out = json!({});
    for campo in [
        "candidates",
        "usageMetadata",
        "modelVersion",
        "promptFeedback",
    ] {
        if let Some(x) = v.get(campo) {
            out[campo] = x.clone();
        }
    }
    out
}

/// Envuelve la respuesta Gemini en el `GenerateContentResponse` de v1internal.
///
/// MEASURED (2026-11-26, mobile): without this envelope the LS does not find any
/// `candidate` ⇒ el chat se queda vacío aunque el proveedor haya contestado.
pub fn envolver_v1internal(gemini: &Value, trace_id: &str) -> Value {
    json!({
        "response": gemini_solo_proto(gemini),
        "traceId": trace_id,
    })
}

/// Convierte una petición Gemini (`genai`) en prompt + sistema.
///
/// It is **pure**: it does not touch the network (testable without anything).
pub fn gemini_prompt(body: &Value) -> Result<GeminiPrompt, GatewayError> {
    // MEASURED (2026-11-26, mobile): LS sends ENVELOPE v1internal ⇒
    // `contents` de verdad está en `request.contents`.
    let body = cuerpo_gemini(body);
    let contents = body
        .get("contents")
        .and_then(|c| c.as_array())
        .ok_or_else(|| GatewayError::bad("'contents' debe ser una lista"))?;
    let mut parts_out: Vec<String> = Vec::new();
    for c in contents {
        let role = c.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        // MEASURED (2026-11-26, mobile): the parts of a tool (the
        // call and its result) are also CONTENT: if they are only copied
        // the text ones, the local engine is left without knowing what the
        // herramienta.
        let texto = gemini_partes_completas(c.get("parts"));
        if texto.trim().is_empty() {
            continue;
        }
        if role == "user" {
            parts_out.push(texto);
        } else if role == "model" && !parts_out.is_empty() {
            // Model history: preserved as context.
            parts_out.push(texto);
        } else {
            parts_out.push(texto);
        }
    }
    if parts_out.is_empty() {
        return Err(GatewayError::bad("la petición Gemini no trae texto"));
    }
    let system = body
        .get("systemInstruction")
        .or_else(|| body.get("system_instruction"))
        .map(|s| gemini_partes(s.get("parts")))
        .filter(|s| !s.trim().is_empty());
    let max_tokens = body
        .pointer("/generationConfig/maxOutputTokens")
        .or_else(|| body.pointer("/generation_config/max_output_tokens"))
        .and_then(|v| v.as_u64())
        // MEASURED (2026-11-27): The default was 2,048 tokens.  with a model
        // that "thinks" (thinking), the budget is eaten up by reasoning
        // y la respuesta se corta A MEDIA FRASE ("The model cut off early in
        // its thinking — stopped mid-sentence"). Now the defect is the
        // same as the rest of the daemon uses (4.096) and, if the client does NOT
        // manda `maxOutputTokens`, se avisa en la traza (no se finge que el
        // modelo terminó bien).
        .unwrap_or(crate::providers::default_max_tokens_efectivo() as u64)
        .clamp(1, max_output_tokens().max(1) as u64) as u32;
    let tools_requested = body
        .get("tools")
        .and_then(|t| t.as_array())
        .map(|ts| {
            ts.iter()
                .map(|t| {
                    t.get("functionDeclarations")
                        .or_else(|| t.get("function_declarations"))
                        .and_then(|f| f.as_array())
                        .map(|f| f.len())
                        .unwrap_or(0)
                })
                .sum::<usize>()
        })
        .unwrap_or(0);
    // MEASURED (2026-11-26, mobile): LS tools translated into
    // OpenAI format (without them the provider does NOT return tool calls).
    let tools = tools_gemini_a_openai(body.get("tools"));
    // La conversación en formato OpenAI (con `assistant.tool_calls` y
    // `role:"tool"`), acotada al mismo tope.
    let mensajes = acotar_mensajes(
        gemini_a_mensajes_openai(&Value::Array(contents.clone())),
        max_prompt_chars(),
    );
    // MEASURED (2026-11-26, mobile): LS sends 758 KB of context.  HE
    // acota a [`MAX_PROMPT_CHARS`] conservando la COLA (lo más reciente) y
    // se deja constancia (`truncado`).
    let completo = parts_out.join("\n\n");
    let bytes_prompt = completo.chars().count();
    let (recortado, truncado) = if bytes_prompt > max_prompt_chars() {
        let cola: String = completo
            .chars()
            .skip(bytes_prompt - max_prompt_chars())
            .collect();
        (cola, true)
    } else {
        (completo, false)
    };
    Ok(GeminiPrompt {
        prompt: recortado,
        system,
        max_tokens,
        tools_requested,
        tools,
        mensajes,
        bytes_prompt,
        truncado,
    })
}

// ==================================================================
// HERRAMIENTAS (MEASURED 2026-11-26, móvil)
// ==================================================================
//
// MEASURED (2026-11-26, mobile): Antigravity's LS sends its tools
// en `tools[].functionDeclarations[]` con el dialecto `master.Schema` del
// proto `google/cloud/aiplatform/master/tool.proto`:
//
// ```json
// {"name":"view_file","description":"…",
//  "parameters":{"type":"OBJECT",
//                 "properties":{"AbsolutePath":{"type":"STRING","description":"…"}},
//                 "required":["AbsolutePath"]}}
// ```
//
// El enum `master.Type` (extraído del propio `.so`) es
// `TYPE_UNSPECIFIED|STRING|NUMBER|INTEGER|BOOLEAN|ARRAY|OBJECT|NULL` ⇒ los
// Types arrive in CAPITAL LETTERS and must be lowered for JSON Schema.
//
// Y el LS espera la llamada de vuelta como `functionCall` (el descriptor
// `master.FunctionCall` del binario define `name` + `args`, con `args` como
// `google.protobuf.Struct` ⇒ un objeto JSON plano):

/// Normaliza el tipo de `master.Type` a JSON Schema (minúsculas).
fn tipo_master_a_json_schema(t: &str) -> Option<&'static str> {
    match t.trim().to_ascii_uppercase().as_str() {
        "STRING" => Some("string"),
        "NUMBER" => Some("number"),
        "INTEGER" => Some("integer"),
        "BOOLEAN" => Some("boolean"),
        "ARRAY" => Some("array"),
        "OBJECT" => Some("object"),
        "NULL" => Some("null"),
        _ => None,
    }
}

/// Traduce un `master.Schema` a **JSON Schema** (el dialecto que entiende
/// un proveedor OpenAI-compatible).
///
/// **PURE** function (⇒ testable without anything).
pub fn schema_master_a_json_schema(v: &Value) -> Value {
    let obj = match v.as_object() {
        Some(o) => o,
        None => return v.clone(),
    };
    let mut out = serde_json::Map::new();
    let mut tipo: Option<&'static str> = None;
    let mut nullable = false;
    for (k, val) in obj {
        match k.as_str() {
            "type" => {
                if let Some(t) = val.as_str() {
                    tipo = tipo_master_a_json_schema(t);
                }
            }
            "nullable" => nullable = val.as_bool().unwrap_or(false),
            "properties" => {
                let mut props = serde_json::Map::new();
                if let Some(p) = val.as_object() {
                    for (nombre, sub) in p {
                        props.insert(nombre.clone(), schema_master_a_json_schema(sub));
                    }
                }
                out.insert("properties".to_string(), Value::Object(props));
            }
            "items" => {
                out.insert("items".to_string(), schema_master_a_json_schema(val));
            }
            "prefixItems" | "prefix_items" => {
                let arr = val
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(schema_master_a_json_schema)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                out.insert("prefixItems".to_string(), Value::Array(arr));
            }
            "oneOf" | "one_of" | "anyOf" | "any_of" | "allOf" | "all_of" => {
                let destino = match k.as_str() {
                    "oneOf" | "one_of" => "oneOf",
                    "anyOf" | "any_of" => "anyOf",
                    _ => "allOf",
                };
                let arr = val
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(schema_master_a_json_schema)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                out.insert(destino.to_string(), Value::Array(arr));
            }
            "not" => {
                out.insert("not".to_string(), schema_master_a_json_schema(val));
            }
            "additionalProperties" | "additional_properties" => {
                // En `master.Schema` es un Schema; en JSON Schema suele ser
                // a boolean.  If it is boolean, it is copied as is.
                if val.is_boolean() {
                    out.insert("additionalProperties".to_string(), val.clone());
                } else {
                    out.insert(
                        "additionalProperties".to_string(),
                        schema_master_a_json_schema(val),
                    );
                }
            }
            "additionalPropertiesSchema" | "additional_properties_schema" => {
                out.insert(
                    "additionalProperties".to_string(),
                    schema_master_a_json_schema(val),
                );
            }
            "$ref" | "ref" => {
                out.insert("$ref".to_string(), val.clone());
            }
            "$defs" | "defs" => {
                let mut defs = serde_json::Map::new();
                if let Some(d) = val.as_object() {
                    for (nombre, sub) in d {
                        defs.insert(nombre.clone(), schema_master_a_json_schema(sub));
                    }
                }
                out.insert("$defs".to_string(), Value::Object(defs));
            }
            "minItems" | "min_items" => {
                out.insert("minItems".to_string(), val.clone());
            }
            "maxItems" | "max_items" => {
                out.insert("maxItems".to_string(), val.clone());
            }
            "minLength" | "min_length" => {
                out.insert("minLength".to_string(), val.clone());
            }
            "maxLength" | "max_length" => {
                out.insert("maxLength".to_string(), val.clone());
            }
            // The rest is copied as is (JSON Schema supports extra fields:
            // `title`, `format`, `default`, `example`, `enum`, `pattern`,
            // `minimum`, `maximum`, `description`…).
            _ => {
                out.insert(k.clone(), val.clone());
            }
        }
    }
    if let Some(t) = tipo {
        if nullable {
            out.insert("type".to_string(), json!([t, "null"]));
        } else {
            out.insert("type".to_string(), json!(t));
        }
    }
    Value::Object(out)
}

/// Traduce las herramientas del cliente (dialecto Gemini `master`) al
/// formato **OpenAI** (`{type:"function",function:{…}}`).
///
/// MEASURED (2026-11-26, mobile): Provider ONLY returns tool calls
/// estructuradas si la petición lleva `tools`; sin ellas responde con su
/// protocolo de texto.  Función **PURO**.
pub fn tools_gemini_a_openai(tools: Option<&Value>) -> Vec<Value> {
    let arr = match tools.and_then(|t| t.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out: Vec<Value> = Vec::new();
    for t in arr {
        let decls = t
            .get("functionDeclarations")
            .or_else(|| t.get("function_declarations"))
            .and_then(|f| f.as_array());
        let Some(decls) = decls else { continue };
        for fd in decls {
            let name = fd
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let description = fd
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string();
            // `parametersJsonSchema` ya es JSON Schema; `parameters` es el
            // dialecto `master.Schema` y hay que bajarlo.
            let params = fd
                .get("parametersJsonSchema")
                .or_else(|| fd.get("parameters_json_schema"))
                .cloned()
                .or_else(|| fd.get("parameters").map(schema_master_a_json_schema))
                .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
            let mut f = json!({"name": name, "parameters": params});
            if !description.is_empty() {
                f["description"] = json!(description);
            }
            out.push(json!({"type": "function", "function": f}));
        }
    }
    out
}

/// The customer conversation in **OpenAI** format.
///
/// MEASURED (2026-11-26, mobile): for the agent to CONTINUE after executing
/// una herramienta hay que devolverle su llamada (`assistant.tool_calls`) y
/// el resultado (`role:"tool"`); si sólo se aplana el texto, el agente se
/// It remains unknown what the tool returned.
///
/// Función **PURO**.
pub fn gemini_a_mensajes_openai(contents: &Value) -> Vec<Value> {
    let arr = match contents.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out: Vec<Value> = Vec::new();
    // Último `id` de tool call por nombre: si el LS no devuelve el `id` en
    // el `functionResponse`, se empareja por nombre.
    let mut ultimo_id: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for c in arr {
        let role = c.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        let parts = c
            .get("parts")
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();
        let mut texto = String::new();
        let mut calls: Vec<Value> = Vec::new();
        let mut respuestas: Vec<Value> = Vec::new();
        for p in &parts {
            if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                texto.push_str(t);
                continue;
            }
            if let Some(fc) = p.get("functionCall").or_else(|| p.get("function_call")) {
                let name = fc
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let args = fc
                    .get("args")
                    .or_else(|| fc.get("arguments"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let id = fc
                    .get("id")
                    .and_then(|i| i.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("call_{}", calls.len() + 1));
                ultimo_id.insert(name.clone(), id.clone());
                calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": args.to_string(),
                    }
                }));
                continue;
            }
            if let Some(fr) = p
                .get("functionResponse")
                .or_else(|| p.get("function_response"))
            {
                let name = fr
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let id = fr
                    .get("id")
                    .and_then(|i| i.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| ultimo_id.get(&name).cloned().unwrap_or_default());
                let resp = fr.get("response").cloned().unwrap_or_else(|| json!({}));
                respuestas.push(json!({
                    "role": "tool",
                    "tool_call_id": id,
                    "content": resp.to_string(),
                }));
            }
        }
        // Orden OpenAI: el mensaje del modelo con sus `tool_calls` va
        // ANTES que los resultados (`role:"tool"`), y el texto del usuario
        // después.
        let hay_calls = !calls.is_empty();
        if hay_calls {
            let mut m = json!({
                "role": "assistant",
                "content": if texto.is_empty() { Value::Null } else { json!(texto) },
            });
            m["tool_calls"] = Value::Array(calls);
            out.push(m);
        }
        for r in respuestas {
            out.push(r);
        }
        if !hay_calls && !texto.is_empty() {
            if role == "model" {
                out.push(json!({"role": "assistant", "content": texto}));
            } else {
                out.push(json!({"role": "user", "content": texto}));
            }
        }
    }
    out
}

/// Limit the conversation to the top, keeping the **tail** (the most recent).
///
/// MEASURED (2026-11-26, mobile): LS sends 750 KB of context.  It is cut
/// in FRONT of older messages (same as flat prompt)
/// y se limpian los `role:"tool"` que se quedan sin su `assistant`.
pub fn acotar_mensajes(mensajes: Vec<Value>, tope: usize) -> Vec<Value> {
    fn largo(m: &Value) -> usize {
        m.get("content")
            .and_then(|c| c.as_str())
            .map(|s| s.chars().count())
            .unwrap_or(0)
    }
    let mut ms = mensajes;
    let mut total: usize = ms.iter().map(largo).sum();
    if total <= tope {
        return ms;
    }
    let mut i = 0;
    while total > tope && i < ms.len() {
        let l = largo(&ms[i]);
        if l == 0 {
            i += 1;
            continue;
        }
        let quitar = (total - tope).min(l);
        let s = ms[i]["content"].as_str().unwrap_or("").to_string();
        let nuevo: String = s.chars().skip(quitar).collect();
        total -= quitar;
        if nuevo.trim().is_empty() {
            ms.remove(i);
            continue;
        }
        ms[i]["content"] = json!(nuevo);
        i += 1;
    }
    limpiar_mensajes_huerfanos(ms)
}

/// Quita los mensajes `role:"tool"` cuyo `tool_call_id` no corresponde a
/// no live calls (⇒ the provider would reject them).
fn limpiar_mensajes_huerfanos(mensajes: Vec<Value>) -> Vec<Value> {
    let mut vivas: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<Value> = Vec::new();
    for m in mensajes {
        let rol = m.get("role").and_then(|r| r.as_str()).unwrap_or("");
        if rol == "assistant" {
            if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
                for tc in tcs {
                    if let Some(id) = tc.get("id").and_then(|i| i.as_str()) {
                        vivas.insert(id.to_string());
                    }
                }
            }
            out.push(m);
            continue;
        }
        if rol == "tool" {
            let id = m.get("tool_call_id").and_then(|i| i.as_str()).unwrap_or("");
            if id.is_empty() || !vivas.contains(id) {
                continue;
            }
            out.push(m);
            continue;
        }
        out.push(m);
    }
    out
}

/// Concatenates the parts of a Gemini content, INCLUDING the tool calls and
/// your results (as text) ⇒ the local engine (SEERE) also sees the
/// intercambio de herramientas.
fn gemini_partes_completas(parts: Option<&Value>) -> String {
    let arr = match parts.and_then(|p| p.as_array()) {
        Some(a) => a,
        None => return String::new(),
    };
    let mut out = String::new();
    for p in arr {
        if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
            out.push_str(t);
            continue;
        }
        if let Some(fc) = p.get("functionCall").or_else(|| p.get("function_call")) {
            let name = fc.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = fc
                .get("args")
                .or_else(|| fc.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            out.push_str(&format!(
                "\n[LLAMADA A LA HERRAMIENTA {}: {}]\n",
                name, args
            ));
            continue;
        }
        if let Some(fr) = p
            .get("functionResponse")
            .or_else(|| p.get("function_response"))
        {
            let name = fr.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let resp = fr.get("response").cloned().unwrap_or_else(|| json!({}));
            out.push_str(&format!(
                "\n[RESULTADO DE LA HERRAMIENTA {}: {}]\n",
                name, resp
            ));
        }
    }
    out
}

/// Concatenates the text parts of a Gemini content.
fn gemini_partes(parts: Option<&Value>) -> String {
    let arr = match parts.and_then(|p| p.as_array()) {
        Some(a) => a,
        None => return String::new(),
    };
    let mut out: Vec<String> = Vec::new();
    for p in arr {
        if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
    }
    // Las partes de un MISMO content se CONCATENAN (no se unen con '\n'):
    // la API de Gemini trata `parts` como trozos consecutivos del mismo
    // text, and each piece carries its own punctuation ('hello' + 'world' =
    // 'hola mundo').
    // MEASURED (2026-11-23): con '\n' el prompt salia 'hola \nmundo' y el
    // user's text arrived split into the model (red test
    // gemini_prompt_une_el_texto_y_separa_el_sistema).
    out.concat()
}

/// The model requested by the ROUTE (if the route names it).
///
/// `/v1internal:generateContent` ⇒ `None` (el router decide).
/// `/v1beta/models/gemini-2.5-pro:generateContent` ⇒ `Some("gemini-2.5-pro")`.
pub fn modelo_de_la_ruta(path: &str) -> Option<String> {
    let r = gemini_route(path)?;
    let m = r.model.trim().to_string();
    if m.is_empty() {
        None
    } else {
        Some(m)
    }
}

/// Executes a Gemini request against MegaDaemon's router and returns
/// la respuesta **en formato Gemini** (`candidates`/`usageMetadata`).
pub fn gemini_generate_content(body: &Value) -> Result<Value, GatewayError> {
    // v16: la variante de producción (vault de disco + transporte real).
    let vault = crate::providers::load_vault();
    let transport = crate::providers::UreqTransport::default();
    let deps = crate::providers::ChatDeps::new(&vault, &transport);
    gemini_generate_content_with(body, &deps)
}

/// Variante de [`gemini_generate_content`] que acepta la ruta Gemini (`.../models/<model>:generateContent`).
pub fn gemini_generate_content_for(path: &str, body: &Value) -> Result<Value, GatewayError> {
    let modelo = modelo_de_la_ruta(path);
    gemini_generate_content_con_modelo_for(path, body, modelo.as_deref())
}

/// Variante de [`gemini_stream_sse`] que acepta la ruta Gemini (`.../models/<model>:streamGenerateContent`).
pub fn gemini_stream_sse_for(path: &str, body: &Value) -> Result<String, GatewayError> {
    let modelo = modelo_de_la_ruta(path);
    gemini_stream_sse_con_modelo(path, body, modelo.as_deref())
}

/// Production variant with explicit **ordered model**.
///
/// `modelo = None` ⇒ decide el router (el alias canónico).
/// `modelo = Some("gemini-2.5-pro")` ⇒ ese modelo va PRIMERO en la
/// waterfall (with the same real *fallback*).
pub fn gemini_generate_content_con_modelo_for(
    path: &str,
    body: &Value,
    modelo: Option<&str>,
) -> Result<Value, GatewayError> {
    let vault = crate::providers::load_vault();
    let transport = crate::providers::UreqTransport::default();
    let deps = crate::providers::ChatDeps::new(&vault, &transport);
    gemini_generate_content_con_modelo_with(path, body, modelo, &deps)
}

/// Is the model ordered from ANY of the vault suppliers?
///
/// MEASURED (2026-11-26, mobile): LS orders models from **GOOGLE**
/// ("gemini-4-neon", "gemini-3.8-flash") who are not our suppliers.
/// If they are passed as is to the waterfall, it ignores them and starts through the
/// FIRST provider enabled (not by the canonical one) ⇒ the "canonical gateway"
/// It stopped being so.  An unknown model ⇒ canonical routing (and it remains
/// registrado igual en `requested_model`).
fn es_modelo_del_vault(vault: &crate::providers::ProviderVault, m: &str) -> bool {
    let t = m.trim();
    !t.is_empty() && vault.providers.iter().any(|p| p.id == t || p.model == t)
}

/// Variante **inyectable** de [`gemini_generate_content_con_modelo_for`].
pub fn gemini_generate_content_con_modelo_with(
    _path: &str,
    body: &Value,
    modelo: Option<&str>,
    deps: &crate::providers::ChatDeps<'_>,
) -> Result<Value, GatewayError> {
    let g = gemini_prompt(body)?;
    // An alias is NOT a model: let the router decide.
    // MEASURED (2026-11-26): a model that is NOT our supplier either
    // (LS asks for Google models) ⇒ canonical routing.
    let pedido = modelo
        .map(|m| m.trim())
        .filter(|m| !m.is_empty() && !es_alias_megadaemon(m))
        .filter(|m| es_modelo_del_vault(deps.vault, m));
    // MEASURED (2026-11-26, mobile): the conversation is passed ALREADY mounted (with the
    // system in front) so that the tool loop reaches the
    // proveedor: sin `tools` NO devuelve tool calls, y sin la conversación
    // the agent cannot CONTINUE after executing one.
    let mut msgs: Vec<Value> = Vec::new();
    if let Some(s) = g.system.as_deref() {
        if !s.trim().is_empty() {
            msgs.push(json!({"role": "system", "content": s}));
        }
    }
    let hay_conversacion = !g.mensajes.is_empty();
    msgs.extend(g.mensajes.iter().cloned());
    let res = crate::providers::execute_chat_con_tools_with(
        &g.prompt,
        pedido,
        None,
        g.system.as_deref(),
        g.max_tokens,
        &g.tools,
        if hay_conversacion { Some(&msgs) } else { None },
        deps,
    );
    let mut v = gemini_response(&res, g.tools_requested);
    // Clipping trace: the gateway cannot keep quiet that it clipped the
    // context (MEASURED 2026-11-26, mobile: LS sends 758 KB).
    if let Some(md) = v.get_mut("megadaemon").and_then(|x| x.as_object_mut()) {
        md.insert("prompt_bytes".to_string(), json!(g.bytes_prompt));
        md.insert("prompt_truncado".to_string(), json!(g.truncado));
    }
    let requested = modelo
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| MODELO_CANONICO.to_string());
    anotar_traza(&mut v, &requested);
    Ok(v)
}

/// Variante **inyectable** de [`gemini_generate_content`].
pub fn gemini_generate_content_with(
    body: &Value,
    deps: &crate::providers::ChatDeps<'_>,
) -> Result<Value, GatewayError> {
    gemini_generate_content_con_modelo_with("", body, None, deps)
}

/// Envoltorio de la respuesta de `providers::execute_chat` en forma Gemini.
fn gemini_response(res: &crate::providers::ChatResult, tools_requested: usize) -> Value {
    let mut parts: Vec<Value> = Vec::new();
    if !res.reply.trim().is_empty() || res.tool_calls.is_empty() {
        parts.push(json!({ "text": res.reply }));
    }
    // MEASURED (2026-11-26, mobile): without this part the Antigravity agent
    // It does NOT run the tool: it displays it as text.  The dialect is
    // del proto `master` (`FunctionCall{name, args}` con `args` como
    // `google.protobuf.Struct` ⇒ objeto JSON plano), NO el `args`/`arguments`
    // de los dialectos públicos.
    for tc in &res.tool_calls {
        let mut fc = json!({"name": tc.name, "args": tc.arguments});
        if !tc.id.is_empty() {
            fc["id"] = json!(tc.id);
        }
        parts.push(json!({ "functionCall": fc }));
    }
    if !res.reasoning.trim().is_empty() {
        parts.push(json!({ "text": res.reasoning, "thought": true }));
    }
    json!({
        "candidates": [{
            "content": {
                "role": "model",
                "parts": parts,
            },
            // MEASURED (2026-11-27): This was FIXED "STOP".  When the
            // proveedor cortaba la respuesta a media frase (por `max_tokens`,
            // by filter or by stream cut) the client received "STOP" and
            // there was no way to know why the ending was missing.  Now it comes out
            // el motivo REAL, traducido al vocabulario de Gemini.
            "finishReason": gemini_finish_reason(&res.finish_reason),
            "index": 0,
        }],
        "usageMetadata": {
            "promptTokenCount": 0,
            "candidatesTokenCount": res.tokens_used,
            "totalTokenCount": res.tokens_used,
        },
        // HONESTIDAD: `modelVersion` dice el modelo REAL que contestó.
        "modelVersion": if res.model_name.trim().is_empty() {
            "megadaemon".to_string()
        } else {
            res.model_name.clone()
        },
        // Trazabilidad propia (no rompe el formato Gemini).
        "megadaemon": {
            "provider_id": res.model_id,
            "provider_name": res.model_name,
            "vendor": res.vendor,
            "latency_ms": res.latency_ms,
            "fallback_used": res.fallback_used,
            "tools_requested": tools_requested,
            // v16: waterfall trace and quota status.
            "provider_trace": res.provider_trace,
            "quota": res.quota,
            // MEASURED (2026-11-26, mobile): The tool calls that are returned.
            "tool_calls": res.tool_calls.len(),
        }
    })
}

/// Traduce el `finish_reason` de OpenAI al vocabulario de Gemini.
///
/// MEASURED (2026-11-27): el dialecto Gemini **fijaba `STOP` a pelo**, así que
/// una respuesta cortada a media frase ("The model cut off early in its
/// thinking — stopped mid-sentence") was announced as finished with
/// normal and the client had no idea of ​​the cause.
///
/// * `length` ⇒ `MAX_TOKENS` (se agotó `max_tokens`: el corte es del límite).
/// * `content_filter` ⇒ `SAFETY` (lo cortó el filtro del proveedor).
/// * `tool_calls` ⇒ `STOP` (terminó pidiendo herramientas, no es un corte).
/// * vacío / desconocido ⇒ `STOP` (el proveedor no lo dijo: no se inventa).
pub fn gemini_finish_reason(finish_reason: &str) -> &'static str {
    match finish_reason.trim().to_ascii_lowercase().as_str() {
        "length" | "max_tokens" => "MAX_TOKENS",
        "content_filter" | "safety" | "recitation" => "SAFETY",
        _ => "STOP",
    }
}

/// *streaming* variant: returns the entire SSE body (a single_DATA_
///
/// with the entire response, because the daemon does not do fine streaming).
pub fn gemini_stream_sse(body: &Value) -> Result<String, GatewayError> {
    let v = gemini_generate_content(body)?;
    Ok(gemini_a_sse(&v))
}

/// *Streaming* variant with the **requested model** explicit.
pub fn gemini_stream_sse_con_modelo(
    path: &str,
    body: &Value,
    modelo: Option<&str>,
) -> Result<String, GatewayError> {
    let v = gemini_generate_content_con_modelo_for(path, body, modelo)?;
    Ok(gemini_a_sse(&v))
}

/// The frame (chunk) that is sent within a Gemini response.
fn gemini_chunk(v: &Value) -> Value {
    // MEASURED (2026-11-26, mobile): the plot was left ONLY with the text ⇒
    // las `functionCall` se perdían en el camino (el LS usa SSE).
    let parts = v["candidates"][0]["content"]["parts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    json!({
        "candidates": [{
            "content": { "role": "model", "parts": parts },
            // The REAL reason for the end (not bareback "STOP"): if the provider
            // cortó por `max_tokens`, el cliente lo ve en el stream.
            "finishReason": v["candidates"][0]["finishReason"]
                .as_str()
                .unwrap_or("STOP"),
            "index": 0,
        }],
        "modelVersion": MODELO_CANONICO,
        "megadaemon": v.get("megadaemon").cloned().unwrap_or(Value::Null),
    })
}

/// Converts a full Gemini response to the SSE body.
///
/// MEASURED (2026-11-23): el chunk SSE **no** llevaba la trazabilidad => en
/// streaming nadie sabia que modelo habia contestado.
pub fn gemini_a_sse(v: &Value) -> String {
    format!("data: {}\n\ndata: [DONE]\n\n", gemini_chunk(v))
}

/// SSE **with v1internal wrapper**: each frame is a
/// `GenerateContentResponse` de `v1internal` (con `response` dentro).
///
/// MEASURED (2026-11-26, móvil): el LS pide `?alt=sse` ⇒ espera tramas SSE
/// `data: {json}`.
///
/// **NO** se manda `data: [DONE]`: el backend real de Google con `alt=sse`
/// termina el flujo cerrando la conexión, y `[DONE]` no es un JSON válido ⇒ el
/// The client's protojson decoder would reject it.
pub fn gemini_a_sse_v1internal(v: &Value) -> String {
    let trama = envolver_v1internal(&gemini_chunk(v), "");
    format!("data: {trama}\n\n")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------
    // The tool call the model writes as TEXT
    // -----------------------------------------------------------------

    /// MEASURED (2026-12-04, phone): the default provider does not speak
    /// structured tool calling, so the model answered in prose ("I do not
    /// have that tool").  The call it writes as text has to be understood.
    #[test]
    fn la_llamada_de_tool_en_texto_se_entiende() {
        let permitidos = vec!["system_overview".to_string(), "alerts".to_string()];

        // 1) A fenced JSON object.
        let con_valla = "Here you go:\n```json\n{\"tool\": \"system_overview\", \"arguments\": {\"x\": 1}}\n```";
        let (n, a) = super::tool_call_de_texto(con_valla, &permitidos).expect("the fenced call");
        assert_eq!(n, "system_overview");
        assert_eq!(a["x"], serde_json::json!(1));

        // 2) A bare object with `name` and `args`.
        let desnudo = "{\"name\": \"alerts\", \"args\": {}}";
        let (n, _) = super::tool_call_de_texto(desnudo, &permitidos).expect("the bare call");
        assert_eq!(n, "alerts");

        // 3) Prose without a call, and a tool that is NOT offered.
        assert!(super::tool_call_de_texto("I cannot help with that.", &permitidos).is_none());
        assert!(super::tool_call_de_texto("{\"tool\": \"rm_rf\"}", &permitidos).is_none());

        // 4) The namespace some models add is NOT part of the name.
        let con_prefijo = "{\"tool\": \"functions.alerts\", \"arguments\": {}}";
        let (n, _) =
            super::tool_call_de_texto(con_prefijo, &permitidos).expect("the prefixed call");
        assert_eq!(n, "alerts");

        // 5) A nested object before the call does not break the scanner.
        let anidado = "{\"a\": {\"b\": 1}} y luego {\"tool\": \"alerts\"}";
        let (n, _) = super::tool_call_de_texto(anidado, &permitidos)
            .expect("the call after a nested object");
        assert_eq!(n, "alerts");
    }

    // -----------------------------------------------------------------
    // GEMINI / BYOM (Antigravity)
    // -----------------------------------------------------------------

    #[test]
    fn reconoce_las_rutas_gemini_del_language_server() {
        // MEASURED 2026-11-22: strings de `liblanguage_server.so`.
        let r = gemini_route("/v1internal:generateContent").unwrap();
        assert_eq!(r.model, "");
        assert!(!r.stream);

        let r = gemini_route("/v1internal:streamGenerateContent").unwrap();
        assert!(r.stream);

        let r = gemini_route("/v1beta/models/megadaemon:generateContent").unwrap();
        assert_eq!(r.model, "megadaemon");
        assert!(!r.stream);

        let r = gemini_route("/v1beta/models/megadaemon:streamGenerateContent").unwrap();
        assert_eq!(r.model, "megadaemon");
        assert!(r.stream);

        assert!(gemini_route("/v1/chat/completions").is_none());
        assert!(gemini_route("/v1internal:otraCosa").is_none());
        // MEASURED 2026-11-24 (mobile): the LS asks for the WITH BAR form.
        let barra = gemini_route("/v1internal/generateContent").expect("forma con barra");
        assert_eq!(barra.model, "");
        assert!(!barra.stream);
        let barra_stream =
            gemini_route("/v1internal/streamGenerateContent").expect("stream con barra");
        assert!(barra_stream.stream);
        let v1beta =
            gemini_route("/v1beta/models/megadaemon/generateContent").expect("v1beta con barra");
        assert_eq!(v1beta.model, "megadaemon");
        assert_eq!(
            normalizar_ruta_gemini("/v1internal/listModels"),
            "/v1internal:listModels"
        );
        // The catalog is served by the shim in both forms.
        assert!(crate::agyshim::dialecto_de("/v1internal/listModels").is_some());
        assert!(crate::agyshim::dialecto_de("/v1internal:listModels").is_some());
        assert!(crate::agyshim::dialecto_de("/v1internal/generateContent").is_some());
        assert!(crate::agyshim::dialecto_de("/v1internal:generateContent").is_some());
    }

    #[test]
    fn gemini_prompt_une_el_texto_y_separa_el_sistema() {
        let body = json!({
            "contents": [
                {"role": "user", "parts": [{"text": "hola "}, {"text": "mundo"}]},
                {"role": "model", "parts": [{"text": "respuesta previa"}]},
                {"role": "user", "parts": [{"text": "¿y ahora?"}]}
            ],
            "systemInstruction": {"parts": [{"text": "eres un agente"}]},
            "generationConfig": {"maxOutputTokens": 1234},
            "tools": [{"functionDeclarations": [{"name": "a"}, {"name": "b"}]}]
        });
        let g = gemini_prompt(&body).unwrap();
        // MEASURED (2026-11-23): the parts of a Gemini content come together with
        // "\n" (antes con " "), asi que el test no puede fijar el separador.
        assert!(g.prompt.contains("hola"));
        assert!(g.prompt.contains("mundo"));
        assert!(g.prompt.contains("respuesta previa"));
        assert_eq!(g.system.as_deref(), Some("eres un agente"));
        assert_eq!(g.max_tokens, 1234);
        assert_eq!(g.tools_requested, 2);
    }

    #[test]
    fn gemini_prompt_rechaza_peticiones_vacias() {
        assert!(gemini_prompt(&json!({})).is_err());
        assert!(gemini_prompt(&json!({"contents": []})).is_err());
        assert!(gemini_prompt(&json!({"contents": [{"role":"user","parts":[]}]})).is_err());
    }

    #[test]
    fn max_tokens_se_acota() {
        let body = json!({"contents":[{"role":"user","parts":[{"text":"x"}]}],
                          "generationConfig":{"maxOutputTokens": 999999}});
        let g = gemini_prompt(&body).unwrap();
        assert!(g.max_tokens <= max_output_tokens());
    }

    #[test]
    fn la_respuesta_gemini_tiene_forma_de_candidates() {
        let res = crate::providers::ChatResult {
            reply: "hola".to_string(),
            reasoning: String::new(),
            model_id: "minimax-m3.1-flash".to_string(),
            model_name: "MiniMax-M3.1-Flash".to_string(),
            vendor: "MiniMax".to_string(),
            latency_ms: 12.0,
            tokens_used: 7,
            // MEASURED (2026-11-27, CI 46074791216): faltaban los dos campos
            // que el proveedor parsea (E0063) => el build de TEST no
            // it compiled (the lib did).  Consistent with 'tokens_used'.
            prompt_tokens: 0,
            completion_tokens: 7,
            tools_used: Vec::new(),
            fallback_used: false,
            quota: None,
            provider_trace: Vec::new(),
            finish_reason: String::new(),
            tool_calls: Vec::new(),
        };
        let v = gemini_response(&res, 3);
        assert_eq!(v["candidates"][0]["content"]["parts"][0]["text"], "hola");
        assert_eq!(v["candidates"][0]["content"]["role"], "model");
        assert_eq!(v["candidates"][0]["finishReason"], "STOP");
        assert_eq!(v["usageMetadata"]["candidatesTokenCount"], 7);
        assert_eq!(v["megadaemon"]["provider_id"], "minimax-m3.1-flash");
        assert_eq!(v["megadaemon"]["tools_requested"], 3);
    }

    // -----------------------------------------------------------------
    // ENVOLTORIO v1internal (MEASURED 2026-11-26, móvil)
    // -----------------------------------------------------------------

    /// MEASURED (2026-11-26, mobile, actual capture of LS traffic with
    /// `tcpdump`): el LS manda la petición ENVUELTA en `request`.
    const CUERPO_V1INTERNAL: &str = r#"{
        "project": "aicode-consumers",
        "requestId": "agent/9dfa200c/1795662565867",
        "model": "gemini-4-neon",
        "request": {
            "contents": [{"role": "user", "parts": [{"text": "hola"}]}],
            "systemInstruction": {"parts": [{"text": "eres un agente"}]},
            "generationConfig": {"maxOutputTokens": 321},
            "tools": [{"functionDeclarations": [{"name": "a"}]}]
        }
    }"#;

    #[test]
    fn el_envoltorio_v1internal_se_reconoce_y_se_desenvuelve() {
        let body: Value = serde_json::from_str(CUERPO_V1INTERNAL).unwrap();
        assert!(es_envoltorio_v1internal(&body));
        assert!(!es_envoltorio_v1internal(&json!({"contents": []})));
        // The effective body is the INSIDE of the wrapper.
        assert_eq!(
            cuerpo_gemini(&body)["contents"][0]["parts"][0]["text"],
            "hola"
        );
        // MEASURED (2026-11-26, mobile): Previously this failed with
        // "'contents' debe ser una lista" (el `contents` de verdad está en
        // `request.contents`) ⇒ el LS veía un 502 y reintentaba 9 veces.
        let g = gemini_prompt(&body).unwrap();
        assert_eq!(g.prompt, "hola");
        assert_eq!(g.system.as_deref(), Some("eres un agente"));
        assert_eq!(g.max_tokens, 321);
        assert_eq!(g.tools_requested, 1);
    }

    #[test]
    fn el_modelo_del_cuerpo_se_lee_del_envoltorio() {
        let body: Value = serde_json::from_str(CUERPO_V1INTERNAL).unwrap();
        assert_eq!(modelo_del_cuerpo(&body).as_deref(), Some("gemini-4-neon"));
        assert_eq!(
            modelo_del_cuerpo(&json!({"request": {"model": "otro"}})).as_deref(),
            Some("otro")
        );
        assert!(modelo_del_cuerpo(&json!({})).is_none());
        // A bare Gemini petition (without packaging) is also fine.
        assert_eq!(
            modelo_del_cuerpo(&json!({"contents": [], "model": "x"})).as_deref(),
            Some("x")
        );
    }

    #[test]
    fn la_respuesta_se_envuelve_en_el_generatocontentresponse() {
        let res = crate::providers::ChatResult {
            reply: "hola".to_string(),
            reasoning: String::new(),
            model_id: "minimax-m3.1-flash".to_string(),
            model_name: "MiniMax-M3.1-Flash".to_string(),
            vendor: "MiniMax".to_string(),
            latency_ms: 12.0,
            tokens_used: 7,
            // MEASURED (2026-11-27, CI 46074791216): faltaban los dos campos
            // que el proveedor parsea (E0063) => el build de TEST no
            // it compiled (the lib did).  Consistent with 'tokens_used'.
            prompt_tokens: 0,
            completion_tokens: 7,
            tools_used: Vec::new(),
            fallback_used: false,
            quota: None,
            provider_trace: Vec::new(),
            finish_reason: String::new(),
            tool_calls: Vec::new(),
        };
        let v = gemini_response(&res, 3);
        let env = envolver_v1internal(&v, "trace-1");
        assert_eq!(env["traceId"], "trace-1");
        assert_eq!(
            env["response"]["candidates"][0]["content"]["parts"][0]["text"],
            "hola"
        );
        assert_eq!(env["response"]["usageMetadata"]["candidatesTokenCount"], 7);
        // MEASURED (2026-11-26): Go protojson fails with a field
        // desconocido ⇒ el bloque `megadaemon` NO puede ir dentro de
        // `response` (el LS lo rechazaría).
        assert!(env["response"].get("megadaemon").is_none());
    }

    #[test]
    fn el_sse_v1internal_es_una_trama_con_response_y_sin_done() {
        let res = crate::providers::ChatResult {
            reply: "hola".to_string(),
            reasoning: String::new(),
            model_id: "minimax-m3.1-flash".to_string(),
            model_name: "MiniMax-M3.1-Flash".to_string(),
            vendor: "MiniMax".to_string(),
            latency_ms: 12.0,
            tokens_used: 7,
            // MEASURED (2026-11-27, CI 46074791216): faltaban los dos campos
            // que el proveedor parsea (E0063) => el build de TEST no
            // it compiled (the lib did).  Consistent with 'tokens_used'.
            prompt_tokens: 0,
            completion_tokens: 7,
            tools_used: Vec::new(),
            fallback_used: false,
            quota: None,
            provider_trace: Vec::new(),
            finish_reason: String::new(),
            tool_calls: Vec::new(),
        };
        let v = gemini_response(&res, 0);
        let sse = gemini_a_sse_v1internal(&v);
        assert!(sse.starts_with("data: {"));
        assert!(sse.contains("\"response\""));
        assert!(sse.contains("hola"));
        // `[DONE]` no es JSON: el decodificador protojson del cliente lo
        // rechazaría.  Google con `alt=sse` termina el flujo al cerrar.
        assert!(!sse.contains("[DONE]"));
    }

    #[test]
    fn un_modelo_que_no_es_proveedor_va_al_routing_canonico() {
        let vault = crate::providers::ProviderVault {
            default_model: "local-seere".to_string(),
            providers: vec![crate::providers::ProviderEntry {
                id: "google-ai-studio".to_string(),
                name: "Google AI Studio".to_string(),
                vendor: "Google".to_string(),
                endpoint: "https://example.invalid/v1/chat/completions".to_string(),
                model: "gemini-3.8-flash".to_string(),
                api_key: String::new(),
                auth_type: "bearer".to_string(),
                tier: "free".to_string(),
                free_signup_url: String::new(),
                enabled: true,
                supports_reasoning: false,
                modo: String::new(),
            }],
        };
        assert!(es_modelo_del_vault(&vault, "google-ai-studio"));
        assert!(es_modelo_del_vault(&vault, "gemini-3.8-flash"));
        // MEASURED (2026-11-26, mobile): the LS asks for GOOGLE models that do not
        // they are our suppliers ⇒ canonical routing (not "the first
        // enabled"), which is what makes the gateway canonical.
        assert!(!es_modelo_del_vault(&vault, "gemini-4-neon"));
        assert!(!es_modelo_del_vault(&vault, ""));
    }

    #[test]
    fn un_prompt_enorme_se_recorta_conservando_la_cola() {
        // MEASURED (2026-11-26, mobile): LS sends 758 KB of context.
        let enorme = "a".repeat(max_prompt_chars() + 5_000) + "FINAL";
        let body = json!({
            "contents": [{"role": "user", "parts": [{"text": enorme}]}]
        });
        let g = gemini_prompt(&body).unwrap();
        assert!(g.truncado, "un prompt de 125k debe recortarse");
        assert_eq!(g.bytes_prompt, enorme.chars().count());
        assert!(g.prompt.chars().count() <= max_prompt_chars());
        // The COLA is preserved: the most recent.
        assert!(g.prompt.ends_with("FINAL"));
        // Un prompt normal NO se toca.
        let g2 = gemini_prompt(&json!({
            "contents": [{"role": "user", "parts": [{"text": "hola"}]}]
        }))
        .unwrap();
        assert!(!g2.truncado);
        assert_eq!(g2.bytes_prompt, 4);
    }

    #[test]
    fn alias_de_megadaemon_son_los_esperados() {
        assert!(MEGADAEMON_ALIASES.iter().any(|a| *a == "megadaemon"));
        assert!(MEGADAEMON_ALIASES.iter().any(|a| *a == "auto"));
    }

    #[test]
    fn parse_messages_separa_el_system_del_usuario() {
        let v = json!([
            {"role": "system", "content": "eres un agente"},
            {"role": "user", "content": "hola"}
        ]);
        let c = parse_messages(&v).unwrap();
        assert_eq!(c.user_text, "hola");
        assert_eq!(c.system.unwrap(), "eres un agente");
    }

    #[test]
    fn parse_messages_rechaza_listas_vacias_o_invalidas() {
        assert!(parse_messages(&json!([])).is_err());
        assert!(parse_messages(&json!("nope")).is_err());
        assert!(parse_messages(&json!([{"role":"system","content":"x"}])).is_err());
    }

    #[test]
    fn parse_messages_acepta_contenido_multimodal() {
        let v = json!([{"role":"user","content":[
            {"type":"text","text":"parte 1"},
            {"type":"text","text":"parte 2"}
        ]}]);
        let c = parse_messages(&v).unwrap();
        assert!(c.user_text.contains("parte 1") && c.user_text.contains("parte 2"));
    }

    #[test]
    fn parse_messages_conserva_el_rol_assistant() {
        let v = json!([
            {"role": "user", "content": "hola"},
            {"role": "assistant", "content": "buenas"},
            {"role": "user", "content": "mas"}
        ]);
        let c = parse_messages(&v).unwrap();
        assert_eq!(c.messages.len(), 3);
        assert_eq!(c.messages[1]["role"], "assistant");
        assert_eq!(c.user_text, "hola\n\nmas");
    }

    // ==================================================================
    // HERRAMIENTAS (MEASURED 2026-11-26, móvil)
    // ==================================================================

    /// The REAL dialect that the LS commands (captured from the mobile).
    const TOOLS_DEL_LS: &str = r#"[
      {"functionDeclarations":[
        {"name":"view_file",
         "description":"View the contents of a file.",
         "parameters":{"type":"OBJECT",
                       "properties":{
                         "AbsolutePath":{"type":"STRING","description":"Ruta"},
                         "StartLine":{"type":"INTEGER","description":"Linea"},
                         "toolAction":{"type":"STRING","description":"Accion"}},
                       "required":["AbsolutePath","toolAction"]}}]},
      {"functionDeclarations":[
        {"name":"run_command",
         "description":"PROPOSE a command.",
         "parameters":{"type":"OBJECT",
                       "properties":{"CommandLine":{"type":"STRING"}},
                       "required":["CommandLine"]}}]}
    ]"#;

    /// El ejemplo anterior, ya parseado (un `&str` con `json!` sería un
    /// *string*, no el array de herramientas).
    fn tools_del_ls() -> Value {
        serde_json::from_str::<Value>(TOOLS_DEL_LS).expect("el ejemplo es JSON valido")
    }

    #[test]
    fn las_tools_del_ls_se_traducen_al_formato_openai() {
        let tools = tools_gemini_a_openai(Some(&tools_del_ls()));
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["type"], "function");
        assert_eq!(tools[0]["function"]["name"], "view_file");
        // Los tipos de `master.Type` (MAYÚSCULAS) bajan a JSON Schema.
        assert_eq!(tools[0]["function"]["parameters"]["type"], "object");
        assert_eq!(
            tools[0]["function"]["parameters"]["properties"]["AbsolutePath"]["type"],
            "string"
        );
        assert_eq!(
            tools[0]["function"]["parameters"]["properties"]["StartLine"]["type"],
            "integer"
        );
        assert_eq!(
            tools[0]["function"]["parameters"]["required"][0],
            "AbsolutePath"
        );
        assert_eq!(tools[1]["function"]["name"], "run_command");
    }

    #[test]
    fn el_prompt_saca_las_tools_del_cuerpo() {
        let body = json!({
            "contents":[{"role":"user","parts":[{"text":"lee el fichero"}]}],
            "tools": tools_del_ls(),
        });
        let g = gemini_prompt(&body).unwrap();
        assert_eq!(g.tools_requested, 2);
        assert_eq!(g.tools.len(), 2);
        assert_eq!(g.tools[0]["function"]["name"], "view_file");
    }

    #[test]
    fn la_conversacion_lleva_la_llamada_y_su_resultado() {
        let contents = json!([
            {"role":"user","parts":[{"text":"lee el fichero"}]},
            {"role":"model","parts":[
                {"functionCall":{"id":"call_1","name":"view_file",
                                 "args":{"AbsolutePath":"/tmp/x"}}}
            ]},
            {"role":"user","parts":[
                {"functionResponse":{"id":"call_1","name":"view_file",
                                     "response":{"contenido":"hola"}}}
            ]}
        ]);
        let ms = gemini_a_mensajes_openai(&contents);
        assert_eq!(ms.len(), 3);
        assert_eq!(ms[0]["role"], "user");
        assert_eq!(ms[1]["role"], "assistant");
        assert_eq!(ms[1]["tool_calls"][0]["id"], "call_1");
        assert_eq!(ms[1]["tool_calls"][0]["function"]["name"], "view_file");
        // OpenAI arguments travel as JSON TEXT.
        assert!(ms[1]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap()
            .contains("AbsolutePath"));
        assert_eq!(ms[2]["role"], "tool");
        assert_eq!(ms[2]["tool_call_id"], "call_1");
        assert!(ms[2]["content"].as_str().unwrap().contains("hola"));
    }

    #[test]
    fn la_conversacion_se_acota_por_la_cola_y_no_deja_tools_huerfanas() {
        let contents = json!([
            {"role":"user","parts":[{"text":"a".repeat(500)}]},
            {"role":"model","parts":[
                {"functionCall":{"id":"call_1","name":"view_file","args":{}}}
            ]},
            {"role":"user","parts":[
                {"functionResponse":{"id":"call_1","name":"view_file","response":{}}}
            ]},
            {"role":"user","parts":[{"text":"z".repeat(500)}]},
        ]);
        let ms = acotar_mensajes(gemini_a_mensajes_openai(&contents), 600);
        // El total de texto cabe en el tope.
        let total: usize = ms
            .iter()
            .map(|m| {
                m.get("content")
                    .and_then(|c| c.as_str())
                    .unwrap_or("")
                    .chars()
                    .count()
            })
            .sum();
        assert!(total <= 600, "total={}", total);
        // Ningún `role:"tool"` sin su `assistant`.
        for m in &ms {
            if m["role"] == "tool" {
                let id = m["tool_call_id"].as_str().unwrap();
                assert!(
                    ms.iter().any(|a| a["role"] == "assistant"
                        && a["tool_calls"]
                            .as_array()
                            .map(|t| t.iter().any(|x| x["id"] == id))
                            .unwrap_or(false)),
                    "tool huerfana: {}",
                    id
                );
            }
        }
    }

    #[test]
    fn la_respuesta_emite_la_function_call_para_el_ls() {
        let res = crate::providers::ChatResult {
            reply: "voy a leerlo".to_string(),
            reasoning: String::new(),
            model_id: "minimax-m3.1-flash".to_string(),
            model_name: "MiniMax-M3.1-Flash".to_string(),
            vendor: "MiniMax".to_string(),
            latency_ms: 12.0,
            tokens_used: 7,
            // MEASURED (2026-11-27, CI 46074791216): faltaban los dos campos
            // que el proveedor parsea (E0063) => el build de TEST no
            // it compiled (the lib did).  Consistent with 'tokens_used'.
            prompt_tokens: 0,
            completion_tokens: 7,
            tools_used: vec!["provider_tool:view_file".to_string()],
            fallback_used: false,
            quota: None,
            provider_trace: Vec::new(),
            finish_reason: String::new(),
            tool_calls: vec![crate::providers::ParsedToolCall {
                id: "call_1".to_string(),
                name: "view_file".to_string(),
                arguments: json!({"AbsolutePath": "/tmp/x"}),
            }],
        };
        let v = gemini_response(&res, 1);
        let parts = v["candidates"][0]["content"]["parts"].as_array().unwrap();
        // The text is still there...
        assert_eq!(parts[0]["text"], "voy a leerlo");
        // ...y la llamada viaja como `functionCall` con `args` (el dialecto
        // `master.FunctionCall` del proto del LS: `name` + `args`).
        let fc = parts
            .iter()
            .find(|p| p.get("functionCall").is_some())
            .expect("debe haber functionCall");
        assert_eq!(fc["functionCall"]["name"], "view_file");
        assert_eq!(fc["functionCall"]["args"]["AbsolutePath"], "/tmp/x");
        assert_eq!(fc["functionCall"]["id"], "call_1");
        // Y el SSE NO se la pierde (el LS usa `alt=sse`).
        let sse = gemini_a_sse_v1internal(&v);
        assert!(sse.contains("functionCall"));
        assert!(sse.contains("view_file"));
    }
}
