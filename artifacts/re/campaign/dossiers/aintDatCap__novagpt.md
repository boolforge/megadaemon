# aintDatCap/novagpt

- URL: https://github.com/aintDatCap/novagpt
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-02
- Size: 303 files

## Que es

Un servidor MCP en Rust que conecta ChatGPT con los ficheros, repositorios Git y herramientas de desarrollo de tu ordenador, manteniendo el control de **que workspaces quedan disponibles para el servidor**. Se ejecuta en tu maquina; ChatGPT se conecta a traves de un endpoint MCP protegido (con ngrok, tipicamente). El README es explicito sobre el riesgo: el shell corre con los permisos de tu cuenta de usuario, **no esta en sandbox**, y hay que dar acceso solo a las conexiones de ChatGPT en las que se confia.

## Stack

- **Rust** (122 .rs) mas 125 .md de documentacion y skills.
- **Skills de ingenieria Rust** en .agents/skills/: clean-code (con sub-skill de refactoring y 8 referencias), do-readme-update, readme-generator, rust-api-design, rust-cli, rust-code-review, rust-concurrency, rust-dependencies, rust-module-layout, rust-style-clippy, rust-testing, rust-web-security, rust-workspace y security-audit. Cada una con SKILL.md, agents/openai.yaml y references/.
- **security-audit** tiene 13 documentos por superficie de ataque: AI-AND-LLM, ATTACK-CLASSES, CLIENT-SIDE, CLOUD-AND-DEPLOYMENT, DATA-ISOLATION-AND-LIFECYCLE, DESKTOP-MOBILE-AND-LOCAL-IPC, HUNTING, MEMORY-SAFETY-AND-BINARY, PROTOCOLS-RPC-AND-MESSAGING, RECONNAISSANCE, RESOURCE-EXHAUSTION-AND-AVAILABILITY, SUPPLY-CHAIN-AND-RELEASE, VALIDATION-AND-REPORTING y WEB-PROTOCOL-AND-AUTH.
- **Instaladores**: script/install.sh y script/install.ps1, con el aviso de que las one-liners ejecutan el instalador remoto sin guardarlo antes.
- **Notas**: macOS no esta en la matriz de releases de GitHub Actions; se compila a mano.

## Arquitectura

- src/                      el servidor MCP en Rust
- .agents/skills/           14 skills de ingenieria Rust, cada una con sus
-                            referencias y su agents/openai.yaml
- .agents/skills/security-audit/  13 documentos de auditoria por dominio
- script/install.sh, install.ps1   los instaladores
- docs/VM_AND_SUBAGENTS.md  VMs y subagentes (forks desechables, store por usuario)

## Las tres mejores ideas

### 1. El aviso de que el shell NO esta en sandbox, en el README, antes que en la letra pequena

**La idea.** El README lleva un recuadro de seguridad en la parte alta: el shell corre con los permisos de tu cuenta de usuario, no esta en sandbox, hay que dar acceso solo a las conexiones de ChatGPT en las que se confia, y hay que mantener en secreto la URL del conector y el token. No hay ninguna ambiguedad sobre que proteccion falta.

**Por que es buena.** Un MCP que ejecuta comandos en la maquina del usuario es la forma mas comun de que un agente se salga del limite. Declararlo **en la primera pagina** es lo correcto: el usuario decide con la informacion delante, no despues. Y al lado, dos instrucciones accionables: a quien dar acceso, y que mantener en secreto.

**Donde esta.**
- La seccion de Seguridad del README (las cuatro frases)
- El modulo que aplica el workspace aprobado (los cambios solo en workspaces explicitamente aprobados)
- docs/VM_AND_SUBAGENTS.md (la alternativa: VMs desechables aprobadas)

### 2. La biblioteca de skills de ingenieria Rust como activo del repo, con referencias por tema

**La idea.** Catorce skills que no son de productividad sino de ingenieria: API design (con una checklist de guias de API y una guia de future-proofing), concurrencia (con seleccion de herramientas de concurrencia y produccion de servicios async), testing (con concurrencia, daemon y pruebas de plataforma), estilo con clippy (con la politica de lints), dependencias (con un cargo-deny cookbook), layout de modulos (con la migracion desde Java/Python y la modernizacion de mod.rs), seguridad web (con modelo de amenazas, limites de criptografia, auditoria de secretos) y workspaces (dependencias, layouts, antipatron del paquete mixto).

**Por que es buena.** Cada skill es **una lista de comprobacion ejecutable por un agente**, no una recomendacion vaga: api-guidelines-checklist.md, clippy-lint-policy.md, cargo-deny-cookbook.md, threat-model-and-authorization.md. El resultado es que un agente que carga la skill produce codigo conforme a un estandar concreto. Para MegaDaemon, que ya tiene crates/gates/ con modulos por tema (lang, lex, sintaxis, higiene, propietario, unsafe_gate), estas skills son el **contenido** que falta: el gate dice que se compruebe, la skill dice como se comprueba.

**Donde esta.**
- .agents/skills/rust-api-design/references/{api-guidelines-checklist,future-proofing,naming-and-conversions}.md
- .agents/skills/rust-concurrency/references/{concurrency-testing-and-diagnostics,concurrency-tool-selection,production-async-services}.md
- .agents/skills/rust-style-clippy/references/{api-guidelines-to-clippy,clippy-lint-policy,production-rust-idioms}.md
- .agents/skills/rust-dependencies/references/{cargo-deny-cookbook,version-requirements}.md
- .agents/skills/rust-web-security/references/{auth-tokens-and-sessions,browser-transport-and-input,crypto-dependency-boundaries,secrets-audit-and-testing,threat-model-and-authorization}.md
- .agents/skills/rust-module-layout/references/{coming-from-java-python,facade-design,large-crate-layout,modernizing-mod-rs,module-resolution,naming,refactoring-flat-lib-rs,visibility-and-privacy}.md

### 3. La auditoria de seguridad como SKILL, con un documento por superficie de ataque

**La idea.** En vez de un documento de seguridad gigante, hay **trece documentos, cada uno por superficie**: AI-AND-LLM, ATTACK-CLASSES, CLIENT-SIDE, CLOUD-AND-DEPLOYMENT, DATA-ISOLATION-AND-LIFECYCLE, DESKTOP-MOBILE-AND-LOCAL-IPC, HUNTING, MEMORY-SAFETY-AND-BINARY, PROTOCOLS-RPC-AND-MESSAGING, RECONNAISSANCE, RESOURCE-EXHAUSTION-AND-AVAILABILITY, SUPPLY-CHAIN-AND-RELEASE, VALIDATION-AND-REPORTING y WEB-PROTOCOL-AND-AUTH.

**Por que es buena.** La fragmentacion por superficie de ataque es lo que hace que un checklist sea utilizable: cada documento se puede pedir en el momento en que toca esa superficie. Y la lista de superficies es, en si misma, un catalogo muy util: **MEMORY-SAFETY-AND-BINARY y RECONNAISSANCE son exactamente las superficies del dominio de MegaDaemon**, y este repo las tiene cubiertas antes de que suene una alarma.

**Donde esta.**
- .agents/skills/security-audit/ (los 13 documentos + SKILL.md)
- .agents/skills/security-audit/ATTACK-CLASSES.md y VALIDATION-AND-REPORTING.md (el cierre: como se valida y como se reporta)
- .agents/skills/security-audit/SUPPLY-CHAIN-AND-RELEASE.md (la superficie que mas se olvida)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: crates/gates/ + rust-core/src/skills.rs + rust-core/src/tool_policy.rs + docs/.**

1. **El contenido de los gates, en forma de checklist por lenguaje.** crates/gates/ comprueba cosas (idioma, mojibake, sintaxis, higiene, propiedad, unsafe) pero **no dice como corregir**. La idea: **cada gate tiene su checklist de remediacion en markdown, indexada por el nombre del hallazgo**, para que un agente (o el jefe) sepa exactamente que hacer cuando el gate falla. Con el gate ya produciendo hallazgos con clase y detalle (struct Hallazgo en crates/gates/src/lib.rs), la tabla gate a checklist es un join trivial y cierra el ciclo del gate: encontrar, explicar, corregir.
2. **La auditoria por superficie de ataque, como indice del proyecto.** MegaDaemon tiene una auditoria adversarial (docs/AUDIT_ADVERSARIAL_V15.md) con 60 defectos abiertos, en un solo documento. La idea de novagpt: **fragmentar por superficie** (memoria y binarios, reconocimiento, cadena de suministro y release, agotamiento de recursos, RPC y mensajeria, secretos). Cada superficie tendria su documento con sus defectos y su estado, lo que permite cerrar por superficie y no solo en bloque. Con la tabla de referencias de "what is where" que ya tiene el proyecto, el coste de esta reorganizacion es bajo.
3. **La regla de "lo que NO esta en sandbox, se dice antes".** El README de novagpt es el ejemplo. Para MegaDaemon, cuya parte de sandbox es solo EGRESS (nota medida del proyecto), la regla es: **el README y la documentacion del daemon declaran que parte esta en sandbox y que parte no, y por que**, en la primera pagina. Es la diferencia entre un gate que la gente entiende y uno que la gente asume y luego sufre.

**Extra reutilizable:** la lista de superficies de ataque de security-audit es una lista de comprobacion para el gate de forma gratuita: cada superficie puede convertirse en una categoria del gate (por ejemplo, "cadena de suministro y release" puede ser un gate que compruebe que el release tiene SHA256 publicado y que el binario esta firmado, que ya tiene tools/acceptance_release.sh).

**Puerto directo:**

- `.agents/skills/rust-api-design/references/api-guidelines-checklist.md` (`api-guidelines-checklist`) -> `crates/gates/`.
- `.agents/skills/rust-style-clippy/references/clippy-lint-policy.md` (`clippy-lint-policy`) -> `crates/gates/`.
- `.agents/skills/security-audit/MEMORY-SAFETY-AND-BINARY.md` (`MEMORY-SAFETY-AND-BINARY`) -> `rust-core/src/re_engine.rs`.
- `scripts/check_codex_curation.py` (`check_codex_curation`) -> `crates/gates/`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **2 stars, sin topics, reciente**: sin validacion externa. Ademas macOS no esta soportado en releases.
- **Las skills son de ingenieria Rust de escritorio/CLI, no de un daemon de RE en Android**: rust-api-design, rust-cli y rust-module-layout son directamente aplicables; rust-web-security y cargo-deny son aplicables; rust-concurrency y rust-testing son parcialmente aplicables (el daemon es asincrono y multihilo, si).
- **Los instaladores de una linea ejecutan codigo remoto sin guardarlo**: el propio README lo avisa. Es una decision discutible; para MegaDaemon, cuyo instalador ya existe (install_megadaemon.sh), la regla de que el instalador es revisable antes de ejecutarse es la que conviene.
- **Skills = contenido escrito**: el material de .agents/skills/ es texto y se porta citando su ruta y su autor.
