# Permisos de copia - corpus completo de la campana (335 dosieres)

Resolucion real de las 63 licencias que la API devolvia como unknown / NOASSERTION / null.

TRAMPA 1 (destapada por la tanda 1, y ha destapado un bug mio): **una licencia vendorizada NO es la licencia del proyecto**. Al buscar el LICENSE hay que quedarse con el de la RAIZ del repo. Un LICENSE dentro de .agents/skills/, vendor/, third_party/, packaging/, src/ui/assets/fonts/ o crates/<subcrate>/ es de un tercero.

Falsos positivos reales que mi primera tabla arrastraba: lacucaracha421/chatgpt (.agents/skills/LICENSE-PONYTAIL.txt), whshang/herdr-mcp (.agents/skills/typesafe-ai/LICENSE), Iris86901/better-dot-net (vendor/oauth-as/LICENSE-APACHE), mrgnhnt96/taskboard (vendor/gpui-base/LICENSE-APACHE), planetaryescape/chatgpt-cli (third_party/impit/LICENSE.md), saffroncarp1106/ReDox (src/ui/assets/fonts/ibm-bios/LICENSE.TXT, que es la licencia de la FUENTE), revincolabs/kilat-code (src/assets/fonts/LICENSE-instrument-sans.txt, idem), dykamino-coder/gpui-kamin-ide (crates/shell/assets/icons/cat/license.svg), Waizor1/ai-exit-guard (packaging/antigravity/), litongjava/deepseek-code (crates/cli/LICENSE). Los 10 han sido recomprobados: NINGUNO tiene LICENSE en la raiz.

TRAMPA 2: clasificar por la CABECERA (primeros 400 caracteres), nunca por el cuerpo entero. GPL-3.0 menciona GNU AFFERO en su parrafo 13 y un grep ingenuo lo etiqueta AGPL.

TRAMPA 3: cuando la licencia solo esta DECLARADA en el README (whshang/herdr-mcp, lineas 205-207) y no hay fichero LICENSE, el permiso es declarado pero no verificado: se anota como tal en el aviso de licencias.

Total revisados: 63 de los 63 dudosos.

## SIN LICENCIA DEL PROYECTO (solo hay licencias vendorizadas de terceros, o ninguna) (47)

- Akagi201/chatgpt-desktop
- ArunasishRoychowdhuty/arunex-dretro-mcp
- ChiJiun/agentdock
- CryAdmin/CryGUARD
- IXYTYXI/VPet_ChatGPT
- Iris86901/better-dot-net
- Kwinzz/Neuron
- MomentumGuardian/chat-gpt-premium
- MorseWayne/aisub2api
- NiceLikeTryce/Codex-Lite
- Suryansh-Dey/llms-client
- Terrydaktal/g
- Waizor1/ai-exit-guard
- XRSec/Aura
- cobhc95/LitePilot
- criticic/reagent
- cyt-666/mcp-vault
- deepakbr14/yori-chatgpt
- doit9816/codex-account-switcher
- drlenux/atlas-php
- dykamino-coder/gpui-kamin-ide
- gasher1985/CrissCross
- isene/fleet
- jemraider21/space-tether-chatgpt
- lacucaracha421/chatgpt
- lencx/ChatGPT
- litongjava/deepseek-code
- mattliu-mygit/whooper
- miaoshamm/ResetRadar
- mqteuss/chatgptc
- mrgnhnt96/taskboard
- nosliwhtes/ozark-wayfinder-mcp
- oldmanlearncode/rust-practive
- oxstack/ox
- oyesanyf/QuorumRAG
- planetaryescape/chatgpt-cli
- rasvetovvv/jarvis
- revincolabs/kilat-code
- robin421/CodexUsageBar
- romaine-life/codexguidance
- saffroncarp1106/ReDox
- soramikan/events-bridge
- star-whisper9/codex-status-light
- technosystems3000-bot/propfxhub-data
- tjentic/tjentic
- vtsalamanca/gestor-de-skills
- whshang/herdr-mcp

## MIT (3)

- kennykankush/constant
- ranjanj1/ai-bugs-by-language
- xspidero/RopilotAntigravity

## BSL-1.1 (source-available, sin uso comercial hasta el cambio) (2)

- LamantinAI/albert
- Pancakecreates/AI-Proxy

## FSL-1.1 (source-available, ALv2 a los 2 anos) (2)

- AAnakinJ/baguette
- mergelightai/mergelight

## PolyForm (no OSI) (2)

- blueokanna/Crabforge (PolyForm Perimeter 1.0.0)
- finalpantasy/hive-multi-account-launcher-manager (PolyForm Noncommercial 1.0.0: prohibe el uso comercial, la variante MAS restrictiva que "PolyForm" a secas)

## AGPL-3.0 (1)

- getployz/ployz

## GPL-3.0 (1)

- wandernb/omniterm

## MIT + Commons Clause (no permite vender el software) (1)

- mixpeek/amux

## custom (leer el fichero) (1)

- MockingbirdQuay/chatgpt-6-pro-client

## custom (prohibe copiar) (1)

- shahbaz242630/zaaheen

## custom (uso libre, no comercializable) (1)

- minhdn-del/dnminh-ai-workspace

## custom DanswerAI (MIT con excepciones) (1)

- onyx-dot-app/onyx

## Como se refleja en el dosier

El bullet de licencia de la seccion Riesgos lleva el veredicto de puerto en una linea. Para las cuatro categorias:

- permiso claro (MIT / Apache-2.0): el fichero se copia tal cual, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- copyleft fuerte (GPL / AGPL): el fichero se copia y el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon.
- source-available (BSL / FSL / PolyForm / CC-BY-SA): uso con condiciones; esas condiciones van al aviso de licencias del daemon.
- sin licencia del proyecto: no hay cesion de derechos, luego no hay permiso de copiar. El puerto practico es reimplementar la idea (200-400 lineas). En las lineas del bloque Puerto directo se marca explicitamente (reimplementar ...) para que la instruccion de trabajo no se contradiga con el veredicto.