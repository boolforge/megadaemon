# egdev6/quorb

- URL: https://github.com/egdev6/quorb
- License: MIT | Language: Rust | Stars: 56 | Last push: 2026-12-03
- Size: 543 files

## Que es

Widget de escritorio que ancla en el borde de la pantalla los anillos de uso de Claude, Codex, Gemini, Cursor, Copilot, OpenRouter y mas: limite restante, ritmo de consumo, historico y alertas. Windows, macOS y Linux. Es el ejemplo mas sobrio de la familia "quota widgets" del lote: en vez de un dashboard pesado, dibuja un anillo pegado al borde del escritorio que se lee de un vistazo.

## Stack

Tauri 2 con frontend React/TypeScript (src/), backend Rust en src-tauri/src/ con un directorio providers/ con un adaptador por servicio (anthropic_api.rs, antigravity.rs, claude.rs, codex.rs, copilot.rs, cursor.rs, gemini.rs, grok.rs, minimax.rs, nan.rs, nan_cloud.rs, nine_router.rs, openai_api.rs, opencode_go.rs, openrouter.rs, zai.rs). Integracion con el sistema: keyring del SO (secrets.rs con Store y LinuxPersistentBuilder), deteccion de WM y backend grafico (wm_compat.rs), clipboard de Windows (windows_backdrop.rs),Wayland/X11, y fixtures de credenciales en providers/fixtures/. Build con Biome, Makefile, .mcp.json (el propio repo se declara servidor MCP), AGENTS.md y gitleaks.toml.

## Arquitectura

- src-tauri/src/providers/mod.rs - el registro de proveedores; cada modulo expone una forma comun de cuota (Quota, QuotaSource, BillingRegime, UsageSummary) aunque el proveedor sea un API key, un OAuth local o un CLI.
- src-tauri/src/providers/nan.rs - el adaptador mas grande (147 simbolos): regime, known_quotas, total, fetch, refresh_with_credentials, compose_meters. Traduce un proveedor raro (regimen de cobro, bloques de creditos) al modelo comun.
- src-tauri/src/login.rs - descubrimiento de sesiones: cli_status, cli_check, account_env, main_subscription, main_session_var, main_session_dir, WslLogin. Detecta el login ya hecho en la maquina sin pedir credenciales.
- src-tauri/src/secrets.rs - Store abstracto con Builder, con init_linux_keyring, linux_checked_keys y linux_promoting_credential: el keyring de Linux se maneja como caso especial real, no como un afterthought.
- src-tauri/src/wm_compat.rs - deteccion de Wayland vs X11, Hyprland, GNOME y del backend de display, con una pista de aviso para atajos en Wayland.
- src-tauri/src/config.rs - configuracion con locale flexible (lenient_locale), parcheos de widget (WidgetPatch) y validacion de account_id.
- src-tauri/src/widget_placement.rs + detail_placement.rs + detail_geometry.rs + pointer_crossing.rs - la geometria del widget pegado al borde y su panel de detalle, con el problema de "el puntero cruza el borde" resuelto explicitamente.
- src-tauri/src/codex_setup.rs - instalacion/estado de Codex con maquina de estados (CodexSetupStatus, CodexInstallResult).
- src-tauri/src/config_transaction.rs - aplicar cambios de configuracion de forma atomica (y revertir si algo falla).
- src-tauri/src/i18n.rs + installer_locale.rs - internacionalizacion, con instalador Windows interactivo en dos idiomas desde la v0.9.0.

## Las tres mejores ideas

1. **Un modelo comun de cuota para proveedores heterogeneos.** providers/nan.rs -> regime, known_quotas, compose_meters; y providers/mod.rs define Quota, QuotaSource, BillingRegime. Un API key, un OAuth guardado y un CLI local se reducen al mismo par (usado, limite, se reinicia cuando). Es el contrato que necesita MegaDaemon en quota_guard.rs para hablar de Anthropic, OpenAI, Gemini, Antigravity y proveedores locales sin ifs por proveedor.
2. **La config se aplica como transaccion.** config_transaction.rs junto con apply_widget_patch y el patron de outcome (ConfigPatchOutcome) en lib.rs: si un parche de config falla a mitad, se revierte entero. MegaDaemon edita configs de agentes de terceros en caliente; hacerlo sin transaccion deja el agente en estado imposible.
3. **Descubrir el login que ya existe en la maquina, sin pedir credenciales.** login.rs -> cli_status, cli_check, account_env, main_session_var, main_session_dir, con WslLogin para el caso WSL. La app dice "encontrado en esta maquina" y ofrece un boton de anadir, en vez de un formulario de API key. Es UX de secretos que evita el error humano.

## Qué podría tomar MegaDaemon

- rust-core/src/quota_guard.rs + rust-core/src/price_table.rs: adoptar el contrato comun de cuota (usado, limite, reinicio, regimen) unificado para todos los proveedores y agentes, en vez de una lectura distinta por proveedor.
- rust-core/src/provider_catalog.rs + rust-core/src/model_catalog.rs: el registro de proveedores con forma comun es el sitio natural donde meter esa interfaz.
- rust-core/src/api_registry.rs: la transaccion de configuracion aplica directamente cuando MegaDaemon cambia la configuracion de un agente (por ejemplo el puente Antigravity o Codex) y necesita poder revertir.
- rust-core/src/secretos.rs: el patron Store/Builder con clave por proveedor y el keyring del SO como fuente de verdad.

Ganancia: una unica pantalla de verdad sobre el consumo de todos los proveedores y agentes, y una sola via para aplicar cambios de configuracion sin dejar estados rotos.

**Puerto directo:**
- `providers/nan.rs` -> `rust-core/src/quota_guard.rs`
- `providers/mod.rs` -> `rust-core/src/quota_guard.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo de credenciales**: el producto gestiona credenciales de terceros (Claude, Codex, Cursor, Copilot, Gemini). Verificar que los fixtures de providers/fixtures/ son solo de prueba y que no se распредеuyen secretos reales.
- **Dependencia de la web interna de cada proveedor**: cada adapter depende de endpoints no documentados que cambian; el repo tiene fixtures, lo que indica que ya hubo roturas.
- **Madurez de Linux**: el Secret Service y las actualizaciones manuales en Linux son limits asumidos; un daemon que se despliega en servidores Linux necesita un camino headless que este repo no cubre.
