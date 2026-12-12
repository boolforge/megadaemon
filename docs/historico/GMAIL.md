# REPORT — the lane of GMAIL (MegaDaemon)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the Gmail lane report.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CONVERSACIONES.md](../CONVERSACIONES.md).
> **Nothing was deleted:** the full text is below, unchanged.

Date: 2026-12-04.  Base: `4dd0038d`.  Branch: `lane/gmail`.
Nothing was pushed, nothing was committed, nothing was written on the phone
and the daemon was NOT restarted: this lane was **read-only** on the device.

---

## 1. The short answer

* The phone has **SEVEN** Google accounts (not three).
* **ONE** of them is reachable today: `jfcarrb@gmail.com`, with the
  credential that the daemon already had for Drive (its scopes already
  include `https://mail.google.com/`, so the Gmail API answers with it).
* The credential of the **sandbox** (`/workspace/md-secrets`) is **REVOKED**:
  the token endpoint answers `invalid_grant`.
* The **other SIX** accounts need a token of their own.  A Google token
  belongs to ONE account: there is no way around the consent screen, and
  nobody (not the daemon, not this lane) can cross it.  The owner clicks.
* The OAuth client of the instance **does not accept the device flow**
  (`invalid_client`: "Invalid client type."), so the consent of this lane is
  the **loopback** one, which the endpoint of authorization **does** accept.

---

## 2. What was MEASURED (with the commands)

### 2.1 The accounts of the phone — SEVEN, not three

The task said three; the truth is seven.  The source is the table `accounts`
of the provider of contacts of the phone
(`/data/data/com.samsung.android.providers.contacts/databases/contacts2.db`,
the Samsung provider: the AOSP one is NOT on this phone).

```
/data/data/com.termux/files/usr/bin/python3 -c "import sqlite3;\
c=sqlite3.connect('file:/data/data/com.samsung.android.providers.contacts/databases/contacts2.db?mode=ro',uri=True);\
rows=[r for r in c.execute('select _id,account_name,account_type,x_is_default from accounts') if r[2]=='com.google'];\
print('N_GOOGLE',len(rows));[print(r[0],r[1],'default' if r[3] else '') for r in rows]"
```

```
N_GOOGLE 7
3 jfcarrb@gmail.com default
103 timofonic@gmail.com
104 inesbenitezmendez@gmail.com
113 josefranciscocarrascobenitez@gmail.com
211 betrayaldonairejohn@gmail.com
214 darkataro@gmail.com
217 juanperezroldan763@gmail.com
```

(The table has 30 rows: the phone, the two SIMs, the aggregator, WhatsApp and
the seven Google accounts.)

### 2.2 The credential of the SANDBOX is revoked

`/workspace/md-secrets/gdrive_credentials.json` (and `application_default_credentials.json`,
the same file) has the shape of an `authorized_user` credential:

| key | length | sha16 |
|---|---|---|
| `client_id` | 72 | `dca5dd23999fbd68` |
| `client_secret` | 35 | `254b360e610556e7` |
| `refresh_token` | 127 | `98aae1c7db713eae` |
| `type` | 15 | `authorized_user` |
| `account` | 0 | (empty) |

The refresh fails:

```
POST https://oauth2.googleapis.com/token
-> HTTP 400 {"error":"invalid_grant","error_description":"Token has been expired or revoked."}
```

**Nobody can read the mail with the credential of the sandbox.**

### 2.3 The credential of the PHONE works and it IS a Gmail account

`/data/adb/megadaemon/state/gdrive_credentials.json` (313 B, mode 0600) has
the SAME client (`client_id` sha16 `dca5dd23999fbd68`) and a DIFFERENT refresh
token (sha16 `1c15b59cdc31f4b3`).  It refreshes:

```
POST https://oauth2.googleapis.com/token  -> HTTP 200, expires_in 3599
scope = https://www.googleapis.com/auth/presentations
        https://www.googleapis.com/auth/drive
        https://www.googleapis.com/auth/spreadsheets
        https://www.googleapis.com/auth/tasks
        https://www.googleapis.com/auth/webmasters
        https://www.googleapis.com/auth/youtube
        https://www.googleapis.com/auth/yt-analytics.readonly
        https://mail.google.com/            <-- THE GMAIL OF THE ACCOUNT
        https://www.googleapis.com/auth/contacts
        https://www.googleapis.com/auth/calendar
        https://www.googleapis.com/auth/documents
        https://www.googleapis.com/auth/cloud-platform
        https://www.googleapis.com/auth/forms
        https://www.googleapis.com/auth/analytics.edit
```

and the Gmail API answers with it:

```
GET gmail/v1/users/me/profile
-> {"emailAddress":"jfcarrb@gmail.com","messagesTotal":2497974,
    "threadsTotal":438049,"historyId":"147763095"}

GET gmail/v1/users/me/labels   -> the labels (CHAT, SENT, INBOX, ...)

GET gmail/v1/users/me/messages?maxResults=2&q=is:unread
-> {"messages":[{"id":"1a242bdd8600f348","threadId":"1a242bdd8600f348"},
               {"id":"1a24273264f39888","threadId":"1a24273264f39888"}],
    "nextPageToken":"11425621082906904305","resultSizeEstimate":201}

GET gmail/v1/users/me/messages/<id>?format=full
-> keys: historyId, id, internalDate, labelIds, payload, sizeEstimate, snippet, threadId
   payload.mimeType = multipart/alternative, 2 parts: text/plain (7868 B) + text/html (131 420 B)
   internalDate = 1796416067000 (ms), labelIds = [UNREAD, CATEGORY_SOCIAL, INBOX]
```

The shape of the answer is EXACTLY the one that `gmail.rs::parse_message`
expects (that is why the parser was written against it).

### 2.4 The device flow is NOT available for this client

```
POST https://oauth2.googleapis.com/device/code
     client_id=<the client of the instance>&scope=https://www.googleapis.com/auth/gmail.readonly
-> HTTP 401 {"error":"invalid_client","error_description":"Invalid client type."}
```

The lane answers this honestly: `gmail_accounts` probes the endpoint and says
`device_flow.supported = false` with the literal error.

### 2.5 The loopback IS accepted

```
GET https://accounts.google.com/o/oauth2/v2/auth
    ?client_id=<the client>&redirect_uri=http://127.0.0.1:8087
    &response_type=code&scope=https://www.googleapis.com/auth/gmail.readonly
    &access_type=offline&prompt=consent&include_granted_scopes=true
-> HTTP 200 (the sign-in page of Google), NO `redirect_uri_mismatch`
   (the same with `http://localhost:8087`)
```

So the consent of this lane is the **loopback**: the daemon listens on
`127.0.0.1:<port>` of the device, the owner opens the URL, Google sends the
browser back to the listener and the daemon exchanges the code.

And the exchange answers (with a code that does not exist, of course: the
real one only the owner can get):

```
POST https://oauth2.googleapis.com/token
     grant_type=authorization_code&code=4%2F0THIS_CODE_DOES_NOT_EXIST
     &client_id=<the client>&client_secret=<the secret>
     &redirect_uri=http://127.0.0.1:8087
-> HTTP 400 {"error":"invalid_grant","error_description":"Bad Request"}
```

So the shape of the request of the consent is the one that Google answers:
the code, the client, the secret and the redirect URI of the loopback.

### 2.6 The OAuth client is SHARED

The `client_id` of the instance is the same for every account: only the
refresh token changes.  That is why the lane asks the owner for a token of
THIS client (the one of Drive) and does not need a new client per account.

---

## 3. What was built

### 3.1 `rust-core/src/gmail.rs` (the whole lane, 2 391 lines)

| part | what it does |
|---|---|
| the accounts | the Google accounts of the phone (the table `accounts` of the provider of contacts) **plus** the ones the owner has connected.  One token per account. |
| the vault | `<state>/gmail/<sha16>.json`, mode 0600, one file per account.  The NAME of the file is the sha16 of the address, never the address.  The token is never printed, only its fingerprint. |
| the reader | the Gmail API v1: `users.messages.list` (the query `q`), `users.messages.get` (`format=full`), `users.threads.get`, `users.labels.list`, `users/me/profile`.  The token is refreshed with the grant `refresh_token` and cached per account (it is renewed 60 s before it expires, and again after a 401). |
| the parsing | the payload of the message is walked: the headers by name, the `text/plain` part (or the `text/html` without markup), the attachments, the date in seconds.  **The text is kept verbatim: it is never translated and never modified.** |
| the store | what is read goes into the store of the conversations with the service `gmail` and the account inside the document (`id = <cuenta>:<hilo>`), so the search and the digest see it.  The merge is by the identifier of the message (a re-read never duplicates and never loses). |
| the consent | the loopback flow (the URL of Google, the exact steps and the exchange of the code), with the second way (the owner copies the `code` of the address bar when the browser is on another device). |
| the redaction | `redact()` hides the tokens of Google (`ya29.…`, `1//…`, `GOCSPX-…`) on top of the policy of the instance (`megadaemon-redact`).  Every error that leaves the module goes through it. |

### 3.2 The tools (the catalog of MCP)

| tool | what it does |
|---|---|
| `gmail_accounts` | the accounts and their state: which one is connected, which one needs the consent, the source of the token, the sha16 of the token, the scopes and the profile of the connected one.  It also says whether the device flow is available. |
| `gmail_messages` | the headers of the messages of an account (`account`, `q`, `label`, `max_results`, `page_token`). |
| `gmail_message` | ONE message, whole.  It goes to the store of the conversations. |
| `gmail_search` | the query of the Gmail API against the connected accounts; every hit is READ and stored.  With `local=true` it searches the store instead of the API. |
| `gmail_sync` | the newest messages of an account, imported into the store. |
| `gmail_consent` | the URL of Google and the exact steps to click; with `code` it finishes a consent done on another device. |

### 3.3 The routes (`/api/v2/...`)

```
GET  /api/v2/gmail/accounts
GET  /api/v2/gmail/messages?account=&q=&label=&max_results=&page_token=
GET  /api/v2/gmail/message?account=&id=
GET  /api/v2/gmail/search?q=&account=&max_results=&local=
GET  /api/v2/gmail/sync?account=&max_messages=
GET  /api/v2/gmail/consent          (the consent that is waiting)
POST /api/v2/gmail/consent          {"account":..., "code":...}
```

### 3.4 The knobs (the section `gmail` of the configuration)

`timeout_global_s`, `timeout_connect_s`, `messages_default_limit`,
`messages_limit_max`, `search_default_limit`, `search_limit_max`,
`sync_default_limit`, `sync_limit_max`, `body_max_chars`, `snippet_max_chars`,
`token_renew_margin_s`, `consent_port`, `consent_timeout_s`, `vault_dir`,
`contacts_data_root`, `accounts_refresh_s`.

The gate says **1016 of 1016** knobs are read with the same type and the same
default (16 more than before this lane).

### 3.5 The cockpit (`web/cockpit_v2.html`)

A card of **Gmail** at the top of the view *Conversations*: the table of the
accounts (the connected ones and the ones that wait for the consent), the
button that starts the consent, the URL and the steps, and the box to paste
the code when the browser is on another device.  The service `gmail` appears
by itself as a chip of the list of the conversations when the store has mail.

---

## 4. What works today

* `jfcarrb@gmail.com` is readable **today**, with the credential that the
  daemon already had (nothing has to be installed and no consent is needed
  for THIS account): the profile, the labels, the list with the query `q` and
  the whole message are proven against the live API.
* The reader of the module is the one of the API v1 and its shape was
  measured against the live answer (see 2.3).
* The store, the merge, the separation of the accounts and the redaction are
  proved by the tests of the isolated crate.

## 5. What is blocked on the consent of the owner

The SIX other accounts:

```
timofonic@gmail.com
inesbenitezmendez@gmail.com
josefranciscocarrascobenitez@gmail.com
betrayaldonairejohn@gmail.com
darkataro@gmail.com
juanperezroldan763@gmail.com
```

### 5.1 The exact steps (the loopback)

For every one of them:

1. **Start the consent** (one call per account):

   ```
   POST /api/v2/gmail/consent  {"account":"timofonic@gmail.com"}
   # or the tool:  gmail_consent {"account":"timofonic@gmail.com"}
   ```

   The daemon binds `127.0.0.1:8087` (the knob `gmail.consent_port`; if that
   port is busy it takes the next one) and answers:

   ```json
   {
     "ok": true,
     "account": "timofonic@gmail.com",
     "url": "https://accounts.google.com/o/oauth2/v2/auth?client_id=...&redirect_uri=http%3A%2F%2F127.0.0.1%3A8087&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fgmail.readonly&access_type=offline&prompt=consent&include_granted_scopes=true&login_hint=timofonic%40gmail.com&state=...",
     "port": 8087,
     "expires_in_s": 900,
     "steps": [ "...the six steps..." ]
   }
   ```

2. **The owner opens the URL** on the phone (Chrome) or on any other device.
3. **Google shows the account picker**: the owner picks the account of that
   row (`login_hint` pre-selects it; the daemon cannot choose for him).
4. **The owner accepts** the permission to READ the mail.  The scope asked is
   only `gmail.readonly`: **sending is NOT asked and is NOT in this lane**.
5. **Google sends the browser back** to `http://127.0.0.1:8087/?code=...&state=...`:
   * the browser is **on the phone** ⇒ the daemon's listener captures the
     code, exchanges it and the browser shows "Done. You can close this tab.";
   * the browser is **on another device** ⇒ nothing listens there and the
     browser shows an error: the owner copies the `code` of the address bar
     and calls
     `POST /api/v2/gmail/consent {"account":"timofonic@gmail.com","code":"4/0A..."}`
     (the `state` is checked when it travels too).
6. **The daemon exchanges the code** (`grant_type=authorization_code`) and
   writes the refresh token in the vault: `<state>/gmail/<sha16>.json`, mode
   0600.  The answer shows the sha16 of the token, never the token.
7. **Check**: `gmail_accounts` (or `GET /api/v2/gmail/accounts`) shows the
   account as `connected: true`.

The whole flow can also be done from the cockpit: the card of Gmail has the
button and the box for the code.

### 5.2 Why not the device code

Because the client of the instance answers `invalid_client` ("Invalid client
type.") to `POST /device/code` (measured in 2.4).  A different OAuth client
(a TV or a "limited input" one) would allow it, but creating a new client in
the console of Google is an account of a third-party service and this lane
does not create accounts.  The lane therefore reports the device flow as
unavailable and uses the loopback, which the SAME client accepts.

---

## 6. How to reproduce the measurements

```
# the accounts of the phone (read-only)
cd /workspace/scratch/gmail && printf '%s' "<the sqlite command of 2.1>" | python3 probe.py

# the credential of the sandbox (the refresh fails)
cd /workspace/md-secrets && python3 -c "import json,urllib.request,urllib.parse;\
d=json.load(open('gdrive_credentials.json'));\
f=urllib.parse.urlencode({'grant_type':'refresh_token','client_id':d['client_id'],'client_secret':d['client_secret'],'refresh_token':d['refresh_token']}).encode();\
print(urllib.request.urlopen(urllib.request.Request('https://oauth2.googleapis.com/token',data=f,headers={'Content-Type':'application/x-www-form-urlencoded'}),timeout=30).read())"

# the device flow (it answers invalid_client)
# (same POST against https://oauth2.googleapis.com/device/code with scope=...gmail.readonly)

# the loopback (the endpoint accepts the redirect URI)
# (GET https://accounts.google.com/o/oauth2/v2/auth?client_id=...&redirect_uri=http://127.0.0.1:8087&response_type=code&scope=...)
```

The probe of the phone is read-only: it only reads files and calls the API
of Google.  It never prints a secret (only sha16 and lengths).

---

## 7. Limits that were NOT crossed

* No account was created in any third-party service.
* No consent screen was crossed: the daemon never types the password, never
  types the 2FA and never answers the consent; the owner clicks.
* Nothing was written on the phone: no file, no setting, no install, no
  restart of the daemon.
* Nothing was committed or pushed in `/workspace/md-root`.
* The content of the mail is never translated and never modified.
