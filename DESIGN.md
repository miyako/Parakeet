# **Parakeet — Developer Implementation Specification**

Implementation baseline

Rust

4D component

Protocol v1

## **1. Product definition**

| Property           | Specification             |
| ------------------ | ------------------------- |
| Repository         | `parakeet`                |
| Component          | `Parakeet.4dbase`         |
| Namespace          | `Parakeet`                |
| Public class       | `cs.Parakeet.Transcriber` |
| Executable         | `parakeet-cli`            |
| Implementation     | Rust                      |
| ASR library        | `parakeet-rs`             |
| IPC                | Versioned NDJSON          |
| Process management | `4D.SystemWorker`         |
| macOS              | Universal arm64 + x86_64  |
| Windows            | x64                       |

The CLI is an independently usable application. The 4D component is a thin integration layer.

The public interface must remain independent of the underlying model architecture.

## **2. Architecture**

```

4D Application
  |
  +-- cs.Parakeet.Transcriber
        |
        +-- Session Worker
              |
              +-- 4D.SystemWorker
                    |
                    +-- stdin: JSON control
                    +-- stdout: NDJSON events
                    +-- stderr: diagnostics
                    |
                    +-- parakeet-cli
                          |
                          +-- Audio capture
                          +-- Audio decoding
                          +-- Resampling / normalization
                          +-- Audio segmentation
                          +-- Model registry
                          +-- parakeet-rs adapters
                          +-- Inference worker
                          +-- Event generator

```

Mandatory architectural rules:

- One CLI process per active transcription session.
- One loaded model per CLI process.
- One SystemWorker per session.
- No HTTP or TCP.
- No shell wrappers.
- No executable lookup through PATH.
- No polling of transcript files.
- No model reloading for each utterance.
- stdout is exclusively machine-readable.
- stderr is exclusively diagnostic.

These preserve the important architectural decisions in TranscribePsy2.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



## **3. CLI contract**

### **Commands**

```
parakeet-cli --version
parakeet-cli --help

parakeet-cli devices
parakeet-cli permission
parakeet-cli permission --request
parakeet-cli backends

parakeet-cli models list
parakeet-cli models info --model PATH
parakeet-cli models validate --model PATH
parakeet-cli models download --id REPOSITORY

parakeet-cli check --model PATH

parakeet-cli transcribe \
  --model PATH \
  --input AUDIO.wav

parakeet-cli serve --model PATH

parakeet-cli doctor
```

### **Exact option contract**

| Argument                | Type    | Default                |
| ----------------------- | ------- | ---------------------- |
| `--model`               | Path    | Required               |
| `--model-id`            | String  | None                   |
| `--model-type`          | Enum    | `auto`                 |
| `--source`              | Enum    | `mic`                  |
| `--input`               | Path    | Required for file mode |
| `--language`            | String  | `auto`                 |
| `--backend`             | Enum    | `auto`                 |
| `--device`              | String  | `default`              |
| `--threads`             | Integer | `0`                    |
| `--timestamps`          | Enum    | `none`                 |
| `--diarization`         | Enum    | `off`                  |
| `--strategy`            | Enum    | `auto`                 |
| `--chunk-ms`            | Integer | Model default          |
| `--vad`                 | Enum    | `auto`                 |
| `--vad-threshold-db`    | Float   | `-45`                  |
| `--vad-margin-db`       | Float   | `10`                   |
| `--vad-hangover-ms`     | Integer | `600`                  |
| `--pre-roll-ms`         | Integer | `300`                  |
| `--min-utterance-ms`    | Integer | `200`                  |
| `--max-utterance-ms`    | Integer | `20000`                |
| `--partial-interval-ms` | Integer | `0`                    |
| `--max-queue-ms`        | Integer | `5000`                 |
| `--stats-interval-ms`   | Integer | `0`                    |
| `--format`              | Enum    | `json`                 |
| `--output`              | Path    | stdout                 |
| `--cache-dir`           | Path    | Platform default       |
| `--offline`             | Flag    | false                  |
| `--overwrite`           | Flag    | false                  |
| `--log-level`           | Enum    | `warn`                 |

Allowed enums:

```
model-type:
  auto, ctc, tdt, eou, nemotron,
  unified, multitalker, cohere, sortformer

backend:
  auto, cpu, webgpu, cuda, tensorrt,
  directml, vulkan, burn, burn-wgpu, burn-metal

timestamps:
  none, sentences, words

diarization:
  off, sortformer, multitalker

strategy:
  auto, native-stream, vad-utterance, offline-chunked

source:
  mic, stdin

format:
  text, json, jsonl, srt, vtt
```

An option is accepted only if the selected model adapter implements it. Unsupported combinations must fail validation, not silently degrade.

### **Exit codes**

| Code | Meaning                       |
| ---- | ----------------------------- |
| 0    | Success                       |
| 2    | Invalid arguments             |
| 3    | Model error                   |
| 4    | Audio/device/permission error |
| 5    | Inference/protocol error      |
| 6    | Download/network error        |
| 7    | Output error                  |
| 130  | Interrupted                   |

### **One-shot example**

```
parakeet-cli transcribe \
  --model ./Models/parakeet-tdt-0.6b-v3 \
  --input meeting.wav \
  --language auto \
  --timestamps words \
  --format json \
  --output transcript.json
```

### **Persistent example**

```
parakeet-cli serve \
  --model ./Models/parakeet-tdt-0.6b-v3 \
  --source mic \
  --language auto \
  --backend auto \
  --strategy auto \
  --timestamps words
```

## **4. Model compatibility matrix**

This is an important distinction: the NVIDIA collection and the set of models supported by `parakeet-rs` are not identical.

| Model                     | Engine adapter | Mode              | Language             | Status                        |
| ------------------------- | -------------- | ----------------- | -------------------- | ----------------------------- |
| Parakeet CTC 0.6B         | CTC            | Offline           | English              | Conditional                   |
| Parakeet TDT 0.6B v3      | TDT            | Offline           | 25 languages         | Conditional                   |
| Parakeet Ultra            | TDT            | Offline           | TDT languages        | Conditional                   |
| Orukeet INT8              | TDT            | Offline           | TDT languages        | Conditional                   |
| Parakeet EOU 120M         | EOU            | Streaming         | English              | Conditional                   |
| Nemotron English          | Nemotron       | Streaming         | English              | Conditional                   |
| Nemotron Multilingual 3.5 | Nemotron       | Streaming         | Multiple locales     | Conditional                   |
| Unified                   | Unified        | Offline/streaming | English              | Experimental                  |
| Multitalker               | Multitalker    | Streaming         | Checkpoint-dependent | Experimental                  |
| Sortformer v3             | Diarization    | Offline/streaming | Speaker segmentation | Conditional                   |
| Cohere Transcribe         | Cohere         | Offline           | 14 languages         | Optional extension            |
| Parakeet TDT-CTC 0.6B JA  | Unknown        | Offline           | Japanese             | Not supported until validated |

The Japanese checkpoint deserves particular attention. Its NVIDIA model card establishes its Japanese ASR capability, but does not establish compatibility with the Rust loader.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://huggingface.co\&sz=32)

Hugging Face+1



### **Compatibility registry**

Every supported model must have a registry entry containing:

```
{
  "id": "nvidia/parakeet-tdt-0.6b-v3",
  "family": "parakeet-tdt",
  "engineAdapter": "tdt",
  "mode": ["offline"],
  "languages": ["auto"],
  "timestamps": ["none", "sentences", "words"],
  "speakers": false,
  "status": "supported",
  "requiredFiles": [
    "encoder-model.onnx",
    "encoder-model.onnx.data",
    "decoder_joint-model.onnx",
    "vocab.txt"
  ]
}
```

The production registry must contain the actual complete language allowlist, immutable model revision, license and file manifest.

## **5. JSONL protocol**

All events use the same envelope:

```
{
  "protocol": 1,
  "kind": "final",
  "seq": 5,
  "session": "session-uuid",
  "timestamp": "2026-12-19T13:00:00+09:00"
}
```

Required properties:

- UTF-8.
- One JSON object per line.
- LF terminator.
- Strictly increasing `seq`.
- Session UUID.
- Flush every event.
- No diagnostic text on stdout.

### **Event types**

| Event     | Required fields beyond envelope                                    |
| --------- | ------------------------------------------------------------------ |
| `ready`   | version, model, modelType, language, backend, source, capabilities |
| `status`  | state                                                              |
| `speech`  | state, id, t0                                                      |
| `partial` | id, t0, t1, text, language, isFinal                                |
| `final`   | id, t0, t1, text, language, isFinal                                |
| `speaker` | speakerId, t0, t1                                                  |
| `stats`   | audioSeconds, processedSeconds, rtf                                |
| `warning` | code, message                                                      |
| `error`   | code, message, fatal                                               |
| `stopped` | reason, audioSeconds, wallSeconds                                  |

### **Canonical final event**

```
{
  "protocol": 1,
  "kind": "final",
  "seq": 5,
  "session": "session-uuid",
  "timestamp": "2026-12-19T13:00:00+09:00",
  "id": "utt-000001",
  "t0": 1200,
  "t1": 3600,
  "text": "We need to review the release.",
  "language": "en",
  "isFinal": true,
  "durationMs": 2400,
  "speakerId": null,
  "tokens": []
}
```

All transcript times are integer milliseconds relative to the original audio session.

### **Partial semantics**

- A new partial with the same ID replaces the previous partial.
- A final commits the utterance.
- A final may arrive without a preceding partial.
- A final must never be emitted twice.
- Partial strings must never be appended to the final transcript.

### **Control commands**

```
{"cmd":"pause"}
{"cmd":"resume"}
{"cmd":"flush"}
{"cmd":"get_stats"}
{"cmd":"stop"}
```

`stop` must flush the model tail, drain pending inference, emit remaining finals, emit `stopped`, and exit.

Raw binary PCM must not be multiplexed with these JSON control lines without explicit framing.

## **6. Rust implementation**

### **Recommended source structure**

```
cli/
  src/
    main.rs
    cli.rs
    config.rs
    error.rs

    commands/
      serve.rs
      transcribe.rs
      check.rs
      devices.rs
      permission.rs
      backends.rs
      models.rs

    engine/
      adapter.rs
      registry.rs
      capabilities.rs
      ctc.rs
      tdt.rs
      eou.rs
      nemotron.rs
      unified.rs
      multitalker.rs
      sortformer.rs
      cohere.rs

    audio/
      capture.rs
      decoder.rs
      resample.rs
      ring_buffer.rs
      segmenter.rs

    protocol/
      event.rs
      command.rs
      writer.rs
      reader.rs

    model/
      manifest.rs
      inspect.rs
      download.rs
      cache.rs

    platform/
      macos.rs
      windows.rs
```

### **Dependencies**

| Dependency             | Responsibility              |
| ---------------------- | --------------------------- |
| `parakeet-rs`          | ASR                         |
| `clap`                 | CLI                         |
| `serde` / `serde_json` | Serialization               |
| `thiserror`            | Error handling              |
| `tracing`              | Diagnostics                 |
| `uuid`                 | Session identity            |
| `time` or `chrono`     | Timestamps                  |
| `hound`                | WAV                         |
| `symphonia`            | Optional additional formats |
| `rubato`               | Resampling                  |
| `crossbeam-channel`    | Bounded channels            |
| `directories`          | Cache paths                 |
| `hf-hub`               | Model acquisition           |

Use exact dependency versions and commit `Cargo.lock`.

### **Engine abstraction**

The CLI must isolate model-specific APIs behind an internal interface:

```
pub trait AsrEngine: Send {
    fn capabilities(&self) -> EngineCapabilities;

    fn transcribe_file(
        &mut self,
        audio: AudioBuffer,
        options: DecodeOptions
    ) -> Result<Transcript, EngineError>;

    fn push_audio(
        &mut self,
        audio: &[f32],
        end_of_stream: bool
    ) -> Result<Vec<EngineUpdate>, EngineError>;

    fn flush(&mut self)
        -> Result<Vec<EngineUpdate>, EngineError>;
}
```

This is the product's abstraction, not a claim that every upstream adapter supports every method.

### **Audio pipeline**

Canonical inference audio:

- 16 kHz.
- Mono.
- Float32.
- Finite normalized samples.

Pipeline:

1. Capture.
2. Channel mixing.
3. Resampling.
4. Bounded ring buffer.
5. Segmentation or native streaming.
6. Inference.
7. Event serialization.

Never execute inference inside an audio capture callback.

Do not silently discard samples when queues overflow.

## **7. 4D class contract**

Public class:

`cs.Parakeet.Transcriber`

Construction:

```
var $transcriber : cs.Parakeet.Transcriber

$transcriber:=cs.Parakeet.Transcriber.new("macOS-universal")
```

### **Methods**

| Method                          | Contract                     |
| ------------------------------- | ---------------------------- |
| `new(target)`                   | Resolve bundled CLI          |
| `start(options; events)`        | Start asynchronously         |
| `stop()`                        | Graceful stop                |
| `terminate()`                   | Immediate termination        |
| `pause()`                       | Pause capture                |
| `resume()`                      | Resume capture               |
| `flush()`                       | Finalize pending audio       |
| `devices()`                     | Enumerate input devices      |
| `permission(request)`           | Permission status/request    |
| `backends()`                    | Available backends           |
| `models()`                      | Installed model information  |
| `check(options)`                | Validate configuration       |
| `version()`                     | Version information          |
| `transcribeFile(path; options)` | One-shot transcription       |
| `isRunning()`                   | Running state                |
| `getStatus()`                   | Status snapshot              |
| `getStats()`                    | Statistics                   |
| `getTranscript()`               | Accumulated final transcript |
| `clearTranscript()`             | Clear host-side history      |

### **Event callbacks**

```
var $events : Object

$events:=New object

$events.onReady:=Formula(On_parakeet_ready($1))
$events.onPartial:=Formula(On_parakeet_partial($1))
$events.onFinal:=Formula(On_parakeet_final($1))
$events.onStatus:=Formula(On_parakeet_status($1))
$events.onSpeech:=Formula(On_parakeet_speech($1))
$events.onSpeaker:=Formula(On_parakeet_speaker($1))
$events.onStats:=Formula(On_parakeet_stats($1))
$events.onWarning:=Formula(On_parakeet_warning($1))
$events.onError:=Formula(On_parakeet_error($1))
$events.onStopped:=Formula(On_parakeet_stopped($1))
```

### **Start example**

```
var $options : Object

$options:=New object

$options.model:="/Models/parakeet-tdt-0.6b-v3"
$options.source:="mic"
$options.language:="auto"
$options.backend:="auto"
$options.timestamps:="words"
$options.strategy:="auto"

$transcriber.start($options;$events)
```

`start()` returns immediately with status `starting`.

Only a valid `ready` event transitions the object to `running`.

### **Session state**

Allowed states:

```
idle
starting
running
paused
stopping
stopped
failed
terminated
```

State snapshot:

```
{
  "status": "running",
  "epoch": 1,
  "session": "session-uuid",
  "model": "parakeet-tdt-0.6b-v3",
  "backend": "cpu",
  "source": "mic",
  "error": null,
  "utteranceCount": 0,
  "finished": false
}
```

### **Callback and worker rules**

- Use a dedicated cooperative worker.
- Parse stdout incrementally.
- Drain stderr concurrently.
- Do not block protocol parsing while executing host callbacks.
- Catch callback exceptions.
- Use immutable event snapshots.
- Generation-bind all worker operations.
- Never allow an obsolete worker to stop or mutate a replacement session.

These rules follow the original TranscribePsy2 lifecycle design.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



## **8. Packaging**

| Target          | Requirement            |
| --------------- | ---------------------- |
| macOS arm64     | Native binary          |
| macOS x86_64    | Native binary          |
| macOS Universal | Combined with `lipo`   |
| Windows x64     | MSVC native executable |

Use the established 4D component template for package layout and release conventions.

Do not bundle large model weights.

Keep the following resources:

```
Resources/
  bin/
    macOS/
      parakeet-cli
    Windows/
      parakeet-cli.exe
  licenses/
```

CPU should be the initial conservative baseline. Optional acceleration must be separately compiled and tested.

## **9. Acceptance criteria**

A release is not complete until all of these pass.

**CLI**

- Correct version and help output.
- Valid model inspection.
- Known-good offline transcription.
- Correct JSON output.
- Valid NDJSON events.
- Strict sequence ordering.
- All control commands work.
- Graceful stop flushes pending audio.
- No stdout diagnostics.
- Correct error and exit codes.
- Unicode paths work on both platforms.

**Engine**

- Every advertised model passes a pinned fixture test.
- Language compatibility is verified.
- Timestamp accuracy and monotonicity are tested.
- Backend selection is verified.
- Model reload is not required between utterances.
- Resource release is verified.

**4D**

- Start does not block UI.
- Running state waits for `ready`.
- Partial replacement works.
- Finals are committed exactly once.
- Stop flushes.
- Hard terminate works.
- Duplicate start is rejected.
- Stale workers cannot affect replacement sessions.
- Callback errors do not kill the session.

**Platform**

- macOS Universal works on both architectures.
- Windows x64 works.
- Microphone permission is tested through the actual 4D host.
- Binary signing and release verification are completed.

## **10. Implementation sequence**

1. **Phase 0 — Engine feasibility**

   Pin `parakeet-rs`; verify CTC and TDT loading, model layouts, language coverage and platform builds.
2. **Phase 1 — Offline CLI**

   Implement WAV transcription, model inspection, validation, JSON output and error handling.
3. **Phase 2 — Persistent process**

   Implement `serve`, JSONL events, control commands and graceful shutdown.
4. **Phase 3 — Live audio**

   Implement microphone capture, resampling, streaming/VAD, partials and statistics.
5. **Phase 4 — 4D integration**

   Implement `Transcriber`, SystemWorker, callbacks, transcript accumulation and lifecycle.
6. **Phase 5 — Packaging**

   Build Universal macOS and Windows x64 binaries, integrate the component template and release workflows.
7. **Phase 6 — Advanced models**

   Investigate Japanese TDT-CTC, Sortformer, Multitalker, Unified and optional acceleration.

## **11. Decisions requiring explicit approval**

I recommend the following defaults:

| Decision                   | Recommendation                                               |
| -------------------------- | ------------------------------------------------------------ |
| Engine dependency          | Pin `parakeet-rs` 0.5.0 if verified suitable                 |
| Initial backend            | CPU                                                          |
| Audio input                | Microphone and WAV                                           |
| Additional audio formats   | Later, after validation                                      |
| Japanese hybrid model      | Separate feasibility task                                    |
| Streaming                  | Native when available; otherwise clearly identified VAD mode |
| Model downloads            | CLI only; never implicit                                     |
| Model weights in component | No                                                           |
| Burn backend               | Separate optional build profile                              |
| Windows ARM64              | Excluded from v1                                             |

**One particularly important decision:** I would not make simulated streaming a substitute for native streaming. The component must identify whether a model is genuinely streaming, utterance-based, or offline-only.

## **Reference material**

- [TranscribePsy2 original developer specification](https://github.com/miyako/Transcribepsy2/blob/main/DESIGN.md?utm_source=chatgpt.com)
- [parakeet-rs source](https://github.com/altunenes/parakeet-rs?utm_source=chatgpt.com)
- [NVIDIA Parakeet model collection](https://huggingface.co/collections/nvidia/parakeet-asr?utm_source=chatgpt.com)
- [Japanese TDT-CTC model](https://huggingface.co/nvidia/parakeet-tdt_ctc-0.6b-ja?utm_source=chatgpt.com)
- [4D SystemWorker API](https://developer.4d.com/docs/API/SystemWorkerClass?utm_source=chatgpt.com)
- [4D component template](https://github.com/miyako/4d-component-template?utm_source=chatgpt.com)

**Final architectural recommendation:** keep the 4D interface deliberately small, put model-specific complexity entirely in Rust, and treat the CLI/JSONL boundary as a stable product API. This will make future model additions much easier without requiring changes to existing 4D applications.