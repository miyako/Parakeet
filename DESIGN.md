# **Parakeet — 4D Component & CLI Design**

Proposed architecture

Rust

Windows x64 · macOS Universal

My recommendation is to build **Parakeet as a sibling of TranscribePsy2**, preserving its component architecture, process lifecycle, JSONL protocol and 4D programming conventions, but replacing the inference engine with `parakeet-rs`.

There is one important advantage: `parakeet-rs` supports considerably more than conventional offline transcription. Its current implementation covers offline recognition, streaming recognition, multilingual models, unified offline/streaming models and speaker-aware transcription.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



The component should expose these capabilities through one coherent API rather than creating separate 4D components for each model.

## **1. Proposed identity**

| Item                  | Proposed value               |
| --------------------- | ---------------------------- |
| Repository            | `4d-parakeet`                |
| Component             | `Parakeet.4dbase`            |
| 4D namespace          | `Parakeet`                   |
| Public class          | `cs.Parakeet.Transcriber`    |
| CLI executable        | `parakeet-cli`               |
| Runtime               | Rust                         |
| Inference engine      | `parakeet-rs`                |
| Model runtime         | ONNX Runtime                 |
| IPC                   | NDJSON over stdin/stdout     |
| 4D process management | `4D.SystemWorker`            |
| Platforms             | macOS Universal, Windows x64 |

The CLI is a standalone product, not merely an internal helper. It should be fully usable from Terminal or PowerShell without 4D.

## **2. Model support**

The component should distinguish model architecture from model identity.

The NVIDIA collection includes several generations and architectures, not just one Parakeet model.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://huggingface.co\&sz=32)

a nvidia Collection



[LLM Masking: Protecting Sensitive Information in AI Applications | by Akshay Chame | Medium](https://images.openai.com/static-rsc-4/PozCbg_Vv24_ffZm87FwQhy-LeovGb5s7Up7Xgqq-cYSPPquaj8erSDC559Jsr7RpFroxzRcIelkXGzbUXXHL_kJgNDa1VMc7goOB9YhVhNteTQT8GTigRIoOXliTxcfCq8UM8a1kRQ8XRIN1Ssa7ECnW78VV7cO9EEAY2uk3o4?purpose=inline)

**CTC**

Offline transcription. Primarily English. Supports token-level timestamps.

Parakeet CTC 0.6B / 1.1B

[NVIDIA Open Sources Parakeet TDT 0.6B: Fastest ASR Model | Asif Razzaq posted on the topic | LinkedIn](https://images.openai.com/static-rsc-4/ZTlLFm9AI--dK2oUNUHAjerYFyJTqG2Wat-7RYVNTD3ygDnAft5zU93gpyf6oZ1wAQQ93xkUdmLJfsmoYryTj9yUWje3cNH_WtLJuGTXqK2RtcdgrltWqV8AHYuddsxUkGcVAoDO7DWn3dYZItq-yDBx86WA-ZhBHC_g_SFPels?purpose=inline)

**TDT**

Offline multilingual transcription, with automatic language detection and timestamp support.

Parakeet TDT 0.6B / 1.1B

[NVIDIA's Parakeet-TDT-0.6B-v2: A fast, multilingual speech-to-text model | Andrei Krasilnikov posted on the topic | LinkedIn](https://images.openai.com/static-rsc-4/55LJjHbcB2-ytkezvx49GOjyxwqt24BxH_JMfGgGjiIUU7Jv6W0AKj-nTuqrT3C3SB040XkhJRtBJhZ-Fdyvb2vqOZJdH6X1q4aPN8qfkVSy-OeJZobAImMhLqSukXl0C87zzuaq6bfnZF8tm5DXmxQYKIDtC7UF45wlD2S0kDc?purpose=inline)

**TDT-CTC**

Additional architecture variants, including the Japanese-specific 0.6B model.

Parakeet TDT-CTC 0.6B-JA

The `parakeet-rs` project also implements EOU, Nemotron streaming, Unified and Multitalker recognition. These should be considered additional engine capabilities, not assumed to be interchangeable with the NVIDIA Parakeet collection.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



**Important:** Do not promise that every NVIDIA collection checkpoint is supported simply because it belongs to the Parakeet family. Maintain an explicit, tested compatibility registry mapping model IDs to engine architectures and capabilities.

## **3. CLI design**

I would use a command structure similar to Transcribepsy2, with `serve` as the primary command for persistent sessions.

### **Command overview**

```
parakeet-cli --version
parakeet-cli --help

parakeet-cli models
parakeet-cli models info --model <path>
parakeet-cli models validate --model <path>
parakeet-cli models download --id <huggingface-id>

parakeet-cli devices
parakeet-cli backends

parakeet-cli check --model <path>
parakeet-cli transcribe --model <path> --input <audio-file>
parakeet-cli serve --model <path>

parakeet-cli doctor
```

### **3.1 One-shot transcription**

```
parakeet-cli transcribe \
  --model ~/.cache/parakeet/parakeet-tdt-0.6b-v3 \
  --input meeting.wav \
  --language auto \
  --timestamps words \
  --format json \
  --output transcript.json
```

Supported input:

- WAV
- FLAC
- MP3
- M4A/AAC
- Other formats only where the selected audio decoder supports them.

Output formats:

| Format  | Description                |
| ------- | -------------------------- |
| `text`  | Plain transcript           |
| `json`  | Complete structured result |
| `srt`   | SubRip subtitles           |
| `vtt`   | WebVTT subtitles           |
| `jsonl` | One result per segment     |

Standard output should be reserved for requested output or machine-readable data. Diagnostics go to stderr.

### **3.2 Persistent transcription**

```
parakeet-cli serve \
  --model ~/.cache/parakeet/parakeet-tdt-0.6b-v3 \
  --source mic \
  --language auto \
  --backend auto \
  --timestamps words \
  --diarization false
```

This is the main mode used by the 4D component.

The process loads the model once and remains alive until explicitly stopped.

### **3.3 Common options**

| Option          | Values / purpose                                           |
| --------------- | ---------------------------------------------------------- |
| `--model`       | Local model directory                                      |
| `--model-id`    | Hugging Face model identifier                              |
| `--model-type`  | `auto`, `ctc`, `tdt`, `tdt-ctc`, etc.                      |
| `--input`       | Audio file                                                 |
| `--source`      | `mic`, `stdin`, `file`                                     |
| `--language`    | `auto`, `en`, `ja`, `fr`, etc.                             |
| `--backend`     | `auto`, `cpu`, `coreml`, `webgpu`, etc., where implemented |
| `--threads`     | CPU thread count                                           |
| `--timestamps`  | `none`, `sentences`, `words`                               |
| `--diarization` | Enable speaker identification where supported              |
| `--format`      | `text`, `json`, `jsonl`, `srt`, `vtt`                      |
| `--output`      | Output file                                                |
| `--device`      | Audio input device                                         |
| `--cache-dir`   | Model cache                                                |
| `--offline`     | Disable network access                                     |
| `--overwrite`   | Permit output replacement                                  |
| `--verbose`     | Diagnostics                                                |

Do not expose every engine-specific setting as a universal option. For example, chunk duration and left-context configuration are relevant to some streaming architectures but not ordinary CTC inference.

Use capability-aware validation.

### **3.4 Model management**

Model files should not be bundled inside the component ZIP.

The CLI should support:

```
parakeet-cli models list
parakeet-cli models available
parakeet-cli models download \
  --id nvidia/parakeet-tdt-0.6b-v3

parakeet-cli models info \
  --model ~/.cache/parakeet/parakeet-tdt-0.6b-v3

parakeet-cli models validate \
  --model ~/.cache/parakeet/parakeet-tdt-0.6b-v3
```

Requirements:

- Hugging Face model repository support.
- Download into a predictable cache hierarchy.
- Download resumption where feasible.
- Verify downloaded artifacts.
- Record model ID, revision and file manifest.
- Support locally installed model directories.
- Never download automatically during transcription unless explicitly requested.

I would make the cache location configurable, with a default under the user's application data directory.

## **4. JSONL protocol**

This should follow the Transcribepsy2 protocol conventions.

The important point is that the protocol describes transcription events, not the internal behavior of a particular Parakeet architecture.

### **Event envelope**

```
{
  "protocol": 1,
  "kind": "final",
  "seq": 12,
  "session": "session-uuid",
  "id": "segment-001",
  "t0": 1250,
  "t1": 4380,
  "text": "This is an example transcription.",
  "language": "en",
  "speaker": null,
  "isFinal": true
}
```

Audio timestamps are session-relative milliseconds.

### **Event types**

| Event     | Purpose                               |
| --------- | ------------------------------------- |
| `ready`   | Model loaded and session initialized  |
| `status`  | Session lifecycle                     |
| `speech`  | Speech onset/offset, where available  |
| `partial` | Replaceable transcription hypothesis  |
| `final`   | Committed transcription               |
| `speaker` | Speaker information                   |
| `stats`   | Performance and processing statistics |
| `warning` | Nonfatal issue                        |
| `error`   | Structured failure                    |
| `stopped` | Session termination                   |

Additional events can include model-loading progress for the CLI's standalone mode.

### **Important semantic distinction**

Not every model supports genuine streaming.

The protocol must distinguish:

1. Native streaming: incremental inference using model state.
2. Buffered streaming: audio chunks processed with retained context.
3. Utterance-based transcription: speech segments decoded after detection.
4. Offline transcription: a complete audio file decoded as one job.

Never manufacture partial results for a model that only supports offline transcription.

Likewise, word timestamps should only be emitted when the model/engine provides them. The engine's sentence-level or token-level timing should be preserved accurately.

The protocol should retain the original Transcribepsy2 rules: strictly increasing sequence numbers, LF-delimited UTF-8, stdout exclusively for protocol frames, stderr for diagnostics, and graceful flushing before `stopped`.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



### **Session control through stdin**

```
{"cmd":"pause"}
{"cmd":"resume"}
{"cmd":"flush"}
{"cmd":"get_stats"}
{"cmd":"stop"}
```

For microphone mode, stdin is the control channel.

For raw PCM mode, use a separate explicitly framed input mode. Do not mix arbitrary binary audio and JSON commands on the same unframed stream.

## **5. 4D component API**

The 4D interface should remain small and familiar.

```
var $transcriber : cs.Parakeet.Transcriber

$transcriber:=cs.Parakeet.Transcriber.new("macOS-universal")
```

### **Starting a session**

```
var $events : Object
var $options : Object

$events:=New object

$events.onReady:=Formula(On_parakeet_ready($1))
$events.onPartial:=Formula(On_parakeet_partial($1))
$events.onFinal:=Formula(On_parakeet_final($1))
$events.onStatus:=Formula(On_parakeet_status($1))
$events.onError:=Formula(On_parakeet_error($1))

$options:=New object

$options.model:="/Models/parakeet-tdt-0.6b-v3"
$options.source:="mic"
$options.language:="auto"
$options.timestamps:="words"
$options.backend:="auto"

$transcriber.start($options;$events)
```

### **Required public methods**

| Method                          | Purpose                      |
| ------------------------------- | ---------------------------- |
| `new(target)`                   | Initialize and resolve CLI   |
| `start(options; events)`        | Start persistent session     |
| `stop()`                        | Graceful stop                |
| `terminate()`                   | Immediate termination        |
| `pause()`                       | Pause acquisition            |
| `resume()`                      | Resume acquisition           |
| `flush()`                       | Finalize pending audio       |
| `transcribeFile(path; options)` | One-shot transcription       |
| `devices()`                     | Enumerate audio devices      |
| `backends()`                    | Available inference backends |
| `models()`                      | Installed model information  |
| `check(options)`                | Validate configuration       |
| `version()`                     | CLI and protocol versions    |
| `isRunning()`                   | Session state                |
| `getStatus()`                   | Current status               |
| `getStats()`                    | Runtime statistics           |
| `getTranscript()`               | Accumulated final transcript |
| `clearTranscript()`             | Clear accumulated transcript |

For one-shot transcription, return a structured object containing text, language, duration, segments, timestamps and optional speaker information.

For session transcription, partial results replace previous partials, while final results are committed exactly once.

## **6. Additional 4D functionality**

I would add a few conveniences beyond the original Transcribepsy2 surface.

**Transcription results**

A normalized result object:

```
{
  "text": "Hello world.",
  "language": "en",
  "durationMs": 2500,
  "segments": [
    {
      "start": 0,
      "end": 1200,
      "text": "Hello world.",
      "speaker": null,
      "tokens": []
    }
  ]
}
```

**Speaker diarization**

When supported, normalize speaker IDs across all compatible models:

- `speakerId`
- `start`
- `end`
- `text`

Do not confuse diarization with simple speaker labeling. Some models can distinguish overlapping speech, whereas others cannot.

**Statistics**

Expose:

- Model loading time.
- Audio duration.
- Processing duration.
- Real-time factor (RTF).
- Process memory usage where available.
- Inference backend.
- Queue depth.
- Dropped audio samples.

These are useful for benchmarking models directly from 4D.

## **7. Native architecture**

**4D Application**

Business logic · UI · transcript handling

4D.SystemWorker · stdin/stdout

**Parakeet.4dbase**

cs.Parakeet.Transcriber · event relay · lifecycle

Versioned JSONL protocol

**parakeet-cli (Rust)**

Audio input

Microphone / file / stdin

Audio pipeline

Decode / resample / normalize

Model registry

Architecture / capabilities

Inference engine

parakeet-rs

**Transcript event generator**

**ONNX Runtime / supported execution backend**

### **Technology choices**

| Layer              | Choice                                |
| ------------------ | ------------------------------------- |
| Language           | Rust                                  |
| ASR                | `parakeet-rs`                         |
| Model inference    | ONNX Runtime                          |
| Audio capture      | miniaudio or validated native capture |
| Audio decoding     | Symphonia, subject to format testing  |
| IPC                | JSONL                                 |
| Process management | 4D.SystemWorker                       |
| Packaging          | Bundled native executable             |

One important implementation detail: `parakeet-rs` has evolved beyond its earlier ONNX-only description. Its current README also describes a pure-Rust Burn backend. I would initially use its ONNX Runtime implementation as the baseline and investigate Burn separately rather than introducing two inference backends into the first release.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



## **8. Repository structure**

```
4d-parakeet/
│
├── template.json
├── package.json
├── release-policy.json
│
├── cli/
│   ├── Cargo.toml
│   ├── Cargo.lock
│   └── src/
│       ├── main.rs
│       ├── arguments.rs
│       ├── commands/
│       │   ├── transcribe.rs
│       │   ├── serve.rs
│       │   ├── models.rs
│       │   ├── devices.rs
│       │   └── doctor.rs
│       ├── engine/
│       │   ├── registry.rs
│       │   ├── capabilities.rs
│       │   ├── offline.rs
│       │   ├── streaming.rs
│       │   └── diarization.rs
│       ├── audio/
│       │   ├── capture.rs
│       │   ├── decoder.rs
│       │   └── resampler.rs
│       ├── protocol/
│       │   ├── events.rs
│       │   ├── control.rs
│       │   └── writer.rs
│       └── model/
│           ├── manifest.rs
│           ├── download.rs
│           └── validation.rs
│
├── component/
│   └── parakeet/
│       └── Project/
│           ├── Sources/Classes/
│           │   ├── Transcriber.4dm
│           │   ├── _CLI.4dm
│           │   └── _Process.4dm
│           ├── Sources/Methods/
│           │   ├── _ParakeetRelay.4dm
│           │   └── _ParakeetWorker.4dm
│           ├── Documentation/
│           └── Resources/
│               ├── bin/macOS/parakeet-cli
│               ├── bin/Windows/parakeet-cli.exe
│               └── licenses/
│
├── tests/
│   ├── cli/
│   ├── protocol/
│   ├── models/
│   └── host/
│
├── docs/
│   ├── architecture.md
│   ├── cli.md
│   ├── protocol.md
│   ├── models.md
│   └── performance.md
│
└── scripts/
```

Use the existing 4D component template and its release conventions rather than inventing a new packaging system.

## **9. Critical implementation decisions**

These are the points I would settle before handing the specification to a developer.

1. **Pin&#x20;**`parakeet-rs`**.** Use an immutable Git revision and lock all Rust dependencies. Do not build against floating `master`.
2. **Model compatibility registry.** Maintain an explicit list of tested model repositories, revisions, architectures and capabilities. Reject unsupported combinations.
3. **Japanese support.** Include the Japanese-specific model in the compatibility investigation. Do not assume all TDT models support Japanese simply because they are multilingual.
4. **Streaming semantics.** Preserve native streaming state where available. Do not simulate native streaming by repeatedly transcribing the entire recording.
5. **Microphone permissions.** Test actual microphone acquisition when the executable is launched from 4D, especially macOS TCC permissions.
6. **Audio input.** Implement file transcription first, then microphone capture, then host-provided PCM input.
7. **Memory and model lifecycle.** Load each model once per process/session. Avoid repeated initialization for every utterance.
8. **Backend selection.** Explicit unavailable backends must fail. Automatic selection may fall back, but must report the effective backend.
9. **Graceful shutdown.** Flush pending audio, drain inference, commit final results and then emit `stopped`.
10. **No mandatory model download.** The component must work with an already-installed local model, including in offline environments.

## **10. Recommended implementation order**

| Phase | Deliverable                                            |
| ----- | ------------------------------------------------------ |
| 1     | Rust CLI, model loading and one-shot WAV transcription |
| 2     | Model registry, validation and model management        |
| 3     | JSONL protocol and persistent `serve`                  |
| 4     | Microphone capture and streaming                       |
| 5     | 4D component and SystemWorker integration              |
| 6     | Word timestamps, speaker support and SRT/VTT           |
| 7     | macOS Universal and Windows x64 packaging              |
| 8     | Performance, reliability and compatibility testing     |

## **11. My recommendation**

I would deliberately keep the first release focused on three primary use cases:

- **Offline transcription:** accurate transcription of existing audio files.
- **Live transcription:** continuous microphone transcription with incremental results.
- **Speaker-aware transcription:** diarization where supported by the selected model.

The particularly interesting feature is the ability to use the same component with different Parakeet architectures without changing the application-facing API.

One 4D component, one CLI, one protocol, multiple inference strategies.

**Reference implementations and specifications:**

- [Transcribepsy2 DESIGN.md](https://github.com/miyako/Transcribepsy2/blob/main/DESIGN.md?utm_source=chatgpt.com) — component architecture and protocol conventions.
- [parakeet-rs](https://github.com/altunenes/parakeet-rs?utm_source=chatgpt.com) — inference engine and supported architectures.
- [NVIDIA Parakeet ASR collection](https://huggingface.co/collections/nvidia/parakeet-asr?utm_source=chatgpt.com) — official model family.
- [4D component template](https://github.com/miyako/4d-component-template?utm_source=chatgpt.com) — packaging and release conventions.

The next useful step would be to turn this sketch into a full developer implementation specification, including exact CLI argument contracts, JSONL schemas, model compatibility matrix, Rust implementation requirements and 4D class method contracts.&#x20;