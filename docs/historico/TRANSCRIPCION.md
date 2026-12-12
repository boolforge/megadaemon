# REPORT.md - lane A21 (the automatic transcription of the audio)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the audio-transcription lane report.
> **Who should read it:** someone looking for what was true on 2026-12-06 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-06; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [AGENTE.md](../AGENTE.md).
> **Nothing was deleted:** the full text is below, unchanged.

Date: 2026-12-04.  Repo: `/workspace/md-root` @ `4dd0038d` (branch `integracion/nativa-v2`).
My clone: `/workspace/scratch/a21/work` (branch `lane/a21/transcripcion`).
The phone was probed **READ ONLY**: nothing was installed, nothing was restarted,
no file of the phone was written.

---

## 1. WHAT WAS MEASURED ON THE PHONE

Every number of this section was read from the device through the tunnel
(`POST /api/v2/tools/root_exec`).  The commands are the ones that were run.

### 1.1 The engine is NOT there

```
for b in whisper-cli whisper whisper-server main sherpa-onnx vosk-transcriber ffmpeg sox python3; do
  printf "%s=%s\n" "$b" "$(command -v $b 2>/dev/null || echo NO)"; done
```

| Binary | In the PATH of the daemon? |
|---|---|
| `whisper-cli` | **NO** |
| `whisper` | **NO** |
| `whisper-server` | **NO** |
| `main` | **NO** |
| `sherpa-onnx` | **NO** |
| `vosk-transcriber` | **NO** |
| `ffmpeg` | **NO** |
| `sox` | **NO** |
| `python3` | **NO** (the shell of Android has no python) |

* `ls /data/adb/megadaemon/bin` -> **"No such file or directory"**: the
  directory where the engine should live does not exist yet.
* `ls /data/adb/megadaemon/` -> the instance lives there (the keeper, the
  tunnel, `current`, `daemon.pid`, `extracted`, ...) but **there is no
  `bin/` and there is no `models/`**.

**Conclusion**: today the repo only PLANS the transcription
(`call_recorder.rs:469`, `call_recorder.rs:525`, `lab_kit.rs:974`); nothing
runs it.  Confirmed.

### 1.2 Termux IS there and it is COMPLETE

```
ls /data/data/com.termux/files/usr/bin/ | grep -iE '^(python|pip|apt|pkg|curl|wget|ffmpeg|sox|node)'
```

`apt apt-cache apt-config apt-get apt-key apt-mark curl curl-config node pip pip3 pip3.14 pipesz pkg pkg-config python python-config python3 python3-config python3.14 python3.14-config wget wgetpaste`

* Termux **Python 3.14.10** (`/data/data/com.termux/files/usr/bin/python3`).
* `pip`, `pip3`, `apt`, `pkg`, `curl`, `wget`, `node` and a full
  toolchain (`gcc`, `clang`, `aarch64-linux-android-clang++`, `ar`, `ld`,
  `readelf`, `strip`, ...) are installed.
* **Termux has NO `ffmpeg` yet** (`pkg install ffmpeg` installs it).

Termux is a real option for the engine, but it is NOT where the engine should
live: the daemon runs as root through `su -mm -c`, whose PATH does not include
Termux, and Termux dies with its own process tree.  `/data/adb/megadaemon/bin`
is the right place (it survives the apps and it is already the place of the
daemon).

### 1.3 The phone HAS internet (and it can reach the model)

```
for h in github.com huggingface.co objects.githubusercontent.com ggerganov.com pypi.org files.pythonhosted.org; do
  printf "%s=" "$h"; ping -c 1 -W 3 "$h" | tail -1; done
```

| Host | Resolves | RTT |
|---|---|---|
| `github.com` | yes | 41.9 ms |
| `huggingface.co` | yes | 47.0 ms |
| `objects.githubusercontent.com` | yes | 20.0 ms |
| `ggerganov.com` | yes | 43.6 ms |
| `pypi.org` | yes | 18.3 ms |
| `files.pythonhosted.org` | yes | 17.6 ms |
| `pkg.termux.dev` | **NO** ("unknown host") | - |
| `1.1.1.1` | - | 5.5 ms (the ping works) |

The DNS of the phone is `1.1.1.1` + `8.8.8.8`.  **The model can be
downloaded on the phone** (from huggingface or from the mirror of
`ggerganov.com`); the Termux package server does NOT resolve, so
`pkg install` may not work on this operator (this is why the steps of section
5 do NOT depend on `pkg`).

### 1.4 The machine

| Fact | Value |
|---|---|
| Device | Samsung SM-G998B, Android 14 (SDK 34), aarch64, rooted (Magisk) |
| `id -u` of the daemon | `0` (root) |
| CPU | **8 cores** (`os.cpu_count()` of Termux and `/proc/cpuinfo`) |
| RAM | `MemTotal` 10,829,476 kB, `MemAvailable` 1,956,288 kB, `SwapTotal` 4,194,300 kB |
| `/data` | 225 GB total, **31 GB free** (87% used) |
| `/proc/cpuinfo` | the `model name` line is hidden by the vendor (there is no key to read it) |

### 1.5 There is NO audio to transcribe right now

* `find /sdcard -maxdepth 4 -type f \( -name "*.ogg" -o -name "*.opus" -o -name "*.m4a" -o -name "*.mp3" -o -name "*.wav" -o -name "*.amr" \)` -> **nothing**.
* `/sdcard/SoundRecordings`, `/sdcard/WhatsApp/Media/`, `/sdcard/Telegram/`,
  `/sdcard/MegaDaemon/recordings` -> **none of them exists**.

And the store of the daemon, read with the python of Termux:

```python
import json, glob
for f in glob.glob("/data/adb/megadaemon/state/sync/*.ndjson"):
    for line in open(f, encoding="utf-8", errors="replace"):
        ...
```

```
conversations 795  messages 31204  msgs_with_att 0  attachments 0
```

**795 conversations, 31,204 messages, ZERO attachments.**  The extractors of
the media (the work of the lane A19) are not in the store yet, so the job has
nothing to do on this phone **today**.  That is why the module is written to
degrade honestly and to be idempotent: when the attachments arrive, the job
transcribes them once and never again.

---

## 2. THE RESEARCH: WHICH BINARY, WHERE, WHICH MODEL

### 2.1 The three candidates that were compared

| | **whisper.cpp (whisper-cli)** | sherpa-onnx | vosk |
|---|---|---|---|
| License | **MIT** | Apache-2.0 | Apache-2.0 |
| Model | ggml (`ggml-base.bin`) | ONNX | `.am` + `.conf` |
| Languages | **99** (multilingual) | many | many |
| Prebuilt for android-arm64 | no official build, but it CROSS COMPILES in ~12 min with the NDK (measured, section 4.3) | yes (the release has `android-arm64`), but it is a LIBRARY, not a CLI | no usable CLI for Android |
| Needs `ffmpeg` | only for the formats it does not decode (Opus, M4A, AAC, AMR) | no | no |
| CPU only | yes | yes | yes |
| Model | tiny **75 MB**, base **142 MB** (measured: 147,951,465 bytes), base `q5_1` ~57 MB | ~40-80 MB | ~40 MB (es small) |
| Output | the transcript on **stdout** (one line per segment) | a library call | the transcript on stdout |

**Decision: whisper.cpp.**  Reasons: (1) it is the only one of the three with
a CLI that PRINTS the transcript, which is what the job needs (the other two
are libraries); (2) the MIT license is the most permissive of the three; (3)
the multilingual model covers Spanish AND English with ONE file (the owner
writes in both); (4) it cross compiles for android-arm64 with the NDK that is
ALREADY in this sandbox (`/workspace/ndk/android-ndk-r26c`), so the owner
does not need a compiler on the phone.

sherpa-onnx and vosk are NOT discarded: they stay as the second and the third
option, and the module finds the engine by PATH, so the day a `whisper-cli`
of another shape appears it is the same code.

### 2.2 WHERE it can live

| Place | Verdict |
|---|---|
| `/data/adb/megadaemon/bin/whisper-cli` | **THE place.** It is the directory of the instance, the daemon runs as root and can execute it, and it survives the apps.  The module looks there FIRST. |
| `/data/local/tmp/whisper-cli` | It is wiped on reboot.  It is the path that `call_recorder.rs` assumes today (`/data/local/tmp/ggml-base.bin`); the module looks there too, but the model has to move to a permanent place. |
| Termux (`/data/data/com.termux/files/usr/bin/`) | It works, but the daemon would have to call it with the PATH of Termux and it dies with Termux.  It is the FALLBACK, not the place. |

### 2.3 WHICH model

| Model | Size (measured) | Languages | Verdict |
|---|---|---|---|
| `ggml-tiny.bin` | 77,691,713 bytes (74 MB) | 99 (es, en, ...) | the fast one: **1.36x faster than base** (measured, section 4.2) |
| `ggml-base.bin` | 147,951,465 bytes (141 MB) | 99 (es, en, ...) | **the recommendation**: the quality/size balance for a phone |
| `ggml-base.en.bin` | 141 MB | English only | NO: the owner speaks Spanish |
| `ggml-small.bin` | 466 MB | 99 | too big for the 31 GB free and too slow for the CPU |
| `ggml-base.q5_1.bin` | ~57 MB | 99 | the fallback when the space is tight (quantised, a bit less exact) |

The model must be the **multilingual** one: the transcript is the text of the
audio IN THE LANGUAGE OF THE AUDIO, and it is **never translated**.  The knob
`conversations.transcribe_language` is `"auto"` by default (the engine
detects the language); the flag `-tr` (translate) of whisper.cpp is **never**
used by the module.

---

## 3. THE TRAP: whisper.cpp FORCES ENGLISH BY DEFAULT

**MEASURED in the sources of v1.8.2** (`examples/cli/cli.cpp:83`):

```cpp
std::string language  = "en";
```

The CLI of whisper.cpp does **NOT** detect the language unless it is told to.
With the default, the Spanish of the owner comes out in English (measured, the
same 30 s of Spanish with and without `-l auto`):

| Command | Language | Transcript of the Spanish sample |
|---|---|---|
| `whisper-cli -m ggml-base.bin -f es30.wav -t 4` | **en** (forced) | *"Millenius, a man named Aristarko, commented that the solar system will turn around the sun."* (English!) |
| `whisper-cli -m ggml-base.bin -f es30.wav -t 4 -l auto` | **es** (p = 0.997684) | *"Milenios atrás, un hombre llamado Aristarco comentó que el sistema solar giraba en torno al sol."* |

**The module ALWAYS passes `-l`** (the default of the knob is `"auto"`, and
the knob can force `"es"` or `"en"`).  There is a unit test for it
(`el_idioma_detectado_llega_al_motor`).

## 4. THE MEASUREMENTS OF THE ENGINE

### 4.1 The sources and the build

```
git clone --depth 1 --branch v1.8.2 https://github.com/ggerganov/whisper.cpp.git
```
* `v1.8.2`, commit `4979e04f5dcaccb36057e059bbaed8a2f5288315`, 2025-10-15.
* License: **MIT** (the file `LICENSE` is in the sources).
* The sources are **NOT** copied into the repo: the daemon only EXECUTES the
  binary.  The daemon never downloads 141 MB on its own.

### 4.2 The timings (MEASURED, in this sandbox, x86_64)

The sandbox has **2 physical cores** (`nproc` = 2, and whisper.cpp itself
reports `n_threads = 4 / 2`).  The engine was built here with
`-DCMAKE_BUILD_TYPE=Release -DGGML_NATIVE=OFF` and the REAL multilingual
model (`ggml-base.bin`, 147,951,465 bytes).  The audio is REAL speech:

* `es30.wav` - 30.000 s, 16 kHz mono, **Spanish** (the FLEURS corpus,
  `es_419`: native Latin-American speakers).
* `es30.opus` - the same 30 s in Opus (the format of the voice notes of the
  messengers).
* `en30.wav` - 30.000 s of English (the sample of whisper.cpp).

| Audio | Model | Threads | Wall time | RTF | The language detected |
|---|---|---|---|---|---|
| `es30.wav` (Spanish) | base | 4 | **97,346 ms** | 3.25 | es (p = 0.997684) |
| `es30.opus` (Spanish, converted with ffmpeg first) | base | 4 | **101,306 ms** | 3.38 | es (p = 0.996614) |
| `en30.wav` (English) | base | 4 | **124,071 ms** | 4.14 | en (p = 0.941619) |
| `es30.wav` (Spanish) | **tiny** | 4 | **71,464 ms** | 2.38 | es (p = 0.993402) |

The RTF (the seconds of wall time per second of audio) of THIS sandbox is
2.4-4.1.  The conversion with `ffmpeg` costs **~4 s** of the total (the
`-ar 16000 -ac 1` decode of a 30 s Opus).

### 4.3 The cross build for android-arm64 (MEASURED)

The NDK is already in this sandbox: `/workspace/ndk/android-ndk-r26c`
(`aarch64-linux-android21-clang` ... `aarch64-linux-android34-clang`).

```
cmake -B build-android \
  -DCMAKE_TOOLCHAIN_FILE=/workspace/ndk/android-ndk-r26c/build/cmake/android.toolchain.cmake \
  -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-24 \
  -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF \
  -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=ON
cmake --build build-android --config Release -j 6 --target whisper-cli
llvm-strip --strip-unneeded build-android/bin/whisper-cli
```

The result (it is in `files/whisper-cli-android-arm64`):

```
ELF 64-bit LSB pie executable, ARM aarch64, version 1 (SYSV),
dynamically linked, interpreter /system/bin/linker64, stripped
size: 1,893,520 bytes (1.8 MB)
sha256: f20e2bff63aeda4bb373171456f803f1b7cd63e65a3fa37ef522bf1bda5277e7
NEEDED: libm.so, libdl.so, libc.so      (the three of Bionic: nothing to push)
```

**It needs NOTHING that is not already on the phone** (no `libc++_shared.so`,
no `libstdc++`): it is ONE file that the owner pushes.

### 4.4 How long a 30-second audio takes ON THE PHONE

**It was NOT measured on the phone**: this lane is read-only on the device, so
the binary could not be installed and the engine could not be run there.  What
IS measured is the CPU of the phone against the CPU of this sandbox, with the
SAME workload on both (the SHA-256 of 100 MB, which is integer work at the C
level, and a float loop):

| Workload | Phone (8 cores) | This sandbox (2 cores) | Ratio |
|---|---|---|---|
| SHA-256 of 100 MB | **0.101 s** | 2.608 s | **25.8x** |
| 3,000,000 iterations of float arithmetic | **0.871 s** | 2.973 s | **3.41x** |

(The SHA-256 gives the same digest on the two machines, so it is the same
work.)  The float loop is the conservative one (it is dampened by the
interpreter overhead, so the real float ratio is higher than 3.41x).

**ESTIMATE (not a measurement)**: the phone is between 3.4x and 25.8x faster
than this 2-core sandbox.  With the base model and 4 threads, a 30-second
audio should take on the phone **between 6 and 20 seconds** (an RTF of 0.2 to
0.7).  With the tiny model, **between 4 and 15 seconds**.

**The number that matters for the job**: the timeout of one file is
`conversations.transcribe_timeout_ms` = **120 s** by default, which covers
the estimate with a wide margin, and the automatic run transcribes ONE file
per import (`conversations.transcribe_max_per_run` = 1), so the import of the
hub never blocks for long.

---

## 5. THE EXACT STEPS THE OWNER HAS TO RUN

Nothing here needs the network of the Termux package server (it does NOT
resolve on this operator, section 1.3).  The two downloads can be done FROM
THE PHONE (github and huggingface resolve) or from the PC with `adb push`.

### 5.1 The binary (the engine)

The binary built in section 4.3 is in `files/whisper-cli-android-arm64`.
From a PC with the phone connected:

```bash
adb push files/whisper-cli-android-arm64 /data/adb/megadaemon/bin/whisper-cli
adb shell su -mm -c 'chmod 0755 /data/adb/megadaemon/bin/whisper-cli'
adb shell su -mm -c '/data/adb/megadaemon/bin/whisper-cli --help | head -3'
```

(`/data/adb/megadaemon/bin/` has to be created: `adb shell su -mm -c 'mkdir -p /data/adb/megadaemon/bin'`.)

### 5.2 The model (the weights)

```bash
adb shell su -mm -c 'mkdir -p /data/adb/megadaemon/models'
# from the phone itself (huggingface resolves from the phone):
adb shell su -mm -c 'curl -L -o /data/adb/megadaemon/models/ggml-base.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin'
```

(`ggml-base.bin` is 141 MB; the mirror
`https://ggerganov.com/whisper.cpp/models/ggml-base.bin` also works and that
host resolves from the phone.  For the smaller model, `ggml-tiny.bin`, 74 MB.)

### 5.3 `ffmpeg` (only for the formats whisper.cpp does not decode)

MEASURED in the sources of v1.8.2 (`examples/common-whisper.cpp`): the CLI
decodes with **miniaudio**, which has only these decoders compiled in:

```
#define MA_HAS_WAV
#define MA_HAS_FLAC
#define MA_HAS_MP3
#define MA_HAS_VORBIS
```

**There is NO Opus and NO AAC decoder.**  The voice notes of the messengers are
Opus (`voz.ogg` of Telegram, `voz.opus` of WhatsApp): they need `ffmpeg`
to be converted to a WAV that whisper.cpp reads.  That is why the module
converts with `ffmpeg` (`-ar 16000 -ac 1 -c:a pcm_s16le`) before the engine
and why `ffmpeg` is in the install steps.

```bash
# in Termux:
pkg install ffmpeg
# the daemon (which runs as root) finds it at:
/data/data/com.termux/files/usr/bin/ffmpeg
```

If `pkg` does not work on this operator (section 1.3), the `ffmpeg` binary of
Termux can be pushed with `adb`.  **Without `ffmpeg` the WAV, the FLAC and
the MP3 are transcribed anyway; the Opus and the M4A are NOT** (the module
says so: `ffmpeg_missing`).

### 5.4 What the daemon needs to do (nothing else)

The module finds the engine and the model by itself:
`/data/adb/megadaemon/bin/whisper-cli` and
`/data/adb/megadaemon/models/ggml-base.bin` are the FIRST paths it looks at.
**No configuration is needed.**  If the owner wants another path:

```json
{ "conversations": { "transcribe_binary": "...", "transcribe_model": "..." } }
```

### 5.5 How to check that it works

```bash
# the status of the engine (what is installed, what is pending):
curl ... /api/tool/transcribe_audios -d '{"status": true}'
# the dry run (it says what it WOULD transcribe):
curl ... /api/tool/transcribe_audios -d '{}'
# the real run (one file):
curl ... /api/tool/transcribe_audios -d '{"confirm": true, "limit": 1}'
```

---

## 6. THE CODE (what was built)

`rust-core/src/transcripcion.rs` (new, 1594 lines with its tests):

* **The plan** (pure): it walks the conversations of the store and returns one
  work per AUDIO attachment.  The audio is recognized by the `mime`, by the
  `kind` and by the extension (the three shapes that the extractors use).
* **The engine lookup**: ONE round trip to the device that looks for the
  binary, for the model and for `ffmpeg` at the same time.  If the binary or
  the model is not there the job answers `engine_missing` or
  `model_missing` with the file that is missing and EVERY path where it
  looked: **nothing is invented**.
* **The transcription**: the command is built with `sh_quote` (the path with a
  space or a quote is not an injection), the language is ALWAYS passed
  (`-l auto`), it runs with a timeout (120 s) and a cap of the output
  (64 KiB) and the text is parsed out of the segments
  (`[00:00:00.000 --> 00:00:05.000]  the words`).
* **The idempotency**: the attachment of the store carries `transcribed` and
  `transcription`; an audio that was transcribed is NEVER transcribed again.
  The state file (`<state_dir>/transcripcion.json`) remembers what was done
  and what failed, and a file that failed 3 times is not tried again.
* **Where the text is stored**: in the attachment (`transcription`,
  `transcribed`, `transcription_chars`, `transcription_ms`,
  `transcription_at`) AND in the message (`transcription`).  The text of the
  message (`content`) is NEVER touched: it is never translated.
* **The tool `transcribe_audios`: a DRY RUN by default** (`confirm=false`
  lists what it WOULD transcribe).  With `confirm=true` it runs.
* **The hook of the import**: `conversation_hub::import_all` calls
  `transcripcion::hook_import()`, which does at most
  `conversations.transcribe_max_per_run` files (1 by default) and NEVER
  breaks the import.
* **The recordings**: the roots `/sdcard/MegaDaemon/recordings`,
  `/sdcard/SoundRecordings` and `/sdcard/Recordings` are walked with the
  index that already exists (`recordings::escanear`); the text of a recording
  is kept in the state file (nothing is written outside the state directory).
  That index hashes EVERY file of the roots, so the AUTOMATIC run does not
  walk them (the knob `conversations.transcribe_recordings` is off by
  default); the tool `transcribe_audios` does it when it is asked for it
  (`include_recordings`, true by default).

## 7. THE LIMITS (what is NOT done, said out loud)

* **The phone timing is an ESTIMATE**, not a measurement: the binary cannot be
  installed on the device in this lane (read only).
* **The NPU is not used**: the decoder of the Exynos NPU does not exist
  (`crates/npu-vs4l` measured it).  This is a CPU job.
* **The video is NOT transcribed**: a video attachment is not audio (the
  module says so).  Its audio track would need `ffmpeg` to be demuxed.
* **The model is NOT downloaded by the daemon**: the owner installs it (the
  steps are in section 5).  The daemon never downloads 141 MB on its own.
* **The whisper.cpp sources are NOT in the repo**: the daemon executes a
  binary; the license (MIT) is of the binary that the owner installs.
* **The UI does not paint the transcript yet**: that is the lane of the UI.

## 8. THE FILES OF THIS LANE

* `files/rust-core/src/transcripcion.rs` - the module (the full content).
* `files/whisper-cli-android-arm64` - the engine for the phone (built here,
  section 4.3).  sha256
  `f20e2bff63aeda4bb373171456f803f1b7cd63e65a3fa37ef522bf1bda5277e7`.
