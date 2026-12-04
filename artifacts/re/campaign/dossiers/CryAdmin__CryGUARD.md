# CryAdmin/CryGUARD

- URL: https://github.com/CryAdmin/CryGUARD
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 0 | Last push: 2026-12-03T20:51:39Z
- Size: 30 files

## Que es
CryVPN Guard AI: un daemon de Windows (y pf en macOS según el README) que obliga a que Claude, ChatGPT/Codex y GitHub Copilot salgan a internet **sólo a través del VPN**. Mientras la VPN está desconectada, esos servicios quedan bloqueados para cualquier programa (apps, VS Code, terminal, navegador); el resto de internet sigue funcionando normal. Se distribuye como un .exe instalable y una CLI (`cryguard-ctl`) para cambiar de modo.

## Stack
Rust (binarios `gui.rs` y `ctl.rs`, librería común en `lib.rs`), Windows Filtering Platform (WFP) para el filtrado, Inno Setup para el instalador (`windows/res/`, `build.rs`), PowerShell y Python como scripts auxiliares. `windows/Cargo.toml` define el crate. Sin dependencias de red más allá del resolver DNS.

## Arquitectura
- `windows/src/wfp.rs`: la capa de filtrado real (reglas de bloqueo por ruta de salida y por proceso).
- `windows/src/ai.rs`: el catálogo de "qué se bloquea" — redes Anthropic (constantes `ANTHROPIC_V4`/`ANTHROPIC_V6`) y la lista de dominios `DOMAINS` de 21 nombres (Claude, ChatGPT/Codex, Copilot).
- `windows/src/dns.rs`: resolución periódica de los dominios de IA contra 1.1.1.1 y 8.8.8.8 (el DNS del sistema bajo VPN devuelve direcciones falsas) y acumulación en `C:\ProgramData\CryGUARD\resolved.txt`.
- `windows/src/clients.rs`: descubrimiento de binarios de Claude (MSIX en `WindowsApps\Claude_*`, `%LOCALAPPDATA%\AnthropicClaude\app-<version>\claude.exe`, `~/.local/bin/claude.exe`, extensión de VS Code), con re-escaneo cada 5 s porque la carpeta cambia con cada versión.
- `windows/src/state.rs`: estado del guard (on/off, modo, salud de la VPN).
- `windows/src/ipc.rs`: comunicación entre GUI y servicio; `windows/src/incy.rs`: integración con un cliente VPN concreto; `windows/src/net.rs`: utilidades de red.

## Las tres mejores ideas
1. **Resolver por DNS externo y acumular el conjunto de IPs, en vez de confiar en el DNS del sistema.** `windows/src/dns.rs` consulta 1.1.1.1/8.8.8.8 cada 5 minutos porque bajo VPN el resolver del sistema devuelve direcciones falsas; el resultado se va acumulando en `resolved.txt`. Por qué es buena idea: bajo VPN los rangos de IP de los servicios de IA son el único control fiable, y resolver por fuera es lo que hace que el bloqueo funcione en realidad. DÓNDE: `windows/src/dns.rs` + `windows/src/ai.rs` (constante `DOMAINS`).
2. **Modo de dos niveles ("sólo IA" vs "todo") con allow/deny por fichero, y reglas que se pueden cambiar en caliente.** El README define el modo por defecto `claude` (bloquea direcciones de IA y los programas de Claude) y el modo `all` (todo excepto núcleo VPN, LAN, DHCP, DNS y `allow.txt`), con `cryguard-ctl mode all|claude` que aplica el cambio inmediatamente si la protección está activa, y `protect.txt` / `allow.txt` como listas operativas. Por qué es buena: separa "el fallo" (todo se cae) del "el incidente" (sólo la IA se cae), y deja la política en ficheros de texto, no en el binario. DÓNDE: `windows/src/ai.rs`, `windows/src/state.rs`, CLI en `windows/src/bin/ctl.rs`.
3. **Estado visible en un solo icono de bandeja con tres colores semánticos.** Verde = la IA sale por VPN; rojo = protección activa pero no hay VPN; gris = protección desactivada. Por qué es buena: el estado de una política de red complexa tiene que ser legible de un vistazo; tres colores bien elegidos eliminan la necesidad de abrir la ventana. DÓNDE: `windows/src/state.rs` + `windows/src/bin/gui.rs` (el "ojo" de la bandeja).

## Qué podría tomar MegaDaemon
- **Resolución de destinos por DNS externo + caché de IPs**: útil para el interceptor/red de `rust-core/src/antigravity_intercept.rs` y `sqlite_mitm.rs`: cuando el daemon habla con un servicio cuyo DNS está manipulado (típico en un dispositivo con VPN o DNS dinámico), poder resolver la IP real por una vía independiente es la diferencia entre que el proxy funcione o no.
- **Política en dos niveles con listas por fichero para el bloqueo de exfiltración**: `rust-core/src/tool_policy.rs` y `rust-core/src/antispam.rs` podrían aplicar el mismo esquema (modo "sólo dominios permitidos" por defecto + listas `allow.txt`/`deny.txt` editables), que es más auditable que un switch dentro del binario.
- **Estado de política legible de un vistazo**: el patrón de tres estados (activo-sin-VPN / activo-con-VPN / inactivo) es transferible al indicador de estado de los gates en `rust-core/src/gates.rs` y a la Web UI, donde hoy un gate se ve como un booleano y no como un estado compuesto.

- **Puerto directo:** `windows/src/dns.rs` (`resolved.txt [acumulacion de IPs cada 5 min]`) -> `rust-core/src/antigravity_intercept.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `windows/src/ai.rs` (`ANTHROPIC_V4 / DOMAINS`) -> `rust-core/src/provider_catalog.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `windows/src/clients.rs` (`re-escaneo de binarios cada 5 s`) -> `rust-core/src/app_intel.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `windows/src/state.rs` (`estado de tres colores`) -> `rust-core/src/gates.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Solo Windows (pf en macOS según el README, sin código visible)**: el núcleo WFP no es portable a Linux/Android, que es donde vive la mayor parte de MegaDaemon (ADB, Android, Tauri en el móvil). Como mucho se hereda la *idea*, no el código.
- **Dependencia de un VPN concreto**: aunque el README dice que funciona con cualquier cliente en modo TUN, el repo incluye `incy.rs` acoplado a un cliente propio, y el producto se distribuye junto a un bot de Telegram (@CryingVPN_bot). Riesgo de copiar un acoplamiento comercial.
- **Contenido de evasión de red**: aunque la intención es legítima ("garantizar que la IA sale por VPN"), la técnica (resolver fuera del VPN para conocer las IPs reales) es también la base de muchas herramientas de evasión de restricciones. El puerto se limita al patrón de resolución por DNS externo y a las listas por fichero; la variante de evasión de restricciones no entra en rust-core.
