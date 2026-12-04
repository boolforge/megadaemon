# NousResearch/hermes-agent

- URL: https://github.com/NousResearch/hermes-agent
- License: MIT | Language: Python | Stars: 268082 | Last push: 2026-12-03
- Size: 29294 files

## Que es
El agente auto-mejorable de Nous Research: un daemon agéntico con TUI completa, gateway multi-plataforma (Telegram, Discord, Slack, WhatsApp, Signal, CLI) y —lo más relevante para MegaDaemon— un **bucle de aprendizaje cerrado**: crea skills a partir de la experiencia, los mejora durante el uso, se empuja a sí mismo a persistir conocimiento, busca en sus conversaciones pasadas y construye un modelo del usuario que se profundiza entre sesiones. Corre desde un VPS de 5 USD hasta un clúster GPU.

## Stack
Python (el grueso: `agent/`, `acp_adapter/`, `gateway/`, `tools/`), Node sólo para tooling de empaquetado. Seis backends de terminal (local, Docker, SSH, Modal, Daytona, Vercel Sandbox) más plugins de backend. Integraciones con muchos proveedores vía un catálogo (`acp_adapter/catalog.py`, `acp_adapter/model_catalog.py`). FTS5 para la búsqueda de sesiones, Honcho para el modelado dialéctico del usuario, compatible con el estándar `agentskills.io`.

## Arquitectura
- `agent/` — el núcleo del agente, muy fragmentado por responsabilidad: `agent_init.py` y sus variantes (`agent_init_session.py`, `agent_init_memory_provider.py`, `agent_init_ollama.py`, `agent_init_fallback.py`, `agent_init_compression_notice.py`) para el arranque; `agent_runtime_credentials.py` y `agent_runtime_helpers*.py` para credenciales y ciclo de vida; `auxiliary_client*.py`, `auxiliary_error_policy.py`, `auxiliary_fallback_recovery.py` para el cliente auxiliar y su política de reintentos; `anthropic_adapter.py`, `anthropic_endpoints.py`, `anthropic_message_convert.py`, `anthropic_thinking_policy.py`, `anthropic_thinking_replay.py` para el camino Claude.
- `agent/account_usage.py`, `account_usage_cache.py`, `account_usage_nous.py` — seguimiento de cuota por cuenta.
- `agent/activity_tracking.py` — instrumentación de actividad.
- `acp_adapter/` — el servidor ACP (Agent Client Protocol): `server.py`, `session.py`, `permissions.py`, `edit_approval.py`, `elicitation.py`, `tools.py`, `provenance.py`, `events.py`, más el `gateway_server.py` y `gateway_commands.py`.
- `agent/checkpoints/`, `agent/lsp/`, `agent/monitoring/` — subsistemas auxiliares.

## Las tres mejores ideas
1. **Fragmentación del arranque por facetas con fallbacks explícitos** (`agent/agent_init.py` + los ficheros `agent_init_*.py` uno por uno). En lugar de un `__init__` monolítico, cada capacidad (sesión, proveedor de memoria, Ollama, fallback, aviso de compresión) tiene su propio módulo de arranque y su propio camino de degradación. *Por qué es buena*: un agente que arranca con 30 proveedores y 6 backends falla siempre en algún punto; al aislar cada inicialización en su propio módulo con su propio fallback, se puede garantizar que el agente *siempre* arranca. *Dónde*: `agent/agent_init.py`, `agent/agent_init_fallback.py`, `agent/agent_init_memory_provider.py`.
2. **Política de thinking separada de la conversión de mensajes** (`agent/anthropic_thinking_policy.py` y `agent/anthropic_thinking_replay.py`, separados de `anthropic_message_convert.py`). Decidir *qué bloques de razonamiento* se conservan, se reproducen o se descartan es una política distinta de la traducción de formato, y separarlas permite cambiar una sin romper la otra. *Por qué es buena*: es la diferencia entre un agente que "recuerda" su razonamiento y uno que pierde el hilo entre turnos. *Dónde*: `agent/anthropic_thinking_policy.py`, `agent/anthropic_thinking_replay.py`.
3. **Cliente auxiliar con política de error y recuperación propias** (`agent/auxiliary_client.py`, `agent/auxiliary_error_policy.py`, `agent/auxiliary_fallback_recovery.py`, `agent/auxiliary_health.py`, `agent/auxiliary_call_outcome.py`, `agent/auxiliary_custom_credentials.py`). El agente tiene un "segundo cliente" —el que hace las llamadas de bajo valor (resumir, clasificar, decidir)— con su propia política de reintentos, sus credenciales y su circuito de salud, separado del cliente principal. *Por qué es buena*: el fallo de la llamada auxiliar nunca debe tumbar el turno principal. *Dónde*: `agent/auxiliary_client_registry.py`, `agent/auxiliary_error_policy.py`.

## Qué podría tomar MegaDaemon
- **Gates de arranque**: MegaDaemon debería garantizar que *nunca* queda sin arrancar por un subsistema opcional. Punto de integración: `rust-core/src/` — el módulo de inicialización del daemon. Traducir el patrón "un módulo por capacidad + fallback propio" a Rust con traits: cada inicializador devuelve un `enum` de resultado degradado, y el agregador decide el mínimo aceptable.
- **Motor de auto-mejora**: el bucle cerrado (crear skill → mejorarla en uso → nudges de persistencia → búsqueda de sesiones pasadas → modelo del usuario) es exactamente el motor de auto-mejora de MegaDaemon. El fichero más transferible es `agent/agent_init_memory_provider.py` (abstracción del proveedor de memoria) y `agent/agent_init_memory_provider.py` combined con `agent/activity_tracking.py`: la combinación "tracking de actividad + nudges" es lo que convierte al auto-mejora en algo cerrado y medible. Integración: el módulo de auto-mejora de `rust-core/src/`.
- **ACP como contrato de integración**: si MegaDaemon va a hablar con Claude Code / Codex / Antigravity, `acp_adapter/permissions.py`, `acp_adapter/edit_approval.py` y `acp_adapter/elicitation.py` son el mapa más completo de qué debe implementar un adaptador de protocolo: no sólo streaming de texto, sino el ciclo de permisos y aprobaciones. Es la referencia para el "gate de propiedad intelectual" de MegaDaemon Translated: el permiso se pide al usuario, no se infiere del prompt.
- **Credential plumbing**: `agent/agent_runtime_credentials.py` + `agent/anthropic_credentials.py`, la idea de que las credenciales son un concern del runtime y no del dominio.

## Riesgos
- **Licencia MIT**: permisiva. Copiar código es legal pero prohibido por la regla del proyecto: documentar las ideas y citar rutas.
- **Monstruoso**: 29.294 ficheros. La fragmentación es a la vez su strength y su deuda: nadie puede mantenerlo entero. Cualquier "reutilización" debe ser de *concepto*, no de módulo.
- **Riesgo de sobre-arquitectura**: traer el nivel de fragmentación de hermes a un daemon de otro tamaño es un error. La idea a traer es "un módulo por capacidad con fallback propio", no "2000 ficheros".
- **Dogmático con su stack Python**: la TUI, el gateway y el LSP son Python puro; en Rust el equivalente sería mucho más caro. Priorizar los patrones de *fallback y política* sobre el código.
- **Licencias de terceros transitivas**: el repo MIT pero con dependencias (Honcho, providers) que tienen sus propias licencias. Revisar si se arrastra código.
