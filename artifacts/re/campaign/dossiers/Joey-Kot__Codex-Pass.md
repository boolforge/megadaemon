# Joey-Kot/Codex-Pass

- URL: https://github.com/Joey-Kot/Codex-Pass
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-02T09:43:04Z
- Size: 244 files

## Que es
Codex-Pass: proxy local que usa credenciales de ChatGPT para acceder a los modelos Codex. Sirve clientes compatibles con OpenAI (Responses y Chat Completions) y también al cliente oficial de Codex mediante su proveedor OpenAI integrado. Añade transcripción de audio, voz en tiempo real, reenvío de web search e imágenes, refresco automático de credenciales, y un CLI con cuotas semanales, catálogo de modelos y informes de uso generados desde logs en SQLite.

## Stack
Rust (~866 KB) organizado por capas: `src/protocol.rs` + `src/protocol/` (`chat.rs`, `images.rs`, `input.rs`, `sse.rs`), `src/proxy.rs` + `src/proxy/` (`audit.rs`, `inspection.rs`, `realtime/` con `voice/` y `dictation.rs`, `transcription.rs`, `transport.rs`, `response.rs`), `src/report.rs` + `src/report/` (`price.rs`, `store.rs`, `time.rs`, `web/` con un dashboard web completo en JS), `src/account/`, `src/auth.rs`, `src/cli.rs`, `src/debug.rs`. Precios configurables en `prices.example.json`. Scripts `scripts/package.sh` y `scripts/probe_cache.sh`/`probe_fast.sh`. Releases con SHA-256 por plataforma.

## Arquitectura
- `src/proxy/`: el núcleo del proxy. `proxy/audit.rs` (auditoría), `proxy/inspection.rs` (inspección de la petición), `proxy/transport.rs` (transporte), `proxy/response.rs`, `proxy/realtime_call.rs` (voz).
- `src/protocol/`: la traducción de protocolo, con `protocol/sse.rs` para el streaming.
- `src/report/`: la capa de informes — `price.rs` (precios), `store.rs` (SQLite), `web/` (dashboard con `overview.rs`, `performance.rs`, `insights.rs`, `chart-time.js`, `grouped-chart.js`, `export.rs`, i18n).
- `src/account.rs` + `src/account/api.rs`: la gestión de la cuenta; `src/auth.rs`: la autenticación.
- `src/cli.rs`: cuota, catálogo, canje de créditos, informes.

## Las tres mejores ideas
1. **Auditoría del tráfico proxied como módulo de primera clase.** `src/proxy/audit.rs` está al lado de `inspection.rs` y `transport.rs`, no dentro del handler. Por qué es buena: en un proxy que ve todas las peticiones del usuario, la auditoría tiene que ser un consumidor más del flujo (registro estructurado), no un afterthought; además permite eludir el logging con una decisión explícita. DÓNDE: `src/proxy/audit.rs`.
2. **Dashboard web generado desde el propio log SQLite, con exportación y i18n.** `src/report/web/` construye una aplicación completa (overview, performance, insights, grouped-chart, chart-time, export, filter-memory, preferences, i18n) servida junto al proxy, alimentada por `report/store.rs` y `report/price.rs` con `prices.example.json`. Por qué es buena: el mismo dato sirve para el usuario (cuánto he gastado) y para el operador (qué está pasando), sin una segunda base de datos. DÓNDE: `src/report/web/`, `src/report/store.rs`.
3. **Precios y uso separados, con precios en fichero externo y "uso faltante" marcado.** `src/report/price.rs` + `src/report/price/usage.rs` calculan coste a partir de precios configurables fuera del binario; el CLI permite "build usage reports from SQLite logs". Por qué es buena: el precio es un dato que cambia cada mes; separarlo del código evita recompilar por cada cambio de tarifa, y el informe puede degradar con honestidad cuando el precio o el uso no están. DÓNDE: `prices.example.json`, `src/report/price.rs`.
4. (extra) **Scripts de sondeo de caché** `scripts/probe_cache.sh`, `probe_fast.sh`: probes para el comportamiento de cache del upstream.

## Qué podría tomar MegaDaemon
- **Auditoría estructurada del tráfico del gateway** en `rust-core/src/llm_gateway.rs`: un módulo `audit` aparte, alimentado por `telemetria.rs`, que registre qué prompt/respuesta pasó por qué upstream y con qué coste, con interruptor explícito para no guardar cuerpos (como ya hace la política de datos de MegaDaemon).
- **Dashboard web desde el propio log** en la Web UI de /workspace/md-root/web: el daemon ya tiene `telemetria.rs` y `logs.rs`; un informe de uso/coste por upstream, dispositivo y agente se puede generar desde ahí sin base de datos adicional.
- **Precios en fichero externo** para `quota_guard.rs`: un `prices.toml`/JSON versionado, versionado junto a la config, que permita estimar coste por modelo sin tocar el binario, con "desconocido" explícito cuando falte el dato.
- **Traducción de protocolo aislada en un módulo propio** (`src/protocol/`): el mismo criterio que `provider_catalog.rs` necesita.

- **Puerto directo:** `src/proxy/audit.rs` (`Audit::begin / capture / terminal_outcome`) -> `rust-core/src/telemetria.rs`.
- **Puerto directo:** `src/report/price.rs` (`PriceFile / Prices::resolve / CostEstimate`) -> `rust-core/src/price_table.rs`.
- **Puerto directo:** `src/protocol/sse.rs` (`capa SSE`) -> `rust-core/src/llm_gateway.rs`.
- **Puerto directo:** `src/report/web/` (`dashboard web de uso`) -> `rust-core/src/webui.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Zona gris de ToS** (uso de credenciales de ChatGPT para un proxy): el producto es un "pass" de suscripción; para MegaDaemon se puede tomar el patrón de informes, no el producto.
- **Scope grande**: 244 ficheros, la mitad del dashboard web en JavaScript. El valor está en tres o cuatro ideas de arquitectura.
- **0 estrellas y reciente**: sin validación externa; verificar cada idea.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/telemetria_cierre.rs` | `Resultado / Motivo / EstadoUso / Uso / Cierre` | `el_veredicto_distingue_los_motivos / un_uso_que_no_viene_no_es_un_uso_de_cero / observar_sustituye_y_acumular_suma` | Joey-Kot/Codex-Pass: src/proxy/audit.rs | `9db0aa41` (etiqueta `tanda6-ola4`) |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

