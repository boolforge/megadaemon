# LamantinAI/albert

- URL: https://github.com/LamantinAI/albert
- License: BSL-1.1 | Language: Rust | Stars: 8 | Last push: 2026-11-29T22:38:22Z
- Size: 1044 files

## Que es
Albert: asistente de IA siempre activo que "crece contigo" y "sigue siendo rápido haciéndolo". No es un modelo sino un **ensamblaje de sustratos maduros**: la memoria (kaeru), el runtime que lo despierta solo (Octo) y un núcleo propio (`albert-core`). Habla 1:1 o en grupo, recuerda, recuerda avisos, mantiene un scratchpad verificable para trabajo multi-paso y se despliega con Docker Compose.

## Stack
Rust (~3,4 MB) con `albert-core/` como núcleo, más 18 migraciones SQL numeradas (`albert-core/migrations/0001..0018`). Frontend TypeScript/CSS, Dockerfiles, `docker-compose.yaml`, secretos por token (KAERU_MCP_AUTH_TOKEN). `LICENSING.md` propio, `AGENTS.md`, `CLA.md`. PostgreSQL como almacén.

## Arquitectura
- `albert-core/src/cogitator/`: el motor — `agent.rs` (+ `attempt.rs`, `chat/`, `entry.rs`, `provider.rs`, `tools.rs`), `child/` (`attachments.rs`, `inspection/`, `launch.rs`, `launch/budget.rs`, `native.rs`, `planning/`, `runner.rs`), `compaction/engine.rs`, `confirmations.rs`, `context.rs`, `control.rs`, `credentials.rs`, `feedback.rs`, `alarms.rs`, `build.rs`, `group_context/`, `hearing.rs`, `inbound/`, `media.rs`, `artifacts/`.
- `albert-core/src/accounts/`: `claim/`, `grants.rs`, `messages/`, `settings.rs`, `tokens.rs`; `albert-core/src/acl/mod.rs`: el ACL.
- Migraciones que cuentan la historia del producto: `0001_session_control`, `0003_session_messaging`, `0004_message_failure_notices`, `0005_message_delivery_evidence`, `0012_session_erasure`, `0013_memory_setup`, `0014_model_usage`, `0015_attachment_hashes`, `0016_attachment_files`, `0017_fork_receipts`, `0018_web_fork_receipts`.

## Las tres mejores ideas
1. **Evidencia de entrega y avisos de fallo como conceptos de primera clase.** Las migraciones `0004_message_failure_notices.sql` y `0005_message_delivery_evidence.sql` existen separadas: el sistema no sólo envía mensajes, registra **prueba de entrega** y **avisos de fallo** como datos. Por qué es buena: en un daemon que entrega tareas a agentes remotos (móvil, Antigravity, subagentes), la diferencia entre "envié" y "llegó" es la diferencia entre un informe fiable y una suposición; y los fallos hay que poder notificarlos. DÓNDE: `albert-core/migrations/0004_*.sql`, `0005_*.sql`, `cogitator/inbound/response.rs`.
2. **Presupuesto para el lanzamiento de un hijo.** `albert-core/src/cogitator/child/launch/budget.rs` lleva el presupuesto como parte del *lanzamiento*, no como una comprobación posterior. Por qué es buena idea: el presupuesto (tokens, tiempo, llamadas) se decide y se aplica en el mismo sitio donde se crea el hijo, lo que evita el clásico "se gastó de más porque nadie miró". Encaja directamente con `rust-core/src/quota_guard.rs` y `agent_motor.rs`. DÓNDE: `albert-core/src/cogitator/child/launch/budget.rs`.
3. **Recibos al bifurcar una sesión.** `0017_fork_receipts.sql` y `0018_web_fork_receipts.sql`: cada fork de una sesión deja un recibo. Por qué es buena: "bifurcar" (crear una sesión que hereda el contexto de otra) es una operación que necesita prueba de qué se heredó y qué no; un recibo lo hace auditable — y es el mismo patrón que el `content_hash` de la constitución 3C de yori-chatgpt. DÓNDE: `albert-core/migrations/0017_fork_receipts.sql`, `0018_web_fork_receipts.sql`.

## Qué podría tomar MegaDaemon
- **Evidencia de entrega y avisos de fallo** para `rust-core/src/channel.rs`, `agent_motor.rs` y `telemetria.rs`: cada tarea delegada debería registrar "entregada", "recibida", "fallida con motivo", no sólo "enviada". Es la diferencia entre un panel que miente y uno que informa.
- **Presupuesto en el punto de lanzamiento** para `quota_guard.rs`: `agent_motor.rs` debería pasar el presupuesto al crear el subagente, no comprobarlo después.
- **Migraciones numeradas y nombradas por feature** en `rust-core/: la serie `0001..0018` es un historial legible del esquema, con cada cambio aislado. MegaDaemon ya tiene migraciones, pero los nombres por *capacidad* ("session_erasure", "attachment_hashes", "fork_receipts") convierten el esquema en documentación.
- **`albert-core/src/acl/mod.rs` y `accounts/grants.rs`**: ACL y grants por cuenta; MegaDaemon tiene `rust-core/src/capability.rs` / `capacidades.rs` y `credenciales.rs`: el par (capability + grant por consumidor) es el modelo que ya se necesita para emitir permisos por dispositivo.
- **`cogitator/compaction/engine.rs`**: compactación de contexto como módulo propio, con sus propias métricas — directamente relevante para `agent_digest.rs`.

- **Puerto directo:** `albert-core/src/cogitator/child/launch/budget.rs` (`budget [presupuesto en el lanzamiento]`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `albert-core/src/cogitator/compaction/engine.rs` (`compact_with_options / compact_before`) -> `rust-core/src/compaction_epoch.rs`.
- **Puerto directo:** `albert-core/migrations/0005_message_delivery_evidence.sql` (`evidencia de entrega como tabla`) -> `rust-core/src/messaging.rs`.
- **Puerto directo:** `albert-core/src/acl/mod.rs` (`ACL`) -> `rust-core/src/capacidades.rs`.
- **Puerto directo:** `albert-core/src/accounts/grants.rs` (`grants por cuenta`) -> `rust-core/src/capacidades.rs`.

## Riesgos

- **BSL-1.1 (source-available, no OSI):** uso con condiciones, hay que leer el fichero antes de portar (el cambio de licencia va con el uso).
- **Arquitectura de "sustratos"**: Albert es una composición de proyectos separados; tomar ideas es fácil, tomar código es un laberinto de licencias.
- **Postgres + Docker**: MegaDaemon es embebido/local; la leción (migraciones con nombre, evidencia de entrega) se traslada, el stack no.
- **1044 ficheros**: hay que leer por módulos; lo que explica el cambio es la migración.
