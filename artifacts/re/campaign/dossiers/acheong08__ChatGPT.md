# acheong08/ChatGPT

- URL: https://github.com/acheong08/ChatGPT
- License: GPL-2.0 | Language: Python | Stars: 28033 | Last push: 2023-08-02
- Size: 47 files

Repositorio **archivado** (GitHub lo marca como archived). Es el revChatGPT original de Antonio Cheong: cliente de terminal que habla con el ChatGPT web (API interna) y con la API v3 de OpenAI.

## Que es

Cliente de linea de comandos, en Python, que reproduce el comportamiento de la web de ChatGPT sin navegador. Ofrece dos modos: el modo web (V1), que reutiliza la sesion autenticada del navegador y sortea la proteccion anti-bot mediante un proxy externo, y el modo API (V3), que habla directamente con la API de OpenAI. Nacio en 2022 y fue durante anos la forma mas popular de automatizar ChatGPT desde scripts; hoy esta congelado y sirve como referencia historica del protocolo interno y como catalogo de trucos de sesion.

## Stack

- Python 3.9+ (recomendado 3.11+), paquete instalable con pip install revChatGPT.
- Dependencias declaradas en requirements.txt: OpenAIAuth (login y refresco de token), requests y httpx (con soporte socks), tiktoken (contado de tokens).
- setup.py empaqueta con find_namespace_packages bajo src/, version leida de src/revChatGPT/version.py.
- Sin servidor y sin base de datos: todo el estado vive en la ruta de sesion que fija el usuario.
- Estructura: src/revChatGPT/ (8 ficheros), docs/wiki (7), .github/ISSUE_TEMPLATE (4), .devcontainer/.

## Arquitectura

El paquete es plano, sin subpaquetes. src/revChatGPT/V1.py implementa el modo web (sesion del navegador, cabeceras, flujo de conversacion), src/revChatGPT/V3.py implementa el modo API oficial, src/revChatGPT/utils.py aporta los helpers compartidos, src/revChatGPT/typings.py define los tipos de los mensajes, src/revChatGPT/config/enable_internet.json es la bandera de red y src/revChatGPT/__main__.py es el argparse que pregunta interactivamente Version (V1/V3) y lanza el modulo correspondiente.

El flujo de arranque es minimo: __main__.py parsea --V1 y --V3, y si no hay flag pregunta por teclado. V1.main(V1.configure()) lee credenciales y abre la sesion; V3.main() habla con la API oficial. La autenticacion de la web la delega en OpenAIAuth, que encapsula el login (email/contrasena; no soporta cuentas Google/Microsoft) y el refresco del token de sesion.

## Las tres mejores ideas

1. **Doble modo conmutable en el mismo binario (web frente a API).** La idea no es usar la API: es que el mismo cliente pueda caerse a la web cuando la API no sirve y al reves, con el selector en el arranque. Por que es buena: la conmutabilidad entre planos es una decision de arquitectura de producto, no un flag. Donde esta: src/revChatGPT/__main__.py (el argparse y el prompt interactivo) y src/revChatGPT/V1.py y V3.py.

2. **Externalizar eludir el anti-bot a un proxy configurable por variable de entorno.** La idea: la logica de red sucia (Cloudflare) no vive en el cliente, vive en un proxy aparte, y el cliente solo necesita conocer su URL base. Por que es buena: separa el cliente del bypass, permite autoalojarlo y deja el proyecto en un estado de diseno no evidente. Donde esta: la variable CHATGPT_BASE_URL documentada en el README y consumida por V1.py; el proxy referenciado es un repositorio aparte (ChatGPT-Proxy-V4).

3. **Tipar el payload interno con typings.py en vez de diccionarios sueltos.** La idea: los mensajes del protocolo web (roles, contenido, ids de conversacion) se declaran como tipos, de modo que un cambio de formato del servicio rompa en un sitio y no disperso. Por que es buena: es la diferencia entre un script que funciona y una base sobre la que se puede construir. Donde esta: src/revChatGPT/typings.py.

## Qué podría tomar MegaDaemon

El modulo rust-core/src/antigravity_endpoint.rs (y su gemelo antigravity_gateway.rs) ya habla con un servicio web mediante sesion en lugar de clave de API. El patron de que el endpoint de la web sea un proveedor mas, con su propia ruta de autenticacion y su propio prefijo de URL base configurable, es directamente asimilable: MegaDaemon podria exponer la URL base por sesion en rust-core/src/api_registry.rs, de modo que la ruta web y la ruta API sean dos proveedores mas del registro, conmutables en caliente sin recompilar.

La idea segunda (bypass fuera del cliente, endpoint base por variable) sugiere un provider_retry.rs capaz de degradar a un proveedor alterno cuando el principal falla, en lugar de romper la sesion.

- **Puerto directo:** `src/revChatGPT/V1.py` (`Chatbot`) -> `rust-core/src/providers.rs`.
- **Puerto directo:** `src/revChatGPT/utils.py` (`create_session`) -> `rust-core/src/llm_gateway.rs`.
- **Puerto directo:** `src/revChatGPT/typings.py` (`ChatbotError`) -> `rust-core/src/providers.rs`.

## Riesgos


- **Licencia GPL-2.0**: el fichero se copia, pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon.
- **Repositorio archivado y congelado desde 2023**: el protocolo web que documenta ha caducado varias veces; copiar sus cabeceras o su flujo de sesion hoy es inservible y ademas fragil frente a cambios del servicio.
- **Riesgo de abuse y terminos de servicio**: la tecnica central del repo (reutilizar la sesion del navegador para saltarse la API) es exactamente lo que los proveedores de IA prohiben en sus terminos. MegaDaemon no debe implementar esa via en su antigravity_gateway.rs; como mucho, documentar el principio de proveedor alterno degradable.
- **Sin tests ni CI efectiva**: no hay contrato que fije el comportamiento, asi que cualquier idea reutilizada debe validarse contra el servicio real antes de darse por buena.
