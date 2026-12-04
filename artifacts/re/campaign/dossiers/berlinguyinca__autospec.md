# berlinguyinca/autospec

- URL: https://github.com/berlinguyinca/autospec
- License: MIT | Language: Rust | Stars: 3 | Last push: 2026-12-03
- Size: 6040 files

## Que es

AutoSpec convierte la intencion de desarrollo en artefactos duraderos: especificaciones, arboles
de issues de GitHub, gates de validacion, pull requests, evidencia de revision y memoria de
proyecto. Funciona como skills de flujo de trabajo para Codex, Claude Code y OpenCode.
El problema que declara: "el trabajo importante desaparece en un transcript de chat sin
estructura". La respuesta es un **sistema operativo para usar agentes sobre repos reales**:
aclarar la peticion, escribir el plan, partir el trabajo en issues revisables, implementar
detras de tests, probar lo que cambio y dejar un rastro inspeccionable.

## Stack

- Rust, workspace con `crates/autospec-core` y mas (`6040` ficheros en total, con
  contributions ajenas y artefactos).
- Integracion con GitHub (issues, PRs), con Codex, Claude Code y OpenCode.
- Tests por area con nombre de incidencia: `agent_role_policy.rs` ("Issue #3318: provider
  neutral role tool policies, the Pi --tools"), `autonomous_config.rs`,
  `autonomous_project_board_config.rs`, `autonomous_tier4_config.rs`,
  `config_fidelity.rs`, `rag_routing_config.rs` ("InferWeave routing, freshness,
  memory and configuration").

## Arquitectura

- **Fidelidad de la configuracion** (`crates/autospec-core/src/config_fidelity.rs`):
  "el fichero de config es una descripcion de donde..." y, en los tests, "el fichero de config
  **no es toda la configuracion**". Tipo: `StoreKind`, `MigrationPlan`,
  `StoreScan`, `MigrationVerdict`, `MigrationAudit`, `verify_migration()`,
  `RewrittenRecord`, `record_rewrite()`.
- **Ciclo de vida del output del agente** (`crates/autospec-core/src/stored_output.rs`,
  `24 KB`): "ciclo de vida del output almacenado del agente, vias de liberacion del guard y
  bloqueadores"; `DEFAULT_ESCALATION_AFTER`, `OutputState`, `ApplyCheck`,
  `OutputEvidence`, `classify()`, `Release`, `release()`,
  `Eligibility`, `eligibility()`, `SkipReasonCount`, `skip_reason_counts()`,
  `dominant_skip_line()`, `BlockedIssue`, `held_line()`, `BlockerEntry`,
  `BlockerLedger`, `format_age()`, `FrontierCounts`.

## Las tres mejores ideas

1. **El output de un agente es un objeto con estado, elegibilidad y evidencia, no un texto.**
   `crates/autospec-core/src/stored_output.rs` lo convierte en un ciclo de vida:
   `classify()` decide su `OutputState`, `ApplyCheck`/`OutputEvidence`
   comprueban si se puede aplicar, `eligibility()` decide si es elegible,
   `release()` lo libera, y `BlockerLedger` (con `BlockerEntry`,
   `held_line()`) lleva el registro de lo que lo bloquea. Hay ademas una escalada por
   antiguedad (`DEFAULT_ESCALATION_AFTER`, `format_age()`).
   Por que es buena: el texto producido por un agente no se puede governar. Convertirlo en un
   objeto con estado permite aplicar reglas (no aplicar sin evidencia, no aplicar dos veces,
   escalar si lleva mucho tiempo bloqueado) y, sobre todo, **dejar constancia de por que** algo
   no avanzo.
   Donde esta: `crates/autospec-core/src/stored_output.rs`.

2. **Un contador de razones de bloqueo con la razon DOMINANTE en una sola linea.**
   `skip_reason_counts()` agrega los motivos por los que se saltaron salidas, y
   `dominant_skip_line()` devuelve la linea que explica, en una frase, por que el sistema
   esta atascado. Se combina con `FrontierCounts` (la frontera: lo que queda por hacer).
   Por que es buena: es la generalizacion de "buscar el error que mas se repite" a un sistema
   con varias causas de bloqueo, y su resultado es legible por una persona sin un panel de
   control. Un daemon que se atasca deberia poder responder en una linea por que.
   Donde esta: `crates/autospec-core/src/stored_output.rs`.

3. **La migracion de estado se VERIFICA y deja auditoria; el fichero de config no es toda la
   configuracion.**
   `crates/autospec-core/src/config_fidelity.rs` define `verify_migration()`,
   `MigrationVerdict`, `MigrationAudit`, `StoreScan`, `MigrationPlan` y
   `RewrittenRecord`/`record_rewrite()` (que deja constancia de cada registro
   reescrito). Y el test correspondiente afirma que "el fichero de config no es toda la
   configuracion".
   Por que es buena: casi todos los fallos de migracion de estado son silenciosos: la migracion
   "funciona" pero deja registros a medias o duplicados. Con un veredicto explicito y una
   auditoria, el fallo se ve. Y la distincion entre "lo que esta en el fichero" y "lo que esta
   configurado" evita la sorpresa de un setting que no se aplica.
   Donde esta: `crates/autospec-core/src/config_fidelity.rs` y
   `crates/autospec-core/tests/config_fidelity.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/agent_mejora.rs`.**
  El motor de auto-mejora produce hoy una nota en markdown con lo ejecutado y lo fallido. Con
  la idea de autospec, cada salida del agente (una nota, un informe, un parche propuesto)
  seria un objeto con estado, evidencia y elegibilidad, y la nota incluiria el
  `dominant_skip_line()`-equivalente: **una linea que diga por que el daemon esta
  atascado**. Concreto: un `BlockerLedger` en el daemon que registre por que se rechaza o
  se aplaza cada resultado. Ganancia: el motor deja de producir texto y produce diagnostico.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs` y las migraciones de
  estado.**
  La idea de verificar la migracion con un veredicto y una auditoria encaja con el estado
  persistente del daemon (journal NDJSON, cola SQLite, notas de aprendizaje). Concreto: una
  funcion `verify_migration()` que compare el estado antes y despues de migrar y devuelva
  un veredicto mas un registro de lo reescrito. Ganancia: las migraciones dejan de ser un acto
  de fe.
- **Tercero: `rust-core/src/capability.rs`.**
  La idea de "el fichero de config no es toda la configuracion" es una advertencia util para el
  catalogo de capacidades: lo declarado en el catalogo no es lo que el daemon sabe hacer; lo que
  sabe hacer lo dice el auto-test (`gates.rs: self_test()`). Concreto: distinguir en el
  catalogo entre "declarado" y "verificado", como hacen los repos de esta tanda con
  `AnnouncementKind`/`AnnouncementConfirmation` o `OutputCeilingSource`.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/autospec-core/src/stored_output.rs` (`classify, eligibility, release, dominant_skip_line`) -> `rust-core/src/agent_mejora.rs`
- `crates/autospec-core/src/config_fidelity.rs` (`verify_migration, MigrationVerdict, MigrationAudit`) -> `rust-core/src/self_update.rs`
- `crates/autospec-core/tests/agent_role_policy.rs` (`TOOLS_SNAPSHOT, spec_for, planner_and_reviewer_policies_omit_edit_and_write`) -> `rust-core/src/tool_policy.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez y carga:** 3 estrellas pero **275 issues abiertas**, 6040 ficheros, creado el 2026-04-29.
  Mucho volumen y muchisima actividad pendiente: es un proyecto en construccion intense, con
  una gestion de issues que sugiere una comunidad o un generador. Conviene tratar las ideas como
  hipotesis a validar, no como patron probado.
- **Riesgo de escala:** `autospec-core` con miles de ficheros y una carpeta `parity/`
  en el proyecto vecino (kamin-ide) sugiere un modelo de trabajo basado en comparacion
  exhaustiva, que no escala a un proyecto con 265 modulos.
- **Limites del analisis:** se leyeron el README (primeros 1500 caracteres de 25315) y la
  superficie publica de 22 ficheros Rust de 6040. No se leyeron las implementaciones de
  `stored_output.rs` ni de `config_fidelity.rs`, ni los ficheros de skills. La
  estructura de las APIs es verificada; su semantica exacta, NO VERIFICADA.
