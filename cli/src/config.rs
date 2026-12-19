//! Option model: enums, defaults, validation and the cache layout.

use crate::args::ParsedArgs;
use crate::error::{CliError, LogLevel, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

macro_rules! enumerated {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? } default $default:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &'static [&'static str] = &[$($text),+];

            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
    };
}

enumerated!(ModelType {
    Auto => "auto",
    Ctc => "ctc",
    Tdt => "tdt",
    Eou => "eou",
    Nemotron => "nemotron",
    Unified => "unified",
    Multitalker => "multitalker",
    Cohere => "cohere",
    Sortformer => "sortformer"
} default Auto);

enumerated!(Backend {
    Auto => "auto",
    Cpu => "cpu",
    WebGpu => "webgpu",
    Cuda => "cuda",
    TensorRt => "tensorrt",
    DirectMl => "directml",
    Vulkan => "vulkan",
    Burn => "burn",
    BurnWgpu => "burn-wgpu",
    BurnMetal => "burn-metal"
} default Auto);

enumerated!(Timestamps {
    None => "none",
    Sentences => "sentences",
    Words => "words"
} default None);

enumerated!(Diarization {
    Off => "off",
    Sortformer => "sortformer",
    Multitalker => "multitalker"
} default Off);

enumerated!(Strategy {
    Auto => "auto",
    NativeStream => "native-stream",
    VadUtterance => "vad-utterance",
    OfflineChunked => "offline-chunked"
} default Auto);

enumerated!(Source {
    Mic => "mic",
    File => "file",
    Stdin => "stdin"
} default Mic);

enumerated!(Format {
    Text => "text",
    Json => "json",
    Jsonl => "jsonl",
    Srt => "srt",
    Vtt => "vtt"
} default Json);

enumerated!(Vad {
    Auto => "auto",
    Energy => "energy",
    Off => "off"
} default Auto);

fn enum_option<T>(
    parsed: &ParsedArgs,
    name: &str,
    label: &str,
    allowed: &'static [&'static str],
    parse: impl Fn(&str) -> Option<T>,
    default: T,
) -> Result<T> {
    match parsed.get(name) {
        None => Ok(default),
        Some(value) => parse(value).ok_or_else(|| {
            CliError::arguments(format!(
                "invalid value \"{value}\" for --{name}: {label} must be one of {}",
                allowed.join(", ")
            ))
        }),
    }
}

fn integer(parsed: &ParsedArgs, name: &str, default: u64, min: u64, max: u64) -> Result<u64> {
    match parsed.get(name) {
        None => Ok(default),
        Some(value) => {
            let parsed_value = value.parse::<u64>().map_err(|_| {
                CliError::arguments(format!(
                    "invalid value \"{value}\" for --{name}: expected an integer between {min} and {max}"
                ))
            })?;
            if parsed_value < min || parsed_value > max {
                return Err(CliError::arguments(format!(
                    "invalid value \"{value}\" for --{name}: expected an integer between {min} and {max}"
                )));
            }
            Ok(parsed_value)
        }
    }
}

fn decimal(parsed: &ParsedArgs, name: &str, default: f64, min: f64, max: f64) -> Result<f64> {
    match parsed.get(name) {
        None => Ok(default),
        Some(value) => {
            let parsed_value = value.parse::<f64>().map_err(|_| {
                CliError::arguments(format!(
                    "invalid value \"{value}\" for --{name}: expected a number between {min} and {max}"
                ))
            })?;
            if !parsed_value.is_finite() || parsed_value < min || parsed_value > max {
                return Err(CliError::arguments(format!(
                    "invalid value \"{value}\" for --{name}: expected a number between {min} and {max}"
                )));
            }
            Ok(parsed_value)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub model: Option<PathBuf>,
    pub model_id: Option<String>,
    pub model_type: ModelType,
    pub source: Source,
    pub input: Option<PathBuf>,
    pub language: String,
    pub backend: Backend,
    pub device: String,
    pub threads: u32,
    pub timestamps: Timestamps,
    pub diarization: Diarization,
    pub strategy: Strategy,
    pub chunk_ms: Option<u32>,
    pub vad: Vad,
    pub vad_threshold_db: f32,
    pub vad_margin_db: f32,
    pub vad_hangover_ms: u32,
    pub pre_roll_ms: u32,
    pub min_utterance_ms: u32,
    pub max_utterance_ms: u32,
    pub partial_interval_ms: u32,
    pub max_queue_ms: u32,
    pub stats_interval_ms: u32,
    pub format: Format,
    pub output: Option<PathBuf>,
    pub cache_dir: PathBuf,
    pub offline: bool,
    pub overwrite: bool,
    pub load: bool,
    pub log_level: LogLevel,
}

impl Options {
    pub fn from_args(parsed: &ParsedArgs) -> Result<Self> {
        let cache_dir = parsed
            .get("cache-dir")
            .map(PathBuf::from)
            .unwrap_or_else(default_cache_dir);
        let options = Self {
            model: parsed.get("model").map(PathBuf::from),
            model_id: parsed.get("model-id").map(str::to_string),
            model_type: enum_option(
                parsed,
                "model-type",
                "model type",
                ModelType::ALL,
                ModelType::parse,
                ModelType::default(),
            )?,
            source: enum_option(
                parsed,
                "source",
                "source",
                Source::ALL,
                Source::parse,
                Source::default(),
            )?,
            input: parsed.get("input").map(PathBuf::from),
            language: parsed.get("language").unwrap_or("auto").to_string(),
            backend: enum_option(
                parsed,
                "backend",
                "backend",
                Backend::ALL,
                Backend::parse,
                Backend::default(),
            )?,
            device: parsed.get("device").unwrap_or("default").to_string(),
            threads: integer(parsed, "threads", 0, 0, 1024)? as u32,
            timestamps: enum_option(
                parsed,
                "timestamps",
                "timestamps",
                Timestamps::ALL,
                Timestamps::parse,
                Timestamps::default(),
            )?,
            diarization: enum_option(
                parsed,
                "diarization",
                "diarization",
                Diarization::ALL,
                Diarization::parse,
                Diarization::default(),
            )?,
            strategy: enum_option(
                parsed,
                "strategy",
                "strategy",
                Strategy::ALL,
                Strategy::parse,
                Strategy::default(),
            )?,
            chunk_ms: match parsed.get("chunk-ms") {
                Some(_) => Some(integer(parsed, "chunk-ms", 0, 1_000, 600_000)? as u32),
                None => None,
            },
            vad: enum_option(
                parsed,
                "vad",
                "vad",
                Vad::ALL,
                Vad::parse,
                Vad::default(),
            )?,
            vad_threshold_db: decimal(parsed, "vad-threshold-db", -45.0, -120.0, 0.0)? as f32,
            vad_margin_db: decimal(parsed, "vad-margin-db", 10.0, 0.0, 60.0)? as f32,
            vad_hangover_ms: integer(parsed, "vad-hangover-ms", 600, 0, 60_000)? as u32,
            pre_roll_ms: integer(parsed, "pre-roll-ms", 300, 0, 10_000)? as u32,
            min_utterance_ms: integer(parsed, "min-utterance-ms", 200, 0, 60_000)? as u32,
            max_utterance_ms: integer(parsed, "max-utterance-ms", 20_000, 100, 600_000)? as u32,
            partial_interval_ms: integer(parsed, "partial-interval-ms", 0, 0, 60_000)? as u32,
            max_queue_ms: integer(parsed, "max-queue-ms", 5_000, 100, 600_000)? as u32,
            stats_interval_ms: integer(parsed, "stats-interval-ms", 0, 0, 3_600_000)? as u32,
            format: enum_option(
                parsed,
                "format",
                "format",
                Format::ALL,
                Format::parse,
                Format::default(),
            )?,
            output: parsed.get("output").map(PathBuf::from),
            cache_dir,
            offline: parsed.has("offline"),
            overwrite: parsed.has("overwrite"),
            load: parsed.has("load"),
            log_level: match parsed.get("log-level") {
                None => LogLevel::Warn,
                Some(value) => LogLevel::parse(value).ok_or_else(|| {
                    CliError::arguments(format!(
                        "invalid value \"{value}\" for --log-level: expected one of error, warn, info, debug, trace"
                    ))
                })?,
            },
        };
        options.validate()?;
        Ok(options)
    }

    pub fn validate(&self) -> Result<()> {
        if self.max_utterance_ms < self.min_utterance_ms {
            return Err(CliError::arguments(format!(
                "--max-utterance-ms ({}) must not be smaller than --min-utterance-ms ({})",
                self.max_utterance_ms, self.min_utterance_ms
            )));
        }
        if let Some(chunk_ms) = self.chunk_ms {
            if u64::from(chunk_ms) < u64::from(self.min_utterance_ms) {
                return Err(CliError::arguments(format!(
                    "--chunk-ms ({chunk_ms}) must not be smaller than --min-utterance-ms ({})",
                    self.min_utterance_ms
                )));
            }
        }
        if self.language.is_empty() {
            return Err(CliError::arguments("--language must not be empty"));
        }
        if self.device.is_empty() {
            return Err(CliError::arguments("--device must not be empty"));
        }
        Ok(())
    }

    pub fn models_dir(&self) -> PathBuf {
        self.cache_dir.join("models")
    }

    pub fn to_json(&self) -> Value {
        let chunk = self.chunk_ms.map(Value::from).unwrap_or(Value::Null);
        json!({
            "model": self.model.as_ref().map(|path| path.to_string_lossy().to_string()),
            "modelId": self.model_id,
            "modelType": self.model_type.as_str(),
            "source": self.source.as_str(),
            "input": self.input.as_ref().map(|path| path.to_string_lossy().to_string()),
            "language": self.language,
            "backend": self.backend.as_str(),
            "device": self.device,
            "threads": self.threads,
            "timestamps": self.timestamps.as_str(),
            "diarization": self.diarization.as_str(),
            "strategy": self.strategy.as_str(),
            "chunkMs": chunk,
            "vad": self.vad.as_str(),
            "vadThresholdDb": self.vad_threshold_db,
            "vadMarginDb": self.vad_margin_db,
            "vadHangoverMs": self.vad_hangover_ms,
            "preRollMs": self.pre_roll_ms,
            "minUtteranceMs": self.min_utterance_ms,
            "maxUtteranceMs": self.max_utterance_ms,
            "partialIntervalMs": self.partial_interval_ms,
            "maxQueueMs": self.max_queue_ms,
            "statsIntervalMs": self.stats_interval_ms,
            "format": self.format.as_str(),
            "offline": self.offline,
            "cacheDir": self.cache_dir.to_string_lossy(),
        })
    }
}

pub fn default_cache_dir() -> PathBuf {
    match directories::BaseDirs::new() {
        Some(dirs) => dirs.cache_dir().join("parakeet-cli"),
        None => PathBuf::from(".parakeet-cli"),
    }
}

/// A model directory is addressed by its registry id; the folder name is the
/// id with `/` replaced so `nvidia/parakeet-tdt-0.6b-v3` stays readable. Empty,
/// `.` and `..` segments are dropped, so a crafted id can never climb out of the
/// cache directory.
pub fn model_slug(id: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for segment in id.split(['/', '\\', ':']) {
        let cleaned: String = segment
            .chars()
            .map(|character| match character {
                '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
                other => other,
            })
            .collect();
        let cleaned = cleaned.trim_matches('.');
        if cleaned.is_empty() {
            continue;
        }
        parts.push(cleaned.to_string());
    }
    if parts.is_empty() {
        return "model".to_string();
    }
    parts.join("_")
}

pub fn model_dir(cache_dir: &Path, id: &str) -> PathBuf {
    cache_dir.join("models").join(model_slug(id))
}

pub fn is_absolute_existing_model(path: &Path) -> bool {
    path.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args;

    fn options(items: &[&str]) -> Result<Options> {
        let argv: Vec<String> = items.iter().map(|item| item.to_string()).collect();
        Options::from_args(&args::parse(&argv)?)
    }

    #[test]
    fn defaults_match_the_contract() {
        let parsed = options(&["transcribe", "--model", "/m", "--input", "a.wav"]).unwrap();
        assert_eq!(parsed.language, "auto");
        assert_eq!(parsed.backend, Backend::Auto);
        assert_eq!(parsed.timestamps, Timestamps::None);
        assert_eq!(parsed.vad_threshold_db, -45.0);
        assert_eq!(parsed.vad_margin_db, 10.0);
        assert_eq!(parsed.max_utterance_ms, 20_000);
        assert_eq!(parsed.max_queue_ms, 5_000);
        assert_eq!(parsed.format, Format::Json);
        assert_eq!(parsed.log_level, LogLevel::Warn);
    }

    #[test]
    fn rejects_out_of_range_numbers() {
        let error = options(&["transcribe", "--model", "/m", "--threads", "9000"]).unwrap_err();
        assert!(error.to_string().contains("--threads"), "{error}");
        let error = options(&["transcribe", "--model", "/m", "--vad-threshold-db", "3"]).unwrap_err();
        assert!(error.to_string().contains("--vad-threshold-db"), "{error}");
    }

    #[test]
    fn rejects_unknown_enum_values_with_the_option_name() {
        let error = options(&["transcribe", "--model", "/m", "--format", "xml"]).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("--format"), "{message}");
        assert!(message.contains("xml"), "{message}");
    }

    #[test]
    fn rejects_inverted_utterance_bounds() {
        let error = options(&[
            "serve",
            "--model",
            "/m",
            "--min-utterance-ms",
            "9000",
            "--max-utterance-ms",
            "1000",
        ])
        .unwrap_err();
        assert!(error.to_string().contains("max-utterance-ms"), "{error}");
    }

    #[test]
    fn slug_is_path_safe() {
        assert_eq!(model_slug("nvidia/parakeet-tdt-0.6b-v3"), "nvidia_parakeet-tdt-0.6b-v3");
        assert!(!model_slug("a/../../b").contains(".."));
    }
}
