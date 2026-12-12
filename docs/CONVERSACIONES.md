# The conversation hub


> **What this is:** The conversation hub: the sources, the stores, the tools and routes, the UI view and what each service contributes today.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

> Every conversation the daemon can reach, in one place: the sources, the
> stores, the tools and routes, the UI view, what each service contributes
> today, and what is missing.
> Evidence: the repository at `integracion/nativa-v2` (HEAD `b2d2857a`,
> 2026-12-04) unless a line says otherwise.

---

## Index of this file

1. [The problem the hub solves](#1-the-problem-the-hub-solves)
2. [The sources](#2-the-sources)
3. [The stores](#3-the-stores)
4. [The service catalog](#4-the-service-catalog)
5. [WhatsApp](#5-whatsapp)
6. [The tools and the routes](#6-the-tools-and-the-routes)
7. [The UI view](#7-the-ui-view)
8. [What each service contributes today](#8-what-each-service-contributes-today)
9. [What is missing](#9-what-is-missing)
10. [The names of the contacts](#10-the-names-of-the-contacts)

---

## 1. The problem the hub solves

The daemon had several readers of chat history, each with its own store, and
nothing ever brought them together. The header of
`rust-core/src/sync/conversation_hub.rs:1-40` states it directly:

| Reader | Owns |
|---|---|
| `crate::sync` | the store the **search** reads (`search.conversations`) |
| `crate::sync_chats` | the store the **digest** reads (`conversations.digest`) |
| `crate::antigravity_sessions` | the Antigravity sessions |
| `crate::messaging` | the messaging of the phone |

The measured defect: `sync_chats::merge_all` was never called by the daemon
(only by the `md-sync-chats` CLI), so the store the digest reads stayed
**empty** and the digest reported "0 conversations read" no matter how many
chats the phone had.

The hub fixes it by collecting everything into a neutral model and writing it
into **both** stores, so the search finds it, the digest reads it and the
agent keeps it (`rust-core/src/sync/conversation_hub.rs:30-40`).

Its three stated rules (`:42-46`):

- **Idempotent** — the key is `service::conversation_id` and, inside a
  conversation, the **content** of the message. Importing twice duplicates
  nothing.
- **Honest** — a source that cannot be read is reported as such. Nothing is
  invented; an encrypted chat stays empty.
- **No network unless the source asks for it** — the automatic cycle only
  runs the offline sources.

## 2. The sources

`rust-core/src/sync/conversation_hub.rs:85-137` declares seven source
specifications:

| Source id | What it brings | Kind |
|---|---|---|
| `sync_store` | the AI-app conversations already imported by `sync` | store |
| `chat_store` | the chat conversations already imported by `sync_chats` | store |
| `antigravity_sessions` | the Antigravity sessions | store |
| `messaging_snapshots` | the messaging snapshots of the phone | store |
| `whatsapp` | WhatsApp and WhatsApp Business, read from the device | device |
| `exports` | official export files found on disk | disk |
| `drive` | conversations pushed to Drive | remote |

Two limits are knobs, not constants
(`rust-core/src/sync/conversation_hub.rs:49-63`):

| Knob | Default | Meaning |
|---|---|---|
| `conversations.max_messages` | 2000 | messages kept per conversation |
| `conversations.max_export_bytes` | 67,108,864 (64 MiB) | size of an export file read from disk |

## 3. The stores

The hub writes into two stores on purpose, because two different consumers
read two different stores:

| Store | Read by | Owned by |
|---|---|---|
| the search store (`search.conversations`) | the search index in `crate::sync` | `rust-core/src/sync.rs` |
| the digest store (`conversations.digest`) | the daily digest in `crate::agent_digest` | `rust-core/src/sync_chats.rs` |

The merge is **idempotent at message level**, not at conversation level:
the key is `servicio::conversation_id::message_id`
(`rust-core/src/sync_chats.rs:1-40`). Each service keeps a cursor and only
the new messages are downloaded.

## 4. The service catalog

`rust-core/src/sync_chats.rs:262-280` defines `ServiceKind` (how the data is
reached) and `AccessLevel` (how far the daemon can actually get):

| Kind | Meaning |
|---|---|
| `LocalDb` | the device's local database (with root) |
| `Notifications` | the system notification layer |
| `WebApi` | the service's own API with the user's session |
| `Export` | the official export file on disk |
| `AiLocal` | the existing AI sync engine (`crate::sync`), local route |
| `AiWeb` | the existing AI sync engine (`crate::sync_web`), web route |

`catalog()` (`rust-core/src/sync_chats.rs:305-550`) declares **15 services**.
Every entry carries its data source, the measured schema, the route, what is
still missing and the exact commands to measure it on the phone.

| Service | Label | Kind | Origin | Access | Source |
|---|---|---|---|---|---|
| `whatsapp` | WhatsApp | LocalDb | LocalDb | **Metadatos** | `:312` |
| `whatsapp_business` | WhatsApp Business | LocalDb | LocalDb | **Metadatos** | `:335` |
| `telegram` | Telegram | LocalDb | LocalDb | **Completo** | `:350` |
| `signal` | Signal | Notifications | Notifications | **CifradoNoDescifrado** | `:371` |
| `discord` | Discord | WebApi | WebApi | **Completo** | `:391` |
| `grok` | Grok (xAI) | WebApi | WebApi | **Completo** | `:413` |
| `chatgpt` | ChatGPT | AiLocal | LocalDb | **Completo** | `:439` |
| `claude` | Claude | AiLocal | LocalDb | **Completo** | `:451` |
| `gemini` | Gemini | AiWeb | WebApi | **Metadatos** | `:463` |
| `deepseek` | DeepSeek | AiLocal | LocalDb | **Completo** | `:478` |
| `kimi` | Kimi | AiLocal | LocalDb | **Completo** | `:490` |
| `mistral` | Mistral | AiLocal | LocalDb | **Completo** | `:502` |
| `perplexity` | Perplexity | AiLocal | LocalDb | **Completo** | `:516` |
| `copilot` | Copilot | AiLocal | LocalDb | **Completo** | `:528` |
| `poe` | Poe | AiLocal | LocalDb | **Completo** | `:540` |

**MiniMax is not in the catalog.** It is a provider of the daemon
(`providers.rs`) but there is no conversation service for it. See section 9.

## 5. WhatsApp

WhatsApp has **two** readers, and they disagree on purpose.

### 5.1 The catalog entry (metadata only)

`rust-core/src/sync_chats.rs:312-333` declares the WhatsApp service with
`access: AccessLevel::Metadatos` and this `missing` text:

> the text of the messages: the AES key lives in the AndroidKeyStore and is
> not exportable; it needs an in-process hook (Frida) or the official
> export. **The cipher is not attacked.**

The measured schema it records: `msgstore.db` is SQLCipher (the header is
not a SQLite header) so it is **not readable**, while `wa.db` gives the
contacts (jid, display_name) and the chats (jid, unread_count,
message_count, last_message_time).

### 5.2 The extractor (clear or decrypted)

`rust-core/src/whatsapp_extract.rs` is newer (commit `5dc5fa1e`, 2026-12-04)
and does more. Its header (`:1-25`) describes two paths:

1. `msgstore.db` in clear (SQLite): copied with its WAL and read.
2. `msgstore.db.crypt14` / `.crypt15`: decrypted with the `key` file
   (AES-256 in CTR mode, the one GCM uses) and the resulting SQLite is read.

Two properties worth knowing:

- **The layout of the encrypted copy is discovered, not assumed** — where the
  key is, where the nonce is and how many header bytes the file has are
  found by trying combinations until the first decrypted block is the SQLite
  header, so it does not depend on the WhatsApp version.
- **The GCM authentication tag is not checked.** With another key the result
  is not SQLite and the file is discarded.
- **Nothing is translated**: the text of every message is stored as it is
  (`:25`).

`NEWEST_PER_CHAT = 200` (`rust-core/src/whatsapp_extract.rs:47`) — commit
`b2d2857a` records why: the first import used to read the **oldest** 5,000
messages of the whole database, spread over 117 chats, which made a
conversation from 2024 useless. The cap is now per chat.

The catalog entry and the extractor therefore describe **different**
capabilities. Which one the daemon uses at runtime is **NOT VERIFIED** by
static reading.

## 6. The tools and the routes

| Surface | Detail | Evidence |
|---|---|---|
| MCP tool `get_conversation` | declared in the tool catalog; it was **declared twice**, fixed in commit `afe1173b` (2026-12-04) | commit message |
| `POST /api/v2/tools/<name>` | the conversations hub was **not** in this chain; fixed in commit `de4df122` (2026-12-04) | commit message |
| `POST /api/sync/run` | runs `sync::run_sync(services, cookies)` | `rust-core/src/cockpit_server.rs:3689-3703` |
| `GET /api/v2/eventos` | server-sent events | `rust-core/src/cockpit_server.rs:2252` |
| `GET /api/v2/logs/descargar` | log download | `rust-core/src/cockpit_server.rs:2292` |
| `POST /api/tool/<name>` | asks three registries (`mcp_ext`, `android`, `adb`) through `voice_runtime::despachar_tool` | `rust-core/src/cockpit_server.rs:3717-3735` |

Commit `9d469204` (2026-12-04) is the one that made the hub real: "the
conversation hub imports EVERY source and the digest finally reads them".

## 7. The UI view

`web/cockpit_v2.html` has a `conversations` view (`data-view="conversations"`,
`id="view-conversations"`). Commit `186f1d62` (2026-12-04) is the feature:
"the conversations can be **seen** (list, search and open with every
message)".

The view sits in the same cockpit as the other 20 views; see
[`ARQUITECTURA.md`](ARQUITECTURA.md#4-the-web-ui) for the full list.

## 8. What each service contributes today

Read this as "what the daemon can get **right now**", with the measured
limits of the catalog:

| Service | Contributes | Limit stated in the catalog |
|---|---|---|
| WhatsApp | chat list, message counts, last-message times | message text needs an in-process hook or the official export (catalog entry); the extractor in `whatsapp_extract.rs` goes further — see section 5 |
| WhatsApp Business | the same shape | same |
| Telegram | full text | the `message` column format changes between versions; the schema is detected by columns |
| Signal | notification layer only | the whole content is missing; the cipher is deliberately not attacked |
| Discord | full text via the official API or the official export | the token must be pasted once and stored in a 0600 file |
| Grok | full text via the web session cookies | the Android package `ai.x.grok` is not mapped yet |
| ChatGPT | full text from the local conversation DB | nothing |
| Claude | full text from the local DB | nothing |
| Gemini | metadata only | the Android app keeps no local history; the web pull needs the real account's `__Secure-1PSID` cookie (the harvested session is a guest one) |
| DeepSeek, Kimi, Mistral, Perplexity, Copilot, Poe | full text from the local DB | nothing |
| Antigravity | sessions, via `antigravity_sessions` (a separate reader, not a `sync_chats` service) | — |

## 9. What is missing

| Gap | Evidence | State |
|---|---|---|
| **MiniMax conversations** | MiniMax is absent from `sync_chats::catalog()` (the 15 services above) while it is a provider in `providers.rs` | not started |
| **Telegram clients** (Telegram X, Desktop, the web session) | the catalog knows only the official Android app's `org.telegram.messenger` databases (`:350`) | not started |
| **WhatsApp clients** (Business is listed but metadata-only; no desktop/linked-device store) | `:335` | partial |
| **ChatGPT / Claude / Gemini / DeepSeek / Grok / Kimi clients** beyond the official Android apps | the catalog declares one local DB or one web route per service | partial: one client per service |
| **Antigravity conversations in the hub** | `antigravity_sessions` is a hub source (`conversation_hub.rs:101`) but is not a `sync_chats` service and has no catalog entry with access level, schema and route | partial |
| **Which WhatsApp path the daemon uses at runtime** | the catalog says metadata-only; `whatsapp_extract.rs` decrypts | **NOT VERIFIED** |
| **Signal content** | deliberately out of scope (the key is device-bound) | by design |
| **Gemini's real account cookie** | the harvested session is a guest session | blocked on the user |
| **No export-file format discovery** | the `exports` source reads official export files, but the accepted formats are **NOT VERIFIED** statically | unknown |
| **No per-source freshness in the UI** | the hub reports the state of the last import, but the UI view is not documented here | unknown |

Nothing in this section is a plan: each row is either a gap visible in the
code as it stands today or a measurement that could not be taken from the
repository.

---

## 10. The names of the contacts

MEASURED (2026-12-04, the boss): "copy the contacts of the mobile phone into
MegaDaemon and make WhatsApp, Telegram, Nagram and the others able to see the
names, so I do not just see the damn number or id".

### Where the names come from

`rust-core/src/contacts.rs` copies the database of the provider of contacts of
the device (`contacts2.db` with its `-wal` and its `-shm`, 0600, under
`<state>/contacts/`) and reads it as root:

| Table | What it gives |
|---|---|
| `raw_contacts` | one row per contact: `display_name`, `account_id`, `starred`, `deleted` |
| `accounts` | `_id`, `account_name`, `account_type` (Google, Samsung, the SIM, WhatsApp) |
| `data` + `mimetypes` | the name (`.../name`), the phones (`.../phone_v2`), the emails (`.../email_v2`), the nickname and the organization |

MEASURED on the phone (2026-12-04): the provider is the Samsung one
(`com.samsung.android.providers.contacts`), with 1,929 contacts and 9,465 rows
of data. That provider has **no** `account_name`/`account_type` columns in
`raw_contacts` (the account is joined through `accounts`), so the reader
introspects the real columns instead of assuming the AOSP ones.

### How a conversation gets its name

The index is consulted when a conversation is READ, not when it is imported: a
contact that is added to the phone shows its name at once, without importing
again. A handle is matched by its digits (the whole number and its last
`conversations.contacts_match_digits` digits, 9 by default) or by its email in
lower case.

| Service | What the extractor stores | What the reader shows |
|---|---|---|
| WhatsApp | `peer_phone` = the digits of the JID (`34600000000@s.whatsapp.net`); the title is the `subject` of a group or the JID | the name of the contact when the title is a JID |
| Telegram and its forks | the name the owner saved in the app (`user_contacts_v7`: `fname` + `sname`), then `users.name` (`first;;;last`); `peer_phone` from `user_phones_v7` joined by `key` | the name of the contact when the title is an id or the raw name |
| Signal, Molly and the rest | `peer_phone` when the app knows it | the name of the contact |

### Signal and its forks (Molly)

`rust-core/src/signal_extract.rs` discovers every package of the device with a
`databases/signal.db` (the official client, `im.molly.app`, `org.mollyim.molly`,
`org.mollyim.mollytester` and the forks that nobody knew) and reads the
messages, the threads and the recipients when the database is plain SQLite.

MEASURED (2026-12-04, the phone): Molly keeps `signal.db` **encrypted with
SQLCipher** (its first 16 bytes are not the magic of SQLite). The passphrase is
`pref_database_encrypted_secret` of `shared_prefs/im.molly.app.xml`, wrapped by
a key of the AndroidKeyStore (`shared_prefs/MasterKeys.xml` holds
`master_secret` and `encryption_iv`), and a key of the TEE cannot be exported:
the daemon does not decrypt it and does not invent anything, it reports
`encrypted` with the reason. The owner has the switch that makes it readable:
Molly has the setting **Data at rest > Database encryption**; with it off the
database is plain SQLite.

| Tool | What it does |
|---|---|
| `signal_estado` | which clients are installed, where their database is and whether it is encrypted |
| `signal_sync` | reads the conversations of every client whose database can be read (the newest messages per thread the first time, then only what is newer than the cursor) |

The title is replaced ONLY when the stored one is a handle (a number, a JID, an
id or the raw `first;;;last`); a real name is never overwritten. The raw handle
stays in `handle` and the contact in `contact`, so the UI paints the name and,
small, the number it came from.

### The tools and the knobs

| Tool | What it does |
|---|---|
| `contacts_status` | what the device has and what the store holds (no secrets) |
| `contacts_sync` | copies the contacts of the phone into the store (idempotent) |
| `contacts_search` | searches the contacts by name, phone or email |

The knobs: `conversations.contacts_enabled` (resolve the names when a
conversation is read), `conversations.contacts_max` (how many contacts are
imported) and `conversations.contacts_match_digits` (the trailing digits that
identify a phone).
