# Oracle corpus: the exact answers of the ORIGINAL Antigravity engine

Every file in this directory is a **verbatim answer of the original engine**
(`liblanguage_server.so`, 181,358,800 bytes, sha256
f25135e4b4a2c4a8e4cb319dc36b13eb98fa4718fa80aaae5a7819935370ff27, the binary that
ships inside `com.agy` 2.11.0 and that the phone runs as
`/data/user/0/com.agy/files/runtime/bin/libloader.so`).

## Totals

| Metric | Count |
|---|---|
| RPCs of the 391 in scope | 391 |
| **Exact answers captured (HTTP 200 with bytes + the verbatim refusals)** | **319 of 391** |
| - answered with a body (HTTP 200, protobuf bytes) | 132 |
| - refused by the engine (HTTP 4xx/5xx, the verbatim Connect error) | 187 |
| The engine panicked in its own HTTP/2 handler (the connection is reset) | 2 |
| Not served by the engine mux (the web bundle answers) | 60 |
| Method not found (HTTP 404) | 10 |

### By service

| Service | Total | Answered | Refused | Panic | Web bundle | 404 |
|---|---|---|---|---|---|---|
| `exa.extension_server_pb.ExtensionServerService` | 53 | 0 | 0 | 0 | 53 | 0 |
| `exa.host_bridge_pb.HostBridgeService` | 3 | 0 | 0 | 0 | 3 | 0 |
| `exa.language_server_pb.LanguageServerService` | 331 | 132 | 187 | 2 | 0 | 10 |
| `exa.plugin_context_pb.ContextProviderService` | 3 | 0 | 0 | 0 | 3 | 0 |
| `google3.third_party.S2AService` | 1 | 0 | 0 | 0 | 1 | 0 |

### Calibration against the answers the repository already knows

The repository already knows the exact answer of **64** RPCs (the tests generated
from the machine code of the binary: `artifacts/re/port/port_generated_test.rs`).
The captures of this corpus reproduce **64 of 64** of them verbatim.

## The protocol (this is what the port has to speak)

The engine is **not** gRPC: it is **Connect RPC** over **HTTPS with a self-signed
certificate**, on HTTP/2. The proof is in the answer of the engine itself: a request
with the wrong media type returns the list of what it accepts:

~~~
accept-post: application/connect+json, application/connect+json; charset=utf-8,
  application/connect+proto, application/grpc, application/grpc+json, ...
~~~

* endpoint: `https://127.0.0.1:45157` (the SPA and the CSRF token are served on 44335)
* headers: `Content-Type: application/proto` (binary) or `application/json` (the same
  message decoded by the engine), `Connect-Protocol-Version: 1` and
  `x-codeium-csrf-token: <csrfToken>` (the token that the SPA publishes in
  `window.__APP_CONFIG__.csrfToken`)
* the server-streaming methods only accept `application/connect+proto` and need the **Connect
  envelope** in the request (1 byte of flags + 4 bytes of length); with an empty body the
  engine answers `unimplemented: unary request has zero messages`
* the answer of a streaming method is the same envelope: the frame with the flag 0x02
  carries the JSON `end-of-stream` with the error

## How the corpus was captured (byte-exact reproduction)

The binary of the original is AArch64 and the phone it lives on was frozen (and its
tunnel died) while this task ran, so the corpus was captured by executing **the same
binary** under AArch64 emulation on the capture host:

~~~sh
apt-get install -y qemu-user-static libc6:arm64
LD_LIBRARY_PATH=/lib/aarch64-linux-gnu HOME=$HOME qemu-aarch64-static \
  liblanguage_server.so --standalone --override_ide_name antigravity --subclient_type hub \
  --override_ide_version 2.11.0 --override_user_agent_name antigravity \
  --https_server_port 45157 --csrf_token <TOKEN> --app_data_dir antigravity-app \
  --web_bundle_path <WEB> --enable_sidecars
~~~

and then, for every one of the 391 protocol paths:

~~~sh
# the binary (byte-exact) call
curl -sk --max-time 20 -X POST https://127.0.0.1:45157<PATH> \
  -H 'Content-Type: application/proto' -H 'Connect-Protocol-Version: 1' \
  -H 'x-codeium-csrf-token: <CSRF>' --data-binary ''

# the same call in JSON mode (the engine's own decoding of the same message)
curl -sk --max-time 20 -X POST https://127.0.0.1:45157<PATH> \
  -H 'Content-Type: application/json' -H 'Connect-Protocol-Version: 1' \
  -H 'x-codeium-csrf-token: <CSRF>' -d '{}'

# the server-streaming methods
printf '\000\000\000\000\000' > envelope.bin
curl -sk --max-time 20 -X POST https://127.0.0.1:45157<PATH> \
  -H 'Content-Type: application/connect+proto' -H 'Connect-Protocol-Version: 1' \
  -H 'x-codeium-csrf-token: <CSRF>' --data-binary @envelope.bin
~~~

The 391 protocol paths were read from the **binary itself**: the strings
`/exa.language_server_pb.LanguageServerService/<Method>` and the 59 others of the
four other services are present verbatim in the 181 MB of the engine (390 of the 391;
the path of `SetUpSession` is the only one that the binary spells with the
name of its package, `/google3.third_party.S2AService/SetUpSession`).

The directory `probe/` holds the captures taken **on the phone itself**, live,
before it froze: the same protocol, the same engine, the device state of the phone.
They are the reference that shows that the emulated run speaks exactly the same
protocol as the phone does.

## What is in each file

`<service>.<method>.json` - one file per RPC:

* `rpc`, `service`, `method`, `protocol_path` - identity and the exact Connect path
* `request` - the request that was sent (the empty default message, in hex)
* `response.bytes_hex` - **the verbatim response bytes**, hex encoded, never a paraphrase
* `response.bytes_len`, `response.sha256` - size and digest of those bytes
* `response.response_headers` - the raw HTTP/2 response headers
* `response.wire_fields` - the generic protobuf wire decode of the bytes
* `response.connect_frames` - the frames of the Connect envelope (the streaming methods)
* `decoded_response_fields` - the decoded answer (the engine's own JSON decoding)
* `json_probe` - the second (JSON-mode) call, with its own bytes and fields
* `error` - the verbatim error text of the engine (with its own error ID), or null
* `error_code`, `error_message` - the same, split
* `engine_binary_stub_answer` - what the binary of the original carries for the RPCs that the engine does not serve
* `port_test_expectation`, `matches_port_test` - the answer that the repository already knows and whether this capture reproduces it
* `command`, `command_json` - the exact commands that produced the capture
* `timestamp_utc` - when the capture was taken

## The failure modes, one by one

### The engine does not serve them (60): the web bundle answers

These are the services that the **IDE** serves and that the engine only calls
(`ExtensionServerService` 53, `ContextProviderService` 3, `HostBridgeService` 3, `S2AService` 1).
The mux of the engine does not register them, so the request falls through to the
handler of the web bundle and the answer is the index of the SPA (HTTP 200,
text/html). The bytes are in each file. On the phone that index is 3,372 bytes; in
the emulated run it is the copy of the web bundle that was given to the engine, so
the bytes of these 60 answers are the ones of that build, not of the phone.

### The engine does not have them (10): HTTP 404

The body is exactly `404 page not found` (19 bytes).

### The engine panics (2)

* `exa.language_server_pb.LanguageServerService/ProvideCompletionFeedback` - the handler panics inside the HTTP/2 server of the engine: the
  connection is reset with no answer and the process survives. That panic IS the
  answer of the original for these two RPCs.
* `exa.language_server_pb.LanguageServerService/UpdateCustomizationPathsFile` - the handler panics inside the HTTP/2 server of the engine: the
  connection is reset with no answer and the process survives. That panic IS the
  answer of the original for these two RPCs.

## The caveat that matters for the port

The captures were taken with the engine **not signed in** and with **no workspace**
(the emulated run has an empty state directory and no Google account, exactly like a
fresh install). That changes the answer of the RPCs that read the state of the
device, and the corpus says which ones:

| Group | Count | Depends on the state of the device? |
|---|---|---|
| The engine refuses (the verbatim refusal) | 187 | No: the refusal is built before the state is read |
| The engine answers with data | 39 | Only for the ones that read the account or the workspace |
| The engine answers with an empty body | 93 | Yes: on the phone they carry the real state |

The measured proof of that last row, taken live on the phone before it froze:

* `GetAvailableModels`: the phone answers **194,266 bytes** (the real catalog
  of 36 models with their quotas), the emulated run answers **2 bytes** (an empty
  repeated field) because there is no signed-in account.
* `HasAuthToken`, `ReadProjects`, `GetCascadeModelConfigs`:
  the same, empty without the state of the device.

The refusals (187) and the answers with data (39) are the answers of the engine itself
and they are the ones that the port has to reproduce. The 93 empty answers are the
shape of the answer without the state; the answers of the phone for those are the
ones of the directory `probe/` and the ones that the captures on the phone
add when the tunnel of the phone comes back.

## Files

* `manifest.json` - the index of every capture (path, outcome, status, bytes, digest)
* `<service>.<method>.json` - one file per RPC, with the verbatim bytes
* `probe/` - the captures taken live on the phone (the protocol reference)

