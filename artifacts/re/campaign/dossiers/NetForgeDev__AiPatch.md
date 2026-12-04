# NetForgeDev/AiPatch

- URL: https://github.com/NetForgeDev/AiPatch
- License: GPL-3.0 | Language: Rust (egui) | Stars: 1 | Last push: 2026-12-03
- Size: 36 files (árbol HEAD; 21 en src/)

## Que es
Aplicación de escritorio portable (un único .exe de unos 20 MB de RAM) que aplica parches de código multi-fichero generados por una IA web (ChatGPT, Claude, Gemini, DeepSeek) usando un protocolo de parche de tokens minimos.
La premisa: pedirle al modelo que reescriba un fichero de 400 líneas para cambiar una sola funcion desperdicia ~4.000 tokens, mientras que un parche con anclas @@ usa del orden de 1.000.
Vigila el portapapeles, detecta los bloques @@ en cuanto el usuario pulsa "Copiar" en el navegador, muestra un diff coloreado y aplica todos los cambios con historial reversible.
Va dirigido a quién trabaja con chatbots web sin terminal y quiere aplicar cambios reales en su proyecto sin reescribir ficheros enteros.

## Stack
- **Rust con egui/eframe** para la UI nativa (sin Electron ni WebView2), icono generado por código con supersampling 4x4 (src/icon.rs).
- Binario portable de un solo fichero, con configuración y copias de seguridad en una carpeta oculta .aipatch junto al ejecutable (src/config.rs, con las variantes PortableNextToExe, SystemAppData y CustomFolder).
- Auto-actualizador propio que consulta las releases de GitHub y hace intercambio in-place del .exe (src/updater.rs), con limpieza del .old residual.
- Integración con Git opcional para clonar repositorios (src/core/git.rs).
- Resource Win32 incrustado en compilación (build.rs con winresource).

## Arquitectura
- **Protocolo @@** (src/prompt.rs y el parser): directivas NEW, EDIT, FIND, WITH, END, con anclas comodin @@... que sustituyen líneas repetidas, ediciones por número de línea @@LINE aplicadas de abajo arriba, y escape literal de @@. Todo cabe en un bloque de código pegable, sin JSON ni escapes.
- **Aplicador con vista previa en seco** (src/core/applier.rs): construye una vista previa completa en memoria, sin tocar disco, manteniendo un *overlay* virtual de ficheros para que varias operaciones se compositionalen; el resultado es una lista de PlannedAction (WriteFile, DeletePath, MovePath, CopyPath) con su diff, avisos y errores.
- **Historico reversible** (src/core/backup.rs): cada aplicación deja un manifiesto (BackupManifest) con las entradas (OriginalFile con nombre almacenado, DidNotExist, OriginalDir), el parche crudo, las operaciones y el estado (APPLIED, PARTIAL, RESTORED), lo que permite restaurar y reaplicar en lote.
- **Empaquetador de contexto** (Smart Context Packer): árbol de carpetas plegable con selección triestado, Exclusión por fila, sintaxis de filtro (extensiones, sufijos, prefijos de ruta, exclusiones y alternativas con coma), modo Outline Only y numeracion compacta de líneas.
- **Integración con Git** (src/core/git.rs): normaliza y valida URLs de repositorio (GitHub, GitLab, Bitbucket, Codeberg, Gitea, SSH o atajo owner/repo) y rechaza entradas que empiecen por guion o contengan espacios (inyeccion de argumentos).

## Las tres mejores ideas
1. **Simulacion completa en memoria antes de tocar el disco, con overlay virtual de ficheros.** src/core/applier.rs construye una vista previa integral sin modificar nada, manteniendo un overlay para que varias operaciones se compongan antes de materializarse. *Por que es buena:* un agente que escribe ficheros necesita poder mostrar "esto es lo que va a pasar" y detectar conflictos antes del primer write; con el overlay, el diff que ve el usuario es el diff real y no una re-simulacion. *Donde esta:* src/core/applier.rs ( PlannedAction, OpStatus, la construcción de la vista previa con overlay virtual).
2. **Protocolo de parche con anclas comodin, que elimina la repetition de código viejo.** La directiva @@... marca "cambia este bloque" sin repetir las lineas afectadas, y las ediciones por @@LINE se aplican de abajo arriba para que los números de línea no se invaliden entre si; el escape literal permite escribir @@ en el contenido. *Por que es buena:* reduce el contexto de entrada de ~3.000 a ~20 tokens por edición sin ambiguedad en la aplicación, y define un formato que cabe en un solo bloque pegable. *Donde esta:* el parser del protocolo y las directivas documentadas en el README y en PROMPT.md.
3. **Historial completo y reaplicable: el manifiesto guarda el parche crudo y cada operación, no solo el resultado.** BackupManifest guarda por entrada el backup del original (o que no existia), el parche crudo, la lista de operaciones y el estado, lo que habilita restaurar y reaplicar en lote con confirmacion. *Por que es buena:* convierte el historial en un registro reproducible: el mismo parche se puede volver a aplicar sobre otro estado del proyecto, que es el único modo de deshacer de verdad cuando el proyecto ha cambiado. *Donde esta:* src/core/backup.rs (BackupManifest, BackupEntry, BackupEntryKind, los estados APPLIED/PARTIAL/RESTORED).

Extras notables: el **Anti-Lazy AI guard** y la protección contra auto-modificacion (la app no se deja sobrescribir a si misma); la conservacion de CRLF/LF y el *fallback* difuso cuando el ancla no casa exactamente; y el boton **Copy File & Error for AI**, que devuelve al modelo el fichero entero más el error para que lo corrija solo.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_coding.rs + rust-core/src/tool_policy.rs**: la idea del **protocolo de parche de tokens minimos con anclas comodin** es directamente aplicable a las herramientas de edición de ficheros que MegaDaemon expone a los agentes. Concreto: añadir a tool_policy.rs un modo de parche por anclas (en vez de reescritura completa), con edición por línea de abajo arriba y escape literal. Ganancia: reducción drastica de tokens por edición, que es el coste dominante del bucle agéntico.
- **rust-core/src/snapshot.rs + rust-core/src/store_manager.rs**: la idea del **manifiesto de parche reproducible** (parche crudo + operaciones + backup del original + estado) encaja con el sistema de snapshots de MegaDaemon: cada edición aplicada por un agente debería dejar un registro reaplicable, no sólo un diff.
- **rust-core/src/script_sandbox.rs + rust-core/src/code_ast.rs**: la idea de la **vista previa en seco con overlay virtual** permite a MegaDaemon simular un lote de operaciones de ficheros y detectar conflictos antes de escribir, que hoy probablemente no existe.
- **rust-core/src/git_ops.rs**: la idea de la **validación estricta de entrada de Git** (rechazar URLs que empiezan por guion, con espacios, o fuera de la lista de esquemas) evita la inyección de argumentos en las invocaciones de git; es una defensa barata que MegaDaemon debería tener en git_ops.rs.
- **rust-core/src/agent_digest.rs + rust-core/src/contexto.rs**: la idea del **Context Packer con modo Outline Only y filtros** (85-95% menos tokens) es aplicable al empaketado de contexto que MegaDaemon ya hace en contexto.rs: un modo "sólo esquema" para cuando el modelo sólo necesita la forma del código.

- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).

**Puerto directo:**

- `src/core/applier.rs` (`PlannedAction`) -> `rust-core/src/agent_coding.rs`.
- `src/core/parser.rs` (`parse_patch`) -> `rust-core/src/snapshot.rs`.
- `src/core/backup.rs` (`BackupManifest`) -> `rust-core/src/script_sandbox.rs`.

## Riesgos
- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).
- **Producto muy atado a Windows**: egui, el resource Win32, el auto-actualizador in-place y el ejecutable portable dependen de Windows; en Linux/macOS la idea del protocolo de parche sigue valiendo, el resto no.
- **El protocolo @@ tiene semantica ambigua**: el comodin @@... necesita reglas precisas de coincidencia (el propio proyecto usa *fallback* difuso). Adoptarlo sin esas reglas puede producir parches ambiguos, que es peor que no tener parche.
- **Riesgo de escritura accidental**: aplicar parches generados por una IA web sin revisión es inherentemente peligroso; el proyecto lo mitiga con vista previa y sandbox de rutas, pero el modelo de amenaza (contenido remoto que se ejecuta en local) no desaparece.
- **1 estrella, push muy reciente, sin tests visibles**: sin señal de madurez; el protocolo está bien descrito en el README, que es la parte valuable, pero la implementación no está auditada.
