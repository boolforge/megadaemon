# basketikun/chatgpt2api

- URL: https://github.com/basketikun/chatgpt2api
- License: MIT | Language: Go | Stars: 7061 | Last push: 2026-11-22
- Size: 109 files (árbol HEAD)

## Que es
Reverse-engineering del protocolo interno de la web de ChatGPT reimplementado como un gateway compatible con la API de OpenAI, escrito en Go con Gin.
Expone texto, generación y edición de imágenes, GIFs, síntesis y transcripcion de voz, y acepta peticiones en formato OpenAI (`/v1`) para que cualquier cliente agentico lo use como si fuese un proveedor normal.
El autor declara explícitamente que es material de investigacion y prohibe el uso comercial, el abuso automatizado y las cuentas de valor.
Va dirigido a quién ya paga una suscripcion de ChatGPT y quiere reutilizarla como backend de modelos para sus propias herramientas, sin pagar API por token.

## Stack
- Go con `gin-gonic/gin` como router HTTP; `gopkg.in/yaml.v3` para configuración.
- Persistencia en repositorio propio (`internal/repository`, abierto por `DatabaseURL`): cuentas, tokens, conversaciones, logs y catálogo.
- Configuración por `config.yaml` con sobre-escritura por variables de entorno (`CHATGPT2API_AUTH_KEY`, `PORT`, `BIND_ADDR`).
- Paneles web servidos como ficheros estaticos sin build (`web/index.js` con `fetch` y sesión en `localStorage`).
- Docker Compose para despliegue (`docker compose up -d`), datos en `./data`.
- Ejecución en local con `go run .`.

## Arquitectura
Servicios en `internal/service/`, handlers HTTP en `internal/handler/`, acceso a datos en `internal/repository/`, y el nucleo de compatibilidad de protocolo en `internal/protocol/`.
- `main.go` es el *composition root*: carga `config.Load("config.yaml")`, abre `repository.Open(cfg.DatabaseURL)` y cablea `ProxyService`, `AccountService`, `ImageService`, `LogService`, `ConversationService`, `CatalogService`, `AIService`, `AudioService` -- cada handler solo depende de la interfaz de su servicio.
- **Cuentas y OAuth** -- `internal/handler/oauth.go` expone el par start/finish (`/accounts/oauth/start`, `/accounts/oauth/finish`) más `/accounts/quota`; `AccountService.Add` devuelve un informe estructurado {added, skipped, refreshed, failures}, de modo que reimportar un conjunto de cuentas nunca falla en bloque.
- **Autenticación del gateway** -- `internal/handler/auth.go` crea y gestiona claves propias (`/auth/users`) con `Authenticate(ctx, header, true)`; un `401` limpia la sesión y redirige en el cliente (`web/index.js`).
- **Tareas asincronas** -- `internal/handler/task.go`: `/tasks` filtra por `ids` y `type`, y distingue `missing_ids` de los ids realmente encontrados, para que un cliente pueda reconciliar sin ambiguedad.
- **Compatibilidad de herramientas** -- `internal/protocol/tools.go` implementa `WithToolPrompt(messages, tools, opts)`: convierte definiciones de herramienta OpenAI (que pueden llegar con `function.name`, `name` plano, o `input_schema` estilo Anthropic) en un prompt textual con etiquetas `Tool:` / `Description:` / `Parameters:` y una instrucción explícita de llamada; y parsea de vuelta la respuesta con `tool_calls` en llamadas estructuradas.
- **Configuración defensiva** -- `internal/config/config.go` valida `Bind` (rechaza `host:port`, CIDR y cadenas con espacios) y da mensajes de error accionables sobre que variable esta mal; `internal/config/config_test.go` cubre esos casos.
- **Protocolo de peticiones** -- `internal/protocol/` reconstruye la huella de las peticiones que espera el sitio original, que es la parte no trivial del proyecto.

## Las tres mejores ideas
1. **Fallback de function-calling sin API nativa: herramientas como prompt XML y parseo inverso.** `WithToolPrompt` normaliza tres formatos distintos de definicion de herramienta ({type:"function",function:{...}}, {type:"function",name:...} y {name,input_schema}) y los serializa a un prompt estable con `Tool:`, `Description:`, `Parameters:` y la instrucción "You must call one or more provided tools."; después convierte la respuesta con `tool_calls` en JSON de llamadas. *Por que es buena:* convierte una limitacion del upstream (el endpoint no habla el protocolo nativo de herramientas) en una capa de compatibilidad funcional y testeable, sin tocar el resto del sistema. *Donde esta:* `internal/protocol/tools.go` (`WithToolPrompt`) y su test `internal/protocol/tools_test.go`, que verifica cada etiqueta del prompt y el parseo de una llamada XML.
2. **Ingesta de cuentas por lotes con informe de resultado en lugar de excepción.** `AccountService.Add([]Account)` devuelve contadores `added / skipped / refreshed / failures` y los tokens ya existentes se saltan o se refrescan, en vez de reventar toda la importacion. *Por que es buena:* convierte una operación inherentemente sucia (importar cookies/tokens usados) en idempotente y observable; es un patrón que MegaDaemon necesita en `credenciales.rs` y en `antigravity_sessions.rs`, donde las credenciales caducan y se reimportan a menudo. *Donde esta:* `internal/handler/oauth.go` (handler `finish`), `internal/service` (AccountService).
3. **Configuración que se valida en la carga y que explica el error con el nombre de la variable.** `config.Load` comprueba `Bind` y el par `BIND_ADDR` / `PORT`, y cuando detecta un error de formato devuelve un mensaje que menciona explícitamente `PORT` en vez de un error genérico; el test correspondiente lo verifica con `strings.Contains(err.Error(), "PORT")`. *Por que es buena:* en un daemon con decenas de variables de entorno, un error de arranque que nombra la variable culpable ahorra más tiempo que cualquier log. *Donde esta:* `internal/config/config.go` (`Load`, `validateBind`) y `internal/config/config_test.go`.

Extra notable: la **separacion estricta repository/service/handler** permite añadir un proveedor nuevo sin tocar la capa HTTP, y `CatalogService` + `AIService` mantienen la lógica de negocio fuera del router.

## Qué podría tomar MegaDaemon
- **`rust-core/src/protocol.rs` y `rust-core/src/llm_gateway.rs`**: MegaDaemon ya tiene su propio traductor de protocolo y gateway. La idea a reutilizar es el **shim de herramientas por prompt** (`WithToolPrompt`): cuando el proveedor no soporta function-calling nativo, convertir las definiciones de herramienta de MegaDaemon (`tool_policy.rs`, `mcp_server.rs`) a un formato textual estable y parsear las llamadas de vuelta. Ganancia: habilita herramientas con proveedores "de pago plano" (suscripcion en vez de API) sin duplicar el resto del stack.
- **`rust-core/src/credenciales.rs` / `rust-core/src/antigravity_sessions.rs` / `rust-core/src/service_identity.rs`**: adoptar el **informe estructurado de ingesta de credenciales** (`added/skipped/refreshed/failures`) y la idempotencia. Hoy un login caducado probablemente es un error opaco; con este patrón, "caducado" pasa a ser un estado contable visible en el board (`board.rs`).
- **`rust-core/src/config_efectiva.rs` / `rust-core/src/auto_config.rs`**: el patrón de "error de arranque que nombra la variable" encaja con `config_efectiva.rs` (configuración efectiva) y con `doctor.rs`: MegaDaemon ya tiene un módulo `doctor`; esta idea le daria un formato uniforme de diagnostico accionable.
- **`rust-core/src/api_registry.rs` / `provider_catalog.rs`**: el modelo "un gateway exponiendo endpoints compatibles con OpenAI + panel propio" es la forma en que `antigravity_gateway.rs` expone credenciales de suscripcion.

**Puerto directo:**

- `internal/protocol/tools.go` (`WithToolPrompt`) -> `rust-core/src/protocol.rs`.
- `internal/handler/oauth.go` (`finish`) -> `rust-core/src/credenciales.rs`.
- `internal/config/config.go` (`Load`) -> `rust-core/src/config_efectiva.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon. El README anade un descargo de uso propio (no comercial, no automatizado a escala): es condicion del proyecto, no de la licencia.
- **Riesgo de bloqueo de cuentas**: el propio autor advierte de restricción, ban temporal o permanente de la cuenta de ChatGPT usada. Para MegaDaemon esto es un riesgo operativo: `quota_guard.rs` y la rotacion de cuentas (`api_registry.rs`) deberían tratar esto como estado normal, no como excepción.
- **Dependencia de un protocolo no documentado**: cualquier cambio del lado de OpenAI rompe la capa `internal/protocol/`. La parte más valiosa a documentar (el shim de herramientas, el informe de ingesta) es justamente la que *no* depende de esa fragilidad -- de ahí que sea la que se propone.
- **Seguridad de credenciales**: el proyecto guarda tokens de cuentas en su propio repositorio. En MegaDaemon, cualquier zona de trasplantar esto cae bajo `secretos.rs` / `cert_vault.rs` / `service_identity.rs` y debe cifrarse en reposo; no debe tocarse el almacenamiento de cuentas de esta forma.
- **Sin tests de integración contra el upstream**: el valor real esta en la reconstrucción fiel del protocolo, que es donde más puede romperse sin que salte ningún test.
