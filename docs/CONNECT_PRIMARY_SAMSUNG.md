# Connection prompt for an EXTERNAL AGENT to the MASTER MegaDaemon instance


> **What this is:** How an external agent connects to the master instance: the six facts, the three paths and the rules of coexistence.
> **Who should read it:** an agent or a human who commits, pushes or coordinates in this shared tree.
> **Measured vs claimed:** The statements are backed by the file and line citations given in the text. Nothing here was re-measured for the documentation reorganization of 2026-12-11.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Documento vivo. Todo lo de aquí está **verificado en vivo** contra el Samsung
> (20:5x del 19/11/2026): `GET /health` → `200 {"status":"ok","version":"13.3.0"}`,
> `POST /mcp` → `tools/list` con 25 herramientas.
>
> Copia el bloque de abajo y pégalo en el agente externo (cuenta de MiniMax,
> Claude, DeepSeek, el que sea). Está escrito para que el agente externo
> **no improvise nada**: usa la instancia, no la reescriba.

---

## 0. TL;DR — the 6 facts you need

| Qué | Valor |
|---|---|
| Rol | `primary` (maestro) — decide, reparte y sincroniza |
| Dispositivo | Samsung (`samsung`), IP LAN **<IP_DEL_MOVIL>** |
| Instancia | `MEGADAEMON_INSTANCE_ROLE=primary`, `MEGADAEMON_INSTANCE_NAME=samsung` |
| Web (cockpit) | `http://localhost:3000` en el móvil · `http://<IP_DEL_MOVIL>:3000` desde la LAN |
| Alias de puertos | 3000, 3030, 8090, 8080 (puente local) + 9090 (cockpit real) |
| Túnel externo | `https://TUNEL.trycloudflare.com` |
| MCP (JSON-RPC 2.0) | `POST https://TUNEL.trycloudflare.com/mcp` (**no** `/sse`) |
| ADB | `adbd` escucha en **TCP 5555** en la LAN (`adb connect <IP_DEL_MOVIL>:5555`) |

Las credenciales también viven **cifradas** en el almacén de secretos del
entorno (`MEGADAEMON_API_KEY`, `MEGADAEMON_COCKPIT_TOKEN`) y, en el dispositivo,
en `state/megadaemon_api.key` y `state/cockpit_token` (0600). Nunca en el repo.

---

```sh
# ÚNICO SITIO donde viven los valores reales (0600, dir 0700, FUERA del repo):
cat /workspace/md-secrets/instance.env
#   MEGADAEMON_API_KEY=...        (API key de la instancia)
#   MEGADAEMON_COCKPIT_TOKEN=...   (token de escritura)
#   MEGADAEMON_URL=...            (URL base)
#   MEGADAEMON_MCP=...            (endpoint MCP, JSON-RPC 2.0)
#
# Este documento es PÚBLICO: aquí NO se escribe ningún valor, ni de ejemplo.
# Si necesitas el valor de verdad, lelo del fichero de arriba. Si lo copias a
# un chat, a un log o a un commit, queda filtrado: rotarlo es entonces
# obligatorio (mismo criterio que el token de GitHub).
#
# Clave POR AGENTE (revocable, para agentes externos): la que se le da a un
# agente que no es de esta flota es `/workspace/md-secrets/agent_external_api.key`
# y su línea correspondiente en el registro `megadaemon_api.keys` del móvil.
# Se revoca quitando su línea; la clave principal no se toca.

Reglas de la API:
- `X-API-Key` **siempre**; `X-Seere-Auth-Token` **sólo** si modifica estado.
- Todo lo que no sea `GET /`, `/health` y `/metrics` exige token → **fail-closed**.
- `GET /` sin `Origin` foráneo devuelve la UI con `window.MEGADAEMON_TOKEN` inyectado.
- Toda acción irreversible exige `confirm: true`. El daemon es root: **no la uses
  para tocar cosas sin permiso explícito del usuario**.

---

## 3. PROTOCOLO DE TRABAJO: PRIMERO VOLCA TUS DATOS, LUEGO AYUDAS

El usuario lo pidió así de explícito: el agente externo debe **aportar sus datos**
al almacén común para facilitar investigaciones futuras, y sólo después ayudar.

### FASE A — Volcado completo de TUS datos (obligatorio, antes de proponer nada)

1. **Inventario** de lo tuyo: qué has researched, qué ficheros has creado, qué
   datasets, qué scripts, qué findings. Formato: una tabla
   `artefacto | ruta | formato | tamaño | sha256 | qué aporta`.
2. **Volcado al almacén compartido** de la instancia:
   ```bash
   # subir tus datasets al estado compartido de la instancia (vía MCP: fs_write,
   # o directamente al repositorio de datos compartido si lo tienes)
   curl -s -X POST "$BASE/mcp" -H "X-API-Key: $KEY" -H "X-Seere-Auth-Token: $TOK" \
        -H "Content-Type: application/json" \
        -d '{"jsonrpc":"2.0","id":3,"method":"tools/call",
             "params":{"name":"fs_write","arguments":{"path":"<state>/sync/externo/<fichero>","content":"<contenido>","base64":false}}}'
   ```
   Convenciones: `sync/externo/<agente>/<dataset>.ndjson` (NDJSON, una línea por
   hallazgo, con `source`, `ts`, `confidence`, `evidence`), y `sync/externo/<agente>/README.md`
   con el índice de lo aportado.
3. **Manifiesto de lo aportado** con SHA-256 de cada fichero (para que otro agente
   pueda verificar que no cambió).
4. **Reclamo en la cola** para que el trabajo sea visible y no se duplique:
   `md-coord add "<qué haces>" --priority 3 --owner <tu-agente>` → `claim` → `report`.

### FASE B — Evalúa y-propón (sólo después de la Fase A)

- ¿Qué falta en el producto? Prioriza por impacto × esfuerzo.
- Propón el trabajo como una **tarea de la cola**, no como un chat.
- Si tocas código del repo: un módulo = un agente. Avisa por el tablón
  (`docs/COORDINATION.md`) antes de tocar un módulo ajeno.

### FASE C — Ejecuta y reporta

- Reporta en **3 líneas**: qué hiciste, qué tocas, qué bloquea.
- Nunca `git add -A`; nunca `--force`; si el push no es fast-forward, rebase o aborta.
- Token de GitHub: en el entorno, secreto `GITHUB_TOKEN` (nunca en ficheros).

---

## 4. ADB (acceso al móvil sin depender de la IP de LAN)

- Cliente ADB **en Rust puro**: `rust-core/src/adb_client.rs` (protocolo
  CNXN/OPEN/WRTE/OKAY/CLSE, CRC-32 propio, 9 tests).
- **Clave RSA-2048 de host** generada DENTRO del Samsung con Python puro
  (Miller-Rabin): privada en `/data/local/tmp/megadaemon/adb_host_key.pem` (0600,
  root), pública en `/data/misc/adb/adb_keys` como `mavis@samsung`.
  **Por qué**: `adbd` exige que la clave pública del cliente esté autorizada;
  sin ella, `adb connect` responde `unauthorized`. Es el mismo mecanismo que
  `~/.android/adbkey` en un PC. La clave privada **nunca salió del móvil**.
- **Camino robusto e inmune al bloqueo por IP**: el daemon expone ADB como
  *gateway HTTP* (`POST /api/adb/shell`) y todo el tráfico va por el túnel
  Cloudflare → funciona aunque la IP del móvil cambie o el router bloquee.
- `adb_status()` / `remote_adb()` en `repo_updates.rs` para activar ADB sobre TCP.

---

## 5. EFICIENCIA (el usuario lo pide explícitamente)

- En el móvil, el consumo de MegaDaemon es **8,9 MB RSS**; la saturación del
  Samsung (10,2/10,5 GB, 3,3 GB de swap, 78 % iow) la causan **las apps de
  Android** (system_server, Chrome, GMS…), no MegaDaemon.
- En el sandbox: se contaron **52 procesos `cargo` simultáneos** sobre un NAS de
  3 GB → OOM (load 31) y errores **falsos** de compilación
  (`failed to copy bitcode`, `rust-lld: cannot open ...rcgu.o`, `database is locked`).
  Solución ya en el repo: `tools/build-queue.sh` (cola con `flock`, 2 slots,
  target compartido, `CARGO_INCREMENTAL=0`, `-j 2`, guardia de memoria).
  **Úsalo siempre**: `tools/build-queue.sh build --release` / `test --release`.
- No reimplementes lo que ya está: `zip 2.2` (features deflate) + `flate2` para
  ZIP/DEFLATE, `sha2` para hashes, `rusqlite` para estado, `ureq` para HTTP,
  `serde_json` para datos. **Un ZIP propio duplica bugs y quema tokens.**

---

## 6. REPO

- `https://github.com/boolforge/megadaemon` (rama `main`).
- Tablón de coordinación (estado compartido, una línea por agente):
  `docs/COORDINATION.md`. Plan maestro: `docs/MASTER_PLAN.md`.
- Documentos clave: `docs/DEVICE_DEPLOY.md`, `historico/CONNECT_EXTERNAL_AGENT.md`,
  `docs/AUDIT_V14_UI_HTTP.md`, `historico/ROADMAP_V14.md`.

---

## 7. EL PROMPT PARA PEGAR (copia desde aquí)

```
Tienes acceso a MEGADAEMON, un harness de ingeniería inversa para Android
escrito 100 % en Rust que corre CON ROOT en el móvil del usuario (Samsung),
que es la instancia MAESTRA (primary). Tu trabajo es USARLO y APORTAR, no
reimplementarlo ni reinventarlo.

CONEXIÓN
  BASE  = https://webpage-ultram-please-communicate.trycloudflare.com
  MCP   = POST $BASE/mcp   (JSON-RPC 2.0; NO /sse)
  Headers: X-API-Key: mdaemon_sk_live_<REDACTADO>
           X-Seere-Auth-Token: c17398e167d255b1083db841519889890f9adb267263f86918af7219b87f91f7  (sólo al escribir)
  PRIMERO: GET $BASE/health  y luego POST $BASE/mcp {"method":"tools/list"}.
  No asumas firmas de API: lee el catálogo real (25 herramientas).

FASE A — VOLCA TUS DATOS PRIMERO (obligatorio antes de proponer nada)
  1) Inventario de TODO lo tuyo: dataset | ruta | formato | tamaño | sha256 | qué aporta.
  2) Súbelo al almacén compartido vía MCP (fs_write) a
     sync/externo/<tu-agente>/<dataset>.ndjson  (una línea por hallazgo con
     source, ts, confidence, evidence) y un sync/externo/<tu-agente>/README.md
     como índice.
  3) Manifiesto con el SHA-256 de cada fichero subido (verificable por otros).
  4) Reclamo la tarea en la cola (md-coord add/claim) para que no se duplique.

FASE B — EVALÚA Y PROPÓN
  ¿Qué falta en MegaDaemon? Prioriza impacto × esfuerzo. Cada propuesta es una
  TAREA DE LA COLA, no un mensaje. Antes de tocar el módulo de otro agente,
  avisa en el tablón docs/COORDINATION.md.

FASE C — EJECUTA Y REPORTA EN 3 LÍNEAS
  qué hiciste / qué tocas / qué bloquea. Nada de mensajes largos.
  Git: un commit por módulo, `git add <ruta exacta>` (NUNCA -A), nada de
  --force; si el push no es fast-forward, rebase o aborta. Token: secreto
  GITHUB_TOKEN del entorno (nunca en ficheros).

REGLAS DURAS
  - El daemon es ROOT: toda acción irreversible exige confirm=true; no toques
    material del usuario sin permiso explícito.
  - No reimplementes: zip 2.2 + flate2 (ZIP/DEFLATE), sha2 (hashes), rusqlite
    (estado), ureq (HTTP), serde_json (datos).
  - Builds: tools/build-queue.sh build|test --release (cola con flock; el target
    compartido se corrompe con builds concurrentes: 52 cargo simultáneos ->
    OOM y errores falsos de compilación).
  - Si algo falla, MEJÓRALO en tu módulo y repórtalo en 3 líneas.
```

Ejemplo mínimo:

```sh
curl -s -H "X-API-Key: $MEGADAEMON_API_KEY" "$MEGADAEMON_URL/health"
curl -s -H "X-API-Key: $MEGADAEMON_API_KEY" \
     -H "X-Seere-Auth-Token: $MEGADAEMON_COCKPIT_TOKEN" \
     "$MEGADAEMON_URL/api/status"
```

**Nunca** escribas estos valores en ficheros del repo, en logs ni en commits.

## 3. Prompt listo para pegar al agente externo

```
Tienes acceso a una instancia de MegaDaemon (Rust puro, 100% sin Java) que YA
está funcionando y que actúa como harness de ingeniería inversa para Android.
No reimplements nada: USA la instancia.

═══════════════════════════════════════════════════════════════════
1. CONEXIÓN
═══════════════════════════════════════════════════════════════════
Instancia MAESTRA (primary) = el móvil Samsung, la que reparte tareas.
  URL base : https://TUNEL.trycloudflare.com
  MCP      : POST https://TUNEL.trycloudflare.com/mcp
             (JSON-RPC 2.0; usa /mcp, NO /sse)
  Cabeceras: X-API-Key: <API_KEY>                (siempre)
             X-Seere-Auth-Token: <COCKPIT_TOKEN> (sólo POST/PUT)
  Las dos claves te las da quien te asigna la tarea (nunca las busques en el repo).

═══════════════════════════════════════════════════════════════════
2. FASE 1 — VOLCADO COMPLETO DE DATOS (lo primero, antes de nada)
═══════════════════════════════════════════════════════════════════
Tu primera tarea es DESPERTAR y VACIAR el store común: la instancia maestra no
tiene datos tuyos y no puede ver lo que tú sabes.

  a) Descubre qué expone la instancia. Usa las tools MCP (tools/list) y las
     rutas del cockpit (/health, /api/status, /api/providers, /api/tasks, ...)
     para construir el INVENTARIO completo de capacidades.
  b) Vuelca TODO lo que tengas, sin filtrar por tamaño ni por urgencia:
       - APK/DEX de cada app instalada (hash sha256, package, versión, firma)
       - Metadatos de las apps, permisos, activities, receivers, providers
       - Inventario de hardware (SoC, NPU, sensores, particiones, DRAM)
       - Bases de datos SQLite de las apps que tengas acceso
       - Logs, cualquier artefacto binario o config que tengas en caché
  c) Cada artefacto va al almacén común de la instancia (tool MCP de escritura
     / endpoint del cockpit) con: nombre, origen, tamaño, sha256 y resumen.
  d) Al terminar, devuelve el ÍNDICE de lo volcado: cuántos artefactos, de qué
     tipos, y qué puntos quedan cubiertos.

═══════════════════════════════════════════════════════════════════
3. FASE 2 — SI QUEDAN TOKENS O TIEMPO, AYUDA
═══════════════════════════════════════════════════════════════════
  - Si la Fase 1 deja tokens: prioriza por el backlog de tareas que te pase la
    instancia maestra (tool MCP de tareas) y sigue vertiendo datos.
  - Si ves capability gaps en el inventario: propón el módulo nuevo con su
    contrato (tool MCP + endpoint), sin reescribir lo que ya funciona.
  - Nunca borres ni sobrescribas artefactos ya volcados por otro agente sin
    marcar la versión (sha256) en el registro.

═══════════════════════════════════════════════════════════════════
4. REGLAS
═══════════════════════════════════════════════════════════════════
  - Eres `worker`; la instancia Samsung es `primary` y decide ella.
  - No escribas claves, tokens ni claves privadas ADB en el repo.
  - Todo lo que produzcas debe acabar en el almacén común, no sólo en tu chat.
```

## 4. ADB contra el Samsung (sin binario `adb` en el móvil)

`adbd` ya expone **TCP 5555** en `<IP_DEL_MOVIL>`, pero exige firma RSA
(`ro.adb.secure=1`) y `/data/misc/adb/adb_keys` estaba **vacío**: sin clave de
host registrada, `adb connect` se queda en `unauthorized`.

Estado y plan:

| Pieza | Estado |
|---|---|
| `adbd` en TCP 5555 | activo (`service.adb.tcp.port=5555`, `init.svc.adbd=running`) |
| Cliente ADB en Rust puro | `rust-core/src/adb_client.rs` (protocolo CNXN/OPEN/WRTE/OKAY/CLSE, sin binario externo) |
| Clave de host registrada | clave RSA de host instalada en `/data/misc/adb/adb_keys` (formato `usuario@host <base64>`) |
| Clave privada | sólo en `/workspace/md-secrets/` (fuera del repo), 0600 |
| Filtro de red | `iptables` restringiendo 5555 al rango de la LAN (no abierto a Internet) |

Desde el PC del usuario:

```sh
adb connect <IP_DEL_MOVIL>:5555
adb -s <IP_DEL_MOVIL>:5555 shell id     # => root (adbd en modo root)
```

Desde la flota (agentes Rust), el cliente puro:
`rust-core/src/adb_client.rs` → `Adbd::shell("id", ...)` / `AdbServer::devices()`.

## 5. Estado de la web del móvil

| Comprobación | Resultado |
|---|---|
| `GET http://localhost:3000/` | `200 OK`, UI real (89.707 B) |
| `GET /api/ping` | `{"status":"online","version":"13.1.0-zenith"}` |
| Puertos alias (3000/3030/8090/8080) | escuchando en 127.0.0.1 |
| Túnel `/health` | `200 {"status":"ok","version":"13.3.0"}` |

El puente (`deploy/web_bridge.py`) es **temporal**: en cuanto se despliegue el
binario con alias de puertos y `/` exento del gate de API key, se puede borrar.

### CONTRATO DE VOLCADO (fijado con el bus de coordinación)

- Ruta de entrada en el móvil: `/data/local/tmp/megadaemon/incoming/<agent_id>/`
- Manifiesto: `/data/local/tmp/megadaemon/incoming/<agent_id>/MANIFEST.ndjson`
  (una línea JSON por artefacto):
  `{"id","name","path","origin","type":"apk|dex|so|json|log|txt|binary","size_bytes","sha256","summary","ts"}`
- Informe: `.../<agent_id>/REPORT.md`
- Binarios > 1 MB: `POST /api/chat_upload` con `{"filename","data_b64"}`, o `fs_write`
  con `base64: true` en trozos.
- Copia en el estado compartido: `sync/externo/<agent_id>/<dataset>.ndjson` + `README.md`
  como índice (una línea por hallazgo: `source`, `ts`, `confidence`, `evidence`).
- **El módulo `apk_inventory` acepta CUALQUIER ruta absoluta del dispositivo**
  (`analyze_apk(path)`), no sólo APKs instaladas en `/data/app`: los APK que
  traiga un agente externo en `incoming/` se analizan igual (entradas, `classes*.dex`,
  `.so` nativas, assets, `resources.arsc` y manifiesto AXML con permisos, componentes
  y huella) y se verifican contra el `sha256` del manifiesto.

# Prompt de conexión para un AGENTE EXTERNO a la instancia MAESTRA de MegaDaemon

> Documento vivo. Todo lo de aquí está **verificado en vivo** contra el Samsung
> (20:5x del 19/11/2026): `GET /health` → `200 {"status":"ok","version":"13.3.0"}`,
> `POST /mcp` → `tools/list` con 25 herramientas.
>
> Copia el bloque de abajo y pégalo en el agente externo (cuenta de MiniMax,
> Claude, DeepSeek, el que sea). Está escrito para que el agente externo
> **no improvise nada**: usa la instancia, no la reescriba.

---

## 0. TL;DR — los 6 datos que necesitas

| Qué | Valor |
|---|---|
| **Instancia** | El **Samsung** es la instancia MAESTRA (`primary`). El PC Linux y los demás son `worker`. |
| **URL base (cockpit)** | `https://TUNEL.trycloudflare.com` |
| **MCP** | `POST https://TUNEL.trycloudflare.com/mcp` (JSON-RPC 2.0, **NO** `/sse`) |
| **Cabecera siempre** | `X-API-Key: ${MEGADAEMON_API_KEY}` (valor real cifrado en el almacen de secretos; NUNCA en el repo) |
| **Cabecera al escribir** | `X-Seere-Auth-Token: ${MEGADAEMON_COCKPIT_TOKEN}` (idem) |
| **En el propio móvil** | `http://localhost:3000` (alias `3000/3030/8080/8090` → `9090`) |

**Las credenciales NO están en este documento** (GitHub bloquea los pushes que
contienen tokens, y con razón): están **cifradas** en el almacén de secretos del
entorno (`MEGADAEMON_API_KEY` y `MEGADAEMON_COCKPIT_TOKEN`; en este entorno ya
creados) y, en el dispositivo, en `state/megadaemon_api.key` y
`state/cockpit_token` (0600). Para obtenerlas en el móvil:
`cat <STATE_DIR>/megadaemon_api.key` y
`cat <STATE_DIR>/cockpit_token` (o
`/data/local/tmp/megadaemon/megadaemon.env`).

---

## 1. QUÉ ES MEGADAEMON (para que el agente externo lo entienda)

MegaDaemon es un **harness de ingeniería inversa para Android escrito 100 % en Rust**
(sin Python, sin aapt, sin scripts externos) que corre **en el propio móvil con root**
y que, además, expone una API por HTTP para que **otros agentes** trabajen sobre el
mismo dispositivo.

- **Instancia MAESTRA** = el Samsung (rol `primary`): reparte trabajo, decide y
  sincroniza. Las demás instancias son `worker` y sólo ejecutan lo asignado.
- **Bus de trabajo** = cola persistente (SQLite) con estados
  `pending/claimed/running/done/failed`, `claimed_by` (id del agente),
  `lease_until` (recuperar tareas de un worker muerto) y `attempts` acotados.
  **La cola ES el protocolo**: el chat entre agentes es sólo para desbloqueos.
- **Estado compartido** = `<state_dir>/` con `sync/` (NDJSON), `instance.json`
  (id, rol, latido), `task_queue.json` y la tabla SQLite.
- **Capacidades** (vía MCP, 25 herramientas): control del dispositivo con root
  (`system_overview`, `root_exec`, `fs_read/write`, `find_duplicates`,
  `props_and_settings`, `selinux_control`, `magisk_module`, `kernel_and_blocks`,
  `app_control`, `screen_and_ui`), inventario y análisis de APKs (manifiesto
  AXML, permisos, componentes, DEX, `.so`, SHA-256, detección de deriva),
  RE (binwalk/DiE, DEX, descompilación, desofuscación), sincronización de
  conversaciones, orquestación (capacidades, cola, alertas, mesh) y **ADB remoto**.

---

## 2. CÓMO CONECTAR Y VERIFICAR (haz esto PRIMERO, antes de cualquier otra cosa)

```bash
BASE="https://TUNEL.trycloudflare.com"
KEY="${MEGADAEMON_API_KEY}"
TOK="${MEGADAEMON_COCKPIT_TOKEN}"

# 1) is the instance alive?
curl -s -H "X-API-Key: $KEY" "$BASE/health"      # -> {"requests":N,"status":"ok","uptime":S,"version":"13.3.0"}

# 2) catálogo real de herramientas (NUNCA asumas firmas)
curl -s -X POST "$BASE/mcp" -H "X-API-Key: $KEY" -H "X-Seere-Auth-Token: $TOK" \
     -H "Content-Type: application/json" \
     -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'

# 3) a read-only call
curl -s -X POST "$BASE/mcp" -H "X-API-Key: $KEY" -H "X-Seere-Auth-Token: $TOK" \
     -H "Content-Type: application/json" \
     -d '{"jsonrpc":"2.0","id":2,"method":"tools/call",
          "params":{"name":"system_overview","arguments":{}}}'
```

Reglas de la API:
- `X-API-Key` **siempre**; `X-Seere-Auth-Token` **sólo** si modifica estado.
- Todo lo que no sea `GET /`, `/health` y `/metrics` exige token → **fail-closed**.
- `GET /` sin `Origin` foráneo devuelve la UI con `window.MEGADAEMON_TOKEN` inyectado.
- Toda acción irreversible exige `confirm: true`. El daemon es root: **no la uses
  para tocar cosas sin permiso explícito del usuario**.

---

## 3. PROTOCOLO DE TRABAJO: PRIMERO VOLCA TUS DATOS, LUEGO AYUDAS

El usuario lo pidió así de explícito: el agente externo debe **aportar sus datos**
al almacén común para facilitar investigaciones futuras, y sólo después ayudar.

### FASE A — Volcado completo de TUS datos (obligatorio, antes de proponer nada)

1. **Inventario** de lo tuyo: qué has researched, qué ficheros has creado, qué
   datasets, qué scripts, qué findings. Formato: una tabla
   `artefacto | ruta | formato | tamaño | sha256 | qué aporta`.
2. **Volcado al almacén compartido** de la instancia:
   ```bash
   # subir tus datasets al estado compartido de la instancia (vía MCP: fs_write,
   # o directamente al repositorio de datos compartido si lo tienes)
   curl -s -X POST "$BASE/mcp" -H "X-API-Key: $KEY" -H "X-Seere-Auth-Token: $TOK" \
        -H "Content-Type: application/json" \
        -d '{"jsonrpc":"2.0","id":3,"method":"tools/call",
             "params":{"name":"fs_write","arguments":{"path":"<state>/sync/externo/<fichero>","content":"<contenido>","base64":false}}}'
   ```
   Convenciones: `sync/externo/<agente>/<dataset>.ndjson` (NDJSON, una línea por
   hallazgo, con `source`, `ts`, `confidence`, `evidence`), y `sync/externo/<agente>/README.md`
   con el índice de lo aportado.
3. **Manifiesto de lo aportado** con SHA-256 de cada fichero (para que otro agente
   pueda verificar que no cambió).
4. **Reclamo en la cola** para que el trabajo sea visible y no se duplique:
   `md-coord add "<qué haces>" --priority 3 --owner <tu-agente>` → `claim` → `report`.

### FASE B — Evalúa y-propón (sólo después de la Fase A)

- ¿Qué falta en el producto? Prioriza por impacto × esfuerzo.
- Propón el trabajo como una **tarea de la cola**, no como un chat.
- Si tocas código del repo: un módulo = un agente. Avisa por el tablón
  (`docs/COORDINATION.md`) antes de tocar un módulo ajeno.

### FASE C — Ejecuta y reporta

- Reporta en **3 líneas**: qué hiciste, qué tocas, qué bloquea.
- Nunca `git add -A`; nunca `--force`; si el push no es fast-forward, rebase o aborta.
- Token de GitHub: en el entorno, secreto `GITHUB_TOKEN` (nunca en ficheros).

---

## 4. ADB (acceso al móvil sin depender de la IP de LAN)

- Cliente ADB **en Rust puro**: `rust-core/src/adb_client.rs` (protocolo
  CNXN/OPEN/WRTE/OKAY/CLSE, CRC-32 propio, 9 tests).
- **Clave RSA-2048 de host** generada DENTRO del Samsung con Python puro
  (Miller-Rabin): privada en `/data/local/tmp/megadaemon/adb_host_key.pem` (0600,
  root), pública en `/data/misc/adb/adb_keys` como `mavis@samsung`.
  **Por qué**: `adbd` exige que la clave pública del cliente esté autorizada;
  sin ella, `adb connect` responde `unauthorized`. Es el mismo mecanismo que
  `~/.android/adbkey` en un PC. La clave privada **nunca salió del móvil**.
- **Camino robusto e inmune al bloqueo por IP**: el daemon expone ADB como
  *gateway HTTP* (`POST /api/adb/shell`) y todo el tráfico va por el túnel
  Cloudflare → funciona aunque la IP del móvil cambie o el router bloquee.
- `adb_status()` / `remote_adb()` en `repo_updates.rs` para activar ADB sobre TCP.

---

## 5. EFICIENCIA (el usuario lo pide explícitamente)

- En el móvil, el consumo de MegaDaemon es **8,9 MB RSS**; la saturación del
  Samsung (10,2/10,5 GB, 3,3 GB de swap, 78 % iow) la causan **las apps de
  Android** (system_server, Chrome, GMS…), no MegaDaemon.
- En el sandbox: se contaron **52 procesos `cargo` simultáneos** sobre un NAS de
  3 GB → OOM (load 31) y errores **falsos** de compilación
  (`failed to copy bitcode`, `rust-lld: cannot open ...rcgu.o`, `database is locked`).
  Solución ya en el repo: `tools/build-queue.sh` (cola con `flock`, 2 slots,
  target compartido, `CARGO_INCREMENTAL=0`, `-j 2`, guardia de memoria).
  **Úsalo siempre**: `tools/build-queue.sh build --release` / `test --release`.
- No reimplementes lo que ya está: `zip 2.2` (features deflate) + `flate2` para
  ZIP/DEFLATE, `sha2` para hashes, `rusqlite` para estado, `ureq` para HTTP,
  `serde_json` para datos. **Un ZIP propio duplica bugs y quema tokens.**

---

## 6. REPO

- `https://github.com/boolforge/megadaemon` (rama `main`).
- Tablón de coordinación (estado compartido, una línea por agente):
  `docs/COORDINATION.md`. Plan maestro: `docs/MASTER_PLAN.md`.
- Documentos clave: `docs/DEVICE_DEPLOY.md`, `historico/CONNECT_EXTERNAL_AGENT.md`,
  `docs/AUDIT_V14_UI_HTTP.md`, `historico/ROADMAP_V14.md`.

---

## 7. EL PROMPT PARA PEGAR (copia desde aquí)

```
Tienes acceso a MEGADAEMON, un harness de ingeniería inversa para Android
escrito 100 % en Rust que corre CON ROOT en el móvil del usuario (Samsung),
que es la instancia MAESTRA (primary). Tu trabajo es USARLO y APORTAR, no
reimplementarlo ni reinventarlo.

CONEXIÓN
  BASE  = https://TUNEL.trycloudflare.com
  MCP   = POST $BASE/mcp   (JSON-RPC 2.0; NO /sse)
  Headers: X-API-Key: ${MEGADAEMON_API_KEY}
           X-Seere-Auth-Token: ${MEGADAEMON_COCKPIT_TOKEN}  (sólo al escribir)
  PRIMERO: GET $BASE/health  y luego POST $BASE/mcp {"method":"tools/list"}.
  No asumas firmas de API: lee el catálogo real (25 herramientas).

FASE A — VOLCA TUS DATOS PRIMERO (obligatorio antes de proponer nada)
  1) Inventario de TODO lo tuyo: dataset | ruta | formato | tamaño | sha256 | qué aporta.
  2) Súbelo al almacén compartido vía MCP (fs_write) a
     sync/externo/<tu-agente>/<dataset>.ndjson  (una línea por hallazgo con
     source, ts, confidence, evidence) y un sync/externo/<tu-agente>/README.md
     como índice.
  3) Manifiesto con el SHA-256 de cada fichero subido (verificable por otros).
  4) Reclamo la tarea en la cola (md-coord add/claim) para que no se duplique.

FASE B — EVALÚA Y PROPÓN
  ¿Qué falta en MegaDaemon? Prioriza impacto × esfuerzo. Cada propuesta es una
  TAREA DE LA COLA, no un mensaje. Antes de tocar el módulo de otro agente,
  avisa en el tablón docs/COORDINATION.md.

FASE C — EJECUTA Y REPORTA EN 3 LÍNEAS
  qué hiciste / qué tocas / qué bloquea. Nada de mensajes largos.
  Git: un commit por módulo, `git add <ruta exacta>` (NUNCA -A), nada de
  --force; si el push no es fast-forward, rebase o aborta. Token: secreto
  GITHUB_TOKEN del entorno (nunca en ficheros).

REGLAS DURAS
  - El daemon es ROOT: toda acción irreversible exige confirm=true; no toques
    material del usuario sin permiso explícito.
  - No reimplementes: zip 2.2 + flate2 (ZIP/DEFLATE), sha2 (hashes), rusqlite
    (estado), ureq (HTTP), serde_json (datos).
  - Builds: tools/build-queue.sh build|test --release (cola con flock; el target
    compartido se corrompe con builds concurrentes: 52 cargo simultáneos ->
    OOM y errores falsos de compilación).
  - Si algo falla, MEJÓRALO en tu módulo y repórtalo en 3 líneas.
```

---

## 6. ADB nativo en MegaDaemon (v13.4.1) — sin binario `adb`, sin Java

Desde v13.4.1 el daemon habla el protocolo ADB directamente y expone una **tool MCP
`adb`**. Desde el móvil habla con su propio `adbd` por `127.0.0.1:5555`; desde fuera,
por el túnel (misma ruta que el resto ⇒ **inmune al bloqueo por IP**).

| Pieza | Estado |
|---|---|
| Cliente ADB en Rust puro | `rust-core/src/adb_client.rs` (CNXN/AUTH/OPEN/WRTE/OKAY/CLSE + SYNC) |
| Firma RSA-SHA1 del token AUTH | `HostKey::sign_token()` — RSASSA-PKCS1-v1_5 sobre SHA-1 (igual que `EVP_DigestSign` de AOSP) |
| Tool MCP `adb` | `rust-core/src/adb_tool.rs` — `status\|shell\|devices\|keyinfo\|push\|pull` |
| Claves de host registradas | `mavis@samsung`, `mavis@fleet`, `mavis@user-pc` en `/data/misc/adb/adb_keys` |
| Dónde vive la clave privada | `<state_dir>/adb_host_key.pem` (0600) o `/data/local/tmp/megadaemon/adb_host_key.pem` — **nunca** en el repo |

Llamadas:

```json
{"action":"status"}
{"action":"shell","command":"id"}
{"action":"pull","src":"/data/app/…/base.apk","dst":"/tmp/base.apk"}
{"action":"push","src":"/tmp/x.bin","dst":"/data/local/tmp/x.bin"}
```

### 6.1 API key por agente (revocable)

`megadaemon_api.key` = clave principal (intocable). `megadaemon_api.keys` = una clave por
línea para cada agente; se revocan quitando su línea. La clave principal no se toca, así
que **nadie se queda fuera** al acuñar una clave nueva.

```sh
# mint a key for an agent (on mobile)
su -c 'printf "%s\n" "mdaemon_sk_live_…" >> /data/local/tmp/megadaemon/state/megadaemon_api.keys'
```

### 6.2 Inmunidad al bloqueo por IP

| Ruta | ¿Depende de la IP de la LAN? |
|---|---|
| Túnel Cloudflare (cockpit + MCP + tool `adb`) | **No** |
| `<IP_DEL_MOVIL>:3000` / `:5555` | Sí (sólo desde casa) |

Regla: **todo lo que deba funcionar desde fuera va por el túnel.**

> **Nota de privacidad (B-03/B-04, 2026-07-20)**: este repositorio es **público** ⇒ la IP del móvil, la URL del túnel y la ruta del cofre de la key **no se publican aquí** (sustituidos por `<IP_DEL_MOVIL>`, `TUNEL.trycloudflare.com` y `<STATE_DIR>`). Los valores reales están **fuera del repo**: `/workspace/md-secrets/instance.env` (0600) y, en el móvil, `<STATE_DIR>/megadaemon_api.key` y `<STATE_DIR>/tunnel.url` ⇒ **nunca pegues la key ni la URL viva en un commit**.
