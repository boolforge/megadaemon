# PhosphorosAletheia/Threadlamp

- URL: https://github.com/PhosphorosAletheia/Threadlamp
- License: MPL-2.0 | Language: JavaScript | Stars: 0 | Last push: 2026-12-03
- Size: 122 files

## Que es

Extension de Chrome (MV3, sin build step: JavaScript plano) que convierte una conversacion de ChatGPT en una sesion de trabajo persistente: cola de prompts, follow-ups encadenados, Logic Mode (el agente decide el nivel de razonamiento de su proxima respuesta) y heartbeats programados por conversacion. No usa API key: reutiliza la sesion y la cuota del propio ChatGPT. Para quien trabaja con un chat largo y quiere que no se quede parado esperando al humano.

## Stack

JavaScript puro sin empaquetador (package.json solo para tests y metadatos); Chrome Extension Manifest V3 (manifest.json); chrome.alarms para los heartbeats, chrome.storage para la cola persistente, Service Workers (background.js, queue-worker.js, heartbeat-worker.js, adaptive-worker.js, dashboard-worker.js, reconnect-worker.js, diagnostics-worker.js), un documento offscreen (offscreen.html / offscreen.js) para trabajo fuera del service worker, y un dashboard propio (dashboard.html / dashboard.js / dashboard.css). Un helper en Node (helper/server.js, helper/cli.js) sirve el dashboard en LAN por HTTPS autenticado. Tests con node:test en tests/*.test.js y tests/*.browser.js. La especificacion del protocolo esta en docs/LOGIC_MODE_PROTOCOL.md y docs/ADAPTIVE_REASONING.md.

## Arquitectura

Sistema de service workers con separacion estricta de contextos (Chrome mata los SW cuando no hacen nada, asi que cada responsabilidad vive en su propio fichero y su propio ciclo de vida):

- content.js - corre en la pagina de ChatGPT: inyecta los controles, detecta fin de respuesta, detecta limites de conversacion, captura errores y guarda checkpoints de recuperacion (saveUpdateCheckpoint, updateRecoveryMessage, reconnectUserHash, reconnectMessage).
- background.js - el service worker principal: configuracion, setConnection, normalizacion de la URL de proyecto, serializacion de operaciones de rollover (serializeRollover) y de peticiones pendientes (serializePendingRequest), y verificacion de que el remitente es una pestana de ChatGPT de confianza (isTrustedChatSender).
- queue-worker.js - cola de mensajes: un mensaje por turno automatico, con orden y persistencia.
- heartbeat-worker.js - chrome.alarms por conversacion; claimOwner implementa un lock de propietario para que dos pestanas no disparen el mismo heartbeat; adaptiveSchedule decide la siguiente cadencia.
- adaptive.js / adaptive-worker.js - Logic Mode: el agente lee las respuestas del dashboard y decide seguir, esperar, dormir o preguntar.
- dashboard.js / dashboard-worker.js - panel de control con el estado de cada conversacion.
- reconnect-worker.js - reconexion tras suspension o cierre de pestana.
- diagnostics-worker.js + diagnostics-schema.js + diagnostics/inspect-*.js - trazas estructuradas y guiones de inspeccion reproducibles.
- server-link.js / server-link-worker.js - enlace con un servidor de proyecto local (proof, ready, eventPrompt).
- helper/server.js + helper/lan-client.js - dashboard en LAN con HTTPS y login.
- docs/ - LOGIC_MODE_PROTOCOL.md documenta el protocolo de Logic Mode como especificacion.

## Las tres mejores ideas

1. **El worker serializa operaciones en curso antes de morir.** Como Chrome puede matar el service worker en cualquier momento, background.js mantiene serializeRollover y serializePendingRequest, y el content script guarda un checkpoint (saveUpdateCheckpoint) con un hash de reconexion (reconnectUserHash) que permite reanudar sin reenviar el prompt inicial. La idea (un checkpoint durable con hash de idempotencia por operacion) es transportable tal cual a un daemon que sobrevive reinicios.
2. **Lock de propietario por registro, no por memoria del worker.** heartbeat-worker.js -> claimOwner(records, record, request, sender, confirmIdle): el registro se escribe en almacenamiento y el claim se resuelve leyendo y escribiendo ese registro, asi que dos pestanas no pueden disparar el mismo heartbeat aunque el worker se reinicie entre medias. Es un patron de lease distribuido embebido en chrome.storage.
3. **El agente negocia su propio nivel de razonamiento leyendo el dashboard, sin llamar al proveedor.** El Logic Mode usa el texto de las respuestas del dashboard como canal de control: el resumen del agente se queda local, y las decisiones (seguir / esperar / preguntar / dormir) viajan dentro de la conversacion. Elimina una llamada LLM extra por turno.

## Qué podría tomar MegaDaemon

- rust-core/src/task_scheduler.rs + rust-core/src/job_queue.rs: MegaDaemon ya programa tareas; el claimOwner de heartbeat-worker.js es exactamente el lease que falta cuando varios workers del enjambre (el propio MegaDaemon tiene mesh.rs, peers.rs, coordination.rs) compiten por la misma tarea. Idea a portar: claim transaccional en SQLite con expiracion, en vez de marca en memoria.
- rust-core/src/agent_motor.rs + rust-core/src/meta_agent.rs: el Logic Mode es un meta-agente que decide el siguiente turno leyendo el estado del dashboard. MegaDaemon tiene meta_agent.rs; el protocolo de docs/LOGIC_MODE_PROTOCOL.md es un contrato de handshake entre motor y agente reutilizable tal cual (el protocolo, no el codigo).
- rust-core/src/agent_digest.rs: el dashboard resume sin llamar al proveedor; es el patron digest local que MegaDaemon ya tiene y que aqui se demuestra con una cola de reintentos.

Ganancia: turnos automaticos idempotentes que sobreviven a la muerte del worker y a reinicios del daemon, sin duplicar prompts ni perder la cola.

**Puerto directo:**
- `helper/server.js` -> `rust-core/src/task_scheduler.rs`
- `helper/lan-client.js` -> `rust-core/src/agent_motor.rs`

## Riesgos

- **Reutilizacion:** MPL-2.0. **Puerto directo por fichero**: el fichero copiado queda MPL-2.0 y se declara en el aviso de licencias del daemon.
- **Acoplamiento fuerte a la web de ChatGPT**: el README lo admite como limitacion beta ("depends on ChatGPT's web interface and English control labels"). Cualquier cambio en el DOM rompe la deteccion de fin de respuesta, el envio y el rollover. Para MegaDaemon es una idea, no una dependencia: usar el ACP y mcp_server.rs propios.
- **Riesgo de bucle infinito y gasto de cuota**: el encadenamiento automatico consume la cuota del usuario sin limite explicito. Si se replica, hace falta un presupuesto por sesion (MegaDaemon ya tiene quota_guard.rs y price_table.rs).
- **Documentacion de terceros**: el repo trae THIRD_PARTY_NOTICES.md y PRIVACY.md que hay que revisar antes de tomar cualquier decision de integracion.
