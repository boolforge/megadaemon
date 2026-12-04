# Mmore35/hotpl8

- URL: https://github.com/Mmore35/hotpl8
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-25
- Size: 288 files

## Que es

Monitor de limites de uso y selector de cuentas para Claude Code y OpenAI Codex. Lee los limites de 5 horas y semanales de cada cuenta de Claude (Pro, Max, Ultra) y de ChatGPT/Codex (Plus, Pro) que tengas iniciada, los muestra juntos en un dashboard de terminal, y elige la cuenta que todavia tiene margen. Luego puede cambiar Claude Code a esa cuenta, arrancar Codex en ella, y continuar una conversacion que se detuvo por limite de cuota. Windows y macOS. Es el mas orientado a "policy" de la familia quota-dashboard: no solo muestra, decide y explica.

## Stack

Rust en el directorio native/ con un nucleo numerico propio (native/src/num.rs, native/src/time.rs) y un dashboard de terminal renderizado a mano (native/src/dashboard.rs). Scripts PowerShell y cmd en la raiz (get.ps1, continue.ps1, audit-codex.ps1) y scripts/ multiplataforma. Shell nativo de PowerShell como canal de instalacion, con PSScriptAnalyzerSettings.psd1. Un esquema JSON versionado para la API de agente (agent-api.schema.json) y un servidor MCP local por stdio (hotpl8 mcp). Documentacion amplia en docs/ (provider-overview.md, plans/automatic-continue.md, agent-api.md) y en data/ y examples/. VERSION y CHANGELOG.md. MIT.

## Arquitectura

- native/src/ps.rs - el puente a PowerShell: Props, O, V, R, Stop, Detail, con io, reported, failure_code, state_file, place, said, thrown. Delega la lectura real a las herramientas del proveedor y traduce errores de PowerShell a tipos.
- native/src/dashboard.rs - el render del dashboard: Line, Live, Paint, View, Frame, Quota, con moving, spans, row, edged, age, recent, span_text, reset_text. El dashboard es una maquina de pintar frames, no un print de texto.
- native/src/quota (integrado en dashboard.rs y claude_tick.rs) - las barras "Available now": Claude Pro 1, Max 5, Ultra 10; Codex Plus 1, Pro 5x 5, Pro 20x 20, expresados en semanas del plan pagado mas pequeno. Un plan grande cuenta mas que uno pequeno, en la misma barra.
- native/src/route.rs - la politica de eleccion: Route, Reading, Started, Seen, Lab, con decision, connected, chosen, answered, spelled, asked_line. Deja constancia de por que se eligio una cuenta.
- native/src/claude_tick.rs - la observacion y el "warming": Request, Collected, Dead, Marks, Lab, Told, con warm_min_7d_for, stale_quarantine_s, quarantine_stale, projection. Las lecturas rancias se ponen en cuarentena y no cuentan.
- native/src/agent.rs - la capa para agentes: Refusal, Row, con agent_pause y read_policy. Un agente puede pedir pausa.
- native/src/codex_read.rs - la lectura de Codex: Account, Auth, Asked, HomeRead, Search, Said, con named_files, program, member, subscription_address.
- native/src/time.rs y native/src/num.rs - aritmetica propia: ZoneRules, Tm, Span, Dto, leap, days_in_month, days_before; Dec con pow10, drop_digits, mul, aligned. Sin cronologia ni bigdecimal de terceros, con aritmetica decimal exacta para no errar en los calculos de quota.

## Las tres mejores ideas

1. **La decision se explica, no solo se ejecuta.** native/src/route.rs -> decision, chosen, answered, spelled, asked_line, y el comando hotpl8 explain imprime las razones de la ultima eleccion. Un selector automatico de cuentas que no puede justificar su eleccion es una caja negra; elREADME lo convierte en un requisito de primera clase.
2. **Las lecturas rancias se ponen en cuarentena, no se interpolan.** claude_tick.rs -> stale_quarantine_s y quarantine_stale, mas la proyeccion (projection) separada. La decision de "quien tiene margen" deja de depender de un dato viejo que se presenta como fresco. Aplicabilidad directa a quota_guard.rs de MegaDaemon.
3. **La barra pondera el plan, no cuenta cuentas.** El "Available now" poolea todas las cuentas legibles y las pondera en semanas del plan pagado mas pequeno (Pro=1, Max=5, Ultra=10), con una extension tramada para el siguiente refill en 24 horas. Es una forma elegante de responder "cuanto trabajo me queda" en una sola metrica.

## Qué podría tomar MegaDaemon

- rust-core/src/quota_guard.rs: el modelo de ponderacion por plan y la cuarentena de lecturas rancias son dos mejoras directas al guard de cuota.
- rust-core/src/provider_retry.rs + rust-core/src/agent_motor.rs: el patron de "decision con razon registrada" (explain) es lo que un motor de delegacion necesita cuando decide a que proveedor o que agente enrutar.
- rust-core/src/agent-api equivalent (el MCP de MegaDaemon: mcp_server.rs): el repo expone hotpl8 agent (JSON versionado) y hotpl8 mcp (servidor stdio) para que los agentes consulten la disponibilidad de cuentas. Es el mismo contrato que MegaDaemon deberia exponer para su catalogo de proveedores.
- rust-core/src/telemetria.rs: la aritmetica decimal propia (native/src/num.rs) y la cronologia con reglas de zona (native/src/time.rs) son un buen recordatorio: las cuotas se calculan en dinero y tiempo, y no conviene hacerlos con aritmetica flotante.

Ganancia: seleccion de proveedor con razon explicable, lecturas de cuota con control de vigencia, y una metrica unica de "cuanto me queda" que pondera el plan real.

**Puerto directo:**
- `native/src/ps.rs` (`io, reported, failure_code) -> `rust-core/src/quota_guard.rs`
- `native/src/dashboard.rs` (`moving, spans, row) -> `rust-core/src/provider_retry.rs`
- `native/src/route.rs` (`bound, named, decision) -> `rust-core/src/telemetria.rs`
- `native/src/claude_tick.rs` (`warm_min_7d_for, stale_quarantine_s, quarantine_stale) -> `rust-core/src/telemetria.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia fuerte de herramientas externas**: la lectura de cuotas viene de claude-swap y del Codex app-server. Si esos cambian, esto se rompe. La app lo asume explicitamente ("percentages and reset times reported by the provider, not estimates").
- **"Calentar" cuentas consume cuota** (warm_min_7d_for): una funcion que gasta cuota del usuario para Improving la seleccion. Debe ser opt-in y explicita; en MegaDaemon nunca por defecto.
- **Continuar conversaciones tras un limite**: "Automated message: continue." reinyecta un mensaje en un flujo que se detuvo por cuota. Es una automatizacion que puede duplicar trabajo; exige idempotencia.
