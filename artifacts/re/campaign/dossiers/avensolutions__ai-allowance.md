# avensolutions/ai-allowance

- URL: https://github.com/avensolutions/ai-allowance
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27T21:31:49Z
- Size: 59 files

## Que es
AI Allowance: app nativa de Windows (bandeja del sistema) que muestra la cuota restante y la hora de reset de Claude, ChatGPT Work/Codex y GitHub Copilot en un solo sitio. Un hover para lo esencial con semáforos de ritmo de consumo; doble clic para el panel con los logos originales y barras finas por ventana.

## Stack
Rust nativo (~234 KB) sin Tauri: `src/` con `main.rs`, `config.rs`, `dialogs.rs`, `file_picker.rs`, `notifications.rs`, `platform.rs`, `refresh.rs`, `state.rs`, `tooltip.rs`, `tray.rs` y `src/providers/` (`claude.rs`, `codex.rs`, `copilot.rs`, `mod.rs`). Un ayudante en TypeScript (`helpers/claude-usage/usage.ts`) para el scraping del diálogo de Claude. Empaquetado NSIS. Fixtures JSON reales en `tests/fixtures/` para cada forma de respuesta de cuota.

## Arquitectura
- `src/providers/`: un módulo por proveedor, cada uno con su forma de respuesta.
- `src/refresh.rs`: el refresco bajo demanda; `src/state.rs`: el estado agregado.
- `src/tray.rs`, `src/tooltip.rs`, `src/dialogs.rs`: la UI nativa y el diálogo.
- `helpers/claude-usage/`: el extractor del diálogo de Claude (Node).
- `tests/fixtures/claude_usage_*.json`, `codex_ratelimits_*.json`, `copilot_quota*.json`: las formas reales de respuesta.
- `docs/provider-validation.md`: la validación por proveedor.

## Las tres mejores ideas
1. **Nunca inventar un porcentaje sin denominador válido, y nunca sumar porcentajes.** El README: "**Percentages are never added together, and the app never invents a percentage without a valid denominator**"; además las cuotas sin denominador conocido muestran texto de uso en vez de una barra engañosa ("Unknown allowances show usage text instead of a misleading bar"). Por qué es buena: es una regla de honestidad de la UI aplicada al dato cuantitativo, y evita la clase de error más común en los paneles de cuota. DÓNDE: `src/providers/`, `src/state.rs`, `src/dialogs.rs`.
2. **Cada proveedor se valida contra cuentas reales y se marca el que es experimental.** `docs/provider-validation.md` documenta qué se validó en vivo y contra qué interfaz, marcando explícitamente la vía experimental de Copilot ("using an explicitly experimental interface"). Por qué es buena idea: decir *qué parte del dato es fiable y cuál no* es lo que hace que un panel de cuota sea usable. DÓNDE: `docs/provider-validation.md`, `README.md` (sección Status).
3. **Semáforo de ritmo, no sólo de cantidad.** El hover muestra un "usage-pace traffic light": no "te queda 30%", sino "vas a agotarlo antes/después de lo previsto". Por qué es buena: el usuario necesita la tendencia, no el nivel; el nivel solo informa cuando ya es tarde. DÓNDE: `src/tooltip.rs`, `src/tray.rs`.

## Qué podría tomar MegaDaemon
- **Regla de honestidad cuantitativa para `rust-core/src/telemetria.rs` y la Web UI**: nunca mostrar un porcentaje sin denominador, nunca sumar porcentajes de ventanas distintas, y mostrar texto cuando el denominador no se conoce. Es una regla de presentación que además debería ser un *test* del informe (`agent_digest.rs`).
- **Semáforo de ritmo en `quota_guard.rs`**: estimar la proyección de agotamiento (cuota consumida ÷ tiempo transcurrido) y avisar antes de que se agote, en vez de mostrar el número seco. Es la misma idea que el relé de AuthBaton pero en la UI.
- **Validación por proveedor con marca de experimentalidad** en `rust-core/src/provider_catalog.rs`: cada fuente de cuota declara su nivel de fiabilidad; la UI lo muestra. Con un `docs/provider-validation.md` equivalente.
- **Fixtures JSON con las respuestas reales de cada proveedor** en `rust-core/tests/fixtures/`: las formas de respuesta del endpoint de Antigravity y de los proveedores deben guardarse como fixtures, no inventarse.

- **Puerto directo:** `src/providers/claude.rs` (`UsageData / RateLimits / parse_helper_output`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `src/state.rs` (`QuotaWindow / remaining_percent / Pace / STALE_AFTER_SECS`) -> `rust-core/src/telemetria.rs`.
- **Puerto directo:** `src/state.rs` (`format_window_row`) -> `rust-core/src/webui.rs`.
- **Puerto directo:** `tests/fixtures/codex_ratelimits_multi.json` (`fixture de respuesta real de cuota`) -> `rust-core/src/quota_guard.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Windows-only y muy atado a la UI del diálogo de Claude** (`helpers/claude-usage/usage.ts`): en MegaDaemon (Android) el análogo es el endpoint de Antigravity, no un scraping de diálogo.
- **Datos de cuota scraped de interfaces no documentadas**: frágil ante cambios; de ahí la importancia de la marca de experimentalidad.
- **59 ficheros**: pequeño y muy legible; el valor son las tres reglas, no el código.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/ventana_cuota.rs` | `VentanaCuota / porcentaje_restante / Ritmo / EstadoProveedores / Lectura / ErrorLectura` | `sin_denominador_valido_no_hay_porcentaje / el_ritmo_avisa_cerca_del_tope_y_se_pone_rojo_por_encima / un_fallo_de_un_proveedor_no_toca_los_datos_de_otro` | avensolutions/ai-allowance: src/state.rs | `9db0aa41` (etiqueta `tanda6-ola4`) |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

