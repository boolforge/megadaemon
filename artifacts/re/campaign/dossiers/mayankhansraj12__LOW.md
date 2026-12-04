# mayankhansraj12/LOW

- URL: https://github.com/mayankhansraj12/LOW
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 1363 files

## Que es
Un harness de agente agéntico local-first para terminal y escritorio, diseñado explícitamente para **renderse bien en máquinas lentas y de poca potencia**. Lee, edita, ejecuta comandos y busca en tu proyecto, y **pregunta antes** de hacer nada que no le hayas permitido. Usa modelos GGUF locales vía llama.cpp, y también Claude, OpenAI, tu plan ChatGPT y cualquier servidor compatible con OpenAI. Tres interfaces (TUI `low`, app SwiftUI para macOS, app de escritorio multiplataforma) sobre un mismo motor.

## Stack
Rust 2024 (MSRV 1.96), workspace grande: `crates/low-core` (dominio), `crates/low-bridge` (adaptación a harnesses), `crates/low-app` (egui/ratatui), `crates/low-attach` (adjuntos: PDF, Office, imágenes, texto). llama.cpp para los modelos locales; el catálogo de modelos vive en `low-core/src/catalog.rs`. Sin telemetría.

## Arquitectura
- `crates/low-core/src/` — el motor: `engine.rs`, `context.rs` (la ventana de contexto), `permissions.rs`, `local_gate.rs` (el gate local), `host.rs` / `host_models.rs` / `host_usage.rs` (proveedores), `jobs.rs`, `commands.rs`, `hooks.rs`, `fork.rs`, `memory.rs`, `acks.rs`, `ipc.rs`, `pricing.rs`, `profiles.rs`, `changes.rs`, `bench.rs`.
- `crates/low-bridge/src/` — el puente con los harnesses de agentes: `dispatch.rs`, `harness.rs`, `mcp.rs`, `permissions.rs`, `sandbox.rs`, `patch.rs`, `wire.rs`, `stdio.rs`, `term.rs`, `session_view.rs`, `usage.rs`, `diagnostics.rs`, `update.rs`, `local_ops.rs`, `mock.rs`.
- `crates/low-attach/src/` — extracción y "jail" de adjuntos: `jail.rs`, `sniff.rs`, `pdf.rs`, `office.rs`, `img.rs`, `forms.rs`, `worker.rs`.
- `crates/low-app/src/` — la UI (egui): `bus.rs` (bus de eventos), `effects.rs`, `fx_permissions.rs`, `fx_sandbox.rs`, `fx_review.rs`, `fx_usage.rs`, `fx_mcp.rs`, `fx_files.rs`, `fx_ipc.rs`, `ui/inspector/` (contexto, plan, cambios, rewind), `ui/pages/usage/`.
- Documentos clave: `docs/context.md`, `docs/caching.md`.

## Las tres mejores ideas
1. **El presupuesto de salida de herramientas se dimensiona por cuánto tarda *tu* modelo en leerlo** (`crates/low-core/src/context.rs`, documentado en `docs/context.md`). LOW acota la salida de una herramienta por el tiempo de lectura del modelo en uso, y **dice cuánto costará una compactación antes de ejecutarla**. *Por qué es buena*: un límite en tokens es arbitrario; un límite en "tiempo de lectura" es el que de verdad importa, y explicar el coste antes de compactar evita que el agente te Cary alDark sin avisar. *Dónde*: `crates/low-core/src/context.rs`.
2. **Cache de prompt preservado por construcción: dentro de un *epoch* de contexto sólo se añade al request** (`docs/caching.md`). El diseño garantiza que el prompt cache del proveedor (o el KV cache de llama-server) siga acertando, porque nunca se reescribe el prefijo. *Por qué es buena*: es la diferencia entre un agente local barato y uno caro por diseño; y es un invariante que se puede verificar, no un slogan. *Dónde*: `crates/low-core/src/context.rs`, `crates/low-core/src/engine.rs`.
3. **Gate local explícito con tres capas de seguridad** (`crates/low-core/src/local_gate.rs`, `crates/low-core/src/permissions.rs`, `crates/low-bridge/src/sandbox.rs`, `crates/low-app/src/fx_permissions.rs`). Las ediciones y los comandos no-read-only piden permiso; hay reglas de permisos, "workspace trust", y un guard que **se niega a trabajar en tu directorio home**. *Por qué es buena*: el gate no es "un prompt que dice que no" — son tres mecanismos independientes, cada uno con su propia representación en la UI. *Dónde*: `crates/low-core/src/local_gate.rs` y `crates/low-bridge/src/sandbox.rs`.

## Qué podría tomar MegaDaemon
- **Gate de permisos de tres capas**: MegaDaemon ya tiene gates. Adoptar la separación "confianza del workspace / reglas de permisos / sandbox de OS" como tres capas independientes, con su propia UI, es un salto de calidad directo. Punto de integración: el módulo de gates de `rust-core/src/` (hoy, si es monolítico, partirlo en `gate/trust.rs`, `gate/permissions.rs`, `gate/sandbox.rs`).
- **Contexto con coste de compactación declarado**: antes de que el motor de auto-mejora compacte el contexto de una sesión, mostrar/registrar cuánto costó y cuántos tokens se perdieron. Punto de integración: el gestor de contexto de `rust-core/src/` y el módulo de métricas de uso (que la Web UI ya tiene forma de mostrar).
- **Epochos de contexto para no invalidar el prompt cache**: si MegaDaemon reescribe el system prompt en cada turno, paga el prompt cache entero. Fijar el prefijo por epoch es una optimización real de coste y latencia. Punto de integración: el ensamblador de request de `rust-core/src/`.
- **"Jail" de adjuntos** (`crates/low-attach/src/jail.rs`, `sniff.rs`): el fichero que se adjunta al agente pasa por un extractor controlado (PDF, OOXML, imágenes) en vez de ser leído crudo por el modelo. Relevante si MegaDaemon adjunta salidas de herramientas al contexto.
- **Efectos comofx_patrón "efectos"**: `crates/low-app/src/effects.rs` con `fx_*` por dominio — un patrón limpio para que la UI sea un efecto del dominio y no una segunda lógica.

## Riesgos
- **Apache-2.0**: hay que mantener los avisos de licencia.
- **1.363 ficheros y ~100 de UI**: la separación low-core / low-bridge / low-app es buena, pero el volumen es enorme. Lo que se transfiere es el *invariante* (epochos de contexto) y la *estructura del gate*, no el código.
- **SwiftUI + egui + ratatui**: tres UIs distintas. Para MegaDaemon, que tiene Web UI, la parte interesante es cómo LOW hace que la UI sea un "efecto" del core — idea trasladable, frameworks no.
- **Local-first + llama.cpp**: la logistical del motor local (elegir GGUF, arrancar/parar llama-server) es un problema entero que MegaDaemon no tiene por qué asumir.
- **Estado joven**: versión 0.1, con cambios rompantes esperados. Tomar ideas, no dependencias.
