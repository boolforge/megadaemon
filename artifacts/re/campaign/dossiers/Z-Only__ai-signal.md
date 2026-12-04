# Z-Only/ai-signal

- URL: https://github.com/Z-Only/ai-signal
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-26
- Size: 88 files

## Que es

Un lector de noticias de IA de fuentes oficiales, con Vue 3 en el front y un backend Rust. La idea que mas importa para esta campana no es el lector: es que **el nucleo de normalizacion y validacion es Rust puro y se compila a nativo Y a WebAssembly**, de modo que el mismo codigo se ejecuta en el servidor Axum y en el despliegue como ChatGPT Sites (que no es un proceso Axum). Y el gate de CI es **fail-closed con una cobertura minima del 95%**, tanto global como del codigo cambiado, con la regla de que los informes ausentes hacen fallar el gate.

## Stack

- **Rust**: crates/news-core (normalizacion RSS/HTML/JSON/MDX, validacion, clasificacion por tema, URLs canonicas y deduplicacion; compila a nativo y a wasm32), crates/news-server (Axum, Tokio, reqwest, SQLite, scheduler horario, ficheros estaticos).
- **Frontend**: Vue 3 + Vite + TypeScript + Bun, con composables (useNews, usePreferences, useReadingState, useTimeline) y core/ (filters, i18n, news, timeline, types).
- **ChatGPT Sites**: sites/ (un adaptador HTTP/D1 en TypeScript) que usa el mismo nucleo Rust compilado a WASM, con drizzle/ para las migraciones del esquema D1.
- **Toolchain fijado**: rust-toolchain.toml, Node 24 y Bun 1.4.2.
- **Verificacion**: scripts/check_coverage.py con su test (scripts/test_check_coverage.py), mas los comandos de fmt, clippy con -D warnings, test, typecheck y test:coverage de las tres partes.
- **Bilingue**: la interfaz en chino e ingles, con el texto de las noticias en su idioma original.

## Arquitectura

- crates/news-core/       Rust PURO: ingestion.rs (RSS/HTML/JSON/MDX), validacion,
-                         clasificacion, canonizacion y deduplicacion. Sin dependencias
-                         de servidor. Compila a nativo y a wasm32-unknown-unknown.
- crates/news-server/     Axum/Tokio/reqwest + SQLite (schema.sql), scheduler horario,
-                         ficheros estaticos, tests.rs
- frontend/               Vue 3 + TypeScript + Bun
- sites/                  adaptador TypeScript para ChatGPT Sites (D1), que llama al
-                         mismo nucleo via WASM (sites/generated/)
- drizzle/                migraciones del esquema D1 (append-only)
- scripts/check_coverage.py   el gate de cobertura, con su propio test

## Las tres mejores ideas

### 1. UN nucleo, DOS runtimes: el mismo Rust nativo y en WebAssembly

**La idea.** crates/news-core es Rust puro sin dependencias de servidor, y **compila a nativo y a WebAssembly**. El despliegue de ChatGPT Sites "is not a native Axum process": es un adaptador TypeScript que invoca el mismo binario WASM. El README lo dice sin rodeos: "Content parsing and normalization execute the same compiled Rust core".

**Por que es buena.** Es la respuesta a la pregunta "la logica se duplica en el front o se compila desde un nucleo unico": **no se duplica, se compila dos veces**. Con eso, el front y el servidor no pueden divergir en la normalizacion, la deduplicacion ni la validacion. Y hay un test de humo del WASM (crates/news-core/tests/wasm-smoke.mjs) que verifica que el artefacto generado funciona.

**Donde esta.**
- crates/news-core/src/ingestion.rs y lib.rs (el nucleo puro)
- La cadena de build: cargo build --target wasm32-unknown-unknown --features wasm, wasm-bindgen, y node crates/news-core/tests/wasm-smoke.mjs sites/generated
- crates/news-core/README.md y sites/src/{adapter.ts,runtime.ts}
- La regla: "Generated WASM/bindings are built and smoke-tested, rather than treated as authored source."

### 2. El gate de cobertura FAIL-CLOSED, con el 95% global y el 95% del codigo cambiado

**La idea.** "CI measures all handwritten application Rust, Vue and TypeScript source. Combined executable-line coverage must be at least 95%, and **changed executable-line coverage at least 95%**. **Missing reports fail the gate.**" Y el gate esta implementado en un script con su propio test (scripts/check_coverage.py + scripts/test_check_coverage.py).

**Por que es buena.** El detalle decisivo es "Missing reports fail the gate": si el informe de cobertura no se genera, **el gate falla en vez de pasar**. Es la diferencia entre un gate y un adorno. Y la doble condicion (global 95% y cambiado 95%) evita el truco de subir la cobertura global bajando la del codigo nuevo.

**Donde esta.**
- scripts/check_coverage.py (el gate) y scripts/test_check_coverage.py (su test)
- La seccion "Checks" del README (los comandos y los umbrales)
- La exclusion explicita del codigo generado (WASM y bindings) y el smoke test en su lugar

### 3. Filtrar ANTES de paginar, con la distincion entre el total filtrado y las estadisticas globales

**La idea.** "Filtering runs across the stored corpus before pagination. **pagination.total counts matching records, while stats stays global.**" Y la validacion de entrada es estricta: las categorias desconocidas, las consultas demasiado largas y las consultas con NUL devuelven HTTP 400; el limite de la busqueda es de 200 puntos de codigo Unicode; la lista de fuentes se recorta, se deduplica y se valida contra el catalogo (2048 bytes UTF-8 y 32 segmentos crudos como maximo).

**Por que es buena.** El filtrado antes de paginar es la unica forma de que "total" signifique algo, y la distincion explicita entre el total filtrado y las estadisticas globales evita el bug clasico de la UI que mezcla los dos numeros. Y los limites de entrada (longitud, NUL, numero de segmentos) son la forma barata de cerrar la puerta a DoS por parametros.

**Donde esta.**
- crates/news-server/src/lib.rs (los filtros, la paginacion y la validacion de entrada)
- frontend/src/core/filters.ts y composables/useTimeline.ts (la distincion en el front)
- La seccion "Local development" del README (las reglas de los parametros)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/cockpit_server.rs + crates/gates/ + rust-core/src/eventos.rs + rust-core/src/telemetria.rs.**

1. **Un nucleo, dos runtimes: la logica del cockpit en Rust y en WASM.** MegaDaemon sirve el cockpit (cockpit_server.rs) y ya tiene un stack de web (web/cockpit_v2.html, md_prompt_gen.js). La idea de ai-signal: **extraer la logica de la UI a un crate puro, sin dependencias de servidor, y compilarlo a nativo y a WASM**, de modo que el mismo codigo corra en el daemon y en cualquier pagina estatica. El caso concreto de MegaDaemon: **el motor de reglas del cockpit (los gates que ya existen en crates/gates/) podria compilarse a WASM y ejecutarse en el navegador**, con lo que el gate deja de ser solo del servidor y pasa a ser visible en el cliente (feedback inmediato antes de enviar).
2. **El gate de cobertura fail-closed con el umbral del codigo cambiado.** MegaDaemon tiene crates/gates/ y un CI con jobs de calidad, y su historia documenta gates que no servian (el job de calidad compilaba la suite con LTO y lo mataba por OOM; el log traia ANSI y los greps del gate nunca casaban). La idea de ai-signal: **el gate debe fallar si su propio informe falta**, y debe exigir una cobertura minima **del codigo cambiado**, que es donde esta el riesgo real. Con la regla de que el codigo generado se construye y se prueba con un smoke test pero no cuenta como codigo autoral, el gate no se vuelve inalcanzable.
3. **Filtrar antes de paginar y separar el total filtrado de las estadisticas globales.** El cockpit de MegaDaemon tiene paginacion (board.rs, y las listas de la API). La regla: **el parametro total cuenta los registros que casan, y las estadisticas son globales**, con los dos numeros separados en la respuesta y en la UI. Es un detalle de correccion que evita el bug mas comun de las APIs con filtros.

**Extra reutilizable:** los limites de entrada por parametro (longitud maxima, rechazo de NUL, maximo de segmentos, validacion contra un catalogo) son un patron de gate de entrada que el MCP de MegaDaemon (mcp_server.rs) deberia aplicar a sus parametros: **cada tool declara los limites de su entrada**, y un limite violado es un 400 con el motivo, no un error generico.

**Puerto directo:**

- `crates/news-core/src/lib.rs` (`lib`) -> `crates/gates/`.
- `scripts/check_coverage.py` (`check_coverage`) -> `crates/gates/`.
- `crates/news-server/src/lib.rs` (`LEASE_MS`) -> `rust-core/src/cockpit_server.rs`.
- `crates/news-core/tests/wasm-smoke.mjs` (`normalize`) -> `crates/gates/`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, reciente**: sin validacion externa, aunque la disciplina del CI (clippy con -D warnings, cobertura con umbral, tipos, smoke del WASM) es de una calidad por encima de la media de la tanda.
- **El producto (lector de noticias) no tiene nada que ver con MegaDaemon**: lo transferible es puramente arquitectonico (nucleo puro con dos targets, gate de cobertura fail-closed, filtrado antes de paginar). Hay que ser explicito en esto para no forzar la analogia.
- **El 95% de cobertura no es transferible tal cual**: en un proyecto de 259 modulos con integracion con hardware (ADB, Android, Frida), el 95% medido es inalcanzable sin excluir el hardware. Lo que se toma es el **mecanismo** (umbral global, umbral de lo cambiado, informes ausentes igual a fallo), no el numero.
- **Riesgo de la doble compilacion**: WASM y nativo duplican el trabajo de CI y las superficies de fallo. La justificacion (evitar duplicar la logica) solo compensa si la logica es realmente compartida; si son dos usos distintos, el nucleo comun sera minimo y el coste no merecera la pena.
