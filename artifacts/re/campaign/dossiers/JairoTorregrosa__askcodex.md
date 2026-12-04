# JairoTorregrosa/askcodex

- URL: https://github.com/JairoTorregrosa/askcodex
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 83 files

## Que es
Una CLI de terminal que hace preguntas a los modelos de OpenAI usando las credenciales de tu suscripción de ChatGPT/Codex, sin API key. Soporta texto, generación y edición de imágenes, y transcripción de audio. El énfasis del proyecto está en el *harness*: la instalación, el almacenamiento de credenciales, el enmascarado de datos sensibles y la verificación de esquema son el producto, no el "llamar al modelo".

## Stack
Rust (MSRV 1.88), tokio + reqwest, SSE propio (`src/sse.rs`), cliente HTTP con targeting (`src/http.rs`, `src/http/target.rs`). Estructura modular en `src/`: `auth/` (`jwt.rs`, `lock.rs`, `session.rs`, `store.rs`, `safety_tests.rs`), `endpoints/` (`account.rs`, `images.rs`, `responses.rs`, `transcription.rs`), `run/` (`prepare.rs`, `output.rs`, `artifacts.rs`). Skills de agente en `skill/`, tests de integración en `tests/` (`cli.rs`, `fixtures.rs`, `live.rs`, `migration.rs`).

## Arquitectura
- `src/main.rs` / `src/lib.rs` — binario y librería.
- `src/cli.rs` — parsing de argumentos y surface de comandos (`ask`, `image`, `transcribe`, `models`, `usage`).
- `src/auth/` — todo el subsistema de credenciales: `store.rs` (almacenamiento), `session.rs` (sesión), `jwt.rs` (parseo del token), `lock.rs` (bloqueo de fichero para concurrencia), `safety_tests.rs` (garantías de no-impresión).
- `src/endpoints/` — un módulo por endpoint del backend de Codex.
- `src/redact.rs` — redacción de secretos en la salida y en los artefactos.
- `src/schema_check.rs` — verificación de que la respuesta cumple el JSON Schema pedido.
- `src/run/` — el pipeline de una ejecución: `prepare.rs` (prepara), `output.rs` (escribe `result.json`), `artifacts.rs` (ficheros generados).
- `src/http/target.rs` — resolución del host destino.

## Las tres mejores ideas
1. **Revalidación local del esquema, no sólo del servidor** (`src/schema_check.rs`). El README lo dice explícitamente: el backend aplica el JSON Schema en modo estricto, pero askcodex **vuelve a comprobar la estructura de la respuesta**; una respuesta que no parsea o no encaja falla en vez de pasar. *Por qué es buena*: el schema del servidor es una promesa; la re-verificación local convierte esa promesa en una garantía. Es exactamente el patrón que un gate de calidad necesita. *Dónde*: `src/schema_check.rs`.
2. **Zona de confianza por ruta para la redacción** (`src/redact.rs` + `src/auth/safety_tests.rs`). Hay tests que garantizan que el material sensible no se imprime, y la redacción vive en un módulo único que se aplica a toda la salida y a los artefactos escritos. *Por qué es buena*: "un solo choke point por donde pasa todo el texto que sale" es la única forma fiable de no filtrar. *Dónde*: `src/redact.rs` con `src/auth/safety_tests.rs` como red de seguridad.
3. **Backups de skills fuera del directorio de skills, con comando de rollback impreso** (`skill/` + lógica del instalador en `src/run/migration_tests.rs`). Cuando una skill instalada difiere de la nueva, la anterior se mueve a un directorio de datos —*fuera* de todo directorio de skills, porque un backup junto a la skill se cargaría como una segunda copia obsoleta— y se imprime el comando exacto de rollback. *Por qué es buena*: es un detalle de diseño que sólo aparece cuando alguien ha suffered el fallo; y el instalador nunca pisa un backup existente. *Dónde*: la lógica del instalador y `src/run/migration_tests.rs` (tests de migración).

## Qué podría tomar MegaDaemon
- **Gate de schema en el borde de la Web UI**: si la UI web de MegaDaemon acepta Structured Output de un subagente, debe re-verificar el esquema en el daemon (no confiar en que el modelo lo hizo bien). Punto de integración: el validador de salida del motor de delegación en `rust-core/src/`, como paso tras la respuesta y antes de persistirla.
- **Choke point único de redacción**: MegaDaemon tiene transcripts de agente que salen a la UI y a logs. El patrón "un módulo de redacción + tests que garantizan que no sale" es lo que hay que adoptar. Punto de integración: el módulo de telemetría/redacción de `rust-core/src/`.
- **Higiene de migración de artefactos de skills**: el motor de auto-mejora de MegaDaemon escribe ficheros (skills, prompts). Aplicar la regla "los backups nunca viven en el directorio que el loader escanea" evita el fallo de la copia obsoleta. Punto de integración: el gestor de prompts/skills del motor de auto-mejora.

## Riesgos
- **Apache-2.0**: reutilización legal con las condiciones habituales (NOTICE, ?) — pero prohibido por la regla del proyecto: documentar, no copiar.
- **Uso de credenciales de suscripción**:整套 el producto se apoya en la sesión de Codex del usuario. Es un área legally grey (ToS de OpenAI) y técnicamente frágil (los endpoints privados pueden cambiar). MegaDaemon no debe depender de este patrón; sólo puede看完 la mecánica de la parte *dura* (almacenamiento, lock, redacción).
- **Riesgo de lock de fichero** (`src/auth/lock.rs`): en NFS (que es donde vive el repo de MegaDaemon según mis notas) los locks de fichero son poco fiables. Si se adopta el patrón, usar lock por *servidor* o por sistema de ficheros con soporte de bloqueo real.
- **Superficie de API no pública**: los endpoints que usa son internos de Codex y pueden cambiar sin aviso.
