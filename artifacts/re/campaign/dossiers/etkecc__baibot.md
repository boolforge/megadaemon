# etkecc/baibot

- URL: https://github.com/etkecc/baibot
- License: AGPL-3.0 | Language: Rust | Stars: 257 | Last push: 2026-12-01
- Size: 296 files

## Que es

Un bot de IA para Matrix: texto, voz, transcripcion, imagen y mas, con eleccion de proveedor
(Anthropic, Groq, LocalAI, OpenAI, Venice y muchos mas) y **mezcla y combinacion de modelos**
dentro de una misma habitacion.
El README lo define como una alternativa mas privada y con mas funciones a
`matrix-chatgpt-bot`, influenciado por `chaz` pero sin usar la CLI de AIChat: todo se
hace **en proceso, sin bifurcar**.
El usuario de referencia es etke.cc, que gestiona servidores Matrix: el bot nace de un caso real
multiusuario.

## Stack

- Rust, sin dependencias de CLI externas: todo en proceso.
- Matrix como transporte (homeserver, autenticacion de usuario).
- Workspace Cargo con modulos `src/bot/`, `src/agent/`, `src/entity/`,
  `src/strings/`, `src/config/`.
- Proveedores de LLM y de medios plugables (`docs/providers.md`).
- 257 estrellas y 29 issues abiertas: es el repositorio con mas actividad de esta tanda
  (creado en septiembre de 2024).

## Arquitectura

- **Contexto de configuracion** (`src/entity/room_config_context.rs`):
  `RoomConfigContext`, que es la resolucion de configuracion por habitacion (alcance)
  sobre la global.
- **Configuracion** (`src/entity/cfg/config.rs`, `22 KB`): `Config`,
  `ConfigUserAuth`, `ConfigHomeserver`, `Avatar`, `ConfigUser`.
- **Proveedor de agente** (`src/agent/provider/entity/agent_provider.rs`):
  `AgentProvider`, `AgentProviderInfo`, con el contrato
  `src/agent/provider/config.rs` (`trait ConfigTrait`).
- **Catalogo de mensajes** (`src/strings/`). Es la parte mas reveladora: los ficheros
  `global_config.rs` y `room_config.rs` enumeran **una funcion por cada estado
  posible de la configuracion**: `no_permissions_to_administrate`,
  `not_allowed_to_use_agent_in_global_config`,
  `global_config_lacks_specific_agent_for_purpose`,
  `configured_to_use_agent_for_purpose`,
  `configures_agent_for_purpose_but_does_not_exist`,
  `configures_agent_for_purpose_but_agent_does_not_support_it`,
  `reconfigured_to_use_agent_for_purpose`,
  `reconfigured_to_not_specify_agent_for_purpose`, `value_was_set_to`,
  `value_was_unset`. Y lo mismo en el ambito de habitacion
  (`room_not_configured_with_specific_agent_for_purpose`, etc.), mas
  `src/strings/provider.rs` (`invalid`, `invalid_configuration_for_provider`,
  `providers_list_intro`, `help_how_to_choose_heading`, ...) y
  `src/strings/usage.rs` (`intro`).

## Las tres mejores ideas

1. **Cada causa de fallo de configuracion tiene su propio mensaje, y el catalogo de mensajes
   ES el catalogo de estados.**
   Los modulos `src/strings/global_config.rs` y `src/strings/room_config.rs` no
   tienen un "error generico": tienen una funcion por cada situacion, incluyendo las
   transiciones ("se ha reconfigurado para...", "el valor se ha quitado") y los fallos
   especificos ("el agente configurado no existe", "el agente configurado no soporta este
   proposito", "no hay agente especifico configurado para este proposito").
   Por que es buena: convierte la configuracion en un sistema de estados con vocabulario
   propio, y garantiza que el usuario sabe **que hacer**. Un unico mensaje generico obliga a
   leer el codigo; un catalogo de mensajes obliga a enumerar los estados al disenar, y por tanto
   hace visible cualquier estado que se haya olvidado.
   Donde esta: `src/strings/global_config.rs`, `src/strings/room_config.rs`,
   `src/strings/provider.rs`.

2. **Un agente por PROPOSITO, no un agente.**
   El vocabulario de la configuracion es siempre "agente para un proposito": hay un agente
   para resumir, otro para traducir, otro para programar. El README lo describes como "mixing &
   matching models", y la configuracion dice que agente se usa en cada caso.
   Por que es buena: separa el "modelo" (una capacidad tecnica) del "proposito" (una
   necesidad). Con esa separacion, cambiar de modelo no obliga a reconfigurar el proposito, y
   auditar "que agente se usa para esto" es inmediato. Tambien permite que un proposito no
   tenga agente asignado (y que el sistema lo diga con precision).
   Donde esta: `src/entity/cfg/config.rs`, `src/entity/room_config_context.rs`,
   `src/agent/provider/entity/agent_provider.rs`.

3. **La configuracion se resuelve con un AMBITO (sala) encima de otro (global), y ambos
   contextos se pueden consultar por separado.**
   `RoomConfigContext` es el tipo que representa "la configuracion en vigor aqui", y las
   cadenas de mensajes estan duplicadas por ambito
   (`global_config.rs` frente a `room_config.rs`), lo que revela que el sistema
   distingue los dos niveles de forma explicita.
   Por que es buena: en un sistema multiusuario, la pregunta "por que esta configuracion y no
   la otra" es la primera pregunta del usuario. Con el contexto de alcance explicito, la
   respuesta ("esta es la de la habitacion, que sustituye a la global en este punto") es
   inmediata. Y duplicar el catalogo de mensajes por ambito es la forma de obligar a que ambos
   ambitos tengan el mismo nivel de detalle.
   Donde esta: `src/entity/room_config_context.rs` y los dos modulos de `src/strings/`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/capability.rs` y `rust-core/src/gates.rs`.**
  La idea del catalogo de estados con un mensaje por estado encaja con el catalogo de
  capacidades: cada capacidad tiene estados (implementada, no implementada, necesita repo,
  degradada) y cada estado merece su propio mensaje y su remedio. Concreto: un modulo
  `mensajes` en el daemon donde cada situacion posible (no encontrada, no permitida,
  no soportada por este proveedor, expirada, degradada) tenga su funcion propia, y que el
  motor de auto-mejora (`agent_mejora.rs`) las use en la nota de aprendizaje. Ganancia:
  el daemon deja de responder "error" y empieza a responder "que hacer".
- **Punto de integracion secundario: `rust-core/src/agent_core.rs`.**
  La idea del agente por proposito encaja con el catalogo de `kind` de tareas: cada
  proposito puede tener un agente o un modelo asignado, distinto del modelo general. Concreto:
  un mapa proposito -> agente en la configuracion, con la misma semantica de "no hay agente
  para este proposito".
- **Tercero: `rust-core/src/delegate.rs`.** La combinacion de modelos por proposito es el
  equivalente de la "mezcla y combinacion" de baibot: en lugar de elegir un proveedor para
  toda la tarea, elegir por sub-paso (extraer con uno, sintetizar con otro). El motor de
  delegacion ya tiene `PlanStep` y `capabilities_del_trabajo()`, que son el hueco
  natural donde encajar.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/strings/global_config.rs` (`no_permissions_to_administrate, not_allowed_to_use_agent_in_global_config, global_config_lacks_specific_agent_for_purpose`) -> `rust-core/src/capability.rs`
- `src/strings/room_config.rs` (`room_not_configured_with_specific_agent_for_purpose, configured_to_use_agent_for_purpose, configures_agent_for_purpose_but_does_not_exist`) -> `rust-core/src/capability.rs`
- `src/entity/room_config_context.rs` (`RoomConfigContext`) -> `rust-core/src/power_policy.rs`
- `src/agent/provider/entity/agent_provider.rs` (`AgentProvider, AgentProviderInfo`) -> `rust-core/src/provider_catalog.rs`

## Riesgos

- **Licencia AGPL-3.0** (fichero `LICENSE` de la raiz, leido; cabecera "GNU AFFERO GENERAL PUBLIC LICENSE Version 3"). Veredicto de puerto: el fichero se copia, pero el conjunto enlazado queda AGPL-3.0: hay que decirlo en la licencia del daemon.
- **Portabilidad del codigo:** puerto directo a `rust-core/src/capability.rs`, `rust-core/src/power_policy.rs`, `rust-core/src/provider_catalog.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez (a favor):** 257 estrellas, 29 issues, creado en septiembre de 2024: es el mas viejo
  y mas usado de la tanda, con dos años de historia. Eso da confianza en que el diseno aguanta.
  En contra: un bot de Matrix en 2024 tiene un conjunto de requisitos (Matrix, homeserver) que
  ya han cambiado, y parte de su valor esta en lo que ya resuelvio.
- **Limites del analisis:** se leyeron el README (5 KB) y la superficie publica de 22 ficheros
  Rust de 296. No se leyeron las implementaciones de configuracion ni la logica de agentes, ni
  los ficheros de `src/strings/` completos (solo sus nombres de funcion). El catalogo de
  estados es verificado por sus firmas; el texto de los mensajes, NO VERIFICADO.
