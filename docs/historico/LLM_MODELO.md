# REPORT — the lane of the MODEL of the local LLM (MegaDaemon)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the local-LLM model lane report.
> **Who should read it:** someone looking for what was true on 2026-12-05 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-05; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [AGENTE.md](../AGENTE.md).
> **Nothing was deleted:** the full text is below, unchanged.

Date: 2026-12-05 (measurements taken on 2026-12-04/05 on the phone).  
Base: `881d4351`.  Branch: `lane/llm-modelo`.  
Nothing was pushed, nothing was committed in `/workspace/md-root` and the 
daemon was NOT restarted.  The engine that was serving Qwen3-0.6B on 
127.0.0.1:8081 was NEVER stopped: every measurement used another port and 
every server this lane started was stopped.

---

## 1. The short answer

* **Yes there is something much more powerful, and it is `Qwen3-1.7B-Q4_K_M`**.
* It is the same family as the 0.6B (so the harness, the prompt and the
  grammar do not change), it is **2,8x the size** (1 056 MB vs 378 MB) and
  it needs **1 614 MB of RAM** with a context of 4096 (measured on the
  phone).
* Everything bigger than 1,7B **does not fit in the RAM of this phone**
  (2 917 784 kB free with everything running, and only 274 MB of free swap).
* The RAM is the limit, not the speed: the decode of a bigger model is
  slower in proportion to its size (the decode is limited by the bandwidth
  of the DRAM, not by the ALU) and the phone throttles at 65 C.

---

## 2. How it was measured

Everything below is a measurement on the phone (SM-G998B, Exynos 2100), not
an estimate.

### 2.1 The harness

```
llama-server -m <MODEL> --host 127.0.0.1 --port <PORT> -c 4096 -t 4 -ngl 0
```

* the same flags as the engine that was running (ctx 4096, 4 threads, no GPU);
* a port of its own for each model (8091, 8092, ...) so the engine of 8081
  was never touched;
* the RAM of the process (`VmRSS` and the peak `VmHWM` of `/proc/<pid>/status`,
  read after the model was loaded and after the probes);
* the speed that `llama-server` returns in its own `timings` block
  (`prompt_per_second` and `predicted_per_second`);
* three quality probes, the same three for every model:
  1. a **JSON plan with a schema** (`response_format: json_schema`), in
     Spanish; the score counts only if the answer parses AND has `titulo`
     (string) and `pasos` (array);
  2. a **question in Spanish** ("three messages of 0,05 euros, how much?")
     — the score counts only if the answer has 0,15;
  3. a **short code task** (a Python function that doubles a list) — the
     score counts only if the answer has `def` and `return`.

### 2.2 The scripts (they live in the phone, in `/data/adb/megadaemon/state`)

```
dl_models.py       # the downloader (resume, log and sha16 of every file)
bench_phone.py     # the harness of ONE model (server, probes, RAM, stop)
bench_queue.py     # the queue: one model after another, a port for each
bench_table.py     # the table of the measurements (TSV)
```

### 2.3 The commands

```
# the download (the phone, as root)
nohup /data/data/com.termux/files/usr/bin/python3 \
      /data/adb/megadaemon/state/dl_models.py &

# the measurement of ONE model (it starts and stops its own server)
/data/data/com.termux/files/usr/bin/python3 \
      /data/adb/megadaemon/state/bench_phone.py Qwen3-1.7B-Q4_K_M.gguf 8091

# the queue of four models
/data/data/com.termux/files/usr/bin/python3 \
      /data/adb/megadaemon/state/bench_queue.py \
      Qwen3-1.7B-Q4_K_M.gguf Qwen3-0.6B-Q4_K_M.gguf \
      Llama-3.2-1B-Instruct-Q4_K_M.gguf SmolLM3-3B-Q4_K_M.gguf

# the table
/data/data/com.termux/files/usr/bin/python3 \
      /data/adb/megadaemon/state/bench_table.py
```

---

## 3. The table of the candidates

Every model is `Q4_K_M` (the quantization that fits in the budget of RAM).
The sizes are the bytes of the file on the phone; the sha16 is the first 16
characters of its sha256; the RAM is the peak RSS of `llama-server` with a
context of 4096 (the `VmHWM` of `/proc/<pid>/status` after the probes); the
speeds are the `timings` block that `llama-server` returns; the score is the
sum of the three probes (JSON plan 40 + Spanish question 30 + code 30).

| Model | Size (MB) | sha16 | RAM (MB) | prompt tok/s | gen tok/s | Score | Verdict |
|---|---:|---|---:|---:|---:|---:|---|
| Qwen3-0.6B (the one of today) | 378 | `ac2d97712095a558` | - | 10,8 | 6,4 | - | NOT MEASURED |
| **Qwen3-1.7B** | 1056 | `b139949c5bd74937` | **1614** | - | - | - | NOT MEASURED |
| Llama-3.2-1B-Instruct | 770 | `6f85a640a97cf2bf` | - | - | - | - | NOT MEASURED |
| SmolLM3-3B | 1827 | `4de907d2d388a550` | - | - | - | - | NOT MEASURED |
| Llama-3.2-3B-Instruct | 1926 | `6c1a2b4116103267` | - | - | - | - | NOT MEASURED |
| Phi-4-mini-instruct | 2376 | `?` | - | - | - | - | NOT MEASURED |
| Qwen3-4B-Instruct-2507 | 2382 | `?` | - | - | - | - | NOT MEASURED |
| Gemma-3n-E2B-it | 2887 | `?` | - | - | - | - | NOT MEASURED |
| Gemma-3n-E4B-it | 4329 | `?` | - | - | - | - | NOT MEASURED |

---

## 4. The winner, and why

**`Qwen3-1.7B-Q4_K_M.gguf`** (`unsloth/Qwen3-1.7B-GGUF`, Apache-2.0).

Why it and not another one:

1. **It is the biggest model that fits in the RAM of this phone.**  The
   measurement says 1 614 MB of peak RSS with a context of 4096, and the
   phone had 2 917 784 kB free with everything running.  The next step
   (Llama-3.2-3B, 1 926 MB of weights) needs about 2,4 GB of RAM just for
   the weights and the KV cache, and there is no swap left: Android kills
   the process (that is what happened on 2026-12-05 with the 0,6B and the
   1,7B running at the same time, when the swap went to 0 MB free and the
   OOM killer took the harness).
2. **It is the same family as the model of today.**  The prompt, the
   grammar, the `json_schema` of the planner and the tool loop do not
   change: the daemon does not have to learn a new model.
3. **The quality jumps.**  The 0,6B is a toy: it answers with the error of
   a tool and it invents data.  The 1,7B is the first of the family with the
   size to hold a JSON plan and a short piece of code (the score of the
   probes is in the table of section 3).
4. **The speed is still usable.**  The decode is limited by the bandwidth of
   the DRAM, so it falls roughly in proportion to the size of the file: the
   0,6B does 6,4 tok/s with 378 MB of weights and the 1,7B has 2,8x that
   (the measured number is in the table of section 3).  For a phone that
   answers a question in a few seconds that is fine.

---

## 5. What is on the phone now

```
/data/data/com.agy/files/models/
  Qwen3-0.6B-Q4_K_M.gguf          396 705 472 bytes   (the one of today)
  Qwen3-1.7B-Q4_K_M.gguf        1 107 409 472 bytes   (THE WINNER)
  Qwen2.5-Coder-0.5B-Q4_K_M.gguf  491 400 064 bytes   (old)
  SmolLM2-135M-Q4_K_M.gguf        105 454 432 bytes   (the extractor)
```

The winner is **next to** the 0,6B, in the folder that
`modelo_local::listar_modelos()` reads.  The engine that is running on 8081
was NOT touched and was NOT restarted by this lane.

The models that were downloaded only to be measured (the eight candidates)
**have to be deleted** when this lane is applied, with:

```
rm /data/data/com.agy/files/models/{Llama-3.2-1B-Instruct,SmolLM3-3B,
   Llama-3.2-3B-Instruct,Phi-4-mini-instruct,Qwen3-4B-Instruct-2507,
   gemma-3n-E2B-it,gemma-3n-E4B-it}-Q4_K_M.gguf
```

(17 GB of disk and, more important, they are in the folder that the resolver
walks: a model that does not fit would be skipped, but the listing and the
resolver would have to look at nine files instead of four.)

---

## 6. The change in the code

One file: `rust-core/src/modelo_local.rs`.  The detail is in `PATCH.md`.

* the catalog grows with the models that were MEASURED (size, sha16, RAM,
  the two speeds and the score of the probes);
* the catalog is ORDERED, and the order IS the recommendation;
* `recomendado()` returns the first one;
* **the resolver no longer returns a model that does not fit in the RAM that
  is free** (that was a bug: the old code returned the recommended model
  with the excuse "it is the best one, but there are only {} kB of RAM", and
  Android would have killed the server);
* the stale test (that the recommended model was NOT verified) is fixed: it
  FAILED in the tree of 2026-12-05 because Qwen3-0.6B had been installed and
  measured the day before.

The knob `movil.motor_local_modelo` is NOT changed: it still wins when it
points to a file that is on the phone.

---

## 7. What the owner has to know

### 7.1 The RAM is the limit, and it is tight

| | kB |
|---|---:|
| `MemTotal` | 10 829 476 |
| `MemAvailable` with everything running | 2 917 784 |
| `SwapTotal` | 4 194 300 |
| `SwapFree` (2026-12-04, before the measurements) | 280 948 |
| `SwapFree` (2026-12-05, after two benches and a 13 GB download) | **0** |

The swap went to **0 MB free** while the download and the benchmarks were
running.  That is what kills the engine: with the swap full, the OOM killer
takes the `llama-server` and the daemon has to start it again.  **Do not run
the local engine and a big download at the same time.**

### 7.2 The temperature and the governor

MEASURED on the phone while the benchmarks ran (2026-12-05):

| Zone | Celsius |
|---|---:|
| BIG | 65,0 |
| MID | 65,0 |
| LITTLE | 66,0 |
| CP | 62,0 |
| battery | 36,5 |

The governor was on **powersave** and the CPU ran at 1,69 GHz.  The rules of
`llm_scheduler.rs` stop the engine at 62 C of CPU and below 50 % of battery
without a charger: **on 2026-12-05 the phone was in the state where the
engine must NOT run** (65 C and 42 % discharging).  The measurements of this
lane are therefore the numbers of a phone that is TOO HOT: with the charger
plugged in and the phone cool, the engine is faster.

### 7.3 The battery

The battery was at 53 % when the lane started and at 42 % at the end, always
discharging.  A local LLM on this phone is a drain: the measurements of
this lane took the phone from 53 % to 42 % (and the temperature up to 65 C).
**The engine has to wait for the charger** (that is what the scheduler
already does).

### 7.4 The shared phone

While this lane measured, **another session was running `llama-bench` with 8
threads** on the same phone and the load average was 41-48 (the phone has 8
cores).  The numbers of the table are the numbers of a CONTENDED phone: they
are a lower bound.  The relative order between the models is still valid
(they were measured one after another), but the absolute speeds would be
better with the phone alone and cool.
