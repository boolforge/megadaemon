# sidnvy/Styx

- URL: https://github.com/sidnvy/Styx
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-30
- Size: 624 files

## Que es

Gateway MCP auto-alojado que conecta ChatGPT, Google Gemini y clientes MCP OAuth con tus dispositivos macOS, Windows, Linux y Android. La division es la clave del diseno: un **Gateway** (ingreso MCP, autenticacion y enrutado de dispositivos) y unos **Hosts** ligeros que corren de forma nativa en las maquinas que autorizas. Los dispositivos se conectan **hacia fuera** al Gateway, y cada Host decide localmente que capacidades tiene habilitadas. Hoy cubre: shell interactivo (exec_command, write_stdin), navegador con perfiles Chromium aislados, computer-use por el arbol de accesibilidad, y control de Android via un Host en Kotlin/JNI.

## Stack

Workspace Rust con crates en src/crates/: styx (binario), styx-core, styx-contracts (los contratos compartidos), styx-runtime (la logica) y styx-android. Dependencias: tokio, hyper, reqwest, rmcp (SDK MCP), rustls con aws-lc-rs, ed25519-dalek para identidad, spake2 (PAKE, emparejamiento), rcgen mas x509-parser (certificados para tuneles), jsonschema (validacion de configuracion), console e indicatif (CLI), dialoguer (preguntas), jni (Android), nix y rustix. Documentos clave: WORKSPACE.md (la estructura), VALIDATION.md (como se valida), THIRD_PARTY.md, AGENTS.md.

## Arquitectura

- src/crates/styx/src/setup.rs - la configuracion del rol: Role, Payload, Tunnel, Plugin, Answers, Failure, con owns_gateway, normalize_publisher_pin, deserialize_publisher_pin, publisher_default. El **publisher pin** es la clave de verificacion del binario del host: se fija al aprovisionar, no se negocia.
- src/crates/styx-runtime/src/gateway/public_mcp.rs - el endpoint MCP publico: PublicMcpConfig, PublicMcpStatus, RsaJwk, CachedJwks, PublicMcpError, con default_jwt_header, default_allowed_origins, validate, loopback_addr, valid_https_url, projection. Hay una lista de origenes permitidos y una validacion estricta de la URL.
- src/crates/styx-runtime/src/foreground/tunnel.rs - el tunel en primer plano: TunnelStatus, Connection, RequestObservation, Observation, Arguments, con record, observe_requests, request_observation, worker_error, validate.
- src/crates/styx-runtime/src/enrollment/service.rs - el emparejamiento: Invite, ShortInvite, Join, ServiceError, con status, decode, validate_request. El codigo corto se valida antes de tocar nada.
- src/crates/styx-runtime/src/management/native_join.rs - la incorporacion del host: JoinReport, JoinError, SelectedFeatures, Retained, con retryable y uncertain. Distingue "fallo reintentable" de "estado incierto".
- src/crates/styx-runtime/src/host/browser_extension/cdp_relay.rs - el puente con el navegador via extension: CdpSessionScope, TabGroupParkOutcome, TabDescriptor, ExtensionPeer, BrowserExtensionBridge, con claim_tab y snapshot_initial_tabs. El **claim de pestana** evita que dos sesiones compitan por la misma.
- src/crates/styx-runtime/src/platform/linux/association.rs - la integracion con systemd: ExecStartRow, UnitRow, AssociationManager, con get_session_by_pid, list_units_by_patterns, same_source.
- src/crates/styx-runtime/src/app.rs - la app: AppError, AppContainer, HostScope, Operation, Request, con publish_settings, host_settings, open, in_container, gateway_sibling.

## Las tres mejores ideas

1. **Los dispositivos se conectan hacia fuera; el Gateway nunca sondea la red local.** Es la decision de seguridad que hace viable todo lo demas: no hay que abrir puertos en el router, no hay que hacer NAT, y el Host puede exigir que el Gateway no haga nada hasta que el usuario lo autorice. Para MegaDaemon, que ya tiene un puente con el movil (adb_client.rs, android.rs), el patron "el movil mantiene la conexion y el servidor no la busca" es directamente aplicable y mas robusto.
2. **El publisher pin: la identidad del binario del host se fija al aprovisionar.** setup.rs -> publisher_pin y normalize_publisher_pin. Un host que no puede demostrar que lleva el binario esperado no se conecta. Es un control de integridad de cliente, que es la parte que casi siempre falta en los bridges.
3. **La topologia muchos-a-muchos con enrutado explicito por environment_id y aislamiento por llamante.** El README lo describe: una conversacion puede apuntar a varios Hosts mediante environment_id, y varias conversaciones concurrentes comparten un Host con perfiles de navegador aislados y leases de llamante independientes. El lease por llamante es lo que permite compartir un Host sin que una sesion pise a otra.

## Qué podría tomar MegaDaemon

- rust-core/src/movil.rs + rust-core/src/android.rs + rust-core/src/daemon_socket.rs: invertir el modelo de conexion (el movil mantiene la conexion, el servidor no busca al movil) elimina la necesidad de que el servidor sea alcanzable desde el movil y es mas robusto en redes domesticas.
- rust-core/src/service_identity.rs: el publisher pin como verificacion de integridad del par, y el emparejamiento con codigo corto validado (enrollment/service.rs).
- rust-core/src/mcp_server.rs: el enrutado por environment_id (un movil por cliente, un cliente por movil) con leases por llamante, que es lo que hace falta cuando varios agentes comparten el mismo dispositivo.
- rust-core/src/capability.rs / capacidades.rs: cada Host decide localmente que capacidades expone. El control de capacidades por lado (no solo por cliente) es el modelo correcto.

Ganancia: un puente con el movil que no depende de que el servidor sea alcanzable, con identidad verificada de ambos lados, enrutado explicito y aislamiento por llamante.

**Puerto directo:**
- `src/crates/styx/src/setup.rs` (`owns_gateway, normalize_publisher_pin, deserialize_publisher_pin) -> `rust-core/src/movil.rs`
- `src/crates/styx-runtime/src/gateway/public_mcp.rs` (`default_jwt_header, default_allowed_origins, validate) -> `rust-core/src/service_identity.rs`
- `src/crates/styx-runtime/src/foreground/tunnel.rs` (`record, session_diagnostic, observe_requests) -> `rust-core/src/mcp_server.rs`
- `src/crates/styx-runtime/src/enrollment/service.rs` (`status, code, invalid) -> `rust-core/src/capability.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Superficie de control remoto muy amplia**: shell, navegador, computer-use y control de Android accesibles desde un cliente remoto. Aunque haya OAuth y leases, un fallo de autorizacion equivale a ejecucion remota de codigo. Es la parte que hay que revisar linea a linea antes de sacar conclusiones.
- **Tuneles de terceros**: los tuneles publicos introducen un intermediario de confianza (Cloudflare, OpenAI). Hay que soportarlos, pero nunca hacerlos obligatorios.
- **Madurez**: 624 ficheros, 1 estrella, y un documento de "VALIDATION.md" que sugiere que el propio proyecto esta midiendo lo que demuestra. Tratar con cautela.
