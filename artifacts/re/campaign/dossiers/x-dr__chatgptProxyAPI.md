# x-dr/chatgptProxyAPI

- URL: https://github.com/x-dr/chatgptProxyAPI
- License: MIT | Language: JavaScript (Workers) / HTML | Stars: 3027 | Last push: 2025-06-24 (repositorio **archivado**)
- Size: 37 files (blobs del árbol)

## Que es
Un proxy que reescribe el destino de las peticiones HTTP para que el tráfico hacia la API de OpenAI salga por un nodo perimetral distinto, resolviendo el caso "en mi red no llega api.openai.com". Se despliega en Cloudflare (Worker o Pages) y se usa cambiando la base URL en el cliente: el resto del cliente no se toca. Tiene 3.000 estrellas y 650 forks porque resolver ese bloqueo con veinte líneas tuvo muchísima demanda. El autor lo archivó en 2025.

## Stack
JavaScript plano sobre el runtime de Cloudflare Workers (sin build, sin bundler, sin dependencias). HTML/CSS estático para la landing y un `check.sh` de comprobación. Alternativa con Docker (`gindex/openaiproxy`), que el propio README desaconseja porque no soporta SSE. Despliegue "copiar y pegar": el usuario crea un Worker, pega el contenido de `cf_worker.js` y le ata un dominio.

## Arquitectura
Dos variantes, misma idea:
- **Worker**: `cf_worker.js` — `addEventListener('fetch')` delega en `handleRequest(request)`; la función toma la URL de entrada, cambia `url.host` por el host de destino (constante `TELEGRAPH_URL`), reconstruye una `Request` (`modifiedRequest`) con las mismas cabeceras, método y cuerpo, hace `fetch` y devuelve una `Response` (`modifiedResponse`) construida sobre el cuerpo original para no perder el streaming.
- **Pages**: `functions/v1/[[path]].js` — la variante *catch-all* con `onRequest(context)`, que reescribe `url.pathname + url.search` contra un destino fijo y sirve tanto `/v1/chat/completions` como los endpoints de facturación (`/v1/dashboard/billing/subscription`, `/usage`).
No hay estado, ni base de datos, ni usuarios, ni cuentas: es una función sin memoria. El repo conserva también `cf_worker_old.js` como variante anterior.

## Las tres mejores ideas
1. **Reescritura del destino conservando el flujo byte a byte.** El proxy no parsea ni reconstruye el JSON: cambia el host, reenvía el mismo `body` y devuelve `response.body` sin tocarlo. Eso es lo que permite que el streaming (SSE) sobreviva a un intermediario que no entiende el protocolo. Dónde vive: `cf_worker.js` (`handleRequest`, `modifiedRequest`, `modifiedResponse`).
2. **Un único *catch-all* de ruta en vez de una tabla de endpoints.** `functions/v1/[[path]].js` no enumera rutas: reconstruye `pathname + search` contra el destino. Una función, infinitos endpoints. Dónde vive: `functions/v1/[[path]].js` (`onRequest`).
3. **CORS reflejado en vez de CORS configurado.** El `Access-Control-Allow-Origin` de la respuesta copia el `Origin` de la petición (o `*` si no llega), de modo que el mismo proxy sirve a navegador, CLI de Python y SDK de Node sin configuración adicional. Dónde vive: `cf_worker.js` (`headers_Origin`, `modifiedResponse.headers.set`).

## Qué podría tomar MegaDaemon
- **El *catch-all* por prefijo en el enrutado interno del gateway.** `rust-core/src/llm_gateway.rs` ya tiene `gemini_route(path)`, `normalizar_ruta_gemini` y `es_envoltorio_v1internal`: existe un router por prefijo, pero la lección de este repo es que **una regla de prefijo basta** y hay que evitar enumerar rutas. Concreto: `rust-core/src/llm_gateway.rs` (routing), y `rust-core/src/mcp_server.rs` si alguna ruta MCP se expone de la misma forma.
- **Stream-first: reenviar `body` sin reinterpretarlo.** Si el gateway de MegaDaemon hace de relay (hacia un proveedor remoto o hacia otro nodo del enjambre), la regla que se copia es "nunca deserialices para reenviar": reenvía el flujo y sólo intercepta cabeceras. Concreto: `rust-core/src/llm_gateway.rs` (`chat_completions_con_traza` ya existe para trazar sin romper el camino caliente).
- **CORS reflejado, con caution.** Es una decisión de borde (edge) con implicaciones de seguridad; en un daemon local no aporta y sí resta (permite que cualquier origen web hable con tu localhost). Concreto: sólo si MegaDaemon exponiese su cockpit en red, y entonces con lista blanca explícita.


**Puerto directo:** `functions/v1/[[path]].js` (`onRequest`) -> `rust-core/src/llm_gateway.rs` (regla catch-all de prefijo: una sola función sirve todas las rutas del proveedor).

**Puerto directo:** `cf_worker.js` (`handleRequest`) -> `rust-core/src/antigravity_endpoint.rs` (reescritura del destino conservando cabeceras, método y cuerpo intactos).

**Puerto directo:** `cf_worker.js` (`modifiedResponse`) -> `rust-core/src/cockpit_server.rs` (CORS reflejado desde la petición en el servidor de la UI).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). El repositorio está **archivado** desde 2025-06-24: el valor es conceptual, no operativo.
- **Riesgo de credenciales (el más importante).** Este modelo significa que la clave del usuario viaja al nodo de un tercero; si además se usa el proxy de otra persona, la clave ajena queda expuesta. El README lo insinúa, pero el riesgo es real. **MegaDaemon no debe copiar este patrón**: su gateway es local, con cuentas y trazabilidad propias, y el proyecto ya tiene una directriz de "honestidad del gateway". Documentar la idea, no el atajo.
- **Emergencia / ToS**: el propósito declarado es sortear bloqueos de red. Usar una idea de enrutado para evasión de controles de proveedor es exactamente el tipo de cosa que un gate de honestidad debería marcar.
- **Calidad de código**: cero tests, cero CI, cero tipos, un fichero de 25 líneas pegado a mano y una copia `_old` conservada en el repo. Como patrón de robustez no aporta nada; sólo como patrón de minimalidad.
