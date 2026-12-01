# Operaciones desde la Web UI — Drive, GitHub, canal y salud del móvil

> **Estado**: implementado (2026-12-01).  Backend: `rust-core/src/ops.rs`.
> Rutas v2: `rust-core/src/webui.rs`.  UI: `web/cockpit_v2.html` (vista
> «Operaciones») y `web/webui_v2.css` (cajón «Más»).

---

## 1. Por qué existe (lo que fallaba, medido)

El móvil del jefe quedó **medio arreglado** después del rescate del 2026-12-01:

| Síntoma | MEDIDO | Causa |
|---|---|---|
| El daemon no publica telemetría | `oauth2 devolvió 400: invalid_grant — Token has been expired or revoked` | el `refresh_token` de Drive está **revocado** |
| El canal no llega al repo | `el canal NO se pudo publicar en el repo` · `.gh_token` de **12 B** | no hay un token de GitHub válido en el móvil |
| Renovar el Drive exigía un terminal root | `su -c "sh tools/renovar-drive.sh"` + pegar el código de Google | la renovación sólo existía como **script de shell** |
| Plantar el token de GitHub, otro terminal root | `printf '%s' "$TOKEN" > .gh_token` (0600, a mano) | el daemon **no sabía** escribirlo |

Y el plano de control del móvil ya existía en el daemon (`/api/mantenimiento`
con `actualizar`, `reparar`, `restaurar`, `recuperar`…) pero **la Web UI no
lo consumía**: `grep -c "mantenimiento" web/cockpit_v2.html` → **0**.

⇒ Todo eso se hace ahora desde el navegador, contra la **misma** lógica del
daemon (no hay una segunda implementación).

---

## 2. Rutas nuevas (`/api/v2/ops*`)

Autenticación: `X-API-Key` (obligatoria fuera de loopback) **y**
`X-Seere-Auth-Token` para las escrituras.  La tabla autoritativa es
`webui::api_v2_routes()`.

| Método | Ruta | Cuerpo | Qué hace |
|---|---|---|---|
| `GET` | `/api/v2/ops` | — | Estado de Drive, GitHub, canal, stack y autorreparación. No toca nada. |
| `POST` | `/api/v2/ops/drive/autorizar` | `{"redirect_uri"?}` | URL de autorización de Google con el `client_id` **real** de la credencial + los `redirect_uri` candidatos. |
| `POST` | `/api/v2/ops/drive/renovar` | `{"code","redirect_uri"?}` | Canjea el código por un token nuevo, lo **verifica** contra la API de Drive y sólo entonces lo guarda (0600, atómico). |
| `GET` | `/api/v2/ops/github` | — | Rutas candidatas del token, bytes, huella sha16 y si vale (`GET /user`). **Nunca** devuelve el token. |
| `POST` | `/api/v2/ops/github/token` | `{"token"}` | Valida el token (`GET /user`) y, si sirve, lo guarda en `<prefijo>/.gh_token` **y** `<state_dir>/.gh_token` (0600) — las dos rutas que lee `deploy/tunnel-watchdog.sh`. |
| `POST` | `/api/v2/ops/canal` | `{"confirmar":true}` | Publica el canal: paste público + `state/channel.json` en el repo. |

Las mismas acciones existen en el plano de control (`/api/mantenimiento`):
`accion=drive_autorizar | drive_renovar | github_token | canal_publicar`.

### Reglas (no negociables)

1. **Verificar antes de escribir.**  El token nuevo de Drive se comprueba
   contra `GET /drive/v3/about` y el de GitHub contra `GET /user` **antes**
   de tocar el fichero.  Si no sirven, **la credencial anterior queda
   intacta** (`credencial_intacta: true` en la respuesta).
2. **El secreto no sale.**  Sólo la huella sha16 y el `login` de GitHub.
3. **Publicar fuera exige `confirmar=true`** (`docs/API_V2.md` §5.16).
4. **Todo lo que se escribe va atómico y 0600** (`stack::escribir_atomico_bytes`).

---

## 3. El flujo en la Web UI

### 3.1 Renovar Google Drive

1. Pestaña **Operaciones** → «Renovar token…».
2. El daemon devuelve la URL de autorización (con el `client_id` de la
   credencial guardada) y la lista de `redirect_uri` candidatos:
   `http://localhost`, `http://localhost:8080`, `http://localhost:3000`,
   `http://127.0.0.1:8765`, `http://127.0.0.1`.
3. Se abre la URL, se aprueba el acceso y Google redirige a un `localhost`
   que no existe (es normal).  Se copia **la URL completa** de la barra de
   direcciones.
4. Se pega en el campo y se canjea.  El daemon deduce el `redirect_uri` de
   la URL pegada (Google exige que coincidan, puerto incluido) y deduce el
   `code` aunque se pegue el código pelado.
5. Si Google responde `redirect_uri_mismatch`, la respuesta lo dice y
   ofrece el siguiente candidato.

### 3.2 Plantar el token de GitHub

1. Pestaña **Operaciones** → campo «Token nuevo».
2. «Validar y guardar» ⇒ `GET /user` con ese token; si vale, se escribe en
   `<prefijo>/.gh_token` con permisos 0600 y el panel repinta el estado
   (cuenta, scopes, huella).

### 3.3 Publicar el canal

Botón «Publicar canal…» (pide confirmación).  Devuelve por separado el
resultado del **paste** y del **repo** (si falta el token de GitHub, lo dice:
`no_github_token`).

### 3.4 Salud del móvil

En la misma vista: «Reparar ahora…» (el motor de autorreparación que usa el
watchdog), «Reconciliar stack», «Publicar diagnóstico en Drive» y «Reiniciar
instancia».

---

## 4. La navegación de la UI (qué se arregló)

| Antes | Ahora |
|---|---|
| 19 pestañas en un scroll horizontal de 1.482 px (en un móvil de 6" se veían cuatro y media) | 5 pestañas: **Resumen · Nodos · Agente · Operaciones · Más** |
| `tab-antigravity` **duplicado** (mismo `id`, HTML inválido) | una sola entrada de Antigravity, en el cajón |
| «Sistema», «Config» y «Tools» sin pestaña (sólo por URL) | dentro del cajón «Más», agrupadas |
| Sin forma de saber en qué vista estás si no era una de las 19 | el cajón marca «Más» como activo |

El cajón lista **todas** las vistas (20): ninguna se pierde.

---

## 5. Cómo se verifica

```bash
# 1) estático (0,2 s, sin navegador) — también corre en el CI (job "sintaxis")
python3 tools/check-ui.py

# 2) coherencia UI↔API en Rust (las 6 rutas + los helpers de ops.rs)
cd rust-core && cargo test --test ops_api_coherencia

# 3) con navegador real (Chromium headless) contra el daemon local
MEGADAEMON_STATE_DIR=/tmp/mdstate ./target/release/megadaemon-core cockpit 3999 &
mkdir -p /tmp/mdstate/web && cp web/cockpit_v2.html web/webui_v2.css /tmp/mdstate/web/
python3 tools/validar-ui.py --state-dir /tmp/mdstate --out /tmp/ui-shots
```

`rust-core/tests/ops_api_coherencia.rs` vive en `tests/` y **no** en
`src/webui.rs` a propósito: MEDIDO (2026-12-01) `cargo test --lib` de este
crate pide más de 3 GiB de RAM y muere con SIGKILL (OOM killer) en un
contenedor de 3 GiB; un test de integración enlaza la rlib ya compilada y
consume una fracción.  El CI (con RAM de sobra) corre los dos.

`tools/check-ui.py` comprueba: ids duplicados, `data-goto` que apuntan a
vistas inexistentes, vistas inalcanzables, pestañas repetidas y botones que
el JS engancha pero que no existen en el HTML.

`tools/validar-ui.py` comprueba además: **0 errores de JavaScript**, que la
vista de Operaciones se pinta con los datos del daemon y que el cajón «Más»
lista el resto de vistas (con capturas de móvil y escritorio).
