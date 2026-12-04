# DigitalPals/Fusebox

- URL: https://github.com/DigitalPals/Fusebox
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 685 files

## Que es

Un binario Rust unico que expone endpoints compatibles con OpenAI, Anthropic y Gemini, respaldados por las cuentas que el usuario ya paga: Claude, ChatGPT, Gemini, Antigravity, Grok, Kimi, Meta, Devin y Vertex AI. Se apunta Claude Code, Codex o cualquier SDK a una URL y se deja de importar que cuenta responde. Incluye dashboard embebido, imagenes, video, y sesiones WebSocket de Codex. Es la evolucion de CLIProxyAPI (mismos ficheros de credenciales, config.yaml, rutas Docker y flags: es drop-in).

## Stack

- **Rust** (140 .rs) en src/, con submodulos: usage/store/ (24), affinity/ (2), banked_resets/ (6), quota/ (3), formats/, antigravity/, src/usage/.
- **Android**: app nativa en Kotlin/Compose (android/app/src/main/java/com/digitalpals/fusebox/) con widget, notificaciones push, DeepLink, secure storage y auto-actualizador.
- **Dashboard**: web embebida en el binario.
- **Config**: config.yaml (compatible con CLIProxyAPI) + ficheros de credenciales por proveedor.
- **Docs del repo**: AGENTS.md, CLAUDE.md, DESIGN.md, PRODUCT.md, PRIVACY.md, SECURITY.md, NOTICE, BUGFIX_PROGRESS.md.
- **SSE**: scripts/sse-benchmark.rs para medir el rendimiento del streaming.

## Arquitectura

- src/
-   accounts.rs              las cuentas (conexiones OAuth y claves)
-   affinity.rs              la AFINIDAD de sesion: que cuenta atende que conversacion
-   affinity/persistence.rs   la afinidad persistida entre reinicios
-   quota.rs                 cuota
-   quota/readings.rs        lecturas de cuota
-   quota/renewal.rs         renovacion
-   quota/saved.rs           cuota guardada (lo que se sabe sin preguntar)
-   banked_resets/           los resets ACUMULADOS: ledger, automation, notices, provider
-   stream_limits.rs         limites durante el streaming
-   stream_accounting_tests.rs  la contabilidad del stream, con tests
-   token_count.rs           conteo de tokens
-   client.rs, clients.rs    una clave por cliente/herramienta
-   admission.rs             admision
-   compat.rs                compatibilidad con CLIProxyAPI
-   provider_sessions.rs, cache.rs, cache_diagnostic_tests.rs
-   antigravity.rs, antigravity/release.rs
-   attribution.rs           atribucion
-   formats/                 traduccion entre formatos (con cache_translation_tests.rs)
-   addresses.rs

## Las tres mejores ideas

### 1. La afinidad de sesion: la cuenta se elige una vez y NO se cambia mientras dure la conversacion

**La idea.** Cada sesion de codificacion nueva va a la cuenta con mas cuota restante y SE QUEDA ALLI, porque asi el prompt cache de esa cuenta sigue pagando. Las cuentas agotadas se apartan hasta que se resetean; las peticiones fallidas pasan a la cuenta siguiente (incluso a mitad de stream). La afinidad tiene su propio modulo (affinity.rs) y su propia persistencia (affinity/persistence.rs), de modo que sobrevive al reinicio.

**Por que es buena.** Es la distincion entre "elige la cuenta mas barata" y "elige la cuenta que mantiene el cache caliente". Y el fallback a mitad de stream es el detalle que hace que funcione de verdad: un stream que se corta a los 3/4 y se reintenta en otra cuenta es un stream roto.

**Donde esta.**
- src/affinity.rs, src/affinity/persistence.rs
- src/stream_limits.rs y src/stream_accounting_tests.rs (la contabilidad y el corte del stream)
- src/provider_sessions.rs, src/accounts.rs

### 2. Los resets ACUMULADOS (banked resets): la cuota sin usar no se pierde, se guarda

**La idea.** Un modulo con su propio ledger (banked_resets/ledger.rs), su propia automatizacion (automation.rs), sus avisos (notices.rs) y su parte por proveedor (provider.rs) gestiona el caso en que una suscripcion tiene varias ventanas de cuota (5 horas y semanal) y una se consume antes de que la otra se reinicie: en vez de desperdiciar, el excedente se "banca" y se usa cuando la ventana se resetea.

**Por que es buena.** Es contabilidad de recurso scarce con semantica de banco. El mismo patron (un ledger de recurso con saldos y avisos) es exactamente lo que necesita quota_guard.rs de MegaDaemon, que hoy solo sabe "cuanto queda" y "avisa antes de que se corte".

**Donde esta.**
- src/banked_resets/ledger.rs, automation.rs, notices.rs, provider.rs, mod.rs
- src/banked_resets/notice_tests.rs, src/banked_resets/tests.rs
- src/quota.rs, src/quota/readings.rs, src/quota/renewal.rs, src/quota/saved.rs

### 3. Una clave por herramienta, con presupuesto propio, y un registro que explica cada decision de enrutado

**La idea.** Cada maquina o herramienta recibe su propia clave (fbx_) con sus propios modelos, su limite de peticiones, sus tokens diarios, su presupuesto mensual y su fecha de fin. Los "model groups" dan un nombre a varios modelos que se respaldan entre si. Y el dashboard muestra, para cada peticion, **la razon de la decision de enrutado**, ademas del coste por cliente y de los limites vivos de cada suscripcion.

**Por que es buena.** Convierte el gateway en algo auditable y presupuestable por consumidor, no en un Resource Black Hole. Y el "por que se enroto asi" es la misma exigencia de honestidad que yaLate el modulo agent_motor.rs de MegaDaemon.

**Donde esta.**
- src/clients.rs, src/client.rs
- src/usage/store/ (24 ficheros: contabilidad por cliente)
- src/accounts.rs (limites vivos por suscripcion)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/delegate.rs + rust-core/src/quota_guard.rs + rust-core/src/provider_retry.rs.**

1. **Afinidad de sesion en el motor de delegacion.** delegate.rs ya tiene "enrutado determinista que prefiere siempre la cuenta gratuita adecuada" y un EWMA de calidad por cuenta. Lo que le falta es la **afinidad**: una vez que una tarea (y su sesion) se asigna a una cuenta, se queda en ella mientras dure la sesion, para no romper el cache de prompt del proveedor. La idea se implementa con un mapa (sesion -> cuenta) persistido, y con el cambio de cuenta solo cuando la cuota se agota o la peticion falla.
2. **Resets acumulados (banked resets) en quota_guard.rs.** quota_guard.rs ya parsea los errores de cuota (429, "resets at", "retry after", 402) y pausa con elegancia. Adoptar la idea del banco: cuando hay dos ventanas de cuota y una se consume antes que la otra, **el remanente no se desperdicia: se guarda con su caducidad y se consume al resetear la ventana que quede**. El modulo ya tiene los hooks (umbrales de aviso, modo ahorro, resume_after = reset_at); solo falta el saldo.
3. **La razon de enrutado en la respuesta y en el registro.** provider_retry.rs decide a que proveedor va cada llamada; hoy esa decision es invisible para el usuario. Adoptar el patron de Fusebox: **cada respuesta lleva el porque** (en la cabecera HTTP o en el campo de estado del chat), y el registro de peticiones explica cada decision. Es la misma idea que el journal de agent_mejora.rs, pero por peticion y no por agregado. Con ello, el dashboard web/ (cockpit_v2.html) puede enseyar "esta tarea fue a Kimi porque Claude estaba al 94% de su cuota" sin trabajo extra.

**Extra reutilizable:** la "clave por herramienta" con presupuesto propio es el equivalente servidor de lo que MegaDaemon ya hace en el movil con las claves por cliente; y el cliente Android de Fusebox (widget + notificaciones push de cuota agotada) es un patron applicable al aviso de cuota de quota_guard.rs.

**Puerto directo:**

- `src/affinity.rs` (`affinity`) -> `rust-core/src/delegate.rs`.
- `src/affinity/persistence.rs` (`persistence`) -> `rust-core/src/delegate.rs`.
- `src/banked_resets/ledger.rs` (`ledger`) -> `rust-core/src/quota_guard.rs`.
- `src/stream_limits.rs` (`stream_limits`) -> `rust-core/src/llm_gateway.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Compatibilidad drop-in con CLIProxyAPI**: eso significa que hay una dependencia de un proyecto externo cuyo estado legal (licencia, origen de los credenciales) no esta verificado aqui. Antes de tomar cualquier idea de este repo hay que cerrar esa cadena.
- **Credenciales de suscripcion y terminos de servicio**: como en el resto de la tanda, enrutar cuentas de Claude o ChatGPT a traves de un gateway puede violar los terminos del proveedor. Fusebox lo documenta ("Sign in with ... subscriptions"), pero no lo advierte con la claridad de OpenGateway. Riesgo real de suspension de cuentas: es justo el escenario de delegate.rs de MegaDaemon.
- **2 stars, sin topics, muy reciente**: la madurez de los modulos (affinity, banked_resets) no esta verificada por uso externo.
- **El cliente Android no es codigo Rust**: el 60% del repo es una app Kotlin. Para MegaDaemon (que ya tiene la parte movil en Rust y en el daemon), lo relevante es solo el nucleo Rust de src/.