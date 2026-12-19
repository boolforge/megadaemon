# FLEET PENDINGS — the complete part, to finish EVERYTHING


> **What this is:** The pendings of the fleet: the measured census of the sessions and the branches, what is already integrated and the shell left to migrate to Rust.
> **Who should read it:** whoever picks up work, and whoever decides what the next work is.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> MEASURED (2026-11-30, 22:20 UTC): todas las cifras de este documento son
> medidas, no estimadas.  El origen de cada una está dicho.

Este documento es el **parte de pendientes** de la flota entera: qué se
integró, qué **no** está integrado, qué queda por hacer en cada agente, y
en qué orden hay que hacerlo para que cada paso deje el repo **verde**.

---

## 0. ESTADO MEASURED HOY (2026-11-30, 23:30 UTC) — `main` = `5b46d88`

### 0.1 What has been closed this turn

| # | qué | MEASURED |
|---|---|---|
| 1 | **`main` NO COMPILABA** (57 errores de type-check) → compila | `cargo check --offline --lib`: **0 errores** (validador LOCAL, 1 m 55 s, en vez de 15-20 min de CI por iteración) |
| 2 | El FFI del crate pasa a `libloading` | `unsafe`: **170 → 141 bloques**; fuera de la frontera **35 → 5** (96 % confinado, antes 79 %) |
| 3 | **Pista "Firma Rust" CERRADA** (`signing.rs`) | **0 bloques `unsafe`** y **0 `transmute_copy`** (era el único patrón prohibido que quedaba) |
| 4 | El `mmap` a la frontera con `libc::mmap` | `memmap2` **fuera** del `Cargo.toml` (una dependencia menos) y el banco de tipos vuelve a cubrir `sys/ficheros.rs` |
| 5 | **UN** solo gate de `unsafe` (eran TRES, con formatos de lista distintos) | `tools/unsafe_gate.py` + `tools/unsafe-ceiling.tsv`; `check-unsafe.sh` es su wrapper; además exige la nota `// Safety:` |
| 6 | **Ratchet del PYTHON** (no existía: el medidor sólo contaba shell) | 469 ficheros / **81.974 líneas** con techo por familia |
| 7 | Los ratchets **vigilan en el CI** (gap cerrado) | job `sintaxis`: `banco-tipos.sh`, `check-unsafe.sh`, `check-nativo.sh` y los gates en RUST `md-gates python` / `md-gates modulos` (estáticos, 4 s, bloqueantes) |
| 8 | Seguridad de F4 | `drive_renovar.rs` con `cuerpo_seguro()`: un 200 de OAuth sin `refresh_token` ya no filtra el `access_token` al log |
| 9 | 5 commits del jefe (`agent/frontera-ffi-2026-11-30`) + `5b46d88` (F6) integrados | `main` = `5b46d88` |

### 0.2 Bugs REALES encontrados al integrar (ninguno era de formato)

1. **`DynLib::get`/`get_opaco` no resolvían NINGÚN símbolo**: pasaban el nombre sin el NUL final y `libloading` lo exige (`cstr_cow_from_bytes`) ⇒ `dlsym` no se llamaba siquiera.
2. **E0119 en `sys/nnapi.rs`** (6 implementaciones conflictivas): los `type FnX = extern "C" fn(...)` son *aliases estructurales* ⇒ dos símbolos con la misma firma son el mismo tipo.
3. `parse_eventos` (`sys.rs`): `u32::from_ne_bytes(buf[..].try_into())` pasa un `Result` donde se espera `[u8; 4]`.
4. `maintenance.rs`: usaba `crate::movil::Config` donde los frontalitos esperan `crate::movil::instalador::Config` (y `Modo::Movil`/`Pc` no existen: están en `Destino`).
5. `subagentes.rs`: `obtener()` devuelve `Result<&Subagente, _>` (no `Option`) ⇒ la cadena `.cloned().ok_or_else()` era inválida.
6. `pc/build.rs`: el `.replace(' ', "")` se aplicaba a la **cadena de formato** en vez de al puerto (bug de comportamiento, no de tipos).
7. `tools/measure_unsafe.py` y `tools/measure_prod_risk.py`: **`SyntaxError` ⇒ los dos medidores NO arrancaban** (shebang fuera de sitio y un docstring sin abrir).
8. `tools/measure_unsafe.py` contaba los `unsafe` de los **COMENTARIOS** ⇒ sus cifras no cuadraban con el gate (decía `signing.rs` con 29 bloques cuando ya no tiene ninguno).
9. El medidor de `unsafe` **doblaba el conteo de la frontera** ⇒ la métrica "% confinado" mentía (decía 100 % con 33 bloques fuera).
10. `tools/integrar-rama.py` comparaba contra `HEAD` del worktree (no contra `origin/main`) ⇒ **trabajo perdido en silencio** (lo detectó y corrigió el jefe).

### 0.3 The SWEEP of the fleet (with the tool already corrected)

* **Ramas** (73; 22 con trabajo frente a `origin/main`): `ausentes = 0` en 20 y `ausentes = 1` en 2 (`feat/nativo-f3` y `feat/nativo-f6`).
  Los 2 "ausentes" son **`movil/mod.rs` y `pc/mod.rs`**: la geometría ANTIGUA (`mod.rs`) del trabajo de F3 y F6, que en `main` está con la geometría NUEVA (`mobile.rs` + `movil/`, `pc.rs` + `pc/`).  Verificado fichero a fichero ⇒ **NO se ha perdido trabajo de la flota**.
* **Worktrees** (17 con cambios de contenido real, 1-5 ficheros cada uno):
  el trabajo que queda **sin commitear** es de ajustes finos, no de
  bloques grandes.  MEASURED (diffstat por worktree): `megadaemon` 5 ficheros
  (+209/-81) · `.wt-gen` 1 (+179/-68) · `md-chat` 2 (+492/-10) ·
  `md-resc` 4 (+534/-24) · `md-gum` 3 (+301/-80) · `wt-b` 3 (+93) ·
  `md-inject-frontera` 4 (+89/-37) · `md-principal` 2 (+54/-4) ·
  `md-inject` 3 (+41/-97) · `md-bk-v2` 4 · `md-kde` 2 · `md-cert` 2 ·
  `md-f4` 1 · `md-f6` 5 · `md-gore` 2 · `md-re-productos` 1 ·
  `md-titan-v2` 4 · `md-root` 3 (los propios).
  `md-mitm` queda fuera: su índice está desincronizado (7.645 ficheros
  aparecen a la vez como borrados y como untracked ⇒ **ruido**, no trabajo).
  ⇒ **No hay trabajo grande sin integrar**: lo que queda es revisar
  fichero a fichero si alguno de esos ajustes aporta algo (y descartarlo si
  ya está en `main` o si su rama está superada).

---

## 1. THE CENSUS (measured)

### 1.1 Las sesiones

| estado | sesiones | qué significa |
|---|---|---|
| `status=1` (activa) | **3** | F5, el coordinador de flota y el root |
| `status=2` (idle 3-8 h) | **44** | trabajo started y **sin commitear** |
| `status=0` | **14** | arrancaron y no llegaron a terminar |
| `status=3` (>12 h) | **74** | muertas (límite de créditos del plan) |
| **TOTAL** | **135** | 9 agentes distintos (`General` 117, `Mavis` 9, `Verifier` 2, `Coder` 1, `MegaDaemon-RE` 3, `MegaDaemon-Brillo` 1, `MegaDaemon-NPU` 1, `MegaDaemon-APK` 1) |

**Lo importante**: el trabajo **commiteado** está el 100 % integrado (ver
§2).  Lo que queda vivo son **44 sesiones con trabajo sin commitear**.

### 1.2 Las ramas

73 ramas.  27 con trabajo único frente a `origin/main`.  De esas 27:

| categoría | nº | qué se hizo |
|---|---|---|
| ya integradas (0/0/0) | 5 | el contenido ya estaba ⇒ no hay nada que traer |
| **superadas** (la rama es MÁS ANTIGUA fichero a fichero) | 14 | traerlas sería **revertir** trabajo |
| **integradas hoy** | 8 | 这是 el merge masivo |

MEASURED: el barrido de "fichero con versión más nueva en alguna rama" (73
ramas × 1.000+ ficheros) deja **11** ficheros, y **10** son de formato
(`rustfmt`) o prohibidos (`pc/mod.rs` y `movil/mod.rs` darían E0761 con
`pc.rs`/`mobile.rs`).  El único con contenido es `state/mesh_journal.ndjson`
(estado de runtime ⇒ no se versiona).

---

## 2. WHAT IS ALREADY INTEGRATED (no need to redo it)

Los 6 frentes de la nativización + las pistas de seguridad, 22 commits en
`main`:

| frente | qué aportó |
|---|---|
| **F1** `ae71f85`/`7422b90`/`dd2d4d8` | runtime nativo del móvil (`movil::*`) |
| **F2** `6dad5aa`/`5b1dc7a` | núcleo forense (`crates/forense/`) + `movil/{local,verificar,restaurar,reparar_entorno,mock}` |
| **F3** `abe756c` | instalador nativo (`movil::instalador::{auto_update,bootstrap,canal,fix,instalar}`) |
| **F4** `4794273`/`62503a0` | renovación de Drive + autoreparación (`movil::drive_renovar`) |
| **F5** `e473726` | tooling del PC (`pc::instalador_pc::*`) |
| **F6** `2c3ad4d`/`cfa7182` | tooling restante (`pc::base::*`) |
| seguridad | frontera `sys.rs` + 18 módulos migrados, `libloading`, `zstd` seguro, capacidades sin `unsafe` |
| root | `procs.rs`, `maintenance.rs` (plano de control web), binario `megadaemon-movil`, brazo `pc` del CLI, gates (`check-nativo.sh`, `check-unsafe.sh`, `md-gates modulos`, `verificar-commit.sh`) |

---

## 3. THE 44 AGENTS WITH UNCOMMITTED WORK

Cada fila es una sesión **viva** con una tarea concreta.  Las que están
resueltas por el merge se marcan; el resto hay que retomarlas.


### IDLE (status 2: 3-8 h sin actividad) — 44

| sesión | agente | tarea |
|---|---|---|
| `43147106` | Mavis | /deep-research  Please improve |
| `43195344` | Mavis | /team /deep-research  Https:// |
| `43195273` | Mavis | /team /deep-research  Https:// |
| `84366385` | General | ACP: persistencia SQ |
| `46793562` | MegaDaemon-RE | Antigravity: instrumentación, hackeo y web UI |
| `7ee40e68` | General | Auditar ramas y rota |
| `db28f9cf` | General | Backup nativo v2 rec |
| `941c514a` | General | Capacidades propias: |
| `348fd48a` | General | Causa raíz del túnel |
| `34f74ed7` | General | Cazador de bugs y ca |
| `46769171` | MegaDaemon-Brillo | Control de brillo: módulo, shim y mediciones en el móvil |
| `46782267` | General | Cursor 3.32.4: contratos del producto |
| `46782267` | General | Devin Desktop 3.15.14: contratos del producto |
| `35912955` | General | Escenarios A: detecc |
| `2403db12` | General | Escenarios B: stack  |
| `2671ec83` | General | Escenarios C: seguri |
| `96f5965e` | General | Evaluar one-liner de |
| `acd40875` | General | F3 informe instalado |
| `766dacd1` | General | F4 informe Drive y a |
| `049f4e0f` | General | F6 informe tooling r |
| `0a42ff53` | General | Gallito 2bis: stack  |
| `c7449c2b` | General | Gallito 6: restaurac |
| `a3685e01` | General | Gallito: URL del tún |
| `9327a09c` | General | Gallito: el daemon v |
| `2ded1649` | General | Gallito: el stack no |
| `c8640420` | General | Gallito: patrón 5 um |
| `f5d7335b` | General | Gallito: persistenci |
| `46782267` | MegaDaemon-RE | Go Antigravity 100% legible y compilable |
| `685c1f1b` | General | Nativizar doctor y a |
| `f06d8801` | General | Nativizar instalador |
| `a8fab349` | General | Nativizar renovación |
| `6be0ac83` | General | Nativizar runtime de |
| `9408b24f` | General | Nativizar scripts la |
| `e14d507c` | General | Nativizar tooling re |
| `c8150c88` | General | Patrones 10 y 3: esq |
| `4dcad06d` | General | Patrón 1: bucle mane |
| `545f6f20` | General | Patrón 6: módulo de  |
| `71f7a79b` | General | Patrón 7: socket Uni |
| `90e7913a` | General | Regenerar protobuf d |
| `093a48ff` | General | Rescate regenerador  |
| `636402ae` | General | Resiliencia y P2P en |
| `60c4eee7` | General | Testing profundo LLM |
| `9132b984` | General | Trazar decisión de l |
| `42765510` | Mavis | [ROL] Actúa como un Ingeniero |

### status 0 (sin estado claro) — 14

| sesión | agente | tarea |
|---|---|---|
| `e5164d80` | General | Adversarial narrativ |
| `e7e0ba69` | General | Capacidades propias: |
| `42765464` | Coder | Coder |
| `45850878` | General | Critico adversarial de la carta |
| `8220ccba` | General | F1 informe runtime m |
| `6da1550c` | General | F2 informe forense y |
| `42765464` | General | General |
| `42765464` | Mavis | Mavis |
| `42765464` | Mavis | Mavis  |
| `29d9e560` | Verifier | Mechanical prose aud |
| `45654519` | Mavis | Package ingestion and inventory |
| `cbe14446` | General | RE gasto de datos Ja |
| `45850757` | Mavis | Reescritura crítica de carta |
| `42765464` | Verifier | Verifier |


---

## 4. THE SHELL THAT REMAINS TO GO TO RUST

MEASURED (`tools/check-nativo.sh`): **40 %** de nativización · **16.237**
líneas de shell pendientes en **73** ficheros · **11.067** líneas
irreducibles (portón + módulos Magisk + banco + infra del CI) en 37
ficheros.

### 4.1 The golden rule of retirement

**No se borra un script que otro script use.**  MEASURED: el shell tiene un
grafo de dependencias real (p. ej. `99-megadaemon.sh` → `auto-update.sh`,
`instalador-megadaemon.sh` → `fix-entorno.sh` + `relay-pc.sh`,
`generar-movil.py` → `restaurar-movil.sh` + `verificar-movil-dentro.sh` →
`megadaemon-movil.sh`).  Por eso la retirada va en **olas**: primero las
hojas (nadie las usa), luego sus dependientes.

**Excepción (legacy):** los 7 scripts que están **embebidos** en el binario
(`include_str!` en `stack.rs` y `supervisor.rs`) **NO se borran**: son el
fallback en el móvil (`exec nativo || exec legacy`).  MEASURED: son
`99-megadaemon.sh`, `97-megadaemon-keeper.sh`, `98-cloudflared.sh`,
`tunnel-watchdog.sh`, `91-adb-tcp.sh`, `antigravity-task-runner.sh` y
`antigravity-task-supervisor.sh`.

### 4.2 La tabla (orden de retirada)

### WAVE 1 (they can be removed NOW: no one uses them and there is a native equivalent) — 19 files, 4244 lines
| `deploy/91-adb-tcp.sh` | 89 | `movil::adb::correr` |
| `deploy/antigravity-task-supervisor.sh` | 229 | `movil::antigravity::correr_supervisor` |
| `deploy/backup_phone.sh` | 192 | `pc::backup::respaldar` |
| `deploy/bootstrap-movil.sh` | 145 | `movil::instalador::bootstrap` |
| `deploy/bootstrap_megadaemon.sh` | 239 | `movil::instalador::bootstrap` |
| `deploy/deploy-arm64.sh` | 112 | idem |
| `deploy/drive_stream_acceptance.sh` | 105 | F4: falta el BANCO NATIVO de Drive |
| `deploy/fix-movil.sh` | 403 | `movil::instalador::fix` |
| `deploy/install-phone.sh` | 379 | `pc::instalar::instalar` |
| `deploy/install_pending_arm64.sh` | 77 | idem |
| `deploy/mdo.sh` | 185 | `pc::conectar` |
| `deploy/megadaemon-connect.sh` | 92 | `pc::conectar` |
| `deploy/migrate_to_un1ca.sh` | 190 | `pc::rom::migrar_rom` |
| `deploy/patch_csc_recording.sh` | 36 | `movil::instalador::instalar` (CSC) |
| `deploy/phone-recover-from-pc.sh` | 291 | `pc::recuperar::recuperar` |
| `deploy/recover_channels.sh` | 113 | `movil::instalador::canal::recuperar` |
| `deploy/repatch_csc_disclaimer.sh` | 11 | `movil::instalador::instalar` (CSC) |
| `deploy/rom_migrate.sh` | 329 | `pc::rom::migrar_rom` |
| `tools/megadaemon-movil.sh` | 1027 | `movil::instalador::instalar` (GENERADO por `tools/generar-movil.py`) |

### REST (depend on something or there is no native equivalent) — 53 files, 11564 lines
| `deploy/97-megadaemon-keeper.sh` | 422 | usa: 99-megadaemon.sh | `movil::keeper::correr` |
| `deploy/98-cloudflared.sh` | 460 | usa: tunnel-watchdog.sh | `movil::supervisor::correr_tunel` |
| `deploy/99-megadaemon.sh` | 1927 | usa: 98-cloudflared.sh, auto-update.sh, tunnel-watchdog.sh | `movil::supervisor::correr` |
| `deploy/antigravity-task-runner.sh` | 255 | usa: — | `movil::antigravity::correr_ciclo` |
| `deploy/auto-update.sh` | 169 | usa: — | `movil::instalador::auto_update` |
| `deploy/build-arm64.sh` | 44 | usa: — | `tools/build-forense.sh` + cargo de `rust-core` |
| `deploy/fix-entorno.sh` | 13 | usa: instalador-megadaemon.sh | `movil::instalador::fix` |
| `deploy/instalador-megadaemon.sh` | 802 | usa: 98-cloudflared.sh, 99-megadaemon.sh, fix-entorno.sh, relay-pc.sh, tunnel-watchdog.sh | `movil::instalador::instalar` + `pc::instalar::instalar` |
| `deploy/phone-recover.sh` | 497 | usa: 98-cloudflared.sh, 99-megadaemon.sh, tunnel-watchdog.sh, verify_canal.sh | `pc::recuperar::recuperar` |
| `deploy/phone_finalize.sh` | 261 | usa: 99-megadaemon.sh | `pc::instalar::finalizar` |
| `deploy/phone_push_arm64.sh` | 101 | usa: — | FALTA el cliente nativo del push |
| `deploy/relay-pc.sh` | 304 | usa: — | `pc::relay::relay` |
| `deploy/tunnel-watchdog.sh` | 528 | usa: — | `movil::supervisor` (fusionado) |
| `tools/agente-entrega.sh` | 30 | usa: — | `md-agente-entrega` (crates/herramientas) |
| `tools/agy_install_token.sh` | 102 | usa: — | `md-agy-install-token` (crates/herramientas) |
| `tools/build.sh` | 71 | usa: — | **FALTA el equivalente nativo** |
| `tools/build_arm64_md_backup.sh` | 24 | usa: — | **FALTA el equivalente nativo** |
| `tools/compilar-demangle-rust.sh` | 58 | usa: — | **FALTA el equivalente nativo** |
| `tools/completar_subida_movil.sh` | 159 | usa: — | **FALTA el equivalente nativo** |
| `tools/diagnostico-movil.sh` | 50 | usa: — | **FALTA el equivalente nativo** |
| `tools/estado-movil.sh` | 64 | usa: 97-megadaemon-keeper.sh, 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/estado.sh` | 133 | usa: — | **FALTA el equivalente nativo** |
| `tools/extraer-ghidra-script.sh` | 27 | usa: — | **FALTA el equivalente nativo** |
| `tools/git-commit-retry.sh` | 15 | usa: — | **FALTA el equivalente nativo** |
| `tools/kernel_backup_drive.sh` | 113 | usa: — | **FALTA el equivalente nativo** |
| `tools/levantar_instancia.sh` | 169 | usa: phone_finalize.sh, phone_push_arm64.sh, relay-pc.sh | **FALTA el equivalente nativo** |
| `tools/limpieza-emergencia-movil.sh` | 42 | usa: 97-megadaemon-keeper.sh, 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/md-board.sh` | 32 | usa: — | **FALTA el equivalente nativo** |
| `tools/md-recordings.sh` | 129 | usa: — | **FALTA el equivalente nativo** |
| `tools/md-repair-entorno.sh` | 517 | usa: 99-megadaemon.sh, build-arm64.sh, phone_push_arm64.sh, relay-pc.sh, tunnel-watchdog.sh | `md-repair-entorno` (crates/herramientas) |
| `tools/md-telecom.sh` | 34 | usa: — | **FALTA el equivalente nativo** |
| `tools/md_backup_prueba.sh` | 145 | usa: — | **FALTA el equivalente nativo** |
| `tools/md_backup_prueba_launch.sh` | 22 | usa: md_backup_prueba.sh | **FALTA el equivalente nativo** |
| `tools/md_mcp.sh` | 127 | usa: — | `md-mcp` (crates/herramientas) |
| `tools/mdmcp.sh` | 90 | usa: — | `md-mdmcp` (crates/herramientas) |
| `tools/megadaemon_local_doctor.sh` | 218 | usa: phone_finalize.sh, relay-pc.sh | **FALTA el equivalente nativo** |
| `tools/mitm-sqlite.sh` | 18 | usa: — | `md-mitm-sqlite` (crates/herramientas) |
| `tools/nh_backup_phone.sh` | 85 | usa: — | **FALTA el equivalente nativo** |
| `tools/phone_mcp.sh` | 63 | usa: — | **FALTA el equivalente nativo** |
| `tools/re-claude-code.sh` | 51 | usa: — | **FALTA el equivalente nativo** |
| `tools/reconstruir.sh` | 160 | usa: extraer-ghidra-script.sh | **FALTA el equivalente nativo** |
| `tools/recuperar-en-movil.sh` | 607 | usa: 97-megadaemon-keeper.sh, 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/recuperar-movil-v2.sh` | 276 | usa: 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/recuperar-movil.sh` | 261 | usa: 97-megadaemon-keeper.sh, 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/restaurar-movil.sh` | 548 | usa: 97-megadaemon-keeper.sh, 98-cloudflared.sh, 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/sincronizar-key.sh` | 55 | usa: — | **FALTA el equivalente nativo** |
| `tools/subir_binario_movil.sh` | 124 | usa: — | **FALTA el equivalente nativo** |
| `tools/swift_drive_pull.sh` | 99 | usa: swift_extract.sh | **FALTA el equivalente nativo** |
| `tools/swift_extract.sh` | 144 | usa: — | **FALTA el equivalente nativo** |
| `tools/test-energia.sh` | 99 | usa: 99-megadaemon.sh | `md-test-energia` (crates/herramientas) |
| `tools/verificar-movil-dentro.sh` | 523 | usa: 97-megadaemon-keeper.sh, 99-megadaemon.sh, tunnel-watchdog.sh | **FALTA el equivalente nativo** |
| `tools/verificar-movil.sh` | 69 | usa: — | **FALTA el equivalente nativo** |
| `tools/verify_canal.sh` | 228 | usa: — | **FALTA el equivalente nativo** |


**Cómo se retira cada uno**: (1) se borra el fichero, (2) se quita su línea
de `tools/nativo-allowlist.txt`, (3) se comprueba con
`bash tools/check-nativo.sh` que el ratchet baja, (4) `bash
tools/verificar-commit.sh <lo que toque>` ⇒ si el `rustfmt` lo que se toca
es Rust, y el módulo se queda sin referencias ⇒ `md-gates modulos`.

### 4.3 What CANNOT be withdrawn yet (and why)

| script | por qué |
|---|---|
| `deploy/phone_push_arm64.sh` (101) | **falta** el cliente nativo del push al móvil |
| `deploy/drive_stream_acceptance.sh` (105) | **falta** el banco nativo de la descarga de Drive (F4 lo dejó en shell) |
| `tools/megadaemon-movil.sh` (1.027) | es GENERADO por `tools/generar-movil.py`; para retirarlo hay que retirar antes `restaurar-movil.sh` y `verificar-movil-dentro.sh` (sus fuentes) |

---

## 5. THE PYTHON THAT REMAINS

MEASURED: **468** ficheros `.py`, **82.168** líneas (sin `artifacts/`,
`vendor/` ni `target/`).

### 5.1 Irreducible (52,762 lines) — and why

| carpeta | líneas | por qué es irreducible |
|---|---|---|
| `daad/` | 37.967 | DAAD es un subsistema de RE **propio** (su propio harvester, su TUI, sus motores). No tiene equivalente Rust: portarlo es un proyecto, no una tarea. |
| `re_pipeline/` | 7.039 | pipeline de RE (Ghidra/snatcher): es **la herramienta** que genera el Rust, no lo que se nativiza. |
| `reference/python/` | 3.385 | las **referencias originales** (`seere_v11.py` es la fuente de `rust-core/src/seere_v11.rs`). Sin ellas no se puede auditar el Rust. |
| `rust-core/assets/sync_extract.py` | 682 | **embebido** en el binario (`include_str!` en `sync.rs:31`) ⇒ es el extractor que corre en el móvil. |
| `go-retool/`, `core/`, `lto-decomp/` | 3.689 | arnés de RE y el Snatcher original. |

### 5.2 Candidato a nativizar (29.406 líneas, 135 ficheros)

Casi todo es `tools/regenerar-go/` (el pipeline de RE-Go: **infraestructura**,
no producto) y herramientas de análisis.  Los que **sí** son producto y
tienen equivalente Rust:

| Python | líneas | equivalente Rust |
|---|---|---|
| `tools/md_doctor.py` | 435 | `crates/forense/` (el núcleo forense en Rust) |
| `deploy/web_bridge.py` | 338 | `pc::web` + `sync_chats` |
| `tools/bootstrap_canal.py` | 721 | `movil::instalador::canal` + `movil::canal` |
| `tools/check-unsafe.py` | 315 | **BORRADO** (2026-11-30): el gate de `unsafe` es UNO solo (`tools/unsafe_gate.py` + `tools/unsafe-ceiling.tsv`); `tools/check-unsafe.sh` es su wrapper |
| `tools/backup.py` | 309 | `backup_engine` + `backup_vault` (Rust) |
| `tools/kde_discover.py` | 352 | `kdeconnect` (Rust) |

---

## 6. THE 3 REAL LOCKS (they are not code)

1. **La credencial de Drive está REVOCADA** (HTTP 400 `invalid_grant` con las
   dos credenciales del sandbox).  Sin una credencial válida no hay backup,
   ni túnel, ni auto-actualización desde Drive.  Hace falta un cliente OAuth
   **Desktop/TV** (device-code: un clic humano inicial y el daemon renueva
   solo) o una **service account**.  El código de autorrenovación y de
   adopción ya está listo (`movil::drive_renovar` + `google_auth`).
2. **El móvil no es medible desde el sandbox** (ADB bloqueado a nivel de
   `adbd`).  El último veredicto real del móvil fue: **19 PASA / 1 FALLA /
   1 SIN DATOS**, con el daemon al **73,2 %** de CPU (carga del webview, no
   del shell, que va al 0,3-1,2 %).
3. ~~**`signing.rs:4068`** usaba `transmute_copy`~~ — **CERRADO el
   2026-11-30**: la pista "Firma Rust" está hecha (el PKCS#11 se carga con
   `crate::sys::DynLib` = `libloading`, que comprueba el tamaño del tipo de
   cada símbolo) ⇒ `signing.rs` tiene **0 bloques `unsafe`** y **0
   `transmute_copy`**.  Ya no es un bloqueo.

---

## 7. THE ORDER OF ATTACK (so that each step leaves the repo green)

1. **Ola 1 del shell** (§4.2): 20 ficheros, 4.673 líneas, sin dependencias.
   Sube la nativización de 40 % a ~57 %.
2. **La cadena del generador**: `restaurar-movil.sh` + `verificar-movil-dentro.sh`
   → `generar-movil.py` → `megadaemon-movil.sh`.  Con las dos fuentes
   nativizadas, el generador sobra entero.
3. **La cadena del instalador**: `instalador-megadaemon.sh` → `fix-entorno.sh`
   + `relay-pc.sh` → `phone-recover.sh` → `install-phone.sh`.
4. **La cadena del supervisor**: `auto-update.sh` → `99-megadaemon.sh` →
   todo lo que cuelga de él.  Aquí `99-megadaemon.sh` **no se borra** (es el
   legacy embebido): lo que se hace es que deje de ser "producto" y pase a
   "queda" (legacy embebido), y el resto de la cadena sí se borra.
5. **El Python de producto** (§5.2): 6 ficheros con equivalente Rust.
6. **Los 3 bloqueos** (§6).

---

## 8. CÓMO SE TRABAJA CADA PASO

* **Un commit = un ámbito**, con `git add <ruta exacta>` (nunca `-A`).
* Gate obligatorio antes de commitear:
  `bash tools/verificar-commit.sh <las rutas del commit>` (4 s) — que
  comprueba la **sintaxis** (bloqueante), la **geometría de módulos**
  (bloqueante) y el **ratchet de nativización** (bloqueante).
* **Sólo el root compila**: el crate no cabe en 3 GB ⇒ el CI es el validador
  de tipos (15-20 min/ciclo).  Los agentes entregan código + el comando
  exacto de verificación.
* Los secretos: ficheros 0600, nunca en argv ni en logs.

---

## 9. WHAT WAS PLANNED OR DOCUMENTED AND IS NOT YET IMPLEMENTED

REGISTRO (2026-11-30, 23:30 UTC).  Cada fila es algo que **está escrito**
(un plan, una tabla, un doc) pero **no está en el código**.  La columna
"dónde está escrito" es la referencia; la de "MEASURED" es el estado real.

### 9.1 OF THE SHELL (documented in §4 of this part)

| # | lo planificado | dueño | MEASURED del estado |
|---|---|---|---|
| 1 | **Ola 1 de retirada**: 20 ficheros / **4.673 líneas** sin dependencias y con equivalente nativo | root | PENDIENTE: borrar el fichero + quitar su línea de `tools/nativo-allowlist.txt` + `check-nativo.sh` + `md-gates modulos` |
| 2 | **Cliente nativo del push al móvil** (`deploy/phone_push_arm64.sh`, 101) | F5/F6 | **FALTA**: no hay equivalente Rust (bloquea `tools/levantar_instancia.sh` y `tools/md-repair-entorno.sh`) |
| 3 | **Banco nativo de la descarga de Drive** (`deploy/drive_stream_acceptance.sh`, 105) | F4 | **FALTA**: F4 lo dejó en shell |
| 4 | Los **53 scripts de `tools/`** sin equivalente nativo (la tabla de §4.2) | root | PENDIENTE: son la cola larga (≈6.900 líneas) |
| 5 | Las **olas 2-4** (dependientes, por orden topológico) | root | PENDIENTE: el grafo de dependencias está medido en §4.1 |

### 9.2 OF THE PYTHON (documented in §5 of this part)

| # | lo planificado | dueño | MEASURED del estado |
|---|---|---|---|
| 6 | **6 ficheros de Python de producto** con equivalente Rust (`md_doctor.py` 435, `web_bridge.py` 338, `bootstrap_canal.py` 721, `backup.py` 309, `kde_discover.py` 352, …) | root | PENDIENTE.  MEASURED: el Python son 469 ficheros / **81.974 líneas**; el ratchet (`tools/check-python.py`) ya las vigila por familia |
| 7 | Los **29.406 líneas candidatas** de `tools/regenerar-go/` (el pipeline de RE-Go) | root | PENDIENTE, pero es **infraestructura de RE**, no producto del móvil |

### 9.3 DEL `unsafe` Y DE LA CALIDAD (documentado en `docs/AUDIT_UNSAFE_FRONTERA.md`)

| # | lo planificado | dueño | MEASURED del estado |
|---|---|---|---|
| 8 | **`inject.rs` a la frontera** | root | PENDIENTE: 4 bloques `unsafe` (`dlopen`, `waitpid`, `errno`) |
| 9 | **Los crates de payload a su frontera** | root | PENDIENTE: **31 puntos** en `crates/forense`, `crates/hooks-payload` y `crates/injector-payload` (cada uno tiene su `sys.rs`) |
| 10 | **`dlsym(RTLD_DEFAULT)` a la frontera** | root | PENDIENTE: MEASURED hoy en `inject.rs:989` y `crates/injector-payload/src/lib.rs:88,90`.  NO es "abrir una librería" (es buscar un símbolo en el **propio proceso**) ⇒ necesita otro envoltorio, no `DynLib` |
| 11 | **213 `unwrap()` + 19 `expect()` + 1 `panic!()` en PRODUCCIÓN** | root | PENDIENTE (medido por `tools/measure_prod_risk.py`).  La vía es `#![deny(clippy::unwrap_used)]` por módulo (el `context.rs` y el `efectos.rs` ya lo hacen) |
| 12 | **2.546 avisos de `missing_docs`** | todos | PENDIENTE: el lint de raíz es `warn` (no `deny`) ⇒ el CI se llena de ruido.  El plan era subirlo a `deny` cuando el contador llegue a 0 |

### 9.4 PLANS AND AUDITS (written documents, unmade code)

| # | lo planificado | dueño | MEASURED del estado |
|---|---|---|---|
| 13 | **Plan del móvil B+C y robustez R1-R10** | root | PENDIENTE: `docs/PLAN_NATIVO_MOVIL.md` |
| 14 | **Guía de mejora progresiva del RE** | root | LA GUÍA ESTÁ (`docs/RE_MEJORAR_PROGRESIVO.md`) y el pipeline + los índices (161.682 funciones) están versionados ⇒ **falta ejecutar el pipeline con ellos** |
| 15 | **Auditoría de calidad del 23-11** | root | PENDIENTE de re-ejecutar: `docs/AUDITORIA-CALIDAD-2026-11-23.md` |
| 16 | **Antigravity pendiente del 27-11** | root | PENDIENTE: `historico/ANTIGRAVITY_PENDIENTE_20261127.md` |

### 9.5 WHAT IS BLOCKED FROM THE OUTSIDE (it is not code)

| # | qué | MEASURED |
|---|---|---|
| 17 | **La credencial de Drive está REVOCADA** (`invalid_grant`) | Sin ella no hay backup, ni túnel, ni auto-actualización desde Drive.  Hace falta un cliente OAuth **Desktop/TV** o una **service account**; el código de autorrenovación YA está listo (`movil::drive_renovar`) |
| 18 | **El móvil no es medible desde el sandbox** (ADB bloqueado a nivel de `adbd`) | Último veredicto real: **19 PASA / 1 FALLA / 1 SIN DATOS**, daemon al **73,2 %** de CPU (es el webview, no el shell) |
| 19 | **La suite del LS con el token revocado** | **9 PASS + 7 SKIP** (los SKIP son por entorno, no por código: `d731d39` separa PASS/SKIP/FAIL); con credencial vigente daba 16/16 |
| 20 | **`qemu-user-static` no está en el sandbox** | Sin él el LS ARM64 no arranca; el jefe lo restauró a mano extrayendo el `.deb` de Debian (documentado en `docs/ANTIGRAVITY_TEST_SUITE.md`) |
| 21 | El job **`release` del CI** está `skipped` | Falta probarlo en el móvil (auto-actualización de las instancias) |

### 9.6 THE RULE THAT RESOLVES THIS

Nada de lo de arriba se puede cerrar "a ojo": cada fila necesita (1) su
código, (2) el gate que lo vigila, y (3) una medida que demuestre que la
capacidad no se perdió.  El orden que deja el repo verde está en §7.
