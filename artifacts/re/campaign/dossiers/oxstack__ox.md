# oxstack/ox

- URL: https://github.com/oxstack/ox
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 924 files

## Que es

OX ejecuta Codex y Claude Code officiales, uno al lado del otro, sobre tus suscripciones o
sobre cualquier proveedor de API, **sin tocar la ruta estandar**: un relay Rust, un banco de
trabajo de escritorio nativo (GPUI) y una app de movil emparejada por Tailscale.
Lo interesante para un daemon: OX arranca las CLIs oficiales en un host por usuario, de modo que
puedes cerrar la ventana y la sesion **sigue viva**; y los workers y los handoffs mueven trabajo
entre runtimes **con el contexto**.

## Stack

- Rust: relay (`src/`), escritorio (`desktop/`) y movil (`desktop/ox-mobile/`).
- GPUI para el banco de trabajo; app movil emparejada por Tailscale; PWA.
- Codex y Claude Code se ejecutan como CLIs oficiales con la ruta estandar intacta.
- Releases por plataforma (DMG para macOS arm64 e x64), con canal `dev`.

## Arquitectura

- **Proveedor y enrutado** (`src/provider.rs`, `121 KB`): "configuracion, estabilidad
  de alias y enrutado de peticiones"; `PROVIDER_ID`, `TOKEN_ENV`,
  `GATEWAY_KEY_ENV`, `CONFIG_FILE`, `MAX_CONFIG_BYTES`,
  `credential_env_error()`, `looks_like_credential()`, `usable_key()`,
  `SavedKeys`, `SecretKey`, `bearer()`, `Wire`, `ThinkingMode`,
  `AnthropicOptions`, `MaxTokensField`, `ReasoningEffortPolicy`,
  `DeveloperRole`, `ChatOptions`, `ModelEntry`, `Vendor`,
  `claude_session_id()`, `is_openrouter_url()`, `Region`,
  `SearchSettings`, `CodexConfig`, `WorkersHost`, con topes
  (`MAX_PROVIDER_KEY_BYTES`, `MAX_MODEL_ID_BYTES`, `MAX_ALIAS_BYTES`,
  `MAX_AMBIGUOUS_ALIASES`).
- **Traduccion** (`src/translate.rs`, `45 KB`): "normalizacion predecible y reversible
  entre la peticion Responses de Codex y ..."; `sanitize_replayed_history()`,
  `MAX_TOOL_NAME`, `NAMESPACE_SEPARATOR`, `ToolKind`, `ToolTarget`,
  `ToolMap`, `Normalized`, `normalize_request()`, `EventRewriter`.
- **Uso de sesion visto desde el movil** (`desktop/ox-mobile/src/session_usage.rs`): "el uso
  de una conversacion tal como lo puede mostrar el movil"; `MAX_LABEL_CHARS`, `Binding`,
  `Snapshot`, `Tokens`, `Context`, `Limit`, `read()`,
  `format_count()`, `bounded()`, `compact()`.
- Ademas `src/desktop_state.rs` y el resto del relay.

## Las tres mejores ideas

1. **Traduccion PREDECIBLE Y REVERSIBLE entre dialectos de API.**
   `src/translate.rs` describe su trabajo como "normalizacion predecible y reversible" y
   aporta las piezas: `normalize_request()`, `Normalized`, `ToolMap`,
  `ToolKind`, `ToolTarget`, `NAMESPACE_SEPARATOR`, `EventRewriter` y
   `sanitize_replayed_history()`.
   Por que es buena: en un gateway que habla varios dialectos, la conversion no puede perder
   informacion en silencio. Exigir que sea **reversible** y que el historial reenviado se
   **sanee** convierte la traduccion en una funcion verificable (se puede probar que aplicar y
   deshacer devuelve el original), en vez de una cadena de `if` que se degradan.
   Es la idea mas directamente transferible a un daemon que ya traduce entre Gemini y OpenAI.
   Donde esta: `src/translate.rs`.

2. **Una credencial se reconoce, se valida y se explica; un alias ambiguo no se resuelve solo.**
   `src/provider.rs` tiene `looks_like_credential()`, `usable_key()`,
   `credential_env_error()`, `SavedKeys`, `SecretKey`, `bearer()` y el
   tope `MAX_AMBIGUOUS_ALIASES`: cuando hay varios candidatos para un alias, no se elige
   uno en silencio.
   Por que es buena: separa tres cosas que suelen estar mezcladas: "esto parece una clave",
   "esto es una clave utilizable" y "esto que ha fallado no es valido". Y el caso del alias
   ambiguo, resuelto con un tope, evita el fallo dificil de depurar en el que el sistema usa el
   proveedor equivocado y nadie se entera.
   Donde esta: `src/provider.rs`.

3. **El estado de una sesion se expone como un snapshot compacto y acotado, pensados para un
   cliente pequeno.**
   `desktop/ox-mobile/src/session_usage.rs` construye `Snapshot` con `Tokens`,
   `Context` y `Limit`, y lo mantiene **acotado** (`bounded()`,
   `compact()`, `format_count()`, `MAX_LABEL_CHARS`).
   Por que es buena: el caso de uso real es "mirar el movil y saber cuanto lleva la sesion".
   Un snapshot derivado, acotado y con la medida ya formateada es lo que hace posible ese caso:
   el movil no necesita acceso al estado completo ni a la base de datos. Es la misma disciplina
   que un cockpit web en un movil con memoria escasa.
   Donde esta: `desktop/ox-mobile/src/session_usage.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/llm_gateway.rs`.**
  La idea de la traduccion reversible encaja de forma directa con lo que ya hace el gateway:
  `tools_gemini_a_openai()`, `schema_master_a_json_schema()`,
  `gemini_route()`, `normalizar_ruta_gemini()` y `cuerpo_gemini()`.
  Concreto: exigir que cada conversion tenga su inversa (o su test de ida y vuelta) y que el
  historial reenviado se sanee antes de convertirlo, como hace `sanitize_replayed_history()`.
  Ganancia: se eliminan las perdidas silenciosas de herramientas o de rol de sistema, que son
  la causa habitual de "el agente se portó raro".
- **Punto de integracion secundario: `rust-core/src/api_key.rs` y `rust-core/src/providers.rs`.**
  La idea de distinguir "parece credencial", "es credencial utilizable" y "ha fallado" con un
  error explicito, mas el alias ambiguo resuelto con un tope, encaja con el catalogo de
  proveedores. Concreto: el catalogo de proveedores, al resolver un alias de modelo, debe
  fallar si hay varios candidatos en vez de elegir el primero.
- **Tercero: `rust-core/src/cockpit_server.rs`.**
  La idea del snapshot compacto y acotado para un cliente movil encaja con el cockpit: en vez de
  enviar el estado completo al navegador, enviar una vista derivada con los limites formateados.
  Concreto: un endpoint de estado que devuelva tokens, contexto y limite ya calculados y
  recortados, con `MAX_LABEL_CHARS`-equivalente.
- **Tambien: el handoff entre runtimes con contexto.** La idea de "los workers y los handoffs
  mueven trabajo entre runtimes con el contexto" es la que mas se parece al sueño de
  MegaDaemon: el daemon como unico estado y varios runtimes (Antigravity, MCP, cockpit) como
  clientes del mismo trabajo. Concreto: `rust-core/src/acp_sesion_store.rs` como el
  almacen unico de sesiones y contexto transferible.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `src/translate.rs` (`normalize_request, ToolMap, sanitize_replayed_history, EventRewriter`) -> `rust-core/src/llm_gateway.rs`
- `src/provider.rs` (`looks_like_credential, usable_key, MAX_AMBIGUOUS_ALIASES`) -> `rust-core/src/api_key.rs`
- `desktop/ox-mobile/src/session_usage.rs` (`Snapshot, bounded, compact`) -> `rust-core/src/cockpit_server.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Madurez y churn:** 2 estrellas, 26 issues abiertas, creado el 2026-11-22 con releases en
  canal `dev` y un build de escritorio que "descarga binarios firmados" al arrancar. Es un
  producto en marcha rapida, con lo que eso implica de API cambiante y de peerdependencies de
  terceros (Codex, Claude Code, Tailscale).
- **Riesgo de superficie:** `src/provider.rs` son 121 KB en un solo fichero. La
  disciplina de topes es buena; el modulo gigante no hay que heredar.
- **Limites del analisis:** se leyeron el README (11.6 KB) y la superficie publica de 22 ficheros
  Rust de 924. No se leyeron las implementaciones de `src/provider.rs` ni de
  `src/translate.rs`, ni la parte de workers y handoffs, que es la mas interesante y la
  menos visible. El comportamiento exacto es NO VERIFICADO.
