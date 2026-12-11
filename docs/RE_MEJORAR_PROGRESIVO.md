# How to PROGRESSIVELY IMPROVE RE code (Go, Rust and whatever)


> **What this is:** How to improve the RE code progressively: the measured state by engine, where each piece lives and the worklist.
> **Who should read it:** an engineer who turns a binary into navigable code, or who ports a contract.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> MEASURED (2026-11-30): todas las cifras de esta guía salen de los ficheros de
> `docs/medidas/` que están en el repo.  No hay ni un número inventado.

Esta guía existe para que **cualquiera que llegue mañana** sepa (1) qué hay
medido, (2) dónde está cada pieza y (3) cuál es el siguiente paso concreto,
sin tener que reconstruir el contexto.

---

## 1. EL ESTADO MEASURED

El corpus es el binario `liblanguage_server.so` (el servidor de lenguaje de
Go que usa Antigravity) y sus **161.682 funciones**.

| Medida | Valor | Fichero que lo respalda |
|---|---|---|
| Funciones del corpus | **161.682** | `docs/medidas/cobertura-total.json` |
| Legibles por **alguna** vía | **159.900 (98,90 %)** | `docs/medidas/cobertura-total.json` |
| Con pseudocódigo en el **índice unificado** | **152.605 (94,39 %)** | `docs/medidas/indice-unificado.json` |
| Resto (sin pseudocódigo en el índice) | **9.077** | `docs/medidas/indice-unificado.json` |
| Wrappers del compilador sin pseudocódigo | **5.232** | `docs/medidas/wrappers-compilador.json` |
| …de los cuales, con destino de llamada resuelto | **5.057 (96,66 %)** | `docs/medidas/wrappers-compilador.json` |
| Destinos de llamada resueltos (en total) | **17.244** | `docs/medidas/wrappers-compilador.json` |
| Funciones sin ninguna llamada saliente | **174** | `docs/medidas/wrappers-compilador.json` |
| Gemelas byte a byte con pseudocódigo | **458** | `docs/medidas/gemelas-byte.json` |

### By motor (the tracks)

| Motor | Funciones | Qué es |
|---|---|---|
| `r2dec` | 81.749 | radare2 + el descompilador de Go. El que más rinde. |
| `ghidra-jvm` | 54.698 | Ghidra headless, con el cuerpo forzado desde el `pclntab`. |
| `r2ghidra` | 16.158 | Ghidra sobre el ELF, sin forzar el cuerpo. |
| `wrapper-reconstruido` | 4.793 | Wrappers del compilador reconstruidos a mano. |
| `proto-reconstruido` | 2 | Protos recuperados del material de Google. |
| `ninguno` | 9.077 | Sin pseudocódigo todavía. **Éste es el worklist.** |

---

## 2. WHERE IS EACH PIECE

### El índice (el punto de partida de cualquier tarea)

| Fichero | Tamaño | Qué es |
|---|---|---|
| `docs/medidas/indice-unificado.tsv` | 30,5 MB | Una fila por función: nombre, motor, categoría, tamaño. |
| `docs/medidas/cobertura-total.tsv` | 31,9 MB | Lo mismo + la vía por la que es legible cada función. |
| `docs/medidas/wrappers-compilador.tsv` | 2,8 MB | Los 5.232 wrappers del compilador y su destino resuelto. |
| `docs/medidas/gemelas-byte.tsv` | 140 kB | Las funciones con código byte a byte idéntico. |

> MEASURED: estos índices ocupan 65 MB.  **Se versionan a propósito** (decisión
> del jefe, 2026-11-30): son lo que permite que un agente nuevo **busque** en
> vez de re-ejecutar el pipeline entero (que son horas de Ghidra/r2dec).

### The pipeline (what regenerates them)

`tools/regenerar-go/pipeline-final-go.sh` es el camino único:

```text
1. regeneracion   -> regenerar.py      (ficheros Go desde el corpus)
2. go build       -> el modulo Go tiene que COMPILAR
3. go vet         -> y pasa el vet
4. intercambio    -> solo entonces se intercambia por el modulo entregado
5. cobertura medida -> medir_cobertura.py
```

MEASURED: el paso 4 está **condicionado**: si el módulo nuevo no compila, se
aborta y **se deja el módulo entregado intacto**.  El pipeline nunca deja el
módulo en peor estado del que estaba.

### Loose tools (for a specific task, without the entire pipeline)

| Herramienta | Para qué | Argumentos clave |
|---|---|---|
| `indice-unificado.py` | Reconstruir el índice desde el corpus | `--corpus`, `--salida` |
| `cobertura-total.py` | Unir índice + gemelas + wrappers | `--indice`, `--gemelas`, `--wrappers` |
| `gemelas-byte.py` | Detectar código byte a byte idéntico | `--bin`, `--indice` |
| `reconstruir-wrappers-compilador.py` | Resolver los 5.232 wrappers | `--bin`, `--indice` |
| `comparar-decompiladores.py` | Cuál motor gana en cada función | `--tsv`, `--ghidra`, `--bin` |
| `analizar-irreconstrubles.py` | Por qué falló cada motor | `--pendientes` |
| `informe-irreconstrubles.py` | Informe final con la evidencia | `--evidencia`, `--salida` |
| `anclas-pendientes.py` | **Las anclas de las funciones de código real sin pseudocódigo** | — |
| `decomp-r2dec.py` / `decomp-r2ghidra.py` / `decomp-ghidra-pclntab.sh` | Los tres motores | — |
| `elf-minimo.py` / `nombrar-simbolos.py` | Troceado y nombrado del ELF | — |
| `recuperar-protos-google.py` | Los protos | — |

El comando de cada uno:

```sh
python3 tools/regenerar-go/<herramienta>.py --help
```

---

## 3. EL WORKLIST: QUÉ MEJORAR

### 3.1 The 9,077 without pseudocode

Están en el índice unificado con `motor = ninguno`.  Para saber **por qué**
no se pudo decompilar, el camino es:

```sh
python3 tools/regenerar-go/anclas-pendientes.py       # las anclas de codigo real
python3 tools/regenerar-go/analizar-irreconstrubles.py --pendientes <fichero>
```

MEASURED (2026-11-30), el caso de las 103 funciones que el motor propio no
puede y `r2dec` sí:

| Motor | Resultado |
|---|---|
| Motor propio | **0** de 103 (80 morían con `Cannot properly adjust input varnodes`, y Ghidra se atribuía un cuerpo 6,54× mayor que el real) |
| `r2dec` | **103** de 103, 96 con control de flujo y 18 con cadenas |
| Reconstrucción de wrappers | 13 ok, 6 con destino, 3 sin fuente |

⇒ **El motor propio es el que falla, no el corpus.**  Para estas 103, la
vía buena es `r2dec` (o el 4.º motor, Ghidra con el cuerpo forzado desde el
`pclntab`, que existe justo para esto: `decomp-ghidra-pclntab.sh`).

### 3.2 The 5,232 compiler wrappers

5.057 ya tienen su destino resuelto (96,66 %).  Los que faltan:
`docs/medidas/wrappers-compilador.json` → `wrappers_sin_pseudocodigo`.

### 3.3 The 174 without any call

No se pueden resolver por análisis: hay que mirar el **cuerpo real** de la
función (`decomp-ghidra-pclntab.sh` con la extensión
`go-retool/ghidra/ImportGoRetoolSymbols.java` y el cuerpo forzado por
`tools/regenerar-go/ghidra/DecompileCuerpoPclntab.java`).

---

## 4. LAS REGLAS (no negociables)

1. **El módulo entregado sólo se cambia si el nuevo compila y pasa `go vet`.**
   El pipeline lo garantiza; si se edita a mano, hay que decirlo.
2. **Ningún secreto en los volcados del corpus.**  MEASURED: el volcado de
   `docs/corpus/sessions/` tiene el token redactado (`ghp_<REDACTADO>`) en la
   línea 934.  Si regeneras un volcado, **redacta** (el redactor del crate es
   `crate::redact_forma`) y comprueba con `grep` antes de commitear.
3. **Toda cifra va con su fichero.**  Si cambias un número, cambia también el
   JSON de `docs/medidas/` que lo respalda, o deja de ser verdad.
4. **Un trabajo = un commit**, con su fichero:línea en el mensaje.

---

## 5. THE NEXT CONCRETE STEP

Si vienes a mejorar el RE, este es el orden que menos tiempo desperdicia:

1. **Mide el punto de partida** (30 s):
   ```sh
   python3 tools/regenerar-go/cobertura-total.py \
     --indice docs/medidas/indice-unificado.tsv \
     --gemelas docs/medidas/gemelas-byte.tsv \
     --wrappers docs/medidas/wrappers-compilador.tsv
   ```
2. **Elige un hueco**: mira en el índice las funciones con `motor = ninguno`
   de tu categoría (la categoría está en la fila: `blaze-out`, `autogenerated`, …).
3. **Prueba el motor que gana**: `comparar-decompiladores.py` te dice, función
   a función, si `r2dec`, `r2ghidra` o Ghidra-forzado dan mejor resultado.
4. **Reconstruye los wrappers** que falten con `reconstruir-wrappers-compilador.py`.
5. **Regenera y verifica** con `pipeline-final-go.sh` (que compila, pasa el
   `vet` y mide la cobertura nueva).
6. **Compara la cobertura** antes/después y deja el JSON actualizado.

---

## 6. AND IF WHAT YOU WANT TO IMPROVE IS RUST (not Go)

El mismo patrón vale para el código de Rust, con dos diferencias:

* La **frontera de sistema** ya está hecha: `rust-core/src/sys.rs` (+ `sys/ffi.rs`,
  `sys/nnapi.rs`) es donde vive **todo** el `unsafe`, y el gate
  `tools/check-unsafe.sh` impide que `unsafe` entre en un módulo de lógica o
  que un módulo de la frontera **crezca**.
* El índice de funciones de Rust no es este: es el de `rust-core/src/re_*`
  (los motores de reingeniería).  El corpus de RE-Go es de **Go**; el de Rust
  tiene su propio residuo, medido en `docs/medidas/irreconstrubles_103.*`.

Lo que **sí** es común a los dos: el `README` de cada módulo, el `// Safety:`
al lado de cada bloque `unsafe`, y el gate que lo verifica.
