//! Hand written argument parser.
//!
//! The parser is deliberately explicit: every option is declared once with its
//! arity, then each command declares the subset it accepts. Unknown options are
//! rejected by name so a caller (the 4D component, a shell script) can see the
//! mistake instead of receiving a generic usage error. No shell is ever
//! involved, so no argument needs shell escaping.

use crate::error::{CliError, Result};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Version,
    Help,
    Devices,
    Permission,
    Backends,
    ModelsList,
    ModelsInfo,
    ModelsValidate,
    ModelsDownload,
    Check,
    Transcribe,
    Serve,
    Doctor,
}

impl Command {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Version => "version",
            Self::Help => "help",
            Self::Devices => "devices",
            Self::Permission => "permission",
            Self::Backends => "backends",
            Self::ModelsList => "models list",
            Self::ModelsInfo => "models info",
            Self::ModelsValidate => "models validate",
            Self::ModelsDownload => "models download",
            Self::Check => "check",
            Self::Transcribe => "transcribe",
            Self::Serve => "serve",
            Self::Doctor => "doctor",
        }
    }
}

/// `(option, takes_value)` for every option the CLI knows.
const OPTIONS: &[(&str, bool)] = &[
    ("model", true),
    ("model-id", true),
    ("model-type", true),
    ("source", true),
    ("input", true),
    ("language", true),
    ("backend", true),
    ("device", true),
    ("threads", true),
    ("timestamps", true),
    ("diarization", true),
    ("strategy", true),
    ("chunk-ms", true),
    ("vad", true),
    ("vad-threshold-db", true),
    ("vad-margin-db", true),
    ("vad-hangover-ms", true),
    ("pre-roll-ms", true),
    ("min-utterance-ms", true),
    ("max-utterance-ms", true),
    ("partial-interval-ms", true),
    ("max-queue-ms", true),
    ("stats-interval-ms", true),
    ("format", true),
    ("output", true),
    ("cache-dir", true),
    ("variant", true),
    ("endpoint", true),
    ("offline", false),
    ("overwrite", false),
    ("request", false),
    ("load", false),
    ("log-level", true),
];

/// Options shared by the transcription commands.
const AUDIO_OPTIONS: &[&str] = &[
    "model",
    "model-id",
    "model-type",
    "source",
    "input",
    "language",
    "backend",
    "device",
    "threads",
    "timestamps",
    "diarization",
    "strategy",
    "chunk-ms",
    "vad",
    "vad-threshold-db",
    "vad-margin-db",
    "vad-hangover-ms",
    "pre-roll-ms",
    "min-utterance-ms",
    "max-utterance-ms",
    "partial-interval-ms",
    "max-queue-ms",
    "stats-interval-ms",
    "cache-dir",
    "log-level",
];

const TRANSCRIBE_OPTIONS: &[&str] = &[
    "model",
    "model-id",
    "model-type",
    "input",
    "language",
    "backend",
    "device",
    "threads",
    "timestamps",
    "strategy",
    "chunk-ms",
    "vad",
    "vad-threshold-db",
    "vad-margin-db",
    "vad-hangover-ms",
    "pre-roll-ms",
    "min-utterance-ms",
    "max-utterance-ms",
    "format",
    "output",
    "cache-dir",
    "offline",
    "overwrite",
    "log-level",
];

const MODELS_DOWNLOAD_OPTIONS: &[&str] = &["id", "variant", "cache-dir", "endpoint", "offline", "overwrite", "log-level"];
const MODELS_LOCAL_OPTIONS: &[&str] = &["model", "model-type", "cache-dir", "log-level"];
const DOCTOR_OPTIONS: &[&str] = &["cache-dir", "model", "log-level"];
const PERMISSION_OPTIONS: &[&str] = &["request", "log-level"];
const CHECK_OPTIONS: &[&str] = &[
    "model",
    "model-id",
    "model-type",
    "backend",
    "device",
    "threads",
    "timestamps",
    "language",
    "diarization",
    "strategy",
    "cache-dir",
    "load",
    "log-level",
];

fn allowed(command: Command) -> &'static [&'static str] {
    match command {
        Command::Version | Command::Help | Command::Backends | Command::Devices => &[],
        Command::Permission => PERMISSION_OPTIONS,
        Command::ModelsList => &["cache-dir", "log-level"],
        Command::ModelsInfo | Command::ModelsValidate => MODELS_LOCAL_OPTIONS,
        Command::ModelsDownload => MODELS_DOWNLOAD_OPTIONS,
        Command::Check => CHECK_OPTIONS,
        Command::Transcribe => TRANSCRIBE_OPTIONS,
        Command::Serve => AUDIO_OPTIONS,
        Command::Doctor => DOCTOR_OPTIONS,
    }
}

fn takes_value(name: &str) -> Option<bool> {
    OPTIONS
        .iter()
        .find(|(option, _)| *option == name)
        .map(|(_, takes)| *takes)
}

#[derive(Debug, Clone)]
pub struct ParsedArgs {
    pub command: Command,
    pub values: BTreeMap<String, String>,
    pub flags: BTreeSet<String>,
}

impl ParsedArgs {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.contains(name)
    }
}

fn command_from(tokens: &[String]) -> Result<(Command, usize)> {
    let first = tokens
        .first()
        .ok_or_else(|| CliError::arguments("no command given; try --help"))?;
    let command = match first.as_str() {
        "--version" | "-V" | "version" => Command::Version,
        "--help" | "-h" | "help" => Command::Help,
        "devices" => Command::Devices,
        "permission" => Command::Permission,
        "backends" => Command::Backends,
        "check" => Command::Check,
        "transcribe" => Command::Transcribe,
        "serve" => Command::Serve,
        "doctor" => Command::Doctor,
        "models" => {
            let sub = tokens
                .get(1)
                .ok_or_else(|| CliError::arguments("models requires one of: list, info, validate, download"))?;
            match sub.as_str() {
                "list" => Command::ModelsList,
                "info" => Command::ModelsInfo,
                "validate" => Command::ModelsValidate,
                "download" => Command::ModelsDownload,
                other => {
                    return Err(CliError::arguments(format!(
                        "unknown models subcommand \"{other}\"; expected list, info, validate or download"
                    )))
                }
            }
        }
        other => {
            return Err(CliError::arguments(format!(
                "unknown command \"{other}\"; try --help"
            )))
        }
    };
    let consumed = if matches!(
        command,
        Command::ModelsList | Command::ModelsInfo | Command::ModelsValidate | Command::ModelsDownload
    ) {
        2
    } else {
        1
    };
    Ok((command, consumed))
}

pub fn parse(args: &[String]) -> Result<ParsedArgs> {
    let (command, consumed) = command_from(args)?;
    let allowed = allowed(command);
    let mut parsed = ParsedArgs {
        command,
        values: BTreeMap::new(),
        flags: BTreeSet::new(),
    };
    let mut index = consumed;
    while index < args.len() {
        let token = args[index].clone();
        // A bare `--` is not meaningful here: the CLI never shells out.
        if token == "--" {
            return Err(CliError::arguments("unexpected argument \"--\""));
        }
        if !token.starts_with("--") {
            return Err(CliError::arguments(format!(
                "unexpected argument \"{token}\" for {}",
                command.as_str()
            )));
        }
        let name = &token[2..];
        let (name, inline) = match name.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (name, None),
        };
        // `id` is a documented option name for `models download`; every other
        // name must be declared above.
        let declared = takes_value(name);
        let Some(declared_takes_value) = declared.or_else(|| {
            if name == "id" {
                Some(true)
            } else {
                None
            }
        }) else {
            return Err(CliError::arguments(format!("unknown option \"--{name}\"")));
        };
        if !allowed.contains(&name) && name != "log-level" {
            return Err(CliError::arguments(format!(
                "option \"--{name}\" is not accepted by {}",
                command.as_str()
            )));
        }
        if declared_takes_value {
            let value = match inline {
                Some(value) => value,
                None => {
                    index += 1;
                    match args.get(index) {
                        Some(value) => value.clone(),
                        None => {
                            return Err(CliError::arguments(format!(
                                "option \"--{name}\" requires a value"
                            )))
                        }
                    }
                }
            };
            if value.is_empty() {
                return Err(CliError::arguments(format!(
                    "option \"--{name}\" requires a non-empty value"
                )));
            }
            if parsed.values.insert(name.to_string(), value).is_some() {
                return Err(CliError::arguments(format!(
                    "option \"--{name}\" was given more than once"
                )));
            }
        } else {
            if inline.is_some() {
                return Err(CliError::arguments(format!(
                    "option \"--{name}\" does not take a value"
                )));
            }
            if !parsed.flags.insert(name.to_string()) {
                return Err(CliError::arguments(format!(
                    "option \"--{name}\" was given more than once"
                )));
            }
        }
        index += 1;
    }
    Ok(parsed)
}

pub const HELP: &str = r#"parakeet-cli — speech-to-text with NVIDIA Parakeet ONNX models

USAGE
  parakeet-cli <command> [options]

COMMANDS
  --version                      Print the machine readable version
  --help                         Print this help
  backends                       List compiled inference backends
  devices                        List audio input devices
  permission [--request]         Report (or request) microphone permission
  models list                    List supported models and local installation state
  models info --model PATH       Describe a local model directory
  models validate --model PATH   Validate a local model directory
  models download --id ID        Download a model from Hugging Face
  check --model PATH             Validate a model and the requested options
  transcribe --model PATH --input FILE
                                 Transcribe one audio file
  serve --model PATH             Run a persistent NDJSON session on stdin/stdout
  doctor                         Report environment diagnostics

OPTIONS
  --model PATH                 Model directory (required for transcription)
  --model-id ID                Registry id of the model
  --model-type ENUM            auto, ctc, tdt, eou, nemotron, unified, multitalker,
                               cohere, sortformer          (default: auto)
  --source ENUM                mic, file                    (default: mic)
  --input PATH                 Audio input file
  --language LANG              Language code or auto         (default: auto)
  --backend ENUM               auto, cpu, webgpu, cuda, tensorrt, directml, vulkan,
                               burn, burn-wgpu, burn-metal   (default: auto)
  --device NAME                Input device id or default    (default: default)
  --threads N                  Inference threads, 0 = auto   (default: 0)
  --timestamps ENUM            none, sentences, words        (default: none)
  --diarization ENUM           off, sortformer, multitalker   (default: off)
  --strategy ENUM              auto, native-stream, vad-utterance, offline-chunked
                                                             (default: auto)
  --chunk-ms N                 Offline chunk length            (default: model default)
  --vad ENUM                   auto, energy, off              (default: auto)
  --vad-threshold-db DB        Speech threshold                (default: -45)
  --vad-margin-db DB           Speech/silence margin           (default: 10)
  --vad-hangover-ms N          Silence before an utterance ends (default: 600)
  --pre-roll-ms N              Audio kept before speech starts  (default: 300)
  --min-utterance-ms N         Minimum utterance length         (default: 200)
  --max-utterance-ms N         Maximum utterance length         (default: 20000)
  --partial-interval-ms N      Partial event interval, 0 = off (default: 0)
  --max-queue-ms N             Bounded audio queue             (default: 5000)
  --stats-interval-ms N        Stats event interval, 0 = off   (default: 0)
  --format ENUM                text, json, jsonl, srt, vtt      (default: json)
  --output PATH                Output file, default stdout
  --cache-dir PATH             Model cache directory
  --variant ENUM               fp32, int8, fp16 (models download, default: fp32)
  --endpoint URL               Hugging Face endpoint
  --offline                    Never touch the network
  --overwrite                  Replace existing output/download files
  --load                       Load model weights during check
  --log-level ENUM             error, warn, info, debug, trace (default: warn)

EXIT CODES
  0 success, 2 invalid arguments, 3 model error, 4 audio/device/permission error,
  5 inference/protocol error, 6 download/network error, 7 output error, 130 interrupted
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn parses_version_and_help() {
        assert_eq!(parse(&argv(&["--version"])).unwrap().command, Command::Version);
        assert_eq!(parse(&argv(&["--help"])).unwrap().command, Command::Help);
    }

    #[test]
    fn parses_models_subcommands() {
        assert_eq!(parse(&argv(&["models", "list"])).unwrap().command, Command::ModelsList);
        let parsed = parse(&argv(&["models", "download", "--id", "nvidia/x"])).unwrap();
        assert_eq!(parsed.command, Command::ModelsDownload);
        assert_eq!(parsed.get("id"), Some("nvidia/x"));
    }

    #[test]
    fn rejects_unknown_options_by_name() {
        let error = parse(&argv(&["transcribe", "--modle", "x"])).unwrap_err();
        assert!(error.to_string().contains("--modle"), "{error}");
    }

    #[test]
    fn rejects_missing_values() {
        let error = parse(&argv(&["transcribe", "--model"])).unwrap_err();
        assert!(error.to_string().contains("--model"), "{error}");
    }

    #[test]
    fn rejects_options_outside_the_command() {
        let error = parse(&argv(&["devices", "--model", "x"])).unwrap_err();
        assert!(error.to_string().contains("--model"), "{error}");
    }

    #[test]
    fn accepts_equals_syntax() {
        let parsed = parse(&argv(&["transcribe", "--model=/tmp/m", "--input=a.wav"])).unwrap();
        assert_eq!(parsed.get("model"), Some("/tmp/m"));
        assert_eq!(parsed.get("input"), Some("a.wav"));
    }

    #[test]
    fn rejects_duplicates() {
        let error = parse(&argv(&["transcribe", "--model", "a", "--model", "b"])).unwrap_err();
        assert!(error.to_string().contains("more than once"), "{error}");
    }
}
