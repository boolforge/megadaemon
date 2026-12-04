# runningpixels/conduit

- URL: https://github.com/runningpixels/conduit
- License: AGPL-3.0 | Language: Rust | Stars: 8 | Last push: 2026-12-03
- Size: 1636 files

## Que es

Un cliente de escritorio **local-first** para trabajar con LLMs: traes tu propia clave (23 proveedores, Ollama, LM Studio, cualquier endpoint compatible con OpenAI) y todo vive en tu disco, en SQLite local, con cifrado opcional en reposo. Sin cuenta de Conduit, sin backend, sin telemetria. La diferencia con un simple chat es que el resultado es un **artefacto que conservas**: una app personal, un deck editable, una hoja de calculo con formulas que recalculan, un informe de investigacion con cada afirmacion verificada contra su fuente. Ademas: agentes que trabajan en tu equipo y en tu navegador, workflows programados, y un host MCP donde **todo lo que cambia algo te lo pregunta antes**.

## Stack

- **Rust**: nucleo Tauri 2 en apps/desktop/src-tauri/, con 33+ migraciones SQL.
- **Frontend**: React + TypeScript (547 ts, 439 tsx), Playwright con tres configuraciones (ci, shared, visual).
- **Datos**: SQLite local; migraciones apps/desktop/src-tauri/migrations/0001_initial_schema.sql hasta 0033_research.sql.
- **Calidad**: hooks de pre-commit y pre-push (.husky/), i18n en 9 idiomas, SECURITY.md, THIRD-PARTY-NOTICES.md, NOTICE.
- **Scripts**: scripts/readme-i18n.mjs genera el indice de traducciones del README.

## Arquitectura

El esquema es la mejor documentacion del proyecto, porque cada migracion es una **capacidad**:

- 0001_initial_schema.sql
- 0004_encryption_key_version.sql    cifrado en reposo con versionado de clave
- 0006_fts_search.sql                busqueda full-text
- 0008_usage.sql                     contabilidad de uso y coste
- 0009_retry_fork.sql                reintento y bifurcacion de una conversacion
- 0013_tool_approval_memory.sql      MEMORIA DE APROBACIONES DE HERRAMIENTAS
- 0014_conversation_compactions.sql  compactaciones de conversacion
- 0016_memory_items.sql              memoria como primera clase
- 0017_knowledge_base.sql            base de conocimiento
- 0018_artifact_network_grants.sql   permisos de red por artefacto
- 0020_workflows.sql                 workflows
- 0021_workflow_schedules.sql        programaciones
- 0022_workflow_permissions.sql      permisos de workflow
- 0024_principal_grants.sql          permisos por principal (agente/herramienta/usuario)
- 0025_apps.sql ... 0030_slides.sql, 0033_research.sql

Ademas: apps/desktop/src-tauri/gen/schemas/acl-manifests.json y capabilities.json: el sistema de permisos como **artefacto generado y versionado**.

## Las tres mejores ideas

### 1. La memoria de aprobaciones de herramientas: el usuario aprueba una vez y el sistema recuerda

**La idea.** Conduit guarda el hecho de que el usuario aprobo una herramienta en un contexto dado, y lo vuelve a aplicar automaticamente la proxima vez. No es "recordar la sesion": es una **memoria de permisos** persistente, con su propia tabla (0013_tool_approval_memory.sql) y su propio juego de permisos por *principal* (0024_principal_grants.sql), de modo que la memoria de aprobaciones es un caso particular del modelo general de permisos.

**Por que es buena.** Resuelve el problema real de los agentes: el interruptor de "preguntar cada vez" es tan molesto que la gente lo apaga, y entonces se pierde toda proteccion. Un modelo de "aprobacion recordada" con alcance explicito (principal + herramienta + ambito) da una experiencia fluida sin abrir la puerta.

**Donde esta.**
- apps/desktop/src-tauri/migrations/0013_tool_approval_memory.sql
- apps/desktop/src-tauri/migrations/0024_principal_grants.sql
- apps/desktop/src-tauri/migrations/0018_artifact_network_grants.sql
- apps/desktop/src-tauri/gen/schemas/acl-manifests.json (manifiestos de ACL)

### 2. El workflow como artefacto de primera clase, con permisos y programaciones propios

**La idea.** Un workflow no es un prompt guardado: es un grafo de pasos (inicio, "traer paginas", "preguntar al modelo", combinar) que corre por calendario o cuando llega algo nuevo, y que **se detiene a preguntar** en los puntos que el usuario marco. Cada workflow tiene su tabla, sus programaciones, sus permisos y sus entradas de ejecucion.

**Por que es buena.** Separar "la rutina" del "el chat" permite que la rutina sea auditable, programable y reiniciable, y que sus permisos sean *distintos* de los del chat (0022_workflow_permissions.sql). Para un daemon como MegaDaemon, que ya tiene cron.rs y task_scheduler.rs, este es el patron correcto: **la automatizacion hereda menos permisos que el operador**.

**Donde esta.**
- apps/desktop/src-tauri/migrations/0020_workflows.sql, 0021_workflow_schedules.sql, 0022_workflow_permissions.sql, 0023_workflow_run_inputs.sql

### 3. La afirmacion con cita, verificada contra la pagina de origen

**La idea.** El modo research (0033_research.sql) no produce un texto: produce una lista de afirmaciones, cada una con su cita real, y el sistema **comprueba la afirmacion contra la pagina de la que salio**. La UI muestra las decisiones de browsing: en el README, una tarjeta pide permiso la primera vez que el agente va a pulsar un enlace en un sitio, con opciones "Do it", "Always on en.wikipedia.org", "Allow on all sites" y "Dont".

**Por que es buena.** Convierte la afirmacion en un objeto verificable. Y el permiso de navegacion se **pregunta por sitio**, no globalmente, lo que es una granularidad fina y bien resuelta.

**Donde esta.**
- apps/desktop/src-tauri/migrations/0033_research.sql
- apps/desktop/src-tauri/migrations/0006_fts_search.sql (la busqueda que sostiene la cita)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/tool_policy.rs + rust-core/src/cron.rs + rust-core/src/task_scheduler.rs.**

1. **Memoria de aprobaciones en tool_policy.rs.** MegaDaemon ya clasifica capacidades con CapabilityClass y audita en SQLite. La migracion de Conduit sugiere un nivel intermedio que hoy falta: **"el usuario aprobo esto"** como estado persistente, con su invalidacion explicita (caduca, cambia el ambito, cambia el principal). En el journal de auditoria de tool_policy.rs se puede anadir una tabla de aprobaciones, y el gate puede consultarla antes de exigir confirmacion. Es un cambio pequeno y una ganancia grande de usabilidad sin perder el gate.
2. **Workflows con permisos propios y mas estrechos que los del operador.** MegaDaemon tiene cron.rs y task_scheduler.rs, pero el trabajo automatizado hereda (probablemente) el contexto del operador. Adoptar el patron de Conduit: **cada rutina declara sus permisos, y son como maximo los del principal que la creo**. Esto se implementa con la infraestructura que MegaDaemon ya tiene (CapabilityClass, service_bus.rs, meta_agent.rs), y de paso resuelve un problema de seguridad real.
3. **Afirmaciones con cita verificada contra la fuente.** El motor de agent_mejora.rs y el motor de delegate.rs podrian registrar, junto a cada afirmacion operativa ("el proveedor X fallo porque Y"), la evidencia (log, codigo, linea). La idea no es "investigar con citas", es **la afirmacion del agente va acompanada del hecho que la sostiene**, y si no se puede adjuntar, se marca como no verificada. Es el mismo esprit que el journal de agent_motor.rs: un motor caido es un estado, no una respuesta.

**Extra reutilizable:** el esquema de migraciones numeradas por capacidad es un patron de documentacion ejecutable: cada numero es una funcionalidad. MegaDaemon no tiene migraciones SQL equivalentes en rust-core (la persistencia esta repartida), y adoptarlo seria una mejora de coherencia.

**Puerto directo:**

- `apps/desktop/src-tauri/migrations/0013_tool_approval_memory.sql` (`tool_approval_memory`) -> `rust-core/src/tool_policy.rs`.
- `apps/desktop/src-tauri/migrations/0022_workflow_permissions.sql` (`workflow_permissions`) -> `rust-core/src/cron.rs`.
- `apps/desktop/src-tauri/migrations/0033_research.sql` (`research`) -> `rust-core/src/agent_mejora.rs`.

## Riesgos

- **Licencia AGPL-3.0**: el fichero se puede copiar, pero el **conjunto enlazado queda copyleft**: hay que decirlo en la licencia del daemon (o mantener el modulo aislado, sin enlazar). Veredicto de puerto: directo, con esa salvedad.
- **Producto de escritorio, no daemon**: Conduit tiene su propia UI (React, Tauri), su propio navegador embebido y sus propias apps/decks. La analogia con MegaDaemon se limita al nucleo de datos y permisos; la UI es de otra escala.
- **Migraciones como unica fuente de verdad**: leer 33 migraciones SQL es una forma valida de conocer el producto, pero con 1636 ficheros la revision profunda del nucleo Rust queda fuera de alcance en esta tanda.
- **8 stars, sin topics, WIP activo**: el producto es reciente. Los patrones de permisos y workflows son solidos conceptualmente; su madurez real no esta verificada.
- **Riesgo de sobre-ingenieria**: 33 tablas para un producto que MegaDaemon todavia tiene en fase de "estado honesto del motor". Lo transferible debe ser el concepto de memoria de aprobaciones, no el esquema.