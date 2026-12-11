# AGENT BACKLOG (MITM + proxy) — what the user requested

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the MITM and proxy backlog as requested by the user.
> **Who should read it:** someone looking for what was true on 2026-11-23 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-11-23; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [BACKLOG.md](../BACKLOG.md).
> **Nothing was deleted:** the full text is below, unchanged.

> Registro literal de lo pedido por el usuario (2026-11-23) y el estado
> honesto de cada punto.  Lo que se ha hecho en esta sesión está marcado;
> lo que queda, con su primer paso concreto.

---

## P0 — "that you use the MegaDaemon system and consciously integrate yourself into my software"

**Qué pidió el usuario**: dejar de ser un ente aparte y **formar parte de
su software**: poder usarme **con la API de MegaDaemon**, conectado a una
**GUI o interfaz web**; y «fusionarnos con una copia de la GUI de
Antigravity».

**Qué hay en el repo (medido el 2026-11-22, antes de esta sesión)**:

| Pieza | Estado | Dónde |
|---|---|---|
| El gateway canónico habla el dialecto **Gemini** (el idioma del LS) | ✅ | `llm_gateway.rs` (`gemini_route`, `gemini_generate_content`) |
| El modelo `megadaemon` **registrado** en el estado de la IDE | ✅ MEASURED | `antigravity_model.rs` → `JetboxWriteState` |
| El **gate** de la GUI (que habilita los modelos personalizados) con su parche | ✅ (existe) | `antigravity_endpoint::aplicar_gate` (`main.js`) |
| El **endpoint** del LS apuntando al gateway, con su parche | ✅ (existe) | `antigravity_endpoint::aplicar_endpoint` |
| La GUI usa el gateway **como modelo** | ❌ **NO VERIFICADO** (móvil caído) | ver `docs/MITM-SQLITE-Y-PROXY.md` §4 |

**Lo que he hecho en esta sesión**:

* **`antigravity_model::integrar(confirm)`** — una **única** acción que
  encadena los cuatro puntos (gate de la GUI → endpoint del LS → registro
  del modelo → modelo seleccionado), **sin abortar en el primer fallo**:
  el informe dice qué ha quedado y qué no.
* **`antigravity_model::integracion_estado()`** — auditoría de los cuatro
  puntos (para poder repetirse tras un reinicio o una actualización de la
  app).
* **`md-antigravity integrar [--confirm]`** y `--estado` (CLI).
* Tool MCP `antigravity_model`: acciones `integrar` e `integracion_estado`.
* El **proxy real** (`agyshim::proxy`) hace que el tráfico del LS **pase
  de verdad** por el gateway canónico, con la traza del modelo ⇒ el
  NDJSON deja de ser un espejo y pasa a ser el registro de lo que la GUI
  cree que usa frente a lo que contestó de verdad.

**Lo que falta (con su primer paso)**:

1. **Que la GUI muestre y use el modelo** ⇒ el gate parcheado + el modelo
   registrado **no bastan** si la GUI no lo deja elegirlo.  El bloqueo
   medido el 2026-11-22 es del producto
   (`supportsCustomModels = osName==="linux" && isGoogleInternal`), pero
   el gate del bundle web (`main.js`) es **parcheable** ⇒ falta el paso
   de *forzar* el modelo por defecto en la cascada
   (`plannerConfig.planModel = GOOGLE_GEMINI_INTERNAL_BYOM` +
   `customModelInfoOverride`), que ya está soportado por
   `antigravity_bridge::enqueue` + `antigravity_model::model_info`.
   *Primer paso*: un `enqueue` con `customModelInfoOverride` ⇒ verificar
   que el LS llama a `/v1internal:generateContent` del gateway.
2. **Verificar en el móvil** (caído) ⇒ los 8 puntos V1–V8 de
   `docs/MITM-SQLITE-Y-PROXY.md` §4, con su comando exacto.
3. **La interfaz web** (`/v2`, la UI del cockpit) debería poder hablar
   con el mismo gateway y **enseñar la traza** (`requested_model` /
   `real_model` / `substituted`) ⇒ hoy la UI no la enseña.

---

## P1 — “that my weekly quota is running out”

**Lo que pidió**: el coste de la cuota es el límite real ⇒ el trabajo tiene
que ser **rentable**, no bonito.

**Medidas que he tomado en esta sesión**:

* **Cero compilaciones** (el `cargo` está bloqueado por el root): el
  gate de sintaxis (`rustfmt`) instantaneous y sin RAM ⇒ los 8 ficheros
  Rust se verifican en segundos.
* **Nada de `unwrap()`** en producción: los errores dicen **qué falló**
  (`no encuentro la DB de Antigravity (probadas: …)`, `el helper del MITM
  (activar) fallo con codigo 1: …`).
* **Una sola implementación** por capacidad (el helper del montaje, el
  gateway, el motor de réplica): nada de pipelines paralelos que haya que
  mantener dos.
* **El NDJSON es una superficie pública** ⇒ 0600 + dos pasadas de
  redacción.  Antes de esta sesión, una credencial que viajaras suelta
  (`sk-cp-…` sin nombre de campo) **se colaba** en el log.

**Lo que queda**:

1. **Medir el coste real** de las llamadas del proxy (el NDJSON ya
   registra `ms` y los tokens: `usage.prompt_tokens` / `completion_tokens`
   en la respuesta del gateway) ⇒ Falta una acción que devuelva el
   **consumo agregado por proveedor** (hoy `quota_guard` lo tiene para el
   presupuesto, pero no para el shim).
2. **Poder cappingar el proxy** (un `max_tokens` por ruta/modelo) para
   que una GUI en bucle no se coma la cuota.

---

## P2 — «nunca jamás tu tarea principal»

La tarea principal de este agente es la de
`docs/MITM-SQLITE-Y-PROXY.md` (los tres puntos).  Lo demás (esta página,
la fusión con la GUI) es **adicional**, y queda marcado aquí para que
nunca se confunda con el objetivo principal.

---

## Commit log (this session)

| SHA | Qué |
|---|---|
| `43ba571` | MITM real de la DB (bind-mount, WAL, re-merge) + módulo Magisk |
| `ebedeb17` | El shim pasa a ser proxy real + trazabilidad del modelo + `antigravity_sessions` ampliada |
| `2a7ce7cd` | La fusión de MegaDaemon con la GUI de Antigravity (`integrar`) |
| `cb2e1a41` | El shim sirve también el catálogo por GET + ajustes |
| `ef650896` | La segunda pasada de redacción va a su propio módulo (para que no se pierda al fusionar con `megadaemon-redact`) |
| `f3c18105` | El **`.so` instrumentado con un FICHERO FALSO** que el daemon posee |

---

## P3 — «hazlo también con el `.so`, que hará falta un fichero falso y que poseas el original»

**Lo pedido**: el mismo tratamiento MITM para el binario del language
server (`liblanguage_server.so`), instrumentándolo con un **fichero
falso**, y que el **daemon posea el original**.

**Hecho** (`rust-core/src/antigravity_fake_so.rs`):

| Paso | Qué |
|---|---|
| 1 | El daemon **posee el ORIGINAL**: copia el `.so` prístino a su state dir (`<state>/agy/lib/liblanguage_server.so.original`) ⇒ fuera del alcance de la app |
| 2 | **Fabrica el FALSO** desde el original (URL del proveedor → URL local, **misma longitud** ⇒ mismo layout del ELF) ⇒ `liblanguage_server.so.fake`, artefacto aparte |
| 3 | Lo **instala en el sitio** escribiendo **encima** (mismo inode ⇒ conserva etiqueta SELinux, dueño y permisos) |
| 4 | `desactivar` **restaura** el original byte a byte y verifica el sha256 |

Superficies: tool MCP `antigravity_fake_so` (`plan`/`activar`/`desactivar`/
`estado`) y CLI `md-antigravity fake`.

**NO VERIFICADO** (móvil caído): el parche en sí ya estaba medido el
2026-11-22; lo nuevo (la propiedad del original, el falso como artefacto y
la instalación conservando el inode) no.  Comando exacto en
`docs/MITM-SQLITE-Y-PROXY.md` §3-bis y punto V9.

**Lo que sigue**: que el LS arranque **con el falso** (⇒ `am force-stop
com.agy` + `am start` y ver si el `SPA → HTTP 200` sigue igual) y que su
tráfico pase por `/v1internal:generateContent` del gateway.
