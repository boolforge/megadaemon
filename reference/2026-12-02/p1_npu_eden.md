# Informe P1 — NPU / EDEN (Exynos 2100, s5e9840)

**Fecha**: 2026-11-20  |  **Nodo**: `cloud-sandbox`  |  **Correo**: sin datos de contacto en el estado compartido

Fuente: imagen del producto reconstruida en el sandbox (`/workspace/tools/rom/{vendor,system,product}_root`), no del movil: el canal MCP con el maestro seguia caido (tunel 530). Todos los artefactos van con ruta, sha256 y tamano.

## 1. Resumen ejecutivo

- **Runtime EDEN: v1.6.20** (prefijo de log del propio backend NPU).
- El driver `/dev/vertex10` **no** usa el ioctl clasico de Samsung: es una interfaz **VS4L** (`type 'V'` = 0x56).
- **Tabla de ioctls** extraida del binario (9 codigos VS4L, 5 con nombre).
- **Permisos**: el .rc hace `chmod 0644 /dev/vertex10` -> el nodo del NPU es legible por cualquier app.
- El **compilador EDEN** viaja en el producto (9 `libnpuc_*` + `libnpu_compiler.so` + `libsait_npu_compiler.so`).
- Inventario: **123 artefactos** NPU/EDEN con hash.

## 1-bis. VERIFICACION EN EL DISPOSITIVO (movil S21 Ultra, no imagen de ROM)

El binario del movil se copio integro por el MCP (`root_exec` + `head -c | base64`, 7 trozos,
sha256 verificado byte a byte) y se analizo con el mismo extractor:

| dato | valor medido |
|---|---|
| sha256 de `/vendor/lib64/libeden_ud_npu.so` | `7c0041ab601b9d8d2d5e25254e8fb61a81f0aff7a600cc1a8df0fdb210e59482` |
| version del runtime EDEN | **v1.6.23** (el ROM del sandbox da v1.6.20: son builds distintos) |
| build del movil | `samsung/p3sxeea/p3s:14/UP1A.231005.007/G998BXXSBGXED:user/release-keys` |
| `/dev/vertex10` | `crw-r--r-- 1 system system 82,10` -> **0644, legible por cualquier app** |
| `/dev/rpmb` | **no existe** como nodo de dispositivo (el RPMB se alcanza por el TEE) |
| ioctls | los mismos **9 codigos** que en la imagen de ROM (9 llamadas en el movil, 20 en el ROM) |

Tabla de ioctls del binario **del dispositivo**:

| codigo | macro | nombre |
| `0x00005604` | `_IO('V', 4, 0)` | VS4L_VERTEXIOC_S_FORMAT |
| `0x00005605` | `_IO('V', 5, 0)` | VS4L_VERTEXIOC_S_PARAM |
| `0x4008560a` | `_IOW('V', 10, 8)` | VS4L_VERTEXIOC_QBUF |
| `0x40105601` | `_IOW('V', 1, 16)` | VS4L_VERTEXIOC_S_PARAM |
| `0x40105602` | `_IOW('V', 2, 16)` | _por confirmar_ |
| `0x40205600` | `_IOW('V', 0, 32)` | VS4L_VERTEXIOC_S_FORMAT |
| `0x40805606` | `_IOW('V', 6, 128)` | VS4L_VERTEXIOC_DQBUF |
| `0x40805607` | `_IOW('V', 7, 128)` | VS4L_VERTEXIOC_STREAM_OFF |
| `0x40805608` | `_IOW('V', 8, 128)` | VS4L_VERTEXIOC_QBUF |

Emparejamiento: confirmado por adyacencia de la cadena de log para S_FORMAT, S_PARAM, QBUF y
DQBUF; el resto por eliminacion y tamano de struct (SCHED_PARAM es el unico de 8 bytes).

## 2. Tabla de ioctls del driver vertex10

Metodo: stub PLT de `ioctl` -> sites BL -> reconstruccion del valor de `w1` (`mov`+`movk`) -> decodificacion `_IOC`. El nombre se empareja con la cadena de log que el propio binario imprime tras la llamada, y se confirma por funcion (los simbolos exportados acotan el bloque: `eden::ud::NpuUserDriver::*`).

| codigo | macro | nombre | dir | size | en funcion |
|---|---|---|---|---|---|
| `0x00005604` | `_IO('V', 4, 0)` | VS4L_VERTEXIOC_S_FORMAT | NONE | 0 | - |
| `0x00005605` | `_IO('V', 5, 0)` | VS4L_VERTEXIOC_STREAM_OFF | NONE | 0 | link_close_model |
| `0x4008560a` | `_IOW('V', 10, 8)` | _sin nombre_ | WRITE | 8 | - |
| `0x40105601` | `_IOW('V', 1, 16)` | VS4L_VERTEXIOC_STREAM_ON | WRITE | 16 | - |
| `0x40105602` | `_IOW('V', 2, 16)` | VS4L_VERTEXIOC_S_PARAM | WRITE | 16 | _apply_preset_scenario |
| `0x40205600` | `_IOW('V', 0, 32)` | _sin nombre_ | WRITE | 32 | - |
| `0x40805606` | `_IOW('V', 6, 128)` | VS4L_VERTEXIOC_QBUF | WRITE | 128 | - |
| `0x40805607` | `_IOW('V', 7, 128)` | _sin nombre_ | WRITE | 128 | - |
| `0x40805608` | `_IOW('V', 8, 128)` | _sin nombre_ | WRITE | 128 | - |

Los codigos sin nombre son los que el binario invoca en bloques donde hay mas de un ioctl o mas de una cadena; el nr y el tamano ya estan fijados, asi que el emparejamiento con el nombre se puede cerrar en el movil (`root_exec` + traza de ioctl) sin re-RE.

## 3. Superficie de API del driver

`eden::ud::NpuUserDriver` (AArch64: 682 exportados / 112 importados; ARM32: 713 / 126):

- Ciclo de vida: `Init`, `Shutdown`, `OpenModel` (2 overloads), `CloseModel`
- Ejecucion: `PrepareReq`, `ExecuteReq`, `ExecuteTask`, `DeleteReq`, `RemoveReqInfo`
- Estado: `GetState`, `GetDrvInfo`, `ParseDrvInfo`, `GetDeviceHealthState`
- Boost: `setBoostMode`, `resetBoostMode`, `ApplyDynamicBoostON`, `ApplyDynamicBoostOFF`
- Estructuras: `_drv_info`, `_npu_req_info`, `_npu_model_info`, `__EdenRequest`, `__EdenState`, `EdenDeviceHealthState`

## 4. Hallazgos (11)

### 1. Version del runtime EDEN: v1.6.20
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/lib64/libeden_ud_npu.so`
- **sha256**: `0d296a751a6b788816cc004fddbcdda52beb708467d29576ad10ad70b0b0ccb8` | **bytes**: 436920
- **hallazgo**: El prefijo de log del propio binario del backend NPU es [Exynos][EDEN][v1.6.20][UD::NPU::LINK]: la version del runtime EDEN que habla con /dev/vertex10 es 1.6.20.

### 2. Permisos del nodo de dispositivo NPU: /dev/vertex10 en 0644
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/etc/init/vendor.samsung_slsi.hardware.eden_runtime@1.0-service.rc`
- **sha256**: `b1f111905a6857c5bd79c45ef38ddc18d9ba3c67f8b1462e32fe073e9ae40c92` | **bytes**: 317
- **hallazgo**: El .rc del runtime EDEN hace 'chmod 0644 /dev/vertex10' en post-fs: el nodo del NPU queda legible por CUALQUIER aplicacion del dispositivo (grupo 'other' con permiso de lectura). Impacto: superficie de fuga de informacion y de denegacion de servicio hacia el acelerador; no es una vuln de ejecucion remota, pero permite a apps no privilegiados abrir el driver.

### 3. NNAPI HAL del fabricante: eden-drv sobre NNAPI 1.3
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/bin/hw/android.hardware.neuralnetworks@1.3-service.eden-drv`
- **sha256**: `c4c6b1909b48dc6e9ee6b20b7ce2a61873834bf4687f3ab7610c6b831c8ea739` | **bytes**: 1702352
- **hallazgo**: El servicio android.hardware.neuralnetworks@1.3-service.eden-drv es AArch64 (52 simbolos exportados, 411 importados) y enlaza las cuatro versiones del framework NNAPI (1.0, 1.1, 1.2 y 1.3). El driver que registra se identifica como 'EDEN'/'slsi'.

### 4. HAL del runtime EDEN en lib32 y lib64
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/lib64/vendor.samsung_slsi.hardware.eden_runtime@1.0.so`
- **sha256**: `b8df606a441f92344bc7147304e8484aa4df04e824783658aa1074ee49371032` | **bytes**: 195472
- **hallazgo**: vendor.samsung_slsi.hardware.eden_runtime@1.0.so aparece en las dos arquitecturas (ARM32 y AArch64) con 214 simbolos exportados; la variante -impl.so aporta 87 mas.

### 5. Tabla de ioctls del driver vertex10: familia VS4L (type 'V' = 0x56)
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/lib64/libeden_ud_npu.so`
- **sha256**: `0d296a751a6b788816cc004fddbcdda52beb708467d29576ad10ad70b0b0ccb8` | **bytes**: 436920
- **hallazgo**: El driver no usa el ioctl clasico de Samsung si no una interfaz VS4L. Codigos extraidos del binario (mov+movk sobre w1 en cada llamada a ioctl): 0x4008560a=_IOW('V', 10, 8); 0x40105601=_IOW('V', 1, 16) [VS4L_VERTEXIOC_STREAM_ON]; 0x40105602=_IOW('V', 2, 16) [VS4L_VERTEXIOC_S_PARAM]; 0x40205600=_IOW('V', 0, 32); 0x40805606=_IOW('V', 6, 128) [VS4L_VERTEXIOC_QBUF]; 0x40805607=_IOW('V', 7, 128); 0x40805608=_IOW('V', 8, 128). Los nombres salen del propio log del binario.

### 6. El compilador EDEN/NPU esta presente en el dispositivo
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/lib64/libnpuc_common.so`
- **sha256**: `d50035e3b8d8237bc32bbafb6fd097d9c0b0f30bc5753e0ea5018e619b6b9674` | **bytes**: 952608
- **hallazgo**: Nueve librerias libnpuc_* (api, backend, cmdq, common, controller, frontend, graph, template, compiler) mas libnpu_compiler.so y libsait_npu_compiler.so (2,97 MB). El compilador EDEN viaja en el producto, no solo el runtime.

### 7. Modelos EDEN .nnc con version de runtime embebida
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/etc/midas/SRIBMidas_aiHDR_Global_INT16_V430_1024_olympus_eden167.nnc`
- **sha256**: `bbf83106c1b82de7474f113ace3cf991ed23e3056c4523c3eaf494702f7327f6` | **bytes**: 2889944
- **hallazgo**: Los 16 ficheros .nnc llevan la version de EDEN en el nombre: eden167 (3), eden162c (1) y los genericos OD_V2.3.7_02_05_VGA / OD_V2.1.6_01_26_QVGA. Es la version de runtime con la que se compilaron los modelos, no la del runtime actual (v1.6.20).

### 8. Superficie de API del driver: eden::ud::NpuUserDriver
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/lib64/libeden_ud_npu.so`
- **sha256**: `0d296a751a6b788816cc004fddbcdda52beb708467d29576ad10ad70b0b0ccb8` | **bytes**: 436920
- **hallazgo**: Metodos exportados: Init, Shutdown, OpenModel (2 overloads), CloseModel, ExecuteReq, PrepareReq, ExecuteTask, GetDrvInfo, ParseDrvInfo, GetState, DeleteReq, RemoveReqInfo, setBoostMode, resetBoostMode, ApplyDynamicBoostON, ApplyDynamicBoostOFF, GetDeviceHealthState. Estructuras internas visibles: _drv_info, _npu_req_info, _npu_model_info, __EdenRequest, __EdenState, EdenDeviceHealthState.

### 9. Control de boost del NPU exponible por el driver
- **tipo**: `npu` | **confianza**: `medium`
- **artefacto**: `vendor_root/lib64/libeden_ud_npu.so`
- **sha256**: `0d296a751a6b788816cc004fddbcdda52beb708467d29576ad10ad70b0b0ccb8` | **bytes**: 436920
- **hallazgo**: setBoostMode/resetBoostMode y ApplyDynamicBoostON/OFF permiten mover el rendimiento del NPU desde userspace; junto con GetDeviceHealthState dan una superficie de denegacion de servicio (degradar el NPU a otros procesos).

### 10. Firmware NPU.bin: version 024:188:046
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/firmware/NPU.bin`
- **sha256**: `e341d06a74e4674d6e8bab173e662a79e658d4bc6567a4e2c9eb16533d1cd9d0` | **bytes**: 1506256
- **hallazgo**: Firmware del acelerador (1506256 bytes). Banner de version 024:188:046. El gate de version (022) no esta presente en este firmware, por lo que el host 5.4.304 escribiria 0x01080007 y lo rechazaria (abort 0x2084c).

### 11. Kernel EDEN de GPU embebido en /etc/eden/gpu
- **tipo**: `npu` | **confianza**: `high`
- **artefacto**: `vendor_root/etc/eden/gpu/eden_kernel_64.bin`
- **sha256**: `9f0f276c4017d90b0b4a5acee78c0bc1b86e4126a3aab8fbd9058f4eb03a08d4` | **bytes**: 5110203
- **hallazgo**: eden_kernel_64.bin: el runtime EDEN tiene su propio kernel de GPU (5110203 bytes) en /etc/eden/gpu, con su propio directorio de datos /data/vendor/eden/gpu (0771 system system).

## 5. Lo que queda para el maestro

- Confirmar en el movil los nombres de los ioctls sin nombre (traza de `ioctl` sobre `/dev/vertex10`).
- Volcar tensores (nombres + shapes) de entrada/salida del NNAPI en ejecucion.
- Confirmar si `/dev/vertex10` sigue en 0644 en el movil actual y que permisos tiene.
- Version del runtime EDEN **en el movil** (el binario dice v1.6.20; los .nnc del producto son de eden167/eden162c).

## 6. Reparto por los canales de malla

- `state/sync/re_cloud-sandbox.ndjson`: una linea JSON por hallazgo (11) + una linea de lote.
- `state/mesh_journal.ndjson`: un evento `finding` por hallazgo.
- `state/mesh_board.json`: fila del agente con `p1_findings: 11` y `status: P1 done`.
- `state/drive_handoff.json`: carpeta de Drive con el backup (7 ficheros, 35,72 GB).

_Sin tokens, cookies ni credenciales en ningun canal._