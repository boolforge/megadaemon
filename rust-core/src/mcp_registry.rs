//! MegaDaemon v13.4 — Registro de servidores MCP: un namespace por servidor.
//!
//! Qué trae: el catalogo de servidores MCP del daemon, con tres reglas.
//!
//! 1. **Cada servidor anuncia sus herramientas en su propio namespace**: una
//!    herramienta se llama `namespace_herramienta` y, si el servidor no dice
//!    nada, el namespace es el nombre del servidor. Asi dos servidores que
//!    sirvan la misma herramienta no chocan.
//! 2. **La decision por herramienta es explicita**: `servidor__herramienta` ->
//!    permitir / preguntar / denegar. Lo que no esta listado cae en el valor
//!    por defecto, que es **preguntar** (fail-closed: lo que no se ha decidido,
//!    se pregunta).
//! 3. **El parser de la configuracion nombra la ruta exacta del fallo**
//!    (`mcpServers.mio.command: cannot be empty`), para que se pueda
//!    arreglar sin adivinar.
//!
//! De donde sale (puerto): `youssefvdel/bionichat`,
//! `crates/bionichat-core/src/registry.rs` (`Registry`, `ServerSpec`,
//! `parse_anthropic`). Ese repo es **AGPL-3.0**: no hay cesion de derechos
//! utilizable sin que el conjunto enlazado quede copyleft, asi que esto es una
//! **reimplementacion de la idea**, no una copia.
//!
//! Donde se usa en el daemon: `crate::mcp_ext` (las herramientas que el
//! daemon anuncia) y `crate::tool_policy` (la decision por herramienta).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

/// Decision por herramienta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Se permite.
    Allow,
    /// Se pregunta a la persona.
    Ask,
    /// Se deniega.
    Deny,
}

impl Decision {
    /// Etiqueta estable, para el recibo.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Ask => "ask",
            Self::Deny => "deny",
        }
    }
}

/// Como se habla con el servidor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    /// Proceso local: comando, argumentos y entorno.
    Stdio {
        /// Comando a ejecutar.
        command: String,
        /// Argumentos del comando.
        args: Vec<String>,
        /// Variables de entorno.
        env: BTreeMap<String, String>,
    },
    /// Servidor HTTP: url y cabeceras.
    Http {
        /// URL del servidor.
        url: String,
        /// Cabeceras de la peticion.
        headers: BTreeMap<String, String>,
    },
}

/// Un servidor MCP del catalogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSpec {
    /// Nombre del servidor.
    pub name: String,
    /// Namespace con el que se anuncian sus herramientas; por defecto, el
    /// nombre del servidor.
    pub namespace: Option<String>,
    /// Servidor integrado: no se puede quitar de la configuracion.
    pub builtin: bool,
    /// Transporte con el que se habla.
    pub transport: Transport,
}

impl ServerSpec {
    /// Namespace efectivo de las herramientas del servidor.
    #[must_use]
    pub fn namespace(&self) -> &str {
        self.namespace.as_deref().unwrap_or(&self.name)
    }

    /// Nombre anunciado de una herramienta: `namespace_herramienta`.
    #[must_use]
    pub fn advertised(&self, tool: &str) -> String {
        format!("{}_{tool}", self.namespace())
    }
}

/// El catalogo de servidores MCP.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    /// Version del formato del catalogo.
    pub version: u32,
    /// Servidores registrados.
    pub servers: Vec<ServerSpec>,
    /// Decisiones por herramienta: `servidor__herramienta`.
    pub policies: BTreeMap<String, Decision>,
}

impl Registry {
    /// Catalogo vacio, en la version 1 del formato.
    #[must_use]
    pub fn new() -> Self {
        Self {
            version: 1,
            servers: Vec::new(),
            policies: BTreeMap::new(),
        }
    }

    /// Fija la decision de una herramienta.
    pub fn set_policy(&mut self, server: &str, tool: &str, decision: Decision) {
        self.policies.insert(format!("{server}__{tool}"), decision);
    }

    /// Decision de una herramienta. Lo que no esta listado **se pregunta**.
    #[must_use]
    pub fn policy(&self, server: &str, tool: &str) -> Decision {
        self.policies
            .get(&format!("{server}__{tool}"))
            .copied()
            .unwrap_or(Decision::Ask)
    }

    /// Busca un servidor por nombre.
    #[must_use]
    pub fn server(&self, name: &str) -> Option<&ServerSpec> {
        self.servers.iter().find(|spec| spec.name == name)
    }

    /// Anade un servidor. Devuelve `false` si el nombre ya estaba en uso
    /// (no se pisa un servidor que ya existe).
    pub fn upsert(&mut self, spec: ServerSpec) -> bool {
        if self.server(&spec.name).is_some() {
            return false;
        }
        self.servers.push(spec);
        true
    }
}

/// Lee la configuracion de servidores MCP en JSON.
///
/// Formato aceptado: `{"mcpServers": {"nombre": {"command": ..., "args": [...],
/// "env": {...}} | {"url": ..., "headers": {...}}}}`. Cada fallo dice **la ruta
/// exacta** del problema.
pub fn parse_mcp_servers(input: &str) -> Result<Vec<ServerSpec>, String> {
    let root: Value = serde_json::from_str(input).map_err(|e| {
        format!(
            "JSON invalido (linea {}, columna {}): {e}",
            e.line(),
            e.column()
        )
    })?;
    let servers = root
        .get("mcpServers")
        .ok_or("raiz: falta el objeto mcpServers")?
        .as_object()
        .ok_or("mcpServers: se esperaba un objeto")?;
    if servers.is_empty() {
        return Err("mcpServers: no hay ningun servidor definido".to_string());
    }

    let mut specs = Vec::with_capacity(servers.len());
    for (name, entry) in servers {
        let name = name.trim();
        if name.is_empty() {
            return Err("mcpServers: el nombre del servidor no puede estar vacio".to_string());
        }
        let at = format!("mcpServers.{name}");
        let entry = entry
            .as_object()
            .ok_or_else(|| format!("{at}: se esperaba un objeto"))?;

        let transport = match (entry.get("command"), entry.get("url")) {
            (Some(command), None) => {
                let command = command
                    .as_str()
                    .ok_or_else(|| format!("{at}.command: se esperaba una cadena"))?
                    .trim()
                    .to_string();
                if command.is_empty() {
                    return Err(format!("{at}.command: no puede estar vacio"));
                }
                Transport::Stdio {
                    command,
                    args: string_list(entry.get("args"), &format!("{at}.args"))?,
                    env: string_map(entry.get("env"), &format!("{at}.env"))?,
                }
            }
            (None, Some(url)) => {
                let url = url
                    .as_str()
                    .ok_or_else(|| format!("{at}.url: se esperaba una cadena"))?
                    .trim()
                    .to_string();
                if url.is_empty() {
                    return Err(format!("{at}.url: no puede estar vacio"));
                }
                Transport::Http {
                    url,
                    headers: string_map(entry.get("headers"), &format!("{at}.headers"))?,
                }
            }
            (None, None) => {
                return Err(format!("{at}: falta command (stdio) o url (http)"));
            }
            (Some(_), Some(_)) => {
                return Err(format!("{at}: command y url son excluyentes"));
            }
        };

        specs.push(ServerSpec {
            name: name.to_string(),
            namespace: entry
                .get("namespace")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            builtin: entry
                .get("builtin")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            transport,
        });
    }
    Ok(specs)
}

fn string_list(value: Option<&Value>, at: &str) -> Result<Vec<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("{at}: se esperaba una lista de cadenas"))
            })
            .collect(),
        Some(_) => Err(format!("{at}: se esperaba una lista de cadenas")),
    }
}

fn string_map(value: Option<&Value>, at: &str) -> Result<BTreeMap<String, String>, String> {
    match value {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(Value::Object(items)) => {
            let mut map = BTreeMap::new();
            for (key, item) in items {
                let text = item
                    .as_str()
                    .ok_or_else(|| format!("{at}.{key}: se esperaba una cadena"))?;
                map.insert(key.clone(), text.to_string());
            }
            Ok(map)
        }
        Some(_) => Err(format!("{at}: se esperaba un objeto")),
    }
}

/// API publica en JSON: el catalogo y sus decisiones, o el motivo del fallo.
#[must_use]
pub fn registry_json(registry: &Registry) -> Value {
    let servers: Vec<Value> = registry
        .servers
        .iter()
        .map(|spec| {
            let transport = match &spec.transport {
                Transport::Stdio { command, args, env } => json!({
                    "tipo": "stdio", "command": command, "args": args,
                    "env": env.iter().map(|(k, v)| json!({ "clave": k, "valor": v })).collect::<Vec<_>>(),
                }),
                Transport::Http { url, headers } => json!({
                    "tipo": "http", "url": url,
                    "headers": headers.iter().map(|(k, v)| json!({ "clave": k, "valor": v })).collect::<Vec<_>>(),
                }),
            };
            json!({
                "name": spec.name,
                "namespace": spec.namespace(),
                "builtin": spec.builtin,
                "transport": transport,
            })
        })
        .collect();
    let policies: Vec<Value> = registry
        .policies
        .iter()
        .map(|(key, decision)| json!({ "herramienta": key, "decision": decision.as_str() }))
        .collect();
    json!({
        "ok": true,
        "version": registry.version,
        "servers": servers,
        "policies": policies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> ServerSpec {
        ServerSpec {
            name: name.to_string(),
            namespace: None,
            builtin: false,
            transport: Transport::Stdio {
                command: "servidor".to_string(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
        }
    }

    #[test]
    fn the_namespace_defaults_to_the_server_name() {
        let server = spec("context7");
        assert_eq!(server.namespace(), "context7");
        assert_eq!(server.advertised("query-docs"), "context7_query-docs");
    }

    #[test]
    fn an_explicit_namespace_wins() {
        let mut server = spec("context7");
        server.namespace = Some("core".to_string());
        assert_eq!(server.namespace(), "core");
        assert_eq!(server.advertised("read"), "core_read");
    }

    #[test]
    fn an_unlisted_tool_is_asked_not_allowed() {
        let mut registry = Registry::new();
        registry.set_policy("context7", "query-docs", Decision::Allow);
        assert_eq!(registry.policy("context7", "query-docs"), Decision::Allow);
        assert_eq!(
            registry.policy("context7", "otra"),
            Decision::Ask,
            "lo que no se ha decidido, se pregunta"
        );
        assert_eq!(registry.policy("otro", "query-docs"), Decision::Ask);
    }

    #[test]
    fn a_duplicate_server_name_is_not_overwritten() {
        let mut registry = Registry::new();
        assert!(registry.upsert(spec("a")));
        assert!(!registry.upsert(spec("a")));
        assert_eq!(registry.servers.len(), 1);
    }

    #[test]
    fn the_parser_reads_the_two_transports() {
        let input = r#"{"mcpServers":{"local":{"command":"node","args":["s.js"],"env":{"A":"1"}},
            "remoto":{"url":"https://ejemplo/mcp","headers":{"X":"1"}}}}"#;
        let specs = parse_mcp_servers(input).expect("configuracion valida");
        assert_eq!(specs.len(), 2);
        let local = specs.iter().find(|s| s.name == "local").expect("local");
        assert!(matches!(local.transport, Transport::Stdio { .. }));
        let remoto = specs.iter().find(|s| s.name == "remoto").expect("remoto");
        assert!(matches!(remoto.transport, Transport::Http { .. }));
    }

    #[test]
    fn the_parser_names_the_exact_path_of_the_failure() {
        let error = parse_mcp_servers(r#"{"mcpServers":{"mio":{"command":"  "}}}"#)
            .expect_err("comando vacio");
        assert!(error.contains("mcpServers.mio.command"), "{error}");

        let error = parse_mcp_servers(r#"{"mcpServers":{}}"#).expect_err("sin servidores");
        assert!(error.contains("mcpServers"), "{error}");

        let error = parse_mcp_servers("{}").expect_err("sin mcpServers");
        assert!(error.contains("mcpServers"), "{error}");

        let error = parse_mcp_servers("no es json").expect_err("json invalido");
        assert!(error.contains("JSON invalido"), "{error}");
    }
}
