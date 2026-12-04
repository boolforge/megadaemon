# FarisHijazi/cc-proxy

- URL: https://github.com/FarisHijazi/cc-proxy
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 363 files

Proxy local minimo que permite usar Claude Code con tu suscripcion de Claude y tu suscripcion de ChatGPT (Codex) **a la vez**, cambiando de una a otra en mitad de la conversacion. Tambien Kimi, Grok y Cursor.

## Que es

cc-proxy se pone delante de Claude Code, que ya habla la API de Anthropic, y enruta cada peticion segun el nombre del modelo: si pides un modelo Claude usa tu suscripcion de Claude (el login que Claude Code ya tiene, sin traducir nada y sin clave de API); si pides un modelo Codex usa tu suscripcion de ChatGPT a traves del login de Codex. La idea es que puedas dejar el modelo fuerte en un plan y el rapido en el otro, en la misma sesion, y cambiar cuando quieras.

## Stack

- Rust en src/ (126 ficheros) con axum, tokio, tower, hyper, reqwest, rustls con raices natives y webpki, tokio-tungstenite, tiktoken-rs (conteo de tokens), ratatui y crossterm (TUI), prost y flate2, jiff (fechas), uuid, rand, sha2, base64, tracing.
- Un paquete Python (pyproject.toml) que instala varios ejecutables: cc-proxy (lanzador), cc-proxy-traffic (lector de trafico), cc-proxy-ui, claude-account-router, claude-accounts, claude-model-picker, y los paquetes de sesion MCP y ACP.
- scripts/ (52 ficheros) contiene el proxy de cuentas (account_inject.py), que es quien posee las credenciales de Claude, y el fichero de precios oficiales de Anthropic (anthropic_prices.json), que es el mismo que lee el seguimiento de gasto.
- docs/ (70), tests/ (73), patches/ (15) para el router descargado.
- MIT.

## Arquitectura

src/lib.rs declara los modulos: anthropic (passthrough a la API de Anthropic), auth, config, fallback, inbound_auth, key_budget, logging, monitor, openai_compat, paths, project, provider, providers, registry, request_identity, retry, server, session, traffic y tui.

**src/auth.rs** define el contrato de almacenamiento: el trait AuthStorage con cargar, guardar, borrar y la ruta; y el trait Keychain con leer, escribir y borrar por servicio y cuenta, mas una implementacion Stub para tests. Es una abstraccion de dos niveles: donde se guarda y como se guarda.

**src/fallback.rs** es el failover por cuota entre cuentas de Claude, Codex, Cursor y otros backends. El proxy de cuentas (script externo) posee cada credencial de Claude y adjunta a la peticion de inferencia el grupo ordenado de cuentas en una cabecera dedicada (la cabecera del grupo) y la seccion de fallback del fichero de cuentas en otra cabecera (la cabecera de politica). Una peticion recorre una cadena para su modelo o, si no hay, para su familia; sin cadena configurada, un modelo Claude prueba cada cuenta en orden y luego el equivalente en Codex, y un modelo Codex prueba Codex y luego el equivalente Claude en cada cuenta. Cursor nunca es un paso por defecto: solo corre si una cadena configurada lo nombra.

**src/inbound_auth.rs** es la puerta de entrada opcional del propio proxy, desactivada salvo que se configure un token, precisamente porque el proxy puede escuchar en una direccion no-loopback. El modulo documenta por que no se puede usar solo la cabecera Authorization: el passthrough de Anthropic reenvia esa cabecera tal cual a api.anthropic.com, y lleva el token de suscripcion de Claude Code, de modo que exigir un token de proxy en la misma ranura obligaria a redefinir la variable de autenticacion del cliente y devolveria un 401 en la ruta de Claude.

**src/config.rs** distingue configuracion de archivo, de Codex, de Cursor, de autenticacion (con la opcion de que el token viva en un fichero aparte y no en el JSON) y de Gemini, mas un backend local compatible con OpenAI que esta desactivado salvo que se configure su URL base; el contexto local anunciado debe coincidir con el presupuesto configurado en el servidor de inferencia, y una anulacion invalida desactiva el backend en vez de anunciar un valor por defecto.

**src/key_budget.rs** estima lo que puede costar una peticion con una clave de API de consola, leyendo los precios oficiales del fichero de precios, con un margen del tokenizer del 30 por ciento (los modelos mas recientes cuentan mas tokens que el estimador generico) y una reserva de salida de 8192 tokens.

## Las tres mejores ideas

1. **Credenciales fuera del proceso, transmitidas por dos cabeceras con responsabilidades distintas.** La idea: el proceso que posee las credenciales de las cuentas es un script aparte; la peticion de inferencia lleva el grupo ordenado de cuentas en una cabecera y la politica de fallback en otra. El proceso principal nunca almacena ni escribe una credencial de cuenta. Por que es buena: separa el secreto de su consumidor, permite rotar cuentas sin reiniciar el proxy y hace que la politica de failover sea datos, no codigo. Donde esta: src/fallback.rs (las cabeceras del grupo y de la politica) y scripts/account_inject.py.

2. **Puerta de entrada separada de la cabecera que se reenvia tal cual.** La idea: el proxy tiene su propia autenticacion de entrada (token portador opcional en sus rutas) y aun asi no puede usar la cabecera Authorization de entrada, porque esa cabecera se reenvia verbatim al proveedor y lleva el token de suscripcion del cliente. Por que es buena: es un conflicto de ranuras de cabecera que solo se descubre cuando se lee el codigo de reenvio, y el repo lo documenta en vez de resolverlo a ojo. El mismo razonamiento aplica a cualquier passthrough de MegaDaemon (`rust-core/src/llm_gateway.rs`).

3. **Presupuesto de coste por peticion calculado con precios oficiales y margen documentado.** La idea: antes de gastar, el proxy estima el coste de la peticion leyendo una tabla de precios que es el mismo fichero que usa el seguimiento de gasto, con un margen explicito para el desajuste entre el estimador de tokens y la facturacion real, y una reserva de salida acotada porque la mayoria de turnos paran muy por debajo del maximo. Por que es buena: es un gate de gasto que se apoya en la fuente de verdad, no en un promedio. Donde esta: src/key_budget.rs (la carga de precios, el margen y el allowance) y scripts/anthropic_prices.json.

## Qué podría tomar MegaDaemon

- El **modelo de dos cabeceras (grupo de cuentas y politica)** encaja con `rust-core/src/providers.rs`, `provider_retry.rs` y `api_registry.rs`: en vez de que el daemon guarde credenciales de varias cuentas, un componente externo las posee y el daemon recibe solo el grupo y la politica. Es la version sana de la rotacion de cuentas de `rokartur/agent`, que aqui no gira cuentas del usuario sino backends configurables.
- La **puerta de entrada separada de la cabecera reenviada** es una leccion directa para `rust-core/src/llm_gateway.rs` y para `rust-core/src/antigravity_gateway.rs`: si reenvias la cabecera de autorizacion del cliente, no puedes usar esa ranura para tu propia autenticacion; hay que elegir otra ranura (por ejemplo una cabecera propia del daemon) y documentarlo.
- El **presupuesto de coste previo a la llamada** encaja con `rust-core/src/gasto_datos.rs` y `quota_guard.rs`: MegaDaemon ya mide el gasto, pero no lo usa para *impedir* una llamada cara; la idea es estimar antes y bloquear.

- **Puerto directo:** `src/auth.rs` (`AuthStorage`) -> `rust-core/src/secretos.rs`.
- **Puerto directo:** `src/inbound_auth.rs` (`require_auth`) -> `rust-core/src/api_key.rs`.
- **Puerto directo:** `src/key_budget.rs` (`rates`) -> `rust-core/src/price_table.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Zona gris de suscripciones, y aqui es el nucleo**: el producto enruta peticiones de Claude Code a la suscripcion de ChatGPT usando el login de Codex, y viceversa. Es usar un servicio de pago de una forma para la que no se contrato. Para MegaDaemon esto roza el area donde ya hay antecedentes (Antigravity). La idea de **separar credenciales de politica** si es sana y portable; la de **mezclar planes** no debe replicarse.
- **Proxy local que puede escuchar fuera de loopback**: el propio codigo lo reconoce y por eso ofrece la puerta de entrada, pero el modo abierto por defecto es un riesgo. En MegaDaemon, `rust-core/src/daemon_socket.rs` y `sqlite_mitm.rs` deben extremar el defaults.
- **Descargador de un binario externo**: el primer arranque descarga el router precompilado desde una release y comprueba su checksum. Eso es un canal de ejecucion remota que hay que tratar con la misma severidad que el resto (el repo lo hace, pero la cadena de confianza se apoya en GitHub).
- **Dependencia de scripts Python**: la logica sensible (cuentas, inyeccion de credenciales) vive en Python, no en Rust. Para MegaDaemon, que es Rust puro, esa parte no se porta a rust-core; el resto de ideas si.
- **Madurez**: 0 estrellas y 363 ficheros con 126 de codigo; el resto es documentacion y tests. Producto joven.
