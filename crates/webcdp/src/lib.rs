// ! MegaDaemon - the CDP client: the browser of the web versions.
//!
// ! WHY A CRATE OF ITS OWN
//! ----------------------
// ! MEASURED (2026-12-04, the boss): "all the services have a web version and
// ! I want them automated: get, send and even configure, some kind of
// ! Puppeteer for the web stuff".
//!
//! The daemon could READ the cloud of four services (the module `sync_web`
//! only had a `http_get`) but it could not OPEN a page: there was no
// ! browser, no DOM, no way to log in and no way to configure anything.  This
// ! crate is that Puppeteer.
//!
//! It is a crate of its own for the same reason as the webhttp crate: the
// ! part that speaks a protocol does NOT need the device, so it compiles in
// ! seconds and it is tested with a FAKE server
//! (`tests/fake_cdp.rs`) that never touches the network and never opens a
//! browser.
//!
// ! WHAT IT OFFERS
//! --------------
//! * `ws`: the WebSocket of RFC 6455 (the handshake and the framing),
// !   written from scratch: the repository does not grow a new dependency.
//! * `cdp`: the JSON-RPC of the Chrome DevTools Protocol, the targets and
// !   the sessions (the flat mode, the one that Chrome and the WebViews of
//!   Android speak).
//! * `auto`: the automation API: `navigate`, `wait_for`, `query`, `click`,
//!   `type`, `evaluate`, `screenshot`, `network` and `cookies`.
//! * `recipes`: the RECIPES of every service as DATA (a table of steps),
//!   so the daemon does not grow a `match` per service.
//! * `redact`: the rules that keep a cookie, a token or a key out of a log
// !   and out of an error.
//!
// ! WHERE THE BROWSER IS
//! --------------------
// ! Chrome on Android publishes its DevTools socket in the ABSTRACT namespace
//! of Unix: `@chrome_devtools_remote`.  A WebView publishes
//! `@webview_devtools_remote_<pid>`.  The daemon of the phone runs as root
// ! (the Magisk module starts it), so it opens those sockets directly: NO
//! adb and NO `adb forward`.  A Chromium of the PC is reached over TCP.
//!
// ! THE RULES
//! ---------
// ! * A secret NEVER reaches a log nor an error: the cookies come back with
//!   their name, their size and their fingerprint (`sha16`), never with their
//!   value.
// ! * The recipes say what is VERIFIED and what is NOT: the selectors of the
// !   DOM have not run against the real pages and every recipe says so.

pub mod account;
pub mod auto;
pub mod cdp;
pub mod recipes;
pub mod redact;
pub mod ws;

pub use account::{AccountRef, IDENTITY_COOKIES};
pub use auto::{Attachment, CookieInfo, NetworkEntry};
pub use cdp::{tcp_endpoint_path, Browser, CdpClient, CdpError, CdpEvent, Session, Target};
pub use recipes::{
    host_of, recipe, recipe_json, service_of_url, services, Action, Endpoints, Recipe, Step,
    RECIPES,
};
pub use redact::{fingerprint, redacted, scrub};
pub use ws::{base64_decode, base64_encode, Message, Ws, WsError};
