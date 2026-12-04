# byLemonhaze/pre-drink

- URL: https://github.com/byLemonhaze/pre-drink
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 200 files

## Que es

Una app macOS (Rust + Tauri 2 + React + TypeScript + SQLCipher/SQLite FTS5) que convierte exportaciones de chats de IA en una boveda local de memoria: conserva las conversaciones originales, cura hechos y decisiones utiles, monta briefs, y controla que contexto pueden leer los demas agentes. El repositorio comparte la implementacion, no una app descargable: es un WIP explicito. Lo que mas interesa para esta campana es la disciplina de la boveda: revision, previsualizacion del contexto saliente, curacion con alcance por proveedor, y bloqueo que corta el acceso del agente.

## Stack

- **Rust** (64 .rs) en src-tauri/src/: crypto.rs, db.rs, schema.sql, import.rs (con import_jobs.rs y su .sql), curation.rs (con curation.sql, curation_jobs.rs, curation_tests.rs), memory.rs, briefs.rs, review.rs, sharing.rs, privacy.rs, privacy_recheck.rs, mcp.rs, broker.rs, peer.rs, retention.rs, retained_vaults.rs, library.rs, reader.rs, agents.rs, agent_activity.rs (con su .sql), lifecycle.rs, mac_lock.rs, session.rs, storage_failure.rs, provider_import.rs (con migraciones), client_config.rs, client_setup.rs, model.rs.
- **Front**: React + TypeScript (29 .tsx), con paginas propias (ArchiveRemoval, Backup, Briefs, Curation, ImportProgress, LibraryPage, Memory, PagedConversation).
- **Scripts de verificacion**: scripts/check_codex_curation.py, check_grok_curation.py, check_repository.py, dependency_audit.py, verify_local.py, probe_curation_fixture.py, create_import_fixtures.py, create_curation_quality_exports.py.
- **Cifrado**: SQLCipher, con una contrasena de boveda separada, backups cifrados, restauracion y bloqueo automatico.
- **Docs**: docs/SECURITY.md (el modelo de seguridad y sus limites), docs/RELEASING.md, docs/QUICKSTART.md.
- **Hooks**: .githooks/pre-push y scripts/install_hooks.py.

## Arquitectura

- src-tauri/src/
-   crypto.rs, db.rs, schema.sql        el almacenamiento cifrado
-   import.rs, import_jobs.rs, provider_import.rs   la importacion de exportaciones
-   curation.rs, curation_jobs.rs        la curacion (con su esquema y sus jobs)
-   memory.rs, briefs.rs                 hechos, decisiones, briefs
-   review.rs                            el estado de revision
-   sharing.rs, privacy.rs, privacy_recheck.rs   el contexto saliente y sus exclusiones
-   mcp.rs, broker.rs, peer.rs           el servidor MCP y los pares
-   retention.rs, retained_vaults.rs, lifecycle.rs, mac_lock.rs
-   agent_activity.rs, agents.rs         la actividad de los agentes
-   storage_failure.rs                   el fallo de almacenamiento
- scripts/                              verificadores ejecutables

## Las tres mejores ideas

### 1. Editar a mano DEVUELVE a borrador y exige una nueva revision antes de compartir

**La idea.** Las memorias curadas tienen estado de revision. "Manual edits return to draft and require a new review before sharing." Es decir: una correccion manual del usuario invalida la revision previa, y el material no vuelve a compartirse hasta que se re-revisa.

**Por que es buena.** Es un invariante de integridad pequeno y potentisimo: no se puede editar el contenido aprobado sin que se note, y nada se comparte con el estado de aprobacion anterior. Sin esto, cualquier correccion manual es un cambio silencioso en lo que los agentes van a leer. Para MegaDaemon, cuyo motor de auto-mejora escribe notas (agent_mejora.rs) y las comparte, esta regla es directamente aplicable y muy poca cosa.

**Donde esta.**
- src-tauri/src/review.rs (el estado de revision)
- src-tauri/src/curation.rs y curation.sql (el estado por memoria)
- src-tauri/src/memory.rs y briefs.rs (las memorias y los briefs)

### 2. La previsualizacion del CONTEXTO SALIENTE, con exclusiones por categoria

**La idea.** "Controlled context: preview selected outgoing Markdown before copying or saving it. Private, sensitive, unapproved, and source-blocked items are excluded." El usuario ve exactamente el Markdown que sale, y hay cuatro categorias de exclusion: privado, sensible, no aprobado y bloqueado por origen.

**Por que es buena.** Convierte que ve el agente de una intuicion a un artefacto revisable, y hace que la exclusion sea una lista explicita de categorias y no un filtro difuso. Es la misma disciplina que el gate de permisos de MegaDaemon (tool_policy.rs), pero aplicada al lado de salida: antes de mandar el contexto, se ensaya.

**Donde esta.**
- src-tauri/src/sharing.rs (la previsualizacion y el armado del contexto)
- src-tauri/src/privacy.rs y privacy_recheck.rs (las categorias y la re-comprobacion)
- src-tauri/src/retention.rs y retained_vaults.rs (la retencion)

### 3. La curacion con ALCANCE POR PROVEEDOR: los curadores ajenos no ven el historial crudo

**La idea.** "Provider-scoped working memories feed a shared layer. Matching-provider curators can draft and revise their own contributions; other providers cannot read their raw history. Shared-only access is the default." Hay memoria de trabajo por proveedor y una capa compartida; el acceso por defecto es solo a la capa compartida.

**Por que es buena.** Es el modelo correcto para un mercado con varios proveedores de IA: cada proveedor ve lo suyo y la capa comun es el unico puente. Evita el fallo tipico de que el agente A lea el contexto crudo que el agente B escribio sobre material sensible. Y el shared-only access is the default es el fail-closed correcto.

**Donde esta.**
- src-tauri/src/curation.rs y curation_jobs.rs (la curacion y sus jobs)
- src-tauri/src/agents.rs y agent_activity.rs
- src-tauri/src/mcp.rs y broker.rs (el reparto de acceso)
- src-tauri/src/provider_import.rs (las importaciones por proveedor)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/agent_mejora.rs + rust-core/src/mcp_server.rs + rust-core/src/secretos.rs + rust-core/src/board.rs.**

1. **La regla de que editar invalida la revision.** agent_mejora.rs escribe notas de aprendizaje y las comparte con los agentes. La idea de pre-drink: cada nota tiene estado (borrador, revisada, obsoleta) y una edicion manual la devuelve a borrador, de modo que solo lo revisado se comparte. Es un cambio pequeno (un campo mas en el modelo de la nota y una comprobacion al publicar) que evita que una mejora corregida a mano siga aplicandose como si fuera verdad. Con el estilo MEASURED del proyecto, la nota devuelta a borrador dejaria de ser un hecho medido y volveria a ser una propuesta.
2. **La previsualizacion del contexto saliente con exclusiones por categoria.** El MCP de MegaDaemon expone tools que envian contexto (contexto.rs, mcp_ext.rs y las tools de antigravity_gateway.rs). La idea: antes de que una tool saque material del dispositivo, el daemon ensaya el payload y registra que va incluido, excluyendo lo privado, lo sensible, lo no aprobado y lo bloqueado por origen. Con las cuatro categorias ya presentes en MegaDaemon de forma implicita (Secrets, ReverseEng, workspace), esto es convertir la politica en codigo.
3. **El bloqueo que corta el acceso del agente.** "Locking stops agent access." Para MegaDaemon, con un daemon que corre en el movil del jefe con acceso total al dispositivo, un bloqueo que apague de verdad el acceso de los agentes (no solo la UI) es una funcion de seguridad que el proyecto no tiene. Concretamente: un interruptor que el daemon honra en tool_policy.rs y que devuelve un error claro a cada tool.

**Extra reutilizable:** los scripts de verificacion por proveedor (check_codex_curation.py, check_grok_curation.py) y el dependency_audit.py son checks ejecutables y especificos por integracion, que es el patron de los hooks deterministas de claude-code-config aplicado a las integraciones reales de MegaDaemon (Antigravity, Codex, ADB).

**Puerto directo:**

- `src-tauri/src/review.rs` (`review`) -> `rust-core/src/agent_mejora.rs`.
- `src-tauri/src/sharing.rs` (`sharing`) -> `rust-core/src/mcp_server.rs`.
- `src-tauri/src/privacy.rs` (`privacy`) -> `rust-core/src/mcp_server.rs`.
- `src-tauri/src/mac_lock.rs` (`observe_screen_lock`) -> `rust-core/src/tool_policy.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, y el propio README dice que es work in progress y que hay que compilarlo**: sin validacion externa. Ademas es macOS-only y la verificacion nativa solo se ha hecho en Apple Silicon.
- **El repo es honesto sobre sus limites**: se declara como una herramienta personal en desarrollo, no un producto auditado por profesionales; la cifracion no protege una boveda desbloqueada del malware, y la deteccion de contenido sensible tiene falsos positivos y falsos negativos. Es buena señal de cultura, pero significa que un clasificador de contenido sensible no puede ser la unica barrera.
- **Cifrado de boveda con contrasena propia y sin recuperacion**: "There is no default password, password reset, or hidden recovery key." Es una decision de seguridad fuerte, con una implicacion operativa (si se pierde la contrasena, se pierde todo) que hay que documentar antes de aplicarla.
- **Contexto distinto**: una boveda de memoria personal en un Mac no es un daemon de RE en un movil. Lo transferible son las tres reglas (revision invalidada, previsualizacion del contexto saliente, bloqueo efectivo), no el producto.
