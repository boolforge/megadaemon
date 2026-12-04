# vstaln/gray-codex-sub

- URL: https://github.com/vstaln/gray-codex-sub
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 36 files (197 KB de repo), repo diminuto y muy legible

## Que es
Un *sidecar* de proveedor para el plugin "gray": permite que gray ejecute turnos **con tu plan de ChatGPT** en lugar de con una API key. El diseño es explícito: "gray owns the agent loop, tools, approvals, and compaction — the plugin drives pooled `codex app-server` children, the Codex CLI's own engine, behind a per-turn loopback relay". Es decir: el bucle de agente, las herramientas, las aprobaciones y la compactación siguen siendo del anfitrión; este repo sólo aporta el acceso a la cuota del plan, con un relay en loopback **por turno**. El público: quien ya paga ChatGPT y quiere usar su cuota como proveedor.

## Stack
Rust puro, 36 ficheros, dependencias mínimas (`Cargo.toml` con lo justo). `plugin.sh` para instalar el plugin. Tests en `tests/`. Sin servidor, sin daemon, sin base de datos.

## Arquitectura
- `src/session.rs` — el corazón: `LiveSession`, `ParkedCall`, `Claim`, `kind`, `take`, `give_back`, `ItemAcc`, `Wire`. Un `Claim` se puede **tomar y devolver**: si un hijo de `codex app-server` no está listo, la llamada se aparca (`ParkedCall`) y luego se devuelve.
- `src/chat.rs` — la preparación del turno: `PreparedTurn`, `normalize_input_schema`, `prepare_turn`, `content_to_user_input`, `item_kind`, `assistant_side`.
- `src/relay.rs` — el relay por turno: `RelayIntent`, `start_turn_server`, `handle_conn`, `wait_turn`, `Wait`, `client_gone`.
- `src/plan/oauth.rs` — el login: `Endpoints`, `pkce_challenge`, `random_token`, `Attempt`.
- `src/plan/store.rs` — el pool de cuentas: `Account`, `PoolView`, `mutate_pool`, `has_plan_pool`, `accounts`.
- `src/accounts.rs` — el estado y la salud de cada cuenta (`Account`, `Health`, `Entry`, `State`).
- `src/main.rs` — el arranque (`stdin_pump`, `diag`, `plan`, `Shared`).

## Las tres mejores ideas
1. **La frontera de responsabilidad es explícita: el bucle de agente es del anfitrión, el sidecar sólo mueve bytes.** La idea: **un componente que hace una sola cosa y no reimplementa el bucle del otro es mucho más fácil de auditar y de combinar**. Dónde vive: la descripción del protocolo en el README y la separación `src/session.rs`/`src/relay.rs`/`src/chat.rs`.
2. **Un claim que se puede tomar y devolver.** `src/session.rs` (`Claim`, `take`, `give_back`, `ParkedCall`): una llamada que no puede atenderse ahora se aparca y se devuelve después, en lugar de bloquear o perderla. La idea: **el "reintentado más tarde" es un valor de primera clase con dueño**. Dónde vive: `src/session.rs`.
3. **Relay en loopback por turno, no una conexión permanente.** `src/relay.rs` (`RelayIntent`, `start_turn_server`, `handle_conn`, `client_gone`): cada turno levanta su propio relay local y lo tira al acabar. La idea: **el aislamiento por turno reduce la ventana de exposición y simplifica el mantenimiento de estado**. Dónde vive: `src/relay.rs`.

## Qué podría tomar MegaDaemon
- **La separación "el bucle es del daemon, el adaptador sólo traduce".** MegaDaemon tiene `rust-core/src/llm_gateway.rs` (`chat_completions`, `chat_completions_with`, `chat_completions_con_traza`) y `agent_adapters.rs`: la idea de que un adaptador no reimplementa el bucle sino que traduce el turno es la que evita duplicar la lógica de aprobación y compactación. Concreto: `rust-core/src/agent_adapters.rs`.
- **Aparcar una llamada y devolverla.** `rust-core/src/subagentes.rs` (`Turno`, `EstadoSubagente`) podría tener un estado "aparcado" con dueño, para cuando el subagente aún no está listo. Concreto: `rust-core/src/subagentes.rs`.
- **Relay en loopback por turno hacia el proveedor.** Concreto: `rust-core/src/antigravity_bridge.rs` y `llm_gateway.rs`.
- **Login con PKCE implementado a mano y con diagnóstico.** `src/plan/oauth.rs` (`pkce_challenge`, `random_token`) + `diag` en `main.rs`: MegaDaemon tiene `rust-core/src/ls_auth.rs` y `google_auth.rs`; el valor está en el diagnóstico, no en reimplementar OAuth.


**Puerto directo:** `src/session.rs` (`Claim`, `take`, `give_back`, `ParkedCall`, `LiveSession`) -> `rust-core/src/subagentes.rs` (una llamada se aparca y se devuelve, en vez de bloquearse o perderse).

**Puerto directo:** `src/chat.rs` (`prepare_turn`, `normalize_input_schema`, `PreparedTurn`) -> `rust-core/src/agent_loop.rs` (preparación del turno con normalización del esquema de entrada).

**Puerto directo:** `src/relay.rs` (`RelayIntent`, `start_turn_server`, `handle_conn`, `wait_turn`) -> `rust-core/src/antigravity_bridge.rs` (relay en loopback por turno).

**Puerto directo:** `src/plan/oauth.rs` (`pkce_challenge`, `random_token`) -> `rust-core/src/ls_auth.rs` (login con PKCE y token aleatorio).

**Puerto directo:** `src/plan/store.rs` (`PoolView`, `mutate_pool`, `has_plan_pool`) -> `rust-core/src/delegate.rs` (pool de cuentas con vista y mutación controlada).

**Ya está en código:** `rust-core/src/sesiones_aparcadas.rs` (commit `ed5cc41`), 6 tests propios en verde (crate aislado); destino `rust-core/src/subagentes.rs`. Sesiones reutilizables: encaje estricto (cuenta, superficie, modelo, esfuerzo) y una sesion aparcada solo se reanuda con la respuesta pura de su llamada.

**Ya está en código:** `rust-core/src/sesiones_aparcadas.rs` (commit `ed5cc41`), 6 tests propios en verde (crate aislado); destino `rust-core/src/subagentes.rs`. sesiones reutilizables con encaje estricto y llamada aparcada

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Depende de un plugin externo ("gray") y de un protocolo "1.2" propio**: el valor sólo se materializa dentro de ese ecosistema; para MegaDaemon son ideas, no integración.
- **Uso de la cuota de suscripción**: es exactamente el punto donde la directriz de honestidad del gateway de MegaDaemon debe mandar. El repo es transparente sobre qué hace (usa tu plan, no una API key), pero la decisión de si el daemon debe ofrecerlo es del proyecto, no del repo.
- **Repo diminuto y sin comunidad** (0 estrellas, 36 ficheros): nada garantiza que el protocolo sobreviva; leerlo como ejemplo de diseño limpio, no como referencia.
- **Credential handling**: `src/plan/store.rs` y `accounts.rs` guardan tokens y salud de cuentas; en MegaDaemon eso tocaría `credenciales.rs` y `secretos.rs` con la regla de "una sola copia, referencias reescritas".
