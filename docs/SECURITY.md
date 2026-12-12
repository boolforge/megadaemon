# Security

> **What this is:** the entry point of the security surface of MegaDaemon: what the daemon
> can do, how the cockpit refuses to be driven from a web page, where the credentials
> live, what the gates block, and the legal border that no automation crosses.
> **Who should read it:** anyone who touches the cockpit, the MCP surface, the credential
> vault or the phone before it goes on a network; and anyone asked to automate a public
> administration site.
> **Measured vs claimed:** the cockpit facts below are read from the source of the current
> tree (`rust-core/src/cockpit_server.rs`, with the line numbers given); the rest is a
> pointer to the document that holds the measurements. What is **not** verified is said
> as such, never as a fact.
> **Status:** CURRENT - written on 2026-12-11 by the documentation reorganization, which
> consolidated the security material that was scattered across the audits and the runbooks.

---

## Index of this file

1. [The trust model](#1-the-trust-model)
2. [The cockpit is fail-closed](#2-the-cockpit-is-fail-closed)
3. [The credentials](#3-the-credentials)
4. [The unsafe frontier](#4-the-unsafe-frontier)
5. [The IP rule](#5-the-ip-rule-document-yes-copy-no)
6. [The legal border](#6-the-legal-border)
7. [The gates that enforce all of this](#7-the-gates-that-enforce-all-of-this)
8. [What is not verified](#8-what-is-not-verified)

---

## 1. The trust model

MegaDaemon runs as **root on the phone** and exposes a control plane that can execute
commands. That makes the daemon equivalent to a root shell with an HTTP interface, so the
whole design is about keeping that interface from being driven by anything that is not the
owner.

There are four surfaces:

| Surface | What it exposes | Where it is documented |
|---|---|---|
| The cockpit HTTP server | the whole API, including the agent that runs commands | [`ARQUITECTURA.md`](ARQUITECTURA.md), [`API_V2.md`](API_V2.md) |
| The MCP server | the tool catalog, to Antigravity and to the fleet | [`AGENTE.md`](AGENTE.md) |
| The phone deployment | the tunnel, the relay and the root shell | [`MOVIL.md`](MOVIL.md) |
| The credential vault | the API keys, the tokens and the certificates | [`VAULT-RUST-AUDIT.md`](VAULT-RUST-AUDIT.md) |

## 2. The cockpit is fail-closed

The cockpit executes commands (as root) through the SEERE agent. With an open CORS and no
authentication, any page the mobile visits could POST `/api/chat` with a shell payload and
get command execution as root. That is the threat the current design closes.

Read from the source of the current tree:

- `rust-core/src/cockpit_server.rs:196-209` - the model: the token is generated at boot (or
  comes in `SEERE_AUTH_TOKEN`) and is stored in `<STATE_DIR>/cockpit_token` with mode 0600;
  the endpoints that execute or modify state require the header `X-Seere-Auth-Token`; and
  the CORS is **not** `*`: the `Origin` is reflected only when it matches the `Host` of the
  request or is in the allowed list.
- `rust-core/src/cockpit_server.rs:1394-1400` - the allowed list is read from the knob
  `seguridad.origenes_permitidos`, and the configuration engine applies
  `MEGADAEMON_ALLOWED_ORIGINS` on top of it (the knob used to be documented and read by
  nobody; now the environment and the knob are the same list).
- `rust-core/src/cockpit_server.rs:1547-1563` - the headers that go out:
  `Access-Control-Allow-Origin` (only the computed origin, never `*`),
  `Access-Control-Allow-Headers: Content-Type, X-Seere-Auth-Token, X-API-Key`,
  `Access-Control-Max-Age: 600` and `Vary: Origin`.
- `rust-core/src/cockpit_server.rs:1940-1945` - the fix of 2026-12-07: the browser preflight
  used to be answered **before** the origin was computed, so the preflight went out with an
  empty `Access-Control-Allow-Origin` and the browser aborted **every** request of the web
  UI with "Failed to fetch" (the page loaded, the control plane did not). The preflight is
  now answered with the origin already computed.

The only public surface is the HTML page itself, which carries the embedded token so that
the same-origin page can read it.

## 3. The credentials

| Rule | Where it is enforced |
|---|---|
| Secrets never live in the repository, in a chat, in a log or in a commit | [`OPERATIVA.md`](OPERATIVA.md), [`ROTACION-CREDENCIALES.md`](ROTACION-CREDENCIALES.md) |
| A credential-shaped literal in the tree is a CI failure, with an allowlist of fixtures that carries the exact expected count | `md-gates secretos`, [`tools/secretos-allowlist.txt`](../tools/secretos-allowlist.txt) |
| The vault is encrypted, versioned and redundant (the state, Drive, a mirror), with integrity checks and a rotation that never invalidates the live key | [`VAULT-RUST-AUDIT.md`](VAULT-RUST-AUDIT.md), [`historico/TOKENS.md`](historico/TOKENS.md) |
| The exposed credentials of 2026-11-23 have an exact rotation procedure, per credential, with the check that proves the revocation | [`ROTACION-CREDENCIALES.md`](ROTACION-CREDENCIALES.md) |
| The certificates are personal and non-transferable; health data is a special category (GDPR art. 9) | [`CERT_SYNC_EN_NODOS.md`](CERT_SYNC_EN_NODOS.md), [`CERTIFICADOS_Y_SEDES_ELECTRONICAS.md`](CERTIFICADOS_Y_SEDES_ELECTRONICAS.md) |

The values themselves live **outside** the repository, in files with mode 0600 under
`/workspace/md-secrets/`. A document in this folder may name the file and the variable; it
may never carry the value.

## 4. The unsafe frontier

`unsafe` is not banned: it is **confined**. The rule is that every `unsafe` block lives in
a boundary module and the rest of the code is safe Rust. The census, the rule and the
recipes for the cases that remain are in [`AUDIT_UNSAFE_FRONTERA.md`](AUDIT_UNSAFE_FRONTERA.md);
the gate that counts it is `md-gates unsafe`
(`crates/gates/src/unsafe_gate.rs`).

## 5. The IP rule: document yes, copy no

Third-party material that enters the project is documented and analyzed, never copied:

- the rule and the index: [`EXTENSIONES_PROPIETARIAS.md`](EXTENSIONES_PROPIETARIAS.md);
- the attribution notices of the ports that were made: [`PORTES-TANDA6-LICENCIAS.md`](PORTES-TANDA6-LICENCIAS.md);
- the vendored ACP schema and its notice: [`ACP_VENDOR.md`](ACP_VENDOR.md), [`ACP_VENDOR_LICENSE.md`](ACP_VENDOR_LICENSE.md);
- the gate that enforces it: `md-gates propietario` (`crates/gates/src/propietario.rs`).

## 6. The legal border

Not everything that is technically possible is legal, and the boundary is written down
before anything is built:

- **Public administration sites**: what can be automated and what cannot (the prescription,
  the dispensing, the signature) is itemized in
  [`CERTIFICADOS_Y_SEDES_ELECTRONICAS.md`](CERTIFICADOS_Y_SEDES_ELECTRONICAS.md), with the
  official URL that verifies each claim.
- **Personal certificates**: they are not transferable between nodes; the flow, the consent
  matrix and the audit trail are in [`CERT_SYNC_EN_NODOS.md`](CERT_SYNC_EN_NODOS.md).
- **Health data**: a special category under GDPR art. 9. It is never copied out of the
  node without an explicit consent.
- **Third-party servers**: the MITM of Antigravity only touches the device that owns the
  traffic ([`MITM-SQLITE-Y-PROXY.md`](MITM-SQLITE-Y-PROXY.md)); the original database is
  opened read-only and never written.

## 7. The gates that enforce all of this

All of them live in `crates/gates` and run as `md-gates <name>`.

| Gate | What it blocks |
|---|---|
| `md-gates secretos` | a credential-shaped literal outside the allowlist of fixtures |
| `md-gates propietario` | the copying of proprietary material |
| `md-gates unsafe` | `unsafe` outside the boundary |
| `md-gates lang` | corrupted text (mojibake, CJK) outside the explicit exceptions |
| `md-gates higiene` | the dead code and the duplicated harnesses |
| `md-gates arnes` | a second harness that copies a module of the library |
| `md-gates ui` | the hardcoded texts of the interface |
| `md-gates knobs` | a documented knob that the code does not read |
| `md-gates nativo` | the growth of the shell |
| `md-gates riesgo` | the `unwrap` of production against the tests |
| `md-gates sintaxis` | a Rust file that does not parse (before the compile) |
| `md-gates yaml` | a malformed workflow |

## 8. What is not verified

- The cockpit facts in section 2 are read from the source, not from a live attack. The
  tests that cover them are in `rust-core/tests/`; they were not re-run for this
  reorganization (this task changed documentation only).
- The rotation procedure of [`ROTACION-CREDENCIALES.md`](ROTACION-CREDENCIALES.md) records
  what was done on 2026-11-23. Whether every credential in that list has since been
  revoked has **not** been re-checked here.
- The legal statements in section 6 are the reading of the documents that were verified on
  the day they were written, not a legal opinion.
