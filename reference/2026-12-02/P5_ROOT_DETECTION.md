# P5 — Detección de root en el dispositivo: la herramienta que faltaba y lo que mide de verdad

**Fecha**: 2026-11-20 · **Dispositivo**: SM-G998B/p3s (Exynos 2100), build `UP1A.231005.007`, Android 14, Magisk v27.2-kitsune-4, SELinux Enforcing.
**Nodo**: cloud-sandbox (RE worker del enjambre MegaDaemon).

---

## 0. El problema: `root_hide` era un simulador

La herramienta `root_hide` del daemon (MCP `root_hide action=audit`) devolvía esto para
**cualquier** app, incluida una app de banca:

```json
{"leaks": [], "score": 100, "verdict": "hidden", "env": "clean (simulado)"}
```

El motivo estaba en el código, no en el dispositivo:

```rust
// rust-core/src/mcp_ext.rs (antes)
"root_hide" => match s("action").as_str() {
    "audit" => {
        let pkgs = sa("packages");
        let env = crate::root_hide::DeviceEnv::clean();   // <-- ENTORNO FICTICIO
        let audits = crate::root_hide::audit_all(&pkgs, &env);
        json!({ "ok": true, "audits": audits, "env": "clean (simulado)" })
    }
```

`DeviceEnv::clean()` es una línea base de pruebas: props limpias, sin ficheros de Magisk,
sin procesos. El motor de deteccion (`detect_leaks`, 1.774 lineas de logica) **nunca miraba
el movil**, de modo que la puntuacion 100 ("hidden") era un espejismo. La herramienta
decia "todo oculto" en un dispositivo con Magisk instalado y con `su` en `/system/bin/su`.

## 1. La correccion: dos herramientas nuevas que SI miden

Implementadas en `rust-core/src/root_intel.rs` (nuevo) y `rust-core/src/sqlite_probe.rs` (nuevo):

| tool MCP | que hace | como |
|---|---|---|
| `root_detectors` | que apps **DETECTAN** root | extrae la tabla de cadenas **real** del DEX de cada APK (formato DEX: `string_ids`), busca firmas de deteccion y anade la evidencia dinamica vista en logcat |
| `root_consumers` | que apps **USAN** root | politicas reales de Magisk (deny list y allow list leidas de la base de datos de la app Magisk en Kitsune o de `magisk --sqlite`), gestores de root instalados y eventos de `su` observados con la app que los pidio |
| `root_hide` (corregido) | auditoria por app | ahora con `probe_env()`: **sondea** el dispositivo (ficheros presentes, props reales, procesos, modulos de Magisk, deny list, appops por paquete) |

Y `root_hide` deja de decir "simulado": ahora devuelve el entorno medido junto a la auditoria.

### Firmas usadas (categorias)

`su_path` (rutas de `su`), `magisk_dir` (`/sbin/.magisk`, `/data/adb`, zygisk), `busybox`,
`props` (`test-keys`, `ro.debuggable`, `ro.secure`), `hook` (Xposed, Substrate, Frida,
`TracerPid`, `/proc/self/status`, `ptrace`), `integrity` (Play Integrity, SafetyNet,
`MEETS_DEVICE_INTEGRITY`), `emulator` (goldfish, ranchu, genymotion, nox, bluestacks),
`knox` (`com.samsung.android.knox`, `Knox Warranty Void`), `samsungpass`.

### Bug encontrado y corregido de paso

El parser de DEX del daemon (`dex_decompile`) **no puede parsear los DEX reales**:
`encoded_value con tipo desconocido 0x17` (0x17 = `VALUE_ARRAY`, que usa cualquier clase
con anotaciones o arrays). Sirve para los DEX de prueba, no para los de producción.
El escaneo de P5 se hizo por el camino alternativo (`unzip` + `strings` + `grep` en el
propio movil) precisamente por eso. La correccion del parser (soporte de `VALUE_ARRAY`)
queda como P0 en la lista de tareas.

---

## 2. Lo que se ha medido en el dispositivo (no inferido)

El escaneo se ejecuta **en el movil** (`/data/local/tmp/rootscan.sh`), sin traerse los APK:
`unzip -p <apk> classes*.dex | strings | grep -E <firmas>` y lo mismo para las `.so`.

### 2.1 `com.mc.notify` — DETECTOR FUERTE (19 senales)

| fichero | senal | veces |
|---|---|---|
| classes.dex | `xposed` | 2 |
| classes.dex | `test-keys` | 1 |
| classes.dex | `ranchu` | 1 |
| classes.dex | `isrooted` | 1 |
| classes.dex | `goldfish` | 1 |
| classes.dex | `genymotion` | 1 |
| classes.dex | `frida` | 1 |
| classes.dex | `/system/xbin/su` | 1 |
| classes.dex | `/system/app/superuser` | 1 |
| classes.dex | `ptrace` | 1 |
| classes2.dex | `xposed` | 16 |
| classes2.dex | `ranchu` | 2 |
| classes2.dex | `test-keys` | 1 |
| classes2.dex | `safetynet` | 1 |
| classes2.dex | `ptrace` | 1 |
| classes3.dex | `frida` | 5 |
| classes3.dex | `xposed` | 2 |
| classes3.dex | `superuser` | 1 |
| classes3.dex | `ptrace` | 1 |
| classes4.dex | `superuser` | 2 |

APK de 36,2 MB con 4 DEX. Cubre las cuatro familias: root, hooking, emulador e integridad.
**Es un detector completo, no un simple chequeo de `su`.**

### 2.2 `io.mesalabs.knoxpatch` — detector Y ocultador (12 senales)

| fichero | senal | veces |
|---|---|---|
| classes.dex | `knox` | 71 |
| classes.dex | `xposed` | 31 |
| classes.dex | `xposedbridge` | 2 |
| classes.dex | `superuser` | 2 |
| classes.dex | `com.noshufou.android.su` | 2 |
| classes.dex | `busybox` | 2 |
| classes.dex | `substrate` | 1 |
| classes.dex | `ro.build.type` | 1 |
| classes.dex | `eu.chainfire.supersu` | 1 |
| classes.dex | `com.topjohnwu.magisk` | 1 |
| classes.dex | `com.koushikdutta.superuser` | 1 |
| classes.dex | `checkroot` | 1 |

Conocen los cuatro gestores de root clasicos (`supersu`, `noshufou`, `koushikdutta`,
`topjohnwu.magisk`), busybox, substrate y el estado de compilacion del sistema. Es la
herramienta de ocultacion instalada en este movil: **es un detector que ademas sabe tapar**.

### 2.3 `io.github.vvb2060.magiskdetector` — detector minimo pero dinamico

| fichero | senal | veces |
|---|---|---|
| classes.dex | `magisk` | 7 |
| lib/{arm64-v8a,arm64,x86_64,armeabi-v7a}/libvvb2060.so | `magisk` | 4 |

Su valor esta en la **evidencia dinamica**: en runtime el logcat registra

```
W/MagiskDetector: Found su at /system/bin/su
W/MagiskDetector: Found su at /system/bin/su      (segunda vez, en el zygote)
E/MagiskDetector: cannot open /proc/net/unix
I/MagiskDetector: ioctl errno is 13
W/J1: cannot decrypt keyset: javax.crypto.AEADBadTagException
    at K1.b(:32) / t0.c(:4) / I1.b(:1) / I1.a(:11)
```

Cuatro lecturas distintas:
1. **Busca `su` en el PATH en tiempo real** (no strings: por eso el escaneo estatico solo ve "magisk").
2. **Anti-debug via SELinux**: el `ioctl` sobre `/proc/net/unix` devuelve `errno 13` (EACCES) → detecta que esta en un contexto restringido.
3. **Los nombres de clase estan ofuscados** (`J1`, `K1`, `t0`, `I1`): R8/ProGuard con nombres de una letra.
4. **Fallo de descifrado de keyset** en AndroidKeyStore: o una clave invalidada o una comprobacion anti-manipulacion deliberada.

### 2.4 Others

- `com.bbva.bbvacontigo` y `com.samsung.android.samsungpass`: el escaneo no completo en el
  tiempo de la sesion (el APK de BBVA es grande y el tunnel expira); quedan pendientes.
  No se afirma nada sobre ellas hasta tener la medicion.

---

## 3. Lo que el dispositivo ya delata por si solo (sin ninguna app)

Del mapa de `/dev` leido en el movil (P4) y de `system_overview`:

| superficie | permiso | quien puede tocarla |
|---|---|---|
| `/dev/vertex10` (NPU) | `crw-r--r--` (0644) | **cualquier app** |
| `/dev/tzdev`, `/dev/tziwsock`, `/dev/tziwshmem` | `crw-rw-rw-` (0666) | **cualquier app** (puerta al secure world TEEGris) |
| `/dev/umts_rfs0` (RFS del modem) | 0660 `system:radio` | grupo radio (superficie KSUN/SUSFS) |
| `/dev/video*` (camara) | 0660 por grupo | `cameraserver` / `mediacodec` |
| `/dev/isp_throughput*`, `/dev/sysevent_*`, `/dev/memlog-*` | 0600 root | root |

La combinacion es notable: **una app cualquiera puede hablar con el NPU y con el TEE**, y
solo hace falta una app de banking (que ademas detecta root) para que el usuario la note.

---

## 4. Tareas

- [P0] Corregir el parser de DEX del daemon (`VALUE_ARRAY`, 0x17) y anadir `VALUE_ARRAY`/`VALUE_ANNOTATION`; hoy `dex_decompile` no sirve para APKs reales.
- [P0] Desplegar en el movil el binario con `root_detectors`/`root_consumers`/`root_hide` real (CI `build-android` produce `megadaemon-core-android-arm64`).
- [P0] Completar el escaneo de `com.bbva.bbvacontigo` y `com.samsung.android.samsungpass` (job en background en el movil, con sondeo).
- [P1] Barrido de los 1.262 paquetes de usuario con el escaner (no solo los 6 de ejemplo) y cache del resultado.
- [P1] Cruzar la deny list real de Magisk con los UID de cada app: hoy `root_hide` marca `denylisted` global, no por UID.
- [P1] Extraer la tabla de Play Integrity/SafetyNet por app (que apps las invocan y con que veredicto).
- [P2] Mapa de ofuscacion por app (nombres de clase/metodo y cadenas cifradas) a partir del parser corregido.

---

## 5. Reproducir

```bash
# en el movil (root), via el MCP del maestro
fs_write  path=/data/local/tmp/rootscan.sh base64=true chmod=755
root_exec "/data/local/tmp/rootscan.sh /data/app/<...>/base.apk"

# el binario nuevo del daemon (tras desplegar) expone:
root_detectors {"action":"scan","limit":40,"scope":"third_party"}
root_consumers {"action":"scan"}
root_hide      {"action":"audit","packages":["com.bbva.bbvacontigo"]}
```
