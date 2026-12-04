# dorofiykolya/Cusage

- URL: https://github.com/dorofiykolya/Cusage
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 254 files

## Que es

Panel local y CLI para quien usa varias suscripciones de Claude: ver que cuenta tiene hueco para otra sesion, cuando se reinician sus limites y que muestra Claude sobre su proximo pago. Ademas permite abrir un proyecto en Claude Code bajo la cuenta que elijas. macOS, Windows y Linux. La caracteristica que lo distingue del resto de la familia quota-dashboard es el **handoff**: cambiar de cuenta sin perder la conversacion en curso.

## Stack

Workspace Rust con un crate de dominio (cusage-core, con anyhow, serde, serde_json, tempfile) mas la app Tauri en ui/. JavaScript en ui/ y plugins/, un marketplace de plugins en .claude-plugin/, docs en varios idiomas (docs/uk.md y una guia visual dentro de la app), scripts/ y tests/. Casks con Homebrew (Casks/) y artefactos signed para macOS, msi para Windows y AppImage/deb para Linux. MIT.

## Arquitectura

- crates/core/src/lib.rs - el dominio: Window, Bonus, Billing, Account, Removal, Snapshot, con add_account, insert_account, rename_account, elapsed_at_observation, checked_name.
- crates/core/src/desktop_sessions.rs - el descubrimiento de sesiones de escritorio: Session, SyncSource, Resolved, Origin, DescriptorHash, Focus, con bound_inventory, directory_below, ordinary_locations, origins, uuid, nested_dirs, is_code_record. El **DescriptorHash** permite detectar si una sesion sigue siendo la misma.
- crates/core/src/chats.rs y chats/shutdown_merge.rs - el historico de chat y su fusion: Chat, Handoff, Entry, Summary, Transfer, Record, con valid_id, link, directory, make_directory, verified, operation_lock_file, operation_lock. Hay un **operation_lock** y un directorio verificado: los ficheros de sesion del cliente se manipulan con mas cuidado del habitual.
- crates/core/src/launch.rs - el lanzamiento bajo una cuenta concreta: Opened, LockedProfile, con private_dir, launch_for, account_root, lock_account_profile, launch_data, profile_path, default_slot, desktop_profile_path. Cada cuenta tiene su directorio de perfil, bloqueado mientras se usa.
- crates/core/src/multi_desktop.rs - la gestion de varias cuentas de escritorio: Action, Launcher, Peer, Report, Store, Item, con registered_launchers, profile_for, name_ok, path_kind, below, read_small.
- crates/core/src/code.rs - el bridge con Claude Code: Bridge, Identity, SignedOut, ResponseMark, con profile, is_paired, paired_person, same_paired_identity, read_json, save_json, profile_lock.
- crates/core/src/chat_sync.rs - la sincronizacion y el reinicio: Status, PendingRestart, Item, Issue, Profile, Candidate, con track_opened_desktop, configure, tick.

## Las tres mejores ideas

1. **El handoff de conversacion con directorio verificado y operation lock.** chats.rs -> operation_lock_file / operation_lock y el campo verified: al cambiar de cuenta, la conversacion se traslada a la sesion nueva con un candado sobre la operacion, de modo que dos handoffs simultaneos no corrompen el historico. Es la operacion mas delicada de toda la familia quota-dashboard y aqui esta tratada como tal.
2. **Cada cuenta de escritorio tiene su propio perfil en disco, bloqueado mientras se usa.** launch.rs -> account_root, private_dir, lock_account_profile, LockedProfile. Se replica lo que hacen los navegadores con los perfiles: aislar el estado de cada identidad en su propio directorio y serializar su uso. Sin esto, cambiar de cuenta deja residuos cruzados.
3. **El hash del descriptor para saber si una sesion sigue siendo la misma.** desktop_sessions.rs -> DescriptorHash. Antes de mostrar, listar o mover una sesion, se comprueba que su descriptor no ha cambiado (por ejemplo, que el cliente no la haya reescrito). Es la version barata y honesta del control de concurrencia optimista.

## Qué podría tomar MegaDaemon

- rust-core/src/api_registry.rs + rust-core/src/secretos.rs: el patron de perfil por identidad con bloqueo, para los varios bridges (Antigravity, Codex, Claude Code) que MegaDaemon gestiona. Cada bridge con su directorio de perfil y su lock.
- rust-core/src/sync_chats.rs + rust-core/src/sync.rs: el handoff de sesion entre proveedores es el caso "el agente cambio de cuenta a mitad de una conversacion"; el patron de operacion bloqueada y directorio verificado aplica.
- rust-core/src/movil.rs: el concepto de multi-desktop con peer y perfil por identidad.

Ganancia: transicion segura entre identidades de proveedor sin perder estado ni mezclar datos entre cuentas.

**Puerto directo:**
- `crates/core/src/lib.rs` (`now, data_dir, database) -> `rust-core/src/api_registry.rs`
- `crates/core/src/desktop_sessions.rs` (`bound_inventory, directory_below, ordinary_locations) -> `rust-core/src/sync_chats.rs`
- `crates/core/src/chats.rs` (`valid_id, link, directory) -> `rust-core/src/movil.rs`
- `chats/shutdown_merge.rs` -> `rust-core/src/movil.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Toca ficheros de otros**: la modificacion de los ficheros de sesion y de configuracion de Claude Code es una operacion invasiva sobre software de terceros que cambia rapido. Cualquier adaptacion necesita backup y verificacion (el propio codigo lo hace con verified y DescriptorHash).
- **Bloqueos y perfiles**: el lock por cuenta puede quedar colgado si el proceso muere; hay que pensar el caso de recuperacion (el repo tiene chat_sync.rs -> PendingRestart).
- **Madurez**: 254 ficheros, 0 estrellas, guia parcialmente en espanol/ucraniano. Tomar el patron del handoff.
