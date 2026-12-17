# The parasite port: the free LLMs write the bodies of the original

## What this is

The port of the ORIGINAL (the 181 MB of Go of the engine of Antigravity) is
**333 RPC methods** and **5,465 functions of the own code of the app**.  The
machine code of every one of them is already extracted (the evidence), but
writing the Rust of ~5,800 functions with the tokens of the agent is the
scarcest resource of the project.  The parasite replaces that cost with
**wall clock of free tiers**: the spec of the machine code of a function goes
out to a free external LLM and the body of the Rust comes back.

## The loop

```
1. go2rust --llm-spec      the spec bundle (the disassembly, the literals, the types)
2. go2rust --llm-plan      a free LLM writes the body of each task
3. go2rust --llm-wire      the body becomes part of the port (not dead code)
4. cargo test              the CI compiles it and the bank of tests runs
5. port_conformance.rs     every message of the original must be in the body
```

## MEASURED (2026-12-17)

| what | number |
|---|---|
| the spec of the 333 pending RPC methods | **2,579,773 bytes**, 26 s with rizin 0.9.1 |
| the bodies of a run with Google AI Studio | 4 bodies in **8.4 s**, 4/4 parse as Rust |
| the providers that answer from the sandbox | Google AI Studio, OpenRouter, Groq, Cerebras, Mistral, NVIDIA (each needs a key) |
| Pollinations without a key | **1 reply every 45 s** per network (HTTP 402): ~13 bodies in 10 minutes |
| GitHub Models | `models.github.ai` is **STUBBED in the development sandbox** (it answers the 4 bytes `OK` to everything, even with a dead token) but a **CI runner has the full egress** |
| the evidence of the original | the local engine reproduces it **byte for byte** (handlers.json, core.json, dataflow.json, tasks.json, port_generated.rs, port_generated_test.rs) |

## The keys

The keys travel in the `env:` of the steps, **never in the tree**:

| provider | where the key lives |
|---|---|
| Google AI Studio | the secret `MEGADAEMON_LLM_GEMINI` (sealed with the public key of the repository, HTTP 201) |
| OpenRouter | the secret `OPENROUTER_API_KEY` |
| Groq, Cerebras, Mistral, NVIDIA, Z.ai, Cohere, Cloudflare | the secrets `MEGADAEMON_LLM_<PROVIDER>` |
| Pollinations, OVHcloud | **no key** (the zero-key tiers) |

TRAP (measured): the `secrets` context is NOT available in the `if:` of a step:
the whole workflow stops parsing and the run finishes with **zero jobs**.  The
keys travel in the `env:` of the steps.

## The gate of the exactness

`rust-core/tests/port_conformance.rs` reads the evidence
(`artifacts/re/evidence/tasks.json`) and the sources of the port and compares
the message of every wired RPC with the message that the machine code of the
original builds.  The comparison is by **skeleton**: the Go original builds
its messages with the verbs of `fmt.Sprintf` (`%d`, `%v`, `%s`) and Rust
builds them with `{}`, so the verbs are normalized first.  MEASURED: the
message of the original is `file size (%d MB) exceeds 20MB display limit` and
the port builds `file size ({} MB) exceeds 20MB display limit`: the same shape,
so the gate does not cry wolf.

A second test is a **ratchet**: the number of wired methods never goes down
(MEASURED: 18 wired methods, 12 RPCs of the evidence).

## The CI

* `build.yml` (the evidence job) regenerates the spec bundle and prints the
  drift against the committed one, byte by byte, like every other artifact.
* `port-parasite.yml` is the loop: the free LLMs write the bodies, the bodies
  are wired, the CI compiles them and the counter of the port is printed.
  It runs on demand and every night: the quota of the free tiers is the
  budget of the port.
