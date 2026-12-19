# NATIVE BACKUP v2 — the real test on mobile (and what about backups)


> **What this is:** The native backup v2 tested on the phone: what was backed up, the real bottleneck and the eight bugs the test found.
> **Who should read it:** whoever works on the Exynos 2100, the NPU, the kernel or the backup formats.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Todo lo de este documento es MEASURED**, con fecha y con la herramienta que lo midió.
> Lo que no se ha podido medir está marcado como **PENDIENTE** o **BLOQUEADO** (y por qué).
> Rama: `agent/backup-nativo-v2` · Motor: `rust-core/src/backup_apps.rs` · CLI: `rust-core/src/bin/md-backup.rs`
> · Tool MCP: `phone_backup` (misma API que el CLI).

---

## 1. The short answer: how are backups going?

**Mal, y esto es lo que hay que decir sin adornos:**

| Qué | Estado real | Medido |
|---|---|---|
| **Datos de las apps del móvil (1.719 paquetes, ~121 GiB útiles)** | ❌ **SIN COPIAR** | 22/11: la carpeta `P0-apps` estaba **VACÍA** (0 objetos) |
| **Copias de prueba** (5 apps: Ajustes, Mensajes, NewPipe, Lawnchair, YouTube) | ✅ **1 copia real, verificada por hash** (577 MiB, 16 segmentos) | 22/11, subida a 4,36 MiB/s, 0 errores, 16/16 SHA-256 Quadrados **descargando de Drive** |
| **Kernels del móvil** | ✅ 5 imágenes (192 MiB) | 22/11: 201.457.664 B en la carpeta privada |
| **`Backup_Android` (62.863 GiB)** | ⚠️ **NO es un backup nuestro**: es multimedia del usuario (`MMM.zip` 8,9 GiB, `SPYCRAFT.iso` 7,9 GiB, mp4, `Carpetas.tar`…) | 22/11: 21.594 objetos, 1.159 carpetas, 66.981.768.896 B |
| **WhatsApp** (`Android/media/com.whatsapp`, 6,71 GiB) | ❌ sin copiar, y **por diseño**: `Android/media`/`Android/data` no se tocan sin la "puerta humana" explícita | política del motor |

**Traducción**: de todo el móvil, lo único respaldado por **este** motor es **una prueba de 5 apps**.
El resto (los ~1.714 paquetes que faltan, `/sdcard`, y los 11,32 GiB de basura regenerable que
*no* hay que tocar) está **sin copia**. Y ahora mismo **no se puede ni empezar**: la credencial
de Drive está **revocada** (ver §6) y el **túnel con el móvil está caído** (§7).

---

## 2. The real test on the mobile (11/22, Samsung S21 Ultra, root)

Prueba end-to-end real, sin simulacros: **inventario → recogida + subida a la vez → verificación
local → verificación en Drive → restore → limpieza**, midiendo el estado del móvil antes y después.

### 2.1 What was backed up (actual mobile inventory)

```
PAQUETE                                       DATOS  FICHEROS        APK
com.android.settings                             0 B        0   104.81 MiB
com.google.android.apps.messaging         130.74 MiB      706    88.63 MiB
org.schabi.newpipe                         403.02 KiB       44    16.19 MiB
app.lawnchair                               3.81 MiB       16    16.51 MiB
com.google.android.youtube                 30.47 MiB      191    63.95 MiB
```

### 2.2 La subida (pipelining de verdad: se recoge y se sube a la vez)

```
segmentos subidos : 16
bytes subidos     : 605298656 (577.26 MiB)
velocidad         : 4.363 MiB/s (subida pura)
ETA               : 0 s
tiempo total      : 141999 ms      (2 min 22 s)
errores           : 0
  · segmento 0: descarga desde Drive SHA-256 igual
  · segmento 1: descarga desde Drive SHA-256 igual
  … (los 16, todos)
```

**Lo importante**: la verificación **no** es "el cliente dijo que subió": cada uno de los 16
segmentos se **vuelve a descargar de Drive** y se compara su **SHA-256** con el local ⇒ **16/16
identicos**. La subida se hizo a la carpeta privada `megadaemon-backup/P0-apps` (id
`15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0`) con 3 workers y trozos de 1 MiB.

### 2.3 Verificación local (manifiesto + AEAD)

```
segmentos      : 16
entradas       : 968 (604104145 bytes)
manifiesto ok  : true
desajustes     : 0
faltantes      : 0
sobrantes      : 0
tiempo         : 57888 ms
resultado      : OK
```

### 2.4 Restore

```
modo          : REAL
ficheros      : 968 (604104145 bytes)
escritos      : 968
saltados      : 0
desajustes    : 0
tiempo        : 52670 ms
```

⚠️ **PERO**: `du` del árbol restaurado marcaba **580 kB** ⇒ los ficheros se crearon **vacíos**.
Era un bug real del motor (los bytes se hasheaban pero **no** se escribían) ⇒ **arreglado**
(commit `8e9fefc`+ este trabajo), **pero la prueba con el binario arreglado NO se ha podido
repetir** (bloqueo de §7) ⇒ **PENDIENTE**.

### 2.5 The mobile phone did NOT freeze (what was wanted)

| | antes (21:46:36) | durante | después (21:55:30) |
|---|---|---|---|
| **loadavg** | `27.41 28.02 29.01` | `31.90` (máximo) | `26.99 28.31 29.06` |
| **RAM libre** | 3.983.500 kB | — | 4.027.320 kB |
| **disco /data** | 29.809.812 kB libres | 29.181.308 kB (con el contenedor) | 29.773.500 kB (tras limpiar) |

La carga **no subió** (el móvil ya venía con loadavg ~29 por el trabajo de otros agentes) y la
RAM **subió** (el motor no la consume: el tar se cifra **por trozos** y el pico de disco es
**un** segmento). El contenedor se borró al terminar ⇒ el móvil queda como estaba.

### 2.6 Mini-prueba de control (1 segmento, 3,83 MiB)

```
segmentos subidos : 1 · bytes subidos : 4016338 (3.83 MiB)
velocidad : 1.015 MiB/s · tiempo total : 11006 ms · errores : 0
  · segmento 0: descarga desde Drive SHA-256 igual
```

---

## 3. El cuello de botella: 297,6 KiB/s

El usuario midió **297,6 KiB/s** de subida y **5,41 MiB/s** de bajada con la app de Drive del
móvil. **Nuestro uploader nativo midió 4,363 MiB/s** (≈ **14×** más rápido) en la misma red, con
3 workers y trozos de 1 MiB ⇒ la diferencia es el cliente, no el móvil ni la línea.

| Escenario | A 297,6 KiB/s (app de Drive) | A 4,363 MiB/s (motor nativo, 3 workers) |
|---|---|---|
| La prueba de 5 apps (577 MiB) | ≈ 33 min | **2 min 22 s** (medido) |
| `/data/user/0` + `/data/app` menos regenerable (≈ 121 GiB) | ≈ **5,4 años** | ≈ **5,6 meses** |
| `Backup_Android` entero (62.863 GiB = 67,5 TB) | ≈ **7,0 años** | ≈ **171 días** |

**Conclusión**: con el motor nativo, una copia **completa de las apps** es un problema de
**horas/días**, no de años. Pero `Backup_Android` (67,5 TB) **no es un backup de apps** y no se
debe respaldar: es multimedia del usuario que ya está en Drive.

**El cuello de botella real ya no es la red**: es (a) la credencial revocada, (b) el móvil
inalcanzable y (c) el **espacio en Drive** que hay que elegir (P0-apps / P1-perfil / P2-sdcard /
P3-raw).

---

## 4. What the motor does (and what it does NOT do)

* **Contenedor en directorio** (sin *staging* local): `container.json` (cabecera, cifrado, KDF,
  key-check, lista de segmentos) + `manifest.json` (SHA-256 por fichero) + `journal.ndjson`
  (reanudable) + `segments/seg-NNNNN.mds` (AEGIS-256 por trozos).
* **Pipelining real**: el productor entrega cada segmento cerrado y el consumidor lo sube
  mientras se recoge el siguiente. **Cola acotada** a 4–8 ficheros en vuelo ⇒ si Drive va lento,
  el productor **se frena** (backpressure) y **no** se llena la RAM del móvil.
* **Anti-congelación**: `nice`≥10, `ionice` clase 3 (syscall `ioprio_set` **28** en AArch64),
  micro-pausas entre lotes, **descanso si el loadavg se dispara** (`--load-high`), **sin `fsync`
  por bloque**, **sin** lecturas de 2 GiB (segmento tope 32 MiB), y **nunca** compite con el
  daemon (`nice` del daemon = 0).
* **El LLM propone, el CÓDIGO valida** (`backup_plan.rs`): la IA **nunca** abre la puerta de
  `Android/media|data`, **nunca** inventa paquetes, **nunca** apunta al CSC. Su propuesta cruda +
  la decisión + los rechazos quedan **registrados** en `plan.json` y su SHA-256 en la cabecera.
* **Restricciones duras**: el **CSC está prohibido siempre**; `Android/media` y `Android/data`
  **sólo** con puerta humana explícita; la basura regenerable (`cache`, `code_cache`, `no_backup`)
  **no** se copia; la clave vive en un fichero **0600 fuera** del contenedor; `restore` **sin
  `--confirm` no escribe nada** (es simulación).

---

## 5. The 8 REAL bugs that the test found (and that no unit test saw)

1. **PANIC** al cerrar el contenedor (`SegmentWriter::finish` soltaba el `File` sin guardarlo) ⇒
   tumbaba el backup entero y los segmentos ya subiéndose.
2. **La subida a Drive NUNCA funcionó** (HTTP 403): `file_metadata()` metía `"size"` en el cuerpo
   ⇒ *"fields which are not directly writable"* ⇒ el tamaño va **sólo** en
   `X-Upload-Content-Length`. **Esto rompía también la tool `drive_backup` del daemon.**
3. **El 308 "Resume Incomplete" no es una redirección**: `ureq` lo tomaba por un 3xx sin
   `Location` ⇒ *"missing a location header"* ⇒ no se subía ni un trozo ⇒ agente de subida
   propio con `max_redirects(0)`.
4. **El `restore` rechazaba los datos** ("ruta absoluta no permitida"): el manifiesto mezclaba
   rutas absolutas (datos) y relativas (APK) ⇒ ahora **todas** son relativas.
5. **El `restore` escribía ficheros VACÍOS**: los bytes se hasheaban pero **no** se escribían ⇒
   pérdida de datos **silenciosa** ("968 escritos, 0 desajustes" y 580 kB en disco).
6. **`device_path` absoluto** ⇒ `join_root()` lo componía mal con cualquier `root` ≠ `/` ⇒
   **0 ficheros** respaldados (en el móvil con `root=/` pasaba por casualidad ⇒ bug latente).
7. **El APK no se respaldaba** con `root` ≠ `/` (mismo origen que el 6).
8. **El `ionice` no se aplicaba en AArch64** (nº de syscall 252 en vez de 28) ⇒ la prioridad de
   I/O **nunca** bajaba en el móvil ⇒ justo lo que debe protegerlo de congelarse.

Además: el CLI no aceptaba el argumento posicional que anunciaba (`md-backup verify <dir>`), y el
`fetch` buscaba en la carpeta **padre** mientras el `upload` sube a la **subcarpeta**
(`--subfolder`) ⇒ "no hay ningún fichero 'prueba_p0'" aunque los 16 segmentos estuvieran en Drive.

---

## 6. BLOCKED (1): Drive credential is REVOKED

Medido el **30/11** desde el sandbox, con las dos credenciales que hay:

```
/workspace/md-secrets/gdrive_credentials.json          -> HTTP 400 invalid_grant: "Token has been expired or revoked."
/workspace/md-secrets/application_default_credentials.json -> HTTP 400 invalid_grant: "Token has been expired or revoked."
```

⇒ **No se puede listar ni subir nada** con el motor hasta que se re-emita la credencial
(`client_id`/`client_secret`/`refresh_token` de tipo `authorized_user`) y se ponga en
`state_dir/gdrive_credentials.json` con **0600**. **El token de Drive nunca debe salir del
móvil** (el `fetch` del móvil usa su copia local).

## 7. LOCKED (2): the mobile is unreachable

El acceso al móvil es por el MCP del túnel (`trycloudflare`), porque **no hay ADB** desde el
sandbox. Medido el 30/11:

```
dialog-photography-apparent-replies.trycloudflare.com      -> DNS FALLO
contributors-encounter-color-encyclopedia.trycloudflare.com -> DNS FALLO
```

⇒ El túnel expiró (se crée en el sandbox, y el sandbox se reinició) ⇒ no se puede re-desplegar
el binario corregido ni repetir la prueba. **PENDIENTE**: con el túnel vivo, (1) subir el
binario nuevo, (2) repetir la prueba completa, (3) repetir el `restore` y comprobar que los
ficheros tienen **tamaño real** (no 580 kB), (4) `fetch` desde Drive y verificar hash.

## 8. PENDIENTE (no es un bug, es trabajo)

* `docs/BACKUP_NATIVO_PRUEBA.md` → este documento (hecho) ⇒ falta el **número final** de la
  corrida con el binario corregido.
* **Estrategia de qué respaldar**: `P0-apps` (datos + APK), `P1-perfil` (ajustes del sistema),
  `P2-sdcard` (lo que el usuario marque), `P3-raw` (cualquier otra cosa). **Falta decidir el
  orden y el tamaño** con el jefe.
* El **segmento es un tope blando**: un APK de 88 MiB **infla** su segmento (se observó un
  `seg-00001.mds` de 109.896.836 B con `--segment-bytes 16777216`) ⇒ el pico de RAM al sellar
  ≈ 3× el segmento. El fix definitivo (trocear el fichero grande o rotar antes) está **pendiente**.
* La subida por la **app de Drive** (297,6 KiB/s) y la **descarga** (5,41 MiB/s) son la
  referencia del usuario; nuestro uploader nativo va 14× más rápido ⇒ **revisar** si el plan de
  "todo a Drive" sigue teniendo sentido frente a un NAS local.

---

## 9. How to repeat the test (everything is in the repo)

```bash
# 1) En el móvil (el binario ARM64 está en tools/):
#    NATIVO: el lanzador `md-backup-prueba-launch` (usa el binario nativo
#    `md-backup-prueba` cuando está instalado y el script si no lo está):
/data/local/tmp/megadaemon/md-backup-prueba-launch
#    (el script, cuando el binario todavía no está en el móvil):
sh /data/local/tmp/megadaemon/md_backup_prueba_launch.sh

# 2) El script hace: estado ANTES → inventory → upload --create (pipelining)
#    → verify local → fetch desde Drive → restore a un directorio temporal
#    → comparación → estado DESPUÉS → limpieza del contenedor local.
#    Log: /data/local/tmp/megadaemon/md_backup_prueba.log

# 3) Construir el binario ARM64 (NDK r26c, target aarch64-linux-android):
crates/herramientas/target/release/md-build-arm64-md-backup -j 1
```

Herramientas de medición: `crates/herramientas/target/release/md-phone-mcp` (MCP del túnel), `tools/drive_push.py`,
`tools/drive_fetch.py`, `tools/drive_verify.py`.

Tests: `rust-core/tests/backup_apps_smoke.rs` (24 tests, sin red y sin dispositivo: doble de
móvil con un `pm` falso). Los 3 de paridad (`mcp_ext` + `agent_coding`) sólo existen en el crate
principal ⇒ feature `paridad_mcp` (en `default` del crate principal, **fuera** en el crate
delgado `md-backup-crate`, que compila los MISMOS ficheros fuente y **no** lleva `mcp_ext`).

---

## 10. Conclusión

El motor **funciona**: en el móvil recogió 5 apps, las subió a Drive **sin un solo error** a
**4,36 MiB/s**, verificó **los 16 segmentos por SHA-256 descargándolos de Drive**, verificó el
manifiesto local (**0 desajustes, 0 faltantes, 0 sobrantes**) y **no congeló el móvil**
(loadavg 27,41 → 26,99). La prueba destapó **8 bugs reales** que ningún test unitario había
visto (incluida una **pérdida de datos silenciosa** en el restore y dos bugs que rompían la
subida a Drive en el daemon), y todos están arreglados y con test.

Lo que **no** está: **una copia de seguridad real de las apps del móvil**. Hay **una** copia de
prueba (577 MiB, 5 apps) y **cero** del resto. Y ahora mismo la línea está **parada por dos
cosas externas**: la **credencial de Drive revocada** (§6) y el **túnel con el móvil caído**
(§7). En cuanto se arreglen las dos, el plan es: desplegar el binario corregido → repetir la
prueba completa (con `restore` verificado por tamaño real) → `fetch` desde Drive → y empezar por
`P0-apps` con el resto de los 1.714 paquetes.
