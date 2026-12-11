# Rescue of a mobile phone with a damaged Termux — MEASURED dossier


> **What this is:** The rescue of a phone with a damaged Termux: the command, the eight measured defects and what the coroner looked at wrongly.
> **Who should read it:** whoever has to install, update, recover or reach the Galaxy S21 Ultra.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Fecha: 2026-12-01 · Móvil: Samsung (Exynos 2100, Android, Magisk) · Nodo `samsung`
> Fuentes: `megadaemon.log` (595.002 B), `megadaemon.state` (63 B), `megadaemon.url` (539 B)
> y el **entero `/data/adb/megadaemon`** (7z partido en 2 partes, reensamblado y
> extraído: 1.142 ficheros, 609 MB descomprimidos).
> Todo lo de abajo está **MEASURED** sobre esos ficheros, no deducido.

---

## 1. El comando

```sh
# EN EL MÓVIL (Termux, aunque esté averiado).  NO reinicia el móvil.
curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/md-rescate.sh \
     -o "$HOME/md-rescate.sh" && su -c "sh $HOME/md-rescate.sh"
```

Variantes:

| variante | para qué |
|---|---|
| `sh md-rescate.sh` | TODO: instala, recupera, repara, diagnostica, forense, Drive y GitHub |
| `sh md-rescate.sh --solo-auditar` | **no escribe nada**: sólo el informe |
| `sh md-rescate.sh --auto` | nunca pregunta (tuberías/CI) |
| `sh md-rescate.sh --json` | veredicto final en JSON |
| `sh md-rescate.sh --sin-drive` / `--sin-github` | deja esa credencial fuera |

Sin `curl` en el móvil: `wget -qO- <url> > $HOME/md-rescate.sh` (o `busybox wget`).
Sin red: el script **igual arregla el entorno local** (que es lo que mata al
móvil) y lo dice; lo demás queda pendiente.

**El script sube a root solo** (`su`) porque el stack de MegaDaemon vive en
Magisk (`/data/adb/service.d`), **no en Termux**: un Termux averiado no tiene
por qué ser un móvil averiado.

### What it does, in phases

| fase | qué | cómo (reutilización) |
|---|---|---|
| 0 | entorno: móvil, root, curl, prefijo | — |
| 1 | **repara el entorno local SIN red** | lo único que hace el script de verdad |
| 2 | trae el forense nativo y los scripts | release + `raw.githubusercontent` |
| 3 | **recupera los canales ANTES de instalar** | `deploy/recover_channels.sh` (techo 240 s) |
| 4 | instala lo último | `megadaemon-movil-autocontenido.sh` (1 descarga, 0 red después) y, si falla, `deploy/mdo.sh` (techo 420 s) |
| 5 | **forense: recuperar + reparar + re-auditar** | `mddoctor todo --apply` (**NATIVO**, crate `megadaemon-forense`) + `mddoctor selftest` |
| 6 | canales otra vez (túnel + daemon + URL) | `deploy/recover_channels.sh` (techo 240 s) |
| 7 | **Google Drive**: medir y, si está revocada, renovar | `md-drive-oauth` (NATIVO, crate `crates/drive-oauth`) |
| 8 | **GitHub**: medir el token y plantarlo si vale | `api.github.com/user` |
| 9 | veredicto (0 OK · 1 avisos · 2 críticos) | — |

Códigos de salida: **0** todo verde · **1** avisos · **2** críticos ·
**3** uso incorrecto.

**Por qué recuperar (3) ANTES de instalar (4).** MEASURED (2026-12-01): con el
orden viejo el instalador preguntaba por `/health` a un daemon que todavía
no estaba vivo, así que el health-check fallaba por el motivo equivocado y el
rescate no arreglaba el nudo real (el túnel muerto). Recuperando primero, el
daemon ya responde cuando el instalador pregunta. Los canales se repiten en
la fase 6, ya con lo nuevo instalado.

**Por qué la salida sale EN VIVO.** MEASURED (2026-12-01, móvil del jefe): el
rescate "se quedaba pillado" en la fase de instalación. La causa era del
propio script: la salida se **bufferizaba** hasta que el paso acababa, así
que un paso de minutos (14 MB que descomprimir e instalar en un móvil
saturado, `load1=58`) dejaba el terminal mudo. Ahora cada paso vuelca su
salida en vivo, con un **latido** (`...sigue (15s)`) cada 15 s y un **techo**
que corta lo que se cuelga en vez de dejar el rescate colgado para siempre.


---

## 2. The 8 MEASURED defects of the mobile

### 2.1 The daemon hangs every 10 minutes (does not crash)

`megadaemon.log`: **146 reinicios en 49 h** (2026-11-29 11:52 → 2026-12-01 02:13).
Intervalo mediano: **620 s** (mínimo 608 s, máximo 621 s — una reloj, no un azar).
Reparto: **68** por *"daemon VIVO pero NO RESPONDE"* (3 sondas `/health` fallidas
y el supervisor lo mata) y el resto por *"megadaemon no está corriendo: relanzando"*.

⇒ El proceso **vive pero deja de responder**: un cuelgue (o un mutex envenenado
por un panic), no un crash. Por eso ningún reinicio lo arregla.

### 2.2 El guard de carga impide recuperar el túnel

`state/tunnel-watchdog.log`:

```
tunel MUERTO (HTTP 0) en https://publisher-applying-attitude-wonder.trycloudflare.com - load1=58
  movil SATURADO (load1=58 >= 8): no relanzo
```

`deploy/tunnel-watchdog.sh:24` → `MAX_LOAD="${MAX_LOAD:-8}"`. Con `load1=58`
el watchdog **jamás** relanza el túnel. El guard estaba pensado para no matar
el móvil de trabajo; aquí lo convierte en una caída permanente.

### 2.3 El watchdog busca `cloudflared` donde no está

`deploy/tunnel-watchdog.sh:65` → `CF="${CF:-/data/data/com.termux/files/usr/bin/cloudflared}"`.
En este móvil el binario está en **`/data/adb/megadaemon/cloudflared`** (29.138.256 B,
extraído del 7z). `deploy/98-cloudflared.sh:44-62` sí tiene una lista de
candidatos (y por eso el proceso arranca), pero **el watchdog no**.

⇒ **Éste es el nudo**: con Termux averiado el watchdog no puede relanzar nada.
Por eso "el Termux roto" y "el móvil caído" son el mismo problema.

### 2.4 The tunnel had been dead for days

`tunnel.log`: **2.194** veces `dial tcp 127.0.0.1:9090: connect: connection refused`
— el origen del túnel (el cockpit) no contestaba. Una URL de quick-tunnel es
efímera: un túnel que no se relanza se queda apuntando a un origen muerto.

### 2.5 `state/tunnel.url` no es un túnel

```
$ cat state/tunnel.url
https://api.trycloudflare.com
```

Es **la API de Cloudflare**, no un túnel. Y el watchdog la daba por **VIVA**
(`tunel vivo (HTTP 403) https://publisher-applying-attitude-wonder.trycloudflare.com`):
un 403 de Cloudflare no es "el túnel vivo", es "no hay túnel". El filtro existe
en `crate::salud::leer_tunel` pero no en el watchdog.

La URL real sí estaba en `/data/adb/megadaemon/tunnel.url`
(`https://computer-trivia-cnet-null.trycloudflare.com`).

### 2.6 Google Drive credential is REVOKED

`state/gdrive_credentials.json` (386 B, pretty-printed) tiene `client_id`
(72), `client_secret` (35) y `refresh_token` (127). Pero contra
`oauth2.googleapis.com/token`:

```
HTTP 400  {"error":"invalid_grant","error_description":"Token has been expired or revoked."}
```

y en el log, en los **cuatro** sitios que publican:

```
presencia: no se pudo publicar: ... invalid_grant (credencial sin renovar; reintento en 60 s, intento 1)
telemetria: no se pudo publicar: ...
diagnostico: no se pudo publicar: ...
telemetria: conexion no publicada: ...
```

El cliente OAuth del proyecto es de tipo **WEB** ⇒ el flujo de *device code*
responde `invalid_client` ("Invalid client type.", MEASURED el 2026-11-30): la
renovación es **manual** (el jefe approves en el navegador y pega el código).

### 2.7 `.gh_token` no es un token

```
$ wc -c /data/adb/megadaemon/.gh_token   →  12
```

12 bytes no son un PAT de GitHub (`ghp_`+36 = 40, `github_pat_`+82 = 93). Es un
marcador. Consecuencia medida: `instalacion.json` → paso `canal_repo`:
**"sin token o fallo"**. El canal (`state/channel.json`) nunca se publica ⇒ la
flota no ve el móvil.

### 2.8 The installation was left half done and the verifications lied

`state/instalacion.json`: `release: "local"`, `bundle_bytes: 0`,
**6/8 verificaciones OK, resultado "ko"**. Fallan `health_check` ("el túnel no
responde"), `canal_repo` ("sin token o fallo"), `verif_url` ("sin tunnel.url")
y `verif_base` ("falta board.sqlite" — aunque `board.sqlite` **sí** existe:
la comprobación mira otra ruta).

Peor: el verificador dice `drive_creds: true` y `gh_token: true` cuando ambas
credenciales están **revocadas y son un marcador**. **Comprobar presencia no
es comprobar validez** — de ahí que este script pregunte a la API real.

Además, `state/auto_update.log` termina en `instalado d71bb5e` pero
`reinicios.log` muestra tres sha16 posteriores (`3e16acae`, `87bb5086`,
`9006dcf3`): el auto-update **no** es quien cambió el binario la última vez.

### 2.9 The coroner was looking in the wrong route (false negatives)

MEASURED (2026-12-01, móvil del jefe, con `mddoctor` en el móvil): el forense
resolvía sus rutas por defecto a sitios donde el daemon **no está**:

| lo que buscaba | lo que buscaba de verdad | lo que hay |
|---|---|---|
| prefijo | `/data/local/tmp/megadaemon` (legacy: Android lo borra al reiniciar) | `/data/adb/megadaemon` |
| estado | `/data/user/0/com.agy/files/state` (le falta el componente `megadaemon/`) | `/data/adb/megadaemon/state` |

Consecuencia medida en el móvil, con el móvil **sano**: "no hay binario en
`/data/local/tmp/megadaemon/megadaemon-core`", "sin canal", "sin tunnel.url",
"forense-estado: 0 ficheros" y "el directorio de estado no existe: el daemon
nunca arrancó aquí" — **todo falso**, y con el `repair --apply` además de
matar el daemon que estaba sano.

Corregido en los dos forenses (el de C, que es el que va al móvil, y el
crate Rust): la env var manda; si no, se resuelve el primer sitio que
**existe** (`/data/adb/megadaemon` → `/data/local/tmp/megadaemon` →
`<prefijo>/state` → `/data/user/0/com.agy/files/megadaemon/state`).

### 2.10 `repair --apply` mataba un daemon sano

MEASURED (2026-12-01, móvil del jefe): `mddoctor repair --apply` terminó el
daemon **aunque el doctor dijera "daemon: vivo" y `/health` 200**. Eso no es
reparar, es reiniciar: en un móvil saturado (load1=28, 51 °C) tira el stack
abajo un momento, y el daemon que vuelve puede ser el cuelgado otra vez.

Ahora sólo se toca el daemon si está **roto**: binario que no existe o no es
ejecutable, o daemon que **no responde** a `/health` (que es el defecto
medido de 2.1: 68 veces en 49 h). Si responde, se dice y no se toca.

---

## 3. What WAS good (so as not to throw away the entire phone)

Del diagnóstico que el propio daemon publicó (`state/diagnostico/samsung-1796087630.md`):

* **1 supervisor canónico, 1 keeper, 1 watchdog, 1 cloudflared** — sin
  duplicados (la corrección de PID/cerrojos ya está desplegada).
* Los ficheros de `service.d` **coinciden** con los del repo (`ok: true` en
  el stack) ⇒ el stack instalado es el bueno.
* `build: cadbc92` ⇒ el daemon es el último commit.
* `/health` responde con el cockpit vivo (`megadaemon.state`:
  `2026-12-01 02:03:30 OK: cockpit vivo en http://localhost:9090/`).
* La API key está materializada (`key_fp=e1350cddddc210e2`).

Y el contexto físico: `com.agy` 151 MB + `llama-server` 99 MB, `load1` hasta
**58**, batería al **21 %** descargando, clase `thermal`, temp. del sistema
**73 °C**. El móvil estaba caliente y sin batería: el bucle de reinicios de
10 min no es ajeno a eso.

---

## 4. What the script does with each defect

| defecto | lo que hace el script |
|---|---|
| 2.1 cuelgue de 10 min | sube el tope de RSS (`MEGADAEMON_DAEMON_RSS_MAX_KB=393216`) y el forense re-audita; el cuelgue de fondo queda mitigado por el AutoUpdate |
| 2.2 guard de carga | `MAX_LOAD=64` en `megadaemon.env` (lo sourcea el watchdog: `tunnel-watchdog.sh:55-57`) |
| 2.3 CF en la ruta de Termux | `CF=<ruta real>` en `megadaemon.env` |
| 2.4/2.5 túnel muerto / URL bogus | vacía el `tunnel.url` bogus y `deploy/recover_channels.sh` vuelve a levantar túnel y daemon |
| 2.6 Drive revocado | lo detecta contra la API real y llama a `md-drive-oauth` (**verifica el token nuevo contra la API de Drive ANTES de escribir**) |
| 2.7 `.gh_token` de 12 B | lo valida contra `api.github.com/user` y sólo lo planta (0600) si responde 200 |
| 2.8 verificaciones que mienten | el veredicto del script se basa en **preguntar a la API**, no en mirar si el fichero existe |

`megadaemon.env` es el fichero que sourcean **todos** los scripts del stack
(`99-megadaemon.sh`, `98-cloudflared.sh`, `tunnel-watchdog.sh`), así que es el
sitio correcto para estos ajustes.

---

## 5. What the boss has to do (2 gestures, no more)

1. **Drive**: el binario `md-drive-oauth` imprime **una** URL de autorización de
   Google; se approve en el navegador y se pega el `code`. El fichero bueno
   **no** se toca hasta que el token nuevo responde contra la API de Drive
   (lección del banco `crates/drive-oauth/tests/banco.rs`).
2. **GitHub**: un PAT con permiso de escritura en el repo
   (`contents: write` sobre `boolforge/megadaemon`). Se pega cuando lo pida;
   el script lo verifica contra la API antes de plantarlo.

---

## 6. Verificación

* Banco: `bash tools/test-md-rescate.sh` — 12 escenarios con un móvil y un
  `curl` falsos (sin red): entorno reparado, `tunnel.url` bogus vaciado,
  `--solo-auditar` no escribe, token inválido **no** se planta, token válido se
  planta con 0600, credencial revocada detectada **sin destruir el fichero**,
  ningún secreto en la salida, idempotencia, escalada a root sin bucle,
  **orden de fases (recuperar antes de instalar)** y **salida en vivo + techo
  contra un paso colgado**.
* El forense (`mddoctor todo --apply`) es el que audita, repara y **vuelve a
  auditar**: el informe final es el estado de DESPUÉS, no el de ANTES.
* Gates: `tools/check-sintaxis.sh`, `tools/check-nativo.sh` y los gates en
  RUST: `md-gates python`, `md-gates modulos`, `md-gates lang`.

---

## 7. What was found along the way (and fixed)

Al construir el comando de rescate salieron **dos bugs que lo habrían hecho
inútil**, ambos del lado del forense:

1. **`mddoctor todo --apply` no reparaba NADA** en el binario que va al
   móvil (el de C, `tools/mddoctor.c`): la rama `todo` leía `--apply` pero
   no lo usaba (sólo `repair`, `reconectar` y `recover` lo honraban).  El
   comando de rescate se apoyaba justo ahí ⇒ arreglado en `51e266f` y fijado
   con un test hermético en el banco (`tools/test-mddoctor.sh`).

2. **El crate forense nativo (`crates/forense`) no compilaba** (11 errores)
   y **nadie lo notaba**: el CI nunca lo compilaba (sólo la versión en C).
   Tenía además un bug grave: el SHA-256 de los ficheros pasaba por un
   `from_utf8_lossy` ⇒ **el hash de un ELF nunca cuadraba con
   `sha256sum`** ⇒ el forense declararía "el binario en servicio NO es el
   nuevo" siempre.  Arreglado (`523d027`), con su job de CI propio
   (`forense`) para que no vuelva a pudrirse en silencio.

Y dos bugs del propio comando, cazados por el banco y la prueba end-to-end:

3. `--solo-auditar` **sí plantaba** el token de GitHub ⇒ ahora no escribe
   nada (ni token, ni publicación).
4. La escalada a root podía meterse en **bucle** si `su` no daba root.

## 8. What it does NOT do (and why)

* **No reinicia el móvil.** Todo es en caliente: por eso `phone-recover.sh`
  evita relanzar el daemon si `/health` ya responde.
* **No arregla el cuelgue de 10 min del daemon.** Eso es un defecto del binario
  (hilo que no responde), no del entorno; el forense lo detecta y lo reporta,
  y el trabajo de fondo (Fase 2 del plan del MITM) lo tiene que cerrar en Rust.
* **No inventa credenciales.** Si Drive o GitHub no se pueden renovar, lo dice
  con un código 2 claro en vez de fingir que todo está bien.

---

## 9. What was added later (chief request, 2026-12-01)

> *"antigravity tiene un entorno y está instalado megadaemon. Hay que hacer
> que el entorno de Antigravity y cualquier otro tengan presente y puedan
> usarlo aún estando fuera mediante algún tipo de shimming… busca varias
> formas muy cabezonas de arreglarlo, que al darle lo intente a saco de mil
> formas de recuperar el sistema y darme stdout la ostia de logs e
> información del sistema… y lo del puto token de Google arreglarlo,
> refrescarnos o lo que sea necesario y que se guarde bien y lo sepan los
> nodos. Pero que sea fácil, muy fácil, se integre automáticamente en
> MegaDaemon."*

### 9.1 El shim: el stack presente en CUALQUIER entorno

MEASURED: el stack vive en `/data/adb/megadaemon` (Magisk, root) y **ese
directorio no está en el PATH de ningún entorno de app**: ni en el de
Antigravity (`/data/user/0/com.agy/files/runtime/bin`), ni en el de Termux,
ni en el de ninguna otra. "Tener Antigravity" y "tener el móvil" eran, de
hecho, cosas distintas.

El **shim** (`megadaemon`, un script POSIX minúsculo) se instala en el PATH
de todos los entornos que encuentra y, al ejecutarse:

1. si el prefijo real es legible → ejecuta el binario de verdad;
2. si no (sandbox de app sin root) → sube con `su` y ejecuta de verdad;
3. si tampoco → habla con el **túnel** (`curl`) ⇒ sirve **desde fuera**.

Además se enlazan en esos mismos directorios los binarios reales
(`mddoctor`, `channel-publish`, `megadaemon-core`).

### 9.2 "Sack": 30 strategies and the system dump

La fase 10 del comando prueba **30 estrategias** de recuperación (prefijo,
estado, binario, daemon vivo, `/health`, RSS, puerto, cloudflared, URL del
túnel, watchdog, keeper, supervisor, carga, memoria, disco, temperatura,
batería, SELinux, reloj, DNS, locks, credencial de Drive, token de GitHub,
canal, registro del nodo, shim, forense, auditoría, raíz, procesos en D…) y
cada una **dicta lo que ha hecho y por qué**: *hecho / ya estaba / no
aplicaba / falló*.

Y al final, el **volcado**: identidad, carga, memoria, CPU, procesos, discos,
montajes, red, temperatura, batería, el entorno (sin secretos), el estado
JSON, **los logs del stack** (daemon, túnel, watchdog, keeper, reinicios,
auto-update), **`logcat`** (el log del sistema), **`dmesg`**, los SHA-256 de
los binarios y los servicios de Magisk. Todo a stdout (que es lo que pide el
jefe) y también a un fichero.

### 9.3 El token de Google: refrescado, guardado y publicado

* **Refrescado**: se pregunta a `oauth2.googleapis.com/token` de verdad.
* **Guardado bien**: MEASURED, la respuesta de Google traía un `refresh_token`
  **nuevo** y el script lo **tiraba**. Si Google rota ese token, el fichero
  se quedaba con uno muerto y el siguiente refresco volvía a fallar. Ahora
  se guarda **atómicamente** (fichero nuevo + `mv`, `0600`, copia `.bak`).
* **Que lo sepan los nodos**: el **estado** de las credenciales (nunca el
  secreto: `ok` + `sha16`) va al **canal**, que es lo que se publica en
  `state/channel.json` y lee la flota. Antes el canal sólo hablaba de URLs:
  la flota no tenía forma de saber que un móvil tenía la credencial de Drive
  revocada.

### 9.4 Que se integre solo

`deploy/96-megadaemon-cuidado.sh` (Magisk `service.d`, arranca con el móvil)
deja el shim en todos los entornos, refresca la credencial de Drive (y
guarda el token si Google lo rota) y publica el estado de las credenciales.
El comando de rescate lo instala en `service.d` y lo ejecuta de inmediato, sin
esperar al siguiente reinicio.

### 9.5 All this, also from the browser

> *"Que todo esto se pueda hacer por web ui… poder configurar por web el
> Google Drive, el GitHub etc."* (jefe, 2026-12-01)

La Web UI (`web/cockpit_v2.html`) tiene una pestaña **Móvil** con las tres
cosas que antes exigían un terminal:

| Qué | Ruta | Notas |
|-----|------|-------|
| El rescate | `GET/POST /api/rescate` | Lanza el portón y enseña su salida **en vivo**. |
| El mantenimiento | `GET/POST /api/mantenimiento` | Las 10 acciones del plano de control. |
| Las credenciales | `GET/POST /api/credenciales` | Estado, autorización de Drive (PKCE) y PAT de GitHub. |

**MEASURED (2026-12-01), el bug que lo impedía**: esas cinco rutas
(`/api/reparar`, `/api/autorreparar`, `/api/mantenimiento`,
`/api/credenciales`, `/api/rescate`) estaban **sólo en el router GET** del
cockpit. Un `POST` caía en el `404` final ⇒ el plano de control era
inusable desde el navegador. El MCP sí funcionaba (llama a las funciones de
Rust), por eso el fallo no se veía en ningún banco: **la Web UI estaba
rota**. Ahora los dos routers llaman al mismo manejador
(`cockpit_server::control_movil`).

**El portón se queda en el prefijo**: el rescate se dejaba en `$HOME`
(temporal en Android) y en `/data/local/tmp` (que Android borra al
reiniciar), así que la Web UI no encontraba nada que lanzar. Ahora
`md-rescate.sh` se copia a `<prefijo>/md-rescate.sh`, que sí sobrevive al
reinicio ⇒ el comando que se pegó una vez se puede lanzar desde el
navegador, para siempre.

**El secreto no sale nunca**: de las credenciales sólo se ve su `sha16` y
un estado (`ok` / `revocada` / `no_sirve`). Los tokens se **verifican
contra la API real antes de plantarse**: si no valen, no se escribe nada y
el fichero bueno se conserva intacto.

### 9.6 The Web UI stops being chaos

MEASURED (2026-12-01) sobre `web/cockpit_v2.html`:

* La barra inferior tenía **19 pestañas y una DUPLICADA** ("Antigravity",
  dos botones con el mismo `id` y el mismo `data-view`): en un móvil de 6"
  eran veinte destinos sin jerarquía. Ahora hay **5 secciones** (Estado,
  Enjambre, Agente, Móvil, Tools) y las vistas de la sección salen en una
  **sub-navegación** debajo de la cabecera.
* El HTML estaba **roto**: un `<div class="card">` sin cerrar y un
  `</section>` de más en la vista de Nodos.
* La command palette listaba **10 vistas de 19** y ninguna acción del plano
  de control. Ahora las vistas se **generan** de las secciones (no pueden
  quedarse viejas) y hay acciones para el rescate, Drive, GitHub y el
  mantenimiento.
* El Resumen dice **qué está roto y cómo se arregla** (no sólo números), y
  la barra lleva un contador de pendientes.
