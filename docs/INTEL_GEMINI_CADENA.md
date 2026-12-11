# The chain of providers, instrumented (2026-12-11)

Branch: `feature/gemini-4-hydrogen-cadena`.

## What was MEASURED (live API, key from the environment)

| Model | HTTP | Time | Thinking tokens |
|---|---|---|---|
| `gemini-2.0-flash` (what the chain asked for) | **404** | - | - |
| `gemini-3.1-flash-lite` | 200 | **0.4 - 1.6 s** | **0** |
| `gemini-4-hydrogen` | 200 | **46 - 120 s** (first call) | 32 - 79 |
| `gemini-3.8-flash` | 200 | 51 - 151 s | 70 - 92 |
| `gemini-3.5-flash` | 200 | 11 - 22 s | 111 - 135 |

The key was NEVER written in the tree, in the log or in a commit: it is
read from `GEMINI_API_KEY` (the daemon) or from `<state>/google.key`, and
`md-gates secretos` passes with **0 credentials in 9314 versioned files**.

## The two bugs this fixes

1. **The Google leg of the chain was DEAD.** It asked for `gemini-2.0-flash`,
   which the API answers with **HTTP 404** (the model is gone). Every question
   fell through to OpenRouter or OpenAI, and the owner never knew that the
   provider they paid for was not answering.
2. **A slow answer looked like a dead one.** The transport timeout was a
   hardcoded 30 s and `gemini-4-hydrogen` needs 46 - 120 s on the first call,
   so the answer was cut in half. The timeout is now the one of the engine
   (`proveedores.timeout_s`, 45 s by default), which the owner can raise.

## The change

* `crates/intel` (the shared chain, zero dependencies):
  * the Gemini model is a parameter (`model_google`); the default is one that
    answers (`gemini-3.1-flash-lite`);
  * a new FIRST leg: `antigravity`, the language server of the phone (the
    reverse engineered protocol of `com.agy`), which answers from the device
    itself: no internet, no quota of the API;
  * `extraer` reads the body of Antigravity too (`plannerResponse`,
    `agentMessage`, `modelResponse`, nested one level).
* `rust-core/src/intel_diagnostico.rs` (the transport of the daemon):
  * the Antigravity leg is the real Connect RPC (`StartCascade` +
    `SendUserCascadeMessage` + the trajectory);
  * the CSRF token is a SECRET of the TRANSPORT (it reads it from the SPA of
    the language server): it is NOT in `Claves` (which derives `Debug`) nor in
    the request, so it never reaches the journal;
  * a **stale** CSRF (401 or 403) is read again and the call is repeated
    once: otherwise the local leg becomes a permanent point of failure after
    the first expiration of the token;
  * the local leg fails fast with its own timeout
    (`protocolos.agy_timeout_s`), because it is the first one of the chain:
    a language server that HANGS would stall every question.
* `crates/oneliner`: `GEMINI_MODEL` (environment) chooses the model.

## The review that shaped it

`gemini-4-hydrogen` was given the patch to review, and it found the two risks
that are now fixed: the local leg must fail fast, and the CSRF token can go
stale (a 403 means exactly that, and retrying with the same token would not
help).

## How it was verified

* `crates/intel`: **23/23** of the bank green (7 new), `cargo clippy` clean.
* `rust-core`: `cargo check --lib` clean; the new tests of the delegate are
  green.
* `md-gates secretos`: **PASS** (0 credentials).
* `md-gates lang`: the ceiling goes DOWN (2968 -> 2961): the new comments
  are in English.
* `md-gates knobs`: **0** orphan knobs.
* LIVE, through the instrumented code: the request that the chain builds
  answers 200 and the extractor of the crate reads the answer.

## NOT MEASURED

* The Antigravity leg on the REAL phone: this sandbox cannot reach the
  language server of the device (`127.0.0.1:45157` is the loopback OF the
  phone). The protocol and the CSRF are measured in `docs/ANTIGRAVITY_*.md`,
  but the new path has to be tried on the device.
* The provider of `gemini-4-hydrogen` was under **503 (high demand)** while
  this was written: the leg that answers fastest is the one that survives.
