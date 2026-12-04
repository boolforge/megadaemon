# duct-tape-and-markdown/temper

- URL: https://github.com/duct-tape-and-markdown/temper
- License: Apache-2.0 | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 415 files

## Que es
*temper* es un **sistema de tipos para los documentos que programan agentes**. Es una CLI que verifica un harness de Claude Code (skills, rules, agents, hooks y el `CLAUDE.md`) contra un contrato declarado. Rellena un hueco que ni los linters de código ni las herramientas de portabilidad cubren: un harness mal formado falla **en silencio en runtime** —una skill que nunca se dispara, una regla que Claude ignora, un hook que resuelve a nada— y te enteras por el comportamiento del agente, no por un mensaje de error. temper mueve ese fallo al momento de autoría, como un type checker. "Think `tsc`, not ESLint".

## Stack
TypeScript (el SDK es `@dtmd/temper`, publicado en npm), con un `build.rs` en Rust para el empaquetado nativo del CLI. El SDK tiene `sdk/src/` con `contract.ts`, `declarations.ts`, `emit.ts`, `dial.ts`, `counsel.ts`, `assembly.ts`, `claude-code.ts`, `builtins.ts` y `generated/` (tipos generados). `.temper/` es el directorio de la superficie fuente; `examples/base-harness/` es un ejemplo completo. Tests de integración en `tests/it/` (60+ ficheros, uno por concepto).

## Arquitectura
- `sdk/src/contract.ts` — el corazón: una **cláusula** es `predicado · severidad · guía · cita`; un **requisito** es `prosa · tipo · requerido · cláusulas? · verificador?`. Ambos se borran a datos compilados en la costura. El vocabulario de predicados es un **álgebra cerrado**: una cláusula fuera de él es "un squiggle", no un rechazo en runtime.
- `sdk/src/kind.ts` — la noción de `kind`: un tipo de documento de harness (skill, rule, hook, MCP server, manifest de plugin, settings, CLAUDE.md), que además puede **declarar el layout del cuerpo** del documento, de modo que sus secciones y los miembros dentro son tipados, direccionables y sujetos al mismo contrato.
- `sdk/src/emit.ts` — `emit`: compila el programa a los ficheros proyectados de `.claude/` más un **lock**, byte a byte reproducible; **se verifica a sí mismo emitiendo dos veces**.
- `sdk/src/declarations.ts` — compila cláusulas y requisitos a filas (una *spelling*, sea cual sea la selección).
- `sdk/src/dial.ts` / `counsel.ts` — narrativa: `temper explain <name>` cuenta qué rellena cada requisito, qué lo referencia y su radio de impacto.
- `sdk/src/contract.ts` + `generated/` — el schema del contrato se emite como JSON Schema para editores (`temper schema`).
- `check` gatea contra el lock; `install` cablea el gate.

## Las tres mejores ideas
1. **Un harness es un programa tipado, y su salida es un lock byte-a-byte reproducible que se auto-verifica** (`sdk/src/emit.ts`, `sdk/src/contract.ts`). `emit` compila la superficie autorada (`.temper/`) a los ficheros proyectados (`.claude/`) más un lock; se verifica **emitiendo dos veces** y comparando. `check` gatea contra ese lock, así que puede responder **qué rellena cada requisito y qué lo dejaría strandado** — una cobertura que un linter fichero-a-fichero no puede ver. *Por qué es buena*: convierte "configurar un agente" de un acto artesanal a un artefacto compilado, con reproducibilidad y detección de drift (una edición manual de un fichero generado se enruta a su fuente, no se ignora). *Dónde*: `sdk/src/emit.ts`.
2. **Un requisito declarado tiene un "radio de impacto" y puede quedar *stranded*** (concepto central del README: "what a requirement you declared would strand"). Un requisito es `prosa · tipo · requerido · cláusulas?`, y el gate puede decir qué lo satisface y qué pasaría si desaparece. *Por qué es buena*: es el único mecanismo que detecta la **dependencia no explícita** — el caso en que un hook apunta a un script que nadie declaró y que mañana se borra. *Dónde*: `sdk/src/declarations.ts`, el concepto de requirement roster (tests `tests/it/requirement_roster.rs`).
3. **Una cláusula lleva su propia guía, y se entrega en el momento del fallo al autor que la necesita** (`sdk/src/contract.ts`: `predicate · severity · guidance · cite`; el README: "every finding arrives with its guidance attached, delivered at the moment of failure"). *Por qué es buena*: un linter que dice "error en la línea 3" es mucho menos útil que uno que dice qué hacer. Y la `severity` (`required` bloquea el gate, `advisory` sólo informa) permite que el contrato sea（S: strict a la vez）. *Dónde*: `sdk/src/contract.ts`, tipo `Severity`, y `sdk/src/counsel.ts`.

## Qué podría tomar MegaDaemon
- **El motor de auto-mejora como programa tipado**: las "mejoras" que el motor aprende (skills, prompts, reglas, hooks de gate) son exactamente un harness. Adoptar el modelo —*cada artefacto de gate es un miembro tipado; cada regla del gate es un requisito declarado; el conjunto compila a un lock reproducible y el gate verifica contra ese lock*— convertiría al motor de auto-mejora de MegaDaemon en algo auditable y determinista. Punto de integración: el motor de auto-mejora de `rust-core/src/` y el gate que valida lo aprendido.
- **Detección de "stranded requirements"**: el gate de MegaDaemon debería poder responder "¿qué pasaría si este módulo desaparece?" — dependencias no declaradas entre capabilities del gate. Punto de integración: el módulo de gates de `rust-core/src/`.
- **Verificación por doble emisión**: como invariante de integridad, emitir dos veces y comparar antes de aceptar una mejora aprendida. Punto de integración: el pipeline de auto-mejora.
- **El diccionario de la cláusula lleva la guía**: cada regla de gate que falla debería explicar en la misma línea qué hacer. Es UX de developer, aplicable al CLI de MegaDaemon.
- **Schema del gate como JSON Schema para editores**: que el editor de MegaDaemon (o un IDE) valide el contrato del gate.

## Riesgos
- **Apache-2.0**: estándar.
- **Es TypeScript, no Rust**: el SDK es TS/JS; MegaDaemon es Rust. La *idea* (programa tipado + lock reproducible + verificador) se puede implementar en Rust con un macro procedural o con un compilador de IR propio, pero es trabajo de verdad, no un port.
- **Acoplamiento a Claude Code**: los `kind` son los de Claude Code (skills, rules, hooks, MCP servers, plugin manifests). Para MegaDaemon, los `kind` serían los suyos (delegaciones, gates, políticas), pero el vocabulario hay que rehacerlo.
- **`.temper/` → `.claude/` como proyección**: hay una "costura de proyección" (`projection_path_seam`) que evita que la lógica dependa de la ruta de salida. Ese seam es un patrón bueno para MegaDaemon, donde el daemon escribe en un workspace del usuario.
- **415 ficheros con 60+ tests de integración**: la disciplina de test por concepto (`tests/it/<concept>.rs`) es un patrón de calidad que vale la pena copiar conceptualmente.
