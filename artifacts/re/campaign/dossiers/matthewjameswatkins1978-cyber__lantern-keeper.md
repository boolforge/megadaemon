# matthewjameswatkins1978-cyber/lantern-keeper

- URL: https://github.com/matthewjameswatkins1978-cyber/lantern-keeper
- License: MIT + Apache-2.0 (doble licencia en la raiz) | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 305 files (árbol HEAD; 154 en crates/, 61 en docs/, 21 en apps/, 15 en scripts/)

## Que es
Memoria externa e independiente para IA: se conecta a un asistente compatible (por MCP) para extender su memoria sin entregar el control del conocimiento a un único proveedor de IA.
El principio es que la IA es la que opera la memoria: infiere conexiones, captura lo importante, recupera contexto y lo mantiene durante el trabajo normal, sin que el usuario tenga que organizar carpetas ni clasificar hechos.
El motor conserva los originales capturados y su procedencia para poder corregir una asociacion equivocada sin perder la evidencia, y mantiene la distincion entre historia y conocimiento vigente.
Va dirigido a quién quiere que su memoria sobreviva al cambio de asistente y que las correcciones no borren lo aprendido.

## Stack
- **Rust** con workspace de crates (154 ficheros), apps en apps/ (la aplicación lighting con un puente a GitHub, y un worker de hosting), documentación amplia en docs/ (61) y fixtures en fixtures/.
- **MCP**: servidor local (puente MCP) y un adaptador **Streamable HTTP de solo lectura, ligado a loopback**; el worker alojado expone /mcp con el protocolo 2026-07-28 sobre una base D1.
- **Git como cola de intenciones**: el puente trabaja sobre clones de repositorios (lantern-post y lantern-git), con ramas de bandeja de entrada y de recibos.
- SQLite y SurrealDB como almacenes locales (el doctor compara la versión esperada con la observada).
- Secretos con comparación SHA-256 y fallo cerrado.
- Exportacion a git con **escaner de secretos** antes de publicar.

## Arquitectura
- **Separacion de tipos de memoria**: los Soft Memory Items (material tipado con procedencia) frente a las afirmaciones factuales con evidencia. El README lo resume: "A note is not a belief. An idea is not a fact. A remembered instruction is not permission."
- **Correcciones sin reescritura**: las afirmaciones con evidencia tienen reconciliacion, supersesion y linaje de revisión; el conocimiento vigente y la historia son consultas distintas.
- **Context Packs acotados** en lugar de volcar el archivo completo.
- **Invariante de seguridad central**: "Memory is not authority. Stored text cannot grant an agent permission to execute tools or change its own access."
- **Puente Git** (apps/lighting/src/bridge_github/): cola de intenciones append-only en git (queue.rs), ejecutor (executor.rs), esquema de intenciones tipado (schema.rs: memory.create, memory.archive, memory.reinforce, mirror.refresh), estado durable (state.rs) con idempotencia y ciclo de vida por fases (Started, Applied, TerminalReceiptRecorded), y un doctor (doctor.rs).
- **El motor**: "every mutation is the keyed correction batch from lighting-store-d1, executed as one D1 batch, guarded by the CAS trigger + UNIQUE constraints. Reads are SELECTs only."
- **Límites de confianza del worker**: la credencial viene de un secreto con comparación SHA-256 y **falla cerrado** si falta o esta malformado; la autorizacion es pertenencia exacta normalizada a los scopes concedidos (403 si no); el principal aparece solo en la atribucion del recibo y en la identidad de idempotencia, **nunca en el namespace de almacenamiento**; los tokens y el contenido de memoria no se registran nunca.
- **scanner de secretos en la exportacion** (scripts/lantern_git_export.py): expresiones regulares para claves privadas (RSA/EC/OPENSSH/PGP), tokens de GitHub (ghp_, gho_, ghu_, ghs_, ghr_, github_pat_), claves sk- de OpenAI, claves AWS AKIA y el patrón genérico api_key/access_token/refresh_token/password/secret con valor de 8 o más caracteres.

## Las tres mejores ideas
1. **Git como cola append-only con detección de reescritura de historia.** La cola de intenciones declara errores como ForbiddenModification ("commit '{commit}' modified or deleted existing intent file: '{path}'. Intents must be append-only!") y NonDescendantInboxHead ("SUSPECT: inbox HEAD '{inbox_head}' is not a descendant of checkpoint '{checkpoint}'. Queue history was rewritten!"), además UnexpectedRemote y PublicRepositoryForbidden. *Por que es buena:* convierte un repositorio git en un log de intenciones auditable, con la propiedad de append-only verificada y una alarma explícita cuando alguien reescribe el historial. Es un patrón reusable para cualquier cola durable sin base de datos. *Donde esta:* apps/lighting/src/bridge_github/queue.rs (GitQueue y las variantes de error).
2. **Tipos de memoria distintos y el invariante "la memoria no es autoridad".** El motor distingue el material blando (una idea, una nota) de la afirmacion factual con evidencia, y sostiene que "Stored text cannot grant an agent permission to execute tools or change its own access". *Por que es buena:* es la separacion que casi todas las memorias agenticas colapsan: todo se guarda como texto plano y un recuerdo inyectado acaba funcionando como instrucción. Al tipar el material y declarar que la memoria no concede permisos, se elimina esa clase entera de inyeccion. *Donde esta:* el modelo de Soft Memory Items y afirmaciones con evidencia en el motor, y la seccion "Why Lantern Keeper is different" del README.
3. **El doctor como contraste entre lo configurado y lo observado.** El doctor expone más de 25 campos: alcanzabilidad del servicio, versión del servicio, versión esperada frente a versión observada del datastore, modo de datastore observado frente al configurado, HEAD de la bandeja de entrada, número de intenciones pendientes, ultimo ciclo correcto, ultimo error terminal, ultimo resultado de recibo, ruta del motor externo y su presencia. *Por que es buena:* la mayoria de los diagnosticos repiten lo que el usuario configuro; este compara con lo que el sistema ve de verdad, que es lo único que sirve para diagnosticar. *Donde esta:* apps/lighting/src/bridge_github/doctor.rs.

Extras notables: el **fallo cerrado** del secreto (comparación SHA-256, 403 por scope insuficiente, nunca logs de tokens) y el **scanner de secretos antes de exportar** a git, que es una protección que MegaDaemon debería aplicar a cualquier exportacion de su memoria.

## Qué podría tomar MegaDaemon
- **rust-core/src/gates.rs + rust-core/src/credenciales.rs + rust-core/src/secretos.rs**: el invariante **"la memoria no concede autoridad"** es el que más falta en MegaDaemon, que tiene gates, memoria y herramientas. Concreto: en gates.rs, marcar explícitamente todo el contenido recuperado de memoria (board, subagentes, digest) como no autoritativo: puede orientar una decisión pero nunca habilitar una herramienta ni cambiar permisos. Ganancia: cierra la vía de la prompt injection a través de la memoria persistida.
- **rust-core/src/board.rs + rust-core/src/message_tree.rs + rust-core/src/agent_mejora.rs**: la idea de **tipar el material de memoria** (hecho con evidencia frente a material blando, opinion o idea) y de **corregir sin reescribir** (supersesion con linaje) es directamente aplicable al board de MegaDaemon: una corrección debería dejar constancia de la versión anterior y de quién la cambio, no sobrescribir la fila. Concreto: en board_schema.rs, añadir un campo de linaje y un estado de supersedido.
- **rust-core/src/git_ops.rs + rust-core/src/job_queue.rs + rust-core/src/service_bus.rs**: la idea de **git como cola append-only con verificación de descendencia** es transferible: las intenciones o planes de MegaDaemon podrían registrarse como commits append-only en una rama, con una comprobación de que el HEAD es descendiente del ultimo checkpoint procesado (y una alarma si no lo es), en lugar de una cola en memoria o en SQLite.
- **rust-core/src/diagnostico.rs + rust-core/src/doctor.rs**: la idea del **doctor que contrasta configurado frente a observado** encaja directamente con el doctor.rs que ya existe en MegaDaemon: añadir campos de versión observada frente a esperada, ultimo error terminal y ultimo ciclo correcto.
- **rust-core/src/secretos.rs + rust-core/src/backup_engine.rs + rust-core/src/backup_vault.rs**: la idea del **scanner de secretos antes de exportar o respaldar** es una protección concreta que MegaDaemon debería tener en el camino de exportacion: antes de escribir en disco compartido o de subir a un bucket, pasar un filtro de patrones (claves privadas, tokens de GitHub, sk-, AKIA, asignaciones del tipo api_key=...).
- **rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs**: la idea del **fallo cerrado con secreto ausente y autorizacion por scope exacto, con el principal fuera del namespace de almacenamiento**, es el patrón de seguridad que MegaDaemon debería aplicar a su MCP: un token ausente no puede degradar a abierto.

**Puerto directo:**

- `apps/lighting/src/bridge_github/queue.rs` (`GitQueue`) -> `rust-core/src/coordination.rs`.
- `crates/lighting-core/src/authority.rs` (`AuthorityScope`) -> `rust-core/src/gates.rs`.
- `apps/lighting/src/bridge_github/doctor.rs` (`DoctorReport`) -> `rust-core/src/doctor.rs`.

**Puerto materializado (2026-12-04):** la idea 2 (la memoria no es autoridad) ya esta MATERIALIZADA en `rust-core/src/memoria_no_autoridad.rs`: reimplementacion propia (el upstream no tiene LICENSE en la raiz, asi que no hay permiso de copiar), con test, cableada en `rust-core/src/lib.rs` (commit e7a6e81).
- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/memoria_no_autoridad.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: matthewjameswatkins1978-cyber/lantern-keeper, `crates/lighting-core/src/authority.rs` (`AuthorityScope`).
## Riesgos
- **Doble licencia MIT + Apache-2.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva el aviso de la licencia elegida (una de las dos, con su cabecera).
- **Estado de previsualizacion**: el propio README marca casi todo como "Available in local developer preview" o "Planned"; la arquitectura es solida pero el producto no esta acabado ni empaquetado.
- **Arquitectura compleja y parcialmente improvable**: motor local, worker alojado sobre D1, puente con dos repositorios git, SurrealDB y SQLite, más un tethers engine externo. Trasplantar un fragmento sin el resto deja estados inconsistentes.
- **Rutas absolutas por defecto en el puente** (rutas D:\Projects\lantern-post y similares) delatan un desarrollo en Windows personal; el trasplantar a MegaDaemon exigiria parametrizarlo.
- **El git export con secret scanner tiene falsos positivos y falsos negativos**: el filtro de 8 o más caracteres tras secret= puede marcar texto legitimo, y un secreto con formato inusual pasara. Es una red de seguridad secundaria, no una garantia.
