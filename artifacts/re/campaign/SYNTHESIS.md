# Síntesis comparativa de la campaña RE

**Qué es esto.** La campaña电极 los `335` repositorios que pidió el jefe
(`artifacts/re/campaign/targets.tsv`) y dejó un dosier por repo
(`artifacts/re/campaign/dossiers/`, plantilla fija: *Qué es / Stack /
Arquitectura / Las tres mejores ideas / Qué podría tomar MegaDaemon /
Riesgos*). Este documento es la **síntesis**: qué ideas se repiten, dónde
encajan en el código de MegaDaemon y qué se puede reutilizar.

**Regla de propiedad (del proyecto).** Lo propietario se **documenta**, no se
copia. Aquí no hay ni una línea de código de terceros: sólo ideas, ficheros
y funciones **citados**. Los datos de este documento salen de
`artifacts/re/campaign/ideas.json` (extracción automática de los dosieres)
y de `artifacts/re/campaign/sintesis_datos.json` (los recuentos).

## 1. Las cifras (medidas, no estimadas)

| Dato | Valor |
|---|---|
| Repos en la lista | 335 |
| Dosieres escritos | 275 (las tandas 1, 4, 5, 7 y 8 seguían en marcha al cerrar esto) |
| Dosieres con 3 ideas extraídas | 234 |
| Licencia **MIT** | 136 |
| Licencia **Apache-2.0** | 51 |
| Licencia **BSD** | 2 |
| **Copyleft / no comercial** (AGPL 14, GPL 11, PolyForm 2, MPL 1) | 28 |
| **Sin licencia detectable** (unknown / NOASSERTION) | 54 |

**Consecuencia práctica:** `82` de los `275` dosieres (30 %) pertenecen a
software del que **no se puede reutilizar código**: 28 son copyleft o no
comercial y 54 no declaran licencia. En AGPL ni siquiera la idea es
reutilizable sin revisión legal. Para esos, el valor es **documental**: se
puede decir qué hacen, nunca copiarlo.

## 2. Dónde se concentran las ideas (las rutas que más se citan)

Cuenta de menciones de `rust-core/src/...` en las secciones de ideas y de
"qué podría tomar MegaDaemon":

| Citas | Fichero | De qué va |
|---:|---|---|
| 31 | `gates.rs` | los gates del repositorio |
| 26 | `secretos.rs` | los secretos |
| 24 | `tool_policy.rs` | qué se permite y con qué confirmación |
| 23 | `agent_mejora.rs` | el motor que aprende |
| 23 | `mcp_server.rs` | el servidor de herramientas |
| 20 | `agent_digest.rs` | el resumen del agente |
| 20 | `quota_guard.rs` | las cuotas y ventanas |
| 18 | `llm_gateway.rs` | el enrutado de proveedores |
| 18 | `telemetria.rs` | lo que se mide |
| 17 | `self_update.rs` | la auto-actualización |
| 16 | `delegate.rs` | la delegación entre cuentas |
| 15 | `contexto.rs` | el contexto de la conversación |
| 14 | `webui.rs` / `board.rs` | la interfaz y el tablón |
| 13 | `api_registry.rs` | el registro único de rutas |
| 12 | `credenciales.rs` | las credenciales |

**Lo que dice ese cuadro:** los tres puntos calientes del sistema son
**los secretos**, **la política de herramientas** y **la medición**. La
mayoría de las ideas ajenas no piden functionalities nuevas: piden que lo
que ya existe **se pueda comprobar**.

## 3. Los temas ganadores (cuántos dosieres los traen)

| Tema | Dosieres | Repos distintos | Punto de integración en MegaDaemon |
|---|---:|---:|---|
| **Citas verificables** (`path:line` + hash) | 45 | 42 | `agent_mejora.rs`, `board.rs` |
| **Cuota por ventana y prioridad de gasto** | 44 | 40 | `quota_guard.rs`, `delegate.rs`, `llm_gateway.rs` |
| **Un evento normalizado para todos los backends** | 39 | 33 | `agent_core.rs`, `mcp_server.rs`, `agent_adapters.rs` |
| **Medir sin*fiat*: el modelo que responde es el que se pidió** | 37 | 35 | `llm_gateway.rs`, `provider_retry.rs` |
| **Code Mode** (una celda llama a todas las herramientas) | 27 | 27 | `agent_coding.rs`, `agent_loop.rs` |
| **Credenciales "plegadas"** (copia con rutas reescritas) | 23 | 19 | `credenciales.rs`, `secretos.rs` |
| **Salidas deterministas en CI** | 21 | 20 | `.github/workflows/` |
| **Configuración nativa de cada herramienta** | 19 | 16 | `agent_adapters.rs`, `antigravity_bridge.rs` |
| **Reservas con dueño y reconciliación al arrancar** | 17 | 14 | `subagentes.rs`, `state_dir.rs` |
| **Enrutado con cooldowns y failover** | 14 | 13 | `llm_gateway.rs`, `provider_retry.rs` |
| **Caché de prompt** (tokens cacheados) | 8 | 8 | `llm_gateway.rs`, `contexto.rs` |
| **Transacción con rollback** (manifiesto + estado previo) | 8 | 8 | `skills.rs`, `util_fs.rs` |
| **Emulador de terminal en proceso** | 6 | 5 | `herramientas` del móvil |
| **Catálogo verificado en tiempo de compilación** | 4 | 4 | `crates/gates/` |
| **Fallo silencioso** (responde mal sin avisar) | 2 | 2 | `agent_mejora.rs`, `crates/gates/` |

### Las cinco ideas con más fuerza (con su fichero de origen)

1. **Un router con orden explícito, failover y cooldowns** — el cooldown
   expira y el enrutado **vuelve a empezar por el principio**
   (`177911-juling/Juling-Router`, `src-tauri/`). El enrutado por
   *prioridad declarada*, no por heurística de precio.
2. **Gastar primero la cuota que caduca antes** y anclar la conversación a
   la cuenta con la caché de prompt caliente (`dhkts1/tcr`): 97,6 % de
   tokens cacheados, medidos.
3. **Un único evento normalizado para todos los backends**, con
   `Session::apply` como contrato de persistencia (`AtroxaBot/atroxabot`):
   la UI no distingue una sesión de un motor de otro.
4. **Code Mode**: una celda de código llama a todas las herramientas y
   **sólo su resultado** entra al contexto (`nanocodexyz/nanocode`).
5. **Instalar capacidades como transacción**: manifiesto, estado previo,
   validación y *rollback*, con preflight que rechaza symlinks
   (`hugrverk/riggverk`).

Y tres que ya están dentro de MegaDaemon y que la campaña confirma:

6. **Medir el fallo silencioso** con corpus publicado y tests ocultos
   (`ranjan1/ai-bugs-by-language`) ⇒ puerta nueva en `crates/gates/`.
7. **Salidas deterministas en CI**: la referencia temporal es el propio
   payload, no el reloj ⇒ los diffs dejan de ser ruido.
8. **La honestidad del gateway, hecha medible**: comprobar que el modelo
   que respondió es el que se pidió (`cpr-jzjc`).

## 4. Avisos que exigen decisión

- **Copyleft y no comercial (28 repos).** AGPL-3.0, GPL-3.0, PolyForm
  Noncommercial y MPL: **sólo ideas**, y en AGPL ni siquiera la idea sin
  revisión legal.
- **Sin licencia (54 repos).** Se puede documentar lo que hacen; no se
  puede reutilizar nada.
- **Terreno gris de ToS** en toda la tanda de multi-cuenta y credenciales
  de suscripción: un proyecto cita la prohibición de OpenAI de
  "circumvent rate limits". La funcionalidad de multi-cuenta de MegaDaemon
  debería pasar por revisión legal antes de crecer.
- **Cadena de suministro**: un repos de la lista (`MockingbirdQuay/`) es
  explícitamente **no auditable** (19 ficheros, README en 404, binarios
  cifrados y el único Rust legible ofuscado). No se ejecutó ni se analysó.
  Es el test natural para endurecer `crates/gates/src/propietario.rs` con
  una comprobación de auditabilidad.

## 5. Qué se implementa primero (y por qué)

Criterio: impacto para el jefe, que la infraestructura ya exista, y que sea
**verificable** por un gate o por un test.

1. **Evidencia con `path:line` + SHA-256 en cada propuesta del motor de
   auto-mejora** (`agent_mejora.rs`). Es la idea que más dosieres traen
   (45) y encaja con lo ya hecho (el motor aprende de cuatro fuentes y crea
   configuración): ahora cada propuesta llevará **la prueba de dónde sale**.
   Verificable: el test comprueba que la evidencia apunta al fichero real
   con el hash real.
2. **Cooldown por cuota en el enrutado** (`llm_gateway.rs` +
   `provider_retry.rs`): no reintentar a ciegas el modelo que acaba de
   fallar; el cooldown expira y el enrutado vuelve al principio. Se apoya
   en el trabajo de las cuentas híbridas ya hecho (modo medido, libro real
   de gasto). Verificable: test del banco de enrutado.
3. **El modelo que respondió es el que se pidió** (`llm_gateway.rs`): una
   comprobación en la traza (`served_by` ya existe) que detecte cuando el
   proveedor responde con otro modelo del que se pidió. Verificable: test
   del banco de proveedores.

El resto (Code Mode, credenciales plegadas, transacción de skills,
emulador de terminal) se documenta como ** ideas con su fichero de
integración**, sin código: son cambios de arquitectura, no arreglos.

## 6. Cómo se reproduce este documento

```
python3 extract_ideas.py   # extrae ideas/riesgos/tomas  -> ideas.json
python3 sintesis.py         # rutas, temas y licencias    -> sintesis_datos.json
```

Los dos scripts **no se versionan**: el ratchet de Python
(`md-gates python`) mide el Python del **producto** y una familia sin
techo declarado es un error, asi que meterlos en el repo rompia el gate.
Viven fuera del arbol (en el directorio de trabajo de la campana) y se
ejecutan sobre `artifacts/re/campaign/dossiers/`.

Los dosieres (.md) si estan versionados: no los cuenta ningun ratchet
(`lang` y `sintaxis` excluyen `artifacts/`).
