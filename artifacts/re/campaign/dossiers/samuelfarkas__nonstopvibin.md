# samuelfarkas/nonstopvibin

- URL: https://github.com/samuelfarkas/nonstopvibin
- License: MIT | Language: Rust | Stars: 5 | Last push: 2026-12-03
- Size: 722 files

## Que es

Proxy local para macOS y Linux que agrupa tus cuentas de Claude, ChatGPT/Codex y OpenCode Go en "perfiles" separados (trabajo, personal, side-project), muestra cuanto queda de cada limite (5 horas, semanal, por modelo), deja que elijas la politica de enrutado (fill first o round robin) y registra cada request que hacen tus agentes. Powered by CLIProxyAPI. Es, con los otros seis "quota dashboards" del lote, un intento de resolver el mismo problema: varias cuentas y varios limites.

## Stack

Workspace Rust con crates: nsv-core, nsv-domain, nsv-accounts, nsv-agents, nsv-store, nsv-server, nsv-gateway, nsv-net, nsv-files, nsv-shell, nsv-desktop, nsv-testkit y nsv-cli. GUI de bandeja de menu en Rust nativo (muda, ksni, gtk, objc2-app-kit) con frontend React (public/). Seguridad: aes-gcm, minisign-verify, getrandom, y gitleaks.toml / .gitleaks-source.toml para evitar filtrar secretos. tokio + hyper + hyper-util + rusqlite para la red y el almacenamiento. Documentacion en docs/ (providers.md, server.md) y AGENTS.md.

## Arquitectura

- crates/accounts/src/scheduler.rs - el corritmo de cuotas: Timing, Host, Tracked, Next, Cadence, Collection, Track, con due, refresh_quotas, publish_facts. Decide cuando releer cada proveedor y cuando publicar sus hechos.
- crates/accounts/src/quota.rs - lectura de cuotas: QuotaSource, UpstreamRequest, Answer, ParseError, QuotaProvider, Reading, QuotaError, con usable, quota_cooldown y reset_cooldown.
- crates/accounts/src/sign_in.rs - login por proveedor con maquina de estados: SignInOptions, SignIn, State, SandboxSignIn, Target, Progress.
- crates/core/src/pool/owner.rs - el "owner" de un slot de cuenta: Slot, Owner, Reply, Terminate, Command, Start, Interrupt, con run, apply, publish, emit. Es el arbitro entre varias peticiones concurrentes que compiten por una cuenta.
- crates/store/src/db.rs - persistencia: ProfileFact, ProfileFacts, UsagePage, UsageCursor, UsageRange, AuthEntry, AuthSnapshot, con publish_if_stale y publish_facts. Guarda hechos ya publicados para no releerlos.
- crates/server/src/parse.rs - parser estricto del upstream: Invalid, Issues, con check, join, received, wrong_type, object, strict. Rechaza respuestas malformadas en vez de adivinarlas.
- crates/agents/src/setup.rs - conexion de agentes: Connection, ConnectionSource, AgentDirectories, AgentSetup, Installed. Escribe la configuracion del propio Claude Code / Codex / pi y usa un credential helper local para que ninguna key acabe en un fichero de config.
- crates/testkit/src/fake.rs - dobles de prueba: Script, Hold, Knobs, Intercept, Core, FakeCores. Permite simular cuotas y providers sin red.
- crates/cli/src/main.rs - CLI con salida formateada.

## Las tres mejores ideas

1. **Perfiles con pools cerrados: si un perfil no puede servir, la peticion falla, no se derrama a otro perfil.** Es la regla central del producto y esta implementada en crates/core/src/pool/owner.rs (Slot, Owner, apply, publish) junto a la seleccion de cuentas de crates/accounts/src/scheduler.rs. Es una garantia de aislamiento de credenciales y de cuota entre contextos de trabajo, muy relevante para un daemon multi-cuenta.
2. **Hechos publicados con marca de frescura, no lecturas repetidas.** crates/store/src/db.rs -> publish_if_stale y publish_facts: el scheduler decide cuando releer (Cadence, due) y la store guarda lo ya publicado (ProfileFacts) para que la UI no dispare peticiones al proveedor. Patron "cache con control de edad" reutilizable en la UI de MegaDaemon.
3. **El key del agente lo emite un credential helper local, no se escribe en el config del agente.** crates/agents/src/setup.rs -> install, status, restore: la app configura Claude Code, Codex o pi para que consulten la key al vuelo. Es la integracion correcta con herramientas de terceros: no tocas sus ficheros de credenciales.

## Qué podría tomar MegaDaemon

- rust-core/src/api_registry.rs + rust-core/src/api_key.rs: el patron de "el cliente pide la key a un helper local del daemon" encaja con la idea de que MegaDaemon sea el broker de credenciales de los agentes que lanza. Es la pieza que hace que varios agentes puedan compartir cuota sin filtrar keys.
- rust-core/src/quota_guard.rs + rust-core/src/price_table.rs: el modelo de cuotas con ventanas de 5 horas y semanales, cooldowns y lectura desde el propio proveedor es lo queMegaDaemon necesita para no pasarse de limite en su motor de delegacion.
- rust-core/src/coordination.rs / peers.rs: la separacion en perfiles/pools con fallo cerrado (fail-closed, nunca spill-over) es una politica de seguridad aplicable al reparto de trabajo entre los agentes de MegaDaemon.

Ganancia: reparto de cuota entre agentes con garantias de aislamiento, caches con control de edad para no castigar a las APIs, y una unica via de emissio de credenciales.

**Puerto directo:**
- `crates/core/src/pool/owner.rs` (`running, alive, holding) -> `rust-core/src/api_registry.rs`
- `crates/accounts/src/scheduler.rs` (`report, now, signing_in) -> `rust-core/src/api_registry.rs`
- `crates/store/src/db.rs` (`secret_id, accounts_setting, reset_request_setting) -> `rust-core/src/quota_guard.rs`
- `crates/agents/src/setup.rs` (`from_environment, custom, configured) -> `rust-core/src/coordination.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia de una libreria externa**: "Powered by CLIProxyAPI" significa que parte de la funcionalidad (la parte mas delicada) no esta en este repo y hay que auditar alla.
- **Gestion de credenciales de terceros**: login por proveedor, tokens de OAuth, cifrado AES-GCM de los secretos en disco. Riesgo alto de fuga si se replica sin el mismo cuidado (el repo tiene gitleaks, senal de que lo han suffered).
- **Riesgo de condiciones de servicio**: igual que el resto de la familia "subscription to API", automatizar el consumo de una suscripcion personal saltandose sus limites puede violar los ToS del proveedor y provocar revocacion de cuenta.
