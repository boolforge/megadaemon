# ximatai/codexone

- URL: https://github.com/ximatai/codexone
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03T13:51:32Z
- Size: 720 files

## Que es
CodexOne: gateway autoalojado en Rust para usar una suscripción propia de ChatGPT/Codex desde varios dispositivos. Emite una key por dispositivo, con alcance (modelos, visión, generación de imágenes, niveles de razonamiento) y límites (concurrentes, tokens), y reenvía el tráfico de la API Responses (HTTP/SSE y WebSocket). Incluye panel de administración, uso y coste por dispositivo.

## Stack
Workspace Rust con crates separados bajo `rust/`: `account-pool`, `admin`, `config`, `execution`, `gateway` (más un Cargo.lock por crate). `rusqlite` para el estado. Panel de administración en `web/` (TypeScript) servido por el crate `admin` (`rust/admin/src/assets.rs`). Despliegue con Docker + Compose vía scripts Python (`deploy/init-install.py`, `deploy/compose-install.py`) e imagen en ghcr.io. Scripts de release en `scripts/` con `SHA256SUMS`.

## Arquitectura
- `rust/execution/`: el motor de ejecución — `admission.rs` (autenticación y admisión), `ledger.rs`, `reserve.rs`, `priming.rs`, `worker.rs`, `static_identity.rs`, `model.rs`.
- `rust/account-pool/`: la piscina de cuentas — `routing.rs` (selección de candidato), `health.rs`, `session.rs`, `waiters.rs`.
- `rust/config/`: configuración por capas — `source.rs`, `runtime.rs`, `files.rs`, `json.rs`, `urls.rs`.
- `rust/admin/`: API + estáticos del panel (`sessions.rs`, `assets.rs`); `rust/gateway/`: el plano de datos.
- `docs/architecture/` (`ARCHITECTURE.md`, `ownership.md`, `decisions/`) y `docs/changes/`: un directorio de cambio por feature con `proposal.md` + `tasks.md` (+ `verification.md` cuando aplica).
- `deploy/`: instalador y compose; `fixtures/`: pruebas de contrato.

## Las tres mejores ideas
1. **Workflow de cambio con tres documentos por feature.** Cada cambio vive en `docs/changes/<feature>/` con `proposal.md` (por qué y qué), `tasks.md` (desglose) y, opcionalmente, `verification.md` (cómo se ha comprobado). Hay decenas de directorios: `daily-token-limit`, `key-self-service`, `overload-pacing`, `memory-retention`, `model-discovery-timeout`, `overview-key-estimated-cost`, `native-ws-warmup`, `account-stop`, `business-day`… Por qué es buena idea: convierte el historial de git en un registro de decisiones legible, y separa el "qué" del "cómo" del "cómo sé que funciona". DÓNDE: `docs/changes/*/proposal.md`, `docs/changes/*/tasks.md`, `docs/changes/*/verification.md`.
2. **Las keys nunca se guardan en claro: se guarda el digest y la política vive en un payload versionado.** En `rust/execution/src/admission.rs`, `authenticate(db, digest, now)` busca por `digest=?` en la tabla `managed_keys`, y `checked_key` valida un payload JSON con `revision`, `expires_at_unix_seconds`, `archived_at_unix_seconds` y `policy` (modelos, `vision_input`, `image_generation`, `reasoning_efforts` por modelo, `limits.active`, `limits.tokens`), con rangos acotados (`1..=1_000_000` para la revisión, `MAX_AMOUNT` para los límites) y **doble comprobación** `key.id == id` y `archived && enabled` inválido. Por qué es buena: un digest es irreversible y no filtrable; y el control de rangos evita que un payload corrupto abra un Jungle de concurrencia o de tokens. DÓNDE: `rust/execution/src/admission.rs` (`authenticate`, `checked_key`, `KeyPolicy`, `KeyLimits`).
3. **Selección de cuenta con salud y esperas, separada de la ejecución.** `rust/account-pool/` separa `routing.rs` (elección de candidato a partir de `Candidate`, `Health`, `Reference`, `Selection`), `health.rs` (estado de salud), `session.rs` (sesiones de cuenta) y `waiters.rs` (quién espera una cuenta libre). `rust/execution/src/admission.rs` consume la piscina con `pool::Candidate` en lugar de decidir el proveedor. Por qué es buena: la política de "a quién le toca ahora" queda aislada del "qué hago con la respuesta", lo que permite testear ambas por separado (`rust/account-pool/tests/routing.rs`, `session.rs`) y auditar el reparto de carga. DÓNDE: `rust/account-pool/src/routing.rs`, `rust/account-pool/src/waiters.rs`, `rust/execution/src/worker.rs`.

## Qué podría tomar MegaDaemon
- **Digest + payload versionado para las credenciales de proveedores**: MegaDaemon tiene `rust-core/src/api_key.rs`, `credenciales.rs`, `secretos.rs` y `api_registry.rs`. Adoptar "el almacén guarda digest + política versionada; el secreto vive en el keyring" desacopla la política de scoping (modelos, límites, capacidades) del material criptográfico, y es justo lo que necesita `rust-core/src/quota_guard.rs` para emitir límites por consumidor.
- **Directorio de cambios con proposal/tasks/verification** para `rust-core/src/agent_mejora.rs` y el motor de auto-mejora: cada auto-mejora aplicada al prompt o a las reglas debería dejar un `proposal.md` + `tasks.md` + `verification.md` en un árbol tipo `rust-core/docs/changes/`, que además es la entrada natural del gate de propiedad intelectual (cada decisión con su motivo y su evidencia).
- **Módulo de routing de cuentas/pools con health y esperas** para `rust-core/src/antigravity_gateway.rs` y `llm_gateway.rs`: aislar "elección de upstream" (`routing.rs`) de "ejecución" (`worker.rs`) encaja con el motor de delegación, donde varios subagentes compiten por el mismo upstream.
- **Contract tests con una implementación de referencia externa** (`rust/config/tests/compare_swift.py`, `rust/execution/tests/swift_v19.sql`): usar una referencia externa como oráculo de contrato para la capa de protocolo.

- **Puerto directo:** `rust/execution/src/admission.rs` (`authenticate / checked_key`) -> `rust-core/src/api_key.rs`.
- **Puerto directo:** `rust/execution/src/admission.rs` (`KeyPolicy / KeyLimits`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `rust/account-pool/src/routing.rs` (`Candidate / Selection`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `docs/changes/protocol-alignment/proposal.md` (`plantilla de propuesta de cambio`) -> `rust-core/src/agent_mejora.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Producto en zona gris frente a los términos del proveedor**: el README declara que es un gateway no oficial de la suscripción de ChatGPT/Codex. La arquitectura es buena, pero el *caso de uso* (compartir una suscripción entre dispositivos evadiendo límites por usuario) puede chocar con los términos de OpenAI. Para MegaDaemon: reutilizar los patrones (digest, admission, docs de cambio), no el producto.
- **Escopo**: 720 ficheros, panel web, instalador Python, implementación de referencia en Swift — mucho más de lo que MegaDaemon necesita; el valor real son cuatro o cinco ideas, no el código.
- **Maturity**: 0 estrellas, creado el 2026-10-30; sin historial público de issues que dé confianza. Verificar cada idea antes de adoptarla.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/admision_clave.rs` | `Clave / PoliticaClave / LimitesClave / comprobar_clave` | `una_clave_valida_da_su_ambito / un_registro_corrupto_no_es_una_clave_no_autorizada` | ximatai/codexone: rust/execution/src/admission.rs + rust/execution/src/model.rs | `ce483c8` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

