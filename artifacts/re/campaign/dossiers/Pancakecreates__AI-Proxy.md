# Pancakecreates/AI-Proxy

- URL: https://github.com/Pancakecreates/AI-Proxy
- License: BSL-1.1 | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 145 files

Gateway local que expone la API de mensajes de Anthropic y la API de OpenAI/Codex **sobre los CLIs de IA ya instalados en tu maquina**, con version Node.js para el proxy y app de escritorio Tauri multiplataforma.

## Que es

AI Proxy traduce peticiones de clientes Anthropic y OpenAI/Codex a invocaciones de CLIs locales: Cognition Devin CLI, Google Antigravity (multi-cuenta), OpenCode, xAI Grok, OpenAI Codex (protocolo codex app-server), GitHub Copilot, Cursor, Cline, Mistral Vibe, Kimi, Hermes y cualquier agente ACP personalizado. La app de escritorio gestiona cuentas, cuotas en vivo, instalacion de runtimes y un historial SQLite con desglose de tokens y analitica de coste.

## Stack

- Nucleo del proxy en TypeScript/Node en src/ (12 ficheros): acp-client.ts, codex-client.ts, anthropic.ts, activity.ts, config.ts.
- Escritorio Tauri en desktop/ (119 ficheros): Rust con tauri, tao, wry, serde, dirs, raw-window-handle, windows-sys y tauri-winres; frontend React con Vite, Tailwind, lucide-react y clsx.
- ACP se habla como **JSON-RPC 2.0 persistente sobre stdio** contra el binario del CLI, con capability negotiation declarada por el cliente.
- Codex se habla con su propio protocolo (codex app-server) mediante un cliente separado.
- Sin licencia SPDX reconocible en la API de GitHub.

## Arquitectura

src/acp-client.ts es el cliente ACP generico: lanza el ejecutable del backend con sus argumentos, lee lineas de la salida estandar con un lector de interfaz, y mantiene la sesion JSON-RPC. src/codex-client.ts implementa el camino especifico de Codex con su propio formato de entrada (imagenes, texto) y su propio streaming. src/anthropic.ts es el servidor HTTP del gateway Anthropic (endpoint de mensajes, con y sin streaming SSE, mas keepalive periodico) y src/activity.ts es el traductor de la actividad del agente a eventos legibles, recortando cada clase de dato por separado. src/config.ts valida el conjunto de modos validos (bypass, accept-edits, smart, ask, plan), niveles de pensamiento, modos de velocidad, modos de mostrar herramientas y modos de proceso (in-process o daemon), y descubre los binarios de los runtimes probando variantes de nombre y Directorios de datos conocidos.

El escritorio se apoya en dos listeners HTTP: el gateway Anthropic en el puerto 8787 y el gateway OpenAI/Codex en el 8788, ambos configurables y combinables en el puerto principal.

## Las tres mejores ideas

1. **El prefijo del ID de modelo decide backend y cuenta.** La idea: el cliente pide un modelo cuyo identificador lleva un prefijo que selecciona el backend y, cuando procede, la cuenta concreta: agy- mas el id para una cuenta de Antigravity, oc-go, oc-free y oc para los modos de OpenCode, grok., codex., copilot., cursor., cline., mistral., kimi., hermes., y acp- mas el id para agentes ACP personalizados. Por que es buena: permite que muchos backends heterogeneos convivan en un unico endpoint sin configuracion adicional por cliente, y hace visible en el propio identificador que modelo se esta usando realmente. Donde esta: src/config.ts (las constantes de prefijos) y la tabla de backends del README.

2. **Suelo de silencio durante la ejecucion de herramientas, con keepalive aparte.** La idea: una herramienta larga (una compilacion o una suite de tests) puede no emitir nada durante minutos; el proxy no lo trata como error, define un suelo de inactividad de 30 minutos para la ejecucion de una herramienta, y envia keepalive cada 15 segundos para que los clientes intermedios no cierren la conexion. Por que es buena: separa dos problemas que se confunden (el agente esta trabajando y la conexion esta Sana) y evita tanto los timeouts falsos como la desconexion de proxies. Donde esta: el suelo de inactividad de herramienta y el intervalo de keepalive en src/acp-client.ts y src/codex-client.ts, y el keepalive en src/anthropic.ts.

3. **Presupuesto de caracteres por clase de dato de actividad.** La idea: al traducir la actividad del agente a texto, cada clase tiene su propio limite (detalle de herramienta, salida de herramienta, progreso), con recorte por campo y no un truncado global. Por que es buena: el contexto del modelo es el recurso escaso; recortar por clase conserva lo importante (el resultado) y sacrifica lo secundario (el progreso), en lugar de perder la cola del mensaje. Es la misma disciplina que necesita `rust-core/src/agent_digest.rs`.

## Qué podría tomar MegaDaemon

- El **enrutado por prefijo del ID de modelo** es el cambio mas barato y de mayor rendimiento para `rust-core/src/model_catalog.rs` y `model_options.rs`: un unico identificador que codifica proveedor, cuenta y modo, de forma que el cliente puede pedir lo que quiere sin reconfigurarse. Encaja con la idea de `provider_catalog.rs` y con la UI de `rust-core/src/webui.rs`.
- El **suelo de silencio con keepalive** encaja directamente con `rust-core/src/llm_gateway.rs`: un agente del lado de MegaDaemon puede estar mucho tiempo sin emitir (build en el movil, test largo) y el gateway debe distinguir ambos casos. El par con `rust-core/src/socket_heartbeat.rs`-style logic que ya tiene el daemon seria un unico mecanismo en vez de dos.
- El **recorte por clase de dato** es aplicable a `rust-core/src/agent_digest.rs` y a `rust-core/src/gasto_datos.rs`: el digest que se inyecta al modelo debe tener presupuestos distintos por tipo de contenido.

- **Puerto directo:** `src/config.ts` (`VALID_MODES`) -> `rust-core/src/provider_catalog.rs`.
- **Puerto directo:** `src/acp-client.ts` (`TOOL_IDLE_FLOOR_MS`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `src/activity.ts` (`TOOL_OUTPUT_MAX_CHARS`) -> `rust-core/src/contexto.rs`.

## Riesgos


- **Licencia BSL-1.1 (source-available)**: uso con condiciones y sin uso comercial hasta el cambio de licencia; no es puerto directo sin leer el fichero, y esas condiciones van al aviso de licencias del daemon.
- **Dependencia de CLIs de terceros**: el producto depende de binarios externos (Devin, Antigravity, OpenCode, Codex, Copilot, Cursor, Cline, Mistral, Kimi, Hermes) cuya interfaz ACP puede cambiar sin aviso. Para MegaDaemon, whose core ya esta acoplado a Antigravity (`antigravity_gateway.rs`, `antigravity_endpoint.rs`), asumir un ACP estable es un riesgo que ya se conoce: por eso existe `rust-core/src/protocol_acp/` con su propio `updates.rs`.
- **Multi-cuenta y cuotas en vivo**: el producto mantiene y consulta cuotas de varias cuentas. MegaDaemon ya tiene `rust-core/src/quota_guard.rs` y `gasto_datos.rs`; copiar la parte de credenciales de suscripcion multiplicaria el riesgo de baneo, que es un riesgo conocido y documentado en la memoria del proyecto.
- **Doble implementacion de gateway (Node y Tauri)**: mantener el proxy en Node y a la vez una app Tauri implica dos runtimes en la distribucion. MegaDaemon, binario Rust unico, no debe adoptar esto; solo la idea del prefijo y de los presupuestos.
- **Madurez**: 2 estrellas, push reciente y una app de escritorio de 119 ficheros. Las ideas son concretas y buenas; la solidez del conjunto no esta probada.
