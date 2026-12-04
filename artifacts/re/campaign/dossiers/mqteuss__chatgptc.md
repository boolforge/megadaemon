# mqteuss/chatgptc

- URL: https://github.com/mqteuss/chatgptc
- License: unknown (sin LICENSE en el arbol) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 116 files

Agente MCP local de escritorio: servidor MCP + terminal embebida (PTY) + herramientas de ficheros, git, navegador y parche, con panel de auditoria y aprobaciones. La descripcion del autor es literalmente "agente mcp local".

## Que es

Una app de escritorio (Tauri + React) que expone un agente local como **servidor MCP**, con terminal embebida real (PTY), operaciones de sistema de ficheros, motor de git, un build engine, un motor de contexto y una cola de tareas. Todo el estado vive en SQLite y hay un registro de auditoria de cada accion.

## Stack

- Backend Rust en src-tauri/: tauri, rmcp (SDK oficial de MCP en Rust), axum (HTTP), tokio y tokio-util, rusqlite (persistencia), portable-pty (terminal), tokio-tungstenite (WebSocket), schemars y serde (esquemas de herramientas), similar (diff), ignore (respetar .gitignore), png (capturas), getrandom, tracing.
- Frontend React + Vite + lucide-react en src/, con src/lib/bridge.ts como puente con el backend.
- Estructura: src-tauri/src/ (21 ficheros), src/components/ (16), src/lib/ (5), src-tauri/icons/ (54), scripts/ con run-tauri.mjs y finalize-installer.mjs.
- Sin licencia declarada: es un repositorio sin fichero LICENSE.

## Arquitectura

El backend se divide en motores separados, cada uno con su fichero: browser_tool.rs (navegador y capturas), build_engine.rs, context_engine.rs, git_engine.rs, fs_tools.rs, patch.rs, desktop_tool.rs, pty_manager.rs, snapshots.rs, tool_cache.rs, tunnel.rs, security.rs, diagnostics.rs, roblox_mcp.rs, mcp_server.rs, db.rs, models.rs, state.rs y job_object.rs (aislamiento de procesos en Windows).

El transporte MCP vive en src-tauri/src/mcp_server.rs sobre rmcp, y el canal HTTP/WebSocket en tunnel.rs y en axum. La persistencia (db.rs) guarda auditorias, sesiones de chat, turnos, aprobaciones pendientes y sesiones PTY, que son los mismos objetos que consume la UI.

El frontend es un **consumidor de un snapshot completo**: en src/App.tsx el estado es un AppSnapshot inicializado con INITIAL_SNAPSHOT, y la llegada de datos se resuelve comparando cada coleccion con la anterior (sameAuditIds, sameChatSessions, sameChatTurns, samePendingApprovals, samePtySessions, sameNumberArray) para decidir que ha cambiado y repintar solo eso.

## Las tres mejores ideas

1. **Store de previsualizaciones con token opaco, comparacion en tiempo constante y TTL.** La idea: cuando una herramienta de navegador produce una imagen, no se escribe de forma permanente ni se expone directamente; se guarda en un PreviewStore con un id y un token secreto, se sirve por HTTP bajo demanda, se poda por antiguedad y se valida con comparacion en tiempo constante. Por que es buena: convierte adjuntar una captura en algo seguro y sin estado en el cliente, sin escribir binarios en el proyecto. Donde esta: src-tauri/src/browser_tool.rs (PreviewStore, insert_png, has_valid_preview, generate_preview_secret, preview_constant_time_eq, PREVIEW_TTL, prune_locked).

2. **Diff incremental del snapshot en el cliente antes de repintar.** La idea: el servidor manda un snapshot de estado y el cliente, antes de renderizar, decide por coleccion si algo cambio (sameAuditIds, sameChatSessions, samePendingApprovals...), fusionando y evitando repintados globales. Por que es buena: en una UI con auditoria, PTY y turnos de chat, repintar todo en cada tick es exactamente lo que hace que un daemon parezca lento. Donde esta: src/App.tsx y src/lib/timelineUtils.ts.

3. **Aislamiento de procesos mediante Job Objects en Windows.** La idea: en vez de matar el arbol de procesos a mano, el proceso hijo se mete en un job_object que el sistema mata cuando el padre muere. Por que es buena: evita procesos zombis de PTY y de herramientas, que es un fallo clasico en agentes que lanzan shells. Donde esta: src-tauri/src/job_object.rs y src-tauri/src/pty_manager.rs.

## Qué podría tomar MegaDaemon

Las tres ideas encajan con el eje movil y Web UI de MegaDaemon:

- El **PreviewStore** es directamente aplicable a las capturas de pantalla del movil: son datos binarios sensibles y guardarlos en un store con token opaco, TTL, poda y comparacion constante evita volcar PNGs en el state_dir. Encaja en rust-core/src/recordings.rs y rust-core/src/state_dir.rs, y es un buen complemento de rust-core/src/cert_vault.rs para el material sensible.
- El **diff incremental de snapshot** es la solucion al problema de la Web UI de MegaDaemon (rust-core/src/webui.rs): si el servidor emite un snapshot y el cliente compara por coleccion, se evitan repintados completos en las tablas de rust-core/src/board.rs. Es la misma tecnica que usa src/App.tsx.
- El **Job Object** es la version Windows de algo que MegaDaemon ya necesita en Android: rust-core/src/movil/supervisor.rs gestiona el ciclo de vida de procesos del movil, y rust-core/src/procs.rs es el sitio donde un supervisor por grupo de procesos encajaria.

- **Puerto directo:** `src-tauri/src/browser_tool.rs` (`PreviewStore`) -> `rust-core/src/recordings.rs`. Sin permiso de copia en el upstream: reimplementar la idea (200-400 lineas escritas a mano), no copiar el fichero.
- **Puerto directo:** `src/App.tsx` (`INITIAL_SNAPSHOT`) -> `rust-core/src/snapshot.rs`. Sin permiso de copia en el upstream: reimplementar la idea (200-400 lineas escritas a mano), no copiar el fichero.
- **Puerto directo:** `src-tauri/src/job_object.rs` (`assign_pid`) -> `rust-core/src/procs.rs`. Sin permiso de copia en el upstream: reimplementar la idea (200-400 lineas escritas a mano), no copiar el fichero.

## Riesgos


- **Sin fichero LICENSE en el arbol**: no hay cesion de derechos y por tanto no hay permiso de copiar; el puerto practico es reimplementar la idea (200-400 lineas por idea) a partir de la ruta y el simbolo citados.
- **0 estrellas y push reciente**: proyecto muy temprano, sin usuarios que lo validen. Las mejores ideas son suposiciones no verificadas en produccion.
- **Riesgo de seguridad**: el repo combina PTY, ejecucion de comandos, git y navegador en una app de escritorio. El PreviewStore mitiga una parte, pero el conjunto es una superficie de ataque grande; copiar el patron sin las salvaguardas (comparacion constante, TTL, poda) multiplicaria el riesgo.
- **Tauri mas rmcp mas portable-pty**: SDKs externos con licencias propias (tauri MIT/Apache, rmcp MIT, portable-pty MIT) compatibles, pero anaden peso al binario unico de MegaDaemon, que es su mayor ventaja.
