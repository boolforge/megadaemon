# PROMPT FOR EXTERNAL AGENT — ChatGPT Forensic Archiver within MegaDaemon

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the prompt that assigns the ChatGPT forensic archiver to an external agent.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CHATGPT_FORENSE.md](../CHATGPT_FORENSE.md).
> **Nothing was deleted:** the full text is below, unchanged.

> **Cómo usar este documento.** La §1 es el bloque que se **copia y pega** tal
> cual en la sesión del agente externo. Las §2–§9 son el contexto que acompaña
> a ese bloque: léelas también antes de arrancar, porque explican *por qué* el
> encargo está escrito así (anclajes exactos del repo, gates que bloquean,
> decisiones ya tomadas que no hay que re-litigar).
>
> Repo: <https://github.com/boolforge/megadaemon> (rama `main`).
> Documento: `EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md` (este fichero).
>
> **Las credenciales NO están en este fichero** (el repo es público). La sesión
> de ChatGPT se toma del estado del propio móvil (`<state_dir>/sync/sessions.json`),
> que se cosecha en el dispositivo: nadie pega una cookie en el repo ni en el
> prompt.

---

## 1. BLOQUE PARA COPIAR Y PEGAR

```
═══════════════════════════════════════════════════════════════════
CONTEXTO
═══════════════════════════════════════════════════════════════════
Trabajas en https://github.com/boolforge/megadaemon (rama `main`).

MegaDaemon es un daemon 100 % Rust (Android ARM64 / Exynos 2100 + Linux) que
ya tiene un motor de sincronización de conversaciones (`rust-core/src/sync.rs`,
`sync_chats.rs`, `sync_web.rs`), un cliente HTTP propio (`crates/webhttp`), un
cosechador de sesiones de las WebView (`sync_web::harvest_sessions_for`), un
cliente OAuth con PKCE y device-flow (`google_auth.rs`), un almacén con
cursores incrementales (`sync_chats.rs`), SQLite (`rusqlite`), SHA-256
(`sha2`), ZIP (`zip`), `oauth2`, `serde_json`, `url` y `ureq`.

Tu tarea: construir dentro de MegaDaemon un **archivador forense de ChatGPT**
que preserve la totalidad del material original (JSON byte a byte, árbol de
mensajes, ramas alternativas, metadatos multimodales y adjuntos), reutilizando
la infraestructura que ya existe y **sin duplicar** el motor de sincronización
ni tocar el comportamiento actual.

═══════════════════════════════════════════════════════════════════
1. EL HUECO EXACTO (motivación, en una frase)
═══════════════════════════════════════════════════════════════════
Hoy el conector de ChatGPT (`sync_web.rs:900`, rama `"chatgpt"` de
`pull_service`) normaliza y **descarta** lo que no cabe en el modelo común:
- el `mapping` se aplana a una lista ordenada por `create_time`
  (`sync_web.rs:945`), de modo que **se pierden las ramas alternativas**
  (los `children` con más de un hijo) y los nodos con `message: null`
  (`sync_web.rs:952`), que son los placeholders de las regeneraciones;
- las partes no textuales de `content.parts` se reduce a un descriptor
  (`chatgpt_adjuntos`, `sync_web.rs:2020`): se conserva nombre, mime y
  tamaño, pero **no el objeto original** ni el `content.metadata.attachments`
  completo ni el `message.metadata` (model_slug, request_id, estado…);
- el JSON crudo de la respuesta **no se guarda nunca**: sólo sobrevive su
 proyección normalizada. Un archivador forense necesita el ORIGINAL, no su
  resumen.

Ese hueco es el que tienes que cerrar.

═══════════════════════════════════════════════════════════════════
2. REGLAS DUPLICADAS QUE EL REPO YA IMPONE (léelas, no las descubras a golpes)
═══════════════════════════════════════════════════════════════════
El CI es BLOQUEANTE y hay gates que miden el estado del repo. Antes de escribir
código, lee estos ficheros (son la ley del repo):
  · docs/CI.md                      — qué corre y por qué
  · crates/calidad/src/steps.rs:65  — los pasos exactos del job `quality`
  · crates/gates/src/               — los gates (tipos, unsafe, nativo, python,
                                      knobs, modulos, higiene, ui-textos, propietario)
  · docs/WORKSPACE_NORM.md          — normas de escritura, git y artefactos
  · docs/AGENTE.md                  — la arquitectura del agente del repo

Consecuencias prácticas (esto NO es opcional):
  · CERO dependencias nuevas. Usa lo que ya está en `rust-core/Cargo.toml`:
    `sha2`, `blake3`, `zip`, `rusqlite`, `serde_json`, `url`, `ureq`,
    `oauth2`, `flate2`, `tar`, `zstd`, `rustls`, `ring`. NO añadas reqwest,
    hyper, tokio (aquí es opcional y sólo para `ssh`), ni crates de scraping.
  · CERO Python nuevo (el ratchet de Python sólo puede bajar) y CERO shell
    nuevo (allowlist cerrada en `tools/nativo-allowlist.txt`).
  · CERO `unsafe` y CERO `transmute` (hay ratchet y medidores).
  · Código y comentarios en INGLÉS (`crates/gates/src/lang.rs`:
    `IDIOMA_PROYECTO = "en"`). Los textos que la UI renderiza
    (`motivo`, `hint`, `detail`, `reason`, `nota`, `description`, `policy`,
    `exchange`, `texto`, `mensaje`, `error`, `label`, `etiqueta`, `summary`)
    también en inglés: lo bloquea el gate `md-gates ui-textos`.
    La DOCUMENTACIÓN puede ir en español (como el resto de `docs/`).
  · Cada módulo nuevo = fichero + `pub mod` en `rust-core/src/lib.rs`
    **en el mismo commit** (gate `md-gates higiene` + test `declared_modules`).
  · Los knobs (configuración) se documentan en `effective_config.rs` y **se leen
    de verdad** (ratchet `TECHO_HUERFANOS = 0`): un knob que nadie lee es una
    promesa que el sistema no cumple. El getter debe casar con el tipo y el
    default con el de la fábrica.
  · Nada se inventa: si el servidor responde 401/403/404 o no hay sesión, se
    REPORTA el error exacto; jamás se fabrica una conversación vacía para
    "rellenar" (es el principio del propio `sync_web.rs`).
  · Lo no verificado se marca con la cadena literal `NO VERIFICADO` y su razón.
  · Los secretos NO se imprimen (usa `crates/redact` y la huella
    `sha16` de `crates/webhttp`), no se versionan, y `state/` y `reference/`
    están inventariados por un gate: nada de credenciales ahí.
  · Git: nunca `git add -A`; sólo tus rutas exactas; nunca `push --force`;
    trabaja en una rama propia y deja `main` intacto.

═══════════════════════════════════════════════════════════════════
3. QUÉ TIENES QUE ENTREGAR (decisiones ya tomadas: NO las re-litigues)
═══════════════════════════════════════════════════════════════════
A) MÓDULO NUEVO: `rust-core/src/chatgpt_forense.rs`
B) CLI NUEVO:    `rust-core/src/bin/md-chatgpt-forense.rs`
   (modela el estilo de `rust-core/src/bin/md-sync-chats.rs`: `arg()`/`has()`,
   salida `--json`, `ExitCode` 0/1/2, texto de `usage()`)
C) ARNÉS DE PRUEBAS: `rust-core/tests/chatgpt_forense_smoke.rs`
   (modela `rust-core/tests/sync_chats_smoke.rs`: sólo API pública,
   determinista, SIN red y SIN móvil)
D) DOCUMENTO: `docs/CHATGPT_FORENSE.md` (español, fuente de verdad operativa:
   de dónde sale cada dato, esquema real medido, nivel de acceso, qué falta)

El resto del repo se toca de forma MÍNIMA y con un motivo:
  · `rust-core/src/sync_web.rs`: promover a `pub(crate)` los helpers que ya
    existen y que necesitas (`http_get` en `:544`, `user_agent()` en `:590`,
    `load_vault()`), para NO escribir un segundo cliente HTTP. Cambio de
    visibilidad, no de lógica. Si prefieres no tocar ese fichero, expón
    una función pública equivalente en el módulo nuevo que llame a las
    existentes — pero NO dupliques el transporte.
  · `rust-core/src/lib.rs`: el `pub mod chatgpt_forense;`.
  · Nada más. En particular NO rehaces `sync.rs`, ni `sync_chats.rs`, ni el
    hub de conversaciones, ni el modelo unificado.

═══════════════════════════════════════════════════════════════════
4. EL ARQUIVO FORENSE (la parte que diferencia esto de un exportador más)
═══════════════════════════════════════════════════════════════════
RAÍZ: `<state_dir>/forense/chatgpt/` (`state_dir()` de
`rust-core/src/state_dir.rs:42`; en el móvil, `/data/user/0/com.agy/files/
megadaemon/state`).

  raw/
    index/<cursor>.json        bytes EXACTOS de la respuesta del listado
    conversations/<id>.json    bytes EXACTOS de la respuesta de cada conversación
  tree/<id>.json               el árbol de mensajes, completo
  attachments/                 los adjuntos, con su nombre saneado
  derived/<id>.md              Markdown derivado (legible)
  derived/<id>.html             HTML derivado (legible)
  manifest.json                el índice forense: una fila por elemento
  manifest.sha256              SHA-256 de manifest.json
  state.ndjson                 diario de reanudación (una línea por conversación)

REGLAS DE INTEGRIDAD (el corazón del encargo):
  1. VERBATIM PRIMERO: los bytes crudos de la respuesta se escriben a disco
     ANTES de analizarlos, y se calculan su SHA-256 y su tamaño. El archivo
     crudo es la verdad; lo derivado es un índice de la verdad.
  2. El `manifest.json` enumera, por conversación: id, título, `update_time`,
     ruta del crudo, sha256 del crudo, bytes, nº de nodos, nº de ramas
     alternativas, nº de adjuntos y la lista de errores. Una fila de error
     NUNCA es un fichero vacío: es un error con su código HTTP y su texto.
  3. `manifest.sha256` permite comprobar que el manifiesto no se ha tocado.
  4. Todo adjunto descargado lleva su sha256 en el manifiesto; si la descarga
     falla, la fila dice el fallo (status + mensaje) y no hay fichero.
  5. Nada se borra ni se sobrescribe sin dejar rastro: si el mismo id cambia
     de `update_time`, la versión anterior se conserva con su hash y el
     manifiesto apunta a la nueva.

EL ÁRBOL (`tree/<id>.json`), que es lo que el exportador actual tira:
  · Todos los nodos del `mapping`, incluidos los que tienen `message: null`
    (los placeholders de las regeneraciones) — hoy se descartan en
    `sync_web.rs:952`.
  · Las aristas `parent` y `children` EXACTAS. Un nodo con más de un hijo es
    una RAMA ALTERNATIVA y se marca como tal.
  · La raíz (el nodo cuyo `parent` es null) y el camino principal derivado
    (de la raíz siguiendo el último hijo) marcados como DERIVADOS, no como
    verdad: la verdad es el conjunto de aristas.
  · De cada nodo con mensaje: `author.role` COMPLETO (incluye `system` y
    `tool`, que hoy se filtran), `content.parts` COMPLETOS (cada parte
    string Y cada parte objeto tal cual), `content.metadata` completo,
    `message.metadata` completo, `create_time`, `id`, `status`, y el
    `recipient` si existe.
  · Cada parte no textual (imagen, audio, fichero) se indexa junto con su
    entrada en `content.metadata.attachments` (file_name, mime_type,
    file_size, …) y con su `asset_pointer` o URL.

LOS ADJUNTOS:
  · Se descargan con la MISMA sesión que la conversación (cookie + UA +
    Referer), nunca con una petición desnuda: el `curl` del dispositivo es
    el transporte que Cloudflare acepta (`sync_web.rs` ya lo usa; un cliente
    HTTP distinto se encuentra con el desafío).
  · Nombre local = `sha256[..16]__<nombre saneado>`: el hash desambigua y el
    nombre sigue siendo legible. El saneado (`crate::path_jail` y/o una
    función propia) impide cualquier salida del directorio del archivo.
  · Se registran en el manifiesto: puntero original, nombre, mime, tamaño
    declarado, sha256 real, ruta local, status HTTP o error.

═══════════════════════════════════════════════════════════════════
5. AUTENTICACIÓN: LO VERIFICADO Y LO QUE NO PUEDES AFIRMAR
═══════════════════════════════════════════════════════════════════
VÍA PRINCIPAL (la que funciona): reutilizar la sesión ya cosechada.
  · `sync_web::harvest_sessions_for(None)` lee las cookies en claro de las
    WebView de las apps (`/data/data/com.openai.chatgpt/app_webview/Default/
    Cookies`, `sync_web.rs:63`) y las del navegador; las guarda en
    `<state_dir>/sync/sessions.json` (bóveda, `sync_web.rs:57`).
  · De ahí sale la cookie (y el bearer, si lo hay) de `chatgpt`.
  · Para la web: `sync_chats::chromium_cookies` y/o el CDP de
    `rust-core/src/sync/web_cdp.rs` (navegador real, sin WebView en el daemon).

VÍA SECUNDARIA (OAuth): el repo YA tiene un OAuth con PKCE y device-flow
(`google_auth::build_pkce_auth_url` `:538`, `start_device_flow` `:599`,
`refresh_with_oauth2` `:574`, crate `oauth2` v5). Eso es de GOOGLE.
  · NO presentes el OAuth de Google como sustituto de la autenticación de
    ChatGPT: un token de Google autentica al usuario ante Google, no ante
    OpenAI. Si no puedes verificar un flujo OAuth de OpenAI/ChatGPT, NO lo
    implementes: deja el hueco declarado como `NO VERIFICADO` y documenta
    qué haría falta.
  · `https://chatgpt.com/backend-api/*` NO es una API pública de OpenAI: son
    endpoints internos de la web. Documéntalo así, con esa etiqueta, y no
    prometas estabilidad ni SLA.
  · Cloudflare puede devolver 403 aunque la cookie sea válida: si eso ocurre,
    repórtalo como lo que es (bloqueo del borde) y NO lo disfraces de
    "sesión caducada".

═══════════════════════════════════════════════════════════════════
6. CONCURRENCIA, REANUDACIÓN E INCREMENTALIDAD
═══════════════════════════════════════════════════════════════════
  · Pool de hilos con `std::thread` + un canal acotado (NO tokio aquí). Límite
    por defecto pequeño y configurable por knob (lee el knob, §2).
  · Reanudación EXACTA: el estado (qué está hecho, qué está pendiente, el
    cursor del listado) va a `state.ndjson` (el diario de reanudación, sin dependencias), con
    escritura atómica. Si el proceso se corta, relanzar continúa donde estaba
    y NO vuelve a descargar lo ya descargado (se comprueba por sha256).
  · Incremental: el listado trae `update_time`; si una conversación no cambió,
    no se vuelve a descargar ni a reescribir. El manifiesto lo dice.
  · Escritura a disco en streaming (nada de acumular un archivo enorme en
    RAM): el body se escribe por trozos con un tope por archivo.

═══════════════════════════════════════════════════════════════════
7. EL CLI (contrato; respétalo)
═══════════════════════════════════════════════════════════════════
  md-chatgpt-forense archive [--out <dir>] [--limit <n>] [--no-attachments]
                              [--concurrency <n>] [--resume] [--json]
  md-chatgpt-forense verify  <dir>            # recalcula los hashes y contrasta
                                              # con el manifiesto → informe
  md-chatgpt-forense index   <dir>            # reconstruye el manifiesto desde
                                              # los crudos (tras una recuperación)
  md-chatgpt-forense report  <dir> [--format md|html|json]
  md-chatgpt-forense status  [--json]        # cola, cursor, último hash

  · `--json` en todas las que devuelven datos (mismo estilo que
    `md-sync-chats`).
  · Código de salida: 0 OK · 1 error real · 2 uso incorrecto.
  · `archive` NO escribe nunca en el almacén del sync: el archivo forense es
    un árbol propio. Si quieres alimentar el hub, es un comando explícito y
    aparte, y se documenta como tal.

═══════════════════════════════════════════════════════════════════
8. LO QUE NO DEBES HACER
═══════════════════════════════════════════════════════════════════
  · No escribir un segundo cliente HTTP (ni reqwest, ni ureq para chatgpt.com,
    ni un "descargador" propio con sockets): reutiliza el transporte que ya
    funciona contra Cloudflare.
  · No tocar la semántica de `sync.rs`, `sync_chats.rs` ni del hub.
  · No tocar `crates/webhttp` salvo que sea estrictamente necesario (es un
    crate con su propio contrato y sus tests).
  · No meter credenciales, cookies ni tokens en el repo, en `state/`,
    en `reference/` ni en los logs.
  · No subir los ratchets (Python, shell, unsafe, knobs huérfanos).
  · No declarar nada como verificado sin haberlo medido: el repo distingue
    `MEASURED` (medido, con su fecha y su cifra) de `NO VERIFICADO`.
  · No reescribir el historial de `main` ni hacer `push --force`.

═══════════════════════════════════════════════════════════════════
9. PRUEBAS (sin red, sin móvil, deterministas)
═══════════════════════════════════════════════════════════════════
En `rust-core/tests/chatgpt_forense_smoke.rs` (API pública, como el resto):
  · Un fixture JSON de ChatGPT con: `mapping` de varios nodos, un nodo con
    `message: null`, un nodo con DOS hijos (rama alternativa), una parte
    objeto (imagen) con su `content.metadata.attachments`, un `message.metadata`
    con `model_slug`, y un `create_time` real.
  · Casos: (a) el árbol conserva los nodos nulos y las ramas; (b) la
    normalización "de lectura" NO pierde ni el objeto de la parte ni el
    metadata; (c) el manifiesto y el sha256 cuadran; (d) `verify` detecta un
    fichero alterado; (e) el saneado de nombres no permite salir del
    directorio; (f) la reanudación no vuelve a descargar lo ya descargado;
    (g) una respuesta 403 se REPORTA como error y no produce datos falsos.
Y dentro del módulo (`#[cfg(test)]`): construcción del árbol, nombres seguros,
render Markdown, escritura atómica del manifiesto, lógica de cursor.

═══════════════════════════════════════════════════════════════════
10. GATES A PASAR (todos bloqueantes) — el mismo orden del CI
═══════════════════════════════════════════════════════════════════
  cargo fmt --check                              (en rust-core)
  cargo clippy --release --all-targets -- -D warnings   (en rust-core)
  cargo test --release            (en rust-core: suite completa)
  cargo test --test chatgpt_forense_smoke       (el arnés nuevo)
  md-gates sintaxis
  md-gates tipos
  md-gates unsafe
  md-gates nativo
  md-gates python
  md-gates modulos rust-core/src
  md-gates higiene rust-core/src
  md-gates knobs
  md-gates self-test
  md-gates arnes
  md-gates ui-textos
  md-gates propietario
  md-calidad all                (el todo-en-uno; el job `quality` del CI)
Localmente, `md-calidad all` exige `cargo`; si no puedes compilar en este entorno,
ejecuta los gates sueltos que no necesiten red y DÍLO CONCRETO en el informe
(`NO VERIFICADO: <gate>, <motivo>`), nunca "verde" sin haberlo visto.

═══════════════════════════════════════════════════════════════════
11. INFORME FINAL (el formato que espera el jefe)
═══════════════════════════════════════════════════════════════════
  · Qué se ha construido: ficheros, líneas, y QUÉ hace cada uno.
  · Las cifras MEDIDAS: conversaciones archivadas, bytes, nodos, ramas
    alternativas, adjuntos, tiempo y throughput si lo has medido (con su
    comando). Sin cifra inventada.
  · Los gates que has pasado, con su salida (o `NO VERIFICADO` + motivo).
  · Lo que NO funciona o NO está verificado, sin adornos.
  · El commit (rama + sha) y los ficheros tocados.
  · Una lista de decisiones que TOMASTE y que el jefe debería confirmar.
```

---

## 2. Why NOT another exporter (the reasoning that must be preserved)

El encargo tiene una trampa fácil: ChatGPT Bulk Exporter, `ezwep/chatgpt-exporter`
y `chatgpt-thread-exporter` ya existen y son buenos. **Copiar su arquitectura
dentro de MegaDaemon sería el error**: duplicarías el motor de sincronización,
el gestor de sesiones, el almacén con cursores y la capa de red que ya están
escritos, probados y medidos en este repo.

La diferencia de fondo no es el formato de salida, es la **fidelidad**:

| | Exportador habitual | Lo que se pide aquí |
|---|---|---|
| Fuente de verdad | el mensaje ya normalizado | los bytes crudos, con su hash |
| Árbol | una lista lineal | nodos + aristas + ramas alternativas |
| Multimodal | un descriptor de la parte | el objeto original + su metadata |
| Adjuntos | se descargan y listo | descarga + hash + estado en el manifiesto |
| Reanudación | "se ha descargado" | por hash, exacto, con cola |
| Verificabilidad | ninguna | `verify` recalcula y contrasta |

MegaDaemon ya tiene las cuatro piezas difíciles — red que Cloudflare acepta,
sesiones cosechadas, almacén incremental y bóveda de secretos. Lo que falta es
la **capa forense**: escribir lo crudo, indexarlo, hashearlo y poder
reconstruirlo.

## 3. The exact gap, with anchors

| Qué se pierde hoy | Dónde | Qué hay que hacer |
|---|---|---|
| El `mapping` se aplana por `create_time` | `rust-core/src/sync_web.rs:945` | conservar nodos + `parent`/`children` |
| Los nodos con `message: null` se descartan | `rust-core/src/sync_web.rs:952` | conservarlos (son las regeneraciones) |
| `role` `system`/`tool` se filtran | rama `chatgpt` de `pull_service`, `:900` | conservar el rol original |
| Las partes no textuales se reducen a un descriptor | `chatgpt_adjuntos`, `:2020` | guardar el objeto de la parte + `content.metadata.attachments` + `message.metadata` |
| El JSON crudo no se guarda | rama `chatgpt` de `pull_service` | escribir los bytes antes de analizar |
| El modelo común (rol, texto, ts, meta) | `sync.rs` | NO tocarlo: es otro producto, con otro propósito |

Lo segundo es importante: **el modelo unificado no se rompe**. Conviven las
dos cosas: el hub sigue viendo conversaciones legibles; el archivo forense
guarda la prueba. Quien quiera el original, lo tiene; quien quiera buscar, usa
la búsqueda de siempre.

## 4. Mapa del repo (anclajes verificados en `main`)

| Pieza | Ruta y símbolo | Para qué la usa el encargo |
|---|---|---|
| Sincronización web | `rust-core/src/sync_web.rs` — `web_pull` `:1228`, `pull_service` `:900` | el modelo a replicar **con más fidelidad**, no a copiar tal cual |
| Transporte real | `sync_web.rs` — `http_get` `:544`, `http_post` `:807`, `user_agent()` `:590` | el `curl` del móvil: el único que pasa Cloudflare |
| Sesiones | `sync_web.rs` — `harvest_sessions_for` `:232`, bóveda `:57` | la cookie de ChatGPT sin teclear nada |
| OAuth (Google) | `rust-core/src/google_auth.rs` — `build_pkce_auth_url` `:538`, `start_device_flow` `:599` | el patrón, NO la credencial de ChatGPT |
| Identidad | `rust-core/src/service_identity.rs` — `for_service` `:209`, `UA_CHATGPT_APP` `:37` | UA y Referer correctos por servicio |
| Estado | `rust-core/src/state_dir.rs:42` | la raíz del archivo forense |
| Configuración | `rust-core/src/effective_config.rs` — `u64_de` `:3329`, `bool_de` `:3324` | los knobs (y se LEEN, o el ratchet lo bloquea) |
| Almacén común | `rust-core/src/sync.rs` — `ingest_conversations` `:491`, `dispatch` `:1283` | la superficie MCP que hay que extender si toca |
| Chats unificados | `rust-core/src/sync_chats.rs` — `store_dir` `:592`, `pull` `:3090` | NO se modifica; sólo se referencia |
| Hub | `rust-core/src/sync/conversation_hub.rs` | NO se modifica |
| CDP del navegador | `rust-core/src/sync/web_cdp.rs` — `page_for` `:225`, `login` `:887` | sesiones web si las hay |
| Capa HTTP | `crates/webhttp/src/lib.rs` — `Request`, `Limits`, `redact`, `describe_headers` | los límites, la redacción y las huellas |
| Redacción | `crates/redact` | que un secreto no llegue a un log |
| CLI modelo | `rust-core/src/bin/md-sync-chats.rs` | el estilo del binario nuevo |
| Test modelo | `rust-core/tests/sync_chats_smoke.rs` | el estilo del arnés nuevo |
| Puertas | `crates/gates/src/`, `crates/calidad/src/steps.rs:65` | la lista de la §10 |
| Documento hermano | `docs/SYNC_CHATS_POR_SERVICIO.md` | el modelo documental a imitar |

## 5. Decisions already made (so that they are not re-litigated)

1. **Módulo propio, no ampliar el normalizador.** `chatgpt_forense.rs` al lado
   de `sync_web.rs`. Motivo: el normalizador sirve al hub; el archivo sirve a
   la prueba. Un solo módulo que fizer ambas cosas terminaría compromising a
   los dos.
2. **Un solo transporte.** El `curl` del dispositivo, el de `sync_web.rs`.
   Cloudflare decide; no se prueba suerte con otro cliente.
3. **Un solo almacén.** `state.ndjson` (el diario de reanudación) para la cola y los cursores;
   el contenido en el árbol de ficheros, porque un archivo grande en SQLite es
   una decisión que se paga mal.
4. **SHA-256 (`sha2`) para la integridad**, `blake3` si hace falta deduplicar
   adjuntos grandes. Cero dependencias nuevas.
5. **Hilos de `std`, no tokio.** El repo es `std` en estos caminos.
6. **OAuth de OpenAI: sólo si se verifica.** Si no, hueco declarado. El repo
   prefiere un hueco honesto a una ruta inventada.
7. **Sin escritura en el almacén del sync** desde `archive`: el archivo es
   aditivo. Alimentar el hub, si se quiere, es otro comando explícito.
8. **La CLI con `arg()`/`has()` y `--json`**, como `md-sync-chats`: la
   coherencia vale más que la elegancia.

## 6. Autenticación: el parte de honestidad

Esto ya lo decidió el análisis previo y hay que mantenerlo:

- **Verificado**: la cookie de sesión cosechada de la WebView de la app
  (`/data/data/com.openai.chatgpt/app_webview/Default/Cookies`) o del
  navegador permite reutilizar una sesión existente **si el servidor acepta la
  petición**. Eso es lo que ya hace `sync_web.rs` con `curl`.
- **Verificado**: Google OAuth autentica al usuario ante Google. Un token de
  Google **no** es una credencial de sesión de ChatGPT.
- **No verificado**: que exista un flujo OAuth de OpenAI utilizable desde
  este daemon, y que `https://chatgpt.com/backend-api/*` tenga contrato
  estable. Son endpoints internos de la web de ChatGPT.
- **Riesgo real**: Cloudflare puede devolver 403 aunque la cookie sea
  válida. El informe debe distinguir "sesión caducada" de "bloqueo del borde".

## 7. Format of archive files

```
<state_dir>/forense/chatgpt/
├── raw/
│   ├── index/<cursor>.json          bytes crudos del listado paginado
│   └── conversations/<id>.json      bytes crudos de cada conversación
├── tree/<id>.json                   nodos + aristas + ramas + multimetadata
├── attachments/<sha16>__<nombre>    los adjuntos
├── derived/<id>.md                  Markdown legible
├── derived/<id>.html                HTML legible
├── manifest.json                    el índice forense (una fila por cosa)
├── manifest.sha256                  sha256 de manifest.json
└── state.ndjson                     diario de reanudación (una línea por conversación)
```

`manifest.json` (extracto del modelo, no cerrado):

```json
{
  "version": 1,
  "service": "chatgpt",
  "generated_at": 0,
  "source": "chatgpt.com/backend-api (endpoint interno, sin contrato público)",
  "conversations": [
    {
      "id": "…",
      "title": "…",
      "update_time": 0,
      "raw_path": "raw/conversations/….json",
      "raw_sha256": "…",
      "raw_bytes": 0,
      "nodes": 0,
      "branches": 0,
      "attachments": [
        {
          "pointer": "file-service://file-…",
          "name": "…",
          "mime": "…",
          "declared_size": 0,
          "local_path": "attachments/…",
          "sha256": "…",
          "bytes": 0,
          "status": "ok"
        }
      ],
      "errors": []
    }
  ]
}
```

## 8. Glossary for the agent

| Término | Significado en este encargo |
|---|---|
| **verbatim** | los bytes tal cual los devolvió el servidor, sin re-serializar |
| **árbol** | el `mapping` con sus nodos y sus aristas, no una lista |
| **rama** | un nodo con más de un hijo (una regeneración) |
| **nodo nulo** | un nodo del `mapping` con `message: null` (placeholder) |
| **manifiesto** | el índice forense: qué hay, de dónde, con qué hash |
| **verificar** | recalcular los hashes y contrastar con el manifiesto |
| **reanudar** | continuar un archivo interrumpido sin repetir lo hecho |
| **no inventar** | un error se reporta como error; nunca se rellena con datos falsos |

## 9. Nota para quien coordina

Este encargo está pensado para un agente con capacidad para leer el repo y
medir. Los puntos donde NO debe dejar decisiones al implementador, porque
están fijados arriba y son los que hacen que el trabajo encaje:

1. el módulo y el binario nuevos, con sus nombres exactos;
2. el árbol de ficheros del archivo;
3. verbatim-primero y el manifiesto con hashes;
4. la autenticación por sesión cosechada, y el rechazo a inventar un OAuth;
5. la reutilización del transporte de `sync_web.rs`;
6. la lista de gates que hay que pasar.

Lo que SÍ queda abierto, y que el agente debe decidir y reportar: el número de
hilos por defecto, el nombre del binario final de cada formato derivado, el
formato exacto del Markdown y del HTML, y si el `state.ndjson` merece la pena
o basta un NDJSON de cola.