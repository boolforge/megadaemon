# Waizor1/ai-exit-guard

- URL: https://github.com/Waizor1/ai-exit-guard
- License: unknown (sin fichero de licencia declarado en la API) | Language: Swift (app macOS) + Go (backend) + Python (parcheador) | Stars: 0 | Last push: 2026-12-03
- Size: 185 files (árbol HEAD; 76 en raiz, 46 en backend/, 25 en packaging/, 16 en windows/)

## Que es
Aplicación de barra de menu para macOS (y exe para Windows) que enruta Claude, ChatGPT y Google Antigravity a través del proxy o SOCKS5 que elija el usuario, y muestra el estado de cada servicio y de la IP de salida.
Incluye un **kill-switch**: si la comprobación confirma un riesgo alto o cambia la IP fijada, cierra los tuneles de ese servicio; y un modo por defecto "solo proxy" en el que la comprobación diagnostica no interrumpe las sesiones.
Además incluye un **parche de Antigravity** (parchea el binario Mach-O y lo vuelve a firmar ad-hoc, con copia .agybak), un reenviador DNS-over-TLS con DoT y un detector de MCP públicos que enruta sus hosts con reglas temporales de tres minutos.
Va dirigido a quién necesita que su trafico de IA salga por una IP concreta (geolocalizacion, cuota, redes corporativas) sin tocar la configuración de cada aplicación.

## Stack
- **Swift** para la app macOS (Connections.swift, ExitHistory.swift, GuardRules.swift, KillSwitch.swift, MCPDNS.swift, Panel.swift, ProxyClient.swift, Recommendation.swift, RuntimePAC.swift) con un helper privileged instalado desde un PKG.
- **Go 1.26.3** para el backend de routing (backend/ con 46 ficheros).
- **Python 3** para el parcheador de Antigravity en macOS, descargado a ~/Library/Application Support/AI Exit Guard/antigravity, con caida automática al motor embebido si la descarga falla.
- Compilación con build.sh, con modos --release (Developer ID + notarizacion), --app-update, --local-install y --local-update (firma personal con GUARD_LOCAL_CERT_SHA1 y GUARD_LOCAL_KEYCHAIN).
- Tests: go test -race ./... y un test de aceptación en Python (tests/check_red_relay.py) que verifica con un servidor local que un resultado rojo cierra la conexión ya abierta, que las nuevas reciben rechazo y que una comprobación verde completa restaura el acceso.
- Credenciales en el Llavero de macOS o DPAPI en Windows.

## Arquitectura
- **GuardRules.swift** mantiene las listas de hosts: legacyHosts (claude.ai, anthropic.com, chatgpt.com, api.openai.com...) y hosts, que incluye los hosts de Antigravity y los de Google (aicode.googleapis.com, cloudcode-pa.googleapis.com, jetski-webchannel...).
- **KillSwitch.swift** mantiene un estado persistido (DirectRouteLock) y lo verifica comprobando que todos los hosts resuelven localmente; usa un contador de revisión para descartar resultados asincronos obsoletos.
- **ExitHistory.swift** guarda las visitas por host con una ventana de 15 minutos y una retencion de 30 dias, y expone known(host, ip) para saber si una IP fue aprobada o si hubo cambio (switched).
- **RuntimePAC.swift** consulta SCDynamicStore para detectar VPN activa (prefijos de interfaz utun, ppp, ipsec) con cache de 8 segundos y guardia de comprobación en vuelo.
- **MCPDNS.swift** abre un socket local de reenvio DNS-over-TLS y mantiene un epoch y un operation UUID por operación, con reintento y suspension.
- **ProxyClient.swift** codifica las credenciales del proxy como componente URI, con una implementación propia de escape de userinfo porque las versiones de Foundation difieren en el treatment del carácter dos puntos.
- **Recommendation.swift** traduce el veredicto a tres niveles (clear, caution, avoid) con icono y color, y genera el icono de la bandeja.
- El backend Go resuelve las comprobaciones y el patcher de Python modifica language_server.

## Las tres mejores ideas
1. **Reglas temporales que expiran y verificaciones de TTL con degradacion explícita.** El README describe el kill-switch con una distincion clara: un fallo transitorio de comprobación permite seguir usando el tiempo restante de la resolución anterior; cuando ese plazo expira, Guard espera una evaluación nueva antes de dejar pasar trafico. El detector de MCP trabaja con el mismo esquema: si dos conexiones consecutivas fallan antes del TLS, se verifica la dirección vía DNS cifrado de Cloudflare y se comprueba el certificado contra la IP obtenida, y la regla temporal que se crea dura como maximo tres minutos. *Por que es buena:* un guard que se bloquea a si mismo por un fallo de red es un guard inservible; TTL + gracia + expiracion es el patrón correcto. *Donde esta:* KillSwitch.swift (revisión y verificación local), ExitHistory.swift (ventana de 15 minutos y retencion de 30 dias) y el bloque de MCP públicos del README y de MCPDNS.swift.
2. **Descubrimiento de MCP públicos leyendo las configuraciones de las herramientas y contrastandolas con un catálogo firmado en el binario.** Guard lee las direcciones HTTPS de los servidores MCP de Codex, Claude, Gemini, Antigravity y OpenCode, y solo automáticamente las que coinciden **exactamente** con nombres públicos del catálogo incluido en la compilación (actualizado por el desarrollador desde el registro oficial); quedan fuera los nombres locales, las direcciones privadas, las reglas de DNS corporativo y las entradas del fichero hosts. *Por que es buena:* resuelve el problema real de "el MCP local no debe salir por el proxy de IA" sin configuración manual y sin falsos positivos. *Donde esta:* MCPDNS.swift y el apartado "Public MCP en Mac" del README.
3. **El patch de Antigravity con copia de seguridad y re-firma explícita, separado de la funcionalidad de proxy.** El parche solo modifica la copia local de la aplicación, no toca proxy, rutas ni comprobaciones; "Restaurar" devuelve el original desde la copia .agybak contigua al binario; en macOS se re-firma el bundle ad-hoc (por eso macOS pide permiso de App Management una vez) y el parche se pierde tras una auto-actualizacion de Antigravity, por lo que hay que reaplicarlo. *Por que es buena:* separa el parcheo binario del plano de red, con restauracion y con el aviso honesto de que una actualizacion upstream lo invalida. *Donde esta:* el bloque "Patch Antigravity" del README y el motor del parche (integrado en guard-core.exe en Windows; descargado en macOS).

Extra: la **detección de VPN por prefijo de interfaz** con cache corta (8 s) y guardia de "comprobación en vuelo" evita tanto el uso obsoleto como la reentrada.

## Qué podría tomar MegaDaemon
- **rust-core/src/antigravity_bridge.rs + rust-core/src/antigravity_clone.rs + rust-core/src/antigravity_fake_so.rs**: la idea del **parche con copia de seguridad local (.agybak) y restauracion en un boton** es la misma familia que lo que MegaDaemon ya hace con el endpoint de Antigravity. Concreto: en antigravity_intel.rs se podría registrar, junto al parche, una copia del original y su hash, de modo que el estado "parcheado" sea verificable y reversible, y que el daemon avise cuando una actualizacion upstream lo invalida.
- **rust-core/src/antigravity_intercept.rs + rust-core/src/sqlite_mitm.rs + rust-core/src/proto_regen.rs**: la idea del **trafico del agente separado del trafico de la app**, con reglas temporales que expiran, es directamente aplicable al intercept/mitm de MegaDaemon: las reglas de enrutado o de captura deberían tener TTL y no ser permanentes.
- **rust-core/src/aegis.rs + rust-core/src/root_hide.rs + rust-core/src/antispam.rs**: la idea de la **verificación de identidad de un host por dos vias independientes** (comparar la dirección resuelta con un catálogo known-good y comprobar el certificado contra esa IP) encaja con el módulo de gates: verificar que un destino es el esperado, en vez de confiar en el nombre.
- **rust-core/src/secretos.rs + rust-core/src/cert_vault.rs**: la idea de la **credencial del proxy protegida por el almacen del sistema** (Llavero en Mac, DPAPI en Windows) con el patrón de "modo portable vs. almacen del sistema" (config.rs de AiPatch es el mismo eje) es directamente aplicable a las credenciales de proxy de MegaDaemon.
- **rust-core/src/diagnostico.rs + rust-core/src/doctor.rs**: la idea del **veredicto de tres niveles con TTL** (clear, caution, avoid) es un modelo de salida bueno para el panel de estado: en lugar de un booleano, un nivel de riesgo con color y texto de accion.

**Puerto directo:**

- `ExitHistory.swift` (`prune`) -> `rust-core/src/antigravity_bridge.rs`. (reimplementar: no hay permiso de copiar)
- `internal/mcpdns/discover.go` (`Discover`) -> `rust-core/src/antigravity_intercept.rs`. (reimplementar: no hay permiso de copiar)
- `antigravity_patch.go` (`antigravityApplyUpdate`) -> `rust-core/src/aegis.rs`. (reimplementar: no hay permiso de copiar)

## Riesgos
- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.
- **Zona etica y de condiciones muy sensible**: el parche de Antigravity manipula un binario de Google para retirar una restricción de acceso a la cuenta. Documentar la idea no la legitima: MegaDaemon debe decidir explícitamente si entra en su roadmap.
- **Requiere privilegios de sistema**: helper privilegiado, reglas de DNS y de redireccion del sistema; un fallo de esos cambios puede dejar el equipo sin ruta de salida. Es el componente más peligroso del lote.
- **Multi-plataforma a medias**: la app es macOS y el exe de Windows; el backend Go y el parcheador Python son piezas distintas con contratos implicitos.
- **Dependencia de APIs externas fragility**: DoT hacia 8.8.8.8/1.1.1.1, DNS cifrado de Cloudflare y la verificación de certificados; sin connectivity la verificación no se puede hacer y solo queda la gracia por TTL.
