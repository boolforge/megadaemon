# geminik23/ai-agents

- URL: https://github.com/geminik23/ai-agents
- License: MIT/Apache-2.0 (dual) | Language: Rust | Stars: 39 | Last push: 2026-11-29
- Size: 741 files

## Que es

"Un YAML = Cualquier agente". Un framework en Rust para construir agentes de IA a partir de una
**unica especificacion YAML**, sin escribir codigo para los casos comunes.
El repositorio es un workspace con muchos crates, cada uno con una responsabilidad:
`ai-agents-core`, `ai-agents-context`, `ai-agents-facts`,
`ai-agents-disambiguation`, `ai-agents-observability`, `ai-agents-eval`,
`ai-agents-skills`, entre otros. Publicado en crates.io (`ai-agents`) con
documentacion propia en `ai-agents.rs`.

## Stack

- Rust, publicado en crates.io y en docs.rs; licencia Apache-2.0.
- Workspace con crates por capacidad (context, facts, disambiguation, observability, eval,
  skills) mas `examples/rust/`.
- YAML como formato de declaracion del agente.
- MCP entre los proveedores de herramientas.

## Arquitectura

- **Redaccion** en dos crates distintos, con proposito distinto:
  `crates/ai-agents-eval/src/redaction.rs` (`RedactedString`, `redact_text()`,
  `redact_value()`) y `crates/ai-agents-observability/src/redaction.rs`
  (`Redactor`, `truncate_chars()`, `stable_hash()`).
- **Proveedor de contexto** (`crates/ai-agents-context/src/provider.rs`): `trait
  ContextProvider`, un trait de una sola linea.
- **Desambiguacion** (`crates/ai-agents-disambiguation/src/config.rs`, `11 KB`):
  `DisambiguationConfig`, `DetectionConfig`, `AmbiguityAspect`,
  `ClarificationConfig`, `ClarificationStyle`, `MaxAttemptsAction`,
  `ContextConfig`, `SkipCondition`, `CacheConfig`,
  `StateDisambiguationOverride`, `SkillDisambiguationOverride`.
- **Hechos y memoria** (`crates/ai-agents-facts/src/config.rs`): `ActorMemoryConfig`,
  `IdentificationConfig`, `IdentificationMethod`, `InjectionConfig`,
  `InjectionMode`, `PrivacyConfig`, `FactsConfig`, `CategoryDefinition`.
- **Router de skills** (`crates/ai-agents-skills/src/router.rs`): `SkillRouter`.

## Las tres mejores ideas

1. **La desambiguacion es una MAQUINA DE ESTADOS con presupuesto de intentos y overrides
   por ambito.**
   `crates/ai-agents-disambiguation/src/config.rs` no dice "si no esta claro, pregunta":
   modela los aspectos de ambiguedad (`AmbiguityAspect`), el estilo de pregunta
   (`ClarificationStyle`), el **maximo de intentos** y **que hacer al agotarlos**
   (`MaxAttemptsAction`), las condiciones de salto (`SkipCondition`), la cache
   (`CacheConfig`) y los overrides por estado y por skill
   (`StateDisambiguationOverride`, `SkillDisambiguationOverride`).
   Por que es buena: preguntar al usuario sin limite es una forma de bloquear el agente; no
   preguntar nunca produce trabajo equivocado. Con un presupuesto de intentos y una accion
   declarada al agotarlo, el agente tiene un comportamiento **finito y definido** ante la
   ambiguedad. Y los overrides por skill y por estado evitan que una regla global se aplique a
   un caso donde no toca.
   Donde esta: `crates/ai-agents-disambiguation/src/config.rs`.

2. **Redaccion como tipo propio, en dos capas: una para el contenido y otra para la
   observabilidad.**
   El crate de evaluacion define `RedactedString` con `redact_text()` y
   `redact_value()` (redaccion del valor); el de observabilidad define `Redactor` con
   `truncate_chars()` y `stable_hash()`.
   Por que es buena: el hash estable resuelve el problema de "identificar este fragmento sin
   exponerlo": se puede correlacionar un texto entre ejecuciones sin guardarlo. Y el truncado
   con limite de caracteres es lo que evita que un log crezca sin limite justo cuando algo va
   mal.
   Donde esta: `crates/ai-agents-eval/src/redaction.rs` y
   `crates/ai-agents-observability/src/redaction.rs`.

3. **Los hechos sobre el usuario tienen una politica de privacidad y un modo de inyeccion
   declarados.**
   `crates/ai-agents-facts/src/config.rs` separa `FactsConfig` (que se extrae),
   `CategoryDefinition` (categorias de hechos), `IdentificationConfig` con
   `IdentificationMethod` (como se identifica al actor),
   `InjectionConfig` con `InjectionMode` (como se inyectan en el prompt) y
   `PrivacyConfig` (que se puede guardar).
   Por que es buena: separar "que sabemos del usuario" de "como lo usamos" y de "que
   almacenamos" evita el fallo tipico de la memoria de agente: recordar de mas y no poder
   explicar por que. Con `PrivacyConfig`, el forget se decide por politica y no por
   buen juicio en el momento.
   Donde esta: `crates/ai-agents-facts/src/config.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/profile_analysis.rs` (o el modulo de
  memoria y briefing del agente).**
  La idea de la desambiguacion como maquina de estados con presupuesto. Concreto: cuando la
  peticion del usuario al daemon es ambigua, que el agente tenga un limite de intentos de
  aclaracion y una accion declarada al agotarlo (por ejemplo, asumir lo mas conservador y
  seguir), en vez de preguntar en bucle o adivinar en silencio. Y que el limite sea configurable
  por`kind`.
  Ganancia: el agente se atasca menos y su comportamiento ante la ambiguedad es predecible.
- **Punto de integracion secundario: `rust-core/src/agent_digest.rs` y los logs.**
  La idea del hash estable y el truncado con limite. Concreto: al escribir el digest de una
  sesion, correlacionar fragmentos con un hash estable en vez de con el texto, y truncar a un
  numero de caracteres declarado. Ganancia: los logs crecen de forma acotada y se puede
  seguir una traza entre ejecuciones sin filtrar contenido.
- **Tercero: `rust-core/src/profile_analysis.rs`.**
  La idea de separar hechos, uso y almacenamiento. Concreto: la memoria del daemon (por ejemplo
  el perfil del usuario o los hechos del dispositivo) con tres politicas declaradas: que se
  guarda, como se inyecta en el prompt y que es privado. Ganancia: Forget y privacy por
  politica, no por criterio.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/ai-agents-disambiguation/src/config.rs` (`MaxAttemptsAction, ClarificationStyle, SkipCondition`) -> `rust-core/src/agent_core.rs`
- `crates/ai-agents-observability/src/redaction.rs` (`Redactor, stable_hash, truncate_chars`) -> `crates/redact/src/lib.rs`
- `crates/ai-agents-facts/src/config.rs` (`PrivacyConfig, InjectionMode`) -> `rust-core/src/profile_analysis.rs`

## Riesgos

- **Licencia dual MIT/Apache-2.0** (ficheros `LICENSE-MIT` y `LICENSE-APACHE` leidos). Veredicto de puerto: permiso de copia claro; se porta a `rust-core/src/` bajo una de las dos (Apache-2.0, por su aviso de patente) y la atribucion se anota en el aviso de licencias del daemon.
- **Madurez (a favor):** 39 estrellas, solo 2 issues abiertas, **creado en marzo de 2024**: es
  el repo mas antiguo de la tanda y con uso sostenido. Publicado en crates.io con docs.rs.
- **Riesgo de dependencia de YAML:** un framework declarativo arrastra la dependencia de un
  formato de configuracion y de su esquema. Si el esquema no esta versionado y validado (que es
  lo que hacen otros repos de esta tanda: JSON Schema versionado, ABI con version), cualquier
  cambio rompe a los usuarios en silencio.
- **Limites del analisis:** se leyeron el README (10.5 KB) y la superficie publica de 22 ficheros
  Rust de 741. No se leyeron las implementaciones de los crates, que son la mayor parte del
  proyecto. El comportamiento exacto de la desambiguacion, de la redaccion y de la memoria es
  NO VERIFICADO.
