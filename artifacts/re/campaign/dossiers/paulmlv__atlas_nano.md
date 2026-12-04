# paulmlv/atlas_nano

- URL: https://github.com/paulmlv/atlas_nano
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 52 files

## Que es

Una herramienta diminuta (52 ficheros) que **etiqueta y contabiliza** las conversaciones locales de Claude Code y Codex para saber en que se gasta el tiempo y los tokens. Lee las sesiones que esos clientes guardan en el disco, **precia cada peticion a precios de lista de API**, y manda el texto seleccionado a tu cliente de Claude Code o de Codex **ya instalado** para que etiquete el tipo de trabajo y el tema de cada sesion. No tiene servidores propios: usa la suscripcion que el usuario ya paga. La documentacion esta separada por documento (LABELING.md, PRIVACY.md, REPORT.md, TAXONOMY.md, NEXT_STEPS.md) y cada numero del informe tiene su definicion escrita.

## Stack

- **Rust** (25 .rs), sin dependencias pesadas, rust-toolchain.toml fijado, rustfmt.toml, deny.toml (control de licencias).
- **Instalador**: install.sh con SHA-256, ATLAS_NANO_INSTALL_DIR y ATLAS_NANO_VERSION.
- **Entradas**: src/ingest/{claude.rs,codex.rs,completeness.rs,timing.rs,mod.rs}.
- **Precios**: src/prices.toml (datos versionados) y src/prices.rs.
- **Etiquetado**: src/label.rs, src/labeler.rs, src/prompt.rs, prompts/label.md, prompts/labels.md.
- **Salidas**: src/report.rs, src/dashboard.rs, src/account.rs, src/taxonomy.rs.

## Arquitectura

- src/ingest/       lectura de las sesiones locales de Claude y Codex
-   completeness.rs  CUANTO de la sesion esta leida (una sesion truncada no se contabiliza como completa)
-   timing.rs        el intervalo temporal de cada turno
- src/prices.rs + src/prices.toml   los precios de lista, como dato versionado
- src/labeler.rs    manda el texto al cliente local para que lo etiquete
- src/label.rs, src/prompt.rs, prompts/*.md   el prompt y la taxonomia
- src/report.rs, src/dashboard.rs   el informe y su presentacion
- src/account.rs    que cuenta se esta usando
- src/place.rs, src/paint.rs, src/timestamp.rs   presentacion
- src/config.rs, src/configure.rs, src/cli.rs, src/run.rs

## Las tres mejores ideas

### 1. Etiquetar con el cliente que ya tienes: cero coste marginal y cero servidor propio

**La idea.** En vez de llamar a una API de pago para clasificar cada conversacion, Atlas Nano **reutiliza el cliente de Claude Code o Codex que el usuario ya tiene instalado y ya paga**: les pasa el texto de la sesion y les pide una etiqueta. El propio README lo dice: "sends selected conversation text through your installed Claude Code or Codex client to label each session's type of work and topic. Atlas Nano has no servers of its own."

**Por que es buena.** Es una solucion elegante al problema de "anadir una feature que necesita un LLM" cuando el usuario ya tiene un LLM pagado: **el coste marginal es cero y no hay que gestionar claves, cuotas ni un servidor**. Y la etiqueta sale en el formato del cliente, no en un formato propietario.

**Donde esta.**
- src/labeler.rs (la llamada al cliente local), src/label.rs (el resultado)
- prompts/label.md (el prompt) y prompts/labels.md (la taxonomia)
- docs/LABELING.md con la seccion "what is sent"

### 2. La COMPLETITUD de la ingestion: una sesion truncada no se contabiliza como completa

**La idea.** Hay un modulo dedicado a responder "cuanto de esta sesion he leido de verdad", separado del modulo que la lee (ingest/completeness.rs, e ingest/timing.rs para los intervalos). El dato de contabilidad se calcula sobre sesiones cuya Completitud se ha medido, no sobre lo que seOURCE en el fichero.

**Por que es buena.** Es la diferencia entre un informe fiable y uno que fluctuaria cada vez que el daemon escribe. En MegaDaemon, cuyo historial esta en agent_loop.rs y board.rs y cuyos ficheros se escriben de forma incremental, esta distincion es critica: **un fichero de sesion a medio escribir es el caso normal, no la excepcion**.

**Donde esta.**
- src/ingest/completeness.rs
- src/ingest/timing.rs
- src/ingest/{claude.rs,codex.rs} (los lectores por cliente)

### 3. Cada numero del informe tiene su definicion escrita, y los precios son un dato versionado

**La idea.** docs/REPORT.md define "the printed report, the CSV and JSON, and **how each number is defined**". Y los precios de lista no estan hardcodeados: viven en src/prices.toml, un fichero de datos que se puede revisar con un diff. Hay ademas docs/TAXONOMY.md con "how conversations are labeled, and the pull request mapping".

**Por que es buena.** Un informe de gasto sin definiciones es un informe que nadie cree. Y poner los precios en un fichero de datos hace que actualizar el coste sea un cambio revisable, no un cambio de codigo.

**Donde esta.**
- docs/REPORT.md, docs/TAXONOMY.md
- src/prices.toml + src/prices.rs
- src/report.rs (los numeros), src/taxonomy.rs (la taxonomia y el mapeo de PR)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/agent_mejora.rs + rust-core/src/quota_guard.rs + rust-core/src/price_table.rs.**

1. **Etiquetar el gasto con el motor que ya se tiene.** MegaDaemon ya tiene price_table.rs (precios) y quota_guard.rs (uso real). Falta la capa de "que clase de trabajo genera este gasto". La idea de Atlas Nano es la mas economica posible: **reutilizar el motor local (SEERE) o el propio agente para etiquetar**, sin llamadas de pago. Con el estado honesto que ya define agent_motor.rs, la regla seria: si hay motor local, se usa el local; si no, la etiqueta se queda sin hacer y se dice. Concretamente, en agent_mejora.rs (que ya agrupa por kind) el "kind" podria pasar a ser una etiqueta clasificada, no solo un identificador de la cola.
2. **La completitud de la ingestion antes de contabilizar.** El historial de MegaDaemon (agent_loop.rs, board.rs, y el journal que lee agent_mejora.rs) se escribe de forma incremental y puede estar truncado en el momento de la lectura. Adoptar el patron: **cada lectura mide cuanto se leyo de verdad y solo contabiliza lo que se leyo completo**. Sin esto, el motor de auto-mejora aprende de tareas a medias, que es exactamente la clase de dato que produce conclusiones falsas.
3. **La definicion escrita de cada numero del informe.** agent_mejora.rs escribe una nota de aprendizaje con conteos de ejecuciones exitosas y fallidas. La idea de Atlas Nano: **cada numero de esa nota lleva su definicion escrita** (que es una ejecucion, que cuenta como fallida, que ventana de tiempo), y los precios viven en un fichero de datos (price_table.rs ya existe para eso). Con eso, la nota deja de ser una opinion y pasa a ser un hecho medido con unidades declaradas, que es el criterio que el propio modulo ya dice aplicar.

**Extra reutilizable:** el modo --confirm (imprimir la estimacion y preguntar antes) y el modo --no-label (solo contabilidad, sin ninguna llamada a modelo) son dos modos de degradacion limpia: **la funcionalidad se puede usar sin la parte que cuesta o que toca la privacidad**. Para MegaDaemon, cuyo agente_motor.rs ya distingue "respuesta real" de "fallo disfrazado", estos dos modos son el mismo principio aplicado a la privacidad.

**Puerto directo:**

- `src/ingest/completeness.rs` (`completeness`) -> `rust-core/src/agent_mejora.rs`.
- `src/prices.rs` (`prices`) -> `rust-core/src/price_table.rs`.
- `src/labeler.rs` (`labeler`) -> `rust-core/src/agent_mejora.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **1 star, sin topics, muy reciente**: sin validacion externa.
- **Solo lectura de sesiones locales de Claude Code y Codex**: su valor esta atado a los formatos de sesion de esos dos clientes. Cuando esos formatos cambien, el ingestor se rompe. Para MegaDaemon, que ya tiene acp_sesion_store.rs y agent_loop.rs, lo que se toma es el patron (completitud, precios como dato), no el lector.
- **Riesgo de privacidad**: el texto de las conversaciones se envia al proveedor del cliente. El repo lo documenta (docs/PRIVACY.md y la seccion "what is sent"), pero el principio "no hay servidores propios" no significa "no hay salida de datos". Para MegaDaemon, que maneja material forense, esta distincion hay que mantenerla explicita en la UI.
- **La calidad depende de la taxonomia**: si las etiquetas no son utiles, la herramienta no sirve; y la taxonomia necesita mantenimiento cuando el trabajo del usuario cambia. Es una dependencia de mantenimiento que hay que reconocer antes de adoptar el patron.