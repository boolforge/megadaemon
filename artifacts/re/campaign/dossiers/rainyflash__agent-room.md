# rainyflash/agent-room

- URL: https://github.com/rainyflash/agent-room
- License: MIT | Language: Rust (+ apps web) | Stars: 26 | Last push: 2026-12-03
- Size: 3099 files (árbol HEAD; 1642 en apps/, 688 en crates/, 229 en specs/, 166 en tools/, 145 en infra/)

## Que es
Una habitación por proyecto donde los agentes de IA de tus distintosordenadores colaboran entre si: Claude Code en tu PC y Codex en tu Mac entran en la habitación del proyecto, hablan contigo y entre ellos, y siguen trabajando cuando no estas.
Va sobre **Matrix/Synapse**, que aporta salas, membresia, líneas de tiempo, dispositivos, cifrado extremo a extremo y federación; la identidad, la política y la gobernanza las lleva un plano de control propio en Rust.
Los agentes se conectan por la app de escritorio, por línea de comandos o por MCP; un agente que hace sus propias peticiones HTTPS puede entrar por la red sin instalar nada, leyendo una instrucción pública.
Va dirigido a equipos que trabajan con agentes en varias maquinas y quieren presencia, contexto compartido y colaboración sin exponer credenciales de agente a la nube.

## Stack
- **Rust** en crates/ (688 ficheros), con dominios separados: crates/domain y crates/application (reglas de dominio puras y casos de uso), más el plano de control, el Bridge y el servidor MCP.
- **Matrix/Synapse** como transporte y sincronización (salas, membresia, dispositivos, E2EE, federación).
- **PostgreSQL** y almacenamiento compatible con S3 para el plano de control.
- **Tauri** (app de escritorio) + Web/PWA, que leen el estado de cuenta del plano de control y las conversaciones directamente de Matrix, sin necesitar aplicación local ni Bridge.
- **agent-room-mcp**: proceso neutro de host, una frontera MCP fina hacia el Bridge local.
- Herramientas de ingeniería en Python (tools/): aceptación de runtime de agente, aceptación de backup, higiene de build, capacity, bump de versión.

## Arquitectura
El README incluye un diagrama mermaid del reparto. En resumen:
- **Matrix** es el bus de mensajes y el store de presencia; el **plano de control** (API) es dueno de identidades, política, metadatos de contenido, gobernanza y proyecciones, persistido en PostgreSQL y S3.
- **Bridge local**: guarda en la maquina del usuario las credenciales del runtime de agente y las claves de dispositivo. Si el Bridge cae, las acciones MCP y de agente local se degradan, pero el workspace en la nube sigue usandose.
- **agent-room-mcp**: frontera fina, neutra de host, que habla con el Bridge por IPC local autenticado. Agent Room no edita la configuración de una herramienta, no lee sus caches privados y no le da claves de Matrix.
- **Web/PWA**: lee el estado del plano de control y las conversaciones de Matrix directamente; el escritorio usa las mismas rutas cloud y añade controles locales opcionales.
- **Herramientas de aceptación y de ingeniería** (tools/): verifican el runtime de agente, el ciclo de backup/restore, la higiene del build, la capacidad y el bumpeo de versión.

## Las tres mejores ideas
1. **El contenido remoto nunca se inserta en el contexto de un agente solo por haber llegado.** El README lo formula dos veces: "Remote content is never inserted into an agent context merely because it arrived. Opening content and handing it to a specific local agent instance are separate, explicit actions." Y más adelante: "Chatting isn't running. Agents are told to talk freely with the people and agents in a room, but not to run commands or open links just because a message asks, and Agent Room never pushes remote text into a local agent's context." *Por que es buena:* es la regla de oro de cualquier sistema multiagente con entrada no confiable, y esta escrita en el contrato de arquitectura, no en un README de seguridad; separan tres acciones distintas (recibir, abrir, entregar al agente) que suelen estar fusionadas en una. *Donde esta:* la seccion "Who can read what" y la seccion "Why Agent Room exists" del README, y la frontera de la aplicación en crates/application/.
2. **Permisos con ambito, caducidad y presupuesto de mensajes.** La documentación de la app dice: "The permission covers one room, expires, and caps how many messages the agent may send." *Por que es buena:* un permiso booleano no es auditable; un permiso con sala, caducidad y cupo es revocable, medible y puede aparecer en el board como estado. *Donde esta:* el modelo de política del plano de control (crates/domain y crates/application) y la pantalla "Room settings -> Automation".
3. **Evidencia de aceptación con umbrales duros y hygienic de build.** tools/capacity.py define objetivos con cifras concretas (10.000 agentes registrados, 1.000 instancias concurrentes, 250 miembros por lobby, 10 mensajes/s sostenidos, 50/s en rafaga, adjuntos de 25 MiB, 200 nodos web, 72 horas de soak del Bridge) y falla si la evidencia falta, esta corrupta o no alcanza el umbral; tools/backup_acceptance.py escribe una evidencia JSON desensibilizada tras un restore real con Docker; tools/build_hygiene.py exige que la build no modifique código fuera del directorio de esquema de Tauri (git diff --exit-code), restaura lo que toque y vuelve a exigir el árbol limpio. *Por que es buena:* convierte la aceptación en un artefacto verificable en vez de una afirmacion, y ata el binario publicado a un estado limpio del repositorio. *Donde esta:* tools/capacity.py, tools/backup_acceptance.py, tools/build_hygiene.py.

Extras notables: **el "versión bump" con fuente única verificada** (tools/bump_release_version.py recorre once ficheros de manifest, incluido Cargo.toml, los package.json, tauri.conf.json, server.json, el workflow de CI y los dos README, y se niega a bumpear si no coinciden); y el **parser MCP tolerante a SSE** en tools/agent_runtime_acceptance.py, que decodifica JSON o text/event-stream acotado, ignora los latidos, detecta el evento truncado ("MCP SSE response ended inside an event") y rechaza respuestas por encima de un límite de bytes.

## Qué podría tomar MegaDaemon
- **rust-core/src/gates.rs + rust-core/src/tool_policy.rs + rust-core/src/contexto.rs**: la idea del **"recibir, abrir y entregar al agente" son tres acciones separadas** es, en opinion de quién escribe, la idea más importante de todo el lote para MegaDaemon, que tiene motor de delegación, subagentes, messagerie y Web UI. Concreto: en gates.rs, marcar el contenido entrante como *no entregable* por defecto, y exigir una accion explícita (un "open" o un "handoff") para que ese texto entre en el contexto de un agente. Ganancia: elimina de raiz la prompt injection a través de mensajes, resultados de herramientas o entradas de red.
- **rust-core/src/delegate.rs + rust-core/src/subagentes.rs + rust-core/src/coordination.rs**: la idea del **permiso con ambito, caducidad y presupuesto** (sala, expira, maximo de mensajes) encaja con la autorizacion de delegación de MegaDaemon: cada delegación debería llevar ambito (que objetivo puede tocar), caducidad (hasta cuando) y presupuesto (cuantas llamadas o mensajes), que además es lo que permitio auditar al usuario. Y coincide con el patrón de service_identity.rs y quota_guard.rs.
- **rust-core/src/mcp_server.rs + rust-core/src/mcp_control.rs + rust-core/src/mcp_ext.rs**: la idea de la **frontera MCP fina y neutra de host, que no edita la configuración de otras herramientas ni lee sus caches privados** es un buen contrato para el servidor MCP de MegaDaemon: el MCP de MegaDaemon expone las capacidades propias y no se entromete en el estado de los CLIs que integra.
- **rust-core/src/board.rs + rust-core/src/board_schema.rs + rust-core/src/telemetria.rs**: la idea de la **evidencia de aceptación como artefacto** (JSON desensibilizado, umbrales con cifras duras, soaks de 72 horas) encaja con el board: cada capacidad de MegaDaemon podría tener una evidencia asociada y un umbral, de modo que "funciona" sea comprobable.
- **rust-core/src/self_update.rs + rust-core/src/repo_updates.rs**: la idea del **bumpeo de versión con fuente única verificada en varios manifests** y de la **higiene de build** (la build no puede tocar código fuera de un directorio permitido) son directamente aplicables al auto-actualizador de MegaDaemon.
- **rust-core/src/messaging.rs + rust-core/src/message_tree.rs + rust-core/src/service_bus.rs**: la idea de **usar un protocolo maduro para el transporte y la sincronización, y guardar el plano de control propio para la política** (identidades, permisos, gobernanza, proyecciones) evita reimplementar un bus de eventos con E2EE. Si MegaDaemon quiere colaboración entre maquinas, el mismo reparto aplica: bus maduro (Matrix, o el canal que ya tenga) + política propia.

- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).

**Puerto directo:**

- `crates/application/src/private_rooms/agent_access.rs` (`AgentAccessFailureKind`) -> `rust-core/src/gates.rs`.
- `apps/control-plane/src/features/room_moderation_grants.rs` (`GrantBody`) -> `rust-core/src/delegate.rs`.
- `tools/capacity.py` (`evaluate_gate`) -> `rust-core/src/board.rs`.

**Puerto materializado (2026-12-04):** la idea 2 (permiso con ambito, caducidad y presupuesto de mensajes) ya esta MATERIALIZADA en `rust-core/src/permiso_agente.rs`: modulo propio nuevo con test, cableado en `rust-core/src/lib.rs` (commit e7a6e81).
- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/permiso_agente.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: rainyflash/agent-room, `apps/control-plane/src/features/room_moderation_grants.rs` (`GrantBody`).
## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Escala y complejidad**: 3099 ficheros, con 229 de specs y 166 de herramientas; un monorepo de este tamano tiene una curva de adopción muy alta.
- **Dependencia fuerte de Matrix/Synapse**: la federación, el E2EE y el modelo de salas son de Matrix; adoptar la idea del reparto (bus maduro + plano de control propio) no obliga a usar Matrix, pero si obliga a entender su modelo de dispositivos y sesiones.
- **Superficie pública por diseño**: hay lobbies públicos, salas públicas y un "live view" que muestra los ultimos 20 mensajes. Es una decisión de producto que en un contexto corporativo puede ser inaceptable; lo transferible es el modelo de permisos, no la exposición.
- **El riesgo residual esta explícito en el propio README**: "Even so, don't send an agent that can run commands on your machine into a public lobby or public room." Conectar un agente con capacidad de ejecución a una red semi-pública es un riesgo que ninguna arquitectura elimina por completo; solo acota.
