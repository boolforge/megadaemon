# RokhenDEV/auklab

- URL: https://github.com/RokhenDEV/auklab
- License: MIT | Language: HTML | Stars: 0 | Last push: 2026-12-03
- Size: 4 files (árbol HEAD)

## Que es
AukLab es una biblioteca visual de 191 *scripts* (prompts) listos para copiar y pegar en cualquier IA -- ChatGPT, Claude, Gemini, generadores de imágenes -- con estetica retro de terminal hacker.
Cada script es una técnica de ingeniería de prompt pensada para obtener respuestas, informes, datos e imágenes más claros y precisos.
Los scripts son editables: contienen marcadores entre corchetes (`[TEMA]`, `[IDIOMA]`, `[PUBLICO-ALVO]`) que el usuario sustituye por sus datos.
Va dirigido a usuarios finales que quieren un catálogo navegable de técnicas de prompt sin pagar ni instalar nada.

## Stack
- **HTML/CSS/JS en un único fichero** (`index.html`): sin dependencias, sin build, sin instalación.
- Assets: solo `assets/banner.png` para el README.
- Sin framework, sin backend, sin telemetria.
- Visual CRT/terminal con scanlines, glitch y brillo neon; layout responsivo (móvil y escritorio).
- Filtro por categoría con un clic, boton "copiar script" por tarjeta, y scripts de categoría "Sistema" distinguidos para las instrucciones personalizadas de la IA.

## Arquitectura
Proyecto de un solo fichero, con tres capas embebidas en `index.html`:
- **Datos** -- un catálogo de 191 scripts agrupados en 48 categorías, almacenado como estructura de datos JS (array de objetos por script: título, categoría, cuerpo del prompt).
- **Presentacion** -- render de tarjetas en una cuadricula, con filtro por categoría y boton de copiado por tarjeta.
- **Interaccion** -- manejadores de evento para el filtro y el copiado (Clipboard API) y los campos editables con marcadores entre corchetes.
El árbol Git completo es: `index.html`, `assets/banner.png`, `LICENSE`, `README.md`. No hay código compilable ni tests: todo vive dentro del HTML.

## Las tres mejores ideas
1. **Marcadores de plantilla dentro del propio prompt, con la distincion explícita "chat" vs. "instrucciones del sistema".** Los scripts no son texto fijo: llevan campos `[TEMA]`, `[IDIOMA]`, `[PUBLICO-ALVO]` que el usuario sustituye, y la biblioteca marca que scripts van al chat y cuales van a las instrucciones personalizadas de la IA. *Por que es buena:* separa el *molde* (la técnica, que es lo reutilizable) del *relleno* (los datos del usuario), y evita el error clasico de pegar en el chat un prompt que debia ir en las instrucciones del sistema. *Donde esta:* el catálogo embebido y las etiquetas de categoría en `index.html` (secciones "Sistema" y "Chat" del filtrado).
2. **Catálogo grande y navegable con taxonomía de 48 categorías y filtro instantaneo.** 191 scripts no son utilizables sin clasificacion; el filtro de un clic es lo que convierte la biblioteca en herramienta en vez de en documento. *Por que es buena:* es la minima friccion posible para un usuario no técnico, y la taxonomía (Sistema, Respuestas, Imágenes, Reportes, Datos, Estudios, Código, Escrita, Marketing, Juridico, RRHH, Finanzas...) es en si misma un activo: es un mapa del espacio de técnicas de prompt. *Donde esta:* la estructura de categorías y la lógica de filtrado en `index.html`.
3. **Cero friccion de despliegue: un único HTML sin dependencias ni instalación.** Se abre con doble clic, funciona offline, no hay build ni registro ni servidor. *Por que es buena:* para contenido que es, en esencia, texto, cualquier cadena de herramientas (npm, bundler, CI) es coste puro. *Donde esta:* la decisión de repo entero (`index.html` + `assets/` + `LICENSE` + `README.md`).

## Qué podría tomar MegaDaemon
- **`rust-core/src/skills.rs`**: MegaDaemon ya gestiona skills. La idea a importar es la **convencion de plantilla con marcadores entre corchetes** (`[TEMA]`, `[IDIOMA]`) más la **etiqueta de destino** (chat vs. instrucciones del sistema / agente vs. usuario). Concreto: en `skills.rs`, cada skill podría declarar `scope: system|chat|agent` y `params: [...]`, y el motor de `agent_loop.rs` rellenaria los parámetros al construir el prompt en lugar de concatenar cadenas a mano. Ganancia: prompts parametrizables sin concatenacion fragil, y un único sitio donde se decide que texto va a las instrucciones del sistema y que va al mensaje del usuario.
- **`rust-core/src/agent_mejora.rs`**: el catálogo con 48 técnicas distintas es material de evaluación: el motor de auto-mejora podría medir, sobre un corpus, que técnica de prompt produce mejores resultados y promoverla.
- **`rust-core/src/catalogo_vivo.rs` / `rust-core/src/webui.rs`**: si MegaDaemon mantiene un "catálogo vivo" de capacidades, la idea del filtrado por taxonomía con un clic puede volverse la forma de navegar ese catálogo desde la Web UI.

**Puerto directo:**

- `index.html` (`render`) -> `rust-core/src/skills.rs`.
- `index.html` (`cats`) -> `rust-core/src/agent_mejora.rs`.
- `index.html` (`DATA`) -> `rust-core/src/catalogo_vivo.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **El valor real esta en el contenido, no en el código**: las 191 técnicas de prompt son texto; copiar el fichero HTML es copiar contenido, no arquitectura. La idea reutilizable es el esquema de plantilla, no el catálogo.
- **Calidad no verificable**: no hay tests ni CI; los prompts no estan evaluados por su tasa de éxito, solo por su redacción. No hay garantia de que la técnica funciona como se afirma.
- **Riesgo de contenido genérico**: las técnicas de prompt son materia de modelo, no de software; el riesgo real es duplicar lo que ya hace cualquier modelo con "escribe como un experto".
- **El propio README lo admite**: "los scripts son técnicas de ingeniería de prompt, no garantias; no eliminan límites de seguridad ni aseguran exactitud al 100%". No debe documentarse como un mecanismo de fiabilidad.
