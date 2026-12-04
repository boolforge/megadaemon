# ourongxing/chatgpt-vercel

- URL: https://github.com/ourongxing/chatgpt-vercel
- License: MIT | Language: TypeScript | Stars: 3201 | Last push: 2024-10-16
- Size: 72 files

## Que es

El clon de ChatGPT desplegado en Vercel que mas estrellas tiene de la tanda (3201). Nacio de chatgpt-demo (ddiu8081) y su version actual usa Solid-Start sin SSR. Es un cliente web de ChatGPT con muchas conversaciones, presets de prompts, PWA, exportacion/importacion, consulta de saldo y empuje a WeChat. El valor de este repo para la campana **no es su codigo (es de 2023, sin SSR, con la API antigua) sino sus ideas de interaccion**, que son unusually buenas: el contexto efectivo, el bloqueo de mensajes, la paleta difusa y el contador de tokens en vivo.

## Stack

- **TypeScript** (25 .ts, 17 .tsx) con Solid-Start, Vite, y el codebase es pequeno: 72 ficheros en total.
- **Server**: server/api/ai.post.ts (la unica ruta de API), server/utils.ts, shared/env.ts, shared/types.ts.
- **Estado**: src/store.ts con nanostores.
- **Tokenizacion PROPIA en un Web Worker**: src/utils/tokens/{bpe-regex,bpe-vocab,encodings,index,tokenizer}.ts y src/workers/tokens.worker.ts. Tambien src/workers/markdown.worker.ts (render de markdown fuera del hilo principal).
- **Markdown**: src/markdown-it/index.ts con preWrapper.ts (resaltado de bloques de codigo).
- **Despliegue**: Vercel, Netlify, Cloudflare Workers, Railway.

## Arquitectura

- server/api/ai.post.ts   el proxy a OpenAI (streaming SSE)
- shared/env.ts, shared/types.ts
- src/store.ts            estado global (nanostores)
- src/components/Chat/    InputBox, MessageAction, MessageContainer, MessageItem,
-                        SettingAction, SlashSelector, index
- src/components/Common.tsx, Header.tsx, PrefixTitle.tsx, ThemeToggle.tsx
- src/pages/index.tsx, src/pages/session/[id].tsx (una ruta por conversacion)
- src/hooks/index.ts, src/utils/{index,parse,storage}.ts
- src/utils/tokens/       tokenizador BPE propio
- src/workers/            tokens.worker.ts, markdown.worker.ts

## Las tres mejores ideas

### 1. El "contexto efectivo" y el bloqueo de mensajes: controlar QUE se envia, mensaje a mensaje

**La idea.** El repo define un concepto que llama "有效上下文" (contexto efectivo): **el contexto efectivo excluye los mensajes que contienen un error**. Y el "bloqueo de mensajes" (锁定对话) da al usuario un control directo: un mensaje bloqueado **no se borra** al limpiar la conversacion; con la "conversacion continua" desactivada, **siempre se envian los mensajes bloqueados** (lo que equivale a fijar un rol o un personaje); y con "registrar el contenido de la conversacion" desactivado, aun asi se registran los mensajes bloqueados, de modo que sobreviven a un refresco.

**Por que es buena.** Es un control de contexto a nivel de mensaje, independiente del mecanismo de compactacion, y con semantica clara para el usuario. Es una forma de "anclar" informacion sin tocar la politica de resumen. Y el caso del mensaje con error es el que mas importa: un error de la API no debe contaminar el historial que se reenvia.

**Donde esta.**
- src/store.ts (el estado: que mensajes estan bloqueados, que es el contexto efectivo)
- src/components/Chat/MessageItem.tsx (el clic en el avatar bloquea/desbloquea)
- src/pages/session/[id].tsx (la composicion del contexto efectivo al enviar)
- Documentado en detalle en el README, seccion "使用技巧"

### 2. La paleta con busqueda difusa (barra o slash) sobre prompts, conversaciones e historial

**La idea.** Con doble barra espaciadora o doble slash se abre un selector que busca de forma difusa en tres corpus a la vez: los presets de prompts, las conversaciones y el historial de mensajes. Los caracteres que coinciden se resaltan dentro del resultado. Se puede navegar con las flechas y se elige con Enter.

**Por que es buena.** Es una unica entrada para todo lo que se busca, y el fuzzy matching sobre el historial de mensajes es el detalle que la hace util: el usuario busca por "como se llamaba aquello" y encuentra el mensaje. Es el patron de las command palettes moderne (Wings lo tiene con el atajo ⌘K).

**Donde esta.**
- src/components/Chat/SlashSelector.tsx (el selector)
- src/components/Chat/InputBox.tsx (los atajos de doble barra y doble slash)
- src/components/Common.tsx (el resaltado de la coincidencia dentro del texto)
- prompts.md (el corpus de presets)

### 3. El contador de tokens en vivo, calculado con un tokenizador propio en un Web Worker

**La idea.** La UI muestra en tiempo real **cuanto consume la conversacion actual y cuanto lleva la respuesta**, y permite interrumpir. El calculo no usa un servicio externo: hay un tokenizador BPE implementado en el repo (bpe-regex.ts, bpe-vocab.ts, encodings.ts, tokenizer.ts) que corre en un Web Worker para no bloquear la interfaz.

**Por que es buena.** Convierte el coste en algo visible ANTES de que duela, y hacerlo en local evita enviar el texto a un servicio de conteo. Para un agente, ver el coste growing en tiempo real es la unica forma de aprender a ser eficiente. Y el patron de "trabajo pesado en un worker" es applicable a cualquier UI de MegaDaemon.

**Donde esta.**
- src/utils/tokens/ (bpe-regex.ts, bpe-vocab.ts, encodings.ts, index.ts, tokenizer.ts)
- src/workers/tokens.worker.ts
- src/components/Chat/InputBox.tsx (la visualizacion del contador)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/agent_loop.rs + rust-core/src/compaction_epoch.rs + web/cockpit_v2.html.**

1. **El contexto efectivo y el bloqueo de mensajes, en el historial del agente.** MegaDaemon tiene compaction_epoch.rs (marcar epocas, no borrar) y un historial en agent_loop.rs y board.rs. La idea de chatgpt-vercel es un control **anterior** a la compactacion: **el usuario marca mensajes que no se deben perder ni enviar**, y el motor los trata como anclas. Para MegaDaemon esto tiene un caso de uso muy concreto: cuando el agente se equivoca en una interpretacion y el jefe la corrige, ese par (pregunta + correccion) es exactamente lo que no debe desaparecer al compactar ni volver a fallar. El equivalente es una marca "anclaje" en el mensaje, que sobrevive a las epocas.
2. **Excluir del contexto los mensajes que contienen un error.** Esta es una regla pequena y de alto valor: un mensaje que contiene un error de proveedor (un 429, un stream cortado, un ERR_LLM_UNREACHABLE) **no debe reenviarse al proveedor como si fuera contexto valido**. Dado que el propio modulo agent_motor.rs ya distingue "respuesta real" de "fallo disfrazado de respuesta", aplicar esa misma distincion al construir el contexto evita que el daemon se contamine a si mismo con sus propios errores. Es, de hecho, una forma de **auto-higiene del prompt**.
3. **El contador de tokens visible en la UI, con interrupcion.** El cockpit web de MegaDaemon (web/cockpit_v2.html, cockpit_server.rs) podria mostrar el coste de la conversacion en curso y el de la respuesta, y ofrecer "interrumpir". MegaDaemon ya sabe contar tokens (token_count.rs existe en Fusebox, y quota_guard.rs mide el uso real). El valor esta en hacerlo **antes** de enviar: si la peticion va a costar mas que lo que queda, avisar.

**Extra reutilizable:** la paleta difusa (doble barra o doble slash) sobre prompts, conversaciones e historial es un patron de UI de bajo coste y alto uso, y las conversaciones ya tienen URL propia (src/pages/session/[id].tsx: una ruta por conversacion), lo que hace que el enlace sea compartible y que el estado se pueda guardar en la URL.

**Puerto directo:**

- `src/store.ts` (`store`) -> `rust-core/src/agent_loop.rs`.
- `src/utils/tokens/encodings.ts` (`encodings`) -> `rust-core/src/quota_guard.rs`.
- `src/components/Chat/InputBox.tsx` (`InputBox`) -> `rust-core/src/meta_agent.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Codigo de 2023-2024 y API antigua**: el repo usa la API de OpenAI previa a Responses y sin SSR; no compila ni funciona contra los proveedores actuales sin cambios. **No es una referencia de codigo**, es una referencia de ideas de interaccion.
- **Esquema pequeno (72 ficheros)**: no hay servidor, no hay base de datos, no hay agente. Todo lo interesante esta en la capa de interaccion; el resto del producto no existe.
- **Riesgo de tomar decisiones de producto, no de arquitectura**: el contexto efectivo y el bloqueo son buenas ideas de UX, pero su encaje en MegaDaemon (un daemon con tabletron, no un chat) hay que pensarlo: el equivalente es "anclar" findings en board.rs, no "bloquear un mensaje".
- **Sin push desde octubre de 2024**: el repo esta congelado en una era tecnologica anterior. Las ideas de interaccion siguen siendo validas; la implementacion, no.