# lacucaracha421/chatgpt

- URL: https://github.com/lacucaracha421/chatgpt
- License: unknown (sin LICENSE en el arbol) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 3988 files

El repo NO es un cliente de ChatGPT pese al nombre: es **Lakomics**, una biblioteca multimedia personal para coleccionar, clasificar, redescubrir y ver imagenes, GIFs, videos y obras (juegos, manga, peliculas). Es el repositorio mas grande de esta tanda y el unico con un pipeline de ML serio.

## Que es

Lakomics tiene cuatro piezas: un escritorio (Tauri 2 + React + Rust) que gestiona la boveda local de medios y la publica; una tableta Android que la consume a traves de la API de nube; una API de nube (FastAPI) que sirve lecturas compartidas, cambios autoritativos, capturas y transferencias; y un colector de navegador (extension MV3) que captura medios mientras navegas. El nucleo diferenciador es un runtime de reconocimiento de personajes y auto-etiquetado en Python.

## Stack

- Escritorio: Tauri 2 + React (Radix UI, TanStack Virtual, es-hangul para busqueda con iniciales coreanas), empaquetado en _tools/app/.
- Runtime de ML en Python: _tools/app/character-runtime/ con numpy, onnxruntime y pillow.
- Nube: FastAPI y almacenamiento de objetos en server/lakomics-api/.
- Android: _tools/app y android/ con frontend React dentro de un shell WebView Java.
- Extension de navegador: extension-list/ (Chromium MV3) con sus propios tests.
- Documentacion muy amplia: docs/ (720 ficheros) y .claude/skills/ (173) y .agents/skills/ (98), ademas una carpeta .acceptance/ con criterios de aceptacion.
- Sin licencia declarada en la API de GitHub.

## Arquitectura

La app de escritorio vive en _tools/app/ y la parte realmente interesante es _tools/app/character-runtime/, un conjunto de scripts Python que hacen el trabajo pesado:

- candidate_groups.py: agrupa candidatos con un grafo kNN (knn_graph con k, tau y tamano de bloque), detecta comunidades con propagacion tipo chinese_whispers, calcula IoU entre cajas, y aplica umbrales por politica (policy_thresholds) para decidir que se sugiere y que se descarta.
- card_cutout.py: recorte de subjects sobre fondo transparente con onnxruntime, con evaluacion de calidad del recorte (assess_quality), limpieza de fragmentos, descontaminacion de color de borde y composicion final.
- character_augmentation.py: define la **identidad del modelo de features** (feature_identity con hash sha256 del modelo y de la fuente), decide si la augmentation esta disponible, y cachea features por hash de contenido en una S36FeatureCache.
- auto_tags_export.py: empaqueta identificadores de assets en un vocabulario y exporta tags con un min_score.
- artist_style_export.py: agrega predicciones por artista en vectores y los exporta.

En el servidor, server/lakomics-api/ (255 ficheros) expone lecturas compartidas y escrituras autoritativas; la extension collects desde el navegador; android/ consume la misma biblioteca a traves de la nube.

## Las tres mejores ideas

1. **Identidad de la feature cache por hash del modelo y del codigo.** La idea: la cache de features no se invalida por fecha ni por.version, sino por una identidad calculada a partir del hash del modelo y de la identidad de la fuente (sha256); y el identificador de feature esperado se compara con el real antes de usar la cache, de modo que un modelo distinto invalida automaticamente sus entradas. Por que es buena: es el patron correcto para cachear resultados de ML en un daemon que se auto-actualiza: si el modelo cambia, la cache old es silenciosamente incorrecta. Donde esta: _tools/app/character-runtime/character_augmentation.py (feature_identity, _sha256, _source_identity, S36FeatureCache) y la comprobacion de expected_feature_id en candidate_groups.py.

2. **Umbrales por politica en vez de umbrales fijos.** La idea: el agrupamiento de candidatos no tiene un corte unico; hay una politica con umbrales (policy_thresholds) que decide cuantos candidatos se sugieren y cuantos se descartan, y el codigo es parametrizable por politica. Por que es buena: convierte el juicio del modelo en un parametro auditable y ajustable, separando la deteccion (que ve el modelo) de la decision (que acepto). Donde esta: _tools/app/character-runtime/candidate_groups.py (policy_thresholds, classify, build_report) y la politica de augmentation (policy_contract).

3. **Informe de duplicados como artefacto revisable, no como accion automatica.** La idea: el motor de similitud produce un informe (build_report) con los grupos, umbrales usados, hashes y recortes, para que la revision de similitud sea una pantalla humana; la automacion solo propone. Por que es buena: en un daemon que borra y reescribe ficheros, la distincion entre proponer y ejecutar es una linea de seguridad. Donde esta: _tools/app/character-runtime/candidate_groups.py (build_report) y la carpeta .acceptance/ del repo, que recoge criterios de aceptacion por funcion.

## Qué podría tomar MegaDaemon

- La **identidad de cache por hash de modelo y de codigo** es directamente aplicable a `rust-core/src/agent_digest.rs` y a las caches de `rust-core/src/state_dir.rs`: cualquier resultado cacheado del motor de auto-mejora (`agent_mejora.rs`) o de los re-decompiladores (`re_engine.rs`, `re_decompilers.rs`) deberia llevar la identidad de la version del modelo o del decompilador que lo produjo, y rechazarse si no coincide. Es la defensa contra caches silenciosamente invalidas tras una auto-mejora.
- El **informe de similitud revisable** sugiere que el motor de auto-mejora (`rust-core/src/agent_mejora.rs`, `autorreparacion.rs`) no aplique parches de forma atomica y ciega, sino que produzca un informe comparativo (fichero, hash antes/despues, justificacion) que se registra en `rust-core/src/recordings.rs` antes de aplicar. Eso encaja con el gate de propiedad intelectual del proyecto.
- El **shell de WebView en Android** es la misma tecnica que usa MegaDaemon en `rust-core/src/movil/` (la app movil con frontend web): un patron ya presente, no aporta nada nuevo.

- **Puerto directo:** `_tools/app/character-runtime/character_augmentation.py` (`feature_identity`) -> `rust-core/src/model_catalog.rs`. Sin permiso de copia en el upstream: reimplementar la idea (200-400 lineas escritas a mano), no copiar el fichero.
- **Puerto directo:** `_tools/app/character-runtime/candidate_groups.py` (`policy_thresholds`) -> `rust-core/src/tool_policy.rs`. Sin permiso de copia en el upstream: reimplementar la idea (200-400 lineas escritas a mano), no copiar el fichero.
- **Puerto directo:** `_tools/app/character-runtime/auto_tags_export.py` (`read_vocabulary`) -> `rust-core/src/recordings.rs`. Sin permiso de copia en el upstream: reimplementar la idea (200-400 lineas escritas a mano), no copiar el fichero.

## Riesgos


- **Sin fichero LICENSE en el arbol**: no hay cesion de derechos y por tanto no hay permiso de copiar; el puerto practico es reimplementar la idea (200-400 lineas por idea). El arbol solo trae licencias de terceros (skills vendorizadas, ffmpeg, fuentes), que no son las del proyecto.
- **Dominio muy especifico**: es una biblioteca multimedia con reconocimiento de personajes. Practicamente ningun concepto es transferible salvo los tres de arriba, que son de ingenieria general (cache invalidation, umbrales por politica, revision humana).
- **Riesgo de privacidad y copyright**: el producto gestiona material con derechos de autor y AV; el pipeline de etiquetado automatico y la busqueda similarity_review pueden generar problemas legales que no existen en un daemon de ingenieria.
- **Escala**: 3988 ficheros, con 2395 en _tools/app y 720 en docs. La ratio de codigo util para MegaDaemon es muy baja; el valor esta en tres ideas, no en el codigo.
- **Python**: el runtime de ML es Python, lo que en MegaDaemon (Rust puro) obligaria a un proceso aparte. La idea de identidad de cache si es portable; el resto no.
