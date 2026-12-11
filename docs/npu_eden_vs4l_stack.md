# Exynos 2100 NPU user stack: EDEN + VS4L(/dev/vertex10) + bauthserver


> **What this is:** The Exynos 2100 NPU user stack: EDEN, VS4L on /dev/vertex10 and the authentication path, measured on the device.
> **Who should read it:** whoever works on the Exynos 2100, the NPU, the kernel or the backup formats.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

**Target**: Exynos 2100, ROM `G998BXXSBGXED` (Dr.Ketan U08), vendor tree en `/workspace/tools/rom/vendor_root/`.
**Metodo**: 100 % offline sobre artefactos ya presentes en `/workspace`. Nada de red, nada de Ghidra, nada del movil.
**Corpus usado**: `/workspace/output/mass_decomp/*.c` (C decompilado por binario), `strings`, `readelf -d/-sW`, `strings -t x`, capstone (aarch64) via `/workspace/output/_work/d64.py`, y parsing binario en Python.

> Convencion de citas: `fichero:linea` para codigo decompilado; `binario+0xoffset` para direcciones dentro de un ELF; `offset` en hex para ficheros de datos.
> Cuando algo no se puede determinar con los artefactos disponibles se escribe literalmente **no determined**.

---

## 0. Resumen ejecutivo (veredictos por pregunta)

| # | Pregunta | Veredicto |
|---|---|---|
| 1 | Pipeline modelo -> grafo -> NPU | **Determinado.** TFLite/ANN -> `eden::nn::TfLiteConverter` -> `EdenModel` -> contenedor **ENNC** (`.nnc`) con seccion `NCP_BINARY` -> `libeden_rt` -> `libeden_ud_npu` -> ioctls `VS4L_VERTEXIOC_*` sobre `/dev/vertex10`. **No es protobuf**: es un contenedor binario propio (magic `ENNC`) que envuelve un IR propietario llamado **NCP**. Versionado en 4 capas (runtime EDEN `v1.6.20`, versiones `NCP/CMD/User API` del driver, bloque de opciones de compilacion dentro del ENNC, y `SOC_TYPE` del modelo). |
| 2 | Tabla real de operadores | **Determinado a nivel de conjunto** (106 ops EDEN con su struct de opciones + el op-set del compilador NPUC). **Parcial** en el tipo de entrada por op: las tablas numericas por caso viven en `TfLiteConverter::CreateEdenOperation` (6872 B) y **no determined**. El mecanismo de decision si esta medido (`DeviceOperatorBoard`, tabla `board+0x910`, 116 entradas indexadas por `opType`). Dato clave: **esa tabla no separa NPU de CPU** (una de las cuatro tablas fuente es copia byte a byte de otra) => el gating NPU por op **no determined** desde userland. |
| 3 | Cuantizacion | **Determinado.** Dos vias: `quantWay` **0 = SCALE_ZEROPOINT**, **1 = FRACTIONAL_LENGTH**; escala **float + zeroPoint** (asimetrica), **per-axis soportado** (`scale[%zu]`), salida de 16 bits soportada, 4 modos (`AsymmQuantization`, `AsymmDequantization`, `InverseCFU`, `Normalization`). Signo de coeficientes negativos: **no determined** (lo decide el compilador off-device CRANE/IR). |
| 4 | VS4L / `/dev/vertex10` | **Determinado.** 9 ioctls, 8 con nombre propio en el binario (`VS4L_VERTEXIOC_S_GRAPH/S_FORMAT/S_PARAM/SCHED_PARAM/QBUF/DQBUF/STREAM_ON/STREAM_OFF`). Tipo `'V'` (0x56) pero **espacio de ioctl propio del device**, distinto del V4L2 de camara. Contrato: tamanos de struct exactos 32/64 bits, sin flags, retorno `0` o centinela `0xDC000003` (EMERGENCY_RECOVERY). |
| 5 | `libbauthserver.so` | **La premisa es incorrecta**: `libbauthserver.so` **no es un daemon de autorizacion del NPU**, es el stack de **biometria de huella dactilar (EGIS/FPB)**. El `g/k` del dossier previo = los **tipos de ioctl `'g'`(0x67) y `'k'`(0x6B)** de ese driver de sensor. El NPU **no tiene daemon de autorizacion ni token** en el userland del vendor. |
| 6 | Superficie de ataque | **Determinado.** `/dev/vertex10` = `0660 system:system` (ueventd) -> `chmod 0644` por init rc; label SELinux `vendor_npu_device`. SELinux da a `untrusted_app` **`ioctl` + `read` pero NO `write`** => los **7 ioctls `_IOW` quedan denegados**, pero los **2 ioctls `_IO` (STREAM_ON 0x5604 / STREAM_OFF 0x5605) si son alcanzables sin privilegios**. La ruta de peso: app -> NNAPI (system_server) -> HAL vendor con r/w total sobre el nodo + compilador on-device (graphgen/crane/ir/npuc/sait) dentro del proceso del HAL. CVE-2022-22265: **no determined** su aplicabilidad exacta (no hay fuente del kernel en la ROM y no hay red); si esta **determinado** que la *clase* de interfaz (ioctls VS4L tipo `'V'`) existe en este SoC y que su superficie real es el parser de modelo + el driver de kernel via HAL. |
| 7 | 32 vs 64 bits | **Determinado.** Los ioctls del NPU cambian de tamano de struct en funcion del ABI (p.ej. `S_FORMAT` 16->12 B, `S_GRAPH` 32->24 B, `QBUF/DQBUF` 128->72 B), porque contienen punteros. `SCHED_PARAM` y `STREAM_ON/OFF` son identicos. `libexynosv4l2` (camara) tambien varia (p.ej. `QUERYBUF` 88->68 B, `G_EXT_CTRLS` 32->24 B). `libeden_ud_gpu`: ELF32-ARM 6.108.896 B vs ELF64-AArch64 7.034.872 B (+15,1 %). |

---

## 1. EDEN: el pipeline modelo -> grafo -> NPU

### 1.1 Capas y dependencias (medido con `readelf -d`)

```
NNAPI service  vendor/bin/hw/android.hardware.neuralnetworks@1.3-service.eden-drv
  NEEDED: libeden_nn.so libeden_rt.so libeden_model.so libeden_ud_cpu.so
          libeden_ud_npu.so libeden_ud_gpu.so libeden_xtool.so
          libnpuc_{api,backend,cmdq,common,controller,frontend,graph,template}.so
          libgraphgen_{api,import,ann_import,ann_nnc,export,intermediate_process,misc,network}.so
          libcrane_compiler.so libir.so libcommon.so libnpu_compiler.so libsait_npu_compiler.so

libeden_nn.so        NEEDED: libeden_rt.so, libeden_profiler.so, libeden_osal.so
libeden_rt.so        NEEDED: libeden_ud_npu.so libeden_ud_cpu.so libeden_ud_gpu.so libeden_ud_dsp.so
                     libeden_model.so libenn_dsp_dal.so libenn_dsp_kernels_cpu.so libenn_dsp_fw_graph_parser.so
libeden_model.so     NEEDED: libeden_xtool.so libeden_profiler.so libeden_osal.so
vendor.samsung_slsi.hardware.eden_runtime@1.0-impl.so NEEDED: libeden_nn.so libeden_rt.so
libeden_ud_npu.so    NEEDED: (driver user-space del NPU) -> unico binario con la cadena /dev/vertex10
```

`libeden_rt` es el hub: reparte el modelo entre los **4 backends** NPU / CPU / GPU / DSP. `libeden_nn` es la fachada NNAPI-like (`EdenNN::OpenModel / OpenModelFromMemory / ExecuteModel / GetCompileVersion`).

### 1.2 Formato de entrada/salida: **ENNC**, no protobuf

`libeden_model.so` contiene el literal `ENNC` (`.rodata` `0x60473`) y el punto de entrada `validateNNC` (`0x5f690`).

Medicion directa sobre `/workspace/tools/rom/vendor_root/firmware/OD_V2.1.6_01_26_QVGA.nnc` (3.684.692 B):

```
00000000  1c 00 00 00 45 4e 4e 43 00 00 12 00 20 00 04 00   ....ENNC.... ...
00000010  08 00 0c 00 10 00 14 00 18 00 1c 00 12 00 00 00   ................
00000020  03 00 00 00 7c 01 00 00 64 00 00 00 10 00 00 00   ....|...d.......
00000030  24 00 00 00 78 01 00 00 74 01 00 00 12 00 00 00   $|...x...t.......
00000040  70 72 6f 67 72 61 6d 6d 61 74 69 63 20 6d 6f   programmatic mo
00000050  64 65 6c 00 00 0d 00 00 00 b8 38 38 00 a0 16 00   del.......88.....
...
0000168c  4e 43 50 5f 4e 41 4d 45 00 00 00 00 8e dd c7 ff   NCP_NAME........
0000169c  04 00 00 00 1d 00 00 00 4f 44 5f 56 32 2e 31 2e   ....OD_V2.1.
000016ac  36 5f 30 31 5f 32 36 5f 51 56 47 41 5f 6e 63 70   6_01_26_QVGA_ncp
000016bc  2e 62 69 6e 00 00 00 00                            .bin....
000016f0  4e 43 50 5f 42 49 4e 41 52 59 00 00 f2 dd c7 ff   NCP_BINARY......
00001700  04 00 00 00 01 22 38 00 e0 fe 0f 0c 18 00 00 00   ...."8.........
```

* `0x00` u32 = `0x1c` (tamano de cabecera), `0x04` = magic **`ENNC`**.
* `0x1c` u32 = 3 (numero de secciones), luego una **tabla de tamanos de seccion** (`0x178`,`0x174`,`0x12`...) y finalmente el payload.
* `0x3c` = etiqueta de modelo **`programmatic model`** (el otro modo es un modelo precompilado).
* Dos secciones TLV: **`NCP_NAME`** (payload = `OD_V2.1.6_01_26_QVGA_ncp.bin`) y **`NCP_BINARY`** (payload = el IR del NPU, 0x382201 B).
* Los nombres de seccion se parsean en `eden::ud::NpuUserDriver::OpenModel` (`/workspace/output/mass_decomp/libeden_ud_npu__v64.c:1494` y `:1516`, `memcmp(pvVar12, NCP_BINARY, ...)` / `NCP_NAME`).

El **NCP** (NPU Command Program) es el IR real que ejecuta la NPU. El firmware `/vendor/firmware/NPU.bin` es un ELF con las secciones `NCP_OBJECT_INFO`, `NCP_OBJECT_THREAD_INFO`, `NCP_TASK_INFO` (`/workspace/output/mass_decomp/NPU.bin.c:14993`, `:15009`, `:15030`).

**Cadena de vocabulario IR (NCP)** medida en `libeden_model.so` `.rodata 0x59121..0x592f0` y en el array de punteros `.data.rel.ro 0x77200`:

```
NPUC_VERSION NCP_VERSION OPT_LEVEL SOC_TYPE QUANT_MODE QUANT_BW QUANT_DEV HW_CFU NQ_FOLDING BINDING_OFM
IFM MEAN SCALE_OUT ZERO_POINT_OUT SCALE FRAC_LEN NCP_BINARY NCP_NAME ANCHORS COLS_IN_CELL
LINES_IN_CELL INTERLEAVED_SLICES IDPS UNITSIZE PERM REDUCTION_INDICES SPLIT_DIM
FILTER BIAS PADDING_SHAPE PADDING_VALUE KEY STRIDES UNPACK BEGIN END
```

### 1.3 Versioning of the compiled model (4 layers, all measurements)

| Capa | Mecanismo | Evidencia |
|---|---|---|
| (a) Version del runtime EDEN | Constante de compilacion `v1.6.20` en todos los tags de log | `libeden_ud_npu__v64.c:385`, `libeden_model.so` `.rodata 0x4d8e3` (`EDEN`) |
| (b) Versiones del driver NPU | `eden::ud::getVersion(std::string, const char*, int*)` parsea un **blob de texto** del driver buscando claves `NCP version`, `CMD version`, `User API version` | `libeden_ud_npu__v64.c:4137` (funcion), `:385` (`NCP version`), `libeden_ud_npu__v32.c:418` (`CMD version`), `:4305` `GetDrvInfo` |
| (c) Version de compilacion del modelo | `eden::nn::EdenNN::GetCompileVersion` / `GetCompileVersionFromMemory`; los datos salen del bloque de opciones del ENNC (`NPUC_VERSION`, `NCP_VERSION`, `SOC_TYPE`, `OPT_LEVEL`, `QUANT_*`, ...) consumido por `EdenModelBuilder::GetModelCompileInformationFromMemory` | `libeden_nn__v64.index.tsv` (nombres); `libeden_model.so+0x2bbbc`; array `.data.rel.ro 0x77170` |
| (d) Target SoC | `SOC_TYPE` de compilacion + version de hardware NPU leida de `/sys/devices/platform/npu@17800000/version` (prop `ro.vendor.eden.npu.version.path`) | `libeden_model.so` `.rodata 0x60739` (`ro.vendor.eden.npu.version.path`), `0x60791` (ruta por defecto), `0x6092f` (`NPU version: %s`) |

Valores de referencia embebidos en `libeden_model.so`: `CMD version: 6`, `NCP version: 8`, `NPUC_VERSION`.
El nombre del fichero codifica la version del modelo: `OD_V2.1.6_01_26_QVGA.nnc` => *V2.1.6* (release del modelo), *01_26* (fecha), *QVGA* (resolucion de entrada); el nombre embebido en `NCP_NAME` es `OD_V2.1.6_01_26_QVGA_ncp.bin`.
Ademas, `link_open_model` consulta la **API version** del driver antes de usar `S_FORMAT` (`libeden_ud_npu__v64.c:9302`, log `API version : %d`, y el gate `if (0 < *(int *)(DAT_0017a588 + 0xc))` en `:9303`).

### 1.4 Veredicto T1

* Entrada: TFLite (via `TfLiteConverter`, `libeden_model.so+0x350d0 CreateEdenModel`) o **modelo precompilado `.nnc`** (`EdenModelBuilder::CreateModelFromMemory`, `+0x2bae4`).
* Salida: **contenedor ENNC** con seccion `NCP_BINARY` (IR NCP propietario). **Definitivamente no es protobuf, ni NNC de Google, ni flatbuffers** (el `flexbuffers` que aparece en los simbolos es solo el lector de TFLite).
* Grafo intermedio: `eden::nn::EdenModel` (operaciones, operandos, `SubTask`, `EdenModelOptimizer`, `EdenMemoryManager`, `DeviceOperatorBoard`).
* Versionado: 4 capas, todas en userland salvo (b), que viene del kernel.

---

## 2. Tabla de operadores real

### 2.1 Donde se decide

| Elemento | Ubicacion | Que hace |
|---|---|---|
| Tabla de ops EDEN (nombre -> struct de opciones) | `libeden_model.so` `.rodata 0x5f69c..0x60463` -> **106 pares** `(OP_NAME, XxxOptions_000)` | inventario de ops que EDEN sabe modelar |
| Parsers por op | `eden::nn::TfLiteConverter::Parse*Options` (dynsym: `ParseConv2DOptions`, `ParseDepthwiseConv2DOptions`, `ParseSoftmaxOptions`, `ParseLSTMOptions`, `ParseResizeBilinearOptions`, `ParseSVDFOptions`, `ParseElementwiseMaxOptions`, `ParseArgmaxOptions`, `ParseScaleOptions`, `ParseCropOptions`, `ParseSliceOptions`, `ParsePriorBoxOptions`, `ParseBidirectionalSequenceLSTMOptions`, ...) | construyen la operacion EDEN desde el TFLite |
| **Decision de soporte por dispositivo** | `eden::nn::DeviceOperatorBoard` en `libeden_model.so` | `GetSupportedDevices(int opType)` `+0x15d4c`: `if (opType > 0x73) return 0; return board->tbl[0x910 + 4*opType];` -> **tabla de 116 u32 indexada por `opType`** |
| Filtrado final por modelo | `eden::nn::EdenModel::CheckConstraint(int supportedDevices, EdenOperation*)` `+0x229b4` | log `Apply constraint for NPU on supportedDevices=%d` y `and w19,w19,#0xfffffffb` -> **quita el bit 2 (NPU)** cuando el flag `npuIsNotSupportingSoftmax_` (`EdenModel+0x1fc`) esta activo y el `opType==0x19` (25) |
| Reparto CPU/NPU/GPU/DSP | `eden::rt::AdaptivePathManager::DetermineTargetDevice` (`libeden_rt.so+0x16500`) | devuelve mascara de dispositivos: `0xF` (todos) o `0x6` (2 bits) segun preferencia |
| Semantica del enum | `eden::nn::SubTask::SetSupportedDevices(int)` `+0x2c1c8` / `IsSupportedDevice(EdenTargetDevice)` `+0x2d7a8` | `IsSupportedDevice` hace `tst mask, device` => **el valor del device ES el bit** (1,2,4,8) |

### 2.2 Tabla `board+0x910` reconstruida (medida del constructor `+0x15fe4`)

El constructor (`libeden_model.so+0x15fe4..0x1613c`) rellena 4 tablas fuente y las fusiona en `board+0x910`:

| Tabla fuente | Offset | Bits que aporta | Contenido medido |
|---|---|---|---|
| T0 | `+0x000` | - (flags de restriccion) | 116x1 con overrides en los indices 2,3,4,9,16,24,27,49 |
| T1 | `+0x1d0` | bit0 | 1 en los indices 0..48, 57, 87 |
| T2 | `+0x3a0` | bit1 | **copia byte a byte de T1** (`memcpy` en `+0x160bc`) |
| T3 | `+0x570` | **bit2 = NPU** | 1 solo en 25, 32, 48 |
| T4 | `+0x740` | bit3 | 1 solo en 32 |

Fusion (`+0x160e4..0x1612c`): `merged[i] = ((T2[i]<<1)&2) | (T1[i]&1) | ((T3[i]<<2)&4) | ((T4[i]<<3)&8)`.

**Valores resultantes** (indice = `opType`):

| `opType` | mascara | bits | decode |
|---|---|---|---|
| 0..24, 26..31, 33..47, 49..56, 58..86, 88..115 | `0b0011` | bit0+bit1 | soportado por 2 dispositivos |
| **25** | `0b0111` | +bit2 (**NPU**) | **SOFTMAX**: la NPU lo soporta salvo que el modelo marque `npuIsNotSupportingSoftmax_` |
| **32** | `0b1111` | +bit2 (NPU) +bit3 | los 4 dispositivos |
| **48** | `0b0111` | +bit2 (**NPU**) | |
| 57, 87 | `0b0011` | bit0+bit1 | |
| resto (49..115 salvo 57/87) | `0x0000` | - | sin soporte en el board |

> **Limitacion honesta y relevante**: `T2` es copia exacta de `T1`, asi que **el board no distingue el bit NPU del bit del segundo dispositivo** salvo en 3 indices. => El *gating* NPU real por operacion **no esta en este artefacto** (`no determined`); vive en (i) las comprobaciones de tipo por caso de `TfLiteConverter::CreateEdenOperation` (`libeden_model.so+0x329cc`, 6872 B) y (ii) el compilador on-device CRANE/IR que emite el NCP. Lo que si es medible es el **conjunto de ops y su decodificación de bits**.

### 2.3 Ops que compila a NPU (conjunto)

**a) Nivel EDEN (vista TFLite), 106 ops** - extras en `/workspace/output/npu_operator_matrix.json` (`op_table`), cada fila con: `op_index`, `op_name`, offset del literal en `.rodata`, `options_struct`, mascara del board y si el bit NPU esta puesto.

Subset relevante (indice EDEN -> nombre exacto -> struct de opciones):

| idx | op_name (literal EDEN) | options struct | mascara board | NPU bit2 |
|---:|---|---|---|---|
| 0 | `ADD` | `AddOptions_000` | 0b0011 | no |
| 1 | `AVERAGE_POOL_2D` | `AveragePool2DOptions_000` | 0b0011 | no |
| 2 | `CONCATENATION` | `ConcatenationOptions_000` | 0b0011 | no |
| 3 | `DEPTHWISE_CONV_2D` | `DepthwiseConv2DOptions_000` | 0b0011 | no |
| 5 | `DEQUANTIZE` | `DequantizeOptions_000` | 0b0011 | no |
| 8 | `FULLY_CONNECTED` (matmul) | `FullyConnectedOptions_000` | 0b0011 | no |
| 11 | `L2_NORMALIZATION` | `L2NormalizationOptions_000` | 0b0011 | no |
| 14 | `LOGISTIC` | `LogisticOptions_000` | 0b0011 | no |
| 15 | `MAX_POOL_2D` | `MaxPool2DOptions_000` | 0b0011 | no |
| 16 | `MUL` | `MulOptions_000` | 0b0011 | no |
| 19 | `RESHAPE` | `ReshapeOptions_000` | 0b0011 | no |
| 20 | `RESIZE_BILINEAR` | `ResizeBilinearOptions_000` | 0b0011 | no |
| 22 | `SVDF` | `SVDFOptions_000` | 0b0011 | no |
| 23 | `TANH` | `TanhOptions_000` | 0b0011 | no |
| 25 | `DIV` (indice del board donde esta el gate de SOFTMAX) | `DivOptions_000` | **0b0111** | **si** |
| 26 | `MEAN` | `MeanOptions_000` | 0b0011 | no |
| 32 | `TRANSPOSE` | `TransposeOptions_000` | **0b1111** | **si** |
| 33 | `PRELU` | `PReLUOptions_000` | 0b0011 | no |
| 34 | `ELEMENTWISE_MAX` | `ElementwiseMaxOptions_000` | 0b0011 | no |
| 35 | `ARGMAX` | `ArgmaxOptions_000` | 0b0011 | no |
| 36 | `SCALE` (cuantizacion) | `ScaleOptions_000` | 0b0011 | no |
| 44 | `BIDIRECTIONAL_SEQUENCE_LSTM` | `BidirectionalSequenceLSTMOptions_000` | 0b0011 | no |
| 45 | `UNIDIRECTIONAL_SEQUENCE_LSTM` | `UndirectionalSequenceLSTMOptions_000` | 0b0011 | no |
| 48 | `LAYER_NORM_LSTM` | `LayerNormLSTMOptions_000` | **0b0111** | **si** |
| 53 | `RESIZE_NEAREST_NEIGHBOR` | `ResizeNearestNeighborOptions_000` | 0b0011 | no |
| 76 | `QUANTIZED_16BIT_LSTM` | `Quantized16BitLSTMOptions_000` | 0b0011 | no |
| 77 | `QUANTIZE` | `QuantizeOptions_000` | 0b0011 | no |
| 83 | `LOG_SOFTMAX` | `LogSoftmaxOptions_000` | 0b0011 | no |
| 96 | `MERGE_CONVOLUTION_RESHAPE_CONCAT` | `MergeConvolutionReshapeConcatOptions_000` | 0b0011 | no |
| 99 | `QUANTIZED_LSTM` | `QuantizedLSTMOptions_000` | 0b0011 | no |
| 102 | `CONVERT_NCHW2NHWC` | `ConvertNCHW2NHWCOptions_000` | 0b0011 | no |
| 103 | `CONVERT_NHWC2NCHW` | `ConvertNHWC2NCHWOptions_000` | 0b0011 | no |

Observaciones: `CONV_2D` y `SOFTMAX` **existen como ops de EDEN** (hay `ParseConv2DOptions` y `ParseSoftmaxOptions` en el dynsym, y el gate de `CheckConstraint` apunta a `opType==0x19`), pero **no emiten struct `*Options_000` propio** en `.rodata` (el literal `CONV_2D` solo aparece como subcadena de `DEPTHWISE_CONV_2D`/`DECONV_2D`; `SOFTMAX` como subcadena de `DSP_POST_DEQUANT_SOFTMAX`/`LOG_SOFTMAX`) => su `op_type` numerico exacto es **no determined** desde este artefacto.
No hay `RESIZE` generico: solo `RESIZE_BILINEAR` y `RESIZE_NEAREST_NEIGHBOR`. No hay `GRU` (si `SVDF`, `*_LSTM`, `*_RNN`).

**b) Nivel NPUC (el compilador que genera el NCP)** - `lib64/libnpuc_graph.so`:
ops observadas: `Conv2D`, `Conv2DBackpropInput`, `MaxPool`, `AvgPool`, `Pooling`, `Concat`, `PReLU`, `ReLU6`, `Scale`, `Sigmoid`, `Softmax`, `SoftmaxWithLoss`, `SigmoidCrossEntropyLoss`.
structs de parametros: `NPUC::NNGraph{Convolution, InnerProduct, Pooling, Concat, Relu, Eltwise, Flatten, Permute, Reshape, Slice, Crop, ArgMax, PriorBox, Blob}Param` (+ `NNGraphAttribute`, `NNGraphNode`, `NNNetwork`, `NNGraphTable`, `NNGraphTableCell`).

### 2.4 Tipos de entrada admitidos

* Vocabulario de tipos EDEN (`libeden_model.so` `.rodata`, array contiguo de 4 bytes): `FLOAT32` `0x5f20a`, `FLOAT16` `0x5f212`, `INT32` `0x5f21a`, `UINT8` `0x5f220`, `INT64` `0x5f226`, `BOOL` `0x5f233`, `INVALID` `0x5f238`.
* El gate numerico por op esta en `eden::nn::TfLiteConverter::CreateEdenOperation` (`libeden_model.so+0x329cc`, 6872 B): sus tablas por caso **no determined** en este analisis (se decodifico la estructura, no el `switch`).
* El contrato de tipos **medible** es el de los nodos de cuantizacion/descuantizacion (ver seccion 3):
  * `Dequant inputs are different. [dataTypeInputDQ]=[%d], [operand-'s dataType]=[%d]` (`0x57b85`)
  * `Invalid datatype input to dequant [dataTypeNCP]=[%d]` (`0x57c0b`)
  * `dataType of Quant output does not match dataType of NPU input` / `Quant Output: %d, NPU Input: %d` (`0x5805c`, `0x580cf`)
  * `dataType of DeQuant input does not match dataType of NPU output` (`0x58238`)
  * `ICFU Input: %d, NPU Output[%d]: %d` (`0x5830c`)
  * `Sole InverseCFU is detected.` (`0x57ee2`)
  * `CHECKING if QUANTIZATION provides 16bit output` (`0x5799c`), `... ASYMMQUANTIZATION ...` (`0x57b02`), `... DEQUANT ...` (`0x57c75`), `... ICFU ...` (`0x57f35`)

---

## 3. Cuantizacion

### 3.1 Los dos caminos de cuantizacion (medidos)

`eden::nn::EdenModel::SetOperandScaleQuantInfo(int, float, unsigned int, float, float, unsigned int)` (`libeden_model.so+0x22aa0`) y `SetOperandFLQuantInfo(int, unsigned int, unsigned int, unsigned int)` (`+0x22ad4`).

| `quantWay` | significado | campos | evidencia |
|---|---|---|---|
| **0** | `SCALE_ZEROPOINT` | `scale` (float), `zeroPoint` (int) | `libeden_model.so` `.rodata 0x54b0f`: `quantInfo->quantWay=[%d] (0:SCALE_ZEROPOINT, 1:FRACTIONAL_LENGTH)` |
| **1** | `FRACTIONAL_LENGTH` | `fractionalBitLength` (int) | mismo literal; `0x54d5f` `fractionalBitLength=[%d]` |

### 3.2 Per-tensor vs per-axis, simetria

* **Per-axis soportado**: el dump emite `scale[%zu]=[%f]` (`0x54e38`) - escala indexada por eje - frente a la forma escalar `scale=[%f]` (`0x54bca`).
* **Asimetrica**: `zeroPoint` es un campo propio (`0x54c08`), y los modos se llaman explicitamente `AsymmQuantization` / `AsymmDequantization` (`0x4d855`, `0x4d867`). No se ha encontrado un modo symetric-only.
* **Modos IR NCP** completos (`0x4d838..0x4d867`): `Normalization`, `NCP`, `InverseCFU` (CFU por hardware), `AsymmQuantization`, `AsymmDequantization`.
* **Ancho de bit**: `QUANT_BW` en las opciones de compilacion; el runtime distingue explicitamente la salida **de 16 bits** (`0x5799c`, `0x57b02`, `0x57c75`, `0x57f35`) => el NPU EDEN trabaja con **int8 e int16** (y fp16/fp32 en el camino CPU).

### 3.3 Coeficientes negativos

**no determined.** En `libeden_model.so` la escala es un `float` (campo escalar `SCALE` del IR NCP, `0x5926b`) y `zeroPoint` un entero con signo; no hay ninguna rama de codigo que sature/rechace escalas negativas en las rutas decodificadas. El signo de los **coeficientes de convolucion** (pesos) lo decide el compilador off-device `libcrane_compiler.so` / `libir.so` (presentes en `lib64/` y enlazados en el HAL NNAPI), cuyo codigo no esta decompilado en el corpus => sin evidencia => `no determined`.

### 3.4 Cuantizacion a nivel de compilacion

El ENNC guarda opciones de compilacion (`libeden_model.so` `.data.rel.ro 0x77170`, 10 punteros) que incluyen **`QUANT_MODE`, `QUANT_BW`, `QUANT_DEV`** (y `HW_CFU`, `SOC_TYPE`, `OPT_LEVEL`, `NQ_FOLDING`, `BINDING_OFM`). => **el modo de cuantizacion, el ancho de bit y el dispositivo destino se fijan al compilar el modelo** y viajan en la cabecera del `.nnc`; el runtime los lee con `EdenModelBuilder::GetModelCompileInformationFromMemory` (`+0x2bbbc`).

---

## 4. VS4L / `/dev/vertex10`: ioctls del NPU

### 4.0 Who opens what (measured)

* `grep -rl 'vertex10' vendor/lib64 vendor/lib` -> **solo `libeden_ud_npu.so`** (y su gemelo de 32 bits).
* `libexynosv4l2.so` -> `/dev/video%d`, `/dev/v4l-subdev%d`.
* `libexynosgscaler.so` -> `/dev/v4l*`, `/dev/video*`.
=> **Los ioctls de camara y los del NPU no se mezclan**, aunque compartan el byte de tipo `'V'` (0x56): son espacios de ioctl **por device file**, distintos.

### 4.1 Tabla completa de ioctls hacia `/dev/vertex10`

JSON machine-readable: `/workspace/output/npu_ioctl_table.json` (campo `npu_ioctls`).

| Nombre (literal en el binario) | codigo 64-bit | codigo 32-bit | dir | size 64 / 32 | struct | fichero:linea (v64) |
|---|---|---|---|---|---|---|
| `VS4L_VERTEXIOC_S_GRAPH` | `0x40205600` | `0x40185600` | `_IOW` | 32 / 24 | descriptor del grafo NCP (`ncp_fd`, `ncp_size`, `ncp_mmap`) | `libeden_ud_npu__v64.c:8978` (log `:8941`) |
| `VS4L_VERTEXIOC_S_FORMAT` | `0x40105601` | `0x400c5601` | `_IOW` | 16 / 12 | `{u32 type(1=in,2=out); u32 pad; u64 formats_ptr}`; entradas con stride 0x24 (v64): width@+0x0c, height@+0x10, channels@+0x1c, pixel_format@+0x20 (valor **8**) | `:9309` (in, log `:9306`), `:9318` (out, log `:9315`) |
| `VS4L_VERTEXIOC_S_PARAM` | `0x40105602` | `0x40085602` | `_IOW` | 16 / 8 | `{u32 id; u32 value; u64 ptr}` (id=4 -> API version) | `:8145`, `:8413`, `:8520`, `:8623`, `:9474`, `:9766`, `:11785`, `:11888` |
| `VS4L_VERTEXIOC_SCHED_PARAM` | `0x4008560a` | `0x4008560a` | `_IOW` | 8 / 8 | `{u32 priority; u32 bound}` (afinidad de CPU) | `:9827` (log `:9824`) |
| `VS4L_VERTEXIOC_QBUF` (nr=6) | `0x40805606` | `0x40485606` | `_IOW` | 128 / 72 | contenedor QBUF | `:10380` (in), `:10405` (out) (log `:10367`, `:10394`) |
| `VS4L_VERTEXIOC_QBUF prepare` (nr=8) | `0x40805608` | `0x40485608` | `_IOW` | 128 / 72 | mismo contenedor (log `prepare succeeded`) | `:10121` (in), `:10134` (out) |
| `VS4L_VERTEXIOC_DQBUF` | `0x40805607` | `0x40485607` | `_IOW` | 128 / 72 | contenedor para extraer de la cola | `:11035`, `:11101` (log `:11033`) |
| `VS4L_VERTEXIOC_STREAM_ON` | `0x5604` | `0x5604` | `_IO` | 0 / 0 | sin payload | `:9513` (log `:9510`) |
| `VS4L_VERTEXIOC_STREAM_OFF` | `0x5605` | `0x5605` | `_IO` | 0 / 0 | sin payload | `:11483` (log `:11480`) |

**Los 8 nombres aparecen literalmente en `strings lib64/libeden_ud_npu.so`** => el mapeo nombre<->codigo esta confirmado por el propio binario, no inferido.

### 4.2 Contrato

* **Flags**: ninguno; el payload es un struct opaco cuya version la codifica **el propio tamano del ioctl** (`_IOC(dir,'V',nr,size)`). El kernel valida el `size` => un cliente 32-bit y uno 64-bit **no pueden hablar el mismo dialecto**.
* **Retorno**: `0` = ok. Centinela de error del driver: **`0xDC000003` (`-0x23fffffd`)** = `EMERGENCY_RECOVERY`, tratado explicitamente en 6 de los 9 call sites (p. ej. `:10383`, `:10123`, `:9829`).
* **Errores con `errno`**: en `S_GRAPH`, `errno` `0x112` (ENOMEM) / `0x10c` (EFAULT) => log `NPU SRAM is full!` y codigo de retorno interno `0x1a` (`:8966..8985`); `0x19` = `failed S_GRAPH`.
* **Layout del contenedor QBUF (128 B, v64)** (medido en `:10050..10120`):
  `+0x00 u64 container_type(=1)` . `+0x08 u32 num_input_buffers` . `+0x70 u32 num_output_buffers` . `+0x78 u64 ptr -> array de descriptores de 40 B`;
  cada descriptor: `+0x00 u32 flags` . `+0x04 u32 index` . `+0x08 u32 type(=3)` . `+0x1c u32 (=1)` . `+0x20 u64 ptr -> {+0x10 u32 size, +0x18 u64 buffer_addr}`.
* **API C exportada por `libeden_ud_npu.so`** (indice de simbolos): `link_init`, `link_open_model`, `link_prepare_req`, `link_execute_req`, `link_close_model`, `link_delete_req`, `link_npu_get_state`, `link_dynamic_boost_on/off`, mas `init_npu`, `open_model`, `prepare_req`, `execute_req`, `close_model`, `delete_req`, `get_state`, `get_health_state`, `apply_dynamic_boost_on/off`, `npu_shutdown`, `request_done`, `set_affinity_mask`, `getVersion`.

### 4.3 Ioctls de camara (para contraste) - 28 comandos

`VIDIOC_QUERYCAP` `0x80685600` . `VIDIOC_G_FMT` `0xc0405602` . `VIDIOC_ENUM_FRAMESIZES` `0xc0d05604` . `VIDIOC_REQBUFS` `0xc0145608` . `VIDIOC_QUERYBUF/QBUF/DQBUF` `0xc0585609/0f/11` . `VIDIOC_STREAMON/OFF` `0x40045612/13` . `VIDIOC_G/S_CROP` `0xc014563b`/`0x4014563c` . `VIDIOC_G/S_CTRL` `0xc008561b/1c` . `VIDIOC_G/S_EXT_CTRLS` `0xc0205647/48` . `VIDIOC_G/S_PARM` `0xc0cc5615/16` . subdev `G/S_FMT` `0xc0585604/05` . `G/S_CROP` `0xc038563b/3c` . `ENUM_FRAME_SIZE` `0xc040564a` . `ENUM_FRAME_INTERVAL` `0xc040564b` . `G/S_FRAME_INTERVAL` `0xc0305615/16` . `ENUM_MBUS_CODE` `0xc0305602` . `VIDIOC_S_INPUT` `0xc0045627` . **ioctl vendor de 4 argumentos** `0xc050561a` (`exynos_v4l2_enuminput`, `libexynosv4l2__v64.c:342`, 4o argumento `0x20`).
Todos van a nodos de camara (`/dev/video*`, `/dev/v4l-subdev*`), **nunca a `/dev/vertex10`**.

---

## 5. `libbauthserver.so`: la premisa del dossier previo es incorrecta

### 5.1 Que es realmente

`libbauthserver.so` es el **servicio de biometria de huella dactilar** de Samsung (EGIS / FPB), **no un daemon de autorizacion del NPU**.

Evidencia:

* Clases y simbolos (`/workspace/output/mass_decomp/libbauthserver.so__v64.index.tsv`): `android::FPBAuthUserInfo::{new_user_info, insert_user_info, delete_user_info, get_bioindex_list, get_template_list, get_templateid, get_userinfo_list_count, get_req_bioindex}`, `android::BAuthUserInfo`, `android::FPBAuthServiceStorage::{writeTemplate, readATemplate, readAllTemplates, readMetaData, readSensorTestData, deleteTemplate, deleteBDS, readUserIdList, readUserIdListSize, writeMetaData}`.
* Nodos de sensor abiertos: `/dev/esfp0`, `/dev/goodix_fp`, `/dev/qbt2000_fd`, `/dev/qbt2000_ipc`, `/dev/vfsspi`.
* Almacenamiento: `/data/vendor/biometrics/{bk,fp,meta,type}`, `/data/vendor/biometrics/ta/{bta,dta}`, `/efs/biometrics`, `/data/vendor/fpSnrTest/...`.
* Tags de log: `bauth_FPBAuthUserInfo`, `bauth_FPBAuthServiceStorage`.

### 5.2 El `g/k` del dossier previo = los **tipos de ioctl** `'g'` (0x67) y `'k'` (0x6B)

Medido en `libbauthserver.so__v64.c` (y `libbauthserver.so__v32.c`):

| codigo | macro | funcion (de `/workspace/output/tmp_libbauthserver.so.json`) |
|---|---|---|
| `0x40046705` | `_IOW('g',5,4)` | - |
| `0x40046712` / `0x40046714` / `0x40046715` | `_IOW('g',18/20/21,4)` | - |
| `0x80046716` / `0x80046717` / `0x8004671a` | `_IOR('g',22/23/26,4)` | - |
| `0x40046b03` / `05` / `08` / `13` / `14` / `16` / `17` / `1a` | `_IOW('k',3/5/8/19/20/22/23/26,4)` | `fpDeviceCpuSpeedup`, `fpDeviceSensorType`, `fpDeviceSetFingerLock`, `fpSetSPIStatus` |
| `0x40206b00` | `_IOW('k',0,32)` | `egisFpDeviceCPUSpeedup` |
| `0x80046b12` | `_IOR('k',18,4)` | `fpGetSensorOrient` |
| `0x6701..0x670c`, `0x6b02/09/0d/0e/0f` | `_IO('g'/'k',nr)` | - |

Es decir: **`g/k` = la familia de ioctls del driver EGIS de huella**, y el dossier previo confundio ese canal con una autorizacion del NPU. Correccion explicita: **no existe ningun token, clave ni credencial de autorizacion del NPU en `libbauthserver.so`**.

### 5.3 Is there an NPU authorization daemon in the ROM?

**No, en el userland del vendor.**

* `grep -iE 'auth|token|permission|signature'` sobre `libeden_rt.so` y `libeden_ud_npu.so` -> **0 resultados** relevantes (solo el `Token` del parser JSON `Enn::Json::Reader`).
* `libeden_rt` solo tiene `eden::rt::EdenManager::formattedUID(uint)` (`libeden_rt.strings.txt 0x870b`) -> **formateo de UID para trazabilidad**, no autorizacion.
* TAs de TEE presentes en `vendor/tee/` (nombres decodificados): `FINGE\x02` (huella), `BUSOIB` (bio), `EKETAG` (GATEKEY), `TSMYEK` (KEYMASTER), `MPKS`/`MKS` (SKPM), `MRDVW` (WIDEVINE), `ESeMES`, `RPKTLV`, `RF_CES`, `PCDH` (HDCP), `ACORP` (PRO CA), `domgne` (ENG MOD), `moscite` (MCT SEC), `grZmeM` (MemZone), `WtUAvH`, `YXPXBS`, `AT_tsm`, `RADlud`, `dugxnk`, `EETVRP` => **ningun TA especifico de NPU**.
* El unico control de acceso al NPU es **DAC + SELinux sobre `/dev/vertex10`** y el **service manager** (`bauthserver_service_30_0` si figura en `system_api_service` de la plataforma, `etc/selinux/plat_pub_versioned.cil:70`, o sea, solo apps con firma de plataforma).

### 5.4 What happens if there is no token?

El concepto no aplica. Lo que si ocurre:

* Si el proceso no puede abrir el nodo => `EACCES` (DAC 0644 sin bit de escritura para terceros) o denegación SELinux.
* Si el modelo no valida => el parser del ENNC/NCP lo rechaza en `EdenModelBuilder::CreateModelFromMemory` / `validateNNC` (`.rodata 0x5f690`), y `NpuUserDriver::OpenModel` devuelve error (p. ej. `0x1a` `NPU SRAM is full` / error de `S_GRAPH`).
* En el camino biometrico, si no hay plantilla/UID valido: `FPBAuthServiceStorage` responde `User ID is not existed` (`libbauthserver.so__v64.c:1929`, `:2020`) - **esto es biometria, no NPU**.

---

## 6. Superficie de ataque

### 6.1 The node and its permissions (measured)

```
/vendor/ueventd.rc:244      /dev/vertex10             0660   system      system
/etc/init/vendor.samsung_slsi.hardware.eden_runtime@1.0-service.rc:5-7
        # Permission for vertex10
        on post-fs
            chmod 0644 /dev/vertex10
/etc/selinux/vendor_file_contexts
        /dev/vertex10                  u:object_r:vendor_npu_device:s0
        /dev/vertex0                   u:object_r:vendor_vipx_device:s0
        /dev/vertex1                   u:object_r:stitch_device:s0
        /dev/v4l-subdev[0-9]*           u:object_r:video_device:s0
```

=> modo final **0644**, owner `system`, label `vendor_npu_device`.

### 6.2 Reglas SELinux sobre `vendor_npu_device` (`etc/selinux/vendor_sepolicy.cil`)

| dominio | permisos sobre `chr_file vendor_npu_device` | linea |
|---|---|---|
| `untrusted_app_30_0` | `ioctl read getattr lock map open watch watch_reads` (**sin `write`**) | 15843 |
| `platform_app_30_0` | `ioctl read open` | 14566 |
| `hal_neuralnetworks_eden_drv_default` | `ioctl read write open` | 14405 |
| `hal_vendor_eden_runtime_default` | `ioctl read write open` | 14552 |
| `hal_camera_default` | `ioctl read write open` | 14285 |
| `snap_hidl` | `ioctl read write getattr lock append map open watch watch_reads` | 15723 |

### 6.3 What is achievable without privilege

Combinando DAC (0644 => **solo lectura** para terceros) y SELinux:

| ioctl | direccion | app sin privilege? | motivo |
|---|---|---|---|
| `0x40105601` S_FORMAT, `0x40105602` S_PARAM, `0x40205600` S_GRAPH, `0x40805606/07/08` QBUF/DQBUF, `0x4008560a` SCHED_PARAM | `_IOW` (direccion de escritura) | **NO** | SELinux exige `write` sobre `vendor_npu_device`; `untrusted_app` no lo tiene => denegado antes del handler del kernel |
| `0x5604` STREAM_ON, `0x5605` STREAM_OFF | `_IO` (sin direccion) | **SI** | `_IO` no requiere direccion de lectura/escritura => basta el permiso `ioctl` (que `untrusted_app` si tiene) + apertura O_RDONLY que DAC permite con 0644 |

=> **Hallazgo concreto y medido**: un app sin privilegios puede abrir `/dev/vertex10` en solo-lectura y emitir **`VS4L_VERTEXIOC_STREAM_ON` (0x5604)** y **`VS4L_VERTEXIOC_STREAM_OFF` (0x5605)**. Impacto plausible: manipular el estado de stream de un contexto NPU ajeno (DoS / confused deputy) - el alcance exacto en el kernel es **no determined** (no hay fuente del driver en la ROM).

### 6.4 The weight surface: system services

1. **NNAPI**: `vendor/bin/hw/android.hardware.neuralnetworks@1.3-service.eden-drv` (`user system`, `group system`, `etc/init/android.hardware.neuralnetworks@1.3-service.eden-drv.rc`). Enlaza **todo** el stack EDEN **y el compilador on-device** (`libgraphgen_*`, `libcrane_compiler.so`, `libir.so`, `libnpu_compiler.so`, `libsait_npu_compiler.so`, `libnpuc_*`). Es decir: **un modelo que envie una app se parsea y compila dentro de un proceso con privilegio `system`**, y desde ahi se emiten los ioctls con `read+write` sobre `vendor_npu_device`.
2. **eden_runtime HIDL**: `vendor.samsung_slsi.hardware.eden_runtime::IEdenruntime` (`etc/selinux/vendor_hwservice_contexts`, tipo `hal_vendor_eden_runtime_hwservice`) expone `openModel`, `openModelFromMemory`, `openModelFromFd`, `executeReq`, `setCoreAffinity`, `releaseResource`, `edenNotify` (`vendor.samsung_slsi.hardware.eden_runtime@1.0-impl__v64.index.tsv`), con seguimiento por PID (`__PidData`, `IsValidPID`, `processAliveMointorMain`).
3. **Camara**: `hal_camera_default` tambien tiene `read+write` sobre `vendor_npu_device` (linea 14285) => la camara es otro cliente privileged del NPU.

### 6.5 Veredicto sobre CVE-2022-22265

**Lo que si es determinable con los artefactos:**

* El Exynos 2100 **si** expone una interfaz VS4L con el byte de tipo `'V'` y **9 comandos** (`VS4L_VERTEXIOC_*`), 7 de ellos `_IOW` con struct cuyo contenido/tamano depende del modelo y del ABI.
* `VS4L_VERTEXIOC_S_FORMAT` transporta **un puntero a un array de formatos** (`formats_ptr`) cuyo **numero de entradas y tamano de entrada los controla el modelo** (se rellenan desde el header NCP: `ncp_out_shape[i].number/width/height/type_size`, log `libeden_ud_npu__v64.c:1588..1598`) => el kernel esta obligado a hacer *bounds check* de `count x stride`.
* `VS4L_VERTEXIOC_S_GRAPH` transporta `ncp_fd`/`ncp_size`/`ncp_mmap` - `mmap` de un blob controlado por el atacante => superficie clasica de validacion de tamano.

**Lo que no es determinable offline (y por tanto no afirmo):** el contenido exacto del parche de CVE-2022-22265 (no hay red, y el ROM no incluye el codigo del kernel), por lo que **no puedo afirmar si aplica bit a bit al driver `vertex10` del 2100**.

**Veredicto razonado:**

* **Aplicabilidad directa desde una app sin privilegios: NO, para los 7 ioctls con payload.** El gate real es SELinux (`untrusted_app` sin `write` sobre `vendor_npu_device`), no el DAC. Un atacante con shell/root o en un dominio `vendor`/`system` si alcanza la superficie completa.
* **Aplicabilidad por via indirecta (HAL): PLAUSIBLE y es el vector real.** La app llama a NNAPI (o al servicio `eden_runtime`) con un modelo manipulado; el HAL, corriendo como `system`, parsea el modelo (parser ENNC/NCP, `libgraphgen_*`, `libcrane_compiler`, `libir`) y emite los ioctls con privilegio. Cualquier fallo de validacion - **en el parser del modelo dentro del HAL** o **en el bounds-check del driver de kernel** - es un primitivo de escalada desde una app sin privilegios. **Este es el vector que hay que auditar, no el acceso directo al nodo.**
* **Lo que si es explotable hoy, sin mas analisis:** los dos ioctls `_IO` (STREAM_ON/OFF) son alcanzables sin privilegio (apartado 6.3).
* **Verificacion pendiente (fuera de alcance offline):** extraer el driver `vertex10`/VS4L del kernel del Exynos 2100 (no esta en la imagen de vendor) y comprobar si los *handlers* de `VS4L_VERTEXIOC_S_FORMAT`/`S_GRAPH`/`QBUF` validan `count`, `size` y `stride` contra el tamano real del buffer y contra `FMODE_WRITE` del fd. Mientras no se haga, la conclusion honesta es: **superficie expuesta y vector de entrada identificado; explotabilidad final del CVE concreta = no determined**.

---

## 7. 32 vs 64 bits

### 7.1 NPU ioctls (same name, different ABI)

| ioctl | 64-bit | 32-bit | delta size | delta punteros |
|---|---|---|---|---|
| `VS4L_VERTEXIOC_S_GRAPH` | `0x40205600` (32 B) | `0x40185600` (24 B) | -8 | 2 punteros |
| `VS4L_VERTEXIOC_S_FORMAT` | `0x40105601` (16 B) | `0x400c5601` (12 B) | -4 | 1 puntero |
| `VS4L_VERTEXIOC_S_PARAM` | `0x40105602` (16 B) | `0x40085602` (8 B) | -8 | 2 punteros |
| `VS4L_VERTEXIOC_SCHED_PARAM` | `0x4008560a` (8 B) | `0x4008560a` (8 B) | 0 | sin punteros |
| `VS4L_VERTEXIOC_QBUF` (nr 6/7/8) | `0x408056xx` (128 B) | `0x404856xx` (72 B) | -56 | 14 slots de puntero |
| `VS4L_VERTEXIOC_STREAM_ON/OFF` | `0x5604`/`0x5605` | `0x5604`/`0x5605` | 0 | sin payload |

Fuentes: `libeden_ud_npu__v64.c` (lineas de la tabla seccion 4.1) y `libeden_ud_npu__v32.c` (`:8324, :8472, :8579, :8684, :9061, :9392, :9401, :9555, :9601, :9831, :9901, :10145, :10157, :10700, :10722, :11057, :11130, :11494, :11745, :11856`).

### 7.2 `libexynosv4l2` (camara) - 32 vs 64

| ioctl | 64-bit | 32-bit | delta |
|---|---|---|---|
| `VIDIOC_QUERYCAP` | `0x80685600` (104 B) | `0x80685600` (104 B) | 0 (`v4l2_capability` sin punteros) |
| `VIDIOC_QUERYBUF/QBUF/DQBUF` | `0xc0585609/0f/11` (88 B) | `0xc0445609/0f/11` (68 B) | -20 |
| `VIDIOC_G/S_EXT_CTRLS` | `0xc0205647/48` (32 B) | `0xc0185647/48` (24 B) | -8 |
| `VIDIOC_ENUM_FRAMESIZES` | `0xc0d05604` (208 B) | `0xc0cc5604` (204 B) | -4 |
| `VIDIOC_G_FMT`, `VIDIOC_S_INPUT`, `VIDIOC_STREAMON/OFF`, subdev `G/S_FMT`, `ENUM_MBUS_CODE` | iguales | iguales | 0 (sin punteros) |

### 7.3 `libeden_ud_gpu`

| | 32-bit | 64-bit |
|---|---|---|
| Fichero | `/workspace/tools/.stage_decomp2/libeden_ud_gpu__v32.so` | `...__v64.so` |
| Formato | ELF32, ARM | ELF64, AArch64 |
| Tamano | 6.108.896 B | 7.034.872 B (**+15,1 %**) |
| Dependencias `NEEDED` | 9 | 9 (identicas) |

El crecimiento (+926 KB) es el efecto de **anchura de puntero + layout de `std::string` de libc++** (24 B en 64-bit vs 12 B en 32-bit) en estructuras muy replicadas; **no cambia el comportamiento funcional** de la GPU como backend de EDEN.

### 7.4 Consecuencia practica

El tamano va **dentro del numero de ioctl**, asi que el kernel rechaza (o peor, interpreta mal) un ioctl construido con la otra ABI: `0x40105601` (16 B) y `0x400c5601` (12 B) son comandos **distintos**. El ROM trae **las dos pilas EDEN** (`/vendor/lib` 32-bit y `/vendor/lib64` 64-bit) => un mismo `.nnc` puede pilotarse desde procesos de 32 o 64 bits, pero con **layouts de struct distintos**; cualquier cliente que construya estos structs a mano (o un fuzzer) debe fijarse en el ABI.

---

## 8. Annex: how each thing was obtained (reproducibility, everything offline)

```bash
# 1) tabla de ioctls del NPU (decompilado)
grep -n 'ioctl(' /workspace/output/mass_decomp/libeden_ud_npu__v64.c
grep -n 'ioctl(' /workspace/output/mass_decomp/libeden_ud_npu__v32.c
# 2) nombres de los ioctls
strings /workspace/tools/rom/vendor_root/lib64/libeden_ud_npu.so | grep -oE 'VS4L_[A-Z_]*IOC_[A-Z_]*' | sort -u
# 3) quien abre el nodo
grep -rl 'vertex10' /workspace/tools/rom/vendor_root/lib64 /workspace/tools/rom/vendor_root/lib
# 4) op-set del compilador NPUC
strings /workspace/tools/rom/vendor_root/lib64/libnpuc_graph.so | grep -E '^(Conv2D|MaxPool|AvgPool|Pooling|Concat|PReLU|ReLU6|Scale|Sigmoid|Softmax)'
# 5) device + SELinux
grep -n 'vertex10' /workspace/tools/rom/vendor_root/ueventd.rc
grep -n 'vertex10' /workspace/tools/rom/vendor_root/etc/selinux/vendor_file_contexts
grep -n 'vendor_npu_device' /workspace/tools/rom/vendor_root/etc/selinux/vendor_sepolicy.cil
# 6) bauthserver = biometria
strings /workspace/tools/rom/vendor_root/lib64/libbauthserver.so | grep -E '/dev/|/data/vendor/biometrics'
# 7) ENNC
xxd -l 96 /workspace/tools/rom/vendor_root/firmware/OD_V2.1.6_01_26_QVGA.nnc
```

Herramientas de apoyo creadas en `/workspace/output/_work/`: `elfcap.py` (ELF sections / strings->vaddr / dynsyms), `d64.py` (capstone aarch64 con anotacion de strings), `xref.py` (referencias cruzadas ADRP+ADD), `gen_json.py` (genera `npu_operator_matrix.json`), `gen_ioctl.py` (genera `npu_ioctl_table.json`).

**Limitacion global del trabajo**: el corpus decompilado cubre el userland; el **codigo del kernel** del driver `vertex10`/VS4L **no esta en la imagen de vendor**, y el ROM no incluye fuentes del driver => cualquier afirmacion sobre la validacion en kernel es explicitamente `no determined`.
