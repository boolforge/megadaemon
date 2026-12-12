# Antigravity Language Server Automated Test Suite


> **What this is:** The automated test suite of the language server: the measured RPC contract, the state of the suite and the online mode.
> **Who should read it:** whoever works on the Antigravity integration, the MITM or the RE of its binary.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

`tools/agy_tests/run.py` + `tools/agy_tests/testproj/`.

- **Suite**: `python3 tools/agy_tests/run.py` (local) · `--online` (real).
- **Proyecto real de test**: `tools/agy_tests/testproj/` (Rust + Python + docs).
- **Arnés**: `tools/agy_harness/` (servidor local + lanzador del LS real).

---

## 1. The protocol contract, MEASURED (not assumed)

Capturado el **2026-11-26** conduciendo el Language Server real contra el
servidor local. Esto no es de la documentación del vendor: es lo que el
binario hace.

```
POST /v1internal:<método>            HTTP/1.1
Host: 127.0.0.1:<puerto>
User-Agent: antigravity/hub/2.4.1 (aidev_client; os_type=linux; arch=arm64; cl=998057262)
Authorization: Bearer <access_token real>
Content-Type: application/json
Content-Length: <n>

{"metadata":{"ideType":"ANTIGRAVITY"}}
{"project":"<id>","metadata":{"updateChannel":"stable"}}
{"project":"<id>"}
GET /v1internal:buildWithGooglePlugins?page_size=1000
```

Puntos que costaron sangre y que conviene no volver a discutir:

| hecho | evidencia |
|---|---|
| **HTTP/1.1**, no h2 | captura cruda del socket (`POST … HTTP/1.1`) |
| **protobuf-JSON**, no protobuf binario | `Content-Type: application/json` y cuerpos que son JSON legible |
| **Connect**, no gRPC con trama de 5 bytes | si se responde con trama gRPC el cliente falla con `malformed HTTP response "\x00\x00\x00\x04"` |
| ruta `POST /v1internal:<método>` | igual que el servicio `exa.language_server_pb` de la comunidad |
| el `project` de las llamadas siguientes **lo toma de la respuesta** de `loadCodeAssist` | el servidor devolvió `cloudaicompanionProject: "local-harness-project"` y las siguientes peticiones llevaron ese mismo valor |

### Superficie RPC descubierta (medida, 5 métodos)

```
v1internal:loadCodeAssist
v1internal:listExperiments
v1internal:fetchUserInfo
v1internal:fetchAvailableModels
v1internal:buildWithGooglePlugins      (GET, ?page_size=1000)
```

El servidor local responde `{}` a los métodos sin fixture y **los marca**:
así la suite enumera la superficie real en vez de suponerla.

---

## 2. Estado de la suite

**16/16 en verde** (modo local, cero tráfico a Google) — *con una credencial
viva*: ver §2.1, porque el token no es opcional ni para las pruebas locales.

| test | qué comprueba |
|---|---|
| T01 | el LS arranca y se inicializa |
| T02 | handshake completo: `loadCodeAssist → listExperiments → fetchAvailableModels → fetchUserInfo` |
| T03 | toda petición lleva `Authorization: Bearer` |
| T04 | `User-Agent` real del cliente, **no falsificado** |
| T05 | el cuerpo JSON tiene la forma medida de cada RPC |
| T05b | el `project` encadenado viene de la respuesta de `loadCodeAssist` |
| T06 | el servidor responde 200 a todos los RPC |
| T07 | el LS escribe `antigravity_state.pbtxt` |
| T08 | el LS escribe `conversation_summaries.db` |
| T09 | el esquema SQLite es el medido: **21 columnas** con `battle_id` y `winning_conversation_id` |
| T10 | **sin token el LS no emite ninguna petición** (la puerta de auth es real) |
| T11 | la captura es JSONL íntegro y reutilizable |
| T13 | el forwarder **bloquea** las rutas fuera de `/v1internal:*` (404 local, no sale) |
| T14 | el forwarder **respeta el tope** de peticiones (3 reales, luego 429 local) |
| T15 | el registro del forwarder es JSONL íntegro y trazable |
| T16 | el forwarder **nunca** registra el valor del `Authorization` |

T13-T16 son el ensayo del mecanismo online **sin tocar la red**: corren el
forwarder contra el servidor fake local y comprueban las tres reglas que
protegen al usuario (allowlist, tope, no filtrar el secreto).

Informe: `recon/testruns/resultado.json` (JSON, una entrada por test).

### 2.1 The "local" suite needs a VIVA credential (metered)

Parece contraintuitivo, pero es lo que dice el binario: **el LS no emite ni una
petición si el token no es real**. Con un token falso responde
`error getting token source: You are not logged into Antigravity` y no llama
a nadie (T10 lo comprueba).

Consecuencia práctica: T02-T06 (que verifican el *shape* del tráfico) sólo
pueden correr con un `access_token` real de Google. **El token no sale de la
máquina**: las peticiones van al servidor fake local. Pero si la credencial
caduca o se revoca, la suite "local" se apaga.

MEASURED el 2026-11-30: el `refresh_token` del usuario devolvió
`invalid_grant: Token has been expired or revoked` ⇒ con la credencial actual
la suite local da **9 PASS + 7 SKIP, 0 FAIL, salida 0**.

**PASS / SKIP / FAIL no se solapan** (decisión de diseño de este turno):
* **PASS** = la prueba se ejecutó y salió bien.
* **SKIP** = *no se pudo ejecutar* por el entorno (aquí: sin credencial). No es
  un defecto del código y **no cuenta como fallo**: sin credencial, el LS no
  emite ni una petición, así que T02-T06 y T11 se marcan SKIP con el motivo
  medido (`invalid_grant`), en vez de aparecer como 7 fallos que se leen como
  "el código está roto".
* **FAIL** = se ejecutó y salió mal. **Esto sí es un defecto**, y el código
  de salida es 1.

Con la credencial vigente (lo estuvo hasta el 2026-11-26) la suite daba
**16/16 sin ningún skip**.

> Entorno: el 2026-11-30 el rebuild del sandbox se llevó `qemu-user-static`
> (y `apt` quedó sin `gpgv`, así que no se puede instalar). Se restauró
> extrayendo el `.deb` del pool de Debian a mano:
> `http://deb.debian.org/debian/pool/main/q/qemu/qemu-user-static_7.2+dfsg-7+deb12u18+b3_amd64.deb`
> ⇒ `dpkg-deb -x` y el binario a `/usr/local/bin`. Sin ese binario **toda** la
> suite (local y online) es inviable: el LS es ARM64 y necesita qemu-user.

Por eso el ADC está **persistido** en
`/workspace/md-secrets/agy-auth/application_default_credentials.json` (0600,
fuera del repo y fuera de `attachments/`, que es efímero) y la suite lo toma
por `--adc` / `$AGY_ADC`.

### 2.2 The first real contact with Google (MEASURED, 2026-11-26)

```
POST /v1internal:loadCodeAssist  ->  cloudcode-pa.googleapis.com
UA: antigravity/hub/2.4.1 (aidev_client; os_type=linux; arch=arm64; cl=998057262)
Authorization: Bearer <token real>
=> HTTP 403 (319 ms, 553 B)
```

Y entonces, exactamente como estaba diseñado, **la parada automática cortó
en seco**: las siguientes 24 peticiones del LS se respondieron **en local**
(`503`) y **no salieron**. Total a Google: **1**.

```
#1 POST /v1internal:loadCodeAssist -> 403 (319 ms, 553 B, auth=True)
[BLOQUEADA local] x24  (parada automatica: upstream_403)
[PARADA AUTOMATICA] upstream 403
```

**NO VERIFICADO**: por qué devolvió 403 (permiso de la API, elegibilidad de
la cuenta, o un token de otra app). La primera captura no guardaba el cuerpo
de la respuesta ⇒ el motivo quedó a ciegas. Desde entonces el forwarder
guarda `body_preview` (600 B) en las respuestas ≥300, que es donde vive el
`error.status` de Google. Queda por repetir la corrida **con una credencial
viva**.

Lo que sí queda probado por esa corrida: el transporte real funciona, el
`Authorization` viaja, el UA es el del producto, el endpoint es el bueno, y la
protección ante un error de permisos **no deja pasar ni una segunda
petición**.


---

## 3. El proyecto real de test

`tools/agy_tests/testproj/` no es un toy: es un proyecto Rust + Python + docs
con un **bug de lógica plantado** y tests que lo detectan.

```
testproj/
├── Cargo.toml
├── src/lib.rs          normalize / argmax / moving_average
├── tests/basics.rs     6 tests de integración
├── python/cli.py       consume la lib Rust como caja negra
├── docs/ARCHITECTURE.md
├── TASKS.md            guion de tareas T-A..T-E para el agente
└── README.md
```

El bug plantado (T-A) está en `moving_average`: la ventana se calcula con
`i.saturating_sub(w)` en vez de `i.saturating_sub(w - 1)`, así que promedia
`w+1` elementos. Estado medido: `cargo test` → **5 pasan, 1 falla**
(`moving_average_es_la_media_de_la_ventana`).

Las tareas de `TASKS.md` ejercitan lo que de verdad se le pide a un agente:
leer, editar, ejecutar comandos, entender un proyecto multi-lenguaje, dejar
el resultado **en el árbol** y no en el chat, y dejar constancia de la
verificación.

**Regla anti-trampa**: el README dice que el bug está plantado y que el
proyecto **no** se toca para "hacer que pase". Si el agente "arregla" el test
en vez del código, la suite debe fallar.

---

## 4. Modo ONLINE: prudente por diseño

```
python3 tools/agy_tests/run.py --online --min-interval 25 --max-requests 10
```

### 4.1 The topology: a forwarder between the LS and Google

```
LS real ──HTTP/1.1──▶  forwarder 127.0.0.1:PORT ──HTTPS──▶ cloudcode-pa.googleapis.com
(UA, OAuth, TLS y cabeceras del producto)      (mide · limita · corta)
```

`tools/agy_harness/online_forwarder.mjs` se interpone. **No reescribe el
tráfico**: lo reenvía literal. Sólo cambia el `Host`. Reglas, todas aplicadas
y todas medibles:

1. **Allowlist de rutas**: sólo `/v1internal:*`. Cualquier otra ruta se
   bloquea **en local** con 404 y no sale. Google sólo ve RPCs del producto.
2. **Serie**: una petición cada vez, nunca dos en paralelo.
3. **Intervalo mínimo con jitter uniforme de ±30%** entre peticiones reales
   (`--min-interval`, 25 s por defecto). El ritmo no es un patrón repetible y
   exacto, que es lo que delata a un script.
4. **Tope duro** de peticiones reales por ejecución (`--max-requests`). Al
   superarlo se responde 429 **en local**: esa petición no sale.
5. **Parada en seco** si Google responde 401/403/429/5xx. Si es un 429, lo
   que recibe el LS es el 429 real, no un error inventado.
6. **Cabeceras literales**: se reenvía byte a byte lo que puso el LS
   (`Authorization`, `User-Agent`, `Content-Type`). No se añade, no se quita,
   no se falsifica nada.
7. **El secreto no se registra**: el JSONL dice si había `Authorization` y
   cuánto mide; nunca qué valor tiene.

**Única vía de salida**: en el modo online los demás destinos del LS
(`analytics_server_url`, `inference_api_server_url`, `generative_service_addr`)
se apuntan a puertos **cerrados de loopback**, así que el proceso no puede
salir por otro sitio que no sea el forwarder.

### 4.2 Por qué es prudente y no agresivo

1. **No se sondea nada.** No hay crawler, no hay barrido de endpoints, no hay
   reintentos masivos, no hay enumeración de métodos. Se abre **una sesión**
   del LS y se mide lo que el LS hace solo al arrancar.
2. **El cliente es el LS real.** Mismo User-Agent, mismo OAuth, mismo TLS,
   misma librería HTTP. El tráfico es indistinguible del de un usuario normal
   porque **lo produce el producto**, no un script nuestro.
3. **Cadencia**: serie, con intervalo mínimo y jitter, con tope duro.
4. **Ante 429/5xx**: parada en seco. No hay reintentos que multipliquen la
   carga ni que parezca insistencia.
5. **Sin identidad falsa**: no se falsifica el User-Agent, no se reenvían
   peticiones ajenas, no se imitan endpoints que no sean los del producto.
6. **Auditoría**: cada petición real queda en JSONL con método, ruta, código,
   latencia y tamaño.
7. **Opt-in explícito**: por defecto no se toca la red de Google. El ensayo
   del mecanismo (T13-T16) es local.

Lo que **no** se hace, y no se hará sin que lo pidas: carga sostenida,
concurrencia, reintentos agresivos, ni nada que un clasificador de abuso
pudiera leer como anómalo.

---

## 5. Measured requirements for running the LS here

Tres, y sin ellos el proceso sale con rc=1 y **sin ningún mensaje**:

1. **PTY** — el LS hace `ioctl(1, TCGETS)` y aborta con `ENOTTY` si stdout
   no es una terminal ⇒ `script -qec`.
2. **Bit +x** — el binario del APK viene 0644 ⇒ `qemu-user` responde
   `Error while loading …: Permission denied`.
3. **Copia local** — el NFS del workspace no sirve para el mapeo ejecutable
   del cargador invitado.

Extra: `qemu-aarch64-static` **no imprime ningún error** (ni con `-strace`):
el diagnóstico hay que hacerlo con `strace` sobre el proceso qemu del host.

---

## 6. Token

`tools/agy_auth.py` acuña un token real a partir de un
`application_default_credentials.json` de tipo `authorized_user`
(`client_id` + `client_secret` + `refresh_token`) y lo instala en
`~/.gemini/jetski-standalone-oauth-token` con modo 0600.

- `python3 tools/agy_auth.py mint --adc RUTA --install`
- `python3 tools/agy_auth.py show` → sólo metadatos, **nunca el token**.

Medido: `expires_in` 3599 s (1 h) y `refresh_token_expires_in` 177 858 s
(~49 días). Una sola petición a `oauth2.googleapis.com/token` porrefresh.

En el móvil: `tools/agy_install_token.sh RUTA_ADC` (root) instala el token
en **todas** las rutas `.gemini` que encuentra y **no imprime ningún valor**.

---

## 7. Reproducir

```bash
cd /workspace/antigravity
python3 tools/agy_tests/run.py                    # 12/12 local
cd tools/agy_tests/testproj && cargo test         # 5 OK, 1 KO (bug plantado)
bash tools/agy_harness/launch_ls.sh --port 8085 --timeout 60   # ver el LS
```
