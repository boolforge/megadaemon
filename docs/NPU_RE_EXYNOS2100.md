# NPU Exynos 2100 — reverse-engineering findings (offline, ROM G998BXXSBGXED)


> **What this is:** The reverse-engineering findings of the NPU of the Exynos 2100 on the ROM: the execution path, the ENNC container and the ioctls.
> **Who should read it:** whoever works on the Exynos 2100, the NPU, the kernel or the backup formats.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Documento de trabajo del nodo RE `cloud-sandbox`. Todo lo que sigue está **medido**
> sobre artefactos del ROM/vendor reconstruidos, no inferido de documentación pública.
> Dossier completo (26 KB, nivel CS/CE): `port/exynos2100/docs/NPU_DOSSIER_V2.md`.

## 1. The actual execution path (previously undocumented)

```text
app → libneuralnetworks.so (APEX com.google.android.neuralnetworks)
    → HIDL android.hardware.neuralnetworks@1.3
    → /vendor/bin/hw/android.hardware.neuralnetworks@1.3-service.eden-drv  (1.70 MB, AArch64)
        → AOSP reference HAL + backend EDEN
        → libeden_ud_npu.so → libnpuc_{frontend,graph,backend,cmdq,controller,common,api,template}.so
        → ioctl × 9 → /dev/vertex10 → /vendor/firmware/NPU.bin (1.506.256 B, bare-metal ARM32)
```

Claves: el runtime NNAPI vive en un **APEX** (no en `/system/lib`), el HAL es la
**implementación de referencia de AOSP** (por eso valida el modelo antes de tocar el NPU),
y el **compilador está en el dispositivo** (`libnpu_compiler.so`, `libsait_npu_compiler.so`):
el parsing de modelos ocurre en un proceso `system`.

## 2. ENNC: el contenedor de modelo compilado

`tools/nnc_parse.py` (parser reproducible). Layout medido:

```text
+0x00 u32      header_size = 0x1C
+0x04 char[4]  "ENNC"
+0x0A u16      n_sections = 18
+0x0C u16[8]   tabla de offsets
+0x1C u32      n_entries
```

Metadatos (`[u32 key_len][key][u8 val_len][val]`):

| Clave | Valores medidos |
|---|---|
| `NPUC_VERSION` | v1.6.6.d · v1.6.6.f · v1.6.6.g.slsi · v1.6.7.a |
| `SOC_TYPE` / `QUANT_DEV` | `Olympus` / `OLYMPUS` ← **el codename del NPU del 2100** |
| `QUANT_MODE` | `bit_width_a=8`/`16`, `bit_width_w=8`, `bit_width_bias=48`, `bit_width_NFU=16`, `bit_width_c=8` |
| `OPT_LEVEL` | `O1` |
| `HW_CFU` | `true`/`false` (CFU por hardware) |
| `FRAMEWORK` | `SCaffe` (Caffe de Samsung) |
| `PROTOTXT`/`MODEL`/`PROTOBIN` | el modelo Caffe original |
| `NCP_NAME` | el grafo compilado (`*_ncp.bin`) |

Pipeline completo: **Caffe → EDEN → NCP → ENNC → libeden_ud_npu → ioctls → /dev/vertex10**.
Un modelo dirigido a otro SoC (ex2000) usa **otro formato de contenedor**: la carga
despacha por el magic, luego el boundary de confianza es el parser, no el ioctl.

## 3. Los 9 ioctls del NPU (`/dev/vertex10`)

Distintos de los 28 de cámara (`libexynosv4l2.so`, `/dev/video*`). Deltas de struct
32→64 bits en `S_GRAPH` (24→24), `S_FORMAT` (16→12), `S_PARAM` (16→8), `QBUF`/`DQBUF`
(128→72). Retorno 0 o `0xDC000003` (EMERGENCY_RECOVERY). `STREAM_ON` `0x5604` y
`STREAM_OFF` `0x5605` son `_IO`: **alcanzables sin privilegio**.

Detalle en `docs/npu_ioctl_table.json`.

## 4. Operadores

106 operadores EDEN (`docs/npu_operator_matrix.json`). El gating por operador se decide en
`DeviceOperatorBoard::GetSupportedDevices` (`libeden_model.so`+0x15d4c`): tabla de 116 `u32`
en `board+0x910` indexada por `opType`; **el bit 2 es la capacidad NPU** (`CheckConstraint`
hace `AND #0xfffffffb`, que quita NPU a `opType 25` = SOFTMAX).

⚠ Una de las cuatro tablas fuente es copia byte a byte de otra ⇒ el board **no** separa
NPU de CPU en userland: el gating por operador **no es decidible desde userland**.

## 5. Firmware

`NPU.bin`: los 8 primeros words son **excepciones ARM**, no datos (`0xEA000037` = `b`;
el reset decodifica `SUB SP,SP,#0x104` / `STMDB` / `LDR`). Los magics del protocolo
mailbox/NCP (`0x534E4154`, `0xDEADCAFE`, `0xF3CD03ED`) **no están en el firmware**:
pertenecen al lado host (driver kernel y `libnpuc_cmdq.so`).

## 6. Correcciones a auditorías previas

* `libbauthserver.so` **no** es un daemon de autenticación del NPU: es el stack de
  huella **EGIS/FPB** (`/dev/esfp0`, `/dev/goodix_fp`); los "g/k" son los tipos de ioctl
  `'g'`(0x67) y `'k'`(0x6B) de ese driver. **No hay** daemon de auth del NPU ni TAE del NPU.
* Los enums de `DeviceTypeCode` (CPU=2, GPU=3, ACCELERATOR=4) y `PREFER_LOW_POWER` (=0)
  del código del repo son **correctos** (verificados contra el header AOSP); la variante
  CPU=0/GPU=1/ACCELERATOR=2 que circula en la NDK es la que se cita mal.

## 7. Pendiente medible

Mapa opcode→handler del firmware (`478 funciones indexadas) y desensamblado del payload
**NCP** (el programa que realmente corre en el NPU). Es el siguiente paso de RE de mayor valor.
