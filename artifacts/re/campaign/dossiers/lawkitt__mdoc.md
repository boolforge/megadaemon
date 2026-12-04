```bash
# lawkitt/mdoc

- URL: https://github.com/lawkitt/mdoc
- License: GPL-3.0 | Language: Rust | Stars: 11 | Last push: 2026-12-03
- Size: 2706 files

## Que es
Aplicacion de escritorio (y movil) que convierte PDFs escaneados, Word y otros documentos de oficina en Markdown, sustituye los nombres propios por alias (PERSON_1, ORG_2) antes de pegarlos en ChatGPT o Claude, y restaura los nombres reales en la respuesta de la IA. Todo ocurre en la maquina del usuario: nada se sube. Es la herramienta legaltech del corpus y su problema es de privacidad: hacer IA sobre documentos con datos de clientes sin filtrarlos al proveedor.

## Stack
Rust puro con GPUI como toolkit de UI: gpui (el fork gpui-pre 0.3.12), gpui_platform con font-kit, wayland, x11 y runtime_shaders, y renderizadores propios por plataforma en vendor/gpui-pre-macos, vendor/gpui-pre-wgpu, vendor/gpui-pre-windows. Workspace con crates propios bajo crates/ (mdoc-editor, mdoc-pii, mdoc-detect, mdoc-import, gpui-pdf). Android en Kotlin (apps/android/app/build.gradle.kts), iOS en Swift. OCR local, y descompresion de Office: craft-cfb, craft-doc-binary y craft-offcrypto para leer .docx (que es ZIP + OOXML) y descifrar documentos protegidos con contrasena. CI separada por plataforma (ci-desktop.yml, ci-android.yml, ci-ios.yml, ci-detection.yml, ocr-smoke.yml) y merge gate (.github/workflows/merge-gate.yml).

## Arquitectura
Crates con responsabilidad unica, capa por capa:

- crates/mdoc-import/src/import.rs - capa de entrada: supported_extension, format_family, supported_source, SharedBytes, Held, Unlock, SourceStamp. Modela el documento como algo abrible con contrasena y recuerda de que archivo vino cada fragmento.
- crates/gpui-pdf/src/lib.rs - render y parseo de PDF: parse, parse_with_password, fix_up, Prepared. Mantiene la pagina original junto al texto reconocido.
- crates/mdoc-detect/src/lib.rs - motor de deteccion de entidades: guess_category, identifying, Manifest, Artifact, RawEntity, Cue, con ScanTimings. Detecta personas, empresas, emails, telefonos, direcciones y datos bancarios.
- crates/mdoc-pii/src/identities.rs - el nucleo: Identity, IdentityPolicy, IdentitySnapshot, SetAside, Written, IdentityStore. linked_automatically / link_automatically asocian cada mencion a una identidad; every_mention / count_every_mention permiten revocar una identidad y reescribir sus menciones.
- crates/mdoc-pii/src/propagation.rs - estudio de variantes de nombre: nicknames, patronymic_forms, own_surname_forms, given_forms, Case, Form, Person, Spelling, Candidates. Traduce "el senor Garcia" y "don Garcia" a la misma entidad.
- crates/mdoc-editor/src/lib.rs - editor GPUI con SourceAnnotation, AnnotationFlash, Diagnostic y MenuCopyAction: cada mencion detectada queda subrayada y navegable; el usuario desmarca lo que no debe cambiarse.
- crates/mdoc-pii/src/tests.rs - los tests son la especificacion: forgetting_an_identity_preserves_another_homonyms_assigned_mention, a_rename_never_takes_an_alias_a_merged_name_holds, mutations_advance_the_revision_and_a_new_review_never_repeats_one.
- apps/android/app/src/androidTest/kotlin/ - mas de 30 tests de instrumentacion Android que expresan el flujo completo (ReviewFlowTest, SelectionCopyTest, RestoredSelectionTest, RefusalsTest).

## Las tres mejores ideas

1. **La identidad es un objeto vivo con alias, no una sustitucion de texto.** En crates/mdoc-pii/src/identities.rs, Identity tiene un IdentityPolicy y un IdentitySnapshot; cada mencion apunta a su identidad, no a una cadena. Eso permite: (a) dos homonimos con alias distintos, (b) revocar una identidad y reasignar sus menciones a otra, (c) guardar el texto original de cada mencion (Written) para poder deshacer. Esta en identities.rs con las reglas en every_mention / count_every_mention y la politica en link_automatically.
2. **Revocacion es mutacion con revision, no reemplazo.** mutations_advance_the_revision_and_a_new_review_never_repeats_one (tests de crates/mdoc-pii/src/tests.rs): cada cambio del conjunto de identidades incrementa una revision, y el panel de revision muestra solo lo nuevo. El usuario nunca revisa dos veces lo mismo y nunca se queda con una sustitucion a medias.
3. **Aliasing reversible en dos tiempos: se manda el alias, se restaura la respuesta.** El documento se manda a la IA con alias; la respuesta se pega de vuelta y mdoc restaura los nombres reales en una pestana nueva. La idea (el modelo nunca ve el dato real, el secreto se queda local) es lo que la hace usable con documentos confidenciales.

## Que podria tomar MegaDaemon

- rust-core/src/redact_forma.rs + rust-core/src/secretos.rs: MegaDaemon ya tiene un motor de redaccion. La idea que aporta mdoc es el modelo de identidad con alias y revocacion, que permite redactar y des-redactar de forma consistente en las dos direcciones. crates/mdoc-pii/src/identities.rs es la referencia de diseno (no de codigo) para ese modulo.
- rust-core/src/crypto_scan.rs: mdoc-detect distingue "artefacto" (dato que debe desaparecer) de "contexto" (dato que se queda), con Manifest, Artifact y precision. Es el patron de clasificacion por precision que MegaDaemon podria usar en su escaner de secretos para no redactar de mas.
- rust-core/src/contexto.rs: el par texto original + texto ofuscado es el mismo problema de MegaDaemon cuando manda fragmentos de pantalla o ficheros al movil.

Ganancia: redaccion reversible y auditable, con alias estables entre peticiones, que es lo que un daemon que lee la pantalla del movil y responde necesita para no filtrar PII del cliente.

## Riesgos

- **GPL-3.0: el riesgo legal mas serio del lote.** Es copyleft fuerte: MegaDaemon no puede enlazar ni derivar codigo de mdoc en un proyecto con licencia incompatible sin abrir la parte derivada. Conclusion operativa: estudiar la idea, reimplementarla desde cero, y no copiar ni portar ficheros. Los crates de GPUI vendorizados en vendor/ tienen licencias propias: eso habria que revisarlo por separado si se tocara.
- **Riesgo tecnico**: el modelo de PII depende de heuristicas de nombres propios, y los falsos positivos en un dominio legal tienen coste alto. mdoc lo resuelve con revision humana obligatoria, y esa parte hay que replicar.
- **Riesgo de licencia de terceros**: THIRD-PARTY-LICENSES.html y los crates craft-* son dependencias con sus propias licencias; el modelo de licencia de mdoc (obra derivada) arrastra todas.
- **Maduro pero estrecho**: 11 estrellas y 2706 ficheros (mucho vendorizado); la mayor parte del peso esta en los crates de terceros y en las apps moviles, no en la logica de PII.
```

