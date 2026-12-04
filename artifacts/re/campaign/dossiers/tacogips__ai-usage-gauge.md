# tacogips/ai-usage-gauge

- URL: https://github.com/tacogips/ai-usage-gauge
- License: MIT | Language: Rust (Tauri v2) + Solid/UnoCSS | Stars: 0 | Last push: 2026-12-03
- Size: 363 files (árbol HEAD; 79 en crates/, 74 en impl-plans/, 66 en frontend/, 45 en design-docs/)

## Que es
Medidor de consumo de las suscripciones de Claude Code, Codex (ChatGPT), Gemini (vía el CLI de Antigravity) y Amazon Kiro: ventanas de 5 horas y semanales en porcentaje usado y restante, con cuenta atrás del reinicio, crédito extra y el historico de tokens y coste equivalente en API.
Se presenta como app de barra de menu en macOS, dashboard nativo o de navegador, CLI y API HTTP local.
Escanea los logs JSONL locales de Claude Code, Codex y Antigravity con un escaner **nativo en Rust**, sin depender de un ccusage instalado; también admite maquinas remotas por SSH.
Va dirigido a quién quiere saber cuanto le queda de plan y cuanto ha gastado de verdad, sin estimar una cosa a partir de la otra.

## Stack
- **Rust puro + Tauri v2**, con un workspace de crates: ai-usage-core (scanner, agregacion, precios), ai-usage-cli (comandos y cliente HTTP) y la capa de app.
- Frontend **Solid + UnoCSS + Vite** en frontend/ (66 ficheros).
- Fuentes de datos mixtas: endpoints de uso de los proveedores para el porcentaje de suscripcion, y logs locales para tokens y coste.
- API HTTP local con endpoint GET /api/rate-limits y otros para metricas de tokens y coste.
- Instalación por Homebrew cask; menu-bar solo en macOS, CLI y servidor de dashboard también en Linux.
- Documentación de diseño unusually completa: design-docs/ (45), impl-plans/ (74) y un directorio .riela/ con la traza de trabajo.

## Arquitectura
- **crates/ai-usage-core/src/aggregation/blocks.rs** es la pieza clave: las ventanas de 5 horas y semanales son bloques *regenerativos* (el uso se reinicia al cruzar el límite), así que el agregado se reconstruye **reproduciendo el historico completo y deduplicado desde un reinicio conocido**; el llamante debe aportar historia previa suficiente para fijar la fase del bloque. De ahí los campos block_start, last_event_timestamp, cost_usd y models.
- **buckets.rs** acumula con **aritmetica comprobada**: checked_add sobre coste y tokens, con errores explicitos ("cost overflow", "token overflow"), de modo que un agregado jamas hace wraparound en silencio.
- **collector.rs** gestiona un **registro de maquinas** con reconciliacion periodica, contadores de generación y revisión, y estados por maquina (MachineStatus) más un reconciliador de runtime; los errores de recogida van envueltos en SanitizedCollectionError, es decir, ya sanitizados antes de mostrarse.
- **merge.rs** fusiona instantaneas de varias maquinas y separa explícitamente las incluidas, las obsoletas, las no disponibles y las excluidas del período actual, y produce tipos de calidad de datos (UsageDataQuality, MachineDataGap, MachineLatestEvent).
- **crates/ai-usage-cli/src/client.rs** habla con el dashboard por HTTP con puerto configurable (18081 por defecto) y **sanitiza el path** de cualquier valor que se use en una URL, percent-encoding de todo lo que no sea alfanumerico o - _ . ~.
- Los iconos de la barra de menu se rellenan de abajo arriba segun sube el uso, y los errores de recogida o de configuración cambian el icono a aviso con diagnostico y reintento.

## Las tres mejores ideas
1. **Tratar la ventana de cuota como un bloque regenerativo y reconstruirlo por replay, no por agregacion ingenua.** El propio código lo dice: "Replay a complete, deduplicated event history from a known regenerative reset. The caller must supply enough preceding history to establish the block phase." *Por que es buena:* la cuota no es un contador que se reinicia por reloj, sino un bloque que empieza en un instante desconocido; aggregating por hora/dia da números falsos. Esta es la idea tecnicamente más fina del lote y **directamente aplicable** a cualquier cuota de proveedor. *Donde esta:* crates/ai-usage-core/src/aggregation/blocks.rs (replay_blocks_from_state, filter_blocks_in_range).
2. **Separar explícitamente las dos verdades: porcentaje de suscripcion y coste equivalente en API, sin derivar uno del otro.** El README lo garantiza: "Subscription percentages are not estimated from token cost; they are the values the providers report for your account", y la tabla de la FAQ repite "Is the remaining percentage derived from ccusage cost? No. Cost and tokens come from local usage logs. Limits come from the providers." *Por que es buena:* en cualquier panel de consumo, la tentacion de estimar la cuota a partir del gasto es enorme y produce paneles mentirosos; la disciplina de separar las fuentes y de decirlo en la FAQ es un requisito de honestidad del producto. *Donde esta:* la seccion "What it shows" y la FAQ del README, y la separacion entre los endpoints de cuota y el escaner de logs en el código.
3. **La calidad de los datos es un resultado de primera clase, no un supuesto.** merge.rs clasifica cada maquina en incluida, obsoleta, no disponible o excluida del período actual, y define tipos dedicated para huecos de datos (MachineDataGap) y calidad (UsageDataQuality); el collector envuelve los errores en SanitizedCollectionError. *Por que es buena:* en un dashboard que agrega datos de varias maquinas, el fallo silencioso más grave es mostrar una mezcla de datos frescos y rancios como si fuera coherente; clasificar el estado de cada fuente y exponerlo evita el dashboard enganoso. *Donde esta:* crates/ai-usage-core/src/aggregation/merge.rs y collector.rs.

Extra: la **aritmetica comprobada con errores explicitos** en los agregados de coste y tokens, que evita silenciosamente el desbordamiento en contadores de largo plazo.

## Qué podría tomar MegaDaemon
- **rust-core/src/quota_guard.rs**: la idea del **bloque regenerativo reconstruido por replay** es la mejor idea técnica de este repositorio para MegaDaemon, que ya tiene quota_guard.rs. Concreto: en lugar de acumular "tokens gastados desde hace 5 horas", reconstruir la ventana completa desde el ultimo reinicio conocido (replay del historico deduplicado) y comprobar la fase del bloque con historia previa suficiente. Ganancia: las cuotas de MegaDaemon dejan de ser aproximaciones y pasan a ser el valor real de la ventana, que es lo que decide si se puede seguir trabajando o hay que degradar.
- **rust-core/src/gasto_datos.rs + rust-core/src/telemetria.rs**: la idea de **separar la verdad de cuota (la que reporta el proveedor) de la verdad de gasto (la que uno calcula con sus logs)** es directamente aplicable: el panel de gasto de MegaDaemon (gasto_datos.rs) no debe derivar la cuota, y telemetria.rs debe declarar de que fuente sale cada número.
- **rust-core/src/board.rs + rust-core/src/telemetria.rs**: la idea de **clasificar cada fuente de datos como incluida, obsoleta, no disponible o excluida, y exponer los huecos** encaja con el board: una fila de dato sin fuente clara debería verse como "sin dato" y no como cero. Concreto: un enum de calidad en board_schema.rs.
- **rust-core/src/api_registry.rs + rust-core/src/webui.rs**: la idea del **endpoint local de solo lectura con sanitizacion de rutas** (todo lo que no sea alfanumerico se percent-encoda al construir la URL) es una defensa barata ybuena contra inyeccion de path en las rutas de la API, aplicable al servidor de la Web UI de MegaDaemon.
- **rust-core/src/cron.rs**: la idea de la **reconciliacion periodica de un registro de fuentes** (registro de maquinas con generación y revisión) sirve para el scraper de MegaDaemon: cada maquina o cada origen de datos tiene un estado y una generación, y una reconciliacion periodica detecta los que se han ido.

**Puerto directo:**

- `crates/ai-usage-core/src/aggregation/blocks.rs` (`replay_blocks_from_state`) -> `rust-core/src/quota_guard.rs`.
- `crates/ai-usage-core/src/rate_limits/service.rs` (`RateLimitFetcher`) -> `rust-core/src/gasto_datos.rs`.
- `crates/ai-usage-core/src/aggregation/merge.rs` (`availability_reason`) -> `rust-core/src/board.rs`.

**Puerto materializado (2026-12-04):** la idea 1 (la cuota como bloque regenerativo reconstruido por replay) ya esta MATERIALIZADA en `rust-core/src/cuota_bloques.rs`: modulo propio nuevo con test, cableado en `rust-core/src/lib.rs` (commit e7a6e81).
- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/cuota_bloques.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: tacogips/ai-usage-gauge, `crates/ai-usage-core/src/aggregation/blocks.rs` (`replay_blocks_from_state`).
## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Dependencia de endpoints internos de los proveedores**: los porcentajes de cuota vienen de endpoints no documentados de Claude, ChatGPT, Codex y Kiro; pueden cambiar o dejar de responder, y ese fallo no es visible para el usuario final salvo por el icono de aviso.
- **Precios de API como referencia**: el "coste equivalente en API" depende de una tabla de precios que hay que mantener al dia; sin ella, el historico de coste queda obsoleto en silencio.
- **Solo macOS para la parte más usada**: la barra de menu es macOS; Linux y Windows solo tienen CLI y dashboard. El modelo de datos, en cambio, es multiplataforma.
- **0 estrellas, push reciente, sin tests visibles en el árbol**: el valor esta en el modelo de agregacion (bloques regenerativos, calidad de datos), no en una base de usuarios.
