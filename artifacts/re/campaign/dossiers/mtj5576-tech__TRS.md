# mtj5576-tech/TRS

- URL: https://github.com/mtj5576-tech/TRS
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 61 files

## Que es
TRS (*Translational Reasoning System*): un **compilador de intenciones y verificador estratificado** en Rust que cierra la distancia entre el lenguaje natural ambiguo de una persona y una representación determinista y verificable por una IA. Funciona como servidor MCP o como CLI, y se integra como skill en Antigravity, Claude Code y Codex CLI. Es la pieza más "de libro de texto" de esta tanda.

## Stack
Rust 2024, workspace de seis crates: `trs-ir` (IR y asunciones), `trs-engine` (Salsa + Egglog), `trs-grammar` (llguidance), `trs-verifier` (rustc + Cranelift + Wasmtime), `trs-mcp` (servidor MCP), `trs-cli`. Dependencias notables: **llguidance** (autómatas perezosos para decodificación restringida), **Salsa** (memoización incremental), **Egglog** (saturación Datalog/e-graph), **Wasmtime** (sandbox con fuel metering). Documentación técnica en `docs/BLUEPRINT.md`; benchmarks en `benchmarks/trs-bench/` con fixtures `buggy_borrow.rs` y `safe_parser.rs`.

## Arquitectura

pipeline de 3 niveles.
- **L0 — Parsing** (`crates/trs-ir/src/sap.rs`): *Schema-Aligned Parsing* recovers output malformado del LLM sin reintentar el LLM. Cadena de 5 transformaciones deterministas: extracción del bloque JSON, eliminación de comentarios JSONC, eliminación de comas finales, reparación de comillas simples y alineación difusa de enums/alias. Cada reparación se registra en `repairs_applied`. El resultado tipado es un `IntentContract`.
- **L0/IR — chequeo de asunciones** (`crates/trs-ir/src/assumptions.rs`): invariantes H1–H5; una **brecha de subespecificación** (p ≺ s) bloquea y pide aclaración humana antes de continuar.
- **L0 — Gramática restringida** (`crates/trs-grammar/src/compiler.rs`): compila el JSON Schema del `IntentContract` y gramáticas Lark por contrato con llguidance; si están activas las restricciones `ZeroUnsafe` o `NoPanicInLib`, se inyectan exclusiones por regex booleano (`~FORBID_UNSAFE`, `~FORBID_PANIC`) **directamente en la gramática L0**, de modo que el token ilegal no se puede decodificar.
- **L1 — Motor** (`crates/trs-engine/`): `salsa_db.rs` (memoización incremental), `egglog_rules.rs` (saturación Datalog/e-graph). Detecta conflictos bloqueantes.
- **L2 — Verificación** (`crates/trs-verifier/`): `rust_verifier.rs` (`rustc --emit=metadata` + Cranelift + escaneo de política), `wasm_sandbox.rs` (Wasmtime con **fuel metering** y **cero autoridad ambiental**), `treefinement.rs` (búsqueda de reparación con backtracking).
- **Puente** (`crates/trs-mcp/`): `protocol.rs`, `tools.rs`; y `crates/trs-cli/` con `bench.rs` e `init_agent.rs`.

## Las tres mejores ideas
1. **Reparación determinista del output del LLM, con las reparaciones registradas** (`crates/trs-ir/src/sap.rs`, `parse_contract_sap`). Cinco transformaciones encadenadas (fence → comentarios → comas → comillas → alias de enums) y un `SapParseReport` con `repairs_applied`, `clean_json` y el contrato tipado. *Por qué es buena*: convierte un reintento caro del LLM (no determinista, cuesta tokens) en una reparación local de microsegundos; y **deja constancia** de lo que se reparó, lo que es auditable. *Dónde*: `crates/trs-ir/src/sap.rs`.
2. **Restricciones inyectadas en la gramática de decodificación, no en el prompt** (`crates/trs-grammar/src/compiler.rs`). La exclusión de tokens prohibidos (`~FORBID_UNSAFE`, `~FORBID_PANIC`) entra en el autómata, así que el modelo *físicamente no puede* emitir un token ilegal. *Por qué es buena*: un gate que depende del prompt es una sugerencia; un gate que actúa sobre la gramática es una frontera. Es, posiblemente, la idea más transferible de toda la tanda para un daemon con gates. *Dónde*: `crates/trs-grammar/src/compiler.rs`.
3. **Búsqueda de reparación como árbol con backtracking y penalización monótona** (`crates/trs-verifier/src/treefinement.rs`). Cada candidato es un nodo con `parent_id`, ronda, número de errores/avisos/violaciones de política y un `artifact_hash`; `penalty_score()` es estrictamente monótona (pasar siempre puntúa menos que fallar; entre fallos, los errores del compilador pesan más que las violaciones de política, que pesan más que los avisos). El `RepairTree` hace backtracking automático y lleva un recuento de regresiones. *Por qué es buena*: convierte "reintenta hasta que funcione" en una búsqueda con coste explícito y un criterio de selección determinista, con historial auditable. *Dónde*: `crates/trs-verifier/src/treefinement.rs`.

## Qué podría tomar MegaDaemon
- **Gramática como frontera del gate**: la idea de que el *token* que el modelo emite se restringe en la capa de decodificación es la.response definitiva al problema "los gates dependen del prompt". Si MegaDaemon usa un proveedor que soporte gramáticas (o un proxy que las soporte), podría dejar de pedir "no uses `unsafe`" y empezar a *impedirlo*. Punto de integración: el módulo de gates de `rust-core/src/` — o, más realista, el cliente de modelo de `rust-core/src/` como punto donde aplicar un esquema estricto / JSON Schema estricto (como ya hace `askcodex` con `--schema`).
- **Reparación determinista + registro de reparaciones**: el output del modelo que llega al motor de auto-mejora debería pasar por un reparador determinista antes de aceptarse, y la lista de reparaciones debería quedar en la traza. Punto de integración: el validador de entrada del motor de auto-mejora en `rust-core/src/`.
- **Gate de subespecificación**: antes de ejecutar una acción, el daemon debería comprobar si la petición está suficientemente especificada, y **bloquear pidiendo aclaración** en vez de adivinar. Punto de integración: el módulo de gates; es la versión de "el gate del jefe" que describe `herdr-shepherd`.
- **Árbol de reparación con penalización**: cuando el motor de auto-mejora intente arreglar algo y falle, debería llevar un árbol de candidatos con la misma métrica (errores > violaciones de política > avisos) en vez de un bucle de reintentos. Punto de integración: el motor de auto-mejora.
- **Wasmtime con fuel metering y cero autoridad ambiental** (`crates/trs-verifier/src/wasm_sandbox.rs`): ejecutar código verificado en un sandbox con límite de combustible es el patrón para "ejecuta este artefacto para comprobar que hace lo que dice". Punto de integración: el ejecutor de herramientas de `rust-core/src/`.

### Puerto directo

**Puerto directo:** `crates/trs-grammar/src/compiler.rs` (`compile_intent_schema_grammar`, `validate_with_grammar`, `format_rejection_diagnostic`) -> `rust-core/src/gates.rs`.
**Puerto directo:** `crates/trs-ir/src/sap.rs` (`parse_contract_sap`, `SapParseReport`, `normalize_contract_aliases`) -> `rust-core/src/agent_digest.rs`.
**Puerto directo:** `crates/trs-verifier/src/treefinement.rs` (`RepairTree`, `select_best_frontier`, `CandidateNode.penalty_score`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `crates/trs-verifier/src/wasm_sandbox.rs` (`run_wasm_sandbox`, `WasmExecRequest`) -> `rust-core/src/script_sandbox.rs`.


**Puerto aplicado (2026-12-04):** la pieza vive en `rust-core/src/reparacion_json.rs`, con 6 tests propios, en el commit `aac94c9` (etiqueta `tanda2-reparacion-json`). Va en un modulo propio y no en `agent_digest.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto. Reparacion determinista de la salida JSON de un modelo: fence de Markdown, comentarios JSONC, comas finales, comillas simples y alias, con constancia de cada reparacion.
## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).