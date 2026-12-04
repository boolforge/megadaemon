# 4brewebs/OnYX

- URL: https://github.com/4brewebs/OnYX
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 229 files

Microkernel determinista en Rust y harness de agente de codificacion de binario unico (TUI y web), con viaje en el tiempo, fork, undo de git, sandbox del sistema operativo y navegacion por AST. Estado v0, en diseno activo.

## Que es

OnYX separa un nucleo pequeno y sin dependencias de contratos, de las "almas" que los cumplen: la idea central es que si tu realidad es distinta, escribes tu propia alma; el contrato es lo que importa. Encima del nucleo hay un workspace con herramientas de codificacion sandboxedas y un harness CLI/TUI/web (open-onyx) con 23 herramientas y viaje en el tiempo.

## Stack

- Workspace Cargo de 8 crates: onyx-core (contratos + tick + RNG determinista, **cero dependencias**), onyx-soul (implementaciones por defecto de esos contratos, cero dependencias externas), onyx-soul-agents (harness multi-agente determinista, cero dependencias externas), onyx-scent (distilador AST + cache blake3 + formato TOON v1, feature opcional de CLI), onyx-workspace (herramientas de codificacion sandboxedas + puente), open-onyx (harness CLI/TUI/PWA con ratatui y SSE), onyx-example-app (REPL minimo) y onyx-example-agents (tour multi-agente determinista).
- Rust minimo 1.85, edicion 2024, resolver 3. Dependencias externas solo en los crates adaptadores: blake3, clap, crossterm, flate2, ratatui, regex, serde, serde_json, tree-sitter (con gramaticas de cpp, go, java, javascript, python, rust y typescript), ureq.
- CI (.github/workflows/ci.yml): fmt, check (incluido onyx-workspace con --no-default-features), clippy, test, test --release, doc y un job de seguridad con cargo audit y cargo deny (deny.toml).
- Documentacion en ingles y en espanol (README_es.md), manual de openonyx en docs/manual/ y roadmap de diseno en roadmapSDD/.

## Arquitectura

onyx-core define el "idioma del cerebro": el enum OnyxEvent con tres familias (System, Ingress, Domain), el enum SystemEvent (contador monotono que no es reloj, peticiones de guardar, cargar e importar un snapshot, arranque de un sistema por nombre), el grafo (Graph, GraphView y AttrRegistry con conceptos, atributos, relaciones dirigidas y orden determinista), los hooks de ciclo de vida (init, on_start, on_stop, on_restore) y los **puertos**: EventBus, SnapshotStore, PlatformDriver, BlueprintLoader y SystemRegistry.

El tick es sincrono y ordenado, con DetRng como PRNG determinista (xorshift64*, derivado de semilla y tick por separado, nunca estado cero) y Tick { n } como contador, no reloj de pared. La regla es que la semilla debe formar parte del estado recuperable de la aplicacion: misma semilla, mismo tick y mismas llamadas producen la misma secuencia.

PlatformDriver es solo lectura: vuelca ingress al bus y proyecta el estado sobre superficies, sin mutar el grafo. Como Rust 1.85 no tiene trait upcasting, el core ofrece adaptadores de capacidad (ReadOnly y AttrOnly) para degradar permisos.

onyx-core/src/conformance/ contiene **casos de conformidad observables** de Graph, disponibles solo con la feature conformance (off por defecto): reciben fabricas de implementaciones y comprueban el comportamiento observable, no los detalles internos.

## Las tres mejores ideas

1. **Nucleo con cero dependencias y las implementaciones en "almas" aparte.** La idea: onyx-core y onyx-soul no declaran ninguna dependencia externa; solo los crates adaptadores (onyx-scent, onyx-workspace, open-onyx) las anaden, de modo que la semantica determinista del nucleo no puede contaminarse. Por que es buena: es una frontera de dependencia verificable, y el propio repo lo comprueba con cargo tree. Es la misma disciplina que un daemon que quiere ser instalable como binario unico y auditable. Donde esta: los Cargo.toml de onyx-core, onyx-soul y onyx-soul-agents, y la instruccion de verificacion con cargo tree en el README.

2. **Tick determinista con RNG derivado de (semilla, tick) y la semilla en el estado recuperable.** La idea: no hay reloj de pared en el ciclo; el tiempo es un contador (Tick { n }) y la aleatoriedad viene de DetRng, mezclando semilla y tick por separado. La condicion de diseno es explicita: la semilla debe formar parte del estado que se puede guardar y restaurar. Por que es buena: convierte cualquier sesion del agente en algo reproducible y reejecutable, requisito previo para depurar y para auditar. Donde esta: onyx-core/src/detrng.rs (DetRng, from_seed_and_tick) y onyx-core/src/event.rs (el tick como contador monotono).

3. **Casos de conformidad por contrato, con fabricas de implementaciones.** La idea: en vez de testear una implementacion, se define una suite que recibe una fabrica de implementaciones del puerto y comprueba el comportamiento observable del contrato (creacion y consultas, set sin referencias muertas, orden de propiedades y relaciones dirigidas sin duplicados, conservacion de nombres exactos). Por que es buena: cualquier alma nueva, propia o de terceros, se valida contra la misma suite sin tocar el nucleo. Es exactamente lo que le falta a un motor de gates. Donde esta: onyx-core/src/conformance/graph.rs (las funciones de caso con la fabrica) y onyx-core/src/conformance/mod.rs (la feature conformance, off por defecto).

## Qué podría tomar MegaDaemon

- La **suite de conformidad por contrato** es la idea mas valuable del lote para MegaDaemon: `rust-core/src/gates.rs`, `provider_retry.rs`, `tool_policy.rs` y `protocol_acp/` definen contratos que todas las implementaciones deben cumplir. Una suite de conformidad con fabricas (por ejemplo, todos los proveedores de `providers.rs`, todos los drivers de `movil/`) daria el mismo salto de calidad que el que Onyx busca: cambiar de proveedor no puede romper el contrato. Es la misma idea que los 119 escenarios del banco de pruebas del instalador, pero aplicada a codigo de produccion.
- El **tick determinista con RNG derivado de la semilla** encaja con `rust-core/src/agent_loop.rs`: un agente que se auto-mejora necesita poder reproducir un fallo. Si la semilla y el tick se guardan en `state_dir.rs` y se recuperan, la sesion es reejecutable. `rust-core/src/agent_digest.rs` es el sitio para el registro de la semilla.
- Los **adaptadores de capacidad** (ReadOnly, AttrOnly) resuelven el mismo problema que `rust-core/src/tool_policy.rs` y `capability.rs` tienen en MegaDaemon: degradar permisos sin duplicar traits. La idea de un solo puerto con vistas de capacidad es mejor que muchos traits por nivel de permiso.

- **Puerto directo:** `onyx-core/src/conformance/graph.rs` (`registry`) -> `rust-core/src/capability.rs`.
- **Puerto directo:** `onyx-core/src/detrng.rs` (`from_seed_and_tick`) -> `rust-core/src/re_engine.rs`.
- **Puerto directo:** `onyx-core/src/conformance/graph.rs` (`creation_and_queries`) -> `rust-core/src/diagnostico.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Estado v0 y contrato inestable**: el propio README advierte que el contrato publico todavia no esta cerrado y cambiara de forma incompatible, y que no debe usarse donde un fallo tenga consecuencias. Tomar la arquitectura es correcto; construir encima del contrato concreto es prematuro.
- **Cpp/Go/JS/Python/Rust/TS via tree-sitter**: la navegacion por AST es un motor serio y podria interesar a `rust-core/src/code_ast.rs` y `re_engine.rs`, pero es un proyecto aparte. Ademas OnYX tiene licencia Apache-2.0 y las gramaticas de tree-sitter tienen licencias propias (MIT en su mayoria, pero hay que verificarlas una a una).
- **Nombre comercial confuso**: el repo se llama OnYX y el producto **openonyx**; hay ademas un proyecto onyx-dot-app/onyx completamente distinto. Cuidado al citar: el dossier se refiere a 4brewebs/OnYX.
- **Madurez**: 0 estrellas y push muy reciente. Las ideas de arquitectura son solidas; la validacion en produccion no existe.
