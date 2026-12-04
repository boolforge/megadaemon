# P4 — ioctls propios del vendor Samsung/Exynos 2100

**Fecha**: 2026-11-20 · **Alcance**: `vendor_root/lib64` + `product_root/lib64` de la imagen reconstruida del producto (VN-ROM One UI 8)  
**Verificado en el dispositivo**: SM-G998B/p3s (Exynos 2100), build `UP1A.231005.007`, vía MCP del maestro.

## 0. Metodología y corrección de una falsa cifra

La primera versión del extractor (`p4_ioctl_scan.py`) daba **5.955 códigos de ioctl en 235 librerías**. Era un **falso positivo**: la búsqueda del valor de `w1` se hacía 80 instrucciones hacia atrás **sin detenerse en fronteras de control de flujo**, de modo quetomaba constantes de otros basic blocks y de otras funciones. 3.373 de esos códigos tenían además una letra de tipo no imprimible (`_IO('?',93)`, `_IO('?',32)`…), lo que delata el ruido.

**Ese dato queda RETIRADO.** El extractor v2 (`tools/p4_ioctl_scan2.py`) aplica tres correcciones:

1. La búsqueda de `w1` se detiene en cualquier transferencia de control (`bl/blr/ret/b/br/cbz/cbnz/tbz/tbnz/svc`) y tiene una ventana de 12 instrucciones.
2. El código debe decodificar como `_IOC` válido: tamaño ≤ 0x4000 y letra de tipo imprimible (0x21–0x7E).
3. **Test de regresión**: sobre el binario real del NPU descargado del móvil debe devolver *exactamente* los 9 códigos VS4L verificados a mano. Resultado: `esperado 9, obtenido 9 -> OK`.

Control negativo adicional: `cat`/`date`/`base64` son el **mismo binario** (toybox 0.8.3-android, md5 `2e116e56…`, hardlink) y devuelven 13 ioctls reales de terminal (`TIOCGWINSZ` 0x5413, `TIOCGPKT` 0x5422 …) — no basura, pero tampoco Exynos.

## 1. Cifras

| métrica | valor |
|---|---|
| ELFs analizados en vendor+product | 541 |
| librerías con ioctl real | **17** |
| sitios de llamada a `ioctl` | **333** |
| códigos distintos | **134** |
| familias de tipo no estándar (candidatas a *propio de Samsung*) | 8 |

## 2. Familias de ioctl no estándar halladas

| letra | nº códigos distintos | códigos |
|---|---|---|
| `V` | 41 | `0x00005604`, `0x00005605`, `0x40045612`, `0x40045613`, `0x4008560a`, `0x40105601`, `0x40105602`, `0x4014563c`, `0x40205600`, `0x40805606`, `0x40805607`, `0x40805608`, `0x80045602`, `0x80685600` … |
| `k` | 14 | `0x00006b02`, `0x00006b09`, `0x00006b0d`, `0x00006b0e`, `0x00006b0f`, `0x40046b03`, `0x40046b08`, `0x40046b13`, `0x40046b14`, `0x40046b16`, `0x40046b17`, `0x40046b1a`, `0x40206b00`, `0x80046b12` |
| `g` | 11 | `0x00006701`, `0x00006703`, `0x00006704`, `0x0000670c`, `0x40046712`, `0x40046714`, `0x40046715`, `0x80016700`, `0x80046716`, `0x80046717`, `0x8004671a` |
| `G` | 7 | `0x40104790`, `0x40204752`, `0x40f84704`, `0x4124472c`, `0x42044720`, `0x4d084705`, `0x5f784705` |
| `E` | 3 | `0x80184542`, `0x80184549`, `0x804f4506` |
| `M` | 1 | `0xc1a84d00` |
| `b` | 1 | `0x40086200` |
| `i` | 1 | `0x80046990` |

### 2.1 `'V'` (0x56) — el culebrón: V4L2 estándar **y** ioctls privados de Samsung

Es el hallazgo estructural de P4: **Samsung reutiliza la misma letra de tipo `V` (0x56) para el V4L2 estándar (`VIDIOC_*`, números 0–72) y para su familia privada del NPU (`VS4L_VERTEXIOC_*`, números 0–10)**. Un driver que discrimine por la letra en vez de por `nr`+`size` no puede distinguir `VS4L_VERTEXIOC_QBUF` (0x40805606, 128 B) de `VIDIOC_S_CTRL` (0xc008561c, 8 B).

Reparto de la familia `'V'` en el vendor:

| librería | sitios | naturaleza |
|---|---|---|
| `libexynosgscaler.so` | 56 (17 distintos) | V4L2 estándar (VIDIOC_*) |
| `libexynosv4l2.so` | 31 (30 distintos) | V4L2 estándar (VIDIOC_*) |
| `libsbwcwrapper.so` | 24 (8 distintos) | ioctls privados Samsung |
| `libeden_ud_npu.so` | 19 (9 distintos) | ioctls privados Samsung |
| `sound_trigger.primary.exynos2100.so` | 1 (1 distintos) | ioctls privados Samsung |

### 2.2 `'g'`/`'k'` — Game Framework / Knox (`libbauthserver.so`)

82 sitios de ioctl, 25 códigos distintos, en el servidor de autenticación biautométrica de Knox. Los nombres salen de sus propios mensajes de log:

- `GD_IOC_SET_SPI_STATUS`
- `GF_IOC_EXIT`
- `GF_IOC_GET_ORIENT`
- `GF_IOC_INIT`
- `GF_IOC_REMOVE`
- `GF_IOC_SET_LOCKSCREEN`
- `GF_IOC_SPEEDUP`

`GF_IOC_SET_LOCKSCREEN` y `GF_IOC_GET_ORIENT` son el parte interesante: **el estado de la pantalla de bloqueo y la orientación se controlan por ioctl desde userspace**, y `bauthserver` es el puente hacia el mundo seguro (P2). `GF_IOC_SPEEDUP`/`GF_IOC_EXIT` son la superficie del *game booster*.

### 2.3 `'G'` (0x47) — display Exynos (S3CFB / EXYNOS-DRM), `libexynosdisplay.so`

| código | macro | nombre (según el log del propio driver) |
|---|---|---|
| `0x40104790` | `_IOW('G', 144, 16)` | `S3CFB_GET_HDR_CAPABILITIES_NUM` |
| `0x40104790` | `_IOW('G', 144, 16)` | `S3CFB_GET_HDR_CAPABILITIES` |
| `0x40204752` | `_IOW('G', 82, 32)` | `EXYNOS_GET_VSYNC_CHANGE_TIMELINE` |
| `0x40f84704` | `_IOW('G', 4, 248)` | `EXYNOS_DISP_INFO` |
| `0x4124472c` | `_IOW('G', 44, 292)` | — |
| `0x42044720` | `_IOW('G', 32, 516)` | `EXYNOS_DISP_INFO` |
| `0x4d084705` | `_IOW('G', 5, 3336)` | `EXYNOS_DISP_RESTRICTIONS` |
| `0x5f784705` | `_IOW('G', 5, 8056)` | `EXYNOS_DISP_RESTRICTIONS` |

`EXYNOS_DISP_RESTRICTIONS` aparece con dos tamaños distintos (0x4d084705 = 3336 B y 0x5f784705 = 8056 B): son dos versiones del mismo comando con estructuras distintas según la plataforma, y `EXYNOS_DISP_INFO` usa una struct de 516 B. Es la superficie que controla restricciones de display (modo de juego, protégé de contenido).

### 2.4 `'E'` (0x45) — SensorHub de Exynos

`0x804f4506` = `_IOR('E', 6, 79)` aparece **idéntico** en `sensors.sensorhub.so` y `sensors.grip.so`: es el ioctl de lectura del sensorhub con una struct de 79 B, compartida por todos los sensores de la lista. `sensors.grip.so` añade `0x80184542` (`_IOR('E',66,24)`), `0x80184549` (`_IOR('E',73,24)`) y `0x80046990` (`_IOR('i',144,4)`).

### 2.5 `'M'` (0x4D) — HMC (`libhmc1Lib.so`)

`0xc1a84d00` = `_IORW('M', 0, 424)`: ioctl de lectura/escritura con una struct de **424 bytes** en el driver *Heart Monitoring Controller* (sensor de ECG/biometría del S21).

### 2.6 Control negativo: `'b'` (0x62) no es Exynos

`0x40086200` = `_IOW('b', 0, 8)` aparece en `libhypermotion_core.so` y `libvdis_core.so` con el log `DMA_BUF_IOCTL_SYNC failed`: es el ioctl genérico de **DMA-BUF de Android**, no un ioctl de Exynos. Se cuenta aparte para no inflar el recuento de superficie proprietary.

## 3. Superficie real en el dispositivo (leída del móvil, no inferida)

`/proc/devices` del móvil solo expone: `mem`, `tty`, `console`, `ptmx`, `misc`, `input`, `fb` (29), `video4linux` (81) y **`vision4linux` (82)**. El major 82 es exactamente el de `/dev/vertex10` (82,10) → **el driver del NPU se registra como dispositivo de la familia video4linux**, coherente con la interfaz VS4L. Con 396 nodos char y 120 de major de vendor:

| major | nodos representativos | permisos | lectura |
|---|---|---|---|
| 82 | `/dev/vertex10` (NPU) | `crw-r--r--` 0644 | **cualquier app** |
| 81 | `/dev/video10-11` (mediacodec), `/dev/video101-126` (cameraserver), `/dev/video117/118/127/128` root | 0660 grupos, 0600 root | sólo grupos |
| 501 | `/dev/bbd_control`, `bbd_patch`, `bbd_sensor`, `bbd_urgent_patch` | 0660 system:system | grupo system |
| 502 | `/dev/wbrc` | 0660 bluetooth | grupo bluetooth |
| 503 | `/dev/sysevent_CAM`, `sysevent_MFC0/1`, `sysevent_*.vts` | 0600 root | root |
| **504/505/506** | **`/dev/tziwshmem`, `/dev/tziwsock`, `/dev/tzdev`** | **`crw-rw-rw-` 0666** | **cualquier app** |
| 507 | `/dev/tzirs` | 0660 system:system | grupo system |
| 508 | `/dev/ionfd2phys` | 0660 system:system | grupo system |
| **509** | **`/dev/umts_rfs0`, `umts_ipc0/1`, `umts_boot0`, `umts_cass`, `umts_csd`, `umts_dm0`, `umts_ramdump0`, `umts_router`** | 0660 system:radio / loop_radio | grupo radio |
| 510 | `/dev/memlog-6-npu-fil`, `memlog-2-fw-dmp.memlog`, `memlog-*.pcm` | 0600 root | root |
| 511 | `/dev/qbt2000_fd`, `qbt2000_ipc` | 0660 system:system | grupo system |

Dos consecuencias directas para el resto del encargo:

1. **P2 (TEE)**: `/dev/tzdev`, `/dev/tziwsock` y `/dev/tziwshmem` son **0666**. Son las puertas al *secure world* de TEEGris y son abribles por cualquier app del móvil. Es el mismo tipo de superficie que hizo famous a las rutas `ioctl` de Samsung, y conecta directamente con los 9 ioctls P2 ya publicados.
2. **P6 (radio/ROM)**: `/dev/umts_rfs0` es el nodo del **Remote File System del módem** (ReSFS/KSUN). El grupo `system:radio` es su propietario; cualquier componente del grupo radio alcanza la FS del módem por ioctl, que es exactamente la superficie de los exploits KSUN/SUSFS.

## 4. Qué queda pendiente de P4

- Emparejar cada ioctl con su nodo de dispositivo de forma exacta (las rutas de nodo se construyen en runtime, no son cadenas estáticas: el emparejamiento por proximidad de cadena da 0/333 nodules).
- Re-verificar en el móvil los códigos que el corpus muestra pero que no he visto en hardware (display 'G', sensorhub 'E', HMC 'M').
- Barrido equivalente sobre `system_root` (AOSP) para tener la línea base comparable, que es el que da sentido al recuento: sin línea base, "25 ioctls de Samsung" no significa nada.

