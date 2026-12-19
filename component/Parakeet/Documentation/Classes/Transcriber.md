# Transcriber

`cs.Parakeet.Transcriber` turns speech into text. It runs the `parakeet-cli`
executable that ships inside this component's `Resources/bin` folder; no shell,
PATH lookup, download or host-installed plug-in is involved.

```4d
var $transcriber : cs.Parakeet.Transcriber

$transcriber:=cs.Parakeet.Transcriber.new("macOS-universal")
```

`target` selects the bundled executable folder: `"macOS-universal"` on macOS,
`"Windows-x64"` or `"Windows-arm64"` on Windows.

`version()` returns the CLI identity, for example
`{"protocol":1,"version":"0.1.0"}` plus the default model and the linked ONNX
Runtime backend.

Every method returns an Object:

```4d
{"ok": true; "value": …}                      // success
{"ok": false; "error": {"code": …; "message": …; "details": …}}   // failure
```

`error.code` is one of `invalid_option`, `invalid_events`, `invalid_path`,
`invalid_options`, `already_running`, `not_running`, `missing_executable`,
`unsupported_architecture`, `unsupported_platform`, `launch_failed`,
`process_error`, `process_terminated`, `cli_error`, `invalid_protocol`.
An error raised by the CLI itself keeps the CLI code (`model_error`,
`audio_error`, `inference_error`, `invalid_arguments`, …) inside `details`.

## One-shot methods

| Method | Purpose |
| --- | --- |
| `version()` | CLI version and protocol revision |
| `backends()` | Execution providers compiled into this build |
| `devices()` | Audio input devices with `id`, `name`, `isDefault` |
| `permission($request)` | Microphone permission; `$request` asks macOS to prompt |
| `models($cacheDir)` | Supported models, required files and installation state |
| `check($options)` | Validate a model folder and the requested configuration |
| `transcribeFile($path; $options)` | Transcribe one audio file and return its text |

```4d
var $result : Object

$result:=cs.Parakeet.Transcriber.new("macOS-universal")\
  .transcribeFile("/Audio/meeting.wav"; New object("model"; "/Models/parakeet-tdt-0.6b-v3"; "timestamps"; "words"))

If ($result.ok)
  ALERT($result.value.text)
Else
  ALERT($result.error.code+": "+$result.error.message)
End if
```

`transcribeFile` accepts 16-bit PCM or 32-bit float WAV files (WAV only). Use
`serve`/`start` for live audio.

## Streaming methods

`start($options; $events)` returns as soon as the worker process is created; the
state becomes `running` only after the CLI announces a valid `ready` event.

| Method | Purpose |
| --- | --- |
| `start($options; $events)` | Start a session in a dedicated worker process |
| `stop()` | Graceful stop (the CLI flushes pending audio first) |
| `terminate()` | Immediate stop; also works from a fresh instance |
| `pause()` / `resume()` | Pause or resume capture without stopping |
| `flush()` | Finalize the audio buffered so far |
| `isRunning()` | `True` between `starting` and `stopping` |
| `getStatus()` | `status`, `epoch`, `session`, `model`, `backend`, `source`, `error`, `utteranceCount`, `finished` |
| `getStats()` | `audioSeconds`, `processedSeconds`, `rtf` |
| `getTranscript()` | Accumulated final events, oldest first |
| `clearTranscript()` | Drop the host-side history (the CLI keeps running) |

Status values: `idle`, `starting`, `running`, `paused`, `stopping`, `stopped`,
`failed`, `terminated`.

```4d
var $options; $events : Object

$options:=New object
$options.model:="/Models/parakeet-tdt-0.6b-v3"
$options.source:="mic"
$options.language:="auto"
$options.backend:="cpu"
$options.strategy:="auto"

$events:=New object
$events.onReady:=Formula(On_parakeet_ready($1))
$events.onPartial:=Formula(On_parakeet_partial($1))
$events.onFinal:=Formula(On_parakeet_final($1))
$events.onError:=Formula(On_parakeet_error($1))

$transcriber.start($options; $events)
```

Every callback receives one Object: the decoded protocol event, including
`protocol`, `kind`, `seq`, `session` and `timestamp`.

```4d
// On_parakeet_final
var $event : Object

$event:=$1
Case of
  : ($event.kind="final")
    LISTBOX_ADD_ROW($event.text)
  : ($event.kind="error")
    ALERT($event.error.code+": "+$event.error.message)
End case
```

Callbacks are optional; the event names are `onReady`, `onStatus`, `onSpeech`,
`onPartial`, `onFinal`, `onSpeaker`, `onStats`, `onWarning`, `onError` and
`onStopped`. A callback that raises an error is recorded in the session
(`getStatus().error`) and does not stop transcription.

## Options

Both `start` and `transcribeFile` accept the same option names, which map onto
the documented CLI options:

`model`, `modelId`, `modelType`, `source`, `input`, `language`, `backend`,
`device`, `threads`, `timestamps`, `diarization`, `strategy`, `chunkMs`, `vad`,
`vadThresholdDb`, `vadMarginDb`, `vadHangoverMs`, `preRollMs`,
`minUtteranceMs`, `maxUtteranceMs`, `partialIntervalMs`, `maxQueueMs`,
`statsIntervalMs`, `format`, `output`, `cacheDir`, `logLevel`, `offline`,
`overwrite`.

`model` is required for `start`, `check` and `transcribeFile`. Unknown keys are
rejected with `invalid_option` instead of being ignored, and `Null` means "use
the CLI default".

## Worker and lifetime rules

* A session owns one worker process and one `4D.SystemWorker`; `start` never
  blocks the caller.
* Events are parsed line by line; a malformed line fails the session with
  `invalid_protocol` rather than being ignored.
* `terminate()` addresses any live session, so `On Exit` can call it on a fresh
  instance:

```4d
// On Exit
cs.Parakeet.Transcriber.new("macOS-universal").terminate()
```

* Sessions unregister themselves when they finish, so repeated
  `start`/`stop` cycles do not accumulate state.

## Requirements

A model folder is required. Download one once with the bundled CLI:

```sh
"/path/to/Parakeet.4dbase/Resources/bin/macOS/parakeet-cli" models download --id nvidia/parakeet-tdt-0.6b-v3 --variant int8
```

The model is stored in the user cache (`~/Library/Caches/parakeet-cli` on macOS,
`%LOCALAPPDATA%\parakeet-cli` on Windows) unless `cacheDir` is given. macOS
requires the host to be allowed to use the microphone (`permission(True)`).
