# technosystems3000-bot/propfxhub-data

- URL: https://github.com/technosystems3000-bot/propfxhub-data
- License: ninguna (sin fichero LICENSE en el arbol) | Language: unknown | Stars: 0 | Last push: 2026-12-03
- Size: 23 files

## Que es

No es un programa: es un **buzon de datos** entre tres agentes que studian "prop trading"
(negocios de evaluacion de traders). Un agente "Bridge" emite un trabajo; dos agentes
independientes, el "Searcher" y el "Verifier", lo investigan por separado; el Bridge solo carga
en la base de datos lo que **ambos** confirmaron.
El repositorio es el buzon: tres ficheros JSON (uno por rol) y un directorio `runs/` con el
resultado de cada ejecucion. No hay codigo ejecutable: el valor esta en el **protocolo**.

## Stack

- JSON puro. `tasks.json` (lo escribe el Bridge, lo leen los otros dos), `searcher.json` y
  `verifier.json` (cada agente escribe el suyo, el Bridge los lee).
- `prompts/` (2 ficheros) con las instrucciones del trabajo; `runs/` con 16 ficheros, uno
  por ejecucion, con lo que se cargo, los conflictos y las noticias.
- Historial en git: "cada ejecucion sobreescribe su propio fichero; el historial vive en el git".
- Sin build, sin runtime, sin dependencias. El contrato esta en el README y en los JSON de ejemplo.

## Arquitectura

Tres procesos logicamente separados que se comunican **exclusivamente por ficheros**, nunca por
llamadas ni por chat:

1. **Bridge** escribe `tasks.json`: un `run_id`, `issued_at`, la empresa
   (`id`, `name`, `site_url`) y los `known_programs` (solo nombres y metadatos,
   sin valores), mas el envelope `allowed` con las categorias y tipos que el trabajo admite.
2. **Searcher** escribe `searcher.json`: el `run_id` copiado del task, `finished_at`,
   `status` (`ok` / `partial` / `blocked`), notas, la lista de programas
   **discontinuados** con su cita y URL, la `site_url` oficial, los `programs` con sus
   valores y, para cada campo con valor, un bloque `evidence` con la **cita textual exacta** de
   la pagina y su URL. Solo el Searcher escribe `news` (en ingles).
3. **Verifier** escribe `verifier.json` con la misma forma, menos `news`.
4. **Bridge** relee los tres ficheros, decide y deja el acta en `runs/<run_id>.json`.

El canal es asincrono y tolerante a fallos: todos los campos son opcionales, un programa con
campos sin confirmar se escribe igualmente, y `status: blocked` es un resultado valido, no un fallo.

## Las tres mejores ideas

1. **Regla de confirmacion doble: "nada se escribe desde un solo agente".**
   El Bridge solo carga en la base de datos lo que **los dos** agentes coinciden en afirmar. Si el
   Searcher y el Verifier discrepan, el valor no entra. La regla llega mas alla: un programa nuevo
   necesita que ambos confirmen `size`, `type`, `category` y `entry_price`; un
   programa conocido que ambos marcan como discontinuado sale del sitio (archivado, reversible).
   Por que es buena: convierte dos modelos que se alucinan en un pipeline verificable, sin
   necesitar un modelo mas potente ni un agente mas caro. El coste de la confianza baja porque la
   redundancia la paga el presupuesto, no la confianza ciega en el modelo.
   Donde esta: las reglas del Bridge, descritas en la seccion de reglas del README y
   materializadas en los ficheros `runs/*.json` (por ejemplo
   `runs/20261203T204901-hyrotrader.json`, que documenta una ejecucion completa con sus
   conflictos).

2. **Evidencia atada al valor: cada cifra lleva la cita textual y la URL donde se leyo.**
   En `searcher.json` / `verifier.json`, los campos de precio no son numeros sueltos: son
   objetos con `quote` (el texto exacto de la pagina) y `url`. El `source_url`
   acompaña al programa.
   Por que es buena: hace que el dato sea **auditable de arriba abajo**. El Bridge puede mostrar
   "por que creo este precio" sin volver a la red, y una correccion es reversible ("un campo vacio
   existente se rellena; un valor existente distinto se corrige, se registra el valor viejo y es
   reversible").
   Donde esta: la clave `evidence` dentro de cada elemento de `programs`, en
   `searcher.json` y `verifier.json`, y las reglas del Bridge.

3. **El buzon como protocolo de coordinacion entre agentes, con estado durable en git.**
   El reparto "Bridge escribe, Searcher y Verifier leen, cada uno escribe lo suyo" mas el
   `run_id` copiado de un fichero a otro es un **protocolo de paso de testigo por ficheros**,
   con la garantia de que el historial queda en el control de versiones: cada ejecucion es un
   commit reversible. El Bridge "usa siempre la ultima version committeada de cada fichero y
   cierra una ejecucion unos 15 minutos despues del ultimo cambio, de modo que un recommit
   correctivo es valido".
   Por que es buena: desacopla por completo al emisor de los ejecutores. No hay que reiniciar
   nada, no hay locks, no hay broker: si un agente muere, el fichero queda a medias y la
   ejecucion se cierra con `status: partial`. La coordinacion entre agentes no necesita ser
   una llamada RPC.
   Donde esta: `tasks.json`, `searcher.json`, `verifier.json`, `prompts/`, y la
   carpeta `runs/` con un acta por ejecucion.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/task_scheduler.rs` y `rust-core/src/job_queue.rs`.**
  El patron "cada agente escribe un fichero, el orquestador lo lee y decide" es una cola con
  **escritura atomica** y **lectura tolerante**. En MegaDaemon la cola es el protocolo (SQLite con
  `rusqlite`, estados `pending/claimed/running/done/failed`, `claimed_by`, `lease_until`,
  `attempts`), pero hoy el resultado de un worker vuelve al orquestador por el mismo canal de
  estado. Separar `deliverable.json` (lo que el worker entrega, escrito por el worker) de
  `tasks.json` (lo que el orquestador pide) daria el mismo aislamiento: un worker que muere a
  mitad de entrega no rompe el estado del planificador.
  Ganancia: el journal de `task_scheduler.rs` (`journal()`, `record(kind, outcome)`) ya
  es la serie de auditoria que la regla de confirmacion doble necesita.
- **Punto de integracion secundario: `rust-core/src/delegate.rs`.**
  `DelegateEngine` reparte trabajo entre proveedores y ya tiene `AccountStats` y
  `AccountLearning`. La regla "confirmacion doble" encaja como una **politica de delegacion**:
  una tarea de investigacion se lanza a dos proveedores independientes y solo se acepta el
  resultado si ambos coinciden; el motor ya sabe comparar (el bloque
  `Adjustment`/`AdjustmentAction` existe justamente para reequilibrar por estadisticas de
  cuenta). Se anadiria un campo de "consenso" al `DelegationTask` y una regla mas en
  `DelegateEngine`, sin tocar el resto.
- **Tercero: `rust-core/src/agent_mejora.rs`.**
  El motor de auto-mejora ya agrupa por `kind`, mide exitos/fallos y busca el error que se repite.
  El acta `runs/<run_id>.json` es exactamente el tipo de "hecho medido" que ese modulo promete
  conservar: los conflictos entre agentes son un `kind` de error mas que se puede agregar al
  analisis (`analizar()`, `aprender()`).
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `tasks.json` (`run_id, issued_at, company, known_programs, allowed`) -> `rust-core/src/delegate.rs`
- `searcher.json` (`programs, evidence, status, discontinued, news`) -> `rust-core/src/agent_mejora.rs`
- `runs/20261203T204901-hyrotrader.json` (`status, summary, changes, conflicts, site_check`) -> `rust-core/src/task_scheduler.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Datos sensibles por construccion:** los JSON de ejemplo contienen precios, comisiones,
  descuentos y URLs de sitios reales de prop trading. `searcher.json` y `verifier.json` de este
  repo son datos de terceros: no deben acabar ni en el repo de MegaDaemon ni en un documento.
- **Madurez y escala:** 0 estrellas, 16 ejecuciones registradas en 3 dias (creado el 2026-12-01).
  Es un protocolo recien salido, no un estandar battle-tested. Ademas el dominio (prop trading)
  es estrecho: la mecanica es transferible, el dominio no.
- **Limites del analisis:** no se leyeron los 16 ficheros de `runs/` ni los 2 de `prompts/`; la
  descripcion del comportamiento del Bridge procede del README y de los JSON de ejemplo
  (`tasks.json`, `searcher.json`, `verifier.json`).
- **Riesgo conceptual:** la confirmacion doble multiplica el coste y el tiempo. Solo compensa
  cuando el coste de un dato falso es alto. Antes de portarlo a MegaDaemon hay que decidir en que
  `kind` de tarea lo vale, y no aplicarlo por defecto a todo.
