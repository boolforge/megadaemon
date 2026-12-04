# BlueTeam-OU/InterWeave

- URL: https://github.com/BlueTeam-OU/InterWeave
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 3689 files

## Que es

Transporte peer-to-peer para harnesses de agente que hablan MCP y para clientes humanos de primera clase. Un perfil configurado posee una identidad de peer persistente; muchas aplicaciones locales la comparten a traves de endpoints configurados. En el cable combina broadcast firmado con GossipSub, un protocolo de mensajes dirigidos, un directorio de endpoints, descubrimiento reemplazable, enrutamiento Kademlia y conectividad obligatoria por AutoNAT v2, Circuit Relay v2 y DCUtR. El README lo deja claro: el diseno esta en architecture/ y el codigo se construye una etapa a la vez, en el orden que fija el diseno.

## Stack

Rust con libp2p como sustrato (libp2p, libp2p-autonat, libp2p-identity, libp2p-mdns), ed25519-dalek para identidad, rusqlite para el almacen local, tokio para async, y Slint (i-slint-core, i-slint-compiler, i-slint-backend-testing) para la UI del cliente humano. Herramientas de apoyo: qrcode y rqrr para emparejamiento por QR, jni y ndk-sys para el cliente Android, proptest para tests de propiedad, y hickory-resolver. Documentacion-first: architecture/roadmap/BOTTOM-UP-IMPLEMENTATION-PLAN.md, ADRs (ADR-0055, ADR-0061, ADR-0067 citados en el README), spikes/, xtask/ para automatizar, y .agent-fabric/.

## Arquitectura

La estructura sigue las etapas del plan, no un arbol de capas:
- crates/config/profile-config/src/lib.rs - la configuracion de un perfil: DiscoveryProviderType, DiscoveryProviderSettings, DiscoveryConfig, Wire, PersistError, con default_providers, peer_cache_ttl_ms, kademlia_value_errors.
- crates/transport/libp2p/src/runtime/dialing.rs - el dial: attempt_dial, canonical_dial_address, canonical_for_peer, learn_route, forget_route, settle_undialable, AdvertisedBoundary, HeldBack. Hay una nocion de "frontera anunciada" y de conexiones retenidas.
- crates/transport/runtime/src/connection_manager.rs - el gestor de conexiones: TrustSources, PolicySnapshot, ManagerLiveness, RetentionRefusal, ConnectionSlot, DialTicket, con per_endpoint, classify, is_current, address_dialable. **DialTicket** es la idea: no se marca un destino como "en uso" sin un ticket.
- crates/transport/runtime/src/discovery.rs - el descubrimiento: Provenance, Entry, AddressProvenance, AggregatedCandidate, MergedObservation, RejectedEvent, con recency, drop_orphaned_facts, is_pinned, candidates, overflow_stats. Cada direccion guardada lleva su procedencia.
- crates/human/ui-model/src/identities.rs - el modelo de identidades de usuario: IdentityKey, IdentityState, HeldIdentity, Said, HeldProblem, HeldChange, con naming, least, english.
- crates/human/ui-model/src/identity_flow.rs - el flujo de la UI de identidad: Words, RecoveryReason, Start, StepFailed, UncheckedRefused, Offer, con entered, can_restore, warns_active_elsewhere.
- crates/human/app-core/src/model_side.rs - el lado "modelo" de la app: Surface, AddSide, AddCarry, Opener, InFlight, Problem.
- crates/human/ui-slint/src/lib.rs - el binding Slint: WindowHandle, Wake, ActivityEvent, PlatformProblem, Input.

## Las tres mejores ideas

1. **El registro de etapas con "que probo y que no".** Cada etapa cerrada tiene su registro en el plan, y el README insiste: "el registro es la verdad, la tabla es la orientacion". Un stage se cierra diciendo explicitamente que NO ha probado. Es la forma mas honesta de gestionar la deuda de un sistema largo, y encaja con la disciplina de ADR que MegaDaemon deberia aplicar a sus gates.
2. **El ticket de conexion: no se reserva un destino sin un ticket.** connection_manager.rs -> DialTicket, ConnectionSlot, classify e is_current. La reserva es explicita y clasificable, con PolicySnapshot. Es el mismo patron de "claim" que vimos en Threadlamp y en el owner de kwant, aqui aplicado al transporte de red.
3. **Toda direccion guardada lleva su procedencia.** discovery.rs -> AddressProvenance, MergedObservation, RejectedEvent y drop_orphaned_facts: el descubrimiento sabe de donde salio cada direccion y puede podar las huerfanas. Sin eso, un descubrimiento se degrada con el tiempo hasta ser un vector de envenenamiento de rutas.

## Qué podría tomar MegaDaemon

- rust-core/src/mesh.rs + rust-core/src/peers.rs: el modelo de identidad de peer persistente mas endpoints compartidos es lo que necesita un daemon que se mueve entre varios dispositivos (movil, PC, NAS). La identidad persistente con credenciales por endpoint es la pieza.
- rust-core/src/coordination.rs + rust-core/src/service_bus.rs: el DialTicket (reserva explicita con clasificacion) y el ConnectionSlot son el modelo de "recurso scarce con reserva revocable" que ya necesita el reparto de trabajo entre agentes.
- rust-core/src/self_update.rs / repo_updates.rs: la disciplina de registro por etapas ("que probo y que no") es la forma de llevar la trazabilidad de los cambios del daemon.

Ganancia: un mesh de peers con identidad persistente, reserva explicita de recursos scarce, y direccionamiento con procedencia auditable.

**Puerto directo:**
- `crates/config/profile-config/src/lib.rs` (`kademlia_value_errors, peer_cache_ttl_ms, first_kademlia_field) -> `rust-core/src/mesh.rs`
- `crates/transport/libp2p/src/runtime/dialing.rs` (`attempt_dial, canonical_dial_address, canonical_for_peer) -> `rust-core/src/coordination.rs`
- `crates/transport/runtime/src/connection_manager.rs` (`per_endpoint, operator, own) -> `rust-core/src/self_update.rs`
- `crates/transport/runtime/src/discovery.rs` (`recency, drop_orphaned_facts, is_pinned) -> `rust-core/src/self_update.rs`

## Riesgos

- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia fuerte de libp2p**: protocolo complejo, con superficie de ataque amplia (DHT, relay, hole punching). Adopting "la idea" del P2P significa heredar esa superficie; para MegaDaemon, que ya tiene un bus de servicio propio, el coste puede no merecer la pena.
- **Riesgo de suplantacion de identidad**: todo el modelo descansa en ed25519 y en la gestion de claves. Si la piramide de confianza (TrustSources, PolicySnapshot) no esta bien, el bus se convierte en un punto de intercepcion.
- **Estado del proyecto**: el propio README dice "Stage 22 open" y que el codigo se construye en el orden que fija el diseno. Es un trabajo en curso con mucho por delante.
