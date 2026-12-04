# syrymuly/chatgpt-rust-client

- URL: https://github.com/syrymuly/chatgpt-rust-client
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-11-28
- Size: 26 files

Celuris: app de chat nativa de macOS para tu plan de ChatGPT, escrita en Rust con GPUI. Abre en menos de medio segundo y usa unos 65 MB de memoria al arrancar.

## Que es

El punto de partida es una critica concreta: la app de escritorio de ChatGPT se habia convertido en un bulto de Electron de 1,9 GB que mezcla Chat, Work y Codex, y eso se nota en un Mac de 8 GB. Celuris hace una sola cosa, chatear, dibujada de forma nativa sobre la GPU con GPUI y GPUI Kit. Se inicia sesion con el acceso oficial por uso de plan para aplicaciones de codigo abierto, sin clave de API.

## Stack

- Rust con gpui-kit y gpui-pre (con gpui-pre-platform), taffy para el maquetado, rustybuzz y ttf-parser para el texto, smol como runtime asincrono, ureq para la red, rsa, security-framework (Keychain), sha2, base64, chrono, dirs, serde y url.
- Estructura minima: src/ con 12 ficheros (api.rs, auth.rs, store.rs, lib.rs, main.rs y ui/ con app.rs y demas), assets/ con el tema y los iconos, scripts/bundle.sh para generar la app y el DMG.
- MIT. macOS 12 o posterior, Apple silicon o Intel, y un plan ChatGPT Plus o Pro.

## Arquitectura

**src/auth.rs** implementa el acceso: **registro dinamico de cliente OAuth con PKCE sobre redireccion a loopback**, validacion del id_token con RS256 contra el conjunto de claves JWKS publicado, refresco, revocacion y almacenamiento en el llavero de macOS. Los ambitos cubren el uso del plan y el acceso a la API, y hay ambitos separados para cada cosa.

**src/api.rs** habla la API de respuestas con streaming SSE y la lista de modelos, autenticada con el token de acceso del plan. El tipo de error distingue los casos: hay metodos que dicen si el error es de limite de uso, si es de autenticacion, y si es reintentable (los 503, los fallos de red y el mensaje de reintentar mas tarde). Los adjuntos se envian como imagen o como fichero segun su tipo.

**src/store.rs** guarda el historial local y los ajustes en ficheros JSON dentro del directorio de datos: un JSON por chat, los adjuntos **direccionados por contenido** (con la sha256 como nombre) y los ajustes aparte. Los identificadores de chat son **UUIDv7, de modo que ordenan por fecha de creacion**. El titulo tiene un maximo de caracteres, un chat no se guarda hasta que se guarda explicitamente, y los chats ilegibles o corruptos se gestionan sin romper el listado.

**src/ui/app.rs** define la vista raiz: posee la cuenta, los datos locales y todos los flujos que hablan con la red, con el chat mas reciente primero, el chat no escrito en disco hasta su primer mensaje, el modelo en carga y las instrucciones personalizadas guardadas cuando el usuario deja de escribir.

El README es explicito sobre lo que **no** hace: el acceso por plan de OpenAI es una vista previa que da acceso al modelo y nada mas, asi que no hay sincronizacion del historial de chatgpt.com, ni memoria, ni Projects, ni GPTs propios, ni generacion de imagen, ni voz. Celuris mantiene su propio historial. Tambien explica que las peticiones cuentan contra el uso de ChatGPT Work y Codex, no contra los mensajes normales.

## Las tres mejores ideas

1. **Clasificacion de errores como metodos del tipo de error, no como cadenas comparadas.** La idea: el tipo de error de la API expone funciones que dicen si es un limite de uso, si es de autenticacion y si es reintentable (con los 503, los fallos de red y el mensaje de reintentar dentro del caso reintentable). Por que es buena: la **politica de reintento se decide en un unico sitio y en terminos del error, no del codigo de llamada**, y el estado del fallo (un 503 y un error de red) se clasifica una sola vez. Para MegaDaemon, rust-core/src/provider_retry.rs y llm_gateway.rs deberian clasificar el fallo (limite de cuota, autenticacion, reintentable, permanente) como metodos del tipo de error, y que la politica de reintento y de fallback se apoye en esa clasificacion en vez de en codigos HTTP dispersos. Es el punto donde el motor de delegacion (delegate.rs) decide si reintenta o cambia de agente. Donde esta: src/api.rs (el tipo de error y sus metodos de clasificacion).

2. **Adjuntos direccionados por contenido y identificadores que ordenan por fecha.** La idea: los adjuntos se guardan con la sha256 como nombre (mismo contenido, mismo fichero, sin duplicados), y los chats se identifican con UUIDv7, que ordena por tiempo de creacion. Por que es buena: el direccionamiento por contenido deduplica gratis y hace la cache trivial; y el identificador ordenable evita tener que consultar la fecha para ordenar, que es un indice inutil en un almacen de ficheros. Es exactamente lo que necesita rust-core/src/state_dir.rs y recordings.rs de MegaDaemon, donde las capturas y los adjuntos se acumulan en un movil. Donde esta: src/store.rs (el layout con el directorio de adjuntos por hash, la generacion de ids y el limite del titulo).

3. **La app dice lo que no sabe hacer, en el README y en la interfaz.** La idea: el README tiene una seccion explicita de lo que no hace y por que (el acceso por plan no da historial, memoria, Projects, GPTs, imagen ni voz), y la interfaz muestra el estado real del acceso (si la sesion existe pero sin uso de plan, sigue mostrando la pantalla de acceso con un aviso). Por que es buena: la mayoria de los fallos de reputacion de estas apps vienen de prometer de mas; el criterio de estado honesto (un estado con el uso de plan desactivado sigue mostrando el aviso) es lo que hace que el usuario entienda por que algo no funciona. Para la Web UI de MegaDaemon (webui.rs) y para los avisos de alerts.rs, es un criterio de diseno: el estado parcial se muestra, no se disimula. Donde esta: src/ui/app.rs (el estado de la cuenta con su aviso) y el apartado de limites del README.

## Qué podría tomar MegaDaemon

- La **clasificacion de errores como metodos** es la idea de mayor rendimiento inmediato: rust-core/src/provider_retry.rs deberia clasificar el fallo (limite de cuota, autenticacion, reintentable, permanente) en el tipo de error, y que la politica de reintento y de fallback se apoye en esa clasificacion en vez de en codigos HTTP dispersos. Es el punto donde el motor de delegacion (delegate.rs) decide si reintenta o cambia de agente.
- El **direccionamiento por contenido de los adjuntos** encaja con rust-core/src/state_dir.rs, recordings.rs y con las capturas de pantalla del movil: la sha256 como nombre deduplica y hace la cache trivial, y en un dispositivo con poco espacio eso es la diferencia entre funcionar y no.
- Los **UUIDv7 para ordenar por fecha** son un detalle pequeno pero util: acp_sesion_store.rs y board.rs guardando identificadores ordenables evita el indice de orden por fecha y simplifica las paginaciones.

- **Puerto directo:** `src/api.rs` (`is_usage_limit`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `src/store.rs` (`Store`) -> `rust-core/src/store_manager.rs`.
- **Puerto directo:** `src/auth.rs` (`AUTHORIZE_URL`) -> `rust-core/src/api_registry.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de escritorio macOS con GPUI**: nada de la interfaz es portable. Lo transferible son los tres patrones (clasificacion de errores, direccionamiento por contenido, honestidad de estado).
- **Usa el acceso oficial por plan de OpenAI para aplicaciones de codigo abierto**: es una via creada para software libre, y el propio README advierte que es una vista previa con alcance limitado. Es un area que cambia por decision del proveedor; para MegaDaemon, con rust-core/src/antigravity_endpoint.rs, la leccion es el patron (registro dinamico de cliente OAuth con PKCE, validacion RS256 contra JWKS, refresco, revocacion, llavero), no la dependencia de un servicio concreto.
- **No notarizada**: el primer arranque hay que autorizarlo a mano, lo que es friccion para el usuario. En un daemon que se distribuye por canales propios (self_update.rs, repo_updates.rs), la firma y la verificacion son obligatorias y ya estan resueltas alli.
- **Madurez**: 2 estrellas y 26 ficheros. Producto minimo y muy legible, lo cual hace que las ideas se puedan leer enteras.
