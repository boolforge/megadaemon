# Manifiesto de reutilizacion - tanda 8 de 8

Fecha: 2026-12-04. Corporo: 42 repositorios (ficheros en `dossiers/<owner>__<repo>.md`).

## 1. Cobertura

- Repositorios asignados: **42**.
- Dosieres escritos: **42** (0 sin alcanzar, 0 NOT REACHED).
- Lineas de puerto: **126** (3 por dosier, formato `ruta` (`simbolo`) -> `destino`).
- Destinos: **55** distintos, todos validos contra `RUST-CORE-MODULOS.md` (0 invalidos).
- Fences en los .md: **0**. Bloques de codigo de terceros en los .md: **0**.
- Verificacion de citas: cada linea de puerto cita un fichero y un simbolo que existen de verdad en el upstream (arbol HEAD + simbolos extraidos del fuente descargado).

## 2. Licencias (cabo del fichero LICENSE de la RAIZ, clasificado por la cabecera)

| Clase | Repos | Mecanica de porteo |
|---|---|---|
| MIT | 22 | copiar + atribucion |
| Apache-2.0 | 6 | copiar + NOTICE |
| SIN FICHERO EN RAIZ | 5 | no hay permiso de copiar: REIMPLEMENTAR (200-400 lineas por idea) |
| GPL-3.0 | 3 | copiar; el conjunto enlazado queda copyleft |
| Apache-2.0+MIT | 3 | copiar + elegir cabecera |
| AGPL-3.0 | 2 | copiar; el conjunto enlazado queda copyleft (red incluida) |
| FSL | 1 | source-available: leer el fichero antes de portar |

Las 5 lineas de puerto de los repos sin LICENSE llevan el sufijo `(reimplementar: no hay permiso de copiar)` para que la instruccion de trabajo no contradiga al veredicto.

## 3. Modulos de destino mas demandados

| Modulo destino | Puertos |
|---|---|
| rust-core/src/skills.rs | 7 |
| rust-core/src/board.rs | 6 |
| rust-core/src/mcp_server.rs | 6 |
| rust-core/src/gates.rs | 6 |
| rust-core/src/credenciales.rs | 5 |
| rust-core/src/re_engine.rs | 4 |
| rust-core/src/antigravity_bridge.rs | 4 |
| rust-core/src/agent_mejora.rs | 4 |
| rust-core/src/crypto_scan.rs | 4 |
| rust-core/src/agent_core.rs | 4 |

## 4. Puertos ya materializados en codigo (commit e7a6e81 + ae2aec1)

| Modulo nuevo | Destino declarado | Upstream | Mecanica |
|---|---|---|---|
| `rust-core/src/divergencia.rs` | delegate.rs | kennykankush/constant (`DivergenceReport`) | copia directa (MIT) |
| `rust-core/src/permiso_agente.rs` | delegate.rs | rainyflash/agent-room (`GrantBody`) | copia directa (MIT) |
| `rust-core/src/memoria_no_autoridad.rs` | gates.rs | matthewjameswatkins1978-cyber/lantern-keeper (`AuthorityScope`) | reimplementacion propia (sin LICENSE) |
| `rust-core/src/cuota_bloques.rs` | quota_guard.rs | tacogips/ai-usage-gauge (`replay_blocks_from_state`) | copia directa (MIT) |
| `rust-core/src/cache_prompt.rs` | compaction_epoch.rs | BarryAllen53/barry-harness (`plan_cache`) | copia directa (MIT) |
| `rust-core/src/verifica_citas.rs` | gates.rs | varun29ankuS/shodhRAG (`EntailmentScorer`) | reimplementacion de la parte mecanica (Apache-2.0) |

Los 6 son modulos PROPIOS (no se editan modulos compartidos) y van cableados en `rust-core/src/lib.rs` en el mismo commit. Validacion: crate aislado `artifacts/re/campaign/_crate_iso` con `#[path = ...]`, `flock /tmp/cargo.lock` y `cargo test --offline --lib` => **29 tests en verde**; `rustfmt --edition 2021 --check` en verde en los 6 ficheros. El crate real `rust-core` NO se compila en este nodo (2 CPU / 3 GB sin swap): lo tiene que validar quienRoot tenga el build completo.

## 5. Ficheros de datos de la tanda

- `_ports_tanda8.json` (esquema {ports, lic} que espera el aplicador de campana) y `_ports_tanda8_ports.json`.
- `_lic8b/veredicto.json`: clase de licencia por repo, medida sobre el LICENSE de la raiz.
- `_apply_tanda8.py`, `_final_check8.py`: aplicacion y QA propios (no tocan el `_ports.json` merged, que se regenera desde los .md).  Los scripts de la campana **no se versionan** (el ratchet de Python prohibe la familia `artifacts`): quedan fuera del arbol, solo su efecto se versiona.
