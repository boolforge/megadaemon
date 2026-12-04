# vtsalamanca/gestor-de-skills

- URL: https://github.com/vtsalamanca/gestor-de-skills
- License: **unknown** (no hay fichero de licencia declarado) | Language: Python | Stars: 0 | Last push: 2026-12-03
- Size: 254 files (143 `.py`, 98 `.md`, 3 `.json`)

## Que es
Repositorio canónico de *skills* transversales para ChatGPT y Codex: un catálogo de 11 capacidades operativas (organización del trabajo, ingeniería fiable, auditoría, creación e integración de skills, acceso a webs, comparación de productos, memoria e hitos, control de laboratorio) que se instalan en un entorno real de trabajo y se versionan como software. No es una librería: es un paquete de procedimientos que incluye sus propias herramientas, sus referencias y sus pruebas. Es, de hecho, el repositorio más cercano al concepto de "skills" que ya tiene MegaDaemon (`rust-core/src/skills.rs`).

## Stack
Python 3 sin dependencias de terceros declaradas (el propio README insiste: "herramientas propias sin dependencias de terceros"). Markdown para los `SKILL.md` y las `references/`. JSON/JSONL para el banco de casos y los recibos. `deploy/systemd/` con unidades `.service` y `.timer` para el trabajo en segundo plano. GitHub Actions para CI. Instalación como "Plugin Creator" (`.codex-plugin/plugin.json`).

## Arquitectura
Una skill es una carpeta con forma fija: `skills/<nombre>/` contiene el `SKILL.md` (la instrucción), `references/*.md` (el contexto que no debe ir al prompt), `tools/*.py` (código ejecutable propio) y `tests/` (pruebas de ese código). Encima de las skills hay tres capas:
- **Índice operativo**: `skills/control-laboratorio/references/20-indice-operativo.md` es la tabla de contenidos viva de todo el sistema.
- **Herramientas transversales** en `tests/` (49 ficheros) y `scripts/` (5), por ejemplo `scripts/package_plugin.py`, que empaqueta el plugin.
- **Despliegue**: `deploy/systemd/*.service.d` para los trabajos programados.
El versionado es visible en el propio README (changelog `0.4.x` línea a línea, una entrada por cambio) y `docs/` guarda la documentación de método.

## Las tres mejores ideas
1. **La skill es un paquete *probable*, no un prompt.** La idea potentísima es la separación en tres: la instrucción (`SKILL.md`), el contexto aparte (`references/`) y la capacidad (`tools/`), con pruebas propias de las herramientas. Así el "saber" no llena la ventana de contexto y el "hacer" se puede testear sin LLM. Dónde vive: `skills/ingenieria-fiable/tools/`, `skills/control-laboratorio/tools/` y las carpetas `references/` de cada skill.
2. **Auditor estático que NUNCA imprime lo que casa.** `scan()` recorre un fichero con una tabla de reglas (`download_execute`, `privilege`, `destructive`, `shell_execution`, `external_network`, `secret_handling`, `permission_override`, `external_paid_service`, `persistence`) y **sólo** registra el número de coincidencias y los números de línea; el texto que casa no se emite nunca. Es un gate que no puede filtrar el secreto que acaba de encontrar. Dónde vive: `skills/ingenieria-fiable/tools/auditoria_cambios.py` (`scan`, `RULES`).
3. **Prueba de "reparado" con huella y empaquetado determinista.** La verificación de un cambio exige demostrar el antes y el después con el SHA-256 de los ficheros (no con una afirmación), y el empaquetado del plugin es reproducible: `ZIP_TIMESTAMP` fijo (1980-01-01), lista blanca `EXPECTED_SKILLS`, tamaño máximo por fichero, rechazo explícito de `.key/.pem/.p12/.pfx/.env/credentials.json/secrets.json`. Dónde vive: `skills/ingenieria-fiable/tools/auditoria_cambios.py` y `scripts/package_plugin.py`.

## Qué podría tomar MegaDaemon
- **Modelar la skill con "referencias fuera del prompt" y contrato probado por herramienta.** `rust-core/src/skills.rs` ya tiene `Skill`, `Contexto`, `partir_frontmatter`, `cargar_directorio` y `descubrir(raices)`. Lo que falta: que una skill declare explícitamente sus referencias (cargadas bajo demanda, no de entrada) y que sus herramientas tengan un *contract test* en `rust-core/tests/`. Concreto: `rust-core/src/skills.rs`.
- **Gate de seguridad que sólo reporta, nunca filtra.** El gate de higiene de MegaDaemon (`crates/gates/src/higiene.rs`, `buscar_secretos`) debería adoptar la misma regla: salir con conteos y rutas, jamás con el valor detectado. Concreto: `crates/gates/src/higiene.rs` + `crates/gates/src/propietario.rs`.
- **Firma reproducible del paquete de skills.** `rust-core/src/signing.rs` y `crates/gates/src/arnes.rs` (`inventariar`) son el sitio natural: empaquetar skills de forma determinista (mismo contenido → mismo digest) permite comprobar en CI que nadie metió un fichero de más. Concreto: `crates/gates/src/arnes.rs`.
- **Un índice operativo único como tabla de contenidos del sistema**, en vez de 11 README sueltos. Concreto: `rust-core/src/skills.rs` (descubrimiento) y la Web UI (`rust-core/src/webui.rs`).

## Riesgos
- **SIN licencia declarada**: por ley y por la regla del proyecto, **no se puede reutilizar ni un fragmento**. Sólo ideas. Es el peor caso de la tanda para un motor de skills, así que la lectura correcta es "qué aprendemos de su forma, no de su código".
- **Riesgo de prompt injection de terceros**: el propio README avisa de no importar contenidos de GitHub sin licencia y auditoría. Un catálogo de skills descargadas es un vector de inyección hacia el agente; en MegaDaemon eso tocaría `rust-core/src/skills.rs` (el cargador) y `crates/gates/src/propietario.rs` (el gate de PI).
- **Mantenimiento insostenible**: el changelog llega a `0.4.97` con una entrada por versión y un índice operativo de 20+ referencias. El riesgo real es que el contexto se llene de *historia* en vez de *procedimiento actual*, que es exactamente el fallo que sufren los agentes con skills.
- **Dependencias del entorno real**: las tools (`laboratorio_doctor.py`, `navegador_visual.py`) asumen un Debian concreto con LAB-AUTH y credenciales; no son portables ni testeables fuera de ese laboratorio.
- **Evaluación honesta**: el evaluador "L4" (`skills/control-laboratorio/tools/eval_skill_routing.py`) sólo valida el banco si no hay observaciones reales y **nunca declara aprobado** sin evidencia. Buen patrón, pero también avisa de que muchas "versiones aprobadas" del repo no lo estaban.
