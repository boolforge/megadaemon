# Conner2003/SpecEditor

- URL: https://github.com/Conner2003/SpecEditor
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 130 files (23 `.rs`, 66 `.png`, 16 `.md`), 14 MB

## Que es
Editor de especificaciones de escritorio: gestionas requisitos, orden de construcción y criterios de aceptación como **tarjetas**, y la app **avisa de los campos que faltan antes de que empieces**. Importa y exporta Markdown, o escribes un prompt agnóstico de modelo y lo exportas para ChatGPT, Claude, Gemini o Grok. Temas claro/oscuro, backups automáticos, recuperación tras crash, y cinco idiomas de interfaz. Los datos no salen del ordenador. El público es quien escribe especificaciones para agentes y quiere que no se le olvide nada.

## Stack
Rust (23 ficheros) con front web embebido (`ui/` en la raíz y `src/ui/`), `store/` (7 ficheros, los datos del proyecto), `tests/` con `fixtures/`, scripts `.ps1` (Windows), fuentes propias (`assets/fonts`) y `i18n/` con 5 idiomas. Empaquetado MSIX 0.1.1.0, Windows x64.

## Arquitectura
- `src/` — el núcleo: `src/ui/` (la interfaz) y `src/ui/game_system.rs`, más `store/` (persistencia y `.spec.json`).
- Modos de trabajo: modo "juego/sistema", modo "app" (canvas y biblioteca de componentes) y **modo "especificación de prompt"**.
- `ui/` y `assets/` — recursos; `docs/ui/` — capturas del flujo real.
- Exportación en tres formatos: Markdown legible, **libro de especificación** y un **paquete legible por máquina** (`SPEC.md`, ficheros de tareas por sistema, ficheros de reglas compartidas de agente y `spec.json`).

## Las tres mejores ideas
1. **La especificación es un grafo, y el grafo se valida.** La vista "Checks and build order" lista los campos obligatorios que faltan (marcados en amarillo), **te lleva a la tarjeta exacta** para rellenarlos y **sugiere un orden de desarrollo a partir de las dependencias entre tarjetas**, avisando si el grafo tiene un ciclo. La idea: **el orden de trabajo se deriva de las dependencias y se avisa del ciclo, en lugar de ordenarlo a mano**. Dónde vive: `src/` (el grafo y sus comprobaciones) y la vista de checks.
2. **Exportar un paquete que un agente pueda consumir.** "A machine-readable AI package (`SPEC.md`, per-system task files, shared agent rule files, and `spec.json`)": la especificación sale como **material de trabajo para agentes**, no como un documento para humanos. La idea: **el formato de exportación es un contrato con el agente, y por eso incluye reglas compartidas**. Dónde vive: el exportador de `src/`.
3. **Un prompt AGNÓSTICO de modelo, exportable a cuatro proveedores.** Se escribe una vez (rol, objetivos, restricciones, formato de entrada y salida, ejemplos, aceptación), se previsualiza y se copia o guarda para ChatGPT, Claude, Gemini, Grok o Markdown genérico. La idea: **el prompt se escribe en el formato del dominio, no en el del proveedor**. Dónde vive: el modo de especificación de prompt (`src/ui/`).

## Qué podría tomar MegaDaemon
- **El motor de auto-mejora como grafo de tareas con orden y aviso de ciclos.** `rust-core/src/agent_mejora.rs` (`analizar()`, `aprender()`) propone cambios; si esas propuestas tuvieran dependencias explícitas, se podría sugerir el orden y **avisar de ciclos**, igual que SpecEditor. Concreto: `rust-core/src/agent_mejora.rs` + `rust-core/src/delegate.rs` (`PlanStep`).
- **Exportar el estado del daemon como paquete para otros agentes.** `SPEC.md` + tareas por sistema + reglas compartidas + `spec.json` es el mismo idea que "publicar el plan de mejora para que otro agente lo ejecute". Concreto: `rust-core/src/devlog.rs` + `rust-core/src/sync.rs`.
- **Avisar de los campos que faltan antes de empezar.** Concreto: `rust-core/src/doctor.rs` + `rust-core/src/diagnostico.rs`.
- **Backups automáticos y recuperación tras crash.** MegaDaemon tiene `rust-core/src/snapshot.rs` y `backup_vault.rs`; la idea de "guardado automático + recuperación" es cheap y valiosa. Concreto: `rust-core/src/snapshot.rs`.

## Riesgos
- **MIT**, regla del proyecto por delante: ideas, no código.
- **Producto minúsculo y muy reciente**: 0 estrellas, versión 0.1.1, 23 ficheros de Rust; casi todo el peso del repo son 66 PNG de recursos. La arquitectura es sencilla y sus tres ideas son trasladables, pero no hay profundidade de la que fiarse.
- **Windows-only** (MSIX, `.ps1`) y muchaTranslated UI: el grueso del trabajo es la interfaz, no el motor.
- **Riesgo de las skills exportadas**: un paquete que incluye "shared agent rule files" es un vector de inyección cuando lo consume otro agente; en MegaDaemon eso lo vigila `crates/gates/src/propietario.rs`.
- **Cinco idiomas con assets**: el coste de mantener traducciones y fuentes propias es alto en proporción al valor del núcleo; no es un modelo para MegaDaemon, que ya tiene `i18n/`.
