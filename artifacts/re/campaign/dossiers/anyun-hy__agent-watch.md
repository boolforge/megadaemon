# anyun-hy/agent-watch

- URL: https://github.com/anyun-hy/agent-watch
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 1074 files

Guarda de red con Seatbelt de macOS, proteccion contra fugas y gestor multi-cuenta para clientes de IA. Protege Claude, ChatGPT y Codex (escritorio y CLI) de caidas de proxy, deriva de IP de salida y fugas por DNS o WebRTC.

## Que es

El problema que ataca es muy especifico y muy real: las aplicaciones de escritorio de IA y los CLIs de codificacion ignoran la configuracion de proxy del sistema, silenciosamente vuelven a conexion directa cuando una VPN parpadea, o cambian de IP de salida a mitad de sesion. Agent Watch impone aislamiento de red **fail-closed** en macOS sin necesidad del permiso de Network Extension de Apple de pago.

## Stack

- Motor Rust en crates/ (302 ficheros): watch-runtime (203), watch-core (40), watch-engine (33), watch-installer (7), watch-system (7), watch-sandbox-launcher (5), watch-gateway-broker (4) y watch-shadow (3). Dependencias del core: serde, serde_json, sha2 y url.
- App macOS nativa en SwiftUI: monitor/ (720 ficheros, de los cuales monitor/Resources son 556 recursos de interfaz).
- tools/ (32 ficheros) en Python, con scripts de generacion y verificacion.
- Requisitos: macOS 26 o posterior, Apple Silicon, y un proxy local en loopback (HTTP/HTTPS o SOCKS5) ya existente.
- Apache-2.0.

## Arquitectura

El motor Rust aporta el sandbox y el analisis de trafico; la app SwiftUI aporta la interfaz. El nombre de los crates describe las fases: watch-sandbox-launcher lanza la aplicacion objetivo dentro del Seatbelt, watch-gateway-broker vigila el proxy local, watch-engine decide la politica, watch-runtime orquesta, watch-shadow hace el seguimiento pasivo, y watch-installer y watch-system cubren la instalacion y el inventario.

Las capacidades, tal como las describe el README: aislamiento de red con Seatbelt (lanzar Claude, ChatGPT y Codex dentro de un sandbox controlado enrutado exclusivamente por un gateway local fijado); guarda de salida y de fugas en tiempo real (inspeccion del proxy loopback activo, consistencia de la IP de salida, postura regional y evidencia de fuga por DNS y WebRTC, con respuesta segun politica: avisar, cerrar o forzar); entrada controlada con comprobaciones previas al arranque; **cambio de cuenta transaccional** (archivar y cambiar perfiles con verificacion SHA-256, guardas de split-brain y rollback automatico si un paso falla); grafico de conexiones en vivo y exportacion de diagnostico JSON con datos personales redactados; y auto-actualizacion firmada desde la propia app con RSA-4096 y SHA-256.

La parte de herramientas es la mas interesante desde el punto de vista de ingenieria: tools/generate-ai-policy-swift.py **genera el codigo Swift de la politica a partir de una fuente unica** (parsea una fuente, extrae los valores por familia y los renderiza); tools/package-release-update.py escribe un zip **determinista** (entradas con bytes y orden fijos) y lo firma y verifica; tools/run_all_tests.py construye un plan de pasos con expansiones de variables, calcula la identidad de la fuente y de cada fichero, y detecta ficheros cambiados entre dos estados; tools/reinstall_log.py filtra la salida sustituyendo el directorio del usuario por un marcador.

## Las tres mejores ideas

1. **Aislamiento fail-closed: el gateway local fijado es la unica ruta, y si cae, se corta.** La idea: en lugar de confiar en que la aplicacion respetara el proxy del sistema, se ejecuta dentro de un sandbox de Seatbelt cuya unica ruta de red es un gateway local fijado; si el gateway se cae o cambia la IP de salida, la politica decide (avisar, cerrar la sesion o forzar la reconexion) en vez de dejar que la aplicacion caiga a conexion directa. Por que es buena: es el unico patron que elimina de raiz el fallo que describes (la caida silenciosa a directo), y es aplicable donde el sistema operativo lo permita. Donde esta: crates/watch-sandbox-launcher/, crates/watch-gateway-broker/ y crates/watch-engine/.

2. **Politica con fuente unica y codigo generado.** La idea: la definicion de la politica (que aplicacion, que familia de permisos, que campos) vive en una fuente legible, y un generador produce el codigo Swift correspondiente; asi la interfaz y el motor no pueden divergir. Por que es buena: evita la duplicacion de la politica en dos lenguajes, que es donde aparecen los fallos silenciosos cuando la politica de red y la interfaz se desincronizan. Donde esta: tools/generate-ai-policy-swift.py (el parseo de la fuente y el renderizado por familia).

3. **Cambio de cuenta transaccional con rollback automatico.** La idea: cambiar de cuenta no es borrar y escribir: se archiva el perfil actual, se verifica el nuevo con SHA-256, se comprueba que no queda una configuracion partida (split-brain) y, si cualquier paso falla, se revierte automaticamente al estado anterior. Por que es buena: convierte una operacion sensible en una transaccion con garantia de atomicidad, y el rollback es parte del diseno y no un afterthought. Donde esta: la conmutacion de cuentas en crates/watch-core/ y crates/watch-engine/.

## Qué podría tomar MegaDaemon

- El **fail-closed de red** es la leccion mas relevante para `rust-core/src/antigravity_gateway.rs` y `antigravity_intercept.rs`: si el proxy o el tunel de MegaDaemon cae, el comportamiento por defecto debe ser cortar la sesion, no reintentar en claro. La Web UI (`webui.rs`) deberia poder distinguir sin tunel de con tunel y no fingir que el segundo existe. Android no tiene Seatbelt, pero si tiene su equivalente conceptual en `rust-core/src/movil/` (reglas de red por app) y en `rust-core/src/sqlite_mitm.rs`.
- La **politica con fuente unica y codigo generado** es directamente aplicable a los gates de `rust-core/src/gates.rs`: si las reglas de propiedad intelectual y de seguridad estan en un fichero declarativo (TOML o JSON) y el codigo Rust las consume o las genera, la politica no puede divergir entre la UI, el daemon y la Web UI. `rust-core/src/cfg_lifter.rs` es el sitio natural para el generador.
- El **rollback automatico** encaja con `rust-core/src/autorreparacion.rs` y con `backup_vault.rs`: si una reparacion automatica toca la configuracion y falla a mitad, debe dejar el sistema como estaba. En un movil, donde no hay git, el mecanismo de rollback es la copia de seguridad, no el commit.

- **Puerto directo:** `crates/watch-core/src/network.rs` (`public_destination`) -> `rust-core/src/sandbox_linux.rs`.
- **Puerto directo:** `crates/watch-core/src/policy.rs` (`PolicyCatalog`) -> `rust-core/src/tool_policy.rs`.
- **Puerto directo:** `crates/watch-core/src/account.rs` (`evaluate_account_ownership`) -> `rust-core/src/api_registry.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Atado a macOS 26 y Apple Silicon**: la app es una app de escritorio con recursos nativos; en un daemon Android casi nada de la UI es aplicable. Solo las ideas de politica, transaccion y empaquetado firmado sobreviven.
- **Dependencia de un proxy local existente**: el producto no incluye el proxy, lo exige. En un daemon movil, esa dependencia seria un requisito que el usuario debe cumplir antes de poder usar el daemon, lo cual es un fallo de producto si no se resuelve.
- **Riesgo de permisos y firma**: RSA-4096 mas SHA-256 es solido, pero un canal de auto-actualizacion firmado dentro de la app es un objetivo de alto valor. Para MegaDaemon, `rust-core/src/self_update.rs` ya existe y `signing_vault.rs` es el sitio donde esta idea se aplica de verdad.
- **Madurez**: 0 estrellas con 1074 ficheros. Es un producto joven; la disciplina de pruebas (los scripts de plan de pasos y las identidades de fichero) es su mejor senal, pero el conjunto no ha sido validado por usuarios.
