# keros68/metrik

- URL: https://github.com/keros68/metrik
- License: AGPL-3.0 | Language: Rust (+ React) | Stars: 112 | Last push: 2026-12-02
- Size: 217 files (49 `.rs`, 25 `.js`, 13 `.jsx`, 14 `.md`), 30 MB

## Que es
Widget de escritorio (Tauri 2) que muestra, en un sitio, **la cuota restante, la hora de reinicio y el consumo de tokens de varios agentes de programación** que corren en la misma máquina: ChatGPT, Claude, GLM, Kimi y otros. El truco del diseño es explícito en el README: "用量从本机日志解析，配额取自各 Agent 官方接口，无云端服务" — el **uso se parsea de los logs locales** y la **cuota se consulta a la API oficial de cada agente**, sin ningún servicio en la nube. Windows, macOS y Ubuntu 24.04.

## Stack
Tauri 2 con front React/JS. `src-tauri/src/` con `adapters/` (16 ficheros: uno por agente), `migrations/` (base local), y `capabilities/`/`icons/`. `WidgetExtension/` para el widget nativo de macOS. `design/` con 41 piezas de diseño y `docs/` con guía de uso y de desarrollo. Releases firmados para las tres plataformas.

## Arquitectura
- `src-tauri/src/adapters/` — un adaptador por agente: sabe **dónde está el log local** de ese agente, cómo se parsea la línea de uso y **qué endpoint oficial** da la cuota y el instante de reinicio. Es la pieza que hace comparables datos de proveedores heterogéneos.
- `src-tauri/src/migrations/` — el esquema local de lo ya visto (para no volver a consumir cuota al consultar) .
- `WidgetExtension/` — el widget nativo de macOS.
- `src/` — la UI y `src/locales/` para i18n.

## Las tres mejores ideas
1. **Dos fuentes de verdad distintas, según lo que se sepa de cada una.** El **uso** se extrae de los logs que el agente ya escribe en local (coste cero, exacto); la **cuota** se pide a la API oficial de cada proveedor (única fuente fiable del límite). La idea: **no se reimplementa lo que el otro ya mide**, y se usa su API sólo para lo que sólo ella sabe. Dónde vive: `src-tauri/src/adapters/`.
2. **Un adaptador por agente detrás de una interfaz común.** Lacomparación de cuotas de ChatGPT, Claude, GLM y Kimi es el producto; el trabajo real está en normalizar cuatro fuentes heterogéneas (`src-tauri/src/adapters/`, 16 ficheros). Dónde vive: `src-tauri/src/adapters/`.
3. **El widget como superficie, no como ventana.** Un componente de escritorio siempre visible con una "cápsula" de cuota, en vez de una app que hay que abrir y que nadie mira. La idea: **la métrica que se consulta cada hora debe estar en la barra, no en un menú**. Dónde vive: `WidgetExtension/` y el diseño de la "cápsula".

## Qué podría tomar MegaDaemon
- **Cuota por proveedor con dos fuentes: log local y API oficial.** `rust-core/src/quota_guard.rs` ya tiene `Nivel`, `Ventana`, `Estado`, `umbral_aviso/ahorro/pausa` y `cooldown_tasa`; `rust-core/src/gasto_datos.rs` mide el gasto. Adoptar la regla "el uso se parsea del log local, la cuota viene de la API oficial, cada proveedor en su adaptador" da un modelo único y comparable entre ChatGPT, Claude, Gemini y los proveedores locales de MegaDaemon. Concreto: `rust-core/src/quota_guard.rs` + `rust-core/src/providers.rs`.
- **Normalizar la cuota de muchos proveedores en una sola vista.** MegaDaemon tiene `provider_catalog.rs`, `model_catalog.rs` y `price_table.rs`; un "panel de cuota" en la Web UI con una fila por proveedor sería la versión daemon del widget. Concreto: `rust-core/src/webui.rs` + `rust-core/src/catalogo_vivo.rs`.
- **Migraciones para no volver a consumir cuota al consultar.** `src-tauri/src/migrations/`: el estado local de "cuándo pregunté y qué me dijeron" evita llamadas de cuota innecesarias. MegaDaemon tiene `rust-core/src/state_dir.rs` y `sqlite_probe.rs`. Concreto: `rust-core/src/state_dir.rs`.


**Puerto directo:** `src-tauri/src/adapters/codex.rs` (`CodexAdapter`, `RateLimits`, `to_token_vector`) -> `rust-core/src/providers.rs` (un adaptador por agente que lee su uso de los ficheros locales).

**Puerto directo:** `src-tauri/src/claude_hook.rs` (`payload_from_input`, `QuotaWindow`, `render_statusline`) -> `rust-core/src/hooks_bridge.rs` (la cuota del agente llega por su propio hook, sin scrapear).

**Puerto directo:** `src-tauri/src/pricing.rs` (`price_for_request`, `canonical_model_spelling`, `subscription_alias`, `in_off_peak`) -> `rust-core/src/price_table.rs` (precio por petición con alias de modelo y franjas horarias).

**Puerto directo:** `src-tauri/src/storage.rs` (`StoredUsageEvent`, `reset_derived_ledger`, `repair_antigravity_project_attribution`) -> `rust-core/src/gasto_datos.rs` (libro de uso como instantáneas con reparación de atribución).

## Riesgos
- **Licencia AGPL-3.0** (dato de cabecera): el fichero se copia, pero el conjunto enlazado queda copyleft, así que hay que decirlo en la licencia del daemon.
- **Dependencia de APIs internas de proveedor**: las cuotas de Claude, ChatGPT o GLM no tienen contrato público estable; un cambio upstream rompe el widget. La idea a adoptar es la *arquitectura* (adaptador por proveedor), no los endpoints.
- **Riesgo de credenciales**: leer cuotas significa usar las sesiones del usuario; en MegaDaemon eso roza `rust-core/src/credenciales.rs` y `secretos.rs`, y el widget no debe exponer más de lo necesario.
- **Producto de niches y diseño pesado**: 41 ficheros de `design/` y 63 PNG para un widget; la proportion no es la de MegaDaemon, cuyo valor está en el núcleo, no en el acabado.
- **Madurez**: 112 estrellas y 15 forks, repo joven con actividad reciente; el README promete más (soporte de más agentes) de lo que el código cubre.
