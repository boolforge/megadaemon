# eventpics/qr-code-api

- URL: https://github.com/eventpics/qr-code-api
- License: MIT | Language: unknown | Stars: 0 | Last push: 2026-12-03
- Size: 6 files

## Que es

Un servicio HTTP que convierte un texto o una URL en una imagen de codigo QR (PNG o SVG), sin
API key y sin registro. La imagen se calcula **a partir de la URL**: el propio enlace es el QR,
asi que se puede embeber en cualquier pagina o documento y sigue funcionando aunque el servicio
desaparezca. La misma capacidad se ofrece como servidor MCP (`create_qr_code`) para Claude,
ChatGPT, Cursor y demas clientes.
El repo contiene solo los ejemplos y los ficheros de descripcion del API; el servicio es
alojado (event.pics).

## Stack

- Repositorio de solo 6 ficheros: `README.md`, `LICENSE`, `server.json` (descriptor
  del servidor MCP para el registro oficial), `openapi.json` (descripcion machine-readable del
  API) y `examples/` (`curl.sh`, `embed.html`, `mcp.json`).
- El servicio en si esta fuera del repo. Documentacion en `https://event.pics/qr`.
- Sin codigo fuente de servidor: lo publicado es un **contrato** (params, forma de respuesta,
  encabezados), no una implementacion.
- Formato: PNG por defecto (tamano 1024) y SVG (512).

## Arquitectura

Tres piezas, todas en el mismo host:

1. **API de imagen** en `https://event.pics/qr.png` y `https://event.pics/qr.svg`. El
   parametro `data` es el unico obligatorio (hasta 1200 caracteres). El resto ajusta el diseno:
   `design` (`standard` / `heart`), `dots` (seis estilos), `eyes` /
   `eyesInner` (cinco estilos), `fg` / `bg` (hex o nombre de color, `bg` admite
   `transparent`), `ecl` (nivel de correccion `L`/`M`/`Q`/`H`), `size`
   (100-3000) y `margin` (0-20, minimo 2 para el corazon). `download=1` fuerza la descarga
   como fichero.
2. **Correccion en vez de rechazo.** Un valor que el API no puede usar se **corrige**, no se
   rechaza, y la correccion se comunica en la cabecera de respuesta `x-ep-qr-notes`.
3. **Servidor MCP** en `https://mcp.event.pics/qr`, transporte HTTP streamable, sin
   autenticacion, con una sola herramienta (`create_qr_code`) que replica los parametros del API
   y responde con enlaces permanentes al PNG y al SVG, un enlace de descarga y una vista previa.
   Se registra en el directorio oficial de MCP como `pics.event/qr` mediante `server.json`.
   El `data` va en la URL, asi que la generacion es idempotente y cacheable.

La capa de cache es del lado del CDN: las imagenes terminadas se guardan en la cache del CDN
(la misma peticion se responde antes); las que hay que dibujar de cero estan limitadas por
minuto e IP, las cacheadas no.

## Las tres mejores ideas

1. **El contenido ES la URL: la imagen no tiene identificador, la direccion si.**
   `https://event.pics/qr.png?data=<lo que sea>` es a la vez la peticion y el resultado
   permanente. No hay hash, no hay tabla de blobs, no hay "link corto" que pueda morir, no hay
   redireccion. El README lo explicita como decision de producto: "no hay enlaces cortos ni
   redirecciones: el codigo contiene exactamente lo que metes en `data`, asi que sigue
   funcionando incluso sin EventPics".
   Por que es buena: elimina de raiz una clase entera de fallos (links rotos, base de datos de
   imagenes, TTL, cache de URLs). Y hace que el resultado sea compartible y verificable por
   cualquiera que tenga el enlace, sin pedirle permiso a un servicio.
   Donde esta: el parametro `data` del API de imagen y de la herramienta MCP
   `create_qr_code`; el README documenta la garantia y el limite.

2. **Corregir el input en vez de rechazarlo, y decir en la respuesta que se ha cambiado.**
   Si `data` lleva caracteres que no valen o si se pide un diseno imposible (por ejemplo el
   corazon exige `ecl=H`), el servicio lo corrige y lo anuncia en la cabecera
   `x-ep-qr-notes`. El cliente tiene la verdad de lo que ocurrio sin tener que leer logs.
   Por que es buena: un generador que rechaza entradas imprecisas obliga al agente a un ciclo de
   ensayo y error (mas latencia, mas tokens, mas llamadas). Un generador que corrige y documenta
   la correccion deja que el agente sepa "lo que pediste no era posible, lo he cambiado asi" sin
   adivinar. Ademas la cabecera es un canal de diagnostico barato y estandar que no ensucia el
   cuerpo de la respuesta.
   Donde esta: el endpoint de imagen (cabecera `x-ep-qr-notes`) y la herramienta MCP
   `create_qr_code`, que devuelve la misma informacion.

3. **El mismo servicio, dos puertas: imagen directa y herramienta MCP, con el mismo contrato.**
   Los parametros de `create_qr_code` son exactamente los del API de imagen; la respuesta MCP
   devuelve enlaces al PNG, al SVG, una descarga y una vista previa, en vez de bytes.
   Por que es buena: una unica fuente de verdad para el comportamiento (el generador), con dos
   formas de consumirlo segun quien pregunte. Un humano pega un `<img>`; un agente pide una
   herramienta y recibe enlaces que puede meter en su respuesta. Y el modo "sin autenticacion" mas
   "Streamable HTTP" hace que funcione en Claude Code, ChatGPT developer mode, Cursor y VS Code
   sin configuracion previa.
   Donde esta: `server.json` (descriptor MCP), el endpoint `https://mcp.event.pics/qr` y la
   seccion "The MCP server" del README; los ejemplos de cliente estan en `examples/mcp.json`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/llm_gateway.rs`.**
  La idea "el mismo comportamiento, dos puertas" es exactamente lo que hace falta en el gateway:
  hoy `chat_completions` sirve el camino directo y `chat_completions_con_traza` el
  instrumentado; una variante "enlazable" permitiria que el cockpit mostrara una URL directa a un
  recurso generado (una imagen, un informe, un diagrama) sin pasar por el transporte MCP.
  Concreto: una funcion de la familia de `gemini_route()` que, dado un artefacto generado,
  devuelva una URL estable y cacheable en lugar de bytes sueltos.
  Ganancia: menos trafico MCP, respuestas del agente que apuntan a recursos persistentes y
  compartibles, y menos coste de tokens al no reenviar payloads.
- **Punto de integracion secundario: `rust-core/src/cockpit_server.rs`.**
  La regla "el parametro obligatorio es uno solo; todo lo demas se ajusta con valores por defecto
  razonables, y lo que se cambio se avisa" es una politica de API util para el cockpit: los
  endpoints `/api/*` del servidor nativo podrian aceptar parametros tolerantemente y
  responder con una cabecera de avisos (`X-MD-Notes`) en lugar de un 400. Ganancia: menos
  friccion con los agentes que llaman al cockpit.
- **Tercero: `rust-core/src/mcp_ext.rs` (herramientas).**
  El patron "una sola herramienta, pocos parametros, respuesta con enlaces" es lo que un agente
  necesita para cerrar una tarea sin ambiguedad: generar un recurso y devolver como usarlo.
  Ganancia: herramientas MCP de MegaDaemon con salidas enlazables y no solo texto.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `server.json` (`name, version, remotes`) -> `rust-core/src/mcp_ext.rs`
- `examples/mcp.json` (`mcpServers`) -> `rust-core/src/mcp_server.rs`
- `examples/curl.sh` (`data, design, fg, dots, eyes, bg, margin`) -> `rust-core/src/llm_gateway.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/mcp_ext.rs`, `rust-core/src/mcp_server.rs`, `rust-core/src/llm_gateway.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Dependencia de tercero:** el API es gratuito pero **alojado** y con limite de peticiones por
  minuto e IP para las imagenes no cacheadas. Si MegaDaemon lo usara como proveedor, tendria una
  dependencia externa con SLA desconocido. La licencia de los datos generados (contenido de
  terceros codificado en una imagen) es responsabilidad de quien lo usa.
- **Privacidad:** el README afirma que las cadenas de consulta no se registran, pero es una
  declaracion del proveedor, no una verificacion nuestra: NO VERIFICADO. En cualquier caso, la
  propia documentacion desaconseja meter datos confidenciales (contrasenas de wifi) en el
  `data` porque viajan en la URL.
- **Madurez:** 0 estrellas, repo creado el 2026-12-03 (el mismo dia de esta campana). La API
  lleva dias viva; el contrato puede cambiar sin aviso.
- **Limites del analisis:** se leyeron el README completo y el arbol (6 ficheros). No se leyeron
  `server.json`, `openapi.json` ni los ficheros de `examples/`, ni se hizo ninguna
  peticion al servicio para verificar el comportamiento real de los parametros ni de la cabecera
  `x-ep-qr-notes`.
