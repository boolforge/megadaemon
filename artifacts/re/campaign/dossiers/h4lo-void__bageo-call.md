# h4lo-void/bageo-call

- URL: https://github.com/h4lo-void/bageo-call
- License: AGPL-3.0 | Language: Rust | Stars: 77 | Last push: 2026-12-03
- Size: 1822 files

## Que es
Un asistente de IA para tu **número de teléfono real**: un teléfono Android rooteado (un Pixel de repuesto) con tu SIM hace de teléfono, y un programa en tu ordenador contesta con Gemini Live. Detecta llamadas de ventas y estafas y las entretiene con un cliente curioso hasta 30 minutos, guarda transcripciones y resúmenes. Es self-hosted y open source, con una edición "phone-only" que corre entera en el propio Android.

## Stack
Rust en el lado servidor (`crates/agent/`, `crates/`*) y en el helper rooteado del Android (`android/roothelper/src/` en Rust, con bindings JNI: `crates/agent/src/android_jni.rs`). Gemini Live para voz; ADPCM para audio (`crates/agent/src/adpcm.rs`). Distribución en el teléfono como módulo KernelSU/Magisk (`store/kernelsu/`) o como app instalable. Docker para el lado PC.

## Arquitectura
- `android/roothelper/src/` — el proceso privilegiado del teléfono: `calls.rs` (gestión de llamadas), `sys/calls.rs`, `sys/alsa.rs` (audio), `feeder.rs` (alimentación de audio al modem), `mixer.rs`, `session.rs`, `peer.rs`, `control.rs`, `auth.rs`, `allow.rs` (lista de números permitidos), `life.rs` (ciclo de vida), `proto.rs`, `stream.rs`, `probe.rs`.
- `crates/agent/src/` — el cerebro: `android_jni.rs` (puente al helper), `adpcm.rs`, `ambience.rs`, `appointments.rs`, más el resto de `crates/agent/`.
- `store/kernelsu/` — el módulo de phone-only (`module_id: bageo_ai_call_agent`), alternativa al uplink para PC (`pixelcallai_uplink`).
- Dos ediciones: el "helper" rooteado habla con el PC por uplink; en modo phone-only, el propio módulo corre el agente en el teléfono.

## Las tres mejores ideas
1. **El teléfono real como terminal del agente, con un helper privilegiado mínimo** (`android/roothelper/src/` + el puente JNI `crates/agent/src/android_jni.rs`). El acceso privilegiado (desviar la llamada, inyectar audio) está encapsulado en un proceso pequeño con una superficie explícita (`allow.rs`, `control.rs`, `proto.rs`), mientras la lógica del agente vive en un proceso normal. *Por qué es buena*: separa "el que puede hacer cosas potsivas" del "el que piensa", lo que hace auditables los permisos. *Dónde*: `android/roothelper/src/proto.rs`, `android/roothelper/src/allow.rs`.
2. **Módulo instalable que se desinstala solo al instalar el otro** (los dos ZIPs del README: `bageo-phone-standalone-*.zip` y `bageo-phone-module-*.zip`, con "instalar uno elimina el otro al reiniciar"). *Por qué es buena*: en un dispositivo rooteado, tener dos módulos que se pisan es un desastre; la exclusividad se resuelve en el instalador. *Dónde*: `store/kernelsu/` y la lógica de install del módulo.
3. **Dos ediciones del mismo producto con distinto perfil de coste** (phone-only con la clave gratuita de AI Studio, "no computer, no API fees"). *Por qué es buena*: el mismo agente, ejecutado donde vive el recurso (el teléfono), sin obligar al usuario a tener un PC encendido. *Dónde*: `store/kernelsu/README.md` y la separación `crates/agent` ↔ `android/roothelper`.

## Qué podría tomar MegaDaemon
- **Separación "helper privilegiado mínimo" ↔ "lógica"**: si MegaDaemon va a actuar sobre el sistema (archivos, procesos, hooks de otros agentes), ese mismo patrón vale: un componente con permisos elevados y API mínima + un componente que decide. Punto de integración: el módulo de ejecución de herramientas de `rust-core/src/`.
- **Estados de llamada como estados de sesión**: la lógica de "contestar, esperar,=colgar, transferir al humano" (`crates/agent/src/appointments.rs`, `android/roothelper/src/calls.rs`) es una máquina de estados de sesión con interrupciones humanas — el mismo problema que MegaDaemon tiene cuando un subagente necesita input. La máquina de estados de "esperando aprobación" de `rust-core/src/` puede usar el mismo patrón.
- **Límite de coste por ejecución**: cada llamada tiene presupuesto (30 minutos). Aplicable al motor de delegación: cada subagente con un presupuesto de tiempo/tokens explícito.

## Riesgos
- **AGPL-3.0**: **la licencia más restrictiva de la tanda**. AGPL obliga a que cualquier obra derivada que se use *como servicio de red* publique su código fuente completo. **Nada de este repo puede entrar en MegaDaemon** salvo que MegaDaemon sea AGPL (no lo es, según la info del proyecto) o que las ideas se reimplementen desde cero sin copiar. Documentar es obligatorio y suficiente; copiar es inviable.
- **Requiere root en un Android**: hardware específico (Pixel), SIM real, y un puente de audio al modem. Nada transferible operacionalmente.
- **Riesgo legal/uso**: grabación de llamadas, suplantación de identidad ante terceros y estafas:.single Caller ID, hay jurisdicciones donde esto es ilegal. MegaDaemon no debe adoptar nada de este terreno.
- **También tiene licencia comercial dual** (`COMMERCIAL_LICENSE.md`): el autor vende una excepción. Cualquier uso comercial exige revisar ese documento.
