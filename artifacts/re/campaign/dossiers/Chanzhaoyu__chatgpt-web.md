# Chanzhaoyu/chatgpt-web

- URL: https://github.com/Chanzhaoyu/chatgpt-web
- License: MIT | Language: Vue | Stars: 31284 | Last push: 2024-08-16
- Size: 157 files

## Que es

Demo web de ChatGPT autocontenido: un backend Express que hace de proxy hacia la API de ChatGPT (ruta oficial ChatGPTAPI o ruta no-oficial ChatGPTUnofficialProxyAPI con accessToken) y un frontend Vue 3 que replica la interfaz de chat. Es el proyecto de referencia del ecosistema "ChatGPT Web" y su valor es doble: es uno de los proxies de chat mas clonados del mundo, y su README es un manual unusually honesto de los riesgos del modo accessToken (exposicion del token a proxies de terceros). El repositorio esta congelado desde agosto de 2024: el valor esta en el patron, no en el codigo vivo.

## Stack

Vue 3 + TypeScript + Vite en src/; backend Node/Express + TypeScript compilado con tsup en service/; pnpm con dos lockfiles (pnpm-lock.yaml raiz y service/pnpm-lock.yaml); PostCSS; ESLint + Prettier + Husky + commitlint (.husky/commit-msg, .husky/pre-commit, .commitlintrc.json); Docker (Dockerfile, docker-compose/docker-compose.yml + nginx) y Kubernetes (kubernetes/deploy.yaml, kubernetes/ingress.yaml); CI en .github/workflows/ci.yml y build_docker.yml. Variables de entorno clave: AUTH_SECRET_KEY, OPENAI_API_KEY, CHATGPT_ACCESS_TOKEN, CHATGPT_UNOFFICIAL_PROXY.

## Arquitectura

Dos procesos separados por directorio:

- service/src/index.ts - arranque del servidor Express y montaje de rutas.
- service/src/middleware/auth.ts - middleware de autenticacion con AUTH_SECRET_KEY (protege el despliegue publico).
- service/src/middleware/limiter.ts - limitador de peticiones (anti-abuso del proxy).
- service/src/chatgpt/index.ts - la logica de proxy hacia ChatGPT: elige entre API oficial y proxy no oficial, traduce peticiones y reenvia el streaming SSE.
- service/src/chatgpt/types.ts - tipos de la conversacion (request/response del proxy).
- service/src/utils/is.ts - predicados de tipo/forma para validar el payload antes de reenviarlo.
- src/api/index.ts - cliente HTTP del frontend hacia service/.
- src/views/chat/hooks/useScroll.ts - el hook mas denso del front: gestiona el auto-scroll del chat durante el streaming.
- docker-compose/nginx/nginx.conf - terminacion TLS y rate-limit en el borde.

Comunicacion: el navegador llama a service/ via src/api/index.ts; service/ reenvia a ChatGPT y devuelve SSE; el middleware de auth y el limiter se ejecutan antes de tocar la red externa.

## Las tres mejores ideas

1. **Un solo gateway con varias rutas y degradacion explicita.** La idea no es el proxy: es que la misma UI abstrae el "proveedor" y permite caer a una ruta menos buena sin tocar el frontend. Esta en service/src/chatgpt/index.ts (la seleccion de ruta) con los tipos en service/src/chatgpt/types.ts. Es la misma abstraccion que necesita un router de proveedores en MegaDaemon.
2. **Streaming re-emitido como SSE en vez de bufferizar la respuesta.** El proxy nunca espera a tener la respuesta completa para reenviar tokens: el chat se siente nativo aunque el origen no lo sea. Vive en la ruta de proxy de service/src/chatgpt/index.ts y en el consumo del evento en src/api/index.ts.
3. **Autenticacion de borde con secreto de entorno, no con cuentas.** service/src/middleware/auth.ts protege el despliegue publico con AUTH_SECRET_KEY, y el README avisa explicitamente de que sin el cualquiera puede consumir tu cuota. Es un gate minimo pero correcto, y el recordatorio de "cambia el secreto antes de publicar" aparece en la propia documentacion, no escondido.

## Qué podría tomar MegaDaemon

Dos puntos concretos:

- rust-core/src/llm_gateway.rs + rust-core/src/providers.rs: adoptar el patron de "una ruta de gateway, varios proveedores, eleccion por configuracion y degradacion explicita", con la traduccion de payload aislada en un modulo por familia de protocolo (aqui service/src/chatgpt/types.ts es el analogo de model_catalog.rs + provider_catalog.rs).
- rust-core/src/api_registry.rs: el par middleware/auth.ts + middleware/limiter.ts es exactamente el sitio donde encajar un auth gate por clave de gateway y un limitador por clave, sin tocar los providers.

Ganancia: que llm_gateway pueda enrutar por proveedor con degradacion explicita (y no reventar) cuando el proveedor principal falla, y que cada cliente que se conecte al servidor use una clave local emitida por el propio daemon en lugar de credenciales de proveedor en el cliente.

**Puerto directo:**
- `service/src/chatgpt/index.ts` -> `rust-core/src/llm_gateway.rs`
- `service/src/chatgpt/types.ts` -> `rust-core/src/llm_gateway.rs`
- `src/api/index.ts` -> `rust-core/src/api_registry.rs`
- `service/src/middleware/auth.ts` -> `rust-core/src/api_registry.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **No se puede copiar el proxy de accessToken**: expone el token del usuario a un proxy de terceros (por defecto ai.fakeopen.com). MegaDaemon debe implementar OAuth propio, nunca depender de un proxy reverso.
- **Riesgo tecnico y de seguridad**: el patron de permitir proxy/url con allowPrivate es una superficie SSRF clasica (bypass de allowlist por DNS). Si se replica, hay que hacer resolucion y validacion en el mismo sitio y sin redirect, userinfo ni puertos no estandar.
- **Codigo muerto**: sin push desde 2024-08, sin CI verde reciente, dependencia de gpt-3.5-turbo-0301 retirada por OpenAI. La idea si se puede reusar; el fichero no.
