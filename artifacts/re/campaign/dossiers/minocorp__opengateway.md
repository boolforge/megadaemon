# minocorp/opengateway

- URL: https://github.com/minocorp/opengateway
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 281 files

## Que es

Un gateway LLM personal: se registran una vez las suscripciones, claves de API y modelos locales en un servidor, y despues se usa cualquier modelo desde Claude Code, Codex y otros clientes en cualquier maquina. Habla las APIs Anthropic Messages, OpenAI Responses y OpenAI Chat Completions; traduce entre ellas; mantiene la conversacion en la misma cuenta para que el prompt cache siga caliente; y salta a la siguiente cuenta cuando el upstream reporta un limite de uso. El README incluye una advertencia explicita: usar credenciales de suscripcion a traves de un gateway puede violar los terminos del proveedor.

## Stack

- **Rust** (166 .rs) en crates/opengateway/ con modulos por concepto: account.rs, catalog.rs, cli.rs, codec.rs, forward.rs, provider/ (error, limit, login, models, oauth, quota, refresh, usage), select.rs, serve.rs, session.rs, store/ (history, stats), tui/ (con flow/, view/ y widget/), web/ (con auth, accounts, keys, logs, models, overview, quota, stats, traffic, zone).
- **Protos**: crates/proto/ con api.rs, chat.rs y chat/decode.rs: los formatos de API decodificados a un tipo propio.
- **UI de administracion**: TUI propia (tui/) mas una web embebida (web/) con login.
- **Despliegue**: Docker (amd64 y arm64), binarios estaticos musl para Linux x86_64/aarch64 y macOS aarch64, verificacion de artefactos con gh attestation.
- **TUI**: crates/opengateway/src/tui/ tiene su propio framework (flow, keymap, modal, widget, theme, jobs).
- **Calidad**: AGENTS.md, clippy.toml, tests dentro de tui/ y web/.

## Arquitectura

- crates/opengateway/src/
-   forward.rs     el proxy hacia el upstream
-   select.rs      la eleccion de cuenta
-   session.rs     la sesion y su cuentas
-   account.rs     las cuentas
-   provider/      error, limit, login, models, oauth (con fake.rs para tests), quota,
-                  refresh, usage
-   catalog.rs     el catalogo de modelos (+ catalog/overrides.rs, catalog/view.rs)
-   codec.rs       la codificacion de la respuesta
-   format.rs, display.rs, clock.rs, browser.rs, home.rs, ops.rs
-   store.rs + store/history.rs, store/stats.rs   persistencia
-   serve.rs, cli.rs, main.rs
-   tui/           la TUI de administracion (flow/, view/, widget/)
-   web/           la web de administracion (auth, accounts, keys, logs, quota, traffic...)
- crates/proto/src/  api.rs, chat.rs, chat/decode.rs

## Las tres mejores ideas

### 1. "Visible decisions": cada respuesta dice que cuenta la atendio y por que

**La idea.** El gateway no es una caja negra: cada respuesta lleva las cabeceras x-opengateway-account y x-opengateway-reason, y cada peticion queda registrada. La regla de diseno es literal: "Visible decisions. Every response carries x-opengateway-account and x-opengateway-reason, and every request is logged."

**Por que es buena.** Convierte el enrutado en algo explicable y auditable sin instrumentacion extra, y hace que un usuario pueda responder "por que me cobraron esto" mirando la respuesta. Es una decision de diseno, no una funcion: la regla esta escrita en el README y respaldada por el codigo.

**Donde esta.**
- crates/opengateway/src/forward.rs (el proxy adjunta las cabeceras)
- crates/opengateway/src/select.rs (produce la razon)
- crates/opengateway/src/store/history.rs (el registro de peticiones)
- crates/opengateway/src/web/traffic.rs y web/logs.rs (la vista de trafico)

### 2. "Forward, don't rewrite": si cliente y upstream hablan el mismo API, solo cambian las credenciales y el model

**La idea.** Cuando el cliente y el upstream hablan la misma API, el gateway **no reescribe el cuerpo**: solo sustituye las credenciales y el valor de model, y cada otro byte pasa intacto. Entre APIs distintas si hay mapeos fijos. La regla es explicita: "Forward, don't rewrite."

**Por que es buena.** Es la diferencia entre un proxy fiel y un proxy que rompe cosas. Reescribir de mas es la causa clasica de los bugs silenciosos en un gateway (streaming, tool calls, campos unbeknown). Y es trivial de auditar: se compara byte a byte lo que entro y lo que salio.

**Donde esta.**
- crates/opengateway/src/forward.rs
- crates/proto/src/api.rs y crates/proto/src/chat.rs con chat/decode.rs (los formatos decodificados a un tipo comun solo cuando hace falta)

### 3. "One automatic action" + "No background traffic": el gateway solo hace una cosa solo, y nunca por su cuenta

**La idea.** Hay una unica accion automatica: cuando un upstream dice que una cuenta ha alcanzado su limite de uso, se reintenta en la siguiente cuenta. "Nothing else happens behind your back." Y el gateway no envia keep-alives, ni hace polling, ni reintenta por su cuenta: solo contacta con los upstreams cuando se le pide (por ejemplo, refresco del catalogo de modelos). La tercera regla es "No guessing": solo se actua sobre lo que los upstreams reportan y lo que el usuario configura; lo que no se puede expresar es un error, no un silencio.

**Por que es buena.** Acota el comportamiento autonomo a una sola transicion y prohibe el trafico de fondo. En un daemon que corre 24/7 en el movil, el trafico de fondo es un problema de bateria, de cuota y de confianza; esta regla lo prohibe por diseno y no por configuracion.

**Donde esta.**
- crates/opengateway/src/provider/limit.rs (la deteccion del limite)
- crates/opengateway/src/provider/refresh.rs (el refresh solo bajo demanda)
- crates/opengateway/src/select.rs y session.rs (el unico reintento automatico)
- crates/opengateway/src/provider/error.rs (lo que no se puede expresar es un error)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/llm_gateway.rs + rust-core/src/agent_motor.rs + rust-core/src/provider_retry.rs.**

1. **La razon del enrutado, en la respuesta.** Este es el cambio mas barato y de mayor impacto del dosier. El modulo agent_motor.rs ya establecio el principio ("un motor caido es un estado, no una respuesta") y el modulo quota_guard.rs ya viaja dentro de la respuesta del chat ("el agente lo sabe sin gastar un solo token extra" en una llamada aparte). El patron de OpenGateway lo lleva a su forma final: **cada respuesta del gateway lleva que cuenta/proveedor la atendio y por que**. Con eso, delegate.rs puede explicar una decision de enrutado en la propia respuesta, y la Web UI (cockpit_v2.html) puede mostrarlo sin pedir nada.
2. **"Forward, don't rewrite" aplicado al gateway.** Si MegaDaemon traduce peticiones para Antigravity/Codex (antigravity_endpoint.rs, antigravity_gateway.rs, llm_gateway.rs), conviene que la traduccion sea **minima y explicita**: si el formato ya coincide, pasar el cuerpo tal cual. Una regla de este tipo es auditable con un test de igualdad byte a byte, y es el tipo de regla que evita el fallo silencioso mas caro: que el agente envie una tool call con el formato equivocado y no se entere hasta que el proveedor la ignora.
3. **Prohibir el trafico de fondo del gateway.** En el movil, el daemon no debe hacer keep-alives ni polling de cuotas sin que se le pida. La regla "no background traffic" mas la de "una sola accion automatica (cambiar de cuenta cuando hay limite)" es una politica de comportamiento del gateway que MegaDaemon deberia escribir explicitamente en llm_gateway.rs y provider_retry.rs, con un test que verifique que no sale trafico sin peticion.

**Extra reutilizable:** el patron de una TUI propia con framework (flow, keymap, modal, widget) es irrelevante para MegaDaemon (que ya tiene cockpit web), pero la idea de **un unico cliente (CLI + TUI + web) sobre el mismo nucleo de operaciones** si lo es: ops/ contiene las operaciones (account, admin, key, log, model, name, snapshot) y tanto la TUI como la web las invocan. MegaDaemon tiene cockpit_server.rs (web) y el daemon; podrian compartir un unico capa de operaciones.

**Puerto directo:**

- `crates/opengateway/src/forward.rs` (`forward`) -> `rust-core/src/llm_gateway.rs`.
- `crates/opengateway/src/select.rs` (`select`) -> `rust-core/src/delegate.rs`.
- `crates/opengateway/src/provider/limit.rs` (`limit`) -> `rust-core/src/provider_retry.rs`.
- `crates/opengateway/src/provider/refresh.rs` (`refresh`) -> `rust-core/src/quota_guard.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, reciente**: la validez de las reglas es teorica: el README las declara y el codigo parece cumplirlas, pero no hay uso externo que lo confirme.
- **ToS de los proveedores**: el propio README lo dice ("Using subscription credentials ... through a gateway may break the provider's terms and can lead to account suspension. API keys are the sanctioned path"). Para MegaDaemon, cuyo delegate.rs enruta a cuentas gratuitas por diseño, esta es una advertencia de primer orden: **el patron de "enjambre oportunista" tiene un techo legal que ningun codigo puede levantar**.
- **La TUI y la web duplican superficie**: ~60 ficheros de TUI y ~20 de web para un producto de 281. La proporcion codigo/funcionalidad es alta; para MegaDaemon, cuya UI es web, la TUI es ruido.
- **Riesgo de malinterpretacion**: "Forward, don't rewrite" no significa "no validar". Si el gateway no reescribe, la validacion debe vivir en otro sitio (decode.rs), y ese matiz hay que capturarlo al implementar.