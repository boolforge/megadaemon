# The free tiers of the parasite (MEASURED, 2026-12-18)

The port of the ORIGINAL Antigravity engine is written by FREE external LLMs:
the parasite asks a tier for the body of one RPC and the body is admitted only
when it carries the EXACT answer of the original (the corpus of the oracle,
`artifacts/re/oracle/expected.json`). A tier that answers well but does not
carry the answer is worthless; the number that matters is the number of
bodies ADMITTED.

The quota of the tiers is the bottleneck of the port. This document is the
measured state of every candidate, so nobody has to guess.

## 1. The measured table

"Key" is what the tier needs to answer at all. "State" is what was measured
on 2026-12-18 with a one-token probe.

| tier | endpoint | model that answers | key | state (measured) |
|---|---|---|---|---|
| ovhcloud | `https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/chat/completions` | `qwen3.6-35b-a3b` | NO | 429 "API rate limit exceeded" (alive; every other model id answers 404) |
| pollinations | `https://text.pollinations.ai/openai` | the pool picks one | NO | 200 sometimes, 400 "Invalid model or alias" other times; a prompt of 400+ characters ALWAYS answers 400, and a body with a SYSTEM message ALWAYS answers 400 |
| gemini | `https://generativelanguage.googleapis.gov/v1beta/models` | `gemini-3.5-flash` | yes | 429 "Generate content requests per day limit exceeded": the quota is 500 requests PER DAY PER MODEL and the metric is PerProjectPerModel, so two keys of the same project SHARE it |
| openrouter | `https://openrouter.ai/api/v1/chat/completions` | `meta-llama/llama-3.3-70b-instruct:free` | yes | 0 of 76 requests answered (timeouts) in the CI run |
| zai | `https://api.z.ai/api/paas/v4/chat/completions` | `glm-4.5-flash` | yes | 200. 2.42 bodies/minute, 0 errors; the id of the vault (`zai-glm-free`) answers 400 "Unknown Model" |
| minimax | `https://api.minimax.io/v1/chat/completions` | `minimax-m3.1-flash` | yes | 429 "Token Plan usage limit reached": the plan of that key is EXHAUSTED (it is a PAID tier, the last of the rotation) |
| nvidia | `https://integrate.api.nvidia.com/v1/chat/completions` | the list of `/v1/models` answers with NO key (33 ids) | yes | 401 "Unauthorized access" without a key; ONE key opens 33 models, among them `qwen/qwen4-35b-a3b`, `z-ai/glm-5.3-flash`, `minimaxai/minimax-m3.1-flash`, `moonshotai/kimi-k3.1-pro`, `stepfun-ai/step-5-preview`, `poolside/laguna-xs-2.1` (code) and the Nemotron family |
| groq, cerebras, mistral, cohere, chutes, sambanova, deepinfra, dashscope, moonshot, stepfun, siliconflow, modelscope, volcengine, baidu-qianfan, tencent-hunyuan, ai21, jamba, venice, llama-api, huggingface, novita | (the OpenAI shape of each provider) | confirmed by `--llm-discover` when the key arrives | yes each | reachable and answering 401 "api key required" |
| edenai, blaxel, fireworks, together, hyperbolic, airforce, lingyiwanwu | (the OpenAI shape of each provider) | confirmed by `--llm-discover` | yes each | 404 or 403 without a key: the route or the model id must be fixed WITH the key |
| freepie, requesty, llm-space, api.huggingface.co | (the OpenAI shape of each provider) | confirmed by `--llm-discover` | yes each | BLOCKED by the egress filter of the sandbox (DNS): they may work from the CI or from the PC of the owner |

## 2. The traps (each one cost a run)

1. **The id of the vault is not a model of the API.** Z.ai answered 400
   "Unknown Model, please check the model code." for `zai-glm-free`; the model
   that answers is `glm-4.5-flash`. NEVER trust a model id that came from a
   catalog of somebody else: PROBE it.
2. **A model id dies.** NVIDIA answered 410 "the model 'meta/llama-3.1-70b-instruct'
   has reached its end of life on 2026-08-26". The list of `/v1/models` is the
   truth, and it answers with NO key.
3. **The free pool of Pollinations has two shapes.** The POST of `/openai`
   answers 200 only with NO model in the body and NO system message; the GET
   (the prompt in the path) answers only for a very short prompt. The prompts
   of the parasite are thousands of characters, so the tier is short-only.
4. **The daily quota of AI Studio is per model and per project.** Two keys of
   the same project are ONE budget of 500 requests.
5. **The rate limit of a shared free pool is the tier.** OVHcloud answered 429
   immediately: it is alive and it is shared, so the parasite has to pace it.

## 3. How to add a tier (the recipe, with no secret in the tree)

1. **Get the key** (the owner does it; there is no card in most of them:
   NVIDIA, Groq, Cerebras, Mistral, Cohere, Hugging Face, Chutes, SambaNova,
   DeepInfra, SiliconFlow, ModelScope, DashScope, Moonshot, StepFun and
   Tencent give a free key without a card).
2. **Seal it as a secret of the repository** (the key NEVER enters the tree):

   ```bash
   cd <the repo>/tools/secretbox
   node seal_file.js MEGADAEMON_LLM_<PROVIDER> <the file with the key>
   ```

   A PUT that answers 201 is the proof that the secret exists. The variable
   that the parasite reads is `<PROVIDER>_API_KEY`, and the workflow passes it
   from the secret: `NVIDIA_API_KEY: ${{ secrets.MEGADAEMON_LLM_NVIDIA }}`.
3. **Confirm the model with the tool** (it probes, it never guesses):

   ```bash
   go2rust --llm-discover --provider nvidia --endpoint https://integrate.api.nvidia.com/v1      --key-env NVIDIA_API_KEY
   ```

   The table it writes says the model id, the status, the latency and the
   verbatim answer (or error) of every candidate.
4. **Add the entry to the catalog** of `go-retool/crates/go-retool/src/llm.rs`
   with the id that ANSWERED (not the one that looks right) and the env var of
   the key.
5. **Run the parasite with it** and read the number of bodies ADMITTED:

   ```bash
   go2rust --llm-plan --corpus artifacts/re/oracle/expected.json      --spec artifacts/re/evidence/llm_spec.json --out-dir /tmp/parasite      --report /tmp/parasite/report.json --providers <the new tier> --workers 4
   ```

## 4. The tier with no quota at all

The quota of a tier is the limit of the port. A model that runs ON the runner
of the CI (Ollama serves an OpenAI-compatible API on 127.0.0.1:11434) has no
quota at all: it is slower and weaker, but it never runs out. It is the
fallback of the last resort, and the mode `--provider local` exists for it.
