# Parakeet

Speech-to-text for 4D. `Parakeet.4dbase` is a 4D component that turns recorded
or live audio into text with NVIDIA Parakeet models, fully offline, on macOS and
Windows. It ships the native engine it needs, so a host project needs no 4D
plug-in, no model server and no network connection at run time.

```4d
var $transcriber : cs.Parakeet.Transcriber
var $result : Object

$transcriber:=cs.Parakeet.Transcriber.new("macOS-arm64")
$result:=$transcriber.transcribeFile("/Audio/meeting.wav"; New object("model"; "/Models/parakeet-tdt-0.6b-v3"))

If ($result.ok)
	ALERT($result.value.text)
End If
```

## What you get

| Item | Detail |
| --- | --- |
| Namespace | `cs.Parakeet` |
| Feature class | `cs.Parakeet.Transcriber` |
| Bundled engine | `parakeet-cli` in `Resources/bin` |
| Models | `nvidia/parakeet-tdt-0.6b-v3` and the other pinned Parakeet ONNX families |
| Audio in | 16-bit PCM or 32-bit float WAV files, or a live microphone |
| Output | Plain text, JSON, SRT or VTT transcripts, word timestamps, speaker labels |
| Platforms | macOS Apple silicon, Windows x64, Windows ARM64 |
| Offline | Yes. Only the one-time model download uses the network |

Transcription runs in a separate process (`4D.SystemWorker`), so long audio does
not block 4D. Streaming sessions additionally run in a dedicated 4D worker, so
your interface keeps repainting while text arrives.

## Install

1. Download `Parakeet.zip` from the repository's releases.
2. Unzip it and copy `Parakeet.4dbase` into your project's `Components/` folder,
   or add this repository in the 4D **Dependency manager**.
3. Restart 4D. `cs.Parakeet.Transcriber` is now available in your code.

Interpreted and compiled hosts are both supported; the bundled executable is
the same for both.

## First run: install a model

Models are not bundled (they are several hundred megabytes). Download one once
with the CLI that ships inside the component:

```sh
"/path/to/Components/Parakeet.4dbase/Contents/Resources/bin/macOS/parakeet-cli" \
  models download --id nvidia/parakeet-tdt-0.6b-v3 --variant int8
```

On Windows use `Resources\bin\Windows\parakeet-cli.exe`. The `int8` variant is
the smallest and fastest; omit `--variant` for the full-precision files.

The model is stored in the user cache:

| Platform | Location |
| --- | --- |
| macOS | `~/Library/Caches/parakeet-cli/models/<repository>` |
| Windows | `%LOCALAPPDATA%\parakeet-cli\models\<repository>` |

Copy that folder anywhere and pass its path as the `model` option if you prefer
to keep models with your data. Check the installation from 4D:

```4d
var $models : Object
$models:=cs.Parakeet.Transcriber.new($target).models("")
```

Each entry reports `id`, `files`, `installed` and the required file names.

## Transcribe a file

```4d
var $transcriber : cs.Parakeet.Transcriber
var $result : Object

$transcriber:=cs.Parakeet.Transcriber.new($target)
$result:=$transcriber.transcribeFile("/Audio/interview.wav"; New object(\
	"model"; "/Models/parakeet-tdt-0.6b-v3"; \
	"timestamps"; "words"; \
	"format"; "srt"; \
	"output"; "/Audio/interview.srt"))
```

* `$target` is `"macOS-arm64"` on macOS, `"Windows-x64"` or
  `"Windows-arm64"` on Windows.
* `transcribeFile` returns `{"ok": true; "value": …}` on success and
  `{"ok": false; "error": {"code": …; "message": …; "details"; …}}` on failure.
* `value.text` is always available; word and segment details are added when you
  ask for timestamps or diarization.
* `format` and `output` also write the transcript to a file.

## Live transcription

```4d
var $options; $events : Object

$options:=New object
$options.model:="/Models/parakeet-tdt-0.6b-v3"
$options.source:="mic"
$options.strategy:="auto"
$options.partialIntervalMs:=300

$events:=New object
$events.onReady:=Formula(On_parakeet_ready($1))
$events.onPartial:=Formula(On_parakeet_partial($1))
$events.onFinal:=Formula(On_parakeet_final($1))
$events.onError:=Formula(On_parakeet_error($1))

$transcriber.start($options; $events)
```

`start` returns immediately. The session moves through `starting` → `running` →
`stopped`; `getStatus()`, `getStats()` and `getTranscript()` return snapshots,
and `pause()`, `resume()`, `flush()`, `stop()` and `terminate()` control it.
Callbacks run in the session's worker process, so use `CALL WORKER` from them if
they need to touch the user interface.

Every session ends by itself when the CLI exits. A host's `On Exit` method
should stop anything still running:

```4d
cs.Parakeet.Transcriber.new($target).terminate()
```

That call addresses live sessions from any instance, including a freshly
created one, so no handle has to be stored.

## API

| Method | Purpose |
| --- | --- |
| `new($target)` | Select the bundled executable |
| `transcribeFile($path; $options)` | Transcribe one WAV file synchronously |
| `start($options; $events)` | Start streaming in a worker process |
| `stop()`, `terminate()` | Graceful stop, immediate stop |
| `pause()`, `resume()`, `flush()` | Control a running session |
| `isRunning()`, `getStatus()`, `getStats()`, `getTranscript()`, `clearTranscript()` | Inspect a session |
| `version()`, `backends()`, `devices()`, `permission($request)` | Inspect the engine, audio devices and microphone permission |
| `models($cacheDir)`, `check($options)` | List models / validate a model and configuration |

Full option names, callback names, status values and error codes are documented
in [Transcriber.md](component/Parakeet/Documentation/Classes/Transcriber.md)
and in the component's own documentation, which the 4D Explorer shows for the
class.

Options use camelCase keys that map onto the CLI flags: `model`, `modelId`,
`modelType`, `source`, `input`, `language`, `backend`, `device`, `threads`,
`timestamps`, `diarization`, `strategy`, `chunkMs`, `vad`, `vadThresholdDb`,
`vadMarginDb`, `vadHangoverMs`, `preRollMs`, `minUtteranceMs`, `maxUtteranceMs`,
`partialIntervalMs`, `maxQueueMs`, `statsIntervalMs`, `format`, `output`,
`cacheDir`, `logLevel`, `offline`, `overwrite`. Unknown keys are rejected rather
than silently ignored, and `Null` keeps the CLI default.

## Microphone permission (macOS)

The first microphone session needs the host application to be allowed to record
audio. Ask explicitly and surface the answer:

```4d
var $permission : Object
$permission:=cs.Parakeet.Transcriber.new("macOS-arm64").permission(True)
```

If permission is denied, `start()` fails with `capture_error` and the system
settings must be changed before trying again. A deployed macOS application also
needs `NSMicrophoneUsageDescription`.

Windows needs no separate permission step, but a muted or unavailable device
still fails with `capture_error`; `devices()` lists what 4D can see.

## Engine

The bundled engine is a Rust binary built on
[parakeet-rs](https://github.com/altunenes/parakeet-rs) 0.5.0. ONNX Runtime
1.31.1 ships beside it (`libonnxruntime.dylib` on macOS, `onnxruntime.dll` on
Windows) and is loaded from that folder, so nothing has to be installed and no
second window appears. Only the CPU execution provider is compiled into this
release:
`backends()` reports `cpu` and `auto` as available and CoreML, CUDA, TensorRT,
DirectML, WebGPU, Vulkan and Burn as unavailable, which keeps the same binary
reproducible on every host.

The component keeps the generic `/RESOURCES/bin` process adapter (`_CLI`,
`_Process`) separate from the feature class; only `Transcriber` knows about
Parakeet.

## CLI reference

The same executable can be scripted directly. stdout carries one machine-readable
JSON line per command or event; diagnostics go to stderr.

| Command | Exit | stdout |
| --- | --- | --- |
| `parakeet-cli --version` | 0 | `{"protocol":1,"version":"21.0.0"}` plus the default model |
| `parakeet-cli backends` | 0 | available execution providers |
| `parakeet-cli devices` | 0 | audio input devices |
| `parakeet-cli models list [--cache-dir DIR]` | 0 | known models and installed state |
| `parakeet-cli models download --id REPOSITORY [--variant int8]` | 0 | downloaded file list |
| `parakeet-cli transcribe --input FILE.wav --model DIR` | 0 | transcript (`--format json\|text\|srt\|vtt`) |
| `parakeet-cli serve --model DIR [--source mic]` | 0 | streaming events on stdout, controls on stdin |
| `parakeet-cli permission [--request]` | 0 | microphone authorization |

Exit codes: `0` success, `2` invalid option, `3` model error, `4` audio error,
`5` inference error, `6` network error, `7` output error, `130` interrupted.
A `serve` session also accepts `{"cmd":"pause|resume|flush|stop"}` lines on
stdin. `tests/cli-contract.json` pins the exact bytes of the deterministic
commands.

## Build from source

```sh
python3 -m unittest discover -s tests -v
python3 scripts/build_cli.py --target macos-arm64
python3 scripts/test_4d.py --tool4d /path/to/tool4d
python3 scripts/compile_component.py --tool4d /path/to/tool4d
python3 scripts/package_component.py --tag 0.1.0 --unpack-test
```

`scripts/accept_local.py` runs the same pipeline end to end and writes
`build/acceptance.json`. Release publication uses the required workflows:

| Workflow | Purpose |
| --- | --- |
| **CI** | Native builds and tests for every target, resource assembly |
| **Build** | Combined patch/minor/major version bump, assembly, 4D compilation, package acceptance and publication |

Expectations, gates and evidence rules are in [AGENTS.md](AGENTS.md). Release
tags are prefix-free (`0.1.0`, never `v0.1.0`). The released CLI assets are
`parakeet-cli-macos-arm64.zip`, `parakeet-cli-windows-x64.zip` and
`parakeet-cli-windows-arm64.zip`. Each one contains the executable **and** its
ONNX Runtime library; keep them together. The component itself is `Parakeet.zip`.

## Requirements and limits

* 4D 20 LTS or later, macOS 11 or later, Windows 10 or later.
* A model folder: the engine never downloads a model implicitly.
* `transcribeFile` reads WAV only (16-bit PCM or 32-bit float); convert other
  formats first.
* A streaming session keeps one worker process alive until it stops; call
  `terminate()` from `On Exit`.
* Windows ARM64 has a native CLI build, but the verified 4D matrix for this
  component is macOS and Windows x64.

## License

The component and CLI are MIT licensed. Third-party notices for the Rust
runtime, ONNX Runtime and the Parakeet models are in
`component/Parakeet/Resources/licenses/`; the models themselves are distributed
by their upstream repositories under their own terms.

## Releases and maintenance

Component releases are produced by the required workflows described in
[AGENTS.md](AGENTS.md) and validated by `workflow-contract.json` plus
`scripts/workflow_contract.py`. Install the pinned validator dependency once:

```sh
python3 -m pip install -r tooling/requirements-workflow.txt
python3 scripts/workflow_contract.py --root .
```

Version tags are **prefix-free** SemVer such as `0.1.0`, never `v0.1.0`, and the
dashed `.acceptance.json` beside every ZIP binds the asset to its build evidence.
Consumers pin a released version in the host's `Project/Sources/dependencies.json`:

```json
{
	"version": 2100,
	"dependencies": {
		"Parakeet": {"github": "miyako/Parakeet", "tag": "0.1.0"}
	}
}
```

Component SemVer is deliberately distinct from the official
[Follow 4D version](https://blog.4d.com/follow-4d-version-a-smarter-way-to-manage-your-dependencies/)
scheme, whose host-aligned tags are LTS `x.y.p` (for example `20.2.3`) and R
releases such as `20R3.2`. An ordinary component version does not imply
Follow4D compatibility, and this pipeline does not produce R-release tags.

Signing is policy-driven: `release-policy.json` lists the versions that require
Apple notarization and central Windows Authenticode signing (`["*"]` for all).
The credentials themselves are repository secrets that the repository owner
registers once; see the
[user-owned credential setup and reuse](#user-owned-credential-setup-and-reuse)
handoff and `scripts/set-release-secrets.sh`. A missing secret blocks the signed
paths and is never replaced by an unsigned publication.

### User-owned credential setup and reuse

Six Apple secret names (`APPLE_DEVELOPER_ID_CERTIFICATE`,
`APPLE_DEVELOPER_ID_CERTIFICATE_PASSWORD`, `KEYCHAIN_PASSWORD`,
`NOTARYTOOL_APPLE_ID`, `NOTARYTOOL_TEAM_ID`, `NOTARYTOOL_PASSWORD`) plus
`CODESIGN_APPLE_ID` live in Actions secrets. Windows signing is handled by the
central `miyako/4d-windows-signing` reusable workflow, so this repository stores
no Windows certificate. Local unsigned tool4d acceptance needs none of them.


## Component package layout and releases

The authoritative component version is stored in the root `Info.plist` and is
synchronized with `package.json`, `template.json`, CLI metadata, documentation
and host contracts. Release archives contain `<repository>.4dbase/Contents/`
with `Contents/Info.plist` and the component resources under `Contents/`.

For tool4d 20.8 host acceptance only, `scripts/test_4d.py` stages a temporary
exact-byte runtime view with the archived `.4DZ`, `Resources`, and `Libraries`
adjacent to one another. This view is test-only and is never substituted for the
strict `Contents/`-based release ZIP.

Run **Build** on `main` with the optional semantic `mode` input (patch is the
default). One dispatch bumps and synchronizes the plist and other version
surfaces, commits the prepared source, validates that exact commit, and uses
the bumped version as the prefix-free tag. The former standalone version-bump
workflow is no longer used. Existing tags, releases and signing policy entries
are not rewritten.
