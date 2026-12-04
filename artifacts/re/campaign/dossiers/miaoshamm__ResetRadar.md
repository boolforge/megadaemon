# miaoshamm/ResetRadar

- URL: https://github.com/miaoshamm/ResetRadar
- License: unknown | Language: TypeScript | Stars: 0 | Last push: 2026-12-03
- Size: 26 files

## Que es
Un sitio (React + Vite) que sigue cuándo se reinician las cuotas de suscripción de ChatGPT (Codex), Claude y Gemini (Antigravity). Muestra, para las próximas 24 horas, la probabilidad de reset de cada proveedor, con el razonamiento a la vista; agrega el feed oficial de las cuentas y de figuras clave (Sam Altman, Demis Hassabis, Sundar Pichai, Tibo, Varun Mohan, Boris Cherny); mantiene un calendario de los resets reales de los últimos dos meses; y permite copiar un resumen de un clic para compartirlo.

## Stack
React + TypeScript + Vite (`src/App.tsx`, `src/main.tsx`, `vite.config.ts`). Datos **JSON estáticos versionados** en `src/data/`: `status.json`, `history.json`, `posts.json`, `people.json`. Un script Python (`scripts/seed_data.py`) genera/actualiza esos JSON. Sin backend: es un sitio estático.

## Arquitectura
- `src/App.tsx` — componente principal; toda la lógica de presentación y de probabilidad vive ahí.
- `src/data/status.json` — el estado actual: probabilidad de reset por proveedor.
- `src/data/history.json` — el histórico de resets reales (alimenta el calendario).
- `src/data/posts.json` + `src/data/people.json` — el feed oficial agregado y el catálogo de cuentas clave.
- `scripts/seed_data.py` — el scraper/semi-automático que rellena los datos; es lo único "vivo" del repo.
- Despliegue en `resetradar.aikio.blog`; tema claro/oscuro; `public/logo.png`.

## Las tres mejores ideas
1. **Separar el dato del render y versionar el dato en JSON** (`src/data/*.json` + `src/App.tsx`). La página es una proyección pura de ficheros de datos; no hay API, ni base de datos, ni lógica de servidor. *Por qué es buena*: permite regenerar los datos cada hora sin tocar la aplicación, y hace que cada snapshot de la historia sea auditable (cada commit es un estado). *Dónde*: `src/data/` y `scripts/seed_data.py`.
2. **La probabilidad se publica junto con su justificación y su estado de verificación** ("待核验" / pendiente de verificar marca explícita). El dato no se presenta como hecho sino como estimación con base probatoria y con un flag de incertidumbre. *Por qué es buena*: es el patrón correcto para cualquier dato no verificable — la UI obliga a que el razonamiento viaje con el número. *Dónde*: la estructura de `src/data/status.json` y su render en `src/App.tsx`.
3. **El calendario histórico como数据集 de entrenamiento del propio sistema**: los resets reales de dos meses sirven para calibrar la probabilidad y para mostrar el ritmo de cada proveedor. *Por qué es buena*: convierte la.Display en un producto auto-calibrado: la estimación se alimenta de su propio histórico. *Dónde*: `src/data/history.json` y la vista de calendario de `src/App.tsx`.

## Qué podría tomar MegaDaemon
- **Motor de auto-mejora / gates**: el patrón "estimación + base probatoria + estado de verificación explícito" es transferible al gate de calidad de MegaDaemon: cada regla del gate debería poder explicar *por qué* triggered y declarar su confianza, en vez de ser un booleano. Punto de integración: el módulo de gates de `rust-core/src/`, en la estructura de decisión.
- **Proyección de estado versionado**: MegaDaemon podría escribir sus métricas de calidad en un fichero JSON versionado por commit, letting the UI ser una proyección pura. Eso desacopla la Web UI del daemon: la UI lee snapshots, el daemon escribe.
- **Ciclo de actualización horaria**: un job de recolección de cuota (ya existe en varios repos de esta tanda: `x0c/subswap`, `hollmmes/...`) puede alimentar un cuadro de mando de "quota restante" en la UI web de MegaDaemon.

## Riesgos
- **Licencia unknown**: la API reporta `spdx_id: null` y `NOASSERTION`. **No se debe copiar código de este repo** hasta clarify la licencia. Se documentan ideas.
- **Datos no verificables**: la "probabilidad de reset" es una estimación comunitaria. La UI lo dice, pero cualquier reutilización en MegaDaemon debe heredar esa Honestidad explícita o corre el riesgo de presentar ruido como señal.
- **Riesgo de ToS**: el repoMonitoriza cuentas oficiales; automatizarlo en un producto puede violar los términos de las plataformas. El mismo riesgo aplica a `x0c/subswap` y `codex-turnrail`.
- **Escala mínima**: 26 ficheros, sin tests, sin CI visible. Sirve como referencia de UX/estructura de datos, no como componente.
