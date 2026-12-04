# HolyLightRU/HolyZapret

- URL: https://github.com/HolyLightRU/HolyZapret
- License: GPL-3.0 | Language: Rust | Stars: 41 | Last push: 2026-12-02
- Size: 203 files

## Que es

Un lanzador de Windows para eludir bloqueos de internet (Discord, YouTube, Telegram, Roblox) basado en el proyecto original Zapret, pero con un motor propio escrito en Rust llamado **RayOfLight**. Todo en una ventana, sin consola. El motor selecciona la tecnica de elusion por sitio, comprueba los sitios, reparte la conexion al movil, y ofrece proxy para ChatGPT y otros servicios. El README esta en ruso y documenta con mucho detalle el comportamiento del motor, lo que hace de este dosier casi una especificacion.

## Stack

- **Rust** (131 .rs) en dos partes: launcher/rayoflight/ (el motor, con su propio crate) y launcher/src/ (la app).
- **Motor (launcher/rayoflight/src/)**: packet.rs, tls.rs, dns.rs, windivert.rs (captura con WinDivert), quic.rs, qwatch.rs, tunnel.rs, warp.rs, gateway.rs, hotspot.rs, guard.rs, meter.rs, procs.rs, ports.rs, profiles.rs, problem.rs, run.rs, svc.rs (servicio), sim.rs (simulador), vtest.rs y vtries.rs (banco de pruebas), activity.rs, bgcheck.rs, desync.rs, lists.rs, watch.rs, ws.rs, guard.rs.
- **Flujos (flows/)**: confirm.rs, freeze.rs, names.rs, quicflow.rs, quicsite.rs, store.rs, trace.rs, udpauto.rs, videotcp.rs: **un modulo por tecnica de elusion**.
- **UI (launcher/src/app/)**: 20+ modulos de UI (home_ray, ray_ui, sites_tab, lists_tab, tg_ui, tools_tab, diag_tab, problem_ui, removal_ui, share_ui, phone_tab, spot_ui, picker_tab, flyout, crash_ui, confirm, appcheck_ui).
- **Binarios**: bin/ con los .bin de captura (tls_clienthello, quic_initial), WinDivert.dll y .sys, HolyZapret.exe.
- **Listas**: exp-list/ con listas de IPs por servicio (discord, telegram, google, cloudflare) y versiones de usuario.

## Arquitectura

- launcher/rayoflight/   el motor: captura (windivert), paquetes (packet), TLS, DNS,
-                        QUIC, flujos por tecnica (flows/), memoria de lo que funciona
-                        (flows/store.rs), vigilancia (qwatch, watch, bgcheck),
-                        simulador (sim.rs) y banco de pruebas (vtest.rs, vtries.rs)
- launcher/src/          la app: pestanas por dominio (sitios, listas, herramientas,
-                        diagnostico), UI de problemas y de retirada, reparto al movil
- bin/, exp-list/        los artefactos y las listas

## Las tres mejores ideas

### 1. El motor que SE AUTOTUNEA: si el sitio no responde dos veces, prueba otra tecnica y la recuerda

**La idea.** El motor observa tres hechos por sitio: respondio, reinicio la conexion, o se quedo mudo. **Si el sitio no responde dos veces seguidas, el motor prueba otra tecnica y memoriza la que funciona para ese sitio.** Mientras los programas estan mudos, el motor **comprueba esos sitios en segundo plano** por su cuenta (bgcheck.rs, qwatch.rs).

**Por que es buena.** Es un sistema de **ensayo y error con memoria**, y la memoria es por sitio, no global. Es exactamente el patron que necesita un motor de delegacion: cuando una cuenta falla dos veces con un proveedor, se prueba otra via y se recuerda cual funciona para ese tipo de tarea.

**Donde esta.**
- launcher/rayoflight/src/flows/store.rs (la memoria por sitio)
- launcher/rayoflight/src/bgcheck.rs y qwatch.rs (la comprobacion en segundo plano)
- launcher/rayoflight/src/flows/trace.rs y confirm.rs (la observacion de lo que hace el sitio)
- El README, seccion "Самоподстройка"

### 2. La memoria de lo que funciona se PROPAGA a los vecinos

**La idea.** "A successful technique is remembered not only for the site, but also for its neighbours by domain and by server, and next time the engine tries the technique that most often rescued other sites. New sites on familiar servers open immediately, without enumeration." Es decir: hay una memoria por sitio, otra por servidor, y una regla de **prioridad por frecuencia de exito**.

**Por que es buena.** Convierte un aprendizaje en un sistema de decision con tres niveles de generalizacion (sitio, dominio, servidor) y una metrica (con que frecuencia esa tecnica funciono). Es un aprendizaje con respaldo y medida, no un conjunto de reglas fijas.

**Donde esta.**
- launcher/rayoflight/src/flows/store.rs (la memoria y la priorizacion)
- launcher/rayoflight/src/flows/names.rs (la estrategia de nombres alternos por sitio y vecino)
- launcher/rayoflight/src/vtries.rs (los intentos y su contabilidad)

### 3. Un simulador y un banco de pruebas del motor, con el motor como codigo testeable

**La idea.** El motor tiene sim.rs (un simulador) y vtest.rs/vtries.rs (un banco de pruebas con los intentos). La idea es que la parte logica (que tecnica funciona en que caso, como se decide, que se recuerda) se pueda **probar sin capturar paquetes de verdad**, porque la captura con WinDivert requiere Windows, privilegios de administrador y un entorno real.

**Por que es buena.** Separa la politica de su mecanismo. Es el mismo principio que la biblioteca de gates de MegaDaemon (crates/gates/, sin dependencias, se ejecuta antes del build grande): **la logica que decide se puede ejercitar en segundos, sin el entorno caro**.

**Donde esta.**
- launcher/rayoflight/src/sim.rs (el simulador)
- launcher/rayoflight/src/vtest.rs y vtries.rs (el banco de pruebas y la contabilidad de intentos)
- launcher/rayoflight/src/problem.rs y guard.rs (la deteccion de problemas y el guard del motor)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/delegate.rs + rust-core/src/provider_retry.rs + rust-core/src/provider_catalog.rs + crates/gates/.**

1. **La memoria de "que cuenta funciona para que tipo de tarea", propagada por proveedor.** delegate.rs ya tiene un EWMA de calidad por cuenta (la idea ya existe, a medias). La idea de RayOfLight la completa en tres niveles: **por cuenta concreta, por proveedor (que familia de cuentas suele funcionar para esta clase de tarea), y por tipo de tarea**. Con una metrica de frecuencia de exito, el enrutado deja de ser "prefiere la cuenta gratuita adecuada" y pasa a ser "usa lo que funciono". Y la regla de "si falla dos veces, prueba otra" es un criterio de failover mas honesto que el actual, que adivina.
2. **La comprobacion en segundo plano de las cuentas que fallan.** bgcheck.rs comprueba en segundo plano los sitios que estan mudos. El equivalente en MegaDaemon: **cuando una cuenta o un proveedor falla, el daemon comprueba periodicamente si ha vuelto, sin que nadie lo pida y sin gastar tokens**, y reactiva esa ruta cuando responde. Esto es exactamente lo que le falta a quota_guard.rs, que hoy solo espera a reset_at del error del proveedor.
3. **La logica de decision, separada del mecanismo y con simulador.** El motor de delegacion de MegaDaemon es codigo que decide y que ademas ejecuta. La idea: **extraer la politica de enrutado a un modulo puro, con un simulador (un conjunto de escenarios: cuota agotada, 429, timeout, respuesta corrupta) y un banco de pruebas**, de manera que se pueda comprobar el comportamiento sin llamar a ningun proveedor. Con un gate en crates/gates/ que verifique que el simulador cubre los escenarios declarados, esto cierra el bucle: politica pura + escenarios + gate.

**Extra reutilizable:** la idea de "el motor elige una tecnica distinta por sitio y la recuerda" tiene un equivalente perfecto en el ambito de MegaDaemon: **la tecnica de reintento por proveedor**. Un 429 con cabecera de reintento se maneja distinto de un 429 sin cabecera, un timeout distinto de un stream cortado a la mitad, y un 401 distinto de un 403. Hoy provider_retry.rs trata eso como un caso; la idea es tratarlo como una **estrategia por proveedor, memorizada y priorizada**.

**Puerto directo:**

- `launcher/rayoflight/src/flows/store.rs` (`store`) -> `rust-core/src/delegate.rs`.
- `launcher/rayoflight/src/bgcheck.rs` (`bgcheck`) -> `rust-core/src/quota_guard.rs`.
- `launcher/rayoflight/src/sim.rs` (`sim`) -> `crates/gates/`.
- `launcher/rayoflight/src/flows/confirm.rs` (`confirm`) -> `rust-core/src/agent_motor.rs`.

## Riesgos

- **Licencia GPL-3.0**: el fichero se puede copiar, pero el **conjunto enlazado queda copyleft** (la GPL no tiene la clausula de red de la AGPL, pero el enlazado sigue siendo copyleft): hay que decirlo en la licencia del daemon. Veredicto de puerto: directo, con esa salvedad.
- **41 stars, sin topics, en ruso**: la documentacion (que es la parte mas valiosa) esta en ruso; esta tanda no la ha traducido, de modo que las citas del README son del original. La validez tecnica de los metodos de elusion depende del ISP y del momento.
- **Windows + WinDivert + privilegios de administrador**: nada de esto es aplicable a Android. La abstraccion (motor con memoria y simulador) si lo es; el mecanismo no.
- **Empaquetado con binarios .bin y DLL/SYS de WinDivert**: son binarios de terceros incluidos en el repo, con sus propias licencias (THIRD-PARTY-NOTICES.txt). No son copiables.
- **Copyleft**: el motor de launcher/rayoflight/ es GPL-3.0 y el fichero portado a rust-core/src/ conserva su cabecera.