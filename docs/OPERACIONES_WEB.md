# Operations from the Web UI — credentials, rescue, maintenance and health


> **What this is:** The operations from the Web UI: the credentials, the rescue and the maintenance, with the control-plane routes and how it is verified.
> **Who should read it:** anyone who exposes the daemon to a network, or who handles a credential.
> **Measured vs claimed:** MEASURED: every figure it carries was measured on the device or in the sandbox when it was written. It was not re-measured afterwards.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Estado**: implementado (2026-12-01).  Backend: `rust-core/src/credenciales.rs`
> (credenciales), `rust-core/src/rescate.rs` (rescate) y
> `rust-core/src/maintenance.rs` (las 10 acciones).  Router:
> `rust-core/src/cockpit_server.rs`.  UI: `web/cockpit_v2.html` (vista
> **Móvil**) y `web/webui_v2.css`.

---

## 1. Why it exists (what was wrong, measured)

El móvil del jefe quedó **medio arreglado** después del rescate del 2026-12-01:

| Síntoma | MEASURED | Causa |
|---|---|---|
| El daemon no publica telemetría | `oauth2 devolvió 400: invalid_grant — Token has been expired or revoked` | el `refresh_token` de Drive está **revocado** |
| El canal no llega al repo | `el canal NO se pudo publicar en el repo` · `.gh_token` de **12 B** | no hay un token de GitHub válido en el móvil |
| Renovar el Drive exigía un terminal root | `md-drive-oauth autorizar` + pegar el código de Google | la renovación sólo existía como **script de shell** (hoy: binario nativo `crates/drive-oauth`) |
| Plantar el token de GitHub, otro terminal root | `printf '%s' "$TOKEN" > .gh_token` (0600, a mano) | el daemon **no sabía** escribirlo |

Y el plano de control del móvil ya existía en el daemon (`/api/mantenimiento`
con `actualizar`, `reparar`, `restaurar`, `recuperar`…) pero **la Web UI no
lo consumía**: `grep -c "mantenimiento" web/cockpit_v2.html` → **0**.  Peor:
esas rutas estaban **sólo en el router GET** ⇒ un POST caía en el 404 final
⇒ el plano de control era inusable desde el navegador (el MCP sí funcionaba,
así que el fallo no se veía en ningún banco).

⇒ Todo eso se hace ahora desde el navegador, contra la **misma** lógica del
daemon (no hay una segunda implementación).

---

## 2. Control plane routes

Autenticación: `X-API-Key` (obligatoria fuera de loopback) **y**
`X-Seere-Auth-Token` para las escrituras.

| Método | Ruta | Qué hace |
|---|---|---|
| `GET` | `/api/credenciales` | estado **barato** de las dos credenciales (no pregunta a Google ni a GitHub: el móvil va con load1=21) |
| `POST` | `/api/credenciales` `accion=drive_autorizar` | devuelve la URL de autorización de Google (PKCE) |
| `POST` | `/api/credenciales` `accion=drive_codigo` | canjea el código pegado, **verifica** el token y lo guarda |
| `POST` | `/api/credenciales` `accion=github` | valida un PAT contra `api.github.com/user` y lo planta (0600) |
| `POST` | `/api/credenciales` `accion=verificar` | comprueba las DOS credenciales contra las APIs de verdad |
| `POST` | `/api/mantenimiento` | las 10 acciones del plano de control (`accion=…`) |
| `GET`/`POST` | `/api/rescate` | estado de la última pasada / lanza el portón y lee su salida en vivo |

### Reglas (no negociables)

1. **Verificar antes de escribir.**  El token nuevo de Drive se comprueba
   contra `GET /drive/v3/about` y el de GitHub contra `GET /user` **antes**
   de tocar el fichero.  Si no sirven, **el fichero bueno se conserva
   intacto** (además se deja un `.bak`).
2. **El secreto no sale.**  Sólo la huella `sha16` y el `login` de GitHub.
3. **Escritura atómica y 0600** (fichero nuevo + `rename`).
4. **El estado es barato**: pintar la vista no llama a las APIs externas; la
   comprobación real es una **acción** aparte.

---

## 3. The flow in the Web UI (“Mobile” view)

### 3.1 Renovar Google Drive

1. Pestaña **Móvil** → «1 · Obtener URL de autorización».
2. Elige el `redirect_uri` en el desplegable.  MEASURED (2026-12-01): Google
   exige que coincida **exactamente** con uno autorizado en la consola de
   Google Cloud (puerto incluido) ⇒ si no coincide, Google responde
   `redirect_uri_mismatch`.  Los candidatos son `http://localhost`,
   `http://localhost:8080`, `http://localhost:3000`, `http://127.0.0.1:8765`
   y `http://127.0.0.1`.  Al cambiarlo, **se rehace la URL** (el
   `redirect_uri` va dentro de la petición de autorización).
3. Abre la URL, aprueba el acceso y **copia la URL completa** de la barra de
   direcciones.
4. Pégala en el campo y pulsa «2 · Canjear código y guardar».

Tres detalles que el canje resuelve (MEASURED 2026-12-01, con el banco de
integración):

* El código pegado va **codificado** en la URL (`%2F`): se **decodifica**
  antes de canjearlo (si no, `invalid_grant` con un código bueno).
* El `redirect_uri` **se deduce de la URL pegada** (es el que Google usó de
  verdad) y se prueban las **variantes con y sin barra final** (Google
  redirige a `http://localhost:8080/?code=…` aunque lo autorizado sea
  `http://localhost:8080`).
* El canje **manda el `redirect_uri`**: es obligatorio cuando se incluyó en
  la petición de autorización (RFC 6749 §4.1.3) y para un cliente WEB de
  Google tiene que coincidir exactamente.

### 3.2 Plantar el token de GitHub

1. Pestaña **Móvil** → campo «Token personal (PAT)».
2. «Verificar y guardar» ⇒ `GET /user` con ese token; si vale, se escribe en
   `<state_dir>/.gh_token` con permisos 0600 y la UI repinta el estado
   (cuenta y `sha16`).

Es la ruta que lee `deploy/tunnel-watchdog.sh` (`$STATE_DIR/.gh_token`) ⇒ con
el token plantado, el watchdog publica el canal solo.

### 3.3 Rescate y mantenimiento

En la misma vista: «Lanzar rescate…» (el portón, con la salida en vivo) y
las 10 acciones del plano de control.

---

## 4. La navegación de la UI

| Antes | Ahora |
|---|---|
| 19 pestañas en un scroll horizontal (en un móvil de 6" se veían cuatro y media) | **5 secciones** abajo (Estado · Enjambre · Agente · Móvil · Tools) y las vistas de la sección en una sub-navegación |
| `tab-antigravity` **duplicado** (mismo `id`, HTML inválido) | una sola entrada de Antigravity |
| «Sistema», «Config» y «Tools» sin pestaña (sólo por URL) | dentro de la sub-navegación de su sección |
| El HTML de la vista de Nodos mal anidado (`</div>` de menos y `</section>` de más) ⇒ la tarjeta «Pares registrados» se pintaba **fuera** de la vista | arreglado (y ahora lo comprueba `tools/check-ui.py`) |

El cajón/command palette lista **todas** las vistas (20): ninguna se pierde.

---

## 5. Cómo se verifica

```bash
# 1) estático (0,2 s, sin navegador) — también corre en el CI (job "sintaxis")
python3 tools/check-ui.py

# 2) con navegador real (Chromium headless) contra el daemon local
MEGADAEMON_STATE_DIR=/tmp/mdstate ./target/release/megadaemon-core cockpit 3999 &
mkdir -p /tmp/mdstate/web && cp web/cockpit_v2.html web/webui_v2.css /tmp/mdstate/web/
python3 tools/validar-ui.py --state-dir /tmp/mdstate --out /tmp/ui-shots
```

`tools/check-ui.py` comprueba: ids duplicados, `data-goto` que apuntan a
vistas inexistentes, vistas inalcanzables, repeticiones en la barra o en la
sub-navegación, botones que el JS engancha pero que no existen en el HTML y
**el anidamiento del HTML** (la clase de bug que pintaba una tarjeta fuera
de su vista).

`tools/validar-ui.py` comprueba además: **0 errores de JavaScript**, que la
vista Móvil se pinta con los datos del daemon, que el selector de
`redirect_uri` ofrece candidatos y que toda vista sigue siendo alcanzable
(con capturas de móvil y escritorio).
