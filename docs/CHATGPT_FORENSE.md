# CHATGPT FORENSE — el archivador forense de ChatGPT


> **What this is:** The ChatGPT forensic archiver: the real file schema, the manifest, the commands, the knobs and the integrity and resume rules.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Fuente de verdad **operativa** del módulo `rust-core/src/chatgpt_forense.rs`
> y del CLI `rust-core/src/bin/md-chatgpt-forense.rs`.
>
> Escrito el 2026-12-06 leyendo el código (todo lo de abajo está **medido en
> el código**, no medido en una sesión real: ver §8).
> El encargo original está en `historico/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md`;
> el estado del trabajo, en `historico/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md`.

---

## 1. QUÉ HACE

El archivador descarga las conversaciones de una cuenta de ChatGPT y las
guarda **en crudo**, y a partir de los bytes crudos deriva un índice legible:

- el **crudo**: la respuesta exacta del servidor, byte a byte (la verdad);
- el **árbol**: los nodos del mensaje, las aristas `parent`/`children`, las
  **ramas alternativas**, el objeto original de cada parte no textual y los
  metadatos (`content.metadata`, `message.metadata`);
- el **Markdown** y el **HTML** derivados del árbol (lectura rápida);
- los **adjuntos** descargados con su SHA-256;
- el **manifiesto** con el SHA-256 de cada cosa;
- el **diario** de reanudación (una línea NDJSON por conversación acabada).

Lo que **NO** hace, y es importante:

- **NO escribe nunca en el almacén del `sync`**: el archivo forense es
  **aditivo**.  Es un directorio aparte.
- **NO inventa datos**: sin sesión, el comando responde con el estado real
  ("sin acceso"); un adjunto que no se puede descargar es una **fila de
  error** con su código HTTP, **nunca** un fichero vacío.
- **NO usa OAuth**: no hay OAuth de OpenAI.  La credencial es la **sesión
  cosechada** del navegador (cookies de la WebView), que la capa web ya
  tiene en su bóveda.

## 2. DE DÓNDE SALE CADA DATO

| Dato | Origen | Estado |
|---|---|---|
| Listado de conversaciones | `https://chatgpt.com/backend-api/conversations` (paginado) | endpoint **interno**, sin contrato público |
| Una conversación | `https://chatgpt.com/backend-api/conversation?id=<id>` | endpoint **interno**, sin contrato público |
| Sesión | `sync_web::load_vault()` → `sesion_cosechada()` | **MEDIDO** (la bóveda de la capa web lo tiene) |
| Adjuntos | dos candidatos, se prueban en orden (ver §8) | **NO VERIFICADO** contra una sesión real |

El transporte es una **trait** (`Transporte: Send + Sync`):

- `TransporteCurl` en el móvil (`curl --output <fichero>`): el cuerpo
  viaja **a un fichero**, nunca por un `String` de Rust (que perdería los
  bytes);
- un falso determinista en las pruebas (arnés
  `rust-core/tests/chatgpt_forense_smoke.rs`, 9 pruebas, sin red).

El `curl` del móvil se invoca con `su` si existe y directo si no.

## 3. THE REAL FILE SCHEMA (measured by the code)

RAÍZ: `<state_dir>/forense/chatgpt/` (`state_dir()` de
`rust-core/src/state_dir.rs`; en el móvil,
`/data/user/0/com.agy/files/megadaemon/state`).

```
forense/chatgpt/
├── raw/
│   ├── index/<cursor>.json          bytes EXACTOS de la página del listado
│   └── conversations/<id>.json      bytes EXACTOS de la conversación
│       (o <id>.json.zst si se comprimió con zstd)
├── tree/<id>.json                   el árbol de mensajes (índice)
├── attachments/<sha16>__<nombre>    los adjuntos (nombre saneado)
├── derived/<id>.md                  Markdown legible
├── derived/<id>.html                HTML legible
├── manifest.json                    el índice forense (una fila por cosa)
├── manifest.sha256                  SHA-256 de manifest.json
└── state.ndjson                     diario de reanudación (una línea por
                                    conversación acabada)
```

**Corrección al encargo**: el encargo (su §7) decía `state.sqlite` con
`rusqlite`; la implementación usa un **diario NDJSON** (`state.ndjson`), sin
dependencias nuevas.  El NDJSON es reescribible con un `append` y se puede
leer línea a línea sin cargar el fichero entero en memoria.

## 4. EL MANIFIESTO (campos reales)

```json
{
  "version": 1,
  "service": "chatgpt",
  "generated_at": 0,
  "source": "chatgpt.com/backend-api (internal endpoint, no public contract)",
  "conversations": [
    {
      "id": "...",
      "title": "...",
      "update_time": 0,
      "raw_path": "raw/conversations/<id>.json.zst",
      "raw_sha256": "<sha256 de los bytes CRUDOS>",
      "raw_bytes": 12345,
      "stored_sha256": "<sha256 de lo que está en disco>",
      "stored_bytes": 4567,
      "compression": "zstd-22",
      "tree_path": "tree/<id>.json",
      "derived": ["derived/<id>.md", "derived/<id>.html"],
      "nodes": 0,
      "branches": 0,
      "attachments": [],
      "status": "ok",
      "reused": false
    }
  ]
}
```

Claves que **importan**:

- `raw_sha256` es el hash de los bytes **originales** (antes de comprimir);
  `stored_sha256` es el hash de lo que hay **en disco**.  Son distintos si
  hubo compresión, y por eso se guardan los dos.
- `status` puede ser `"ok"` o el código de error; una fila de error no
  tiene fichero.
- El manifiesto se escribe con **rename atómico** y su propio hash va en
  `manifest.sha256`.

## 5. LOS COMANDOS

```
md-chatgpt-forense archive [--out DIR] [--limit N] [--no-attachments]
                            [--concurrency N] [--no-resume] [--json]
md-chatgpt-forense verify  DIR [--json]
md-chatgpt-forense index   DIR [--json]
md-chatgpt-forense report  DIR [--format md|html|json] [--json]
md-chatgpt-forense status  [DIR] [--json]
```

- `archive`: pagina el listado real, escribe los bytes crudos, deriva el
  árbol y los formatos, descarga los adjuntos y escribe el manifiesto.
- `verify`: **recalcula** los hashes y los contrasta con el manifiesto
  (detecta un fichero alterado).  Devuelve `manifest_sha256_ok`.
- `index`: **reconstruye** el manifiesto y los árboles desde los ficheros
  crudos (la herramienta de recuperación si el manifiesto se pierde).
- `report`: el informe legible (Markdown, HTML o JSON).
- `status`: el estado del archivo (qué hay, qué falta).

## 6. LOS KNOBS (los nombres REALES)

Sección `forense` de `rust-core/src/effective_config.rs`.  Los **ocho** de
este módulo (el gate `knobs` los cuenta como leídos):

| Knob | Tipo | Default | Qué hace |
|---|---|---|---|
| `forense.chatgpt_max_paginas` | u64 | 500 | páginas del listado |
| `forense.chatgpt_page_limit` | u64 | 25 | conversaciones por página |
| `forense.chatgpt_hilos` | u64 | 4 | descargas simultáneas |
| `forense.chatgpt_timeout_ms` | u64 | 60000 | timeout de una petición |
| `forense.chatgpt_adjuntos` | bool | true | descargar adjuntos |
| `forense.chatgpt_max_attachment_bytes` | u64 | 0 | tope de un adjunto (0 = **sin tope**) |
| `forense.chatgpt_compresion_nivel` | u64 | 22 | nivel de zstd (22 = el máximo) |

> **Aviso de deriva**: el prompt de continuación (§4) hablaba de **seis**
> knobs y del nombre `forense.chatgpt_max_adjunto_bytes`.  El código real
> usa **ocho** y el nombre es `forense.chatgpt_max_attachment_bytes`.  El
> que manda es el código.

Además, `forense.chatgpt_max_attachment_bytes = 0` significa **sin tope**:
> el tope de bytes descomprimidos de un fichero almacenado sí existe y es
> fijo (`TOPE_DESCOMPRESION` = 256 MiB) para que un fichero comprimido
> ("bomba zstd") no se descomprima entero en memoria.

## 7. INTEGRIDAD Y REANUDACIÓN

1. **VERBATIM PRIMERO**: los bytes crudos se escriben a disco **antes** de
   analizarlos, y se calculan su SHA-256 y su tamaño.
2. La reanudación comprueba el **SHA-256** del fichero crudo antes de
   reutilizarlo (no se fía de la fecha): si el hash no cuadra, se vuelve a
   descargar.
3. `manifest.sha256` permite saber si el manifiesto se ha tocado.
4. Todo adjunto descargado lleva su `sha256` en el manifiesto.
5. Los hilos son de `std` con `thread::scope` (tope 16); **nada** de tokio.

## 8. WHAT IS **NOT** VERIFIED

No lo presentes como bueno:

- **La URL de los adjuntos.**  `urls_de_adjunto` prueba dos candidatos
  (`/backend-api/files/{id}/download` y `files.oaiusercontent.com/{id}`):
  **NO** se midieron contra una sesión real.  El manifiesto dice de dónde
  salió cada byte; si ninguno responde, es un error, nunca un fichero vacío.
- **La autenticación.**  Sólo está verificada la **sesión cosechada**.  No
  hay OAuth de OpenAI, y no se debe inventar: un token de Google NO es una
  credencial de ChatGPT.
- **El Cloudflare.**  Un 403 puede ser el **borde**, no la sesión caducada:
  hay que distinguirlo en el informe.
- **Los endpoints** `/backend-api/*` son internos de la web de ChatGPT, sin
  contrato público: pueden cambiar sin aviso.
- **Nada de esto se ha ejecutado contra una cuenta real**: el módulo se ha
  probado con el arnés determinista (falso), no con la red.

## 9. WHAT IS MISSING

- Probar un `archive` real en el móvil (el daemon corre como root y su
  `curl` pasa Cloudflare) y anotar el resultado: 200, 403 del borde, o
  sin sesión.
- Medir la URL real de los adjuntos y dejar **un** candidato en el código.
- El comando `md-chatgpt-forense` **no** está exposed en el MCP
  (`tool_definitions`/`dispatch`): se pide desde la línea de órdenes.
