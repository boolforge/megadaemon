# jush-ai/jush

- URL: https://github.com/jush-ai/jush
- License: Apache-2.0 | Language: Rust | Stars: 32 | Last push: 2026-12-03
- Size: 4964 files

## Que es

Un agente de IA **web y autoalojado**: un único servidor guarda todas las conversaciones y el trabajo se ejecuta en un sandbox en la nube o en las máquinas del propio usuario (Mac, PC, servidores, HomeLab), incluso después de cerrar la pestaña. Es multi-dispositivo: la misma conversación se ve desde el navegador del PC o del móvil. El diferenciador no es el chat: es la **distribución del trabajo entre máquinas** (cloud sandbox o runner local) y el hecho de que todo el estado vive en el servidor, no en el navegador.

## Stack

- **Rust** (1976 .rs) con workspace de crates muy separados: agent-server, agent-session, agent-store, backend-database, backend-user-shard, backend-providers, machine-manager, runner-protocol, runner-jobs, live-view, plugin-browser, plugin-mobile, plugin-skills.
- **Frontend**: TypeScript (794) + Vue 3 (554), con "live view" del navegador embebido (plugin-browser/page/src/live/*.ts + .vue).
- **Base de datos**: 108 ficheros de migraciones SQL en crates/backend-database/src/schema/ (con migraciones from_0_1_11.sql, from_0_1_13.sql, ...), y aislamiento por usuario en backend-user-shard.
- **Wire protocol**: crates/runner-protocol/ con wire/ (encoding, messages, pipe_frames, pipe_connection, kept, replies, session, write_watch).
- **Vendorizado**: str0m (WebRTC), chromiumoxide (Chrome), brush (shell en Rust), uutils-coreutils, sctp-proto, process-wrap.
- **Credenciales**: crates/backend-providers/src/vault/ (accounts, entries, logins, operations, pool, seal, store).
- **Despliegue**: Railway, Render, Fly.io, Docker Compose, instalador propio (install.sh), gVisor para el sandbox cloud.

## Arquitectura

- crates/agent-server/      servidor de la conversación: comandos, árbol de agentes, workflows
-   server/tree/            supervisor, agents, profiles, setups, sides, told, following, live
-   server/commands.rs, workflow_commands.rs, profile_commands.rs
- crates/agent-session/     la sesión: turn, core, runtime, compaction, retry, window, worker
- crates/agent-store/       persistencia: attachments, changes, images, media, pixels
- crates/backend-user-shard/ el "shard" por usuario: conversation/ (41 ficheros)
- crates/backend-database/   esquema y migraciones
- crates/backend-providers/  vault de cuentas y credenciales
- crates/machine-manager/   inventario de máquinas del usuario y su almacenamiento
- crates/runner-protocol/   protocolo servidor ↔ runner (por pipe o red)
- crates/runner-jobs/       comandos del runner
- crates/plugin-browser/    Chrome real, con live view
- crates/plugin-mobile/     simuladores iOS y emuladores Android
- crates/live-view/         transporte de baja latencia (bwe)
- crates/plugin-skills/     skills

El hilo conceptual: el **árbol de una conversación** (raíz = agente principal, hijos = subagentes) es el objeto central; el servidor lo supervisa; los runners remotos ejecutan; el wire protocol es lo que permite que un runner sobreviva a reconexiones.

## Las tres mejores ideas

### 1. El supervisor del árbol con los checks de spawn **numerados y repartidos por fichero**

**La idea.** El spawn de un subagente no se valida en un solo sitio: hay una serie de comprobaciones explícitas, cada una con su número y su fichero, que se van.superpuestas. El supervisor comprueba por ejemplo el **check 5** (en tree/profiles.rs): el owner está por encima del nivel exigido; el **check 6** (de spawn y de resume): el usuario está por debajo del límite de subagentes vivos. Hay más: profundidad (depth), número de hijos vivos (live_count), que el owner esté vivo y no cerrándose, y que el nodo esté realmente por debajo (is_below, is_child_of). Los hijos se numeran por orden de spawn (rank).

**Por qué es buena.** Es un gate *incremental y explicable*: cuando un spawn falla, el número del check dice exactamente qué regla se incumplió, y el check vive en el fichero que le corresponde. Esto es literalmente la disciplina de "MEASURED" que MegaDaemon ya aplica en sus cabeceras de módulo, pero hecha código.

**Dónde está.**
- crates/agent-server/src/server/tree/supervisor.rs — Supervisor, Child, Summary, StartInput, Stop, depth(), check_depth(), reserve_live(), live_count(), is_below(), is_child_of(), owner()
- crates/agent-server/src/server/tree/profiles.rs — check 5
- crates/agent-server/src/server/tree/{agents.rs, setups.rs, sides.rs, told.rs, following.rs, live.rs}

### 2. La compactación como *sesión-copia* que pide un checkpoint explícito

**La idea.** Cuando el historial no cabe, se lanza una **copia de la sesión** con una instrucción fija —COMPACTION_SUMMARY_INSTRUCTION, literalmente "resume la conversación anterior como un checkpoint desde el que otro modelo pueda continuar"— y el resultado sustituye a la parte antigua. Hay un límite de pasadas (MAX_FIT_PASSES = 8) para que un cambio de modelo a una ventana menor termine siempre; un umbral calculado (token_threshold descuenta la reserva de salida del modelo); compactación en reposo (IDLE_COMPACTION_WINDOW, IDLE_COMPACTION_SHARE 9/10 de la vida de la caché); un preflight antes de cada turno; y compact_to_fit antes de que aterrice un cambio de modelo.

**Por qué es buena.** Compactar no es "resumir y rezar": es una operación con invariantes (umbral, máximo de pasadas, preflight, ajuste al modelo) y con estado observable por los clientes (Trigger explica por qué se compactó; el refusal dice por qué se rechazó).

**Dónde está.**
- crates/agent-session/src/compaction.rs — CompactionConfig, Trigger, preflight(), compact_to_fit(), run_pass(), context_usage(), compaction_refusal(), token_threshold(), window_in_use(), MAX_FIT_PASSES, IDLE_COMPACTION_SHARE
- crates/backend-user-shard/src/conversation/idle_compaction.rs
- Fixtures: crates/agent-server/fixtures/compaction/

### 3. El wire protocol con mensajes "kept" (supervivientes a la reconexión)

**La idea.** El protocolo entre servidor y runner está diseñado **para pipes**, no para sockets: hay una capa de encoding, un escribiente vigilado (write_watch), un gestor de pipe_frames y pipe_connection, y un fichero aparte llamado kept.rs para los mensajes que deben **sobrevivir a un corte y reenviarse al reconectar**. El protocolo también tiene un modo directo (direct.rs) y un modo de reenvío (forward.rs) para cuando el runner está detrás de un servidor intermediario.

**Por qué es buena.** Es la respuesta honesta al hecho de que un runner en casa del usuario se queda sin conexión. La reconexión no es un error raro: es el caso normal, y el protocolo lo asume desde el principio.

**Dónde está.**
- crates/runner-protocol/src/wire/ — kept.rs, pipe_frames.rs, pipe_connection.rs, encoding.rs, messages.rs, replies.rs, session.rs, write_watch.rs
- crates/runner-protocol/src/{direct.rs, forward.rs, boot.rs, manifest.rs, release.rs, installation.rs}

## Qué podría tomar MegaDaemon

**Punto de integración principal: rust-core/src/subagentes.rs + rust-core/src/compaction_epoch.rs + rust-core/src/daemon_socket.rs.**

1. **Checks numerados para el spawn de subagentes.** subagentes.rs ya implementa el opt-in mutuo y el control foreground/background/cancel (medido en cognition.ai/subagentControl). Adoptar la **disciplina de checks numerados**: cada precondición de spawn (profundidad máxima, número de subagentes vivos, dueño vivo, presupuesto) vive en un fichero y se numera. Cuando un spawn falla en el móvil, el número dice la regla exacta. Es la forma más barata de convertir "el subagente no arrancó" en un diagnóstico, y encaja con el estilo *MEASURED* de los módulos de MegaDaemon.
2. **Compactación con preflight y ajuste al modelo.** compaction_epoch.rs ya usa el patrón "marcar una época, no borrar". Adoptar el resto: **preflight antes de cada turno** (si el historial no cabe, compactar *antes* de enviar, no después de que el proveedor rechace), **compact_to_fit antes de cambiar de modelo**, y un número máximo de pasadas. Esto ataca de raíz el fallo que ya está documentado en MegaDaemon: el historial vive en agent_loop.rs y board.rs, y unaconversation larga contra un proveedor con ventana pequeña falla sin aviso.
3. **Wire protocol con mensajes "kept" para el socket del daemon.** daemon_socket.rs y la cadena móvil↔túnel↔relay suffers cortes. La idea de "un mensaje ya enviado al daemon no se pierde aunque se caiga el socket: se guarda y se reenvía al reconectar" es directamente aplicable al canal del cockpit y al del MCP.

**Extra reutilizable:** el aislamiento por usuario (backend-user-shard) y el vault de proveedores con "seal" (backend-providers/src/vault/seal.rs) son ideas de seguridad que MegaDaemon podría mirar para api_key.rs, credenciales.rs y secretos.rs — aunque el contexto (un servidor multiusuario) no es el de MegaDaemon (un daemon personal).

**Puerto directo:**

- `crates/agent-server/src/server/tree/supervisor.rs` (`check_depth`) -> `rust-core/src/subagentes.rs`.
- `crates/agent-session/src/compaction.rs` (`preflight`) -> `rust-core/src/compaction_epoch.rs`.
- `crates/runner-protocol/src/wire/kept.rs` (`kept`) -> `rust-core/src/daemon_socket.rs`.
- `crates/backend-providers/src/vault/seal.rs` (`seal`) -> `rust-core/src/secretos.rs`.

## Riesgos

- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Escala distinta**: jush es un *servidor multiusuario* con shard por usuario, WebRTC (str0m), gVisor y 4964 ficheros. MegaDaemon es un daemon personal que corre en el móvil. Adoptar la **arquitectura** completa sería un error de magnitudes; sólo las tres ideas de arriba son del tamaño correcto.
- **Madurez**: el README dice "early development. Expect breaking changes between releases", con 32 stars. La validez de los patrones es real (el código está bien estructurado) pero no hay evidencia de uso a escala.
- **Complejidad de la compactación**: el modelo de "sesión-copia" presupone que el proveedor puede resumir el historial. En MegaDaemon hay proveedores locales (SEERE) y gateways con distinto comportamiento; la compactación debe poder **no** depender del LLM (un resumen mecánico por reglas), algo que el modelo de jush no contempla explícitamente.
- **Vendorizaciónmassive**: 6+ dependencias vendorizadas dentro del repo. Es una decisión de distribución (binario único, sin red) que MegaDaemon ya toma en el móvil, pero multiplica el coste de mantenimiento de seguridad.
