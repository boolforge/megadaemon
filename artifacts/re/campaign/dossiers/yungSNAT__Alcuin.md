# yungSNAT/Alcuin

- URL: https://github.com/yungSNAT/Alcuin
- License: Apache-2.0 | Language: Rust | Stars: 3 | Last push: 2026-12-03
- Size: 514 files

## Que es

Alcuin envia una pregunta y los ficheros fuente que elijas a ChatGPT (o a la API de OpenAI o
Azure OpenAI) y **guarda la respuesta como una sesion duradera**. Es un port a Rust de
[Oracle](https://github.com/steipete/oracle) de Peter Steinberger, hecho desde un fork privado
que ya se ha retirado.
Se usa como CLI (`alcuin`) y como servidor MCP sobre stdio (`alcuin-mcp`) en Windows,
Linux y macOS. Hay dos motores: el navegador (perfil de Chrome/Edge/Brave, con la sesion ya
iniciada) o la API.
La promesa del producto es la palabra del titulo: *keep every answer*: ninguna respuesta se
tira, todas son consultables.

## Stack

- Rust 1.99 o superior, dos binarios (`alcuin` y `alcuin-mcp`); instaladores
  `install.sh` / `install.ps1` que verifican el SHA-256 del archivo y que el binario
  arranca en la maquina; lanzador npm (`npm/alcuin`) con checksums dentro del paquete;
  bundle MCP (`alcuin.mcpb`) para Claude Desktop.
- Motores: navegador Chromium via CDP (Chrome, Chromium, Brave, Edge; `CHROME_PATH` para
  indicar otro) y API de OpenAI / Azure OpenAI con transportes seleccionables.
- Servidor MCP propio en `src/mcp.rs` (`serve_stdio()`, `serve()`,
  `log_tail()`, `add_summaries()`, `validate_input()`, con topes
  `MAX_FORWARDED_LINE_BYTES` y `MAX_FORWARDED_BYTES`).
- Sesiones duraderas en `src/sessions.rs` (`SessionStore`, `merge_object()`,
  `merge_browser()`, `merge_artifacts()`) y presentacion en `src/session_display.rs`.
- Artefactos con recibo: `src/artifacts.rs` (`CaptureReceipt`, `capture()`,
  `sha256()`, `hex()`).
- Suite de **paridad** contra la referencia en TypeScript: `tests/session_service_parity.rs`,
  `tests/mcp_service_parity.rs`, `tests/provider_wire_contracts.rs`,
  `tests/policy_parity.rs`, `tests/session_contracts.rs`, `tests/mcp_session_parity.rs`.
- Calidad: CI con Codecov, CodeQL, OSV-Scanner, SonarCloud, Codacy, OpenSSF Scorecard,
  procedencia SLSA y VirusTotal.

## Arquitectura

Tres motores de datos que comparten el mismo modelo de sesion:

1. **Rutas de proveedor** (`src/providers.rs`, `54 KB`): `Route`, `ApiTransport`,
   `resolve_route()`, `resolve_azure()`, `azure_key_names()`, `route_target()`,
   `build_request()`, `chat_request()`, `chat_response()`, `text_output()`,
   `ModelSettings`, `model_settings()`, `usage_summary()`, `Secret`,
   `mask_api_key()`, `missing_key_message()`, y los contratos
   `trait ResponseProvider` / `trait ResponseObserver`. El comentario del modulo es la
   regla: "resolucion de ruta y HTTP acotado. El dispatch nunca reintenta un POST".
   Los errores estan tipados: `FailureReason`, `ProviderError`, `timeout_error()`,
   `cancelled_error()`, `retryable_retrieval()`, `gone()`, `response_metadata()`,
   `valid_response_id()`.
2. **Politica de admission** (`src/policy.rs`): `assert_model_allowed()`,
   `assert_thinking_admitted()`, `assert_browser_completion()`, `require_api_pro()`,
   `is_pro_model()`, `ThinkingTime`, y los tipos de evidencia `ModelEvidence` y
   `ThinkingEvidence`. El modelo se decide por configuracion (`DEFAULT_API_MODEL`).
3. **Sesiones duraderas** (`src/sessions.rs`): `SessionStore`, `valid_id()`,
   `assert_id()`, `create_id()`, `safe_model_slug()`, `terminal()`,
   `saved_partial()`, `answered()`, `apply_patch()`, `merge_object()`,
   `merge_browser()`, `merge_artifacts()`, `filter_range()`, con
   `WorkerCancellation`. El comentario del modulo: "registros en disco compatibles. Los
   objetos JSON retienen campos historicos y propiedad del productor".
4. **Ciclo de vida del navegador** (`src/browser_sessions.rs`, `src/session_attach.rs`,
   `src/remote_session.rs`, `src/browser_provider.rs`): `implicit_harvest()`,
   `HarvestSnapshot`, `harvest_target()`, `recovery_url()`, `recovery_profile()`,
   `attach()`, `attach_launched()`, y en remoto `Connection::prepare()` /
   `prepare_restart()` / `execute()` / `recover()`. El consentimiento del
   navegador es explicito: `Consent`, `ConsentSource`, `FallbackProvider`.
5. **Configuracion** (`src/config.rs`): `deep_merge()`, `sanitise_project()`,
   `trusted_chatgpt_url()`, `resolve_engine()`, `manual_login_profile_dir()`,
   y `REFUSE_DEFAULT_PROFILE_ENV`, una variable de entorno que **prohíbe** usar el perfil por
   defecto del navegador.

## Las tres mejores ideas

1. **El dispatch nunca reintenta un POST, y lo reintentable se declara aparte.**
   `src/providers.rs` lo dice en su propio comentario de cabecera ("Dispatch never retries
   a POST") y lo implementa con `retryable_retrieval()`, `FailureReason` y
   `ProviderError`: un POST a un modelo de lenguaje se considera no reintentable, y lo que
   si lo es (una lectura, un sondeo) tiene su propia via.
   Por que es buena: reintentar a ciegas un POST a un LLM es **pagar dos veces por la misma
   peticion** y, en el caso de una peticion con herramientas, ejecutar el efecto dos veces. La
   regla separa "reintentar la red" de "reintentar el efecto", y hace que el codigo de la red no
   pueda duplicar un pago.
   Donde esta: `src/providers.rs` (`retryable_retrieval()`, `ProviderError`,
   `FailureReason`, `timeout_error()`, `gone()`).

2. **La "evidencia" es un tipo de primera clase: la decision se justifica con un objeto, no con
   un booleano.**
   `src/policy.rs` define `ModelEvidence` y `ThinkingEvidence`, y las funciones
   `assert_model_allowed()`, `assert_thinking_admitted()` y
   `assert_browser_completion()` no devuelven un si/no: **exigen** que se les pueda
   presentar la evidencia de por que la operacion es admisible. La funcion
   `assert_browser_completion()` encaja con `src/mcp.rs`, donde aparece un
   `SELECTION_EVIDENCE` constante.
   Por que es buena: convierte una regla difusa ("esto no se puede hacer con este modelo") en un
   artefacto que se puede guardar, revisar y reproducir. Cuando algo falla, la respuesta no es
   "no permitido" sino "no permitido porque X, y aqui esta la prueba". Es exactamente la
   disciplina de "la nota es un hecho medido, no una opinion" que ya exige el motor de
   auto-mejora de MegaDaemon.
   Donde esta: `src/policy.rs` (`ModelEvidence`, `ThinkingEvidence`,
   `assert_model_allowed()`, `assert_thinking_admitted()`,
   `assert_browser_completion()`) y `src/mcp.rs` (`SELECTION_EVIDENCE`).

3. **Una reescritura se accompanya de PARIDAD EJECUTABLE contra la referencia original.**
   El repo no es "un port de Oracle": es un port **con contrato verificado**. La suite
   `tests/` incluye `session_service_parity.rs` ("paridad de registros de sesion con
   el sessionManager y los sessionMetadataPatches de la referencia"),
   `mcp_service_parity.rs` ("paridad del servicio MCP con el servidor de la referencia:
   sesiones sinteticas, stubs locales y ninguna peticion real"),
   `provider_wire_contracts.rs` ("fronteras HTTP sinteticas, sin credenciales reales ni
   peticiones a proveedores"), `policy_parity.rs`, `session_contracts.rs` y
   `mcp_session_parity.rs`. Y el codigo de produccion se alinea con la referencia en sus
   nombres: `src/session_display.rs` dice "coincidiendo con la referencia sessionDisplay.ts".
   Por que es buena: en una reescritura, la pregunta que todos hacen es "es esto equivalente?",
   y responderla con "creo que si" no vale. Al convertir la paridad en **tests ejecutables con
   entradas sinteticas y sin red**, la equivalencia se demuestra en cada commit. Y el aislamiento
   (stubs, sin credenciales reales) lo hace ejecutable en CI.
   Donde esta: `tests/session_service_parity.rs`, `tests/mcp_service_parity.rs`,
   `tests/provider_wire_contracts.rs`, `tests/policy_parity.rs`,
   `tests/session_contracts.rs`, `tests/mcp_session_parity.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/llm_gateway.rs` y `rust-core/src/delegate.rs`.**
  La regla "nunca reintentar un POST" es critica en un daemon que gasta dinero por peticion.
  En el gateway, `chat_completions_with()` y `chat_completions_con_traza()` deben
  distinguir reintento de red (timeout, 5xx, socket) de reintento de operacion (POST de LLM con
  herramientas, que puede cobrar dos veces). Concreto: una funcion `retryable()` al estilo
  de `retryable_retrieval()`, y una tabla que diga que clase de error reintenta y con que
  backoff. En `delegate.rs` (`DelegateEngine`, `Attempt`) el efecto es directo:
  un reintento automatico a ciegas de una tarea delegada duplica el gasto.
  Ganancia: coste predecible y ninguna doble ejecucion de herramientas.
- **Punto de integracion secundario: `rust-core/src/agent_mejora.rs` y `rust-core/src/gates.rs`.**
  La idea de la evidencia tipada encaja de forma natural con la cultura del proyecto: en vez de
  que un gate devuelva un booleano, devolveria una **evidencia** (que se ha medido, cuando y con
  que dato) que se puede adjuntar a la nota de aprendizaje. Concreto: un tipo
  `EvidenciaGate` con `ok`, `hechos` y `medido_en`, y que
  `agent_mejora.rs` lo serialice en la nota markdown 0600. Ganancia: la nota de aprendizaje
  deja de ser un texto y pasa a ser auditable.
- **Tercero: `rust-core/src/antigravity_gateway.rs` / `rust-core/src/antigravity_endpoint.rs`**
  y, sobre todo, el trabajo de regeneracion de codigo Go a partir del binario de Antigravity
  (`rust-core/src/cfg_lifter.rs`, `deobfuscate.rs`, `disasm.rs`). Ahi la paridad
  ejecutable es la herramienta clave: la prueba de que el codigo regenerado se comporta como el
  original no puede ser "a ojo". Concreto: un arnes de paridad con entradas sinteticas que
  compare la salida del codigo regenerado con la del binario original, sin red y sin credenciales.
  Ganancia: convierte la regeneracion en algo verificable en CI.
- **Tambien: `src/config.rs` (`REFUSE_DEFAULT_PROFILE_ENV`, `trusted_chatgpt_url()`,
  `sanitise_project()`) aporta dos patrones utiles: una variable de entorno que **prohibe**
  por defecto el uso de un recurso compartido (el perfil de navegador por defecto), y un filtro
  de URL de confianza. MegaDaemon, que corre como root en el movil, deberia aplicar el mismo
  criterio a las rutas y dominios que toca.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/providers.rs` (`retryable_retrieval, ProviderError`) -> `rust-core/src/llm_gateway.rs`
- `src/policy.rs` (`ModelEvidence, ThinkingEvidence, assert_model_allowed`) -> `rust-core/src/gates.rs`
- `tests/session_service_parity.rs` (`store, new_sessions_keep_the_given_models_and_a_utf16_preview, only_a_missing_record_may_lack_a_status`) -> `crates/gates`
- `src/mcp.rs` (`MAX_FORWARDED_LINE_BYTES, log_tail`) -> `rust-core/src/mcp_ext.rs`

## Riesgos

- **Licencia Apache-2.0** (fichero `LICENSE` de la raiz, leido; cabecera "Apache License Version 2.0"). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` con atribucion y aviso de cambios (NOTICE) en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/llm_gateway.rs`, `rust-core/src/gates.rs`, `crates/gates`, `rust-core/src/mcp_ext.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Antiguedad del modelo de lenguaje:** el producto depende de capacidades concretas de los
  proveedores (Responses API, razonamiento, thinking). Las ideas (no reintentar POST, evidencia
  tipada, paridad ejecutable) si sobreviven al cambio de proveedor; el resto, no.
- **Madurez:** 3 estrellas, `push` del mismo dia de la campana. El proyecto es un port
  desde un fork privado ya retirado: **la referencia original podria no estar disponible**, lo
  que dejaria la suite de paridad sin contraejemplo. Verificar que los ficheros de referencia
  existen antes de apoyar nada en esa suite.
- **Riesgo de seguridad:** el producto automatiza un navegador con tu sesion iniciada. El propio
  repo lo acota con `Consent`/`ConsentSource`, `FallbackProvider` y
  `REFUSE_DEFAULT_PROFILE_ENV`, pero la superficie es grande. En MegaDaemon, cualquier
  adaptacion debe ir por las vias ya controladas (root con timeout y auditoria, cockpit
  fail-closed) y nunca por automatizar el navegador del usuario.
- **Limites del analisis:** se leyeron el README, el arbol completo y la superficie publica de 22
  ficheros Rust. No se leyeron las implementaciones (`src/providers.rs` son 54 KB,
  `src/sessions.rs` 72 KB, `src/session_display.rs` 39 KB) ni los ficheros de la
  suite de paridad. Que exista una suite de paridad es un hecho verificado por los nombres de los
  ficheros y por los comentarios de los modulos; **el contenido y la cobertura real de esa suite
  son NO VERIFICADOS**.
