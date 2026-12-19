# The free tiers: where to register, and what each one gives

MEASURED (2026-12-18): the parasite (the free LLM tiers that write the Rust
bodies) is the lever that saves the tokens of the agent, and the quota of the
tiers is the budget of the port.  This document is the list of the doors: where
the owner registers, which variable the parasite reads, and what was MEASURED
when the door was opened.  The measured state of every endpoint lives in
`docs/FREE_LLM_TIERS.md`; this one is the ADDRESSES.

THE RULE (learned the hard way): a tier is only named here when it was CHECKED.
A door that answers OK to everything is not a door (the sandbox stubs some
hosts: `models.github.ai` answers 4 bytes to anything).  A model id that came
from somebody else's catalog is not a model: it has to be PROBED.

## 1. The tiers that write the Rust (the parasite)

| tier | where to register | the variable that the parasite reads | measured (2026-12-18) |
|---|---|---|---|
| Google AI Studio | https://aistudio.google.com/apikey | `GEMINI_API_KEY` | 429 when the daily quota is spent (500 requests per day per model, and the metric is per project, so two keys of the same project are ONE budget) |
| Z.ai (GLM) | https://z.ai/manage-apikey/apikey-list | `ZAI_API_KEY` | **200, 2.42 bodies per minute, 0 errors: the workhorse** |
| NVIDIA NIM | https://build.nvidia.com/settings/api-keys | `NVIDIA_API_KEY` | ONE key opens **33 models** (the list of `/v1/models` answers with NO key); the secret is not sealed yet |
| Groq | https://console.groq.com/keys | `GROQ_API_KEY` | reachable, 401 without a key |
| Cerebras | https://inference-docs.cerebras.ai/console/api-keys | `CEREBRAS_API_KEY` | reachable, 401 without a key |
| Mistral | https://console.mistral.ai/api-keys | `MISTRAL_API_KEY` | reachable, 401 without a key |
| OpenRouter | HTTP 200 for the list (477 models, 17 free) and HTTP 200 for the chat | 477 (17 free) | `nvidia/nemotron-3-ultra-550b-a55b:free` (200 in 2.8 s), `liquid/lfm-3-1.7b:free` (0.3 s), `recursive/flint-v1.1:free` (1.1 s), `openrouter/free` (0.7 s) | 0.3-2.8 s | the id of the catalog (the free of llama-3.3-70b) is GONE: HTTP 404 "This model is unavailable for free".  The key also has a budget of 100 dollars of its own |
| Cohere | HTTP 200 | 20 | `command-a-03-2025` (and command-a-plus-05-2026, command-r-08-2024) | 0.35 s | the route of the catalog (`/v2/chat/completions`) answers HTTP **405** for this key: the one that answers is **`/v2/chat`**, and its answer is NOT the one of OpenAI (the text is in `message.content` as a LIST of parts).  The parasite learned that shape |
| Chutes | the API answers (the key works) | - | NOTHING: every chute answers HTTP 404 "Not Found" | - | the account has NO CHUTE DEPLOYED (the id of a chute is `chutes/<the model or the id of the chute>`) |
| SambaNova | HTTP 200 for the list (4 models) | 4 | `gpt-oss-120b` (429 high demand), `GLM-5.3` (503 no serving capacity for your plan) | 0.3-0.6 s | the id of the catalog is gone (404) and the free deployment is CONGESTED: the tier is paced at 5 s |
| DeepInfra | HTTP 200 for the list (163 models) but HTTP 402 for the inference | 163 | NOTHING | - | "You need positive balance to do inference": it is NOT a free tier until the account has a balance, so it leaves the rotation |
| Cohere | https://dashboard.cohere.com/api-keys | `COHERE_API_KEY` | reachable, 401 without a key |
| Chutes | the API answers (the key works) | - | NOTHING: every chute answers HTTP 404 "Not Found" | - | the account has NO CHUTE DEPLOYED (the id of a chute is `chutes/<the model or the id of the chute>`) |
| SambaNova | HTTP 200 for the list (4 models) | 4 | `gpt-oss-120b` (429 high demand), `GLM-5.3` (503 no serving capacity for your plan) | 0.3-0.6 s | the id of the catalog is gone (404) and the free deployment is CONGESTED: the tier is paced at 5 s |
| DeepInfra | HTTP 200 for the list (163 models) but HTTP 402 for the inference | 163 | NOTHING | - | "You need positive balance to do inference": it is NOT a free tier until the account has a balance, so it leaves the rotation |
| OpenRouter | https://openrouter.ai/keys | `OPENROUTER_API_KEY` | 0 of 76 requests answered (timeouts) in the CI: the tier is shared and slow |
| Hugging Face | https://huggingface.co/settings/tokens | `HF_API_KEY` | the route is blocked by the egress filter of the sandbox; it may work from the CI |
| Chutes | https://chutes.ai/docs/getting-started/authentication/ | `CHUTES_API_KEY` | reachable, 401 without a key |
| SambaNova | https://cloud.sambanova.ai/apis | `SAMBANOVA_API_KEY` | reachable, 401 without a key |
| DeepInfra | https://deepinfra.com/dash/api_keys | `DEEPINFRA_API_KEY` | reachable, 401 without a key |
| Together | HTTP 401 without a key (the route is the right one) | - | NOTHING for free | - | **there is NO free trial**: the billing of the provider asks a minimum credit of 15 dollars for the first purchase (5 for the later ones) and the platform is fully prepaid.  It leaves the rotation |
| Fireworks | https://docs.fireworks.ai/getting-started/quickstart | `FIREWORKS_API_KEY` | 404/403 without a key |
| Hyperbolic | https://www.hyperbolic.ai/docs/inference/overview | `HYPERBOLIC_API_KEY` | the old endpoint is DECOMMISSIONED (404) and the new one answers **HTTP 403 `inference_requires_pro`: inference is NOT included in the Free Tier**.  It leaves the rotation |
| Novita | https://novita.ai/ | `NOVITA_API_KEY` | the key is sealed but EVERY route answers **HTTP 503 Service Temporarily Unavailable** from this sandbox (the list of the models too, four tries in a row): the service is down or it blocks this address, so the key could not be validated here.  It stays in the rotation (the CI has another egress) |
| SiliconFlow | https://cloud.siliconflow.com/account/ak (international) | `SILICONFLOW_API_KEY` | **TWO consoles and two different kinds of key**: the key of the international one answers 401 on the route of the Chinese one (api.siliconflow.cn) and 200 on its own (api.siliconflow.com).  77 models; `Qwen/Qwen3-Coder-30B-A3B-Instruct` answers in 0.5 s |
| Qwen Cloud (the regional route of the international Model Studio) | https://ap-southeast-1.maas.qwencloudapi.com/api/v1 (the base of the owner) | `QWENCLOUD_API_KEY` | the route EXISTS (HTTP 401, not 404) but the key is REFUSED by EVERY route and EVERY region (the international, the Chinese, the Singapore one and two more): the key starts with `e2b_` and not with `sk_`, so it is probably bound to a WORKSPACE and needs the header `X-DashScope-WorkSpace`.  It stays in the rotation: the parasite skips it (a 401 exhausts the tier) until it answers |
| ModelScope | https://signin.alibabacloud.com/5985197636680370.onaliyun.com/login.htm (the login is the ALIBABA CLOUD one) and then the token at https://modelscope.cn/my/myaccesstoken | `MODELSCOPE_API_KEY` | the route answers (the list of the models is HTTP 200 with 43 models) and the header is `Authorization: Bearer <the access token>`.  **PREREQUISITE**: before the API-Inference works, the account has to be LINKED to the Alibaba Cloud account AND the REAL-NAME VERIFICATION (shenming shenji, the Chinese identity check) has to be done: without it the token answers 401 even when it is valid.  The login of the console is a BROWSER flow (it wants the AccessToken of the SSO of Alibaba Cloud, and the console is behind the WAF for this address) |
| ModelScope (the token of the owner) | the token answers HTTP 401 (the route is right: the list of the models is 200 with 43 models) | 43 | NOTHING | - | the token is refused with the prefix sk-ms- and without it: the account has to be LINKED to the Alibaba Cloud account and the REAL-NAME VERIFICATION done (that is the most probable cause) |
| StepFun | HTTP 401 (the route is right) | - | NOTHING | - | the key is refused with four models and with the dot of the sentence at its end |
| DeepSeek | HTTP 402 Insufficient Balance (the key AUTHENTICATES) | - | NOTHING | - | the account needs a balance: it is not a free tier and it leaves the rotation |
| Alibaba (DashScope / Bailian) | https://www.alibabacloud.com/help/zh/model-studio/get-api-key | `DASHSCOPE_API_KEY` | the console is https://bailian.console.aliyun.com/ |
| Moonshot (Kimi) | https://platform.kimi.ai/docs/get-your-api-key | `MOONSHOT_API_KEY` | **the address changed: `platform.moonshot.cn` is now `platform.kimi.ai`** |
| StepFun | https://platform.stepfun.ai/interface-key | `STEPFUN_API_KEY` | **the address changed: the `.ai` domain is the one of the console** |
| Tencent Hunyuan | https://cloud.tencent.com/ | `HUNYUAN_API_KEY` | the console of the cloud of Tencent |
| DeepSeek | https://api-docs.deepseek.com/ | `DEEPSEEK_API_KEY` | the OpenAI shape |
| xAI (Grok) | https://docs.x.ai/developers/quickstart | `XAI_API_KEY` | the console is https://console.x.ai/ |
| Amazon Bedrock | https://docs.aws.amazon.com/bedrock/latest/userguide/api-keys-generate.html | `AWS_BEARER_TOKEN_BEDROCK` | the console is https://console.aws.amazon.com/bedrock/ |
| Google Cloud (Vertex AI) | https://cloud.google.com/vertex-ai/generative-ai/docs/start/api-keys | `GOOGLE_CLOUD_ACCESS_TOKEN` | the ADC bearer: `gcloud auth application-default login` |
| Cloudflare Workers AI | https://developers.cloudflare.com/workers-ai/ | `CLOUDFLARE_API_KEY` | the account id is in the URL of the route |
| AI21 (Jamba) | https://studio.ai21.com/ | `AI21_API_KEY` | the OpenAI shape of the platform |
| Meta (Llama API) | https://llama.developer.meta.com/docs | `LLAMA_API_KEY` | the OpenAI shape of the platform |
| Perplexity | https://docs.perplexity.ai/docs/getting-started/quickstart | `PERPLEXITY_API_KEY` | the console of the keys is https://www.perplexity.ai/settings/api |
| Perplexity | https://console.perplexity.ai | `PERPLEXITY_API_KEY` | the AGENT API answers HTTP 403 `restricted_api_key`: it requires PAID CREDITS (the sign-up credits and the subscriptions of Pro or Max do not count).  The classic API of Sonar is RETIRED.  **The Search API answers 200 and it is FREE**: it is the native tool `md-perplexity-search` (crates/herramientas) |

THE TWO THAT NEED NO KEY (the parasite uses them as the last resort):

| tier | the route | measured |
|---|---|---|
| Pollinations | https://text.pollinations.ai/openai | 200 sometimes; a prompt of 400+ characters ALWAYS answers 400, and a body with a SYSTEM message ALWAYS answers 400: the tier is SHORT-ONLY and the prompts of the parasite are thousands of characters |
| OVHcloud | https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/chat/completions | 429 (alive, shared: the parasite has to pace it) |

THE ONES THAT MUST NOT BE NAMED: **GitHub Models does not exist any more** (the
repository's own audit recorded it as RETIRED on 2026-07-30).  A tier that the
repository's audit does not know is a tier that has to be probed before it is
named.

## 2. The free computation (the machine that builds and the machine that learns)

| what | where | what it gives |
|---|---|---|
| GitHub Actions | https://github.com/features/actions | the minutes of the CI (the runner has the FULL egress: the sandbox does not) |
| GitHub Codespaces | https://github.com/features/codespaces | a whole machine per repository |
| Google Colab | https://colab.research.google.com/ | a GPU notebook for free |
| Kaggle | https://www.kaggle.com/docs/api | the notebooks, the datasets and the GPU |
| Hugging Face Spaces | https://huggingface.co/spaces | a container per model |
| Lightning AI | https://lightning.ai/ | the studios and the GPU containers |
| Saturn Cloud | https://saturncloud.io/ | the GPU clusters (the free tier is small) |
| Paperspace | https://www.paperspace.com/ | the GPU machines (it is now part of DigitalOcean) |
| Vast.ai | https://vast.ai/ | the GPUs of other people, by the hour (the B300s are listed) |
| RunPod | https://docs.runpod.io/get-started/credentials | the serverless GPUs and the pods |
| Modal | https://modal.com/ | the serverless containers with the GPU |
| Nebius | https://nebius.com/ | the AI Studio of the cloud |
| Oracle Cloud (Always Free) | https://www.oracle.com/cloud/free/ | two A1 cores and 24 GB of RAM, FOREVER, with a card (the card is the price) |
| Google Cloud Free Tier | https://cloud.google.com/free | the credits of the new account and the free regions |
| AWS Free Tier | https://aws.amazon.com/free/ | the credits of the new account and the free tiers of the services |
| Fly.io | https://fly.io/ | the small machines |
| Koyeb | https://www.koyeb.com/ | the small machines (Koyeb is now part of Mistral AI) |
| Render | https://render.com/ | the services and the sandboxes |
| Railway | https://railway.app/ | the services |
| Replit | https://replit.com/ | the agent and the hosts |
| Vercel | https://vercel.com/ | the front ends and the serverless functions |
| Scaleway | https://www.scaleway.com/ | the instances and the GPUs (a free tier exists) |

## 3. How a key becomes a secret (no key in the tree, EVER)

    # 1. the owner writes the key in a file OUTSIDE the repository
    printf '%s' 'THE_KEY' > /tmp/key.txt
    # 2. the file is sealed with the public key of the repository (a PUT that
    #    answers 201 is the proof that the secret exists)
    cd <the repo>/tools/secretbox
    node seal_file.js MEGADAEMON_LLM_<PROVIDER> /tmp/key.txt
    rm -f /tmp/key.txt

The variable that the parasite reads is `<PROVIDER>_API_KEY`, and the workflow
passes it from the secret (`NVIDIA_API_KEY: ${{ secrets.MEGADAEMON_LLM_NVIDIA }}`).
A MISSING KEY IS NOT AN ERROR: the provider is skipped and the report says so.

## 4. How a tier is confirmed (the probe, never the guess)

    go2rust --llm-discover --provider <name> --endpoint <the base of the tier> \
            --key-env <THE_VARIABLE>

The tool asks the endpoint for its models and PROBES every one of them with a
one-token request.  The truth is the answer of the endpoint, not the catalog of
somebody else: NVIDIA retired `meta/llama-3.1-70b-instruct` on 2026-08-26 and
Z.ai answered 400 "Unknown Model" for the id of the vault.

## 5. HOW THE URLs OF THIS DOCUMENT WERE CHECKED (2026-12-18)

* 22 of them were OPENED with the fetcher (the page answered with its own
  content: NVIDIA, Groq, DeepInfra, Hugging Face, z.ai, AI Studio, Cohere,
  Together, OpenRouter, SambaNova, Lightning AI, Saturn Cloud, Vast.ai,
  Fly.io, Paperspace, Vercel, Replit, Render, Railway, Koyeb, Cloudflare
  Workers AI, Oracle, Google Cloud, AWS, Colab, Modal, GitHub Actions and
  Codespaces).
* 15 of them could NOT be opened by the fetcher (the console is behind a
  browser): they were confirmed against the OFFICIAL DOCUMENTATION of the
  provider with a search (Cerebras, Chutes, Fireworks, xAI, Bedrock, Kaggle,
  Vertex AI, Alibaba Bailian, RunPod, SiliconFlow, ModelScope, Moonshot,
  StepFun, DeepSeek, Perplexity).
* The repository's OWN audit was read first: no tier of this list is recorded
  as retired there (GitHub Models WAS, and it is not on the list).

## 6. THE ENDPOINTS PROBED TODAY (MEASURED 2026-12-18, 22:0x UTC)

Every endpoint of the catalog was PROBED from this sandbox with a POST of one
token and NO key.  The answer is the truth of the route (the model id was a
deliberate nonsense, so the answer is about the route and not about the model):

* HTTP 401 (the key is needed, the route is right): huggingface (the body is
  the HTML of its wall, not a JSON: it may want a browser), chutes,
  deepinfra, together, siliconflow, dashscope, moonshot, stepfun, deepseek,
  llama, perplexity, hunyuan, bedrock, groq, cerebras, mistral, cohere, zai.
* HTTP 400 (the route is right, the model id was rejected): modelscope
  ("Invalid model id: x"), ai21 ("bad or missing authentication").
* HTTP 404 (the route is right, the model id was rejected): sambanova
  ("model_not_found"), fireworks ("Model not found").
* HTTP 503: novita (the service is down at this hour).
* HTTP 404 with a message: hyperbolic -> **the endpoint had been
  decommissioned**: the address is now `api.hyperbolic.ai/inference/v1`.
* The local Ollama (127.0.0.1:11434) is not here: it is the machine of the
  owner (the free compute of the parasite).

SO: the catalog is ALIVE end to end.  The keys are what is missing, and a
missing key is not an error: the provider is skipped and the report says so.

## 7. WHAT EACH KEY OF THE OWNER GIVES (MEASURED 2026-12-18, 22:0x UTC)

The five keys of the owner were SEALED (the secrets of the repository) and
MEASURED with a real request.  The answer of each one, verbatim:

| tier | the key answers | the models of the account | what answers | latency | verdict |
|---|---|---|---|---|---|
| z.ai | HTTP 200 | 13 | **ONLY `glm-4.5-flash`** (the other twelve answer 429 "Insufficient balance or no resource package") | 0.4 s | the workhorse, but it answers 429 "Rate limit reached" when it is hammered: the parasite paces it (3 s) |
| NVIDIA | HTTP 200 | 33 | `poolside/laguna-xs-2.1` (and `qwen/qwen4-35b-a3b`, `z-ai/glm-5.3-flash`) | 0.3 s / 0.5 s / 60 s | the biggest catalog: the id of the catalog (`meta/llama-3.1-70b-instruct`) was RETIRED (HTTP 410) |
| Groq | HTTP 200 | 11 | `qwen/qwen3.8-27b` (the answer is Rust) | 0.3 s | the id of the catalog (`llama-3.3-70b-versatile`) was RETIRED (HTTP 404) |
| Cerebras | HTTP 200 | 3 | `qwen-3.8-27b` and `gpt-oss-120b` | 0.2 s | the id of the catalog (`llama3.1-8b`) was RETIRED (HTTP 404) |
| Google AI Studio | **HTTP 403** | 0 (the list is empty) | NOTHING: every model answers "Permission denied on the service" | - | the key is sealed but it does not serve: the API of the project has to be enabled for it |
| Mistral | **HTTP 402** | 51 | NOTHING: every model answers "You need a subscription to access this API" | - | **NOT a free tier**: it leaves the rotation |
| OpenRouter | HTTP 200 for the list (477 models, 17 free) and HTTP 200 for the chat | 477 (17 free) | `nvidia/nemotron-3-ultra-550b-a55b:free` (200 in 2.8 s), `liquid/lfm-3-1.7b:free` (0.3 s), `recursive/flint-v1.1:free` (1.1 s), `openrouter/free` (0.7 s) | 0.3-2.8 s | the id of the catalog (the free of llama-3.3-70b) is GONE: HTTP 404 "This model is unavailable for free".  The key also has a budget of 100 dollars of its own |
| Cohere | HTTP 200 | 20 | `command-a-03-2025` (and command-a-plus-05-2026, command-r-08-2024) | 0.35 s | the route of the catalog (`/v2/chat/completions`) answers HTTP **405** for this key: the one that answers is **`/v2/chat`**, and its answer is NOT the one of OpenAI (the text is in `message.content` as a LIST of parts).  The parasite learned that shape |
| Chutes | the API answers (the key works) | - | NOTHING: every chute answers HTTP 404 "Not Found" | - | the account has NO CHUTE DEPLOYED (the id of a chute is `chutes/<the model or the id of the chute>`) |
| SambaNova | HTTP 200 for the list (4 models) | 4 | `gpt-oss-120b` (429 high demand), `GLM-5.3` (503 no serving capacity for your plan) | 0.3-0.6 s | the id of the catalog is gone (404) and the free deployment is CONGESTED: the tier is paced at 5 s |
| DeepInfra | HTTP 200 for the list (163 models) but HTTP 402 for the inference | 163 | NOTHING | - | "You need positive balance to do inference": it is NOT a free tier until the account has a balance, so it leaves the rotation |

THE THREE RULES THAT CAME OUT OF IT (all measured, all in the code):

1. **THE MODEL ID OF THE CATALOG DIES.**  Three of the five keys answered
   HTTP 404 or 410 to the id that the catalog carried.  The catalog now
   carries the id that ANSWERS, and the parasite paces every tier with the
   quota that was measured (z.ai 3 s, Groq 2 s, NVIDIA 2 s, Cerebras 1 s).
2. **A KEY THAT IS REFUSED IS NOT A TIER.**  The AI Studio key answers 403 to
   everything and Mistral answers 402: the parasite now EXHAUSTS a provider
   whose key is refused (401 or 403) or has no quota (402), so the rotation
   goes to the next tier instead of burning the retries of the run.
3. **THE MODELS THAT THINK ANSWER IN reasoning_content.**  `gpt-oss-120b`
   (of Groq and of Cerebras) and `qwen3.8` answer with the `content` EMPTY
   and the text in `reasoning_content`: without the fallback the parasite
   wrote an EMPTY body and the gate rejected every one of them.  The fallback
   is in `llm.rs` now.

## 8. THE LOOP CLOSES (MEASURED 2026-12-18)

The parasite asked Cohere (the free tier) for the body of tools/git-commit-retry.sh
FOUR times and the differential gate rejected the four bodies with four different
compile errors (Stdio: From<Vec<u8>> is not satisfied, Stdio: From<&mut File> is
not satisfied, cannot find module or crate rand).  The rejection went back to
the model every time, but the model did NOT converge: it INVENTED an API, because
the prompt only said that the standard library was allowed.

THE FIX: the prompt now carries the body that the gate ADMITTED (the one of the
tree) as the reference, and it says what the harness has (the standard library,
no crate at all, Stdio::piped() or a file with std::fs::File::create to capture
the output of a program).

MEASURED AFTER THE FIX: the FIRST attempt was ADMITTED.  The gate says ok for the
three scenarios (the commit works, there is nothing to commit, the commit fails
twelve times) and the verdict is: the differential gate is OK (1 admitted).  The shell
and the body of the free tier are IDENTICAL byte by byte.

## 9. THE ROTATION, PROVEN (MEASURED 2026-12-18)

The rotation of the parasite is proven END TO END:

1. the free tier of z.ai was rate-limited (HTTP 429 Rate limit reached);
2. the task went back to the queue and ANOTHER tier took it (Cohere);
3. Cohere answered in 7.2 seconds and the body compiled;
4. the DIFFERENTIAL GATE ADMITTED it:

       ADMITTED: tools/git-commit-retry.sh
           ok - the scenario the commit works
           ok - the scenario there is nothing to commit
           ok - the scenario the commit fails twelve times
       the differential gate is OK (1 admitted)

So: a free tier writes the Rust, a SPENT tier hands the work over, and the
gate decides byte by byte.

THE DOORS THAT ARE NOT FREE (and they leave the rotation):

* Together: there is no free trial, the billing asks a minimum credit of 15
  dollars for the first purchase (5 for the later ones) and the platform is
  fully prepaid.
* Fireworks: pay per token from the first request and the usage draws down
  PREPAID credits (its own pricing page).
* Mistral: HTTP 402 to every model (a subscription is needed).
* DeepInfra: HTTP 402 (a positive balance is needed for the inference).
* Chutes: the account has no chute deployed (every model answers 404).
* SambaNova: the key works but the free deployment is congested (503 and 429).
* AI Studio: it answers 403 from this sandbox and 200 from the CI.

The rotation keeps the tiers that ANSWER, and the ones that are spent are
exhausted at once so the work moves on.

## 10. THE AGENT API OF PERPLEXITY (the integration of 2026-12-18)

The parasite learned the AGENT API of Perplexity (POST https://api.perplexity.ai/v1/agent):
a new shape (the request has `input`, `instructions`, `effort`, `tools` and
`max_output_tokens`; the answer is in `output[]` with the items of type
`message` and in their `content[]` with the entries of type `output_text`
and the run with the web search carries a `search_results` item that is not
text).  The web search is a TOOL, so the tier is WEB GROUNDED: it is the tier
that can write a body of the port with the documentation of the standard
library of Rust at hand.

MEASURED (with the key of the owner):

* the Agent API answers HTTP 403 `restricted_api_key`: THE AGENT API REQUIRES
  PAID CREDITS (the sign-up credits and the subscriptions of Pro or Max do not
  count).  The tier is implemented and it waits for the credits of the console.
* the Orchestrator API answers the same 403.
* the classic API of Sonar is RETIRED: HTTP 403 `Sonar is now the Agent API.
  Use /v1/responses instead of /chat/completions`.
* the SEARCH API answers HTTP 200 and it is FREE: it is the native tool
  `md-perplexity-search` (crates/herramientas/src/bin/md-perplexity-search.rs),
  which asks for a query and prints the ranked web results (the title, the
  URL and the snippet).  The key is read from PERPLEXITY_API_KEY and it never
  goes to the argv.

AND A BUG OF THE CRATE THAT THE INTEGRATION FOUND: the file of the config of
curl took the name and the value of a header apart (`header = "Name": value`)
instead of the whole header in one string (`header = "Name: value"`), so curl
NEVER sent the header: the API answered HTTP 401 with a key that was correct.
The tools that talk to a server with a token were affected (the MCP gateway,
the OAuth of Drive and the new tool).  It is fixed, with a test.

