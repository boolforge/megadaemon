# Exslayder/synapse

- URL: https://github.com/Exslayder/synapse
- License: MIT | Language: Rust (Tauri 2) + HTML/CSS | Stars: 2 | Last push: 2026-11-28
- Size: 37 files, 3,4 MB

## Que es
App de escritorio para Windows que mantiene **Gemini, ChatGPT, Claude y Grok en ventanas de navegador separadas** y conduce su tráfico por tu propio servidor **DNS-over-HTTPS** o por una VPN **VLESS/Reality**. Cada sitio corre en su propio perfil de navegador, así que cookies y caché no se cruzan. El tráfico siempre pasa por `127.0.0.1` y el proxy local decide la ruta. El público: quien usa varios asistentes y quiere que cada uno salga por su propio camino, sin mezclas.

## Stack
Tauri 2: backend Rust en `src-tauri/src/`, interfaz HTML/CSS renderizada con WebView2. `docs/`, `SECURITY.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `package.json` sólo para el front.

## Arquitectura
- `src-tauri/src/proxy.rs` — el proxy local: `TunnelRoute`, `start`, `is_direct`, `system_ips`, `resolve_host`, `handle`, `relay`, `connect_any`.
- `src-tauri/src/doh.rs` — el resolutor: `DohResolver`, `Endpoint`, `CacheEntry`, `Settings`, `configure`, con caché de respuestas y repliegue al DNS del sistema.
- `src-tauri/src/tunnel.rs` — el túnel: `VlessConfig`, `parse_link`, `xray_config`, `is_hex`, `is_uuid`, `is_safe_host`, `secret_path`, `secret_exists`.
- `src-tauri/src/main.rs` — `DohConfig`, `TunnelConfig`, `Site`: por sitio se puede elegir entre DNS del sistema, DoH o VPN.

## Las tres mejores ideas
1. **Un perfil de navegador por servicio: cookies y cachés no se cruzan.** La idea: **aislar la sesión por destino**, que es lo que un agente que gestiona muchas cuentas necesita para no mezclar estados. Dónde vive: el diseño de `src-tauri/src/proxy.rs` y la configuración por `Site`.
2. **La ruta se elige por sitio y "directo" es una ruta explícita.** `proxy.rs` (`TunnelRoute`, `is_direct`, `system_ips`) y `main.rs` (`Site`): cada destino tiene su ruta (DoH, VPN o directa) y esa decisión es visible. La idea: **no hay una "ruta por defecto" implícita; la ruta es un dato por destino**. Dónde vive: `src-tauri/src/proxy.rs`.
3. **La configuración del túnel se valida antes de usarse.** `tunnel.rs` (`is_hex`, `is_uuid`, `is_safe_host`, `secret_path`, `secret_exists`): un enlace mal formado o un host sospechoso se rechazan antes de tocar la red. La idea: **validar la entrada de configuración en el borde**. Dónde vive: `src-tauri/src/tunnel.rs`.

## Qué podría tomar MegaDaemon
- **La ruta del tráfico es un dato explícito por destino.** `rust-core/src/antigravity_endpoint.rs`, `antigravity_gateway.rs` y `llm_gateway.rs`: que cada proveedor declare su ruta (directo, proxy, DoH) y que la UI lo muestre convertiría la "honestidad del gateway" en algo verificable por el usuario. Concreto: `rust-core/src/antigravity_endpoint.rs` + `rust-core/src/webui.rs`.
- **Validar la configuración en el borde.** Concreto: `rust-core/src/config_efectiva.rs` + `auto_config.rs`.
- **Aislamiento de sesión por destino en el móvil.** Concreto: `rust-core/src/movil/` (perfiles de app por servicio).


**Puerto directo:** `src-tauri/src/proxy.rs` (`TunnelRoute`, `is_direct`, `system_ips`, `resolve_host`, `relay`) -> `rust-core/src/antigravity_endpoint.rs` (la ruta del tráfico es un dato explícito por destino).

**Puerto directo:** `src-tauri/src/doh.rs` (`DohResolver`, `Endpoint`, `CacheEntry`, `configure`) -> `rust-core/src/llm_gateway.rs` (resolutor con caché de respuestas y repliegue al DNS del sistema).

**Puerto directo:** `src-tauri/src/tunnel.rs` (`VlessConfig`, `parse_link`, `is_hex`, `is_uuid`, `is_safe_host`, `secret_path`) -> `rust-core/src/config_efectiva.rs` (validación de la configuración en el borde, antes de tocar la red).

**Puerto directo:** `src-tauri/src/main.rs` (`DohConfig`, `TunnelConfig`, `Site`) -> `rust-core/src/webui.rs` (la ruta por sitio es visible y editable por el usuario).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Uso de VPN/proxy**: en algunos entornos es una técnica de evasión; en entornos corporativos es una política que puede incumplir. La idea es válida (control de ruta explícito) pero su implementación debe revisarse en el contexto de despliegue de MegaDaemon.
- **Producto diminuto y reciente**: 2 estrellas, 37 ficheros, Windows-only con WebView2; la parte interesante es el modelo de "ruta por sitio", no el código.
- **Dependencia de xray/VLESS**: una dependencia binaria externa con su propio ciclo de versiones; en MegaDaemon, `rust-core/src/self_update.rs` y `signing.rs` aplican.
- **Sin tests**: no hay banco de pruebas; la corrección del proxy no es verificable desde el repo.
