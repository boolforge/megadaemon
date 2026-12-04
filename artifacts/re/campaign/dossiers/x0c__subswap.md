# x0c/subswap

- URL: https://github.com/x0c/subswap
- License: MIT | Language: Rust | Stars: 6 | Last push: 2026-12-01
- Size: 228 files

## Que es
Una CLI para **ver la cuota que queda y cambiar de cuenta** en los clientes de IA de código: Claude Code, ChatGPT/Codex, Cursor, Kimi Code, OpenCode, Command Code y Antigravity. Gestiona los logins guardados, muestra qué cuenta tiene cuota, y cambia con un comando sin cerrar sesión. Tiene modo manual y modo automático.

## Stack
Rust, workspace con `crates/core` (dominio) y `crates/cli`. `crates/core/src/`: `account_registry.rs`, `registry.rs`, `provider.rs`, `model.rs`, `auto_policy.rs`, `quota_cache.rs`, `quota_collection.rs`, `quota_query.rs`, `quota_schedule.rs`, `audit.rs`, `checkout.rs`, `manual_hold.rs`, `label.rs`, `paths.rs`, `defaults.rs`. `crates/cli/src/cmd/`: `add_api.rs`, `auth.rs`, `autoswap.rs`, `default.rs`, `doctor.rs`, `login.rs`, `migrate.rs`, `rm.rs`, `run.rs`, `status.rs`, `swap.rs`; más `daemon_spawn.rs`, `pi_extension.rs`, `render.rs`. Instaladores para macOS/Linux (Homebrew, `install.ps1` en Windows) con verificación SHA-256.

## Arquitectura
- `crates/core/src/auto_policy.rs` — **la política de auto-cambio, como función pura**: "no lee entorno, no hace red, no escribe ficheros. Todo el IO lo hace el llamador; aquí sólo se decide". No decide entre proveedores distintos (el usuario puede no haber pagado los dos). Y distingue tres resultados: `PolicyDecision::NoOp`, `PolicyDecision::Swap` y `PolicyDecision::Degraded` — este último es un **estado terminal explícito**: el llamador **debe** avisar al usuario para que haga `subswap swap` a mano, y no debe cambiar a ciegas. `PolicyConfig` lleva `enabled`, `threshold`, `allow_unknown` (por defecto false: conservador) y `manual_hold_ms`.
- `crates/core/src/quota_*.rs` — la capa de cuota: `quota_query.rs`, `quota_collection.rs`, `quota_cache.rs`, `quota_schedule.rs`.
- `crates/core/src/audit.rs` — auditoría de los cambios de cuenta; `account_registry.rs`/`registry.rs` — el registro de cuentas por proveedor; `checkout.rs` — el intercambio del login guardado.
- `crates/cli/src/cmd/doctor.rs` — diagnóstico del estado.

## Las tres mejores ideas
1. **La política de decisión como función pura, con tres salidas y un estado terminal explícito** (`crates/core/src/auto_policy.rs`). La decisión no toca el mundo (ni entorno, ni red, ni ficheros) y devuelve `NoOp` / `Swap` / `Degraded`. *Por qué es buena*: (a) es trivialmente testeable sin I/O; (b) **`Degraded` evita la automatización peligrosa**: cuando el estado de cuota es desconocido, el sistema NO cambia de cuenta a ciegas, lo dice. *Dónde*: `crates/core/src/auto_policy.rs`, `PolicyDecision`, `PolicyConfig`.
2. **"allow_unknown = false" por defecto: ante la duda, no automatices** (`crates/core/src/auto_policy.rs`, doc-comentario: "Default false (conservative)"). Una cuenta cuyo estado de cuota se desconoce no es candidata al auto-cambio. *Por qué es buena*: es la regla de seguridad por defecto correcta, y está documentada como tal. *Dónde*: `crates/core/src/auto_policy.rs`.
3. **Auditoría de cada cambio de cuenta** (`crates/core/src/audit.rs`). Quien cambia de identidad y cuándo queda registrado. *Por qué es buena*: en un daemon que delega, saber "con qué credencial respondió cada turno" es un requisito de auditoría, no un extra. *Dónde*: `crates/core/src/audit.rs`.

## Qué podría tomar MegaDaemon
- **Política de selección de backend como función pura con tres salidas**: cuando el motor de delegación de MegaDaemon elija con qué backend (credencial, cuenta, modelo) ejecutar un turno, esa decisión debería ser una función pura testeable que devuelva `NoOp`/`Usar X`/`Degraded`, y en `Degraded` **no debe cambiar sola**. Punto de integración: el selector de backend del motor de delegación en `rust-core/src/`.
- **Conservative por defecto**: ante información de cuota o salud desconocida, no automatizar.
- **Auditoría de credenciales por turno**: registrar con qué backend respondió cada turno delegado, para poder reconstruirlo. Punto de integración: el módulo de auditoría/telemetría de `rust-core/src/`.
- **Doctor**: un subcomando de diagnóstico del estado de las integraciones. Punto de integración: el CLI de `rust-core/src/`.

## Riesgos
- **MIT**: libre; documentar.
- **ToS y riesgo de cuentas**: cambiar de cuenta para evitar límites de uso es zona gris; OpenAI prohíbe "circumvent rate limits" y Anthropic tiene condiciones similares. **Para MegaDaemon esta funcionalidad no debería existir** sin revisión legal. El README de `codex-turnrail` cita explícitamente esas prohibiciones.
- **228 ficheros**: escala media, bien organizada en `core`/`cli`.
- **Multi-plataforma con rutas de credenciales por SO**: cada CLI guarda su login en un sitio distinto y cambia; mantenimiento perpetuo sin valor para MegaDaemon.
- **Riesgo de carrera al cambiar de login**: el checkout de credenciales es un fichero compartido; el `manual_hold_ms` existe precisamente para amortiguar eso. Para un daemon con concurrencia real, el patrón de "hold" debe ser más fuerte (transacciones, no ficheros).
