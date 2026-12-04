# MelonSmasher/noli

- URL: https://github.com/MelonSmasher/noli
- License: MIT | Language: Rust + Svelte 5 | Stars: 0 | Last push: 2026-12-03
- Size: 4112 files (árbol HEAD; 1822 en vendor/, 1363 en crates/, 685 en app/, 185 en packages/)

## Que es
Superficie de control de escritorio para agentes de programacion: lanza hilos de agente por proyecto con actividad estructurada en vivo (turnos, llamadas de herramienta, preguntas y aprobaciones, subagentes y terminales).
Incluye un **Gateway** propio que enruta las peticiones de modelo entre las cuentas de proveedor del usuario, con contabilidad de uso y cuotas, y un **Mesh** que conecta maquinas propias de forma privada para que una app de escritorio pueda dirigir agentes en cualquiera de ellas.
El soporte de **Forge** cubre issues, revisiones, CI y releases en GitHub y GitLab.
Va dirigido a quién quiere ver y dirigir a sus agentes como procesos con estado, no como ventanas de chat.

## Stack
- **Tauri 2 + Svelte 5** para la app de escritorio; la app **incluye su propio servidor**, no hace falta instalar nada más.
- **noli-server**, un servidor headless para las maquinas que se alcanzan desde el escritorio a través de Mesh.
- **Rust 1.98** fijado con rust-toolchain.toml; **Bun 1.4** para el front; CMake, libclang, Go 1.24 y NASAM para las librerias vendorizadas (BoringSSL, libopus, motor de voz).
- Un puente **omp-noli** y su SDK, en una copia propia y aislada.
- Suministros de release con **SHA256SUMS** para cada fichero.
- Sondas de verificación escritas en C que se ejecutan contra la app ya empaquetada.

## Arquitectura
- **Tabla de componentes** en el README: aplicación de escritorio (shell Tauri 2 e interfaz Svelte 5, con su servidor local embebido), servidor headless (noli-server, para maquinas remotas) y Gateway (enrutado de modelos, cuentas de proveedor, contabilidad de uso y cuotas, dentro del servidor).
- **crates/noli-protocol** define el protocolo de agente que todo adaptador implementa.
- **Aislamiento del runtime**: en la primera configuración, Noli instala su propia copia del release oficial de OMP, su SDK y el puente omp-noli, y deja claro que "That copy keeps its own settings and credentials. It does not read a system OMP's ~/.omp directory or its agent/.env".
- **Credenciales de servicio no sincronizadas**: el token de la API de Hindsight y la clave de Firecrawl se introducen en cada maquina y "are not synchronized over Mesh".
- **Mesh con emparejamiento por emoji y separacion de capacidades**: se compara el emoji que imprime noli-server mesh status y se aprueba con mesh approve; "Approval grants control only", y hace falta --fleet-sync para sincronizar además ajustes de flota y cuentas. El espejo (mesh replica --allow) es un segundo paso.
- **Disciplina de privilegios y de logs**: el servidor se niega a ejecutarse elevado en Windows ("start it from a normal user session") y el log del servidor rota a 16 MiB.
- **Sondas sobre el artefacto empaquetado** (app/scripts/*.c): la sonda de medios reproduce audio en el WebKit empaquetado, la sonda de render comprueba el frame y el color de píxeles esperado en dos puntos de la ventana, y la sonda de almacenamiento sirve un recurso por un esquema URI personalizado y **deniega con G_IO_ERROR_PERMISSION_DENIED** cualquier recurso inesperado.
- **Guion de aprobaciones con caso de inyeccion** (app/scripts/approval-dock-scenario.ts): el escenario valida que la URL del puente es http con host 127.0.0.1 y sin usuario ni password, y los casos incluyen un campo injectionText junto a la decisión approve/deny.
- **Perfilado en segundo plano** (app/scripts/background-profile/): calcula tiempo propio y tiempo acumulado a partir de las muestras del protocolo de DevTools, y declara un control de calificacion cuyo propósito es que descartar la cadena conocida haga fallar el presupuesto de bytes incrementales del hijo seleccionado para la misma carga.

## Las tres mejores ideas
1. **Separar el permiso de "controlar" del permiso de "sincronizar" en el emparejamiento de maquinas.** Aprobar la conexión concede control; para sincronizar ajustes de flota y cuentas de proveedor hace falta una accion aparte (--fleet-sync, o mesh replica --allow), y hay una segunda autorizacion distinta para el modo espejo. *Por que es buena:* es la descomposicion correcta del permiso: "que este dispositivo me pueda mandar" y "que este dispositivo vea mis cuentas" son capacidades de riesgo muy distinto, y un único "si" las mezcla. *Donde esta:* la seccion Mesh del README y los comandos mesh approve, mesh replica y --fleet-sync.
2. **Verificar el artefacto empaquetado, no solo el código fuente.** Las sondas en C arrancan el WebKit del AppImage y comprueban de verdad la reproducción de audio, el frame renderizado con el color de píxeles esperado y la persistencia en IndexedDB, incluida la denegacion de permisos ante un recurso inesperado. *Por que es buena:* la mayoria de los fallos de una app de escritorio aparecen solo en el paquete (recursos que no se copian, WebView sin WebView2, esquema URI roto) y no se ven en las pruebas de código. *Donde esta:* app/scripts/appimage-media-probe.c, appimage-render-probe.c y appimage-storage-probe.c.
3. **El escenario de aprobaciones incluye el caso de inyeccion y valida el endpoint antes de actuar.** El guion exige que la URL del puente sea http sobre 127.0.0.1 sin credenciales embebidas, y cada caso lleva su decisión (approve o deny) más un injectionText opcional, de forma que el dock de aprobaciones se prueba justo contra el contenido hostil que llega del otro lado. *Por que es buena:* es el único lugar donde una app de escritorio puede recibir texto no confiable con efecto directo (aprobar una operación), así que el caso de inyeccion debe estar en el guion, no en la imaginacion. *Donde esta:* app/scripts/approval-dock-scenario.ts (los casos con injectionText y la validación del loopback).

Extra: la idea de que **las credenciales de servicio no se sincronizan** mientras que las de proveedor si, separando el sincronizado por naturaleza del secreto.

## Qué podría tomar MegaDaemon
- **rust-core/src/mesh.rs + rust-core/src/peers.rs + rust-core/src/service_identity.rs**: la idea de **separar el permiso de control del permiso de sincronización** es la que más directamente encaja con el Mesh de MegaDaemon y con service_identity.rs. Concreto: al emparejar un par, emitir dos credenciales distintas: una de control (ordenes) y otra de sincronización (configuración, sin secretos de servicio). Ganancia: un par comprometido puede ejecutar, pero no puede llevarse las cuentas.
- **rust-core/src/llm_gateway.rs + rust-core/src/provider_catalog.rs + rust-core/src/quota_guard.rs**: la idea del **Gateway con enrutado, contabilidad de uso y cuotas dentro del servidor** es la misma que el llm_gateway.rs de MegaDaemon; el valor a tomar es que el servidor es el único que conoce el uso, y las maquinas remotas no llevan su propia contabilidad.
- **rust-core/src/gates.rs + rust-core/src/mcp_control.rs**: la idea del **caso de inyeccion en el dock de aprobaciones** es directamente aplicable: los gates de MegaDaemon deben probarse con contenido hostil en el campo de la petición de aprobación, no solo con entradas limpias.
- **rust-core/src/webui.rs + rust-core/src/cockpit_server.rs**: la idea de **verificar el artefacto empaquetado** (recursos, esquema URI, almacenamiento) aplica al empaquetado de la Web UI de MegaDaemon, que es Tauri: un smoke test sobre el paquete detectaria los fallos que no aparecen en desarrollo.
- **rust-core/src/antigravity_bridge.rs + rust-core/src/agyshim.rs**: la idea del **runtime propio, aislado, con sus propias credenciales y sin leer las del sistema** es la que ya aplica MegaDaemon con Antigravity, y conviene dejarla escrita como invariante explícita.
- **rust-core/src/logs.rs + rust-core/src/telemetria.rs**: la idea de la **rotacion de log a 16 MiB** y de negarse a ejecutarse elevado son detalles de operación baratos y valiosos.

**Puerto directo:**

- `crates/noli-client/src/transport/mesh.rs` (`MeshTunnel`) -> `rust-core/src/mesh.rs`.
- `app/scripts/appimage-media-probe.c` (`title_changed`) -> `rust-core/src/llm_gateway.rs`.
- `app/scripts/approval-dock-scenario.ts` (`readApproval`) -> `rust-core/src/gates.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Estado 0.1.1, muy temprano**: el propio README avisa "an early public release. Expect rough edges"; las firmas de macOS sin notarizar y las de Windows sin firmar hacen que la instalación sea una friccion real.
- **Enorme superficie**: 4112 ficheros, con 1822 vendorizados; el build exige Rust, Bun, CMake, libclang, Go y NASAM. Trasplantar ideas a MegaDaemon es viable; trasplantar el repo no.
- **Dependencia fuerte del OMP y de su puente**: el modelo de runtime embebido y el protocolo propio atan el proyecto a un upstream concreto.
- **El "Mesh" es una superficie de ataque sería**: controlar maquinas remotas por red privada, con sincronización opcional, es la parte que más conviene auditar antes de inspires.
- **Sondas de UI en C**: fascinating pero frágil (dependen del WebKit empaquetado y de colores exactos); hay que recalibrarlas en cualquier cambio de tema.
