# dualface/ullage-cli

- URL: https://github.com/dualface/ullage-cli
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-11-29
- Size: 158 files

## Que es

Un demonio local y una CLI que inspeccionan el uso de suscripciones de Claude, ChatGPT, Grok,
Cursor, OpenCode Go, Devin, codex2api y sub2api, y reunen en una vista de terminal la cuota
restante y la hora de reinicio de **cada ventana**.
El problema que resuelve: cada herramienta de IA muestra su uso en su propio panel, con ventanas
distintas (5 horas, semanal, mensual) y unidades distintas (porcentaje, tokens, dolares). Ullage
responde a tres preguntas en un comando: **cuanto queda, cuando vuelve y que cuenta se queda sin
saldo**.

## Stack

- Rust, workspace con `crates/ullage-core`, `crates/ullage-client` y
  `crates/ullage-cli`.
- Demonio local que habla por un canal de control local privado; **no escucha en ningun puerto
  TCP** por defecto.
- Credenciales en el almacen de credenciales de la plataforma; la configuracion no contiene
  secretos.
- SQL y JSON para el estado; CLI con salida de terminal.

## Arquitectura

- **Modelo de uso** (`crates/ullage-core/src/usage.rs`): el vocabulario comun de todas las
  ventanas: `UsageWindowKind` (el tipo de ventana), `MeasurementUnit` (la unidad),
  `UsageMeasurement`, `UsageWindow`, `SubscriptionUsage`.
- **Vista de uso** (`crates/ullage-client/src/usage_view.rs`, `19 KB`): "lo que
  una vista de uso de suscripcion muestra, como datos"; `UsageFetch`, `FetchError`,
  `fetch_usage()`, `UsageCard`, `UsageTitle`, `UsageNotice`,
  `UsageRow`, `Reading`, `Severity`, `usage_cards()`,
  `usage_rows()`, `ResetView`, `DayDot`, `reset_view()`, con umbrales
  `CRITICAL_REMAINING` y `LOW_REMAINING`, `DAY_DOTS` y
  `SECONDS_PER_HOUR`.
- **Proveedores** (`crates/ullage-core/src/provider.rs`, `17 KB`): `ProviderId`,
  `Capability`, `DEFAULT_ACCOUNT_ID`.
- **Configuracion** (`crates/ullage-cli/src/config.rs`, `23 KB`): `CONFIG_VERSION`,
  `MAX_CONFIG_BYTES`, `AppConfig`, `CredentialsSettings`,
  `HttpSettings`, `DaemonSettings`, `ProviderSettings`,
  `ProviderLimitSettings`, `AccountSettings`, `load()`,
  `default_config_path()`.
- **Prueba de la vista como la ve un crate externo**
  (`crates/ullage-client/tests/usage_view.rs`): "la vista de uso tal como la ve un crate
  externo: solo rutas publicas, y solo...".

## Las tres mejores ideas

1. **Un modelo comun de ventana y unidad, y la severidad derivada de umbrales con nombre.**
   `crates/ullage-core/src/usage.rs` define `UsageWindowKind` (que ventana es: 5 horas,
   semanal, mensual) y `MeasurementUnit` (que unidad se mide: porcentaje, tokens, dolares),
   de modo que ventana y unidad son **datos**, no formatos hardcodeados. Y
   `crates/ullage-client/src/usage_view.rs` deriva la `Severity` a partir de umbrales
   con nombre (`CRITICAL_REMAINING`, `LOW_REMAINING`).
   Por que es buena: es la unica forma de que ocho proveedores heterogeneos se puedan mostrar en
   una tabla comun sin hackear cada caso. Y con los umbrales como constantes con nombre, el
   criterio de "critico" se puede revisar, ajustar y documentar, en vez de estar escondido en un
   condicional.
   Donde esta: `crates/ullage-core/src/usage.rs` y
   `crates/ullage-client/src/usage_view.rs`.

2. **La vista de presentacion se prueba desde FUERA del crate, por su superficie publica.**
   `crates/ullage-client/tests/usage_view.rs` lo dice: "la vista de uso tal como la ve un
   crate externo: solo rutas publicas, y solo...". Es un test de integracion en el crate
   consumidor, no un test unitario dentro del crate.
   Por que es buena: es la prueba de que la **api publica** es suficiente para el uso previsto.
   Un test unitario puede pasar usando funciones privadas y aun asi dejar al consumidor sin
   poder hacer lo que necesita. Este patron (test en el consumidor, usando solo lo publico) es
   el que garantiza que un crate es usable.
   Donde esta: `crates/ullage-client/tests/usage_view.rs`.

3. **El demonio no escucha en ningun puerto TCP y la configuracion no contiene secretos.**
   El README lo dice: "por defecto el demonio habla solo por un canal de control local privado y
   no escucha en ningun puerto TCP", y "las credenciales se quedan en el almacen de credenciales
   de la plataforma y la configuracion nunca contiene secretos". Ademas
   `CONFIG_VERSION` y `MAX_CONFIG_BYTES` en `crates/ullage-cli/src/config.rs`.
   Por que es buena: reduce la superficie de ataque a casi cero (no hay puerto que escanear) y
   hace imposible que un fichero de configuracion copiado a un repositorio filtre una clave. Es
   exactamente la politica del proyecto MegaDaemon: nada de secretos en el repo ni en logs.
   Donde esta: el canal de control del demonio y `crates/ullage-cli/src/config.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/delegate.rs` y
  `rust-core/src/provider_catalog.rs`.**
  La idea del modelo comun de ventana y unidad. Concreto: que cada cuenta de proveedor exponga
  sus ventanas (por ejemplo la ventana de 5 horas y la semanal) con su unidad, de forma que el
  motor de delegacion pueda compararlas y elegir sin conocer el detalle de cada proveedor. Y
  que la severidad (cuanto queda) se derive de umbrales con nombre, como los que ya aparecen en
  la politica energetica.
  Ganancia: el cockpit puede mostrar "lo que queda en cada ventana" de todos los proveedores con
  una sola tabla.
- **Punto de integracion secundario: `rust-core/src/cockpit_server.rs`.**
  La idea de no escuchar en TCP. Concreto: que el canal de control del daemon (cockpit, MCP
  local, herramientas) sea solo local y por socket o pipe, nunca por un puerto abierto, salvo
  que el usuario lo pida explicitamente y con token. Es coherente con la politica fail-closed del
  proyecto.
- **Tercero: `crates/gates` y la estructura de crates.**
  La idea del test de integracion en el crate consumidor (solo superficie publica). Concreto:
  para cada crate del proyecto (`crates/gates`, `crates/forense`, `crates/redact`),
  un test externo que ejercite el crate como lo haria otro. Ganancia: se detecta el crate cuya
  API publica es insuficiente antes de que lo descubra otro agente.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/ullage-core/src/usage.rs` (`UsageWindowKind, MeasurementUnit, UsageWindow`) -> `rust-core/src/delegate.rs`
- `crates/ullage-client/src/usage_view.rs` (`Severity, CRITICAL_REMAINING, LOW_REMAINING, reset_view`) -> `rust-core/src/cockpit_server.rs`
- `crates/ullage-cli/src/config.rs` (`CONFIG_VERSION, CredentialsSettings`) -> `rust-core/src/api_key.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 2 estrellas, 0 issues, creado el 2026-09-16. Proyecto joven, aunque el README es
  larguisimo (38 KB), lo que sugiere documentacion cuidada.
- **Riesgo de datos de terceros:** leer el uso de suscripciones ajenas implica depender de
  endpoints internos de cada proveedor, que cambian. La idea del modelo comun (ventana + unidad)
  es justamente lo que hace el proyecto resistente a esos cambios, porque el parseo queda
  aislado en un modulo por proveedor.
- **Limites del analisis:** se leieron el README (primeros 1300 caracteres de 38924) y la
  superficie publica de 22 ficheros Rust de 158. No se leyeron las implementaciones. El
  comportamiento exacto es NO VERIFICADO.
