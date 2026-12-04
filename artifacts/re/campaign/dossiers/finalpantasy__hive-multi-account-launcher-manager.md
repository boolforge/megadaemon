# finalpantasy/hive-multi-account-launcher-manager

- URL: https://github.com/finalpantasy/hive-multi-account-launcher-manager
- License: PolyForm-Noncommercial-1.0.0 | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 44 files

## Que es
"Hive": un launcher/gestor de **múltiples cuentas** para Windows. Corre varias cuentas de Claude Desktop y Claude Code, más OpenAI Codex, en paralelo desde una sola app de bandeja. Muestra los límites de uso de cada cuenta, cambia de cuenta con un clic, y te avisa cuando un chat termina o necesita una respuesta.

## Stack
Rust puro, Windows (Windows 11 + Claude Desktop de la Microsoft Store). UI de bandeja (Windows). Lee los **logs de sesión de Codex** bajo `~/.codex/sessions` para traer a Codex a la misma lista. Persistencia: `hive.json`, log y cachés **junto al ejecutable**. Costes estimados con las tarifas públicas de la API de OpenAI. Modo `--demo` con datos de muestra.

## Arquitectura
- `src/` (44 ficheros en total) — comandos: `--hook-entry` (genera las entradas de hook de Claude Code para pegar en `settings.json`), `--event codex` (notificador de `~/.codex/config.toml`), `--doctor` / `--doctor --fix-codex` (diagnóstico y reparación del setup).
- **Perfil por cuenta**: la primera cuenta usa el perfil normal de Claude Desktop; cada cuenta adicional recibe su propia carpeta bajo `%USERPROFILE%\ClaudeProfiles` y su propia ventana.
- **Integración por hooks**: los eventos de Claude Code y los avisos de Codex llegan al proceso mediante hooks configurados en `settings.json` y `~/.codex/config.toml`.
- **Alertas**: tarjetas en una esquina y monitor configurables, con "abrir chat", descartar, posponer una hora o silenciar ese chat.
- **Dashboard**: coste, tokens, modelos, proyectos y horas activas por cuenta; chats con más tokens de la semana.

## Las tres mejores ideas
1. **"Use next": etiquetar la cuenta cuyo reset semanal es más próximo** (marcado en el README como "Use next"). *Por qué es buena*: gestión de recursos por *fecha de caducidad*, no por porcentaje restante: las horas que van a expirar sin usarse son el recurso desperdiciado. Es un algoritmo de scheduling de una línea con un efecto real. *Dónde*: la lógica de orden/clasificación de cuentas en `src/`.
2. **Perfil de datos propio por cuenta, con la primera como excepción** (`%USERPROFILE%\ClaudeProfiles`). *Por qué es completa: la primera cuenta usa el perfil normal y el resto obtiene carpeta y ventana propias. *Por qué es buena*: es el patrón de aislamiento de *estado de aplicación* por identidad, que es distinto del aislamiento de credenciales. *Dónde*: el módulo de perfiles/cuentas.
3. **Diagnóstico y reparación automáticos del hook** (`--doctor`, `--doctor --fix-codex`, y el instalador de hooks `--hook-entry` que **genera** el fragmento de `settings.json` en vez de exigirte que lo escribas). *Por qué es buena*: la integración con otro producto se rompe; un comando que verifica y repara hace que el producto sobreviva a los cambios del otro. Para MegaDaemon, que integrará con CLIs de terceros, es un patrón de primera clase. *Dónde*: los subcomandos de `src/` (`hook-entry`, `doctor`).

## Qué podría tomar MegaDaemon
- **Cuentas como recursos con caducidad**: si MegaDaemon gestiona varias credenciales o backends con cuota, etiquetar el que se LIBERA antes es una política de scheduling trivial y valiosa. Punto de integración: el selector de backend del motor de delegación en `rust-core/src/`.
- **Aislamiento de estado por instancia**: cada sesión/agente con su propio directorio de estado, y la primera como caso especial documentado. Punto de integración: el gestor de sesiones de `rust-core/src/`.
- **Comando `doctor`**: un subcomando que verifica la configuración de las integraciones externas y puede repararla. Punto de integración: el CLI de `rust-core/src/` — un `md doctor` que compruebe hooks, credenciales, worktrees y permisos sería muy valioso para un daemon con muchas integraciones.
- **Estimación de coste con tarifas públicas y degradación honesta** ("un modelo sin precio publicado cuenta sólo en tokens"): la Web UI de MegaDaemon debería distinguir "coste estimado" de "tokens sin precio".

### Puerto directo

**Puerto directo:** `src/doctor.rs` (`problems`, `codex_report`, `oldest_stamp`) -> `rust-core/src/doctor.rs`.
**Puerto directo:** `src/queue.rs` (`Job`, `claim_path`, `write_atomic`) -> `rust-core/src/job_queue.rs`.
**Puerto directo:** `src/nudge.rs` (`NOTIFY_MSG`, `MAX_PER_DAY`, `Sent`) -> `rust-core/src/alerts.rs`.
**Puerto directo:** `src/launcher.rs` (`enqueue`, `run_blocking`, `take_notes`) -> `rust-core/src/subagentes.rs`.

## Riesgos
- **Reutilizacion:** PolyForm-Noncommercial-1.0.0 (source-available, no OSI). **Puerto con condiciones**: hay que leer el fichero LICENSE antes de portar; el uso comercial o competidor esta restringido.