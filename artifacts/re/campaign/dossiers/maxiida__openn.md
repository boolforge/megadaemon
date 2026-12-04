# maxiida/openn

- URL: https://github.com/maxiida/openn
- License: GPL-3.0 | Language: Rust | Stars: 1 | Last push: 2026-11-29
- Size: 569 files

## Que es
Openn: una app de proxy para Mac, simple y bonita, derivada de Clash Verge Rev. La idea de producto, muy explícita en el README: "software como Clash Verge es muy completo, pero un novato que lo abre por primera vez se queda en blanco; mucha gente no necesita todas esas funciones avanzadas, sólo quiere abrir la app, darle a conectar y seguir con lo suyo". Openn reduce la app a: pegar la URL de suscripción, autorizar, probar las líneas, elegir la más rápida, y un único botón de conectar/desconectar; al cerrar la ventana sigue corriendo en segundo plano.

## Stack
Tauri 2 (`src-tauri/`) con frontend web, **basado en mihomo** (Clash) como núcleo. Rust + TypeScript. macOS 11+ para Apple silicon. Distribución como .dmg. Como la app no está notarizada por Apple, el README explica el procedimiento exacto para saltarse el bloqueo de Gatekeeper.

## Arquitectura
- `src-tauri/` — la app Tauri; el núcleo mihomo gestiona los proxies y las reglas.
- `src-tauri/icons/` — iconos, incluido el dock.
- `docs/screenshots/` — capturas; `Changelog.md` y `docs/README_en.md` para la versión inglesa.
- Arquitectura de dos niveles: la app "bonita y simple" por encima, y el motor de proxy estándar (mihomo) por debajo, que hace el trabajo real.

## Las tres mejores ideas
1. **Reducir la superficie visible hasta el mínimo accionable, manteniendo el motor potente debajo** (la tesis del README). *Por qué es buena*: la complejidad real sigue ahí (mihomo, reglas, DNS), pero la primera experiencia es una sola acción. Para MegaDaemon, que tiene muchos backends, gates y modos, esto sugiere una UI de la Web UI con un camino principal de un botón y el detalle bajo demanda. Punto de integración: la capa de presentación de la Web UI de `rust-core/src/`.
2. **La app no está notarizada y el README lo resuelve con instrucciones exactas** (en vez de ocultarlo): "no está roto; hay que ejecutar este comando". *Por qué es buena*: la honestidad operativa con instrucciones concretas. Es un patrón de documentación que MegaDaemon debería aplicar a sus propios problemas de despliegue (el gate de propiedad intelectual lo exige en general). Punto de integración: la documentación de instalación del daemon.
3. **Proceso que sigue vivo al cerrar la ventana** (README: "关掉窗口，Openn 也会继续在后台运行"). Es la diferencia entre una app y un servicio. *Por qué es buena*: el usuario no tiene que pensar en el ciclo de vida. Para MegaDaemon, que ya es un daemon, es un recordatorio de que la UI no debe ser la que controla la vida del proceso. Punto de integración: la separación daemon/UI.

## Qué podría tomar MegaDaemon
- **Un camino principal de un botón en la Web UI**: la acción por defecto de MegaDaemon (lanzar el agente con la configuración por defecto) debería ser un solo clic, con todo lo demás bajo demanda.
- **Instrucciones exactas para los fallos de despliegue**: documentación honesta con comandos concretos.
- **Separar la UI del ciclo de vida del proceso**: la UI no debe ser quien decide si el daemon vive.

### Puerto directo

**Puerto directo:** `crates/clash-verge-draft/src/lib.rs` (`Draft`, `edit_draft`, `apply`, `discard`) -> `rust-core/src/store_manager.rs`.
**Puerto directo:** `src-tauri/src/cmd/verge.rs` (`get_verge_config`, `patch_verge_config`) -> `rust-core/src/doctor.rs`.
**Puerto directo:** `crates/clash-verge-media-unlock/src/lib.rs` (`MAX_CONCURRENT_CHECKS`, `types`, `utils`) -> `rust-core/src/doctor.rs`.
**Puerto directo:** `crates/clash-verge-media-unlock/src/claude.rs` (`check_claude`, `BLOCKED_CODES`) -> `rust-core/src/quota_guard.rs`.

## Riesgos
- **Reutilizacion:** GPL-3.0. **Puerto directo**: el fichero se copia a rust-core conservando su cabecera GPL-3.0; el conjunto enlazado queda copyleft y hay que decirlo en la licencia del daemon.