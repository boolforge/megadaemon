# Plan de integración de los 73 módulos resucitados (e10d2605) en TRES lotes

**Base**: el main integrado `ba66dc78` (no `origin/main`).
**Fuente**: la rama `feature/resucitar-modulos-vivos`, commit `e10d2605`
(`rust-core/src/modulos_vivos.rs` 1.757 líneas + 5 knobs + tool MCP + binario
`md-modulos` + 38 tests).

**Regla de oro del plan**: un lote **sólo entra si el gate del lote anterior estaba
VERDE EN EL CI** (nunca en local). Y cada lote es un commit con **rutas exactas**
(sin `git add -A`: el índice del repo es compartido).

---

## Lote 0 (PRERREQUISITO, bloqueante): el E0428 del `mod tests` duplicado

**El main integrado NO compila el target de tests**: `rust-core/src/mobile/supervisor.rs`
tiene **dos** `mod tests` al mismo nivel (`#[cfg(test)] mod tests` en `:2499-2500` y en
`:2689-2690`) ⇒ **E0428: the name `tests` is defined multiple times**. Lo trajo el
cherry-pick del P0 (`4b143535`, que añadió un segundo bloque con 3 tests) y **sigue
vivo en `ba66dc78`**: el diff de ese commit en `supervisor.rs` son 654 líneas de
**comentario** y **cero de código**.

**Qué rompe**: `cargo test --lib`, `cargo check --tests`, `cargo check --all-targets`.
**Qué NO rompe**: `cargo check --lib` (los `#[cfg(test)]` no se compilan).

**El arreglo mínimo** (5 líneas): borrar el `#[cfg(test)]` + `mod tests {` de
`:2689-2690` y su llave de cierre, y **mover los 3 tests del P0**
(`la_gracia_cubre_el_arranque`, `el_umbral_es_mayor_que_tres`, `el_backoff_crece`)
dentro del `mod tests` que ya existe (`:2500`). Ojo: `el_backoff_crece` (P0) y
`el_backoff_crece_y_se_acota` (pre-existente) **no chocan de nombre**.

**Gate del lote 0**: `cargo check --tests -j 1` en verde + `cargo test --lib` en verde
⇒ **sin este lote, ningún lote posterior puede dar el gate verde**.

---

## Lote 1 — ANDAMIAJE + 41 MÓDULOS AUTOCONTENIDOS (riesgo bajo)

**Qué entra**: el catálogo, la sección de knobs, la tool MCP, el binario y el
despachador **sólo con los 41 módulos que no dependen de nada** (ni de la librería
ni de otro crate).

| Fichero | Acción | Líneas |
|---|---|---|
| `rust-core/src/modulos_vivos.rs` | nuevo (catálogo + despacho de los 41) | ~1.100 |
| `rust-core/src/lib.rs` | +1 `pub mod modulos_vivos;` | +3 |
| `rust-core/src/effective_config.rs` | sección `modulos_vivos` (5 knobs) | +21 |
| `rust-core/src/knobs.rs` | +1 `v.extend(...KNOBS.iter())` | +2 |
| `rust-core/src/mcp_ext.rs` | +tool y +brazo del dispatch | +20 |
| `rust-core/src/bin/md-modulos.rs` | nuevo (la puerta de la CLI) | +73 |
| `rust-core/tests/modulos_vivos.rs` | nuevo (tests del catálogo y de la guardia) | +461 |

**Por qué este lote es de riesgo bajo**: **no cambia el comportamiento de ningún
módulo existente**: sólo añade una superficie nueva. Los 41 módulos que se conectan
están **declarados pero nunca llamados** ⇒ conectarlos no puede romper a nadie.

**Gates que deben quedar VERDES en el CI antes de integrar el lote siguiente**:

1. `md-gates sintaxis` (todo `.rs` parsea)
2. `md-gates modulos rust-core/src` (toda declaración resuelve)
3. `md-gates higiene rust-core/src` (nada declarado dos veces, nada sin declarar)
4. `md-gates knobs` (**1.074 → 1.079**, los 5 nuevos **leídos** y con su sección registrada)
5. `md-gates ui-textos` + `md-gates ui` + `md-gates self-test`
6. `md-calidad all` (fmt + clippy + suite) — **con el Lote 0 aplicado**, porque `fmt`/`clippy`)
7. `cargo test --lib` (el target de tests) y `cargo test --test modulos_vivos`
8. `cargo check --lib -j 1` (el type-check, que es lo que huntó E0308/E0596 antes)

**Nota de vocabulario**: los 73 módulos viven en español; el gate `lang` mide
20.435 hallazgos de idioma y **no bloquea**, así que este lote **no** lo dispara.
Pero si el gate de idioma se conectara (§10.1(a) del informe r2), este lote
**empeoraría el número**: 73 módulos nuevos con comentarios en español. ⇒ si se
conecta el gatillo, este lote debe entrar **con los comentarios ya traducidos**.

---

## Lote 2 — 13 MÓDULOS CON DEPENDENCIA EXTERNA (riesgo medio)

**Qué entra**: los brazos del despachador de los 13 módulos que sólo dependen de
crates que el daemon **ya tiene** (`serde_json`, `serde`, `ring`, `sha2`):

`canonical_evidence` (ring+serde_json) · `chain_audit` (sha2) · `close_telemetry`
(serde_json) · `credential_fingerprint` (ring) · `diff_comparison` (serde_json) ·
`gobook` (serde+serde_json) · `guarded_read` (serde_json) · `key_admission` (serde) ·
`mcp_grant` (serde) · `quota_failover` (serde_json) · `quota_pool` (serde) ·
`quota_response` (serde_json) · `swift_v1` (serde_json).

| Fichero | Acción | Líneas |
|---|---|---|
| `rust-core/src/modulos_vivos.rs` | +13 brazos del despachador | ~+350 |
| `rust-core/tests/modulos_vivos.rs` | +casos por módulo | ~+250 |

**Riesgo**: **de tipos, no de dependencias** (ninguna dependencia nueva). Por eso el
type-check del CI es la puerta, no los gates.

**Gates**: los 8 del lote 1, **más** `cargo clippy --release --all-targets -- -D warnings`
sobre el crate entero (los arms nuevos son código nuevo y los lints nuevos rompen el
CI si el clippy pasa a ser bloqueante).

---

## Lote 3 — 19 MÓDULOS ACOPLADOS A LA LIBRERÍA (riesgo alto, en 3 sub-lotes)

Estos 19 dependen de módulos de la librería ⇒ **no se pueden probar en aislamiento**
(sin el crate de 435.636 líneas, que aquí no compila). Y cada uno puede obligar a
tocar el módulo del que depende ⇒ **el lote 3 va en tres sub-lotes**, del más
desacoplado al más atado:

| Sub-lote | Módulos | Dependencia interna | Riesgo |
|---|---|---|---|
| **3a** | `agent_debate`, `provider_dialect`, `rrf_fusion`, `protocol` | sólo `effective_config` | bajo: se puede **re-extraer** la lógica pura al crate (como se hizo con `canal-guard`) |
| **3b** | `durable_schema`, `reloj_inyectable`, `task_lease`, `agent_gaps`, `interrupted_close`, `route_origin`, `authorization_grants`, `swift_sba1_header`, `deobf` | `task_scheduler`, `acp_session_store`, `agent_motor`, `agent_digest`, `agent_mejora`, `lotes_credito`, `quota_guard`, `agent_core`, `delegate`, `path_jail`, `swift_archive`, `dex_decompile`, `re_deep`, `re_obf` | medio: la dependencia es de **datos**, no de servicio ⇒ se puede dejar la API y接通 el resto |
| **3c** | `data_db`, `daemon_socket`, `masked_key`, `agent_adapters`, `mcp_registry` | `cockpit_server`, `agent_loop`, `providers`, `service_bus`, `mcp_ext`, `tool_policy`, `secretos`, `api_key` | **alto**: `masked_key` depende de `cockpit_server` y `agent_adapters` de `agent_loop`+`providers`+`service_bus` ⇒ tocar estos módulos **es tocar el corazón del daemon** ⇒ **revisar el dueño de cada fichero antes de tocarlo** |

**Gates de cada sub-lote**: los 8 del lote 1 + `cargo test --lib` **completo** (no
filtrado) + los tests de integración de los módulos que se toquen + el gate de
`higiene` (un módulo nuevo declarado sin fichero rompe la librería para TODOS).

**El orden que se propone**: **3a → 3b → 3c**, y sólo si el CI de 3a está verde.

---

## Por qué tres lotes y no uno

1. **El type-check es la única puerta real**: los 2 errores de tipos de la rama
   integrada (E0308/E0596) los encontró `cargo check --lib`, **no** ningún gate. Un
   lote de 2.337 líneas con 73 módulos nuevos de golpe habría dado **un** error y
   **ninguna** pista de qué lote lo causó.
2. **El coste de un rollback**: el lote 1 son 7 ficheros **nuevos** + 3 de una línea
   ⇒ revertirlo es `git revert` de un commit. El lote 3c toca el corazón ⇒ revertirlo
   es otra historia.
3. **La cuota del repo**: con la cuota al 89 %, un solo lote grande que falle =
   un ciclo entero perdido. Tres lotes con puerta verde en cada uno convierten un
   fallo en **un lote** fallido, no en la entrega entera.
4. **La regla del enjambre**: *«un frente no puede llamar a una función que otro
   frente introduce en el mismo cambio»*. Con lotes secuenciales, cada commit ve
   sólo lo que ya está en el main ⇒ la regla se cumple por construcción.

## Qué NO hay que hacer (y está medido)

- **No** integrar los 73 de golpe: el diff sería de ~2.300 líneas y **un** error de
  tipos sin culprits.
- **No** integrar el lote 3c sin el Lote 0: sin el target de tests verde no hay
  forma de saber si un brazo nuevo rompió algo.
- **No** tocar `effective_config.rs` en el lote 3c sin el dueño delante: es el
  fichero de un solo dueño que declaraba el root en el informe r2 (§9.10).
- **No** esperar a la traducción: si el gate de idioma se conecta, el lote 1
  entra con los comentarios en inglés (o no entra).
