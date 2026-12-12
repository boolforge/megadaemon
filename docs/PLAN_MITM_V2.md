# PLAN_MITM_V2 — recrear el MITM de `md-mitm` en la iteración nueva


> **What this is:** The plan to recreate the MITM of md-mitm in the new iteration: what exists, the nine measured defects and the phases.
> **Who should read it:** an engineer who changes the daemon and needs to know what it will break.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Encargo del jefe (2026-11-30): *"buscar cómo mejorar y **recrear lo que se
> hizo de `md-mitm` en la nueva iteración del código** y tener absolutamente
> claro cómo y qué hacer y de la forma más eficiente, **reduciendo
> inestabilidades, maximizando robustez y aumentando exponencialmente la
> eficiencia en todo ello, incluyendo database**"*.
>
> Regla del repo: toda cifra es **MEDIDA** y lleva `fichero:línea`; lo que no
> se ha medido va marcado como **NOT MEASURED**.

---

## §0. Qué hay hoy (MEASURED)

El trabajo de `md-mitm` **ya está integrado**. MEASURED:
`git log origin/main..rama/mitm-proxy-2026-11-23` ⇒ **0 commits** ⇒ la rama
está **íntegramente contenida** en `main` (el worktree `md-mitm` sólo tenía el
índice desincronizado: ruido, no trabajo perdido).

Lo que hay en `main` ahora, por capa:

| Capa | Ficheros | Líneas | Qué hace |
|---|---|---|---|
| **DB** | `rust-core/src/sqlite_mitm.rs` | 1.291 | replica, DB "mentirosa", bind-mount, re-merge, estado |
| Observación | `rust-core/src/agy_instrumentation.rs` | 1.059 | consume la DB propia |
| **Memoria compartida** | `rust-core/src/shm.rs` | 295 | el camino barato (sin disco) |
| Puente | `rust-core/src/antigravity_bridge.rs` | 1.234 | puente con la app |
| Hooks | `frida_hooks.rs` (193) · `hooks_bridge.rs` (1.005) · `hooks_payload.rs` (823) | 2.021 | ganchos de la app |
| Forense | `crates/forense/` | 4.492 | salud, reparación, sistema, red |
| Montaje | `deploy/magisk-mitm-sqlite/` | — | módulo Magisk (root): **irreducible** |
| Clientes | `client-malphas` (582) · `client-seere` (232) · `client-ukobach` (133) | 947 | los 3 clientes del proxy |

Acciones exposed (`mcp_ext.rs`): `activar` · `desactivar` · `capturar` · `estado`.

## §1. Auditoría: recreado / no recreado / recreado CON DEFECTOS

**Recreado y correcto** (MEASURED): el diseño del MITM (replicar sin tocar la
original · DB servida con `mount --bind` · re-merge al desactivar · publicación
atómica con temporal + `rename` · `busy_timeout` en la DB de Antigravity ·
WAL en la servida · estado 0600).

**No recreado** (huecos medidos en el código):

1. **Incrementalidad**: la cabecera (`sqlite_mitm.rs:13-14`) promete copia
   *"incremental (por `updated_at`/id)"* y el código **no lo hace**: `replicar`
   (`:340`) lee **todas** las filas en cada captura, con `LIMIT` sin filtro.
   ⇒ la promesa de la documentación es falsa hoy.
2. **Higiene de la DB servida**: se copia el esquema de **una sola** tabla
   (`:483`); el resto de tablas del fichero original **no existen** en la
   servida ⇒ si la app las consulta, "no such table" con el MITM activo.
3. **Fidelidad de tipos**: un BLOB de origen sale como **TEXT hexadecimal**
   (`:272` → `:527`) ⇒ la servida no es un clon, es una traducción.
4. **Concurrencia de la DB propia**: `abrir_db_propia` (`:167`) **no** pone
   `busy_timeout`; la de Antigravity sí (`:190`). Dos procesos (daemon +
   cockpit + tool MCP) ⇒ "database is locked".

**Recreado con defectos medidos** (§2).

## §2. The 9 MEASURED defects (file:line)

| # | Ubicación | Defecto | Tipo |
|---|---|---|---|
| D1 | `sqlite_mitm.rs:421` | `"huerfanos": ids.len().saturating_sub(ins as usize)` — `ins` cuenta los upserts (= nº de filas) ⇒ **la métrica es siempre 0**. El contador real se calcula en el bucle y **no se devuelve**. | BUG |
| D2 | `sqlite_mitm.rs:350` | `let upd = 0u64;` nunca se incrementa ⇒ `"actualizadas"` **siempre 0**. | BUG |
| D3 | `sqlite_mitm.rs:385-402` | Detección de huérfanos: **un `SELECT COUNT(*)` por fila** dentro de la transacción ⇒ **N+1 consultas**. | EFICIENCIA |
| D4 | `sqlite_mitm.rs:167-176` | `abrir_db_propia` sin `busy_timeout` ⇒ "database is locked" con dos procesos. | ROBUSTEZ |
| D5 | `sqlite_mitm.rs:450` + `:466` | La DB de origen se **abre dos veces** (dos conexiones, dos lecturas del esquema). | EFICIENCIA |
| D6 | `sqlite_mitm.rs:272` + `:527` | BLOB → hex STRING → TEXT ⇒ **tipo degradado** en la DB servida. | FIDELIDAD |
| D7 | `sqlite_mitm.rs:483` | La servida copia **una** tabla ⇒ la app puede pedir otra y no la encuentra. | ROBUSTEZ |
| D8 | `sqlite_mitm.rs:456` | `LIMIT 1_000_000` + `serde_json::Value` por fila ⇒ **todas** las filas en memoria y un viaje JSON→Value→Value por fila. | MEMORIA/EFICIENCIA |
| D9 | `sqlite_mitm.rs:503-530` | Reescritura: por cada celda se recorren **todas** las reglas (O(filas×cols×reglas)) con un `clone` de `String` por celda. | EFICIENCIA |

## §3. El plan, fase a fase

### Phase 1 — THE DATABASE (the one the boss asks for first)

**F1.1 · Una conexión, un `busy_timeout`, pragmas reales.**
`abrir_db_propia` pasa a `busy_timeout(2000)` + `journal_mode=WAL` +
`synchronous=NORMAL` + `foreign_keys=ON` **por `pragma_update`** (en
`execute_batch`, `PRAGMA foreign_keys` es *no-op* dentro de transacción ⇒ hoy
puede no estar activo: **NOT MEASURED en el móvil**, se fija por construcción).

**F1.2 · Réplica sin N+1 y con métricas certainas.**
Una sola consulta (`SELECT id FROM conversaciones`) → `HashSet` en memoria ⇒
huerfanos por diferencia de conjuntos (**1 consulta, no N**).
`insertadas`/`actualizadas` se cuentan **bien** (existía antes ⇒ actualizada;
no ⇒ insertada) y `huerfanos` sale del contador **real**.

**F1.3 · Réplica incremental de verdad.**
Se guarda `ultima` (max `updated_at` visto) y la captura siguiente lee sólo
`updated_at > ultima` **más** las filas cuyo *hash de contenido* cambió
(guardado por fila) ⇒ ni se pierde una reescritura del MITM (que no cambia
`updated_at`) ni se relee la tabla entera. Cifra: de **O(N) filas** a
**O(cambios)**.

**F1.4 · La DB servida: un clon fiel y barato.**
Una sola conexión de origen; **streaming** de filas (sin materializar la
tabla); **BLOB→BLOB**; reescritura con `HashMap` (O(1) por celda);
**esquema de TODAS** las tablas del origen + datos de la tabla principal.

**F1.5 · Re-merge con los mismos tipos.**
`remergear_servida_en_original` comparte el código de conversión (una sola
implementación ⇒ la servida y el re-merge no pueden divergir).

### Phase 2 — Robustness of MITM on mobile

`shm.rs` (295) · `antigravity_bridge.rs` (1.234) · `agy_instrumentation.rs`
(1.059): idempotencia de `activar`/`desactivar`, recuperación si el móvil se
reinicia con el bind-mount puesto, y el **helper shell** (`deploy/magisk-mitm-sqlite/`)
reducido al mínimo (los montajes necesitan root: irreducible).

### Fase 3 — Forense y diagnóstico

`crates/forense/` (4.492): el MITM pasa a ser **observable** (salud de la DB,
tamaño del WAL, nº de huérfanos, divergencia servida↔original).

## §4. Cómo se mide cada fase

- **Correctitud**: tests nuevos en `sqlite_mitm.rs` (ya hay 8; el banco es
  `cargo test --lib sqlite_mitm`).
- **Eficiencia**: nº de consultas SQL por captura (MEASURED: hoy N+1 → 2) y
  filas leídas (MEASURED: hoy N → cambios).
- **Robustez**: la DB propia abre con `busy_timeout` y dos escritores no se
  bloquean (test con dos conexiones).
- **Fidelidad**: la DB servida tiene el **mismo** `PRAGMA table_info` que la
  original, tipo incluido (test que compara `typeof()` celda a celda).

## §5. What DOES NOT fit (and why)

- **El montaje (`mount --bind`)**: necesita root ⇒ módulo Magisk
  (`deploy/magisk-mitm-sqlite/`) ⇒ irreducible, ya está en la lista del gate
  de nativización.
- **La app de Antigravity**: no es nuestra.
- **El incremental por `updated_at` solo**: NO se hace, porque una
  reescritura del MITM (`state`) **no** cambia `updated_at` ⇒ se perdería
  ⇒ por eso F1.3 añade el hash de contenido.
