# tcurtsinger/Gathr

- URL: https://github.com/tcurtsinger/Gathr
- License: Apache-2.0 y MIT (doble licencia, con LICENSE-APACHE y LICENSE-MIT) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 861 files

## Que es

Una app de escritorio (Tauri) donde varios agentes de IA trabajan **como equipo en un mismo chat**: Claude Code, Codex, Gemini y Amazon Bedrock, con las cuentas del propio usuario y en el propio ordenador. La division es explicita: **un lead reparte el trabajo, los companeros construyen, un revisor protesta, y el usuario lo lee todo**. Los agentes se nombran entre si con @, **citan la linea con la que no estan de acuerdo y dicen por que**, y los companeros **comprueban la respuesta del lead antes de que el usuario se fíe de ella**. Al lado del chat hay un tablero de tareas.

## Stack

- **Rust** (302 .rs) en crates/gathr (el nucleo) y crates/gathr-app (la app Tauri, con follow.rs, notify.rs, update.rs).
- **SQLite con 66 migraciones numeradas**: crates/gathr/migrations/0001_init.sql hasta 0066_agent_picture.sql, cada una con el nombre de la capacidad que anade.
- **Doble licencia MIT + Apache-2.0**: puerto directo a rust-core/src/ permitido; el fichero portado conserva el aviso de la licencia elegida.
- **Design**: DESIGN.md, PRODUCT.md, .impeccable/design-full.md, AGENTS.md.
- **Permisos de ventana**: crates/gathr-app/capabilities/{folder,theme,window}.json.

## Arquitectura

- crates/gathr/migrations/   66 migraciones, una por capacidad. Los nombres son la
-                            documentacion del producto:
-   0002_turns, 0003_accounts, 0004_agents, 0005_engine_sessions, 0006_teams,
-   0007_approvals, 0008_tasks, 0011_pauses, 0013_engine_waits, 0015_search,
-   0017_task_heard_in, 0018_check_approvals, 0019_up_to_date_wait, 0020_check_runs,
-   0021_agent_messages, 0025_agent_context, 0027_chat_state, 0028_thinking,
-   0029_review_only, 0030_compact_told, 0034_review_judged, 0035_friction,
-   0036_wait_seen, 0037_landings, 0039_quiet, 0040_review_notes, 0046_asks,
-   0047_plans, 0048_hold, 0049_held_turns, 0053_cut_turns_stopped,
-   0055_topics, 0057_reads, 0058_chat_of_one, 0061_failed_at, 0064_board_lines
- crates/gathr-app/           la app: follow (seguimiento), notify, update

## Las tres mejores ideas

### 1. Los companeros COMPRUEBAN la respuesta del lead antes de que el usuario se fie

**La idea.** El README lo describe en una frase: "Teammates check the lead's answer before you rely on it." Y el mecanismo es concreto: **un agente nombra a otro con @, cita la linea exacta con la que no esta de acuerdo y explica por que**. No es un "voto": es una cita con su argumento. El historial conserva esas citas (migraciones 0021_agent_messages, 0054_message_picks, 0056_replies).

**Por que es buena.** Convierte la revision en un artefacto citable: el disagreement queda anclado a una linea concreta y es recuperable despues. Sin esto, "el revisor dijo que no" es un rumor; con esto, es una cita con su razon. Es la diferencia entre un chat de agentes y una revision de verdad.

**Donde esta.**
- crates/gathr/migrations/0021_agent_messages.sql, 0054_message_picks.sql, 0056_replies.sql, 0055_topics.sql
- crates/gathr/migrations/0029_review_only.sql y 0034_review_judged.sql (la revision como estado con juicio)
- El comportamiento descrito en el README (la parte "One chat. A whole team.")

### 2. El estado de aprobacion por AGENTE, con la pregunta al usuario y las opciones

**La idea.** "A command, an edit or a risky push waits for your yes, as each agent's approval mode says." Es decir, **cada agente tiene su propio modo de aprobacion**, y cuando el agente necesita permiso, la pregunta llega con **opciones concretas** (la captura del README muestra una pregunta con tres opciones y "Something else"). El estado vive en su propio esquema (0007_approvals.sql, 0018_check_approvals.sql).

**Por que es buena.** Convierte el permiso en una interaccion con un conjunto de respuestas, no en un si/no generico, y hace que el modo sea una propiedad del agente y no del sistema. Para una flota, esto es la diferencia entre "el agente pregunta 40 veces" y "el agente pregunta con opciones y el usuario elige el patron una vez".

**Donde esta.**
- crates/gathr/migrations/0007_approvals.sql y 0018_check_approvals.sql
- crates/gathr/migrations/0046_asks.sql (las preguntas al usuario con sus opciones)
- crates/gathr/migrations/0019_up_to_date_wait.sql y 0013_engine_waits.sql (la espera con condicion)

### 3. El producto medido en su propio esquema: friccion, silencio, esperas vistas y aterrizajes

**La idea.** Entre las 66 migraciones hay un grupo que no es "funcionalidad" sino **medicion de la experiencia**: 0035_friction.sql (la friccion), 0036_wait_seen.sql (las esperas que el usuario ha visto), 0039_quiet.sql (el silencio), 0037_landings.sql y 0038_landing_looks.sql (los aterrizajes y como se ven), 0011_pauses.sql (las pausas), 0049_held_turns.sql (los turnos en espera).

**Por que es buena.** El producto **mide su propia friccion**. Es la misma disciplina que el modulo agent_mejora.rs de MegaDaemon (que mide ejecuciones, fallos y errores repetidos) pero aplicada a la interaccion: cuanto tiempo paso el usuario esperando, cuantas veces le interrumpieron, cuanto silencio hubo. Si el motor de auto-mejora de MegaDaemon midiera tambien la friccion del jefe (cuanto tiempo estuve esperando al daemon), tendria el equivalente.

**Donde esta.**
- crates/gathr/migrations/0035_friction.sql, 0036_wait_seen.sql, 0039_quiet.sql, 0037_landings.sql, 0038_landing_looks.sql, 0011_pauses.sql, 0049_held_turns.sql
- crates/gathr/migrations/0008_tasks.sql y 0064_board_lines.sql (el tablero como estado)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/subagentes.rs + rust-core/src/agent_mejora.rs + rust-core/src/tool_policy.rs + rust-core/src/board.rs.**

1. **La cita con la linea discrepante, en el motor de auto-mejora.** Hoy agent_mejora.rs agrupa fallos por kind y busca el error que se repite. La idea de Gathr: **cada discrepancia o cada fallo se ancla a la linea exacta y a la afirmacion concreta**, y se conserva el argumento del que lo dijo. Asi, "este error se repite" deja de ser una categoria y pasa a ser "esta afirmacion sobre el proveedor, hecha en este punto, resulto falsa tres veces". Es la diferencia entre un contador y una memoria.
2. **El modo de aprobacion por agente, con opciones concretas.** tool_policy.rs tiene CapabilityClass y un gate unico. La idea: **cada agente tiene su politica de aprobacion**, y cuando el gate pide permiso, la pregunta se formula con **opciones** ("aprobar siempre este tipo", "esta vez", "nunca", "otra cosa"). Y el gate debe registrar la eleccion. Es un cambio pequeno en la UI y grande en la usabilidad del daemon, que hoy interrumpe con si/no.
3. **Medir la friccion del jefe, no solo la del motor.** El motor de auto-mejora de MegaDaemon mide ejecuciones y fallos. La idea de Gathr: medir tambien **cuanto tiempo paso el jefe esperando una respuesta del daemon, cuantas veces le interrumpieron y cuanto silencio hubo**. Con esos tres numeros, el motor puede optimizar por lo que de verdad molesta. Y el esquema de 66 migraciones demuestra que se puede persistir cada capacidad en su propia migracion, con el nombre como documentacion.

**Extra reutilizable:** la idea de "el estado de una sesion de agente es un objeto con historia de turnos, esperas, aprobaciones y compactaciones" (0027_chat_state, 0028_thinking, 0030_compact_told) es el equivalente del acp_sesion_store.rs de MegaDaemon, y muestra que conviene que el store de sesiones guarde tambien el **por que** de cada espera, no solo el resultado.

**Puerto directo:**

- `crates/gathr/migrations/0035_friction.sql` (`friction`) -> `rust-core/src/agent_mejora.rs`.
- `crates/gathr/migrations/0018_check_approvals.sql` (`project_check_allowed`) -> `rust-core/src/tool_policy.rs`.
- `crates/gathr/migrations/0021_agent_messages.sql` (`agent_messages`) -> `rust-core/src/agent_mejora.rs`.
- `crates/gathr/migrations/0046_asks.sql` (`asks`) -> `rust-core/src/meta_agent.rs`.

## Riesgos

- **Doble licencia Apache-2.0 + MIT** (LICENSE-APACHE, LICENSE-MIT): el puerto es directo eligiendo cualquiera de las dos ramas; el fichero portado conserva la cabecera y el aviso de la elegida, y se anota en docs/ACP_VENDOR_LICENSE.md.
- **0 stars, sin topics, muy reciente, y el propio README marca "Status: early"**: la validez del diseno es teorica, aunque el producto se declara en desarrollo temprano.
- **Producto de escritorio (Windows y macOS) con cuentas propias**: el contexto de Gathr es el de un usuario con varias cuentas de pago; el de MegaDaemon es un daemon que enruta a cuentas gratuitas por diseño. Las ideas de aprobacion y de medicion son transferibles; la de "lead + equipo" choca con el modelo de delegacion oportunista de delegate.rs.
- **Riesgo de complexity: 66 migraciones para un producto en estado early** muestran lo que pasa cuando el esquema crece sin una politica de consolidacion. Para MegaDaemon, que ya tiene 259 modulos, el numero de estados posibles es el riesgo real.
- **El "lead" como rol central**: MegaDaemon tiene meta_agent.rs (meta-agente) y subagentes.rs. Adoptar el lead con companeros que le discuten es posible, pero el coste de prompts se multiplica; el hallazgo (citacion con linea) es lo que aporta, no la jerarquia.