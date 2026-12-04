# minhdn-del/dnminh-ai-workspace

- URL: https://github.com/minhdn-del/dnminh-ai-workspace
- License: CC-BY-NC-SA-4.0 | Language: Rust | Stars: 0 | Last push: 2026-11-30T18:35:33Z
- Size: 3399 files

## Que es
DNMINH AI Workspace: aplicación de escritorio para Windows que gestiona cuentas de IA y perfiles de navegador persistentes de ChatGPT en un solo sitio. Su "AI Browser" abre Chrome o Edge ya instalados, cada perfil con su propio directorio de datos, y permite iniciar sesión en ChatGPT directamente en esa ventana, reutilizando la sesión si sigue viva.

## Stack
Workspace Rust con `crates/cockpit-core/` (la lógica: modelos por proveedor y módulos de cuentas) y `crates/cockpit-cli/` (CLI con `automation.rs` y tests `account_commands.rs`). Frontend TypeScript/CSS sizeable (~14 MB). Empaquetado NSIS. Documentación multilingüe (README en vietnamita, inglés, coreano, portugués de Brasil) y `NOTICE.md`, `CONTEXT.md`, `SECURITY.md`.

## Arquitectura
- `crates/cockpit-core/src/models/`: un modelo por proveedor (`codex.rs`, `cursor.rs`, `github_copilot.rs`, `trae.rs`, `windsurf.rs`, `kiro.rs`, `qoder.rs`, `zed.rs`, `antigravity_quota_summary.rs`, `quota.rs`, `token.rs`, `account.rs`, `instance.rs`).
- `crates/cockpit-core/src/modules/`: un módulo por capacidad y por proveedor — `account.rs`, `account_file_crypto.rs`, `account_index_repair.rs`, `account_query_identity.rs`, `atomic_write.rs`, `automation_protocol.rs`, `client_version.rs`, `antigravity_account_index_store.rs`, `antigravity_switch_history.rs`, `antigravity_launch_preferences.rs`, `codex_account*.rs` (núcleo, mutaciones de cuota, proveedor, importación en runtime, tokens), `codex_quota.rs`, `codex_oauth.rs`, `cursor_account.rs`, `cursor_account_index_flow.rs`, `cursor_account_recovery.rs`, `cursor_auth_write.rs`, `cursor_instance.rs`, etc.
- `crates/cockpit-cli/src/automation.rs`: automatización de la UI.

## Las tres mejores ideas
1. **Escritura atómica de los ficheros de credenciales.** `crates/cockpit-core/src/modules/atomic_write.rs` es un módulo dedicado a escribir ficheros de cuenta de forma atómica (temp + rename), en lugar de escribir in-place. Por qué es buena: los ficheros de auth son leídos por otro proceso en cualquier momento; una escritura atómica evita el estado intermedio corrupto y el "leí medio fichero" que produce un error de login fantasma. DÓNDE: `crates/cockpit-core/src/modules/atomic_write.rs` (y sus usos en `cursor_auth_write.rs`, `codex_account_core_mutations_quota.rs`).
2. **Reparación del índice de cuentas.** `account_index_repair.rs`, `account_query_identity.rs` y, por proveedor, `cursor_account_index_flow.rs` y `antigravity_account_index_store.rs`. Por qué es buena idea: el índice (el mapa "cuenta → fichero/tokens") es la parte que se desincroniza cuando la app de terceros cambia su formato; tener un módulo que lo repara y que resuelve identidades de forma explícita evita que el usuario tenga que re-loguear. DÓNDE: `crates/cockpit-core/src/modules/account_index_repair.rs`, `account_query_identity.rs`.
3. **Protocolo de automatización de escritorio declarado como módulo propio.** `automation_protocol.rs` define el contrato con el que el daemon pilota la app de escritorio, separado del código que la pilota. Por qué es buena: la automatización de GUI es la parte más frágil; aislarla detrás de un protocolo permite cambiar de implementación sin tocar la lógica de cuentas. DÓNDE: `crates/cockpit-core/src/modules/automation_protocol.rs` y `crates/cockpit-cli/src/automation.rs`.

## Qué podría tomar MegaDaemon
- **Escritura atómica en `rust-core/src/secretos.rs`, `credenciales.rs` y `api_key.rs`**: cuando el daemon persiste un token o un perfil, debe hacerlo atómicamente. Es una mejora pequeña, barata y de alto impacto que no está en la lista de ideas de ninguna otra repo de la tanda.
- **Módulo de reparación del índice de cuentas** para `rust-core/src/api_registry.rs` y `antigravity_sessions.rs`: cuando la app de terceros cambia el formato de sus ficheros, el daemon debería tener un reparador explícito en vez de degradar a "re-loguea".
- **Protocolo de automatización de escritorio** para `rust-core/src/antigravity_intercept.rs` y `automation_runtime.rs`: el contrato entre "qué queremos hacer en la GUI" y "cómo lo hacemos" debería ser un protocolo, no un módulo colgado.
- **Historial de conmutaciones de proveedor** (`antigravity_switch_history.rs`): un log de "qué cuenta/proveedor se usó y cuándo" es exactamente lo que `telemetria.rs` necesita para explicar un gasto o un fallo.

- **Puerto directo:** `crates/cockpit-core/src/modules/atomic_write.rs` (`write_string_atomic / write_secret_string_atomic / quarantine_file / restore_from_backup`) -> `rust-core/src/credenciales.rs`.
- **Puerto directo:** `crates/cockpit-core/src/modules/account_index_repair.rs` (`collect_account_file_ids / backup_existing_index`) -> `rust-core/src/api_registry.rs`.
- **Puerto directo:** `crates/cockpit-core/src/modules/automation_protocol.rs` (`protocolo de automatizacion de escritorio`) -> `rust-core/src/automation_runtime.rs`.
- **Puerto directo:** `crates/cockpit-core/src/models/quota.rs` (`modelos de cuota por proveedor`) -> `rust-core/src/quota_guard.rs`.

## Riesgos

- **CC-BY-NC-SA-4.0 (no OSI, no comercializable):** uso con condiciones, hay que leer el fichero antes de portar (no admite uso comercial y exige compartir igual).
- **Derivado de otro proyecto** ("the DNMINH desktop adaptation of Cockpit Tools", con `README.upstream.md`): hay que leer el aviso de atribución y saber qué es propio y qué es upstream. Riesgo real de mezclar licencias.
- **Windows + navegador real**: la arquitectura de perfiles de Chrome/Edge con directorios de datos propios es intrínsecamente de escritorio; MegaDaemon en Android no puede aplicarla tal cual.
- **3399 ficheros, 32 MB**: el grueso es un producto completo; el valor real son tres módulos.
