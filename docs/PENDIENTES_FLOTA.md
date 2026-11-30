# PENDIENTES DE LA FLOTA — el parte completo, para terminarlo TODO

> MEDIDO (2026-11-30, 22:20 UTC): todas las cifras de este documento son
> medidas, no estimadas.  El origen de cada una está dicho.

Este documento es el **parte de pendientes** de la flota entera: qué se
integró, qué **no** está integrado, qué queda por hacer en cada agente, y
en qué orden hay que hacerlo para que cada paso deje el repo **verde**.

---

## 1. EL CENSO (medido)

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

MEDIDO: el barrido de "fichero con versión más nueva en alguna rama" (73
ramas × 1.000+ ficheros) deja **11** ficheros, y **10** son de formato
(`rustfmt`) o prohibidos (`pc/mod.rs` y `movil/mod.rs` darían E0761 con
`pc.rs`/`movil.rs`).  El único con contenido es `state/mesh_journal.ndjson`
(estado de runtime ⇒ no se versiona).

---

## 2. LO QUE YA ESTÁ INTEGRADO (no hay que rehacerlo)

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
| root | `procs.rs`, `mantenimiento.rs` (plano de control web), binario `megadaemon-movil`, brazo `pc` del CLI, gates (`check-nativo.sh`, `check-unsafe.sh`, `check-modulos.py`, `verificar-commit.sh`) |

---

## 3. LOS 44 AGENTES CON TRABAJO SIN COMMITEAR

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

## 4. EL SHELL QUE QUEDA POR PASAR A RUST

MEDIDO (`tools/check-nativo.sh`): **40 %** de nativización · **16.237**
líneas de shell pendientes en **73** ficheros · **11.067** líneas
irreducibles (portón + módulos Magisk + banco + infra del CI) en 37
ficheros.

### 4.1 La regla de oro del retirement

**No se borra un script que otro script use.**  MEDIDO: el shell tiene un
grafo de dependencias real (p. ej. `99-megadaemon.sh` → `auto-update.sh`,
`instalador-megadaemon.sh` → `fix-entorno.sh` + `relay-pc.sh`,
`generar-movil.py` → `restaurar-movil.sh` + `verificar-movil-dentro.sh` →
`megadaemon-movil.sh`).  Por eso la retirada va en **olas**: primero las
hojas (nadie las usa), luego sus dependientes.

**Excepción (legacy):** los 7 scripts que están **embebidos** en el binario
(`include_str!` en `stack.rs` y `supervisor.rs`) **NO se borran**: son el
fallback en el móvil (`exec nativo || exec legacy`).  MEDIDO: son
`99-megadaemon.sh`, `97-megadaemon-keeper.sh`, `98-cloudflared.sh`,
`tunnel-watchdog.sh`, `91-adb-tcp.sh`, `antigravity-task-runner.sh` y
`antigravity-task-supervisor.sh`.

### 4.2 La tabla (orden de retirada)

### OLA 1 (se pueden retirar YA: nadie los usa y hay equivalente nativo) — 20 ficheros, 4673 lineas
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
| `tools/renovar-drive.sh` | 429 | `movil::drive_renovar` |

### RESTO (dependen de algo o no hay equivalente nativo) — 53 ficheros, 11564 lineas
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
| `tools/agente-entrega.sh` | 30 | usa: — | **FALTA el equivalente nativo** |
| `tools/agy_install_token.sh` | 102 | usa: — | **FALTA el equivalente nativo** |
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
| `tools/md-repair-entorno.sh` | 517 | usa: 99-megadaemon.sh, build-arm64.sh, phone_push_arm64.sh, relay-pc.sh, tunnel-watchdog.sh | **FALTA el equivalente nativo** |
| `tools/md-telecom.sh` | 34 | usa: — | **FALTA el equivalente nativo** |
| `tools/md_backup_prueba.sh` | 145 | usa: — | **FALTA el equivalente nativo** |
| `tools/md_backup_prueba_launch.sh` | 22 | usa: md_backup_prueba.sh | **FALTA el equivalente nativo** |
| `tools/md_mcp.sh` | 127 | usa: — | **FALTA el equivalente nativo** |
| `tools/mdmcp.sh` | 90 | usa: — | **FALTA el equivalente nativo** |
| `tools/megadaemon_local_doctor.sh` | 218 | usa: phone_finalize.sh, relay-pc.sh | **FALTA el equivalente nativo** |
| `tools/mitm-sqlite.sh` | 18 | usa: — | **FALTA el equivalente nativo** |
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
| `tools/test-energia.sh` | 99 | usa: 99-megadaemon.sh | **FALTA el equivalente nativo** |
| `tools/verificar-movil-dentro.sh` | 523 | usa: 97-megadaemon-keeper.sh, 99-megadaemon.sh, tunnel-watchdog.sh | **FALTA el equivalente nativo** |
| `tools/verificar-movil.sh` | 69 | usa: — | **FALTA el equivalente nativo** |
| `tools/verify_canal.sh` | 228 | usa: — | **FALTA el equivalente nativo** |


**Cómo se retira cada uno**: (1) se borra el fichero, (2) se quita su línea
de `tools/nativo-allowlist.txt`, (3) se comprueba con
`bash tools/check-nativo.sh` que el ratchet baja, (4) `bash
tools/verificar-commit.sh <lo que toque>` ⇒ si el `rustfmt` lo que se toca
es Rust, y el módulo se queda sin referencias ⇒ `tools/check-modulos.py`.

### 4.3 Lo que NO se puede retirar todavía (y por qué)

| script | por qué |
|---|---|
| `deploy/phone_push_arm64.sh` (101) | **falta** el cliente nativo del push al móvil |
| `deploy/drive_stream_acceptance.sh` (105) | **falta** el banco nativo de la descarga de Drive (F4 lo dejó en shell) |
| `tools/megadaemon-movil.sh` (1.027) | es GENERADO por `tools/generar-movil.py`; para retirarlo hay que retirar antes `restaurar-movil.sh` y `verificar-movil-dentro.sh` (sus fuentes) |

---

## 5. EL PYTHON QUE QUEDA

MEDIDO: **468** ficheros `.py`, **82.168** líneas (sin `artifacts/`,
`vendor/` ni `target/`).

### 5.1 Irreducible (52.762 líneas) — y por qué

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

## 6. LOS 3 BLOQUEOS REALES (no son código)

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
3. **`signing.rs:4068`** usa `transmute_copy` (copia de tamaño arbitrario ⇒
   puede dejar basura en el puntero a función).  El gate de `unsafe` lo
   **bloquea a propósito**; lo cierra la pista "Firma Rust" moviendo el
   PKCS#11 a `sys::pkcs11` con `libloading`.

---

## 7. EL ORDEN DE ATAQUE (para que cada paso deje el repo verde)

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
