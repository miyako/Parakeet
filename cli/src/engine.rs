//! Model adapters.
//!
//! Each ONNX export family exposes a different Rust surface. This module is the
//! only place that knows about them: the rest of the CLI sees `Engine` with an
//! offline path, a streaming path and a capability description.

use crate::config::{Backend, ModelType, Timestamps};
use crate::error::{CliError, Result};
use parakeet_rs::{
    ExecutionConfig, ExecutionProvider, Nemotron, Parakeet, ParakeetEOU, ParakeetTDT,
    ParakeetUnified, TimestampMode, Transcriber,
};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Token {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Transcript {
    pub text: String,
    pub tokens: Vec<Token>,
    pub language: Option<String>,
}

impl Transcript {
    pub fn to_json(&self, include_tokens: bool) -> Value {
        let tokens: Vec<Value> = if include_tokens {
            self.tokens
                .iter()
                .map(|token| {
                    json!({
                        "text": token.text,
                        "startMs": token.start_ms,
                        "endMs": token.end_ms,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        json!({
            "text": self.text,
            "language": self.language,
            "tokens": tokens,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub streaming: bool,
    pub offline: bool,
    pub words: bool,
    pub sentences: bool,
}

// One engine is built per process and lives for the whole session, so the size
// difference between adapters costs nothing worth an indirection.
#[allow(clippy::large_enum_variant)]
pub enum Engine {
    Ctc(Parakeet),
    Tdt(ParakeetTDT),
    Unified(ParakeetUnified),
    Eou(ParakeetEOU),
    Nemotron(Nemotron),
}

/// ONNX Runtime is built with the CPU provider only, so every other request is
/// refused by name rather than silently downgraded.
fn provider_for(backend: Backend) -> Result<ExecutionProvider> {
    match backend {
        Backend::Auto | Backend::Cpu => Ok(ExecutionProvider::Cpu),
        other => Err(CliError::unsupported_option(format!(
            "--backend {} is not compiled into this build; use --backend cpu",
            other.as_str()
        ))),
    }
}

fn execution_config(backend: Backend, threads: u32) -> Result<ExecutionConfig> {
    let provider = provider_for(backend)?;
    let environment = parakeet_rs::ort::init()
        .build()
        .map_err(|error| CliError::inference(format!("could not initialise ONNX Runtime: {error}")))?;
    let mut config = ExecutionConfig::new()
        .with_environment(environment)
        .with_execution_provider(provider);
    if threads > 0 {
        config = config
            .with_intra_threads(threads as usize)
            .with_inter_threads((threads as usize).min(4));
    }
    Ok(config)
}

impl Engine {
    pub fn load(model_dir: &Path, kind: ModelType, backend: Backend, threads: u32) -> Result<Self> {
        let config = execution_config(backend, threads)?;
        let engine = match kind {
            ModelType::Ctc => Engine::Ctc(
                Parakeet::from_pretrained(model_dir, Some(config)).map_err(|error| {
                    CliError::model(format!(
                        "could not load the CTC model from \"{}\": {error}",
                        model_dir.display()
                    ))
                })?,
            ),
            ModelType::Tdt => Engine::Tdt(
                ParakeetTDT::from_pretrained(model_dir, Some(config)).map_err(|error| {
                    CliError::model(format!(
                        "could not load the TDT model from \"{}\": {error}",
                        model_dir.display()
                    ))
                })?,
            ),
            ModelType::Unified => Engine::Unified(
                ParakeetUnified::from_pretrained(model_dir, Some(config)).map_err(|error| {
                    CliError::model(format!(
                        "could not load the Unified model from \"{}\": {error}",
                        model_dir.display()
                    ))
                })?,
            ),
            ModelType::Eou => Engine::Eou(
                ParakeetEOU::from_pretrained(model_dir, Some(config)).map_err(|error| {
                    CliError::model(format!(
                        "could not load the EOU model from \"{}\": {error}",
                        model_dir.display()
                    ))
                })?,
            ),
            ModelType::Nemotron => Engine::Nemotron(
                Nemotron::from_pretrained(model_dir, Some(config)).map_err(|error| {
                    CliError::model(format!(
                        "could not load the Nemotron model from \"{}\": {error}",
                        model_dir.display()
                    ))
                })?,
            ),
            other => {
                return Err(CliError::unsupported_option(format!(
                    "--model-type {} has no adapter in this release",
                    other.as_str()
                )))
            }
        };
        Ok(engine)
    }

    pub fn kind(&self) -> ModelType {
        match self {
            Self::Ctc(_) => ModelType::Ctc,
            Self::Tdt(_) => ModelType::Tdt,
            Self::Unified(_) => ModelType::Unified,
            Self::Eou(_) => ModelType::Eou,
            Self::Nemotron(_) => ModelType::Nemotron,
        }
    }

    pub fn capabilities(&self) -> Capabilities {
        match self {
            Self::Ctc(_) => Capabilities { streaming: false, offline: true, words: true, sentences: false },
            Self::Tdt(_) => Capabilities { streaming: false, offline: true, words: true, sentences: true },
            Self::Unified(_) => Capabilities { streaming: true, offline: true, words: true, sentences: true },
            Self::Eou(_) => Capabilities { streaming: true, offline: false, words: false, sentences: false },
            Self::Nemotron(_) => Capabilities { streaming: true, offline: false, words: false, sentences: false },
        }
    }

    pub fn to_json(&self, path: &Path) -> Value {
        let caps = self.capabilities();
        json!({
            "path": path.to_string_lossy(),
            "type": self.kind().as_str(),
            "adapter": self.kind().as_str(),
            "streaming": caps.streaming,
            "offline": caps.offline,
            "timestamps": {
                "words": caps.words,
                "sentences": caps.sentences,
            },
            "loaded": true,
        })
    }

    /// Reject an incompatible timestamp request before loading a model.
    pub fn check_timestamps(kind: ModelType, timestamps: Timestamps) -> Result<()> {
        let caps = match kind {
            ModelType::Ctc => Capabilities { streaming: false, offline: true, words: true, sentences: false },
            ModelType::Eou | ModelType::Nemotron => {
                Capabilities { streaming: true, offline: false, words: false, sentences: false }
            }
            _ => Capabilities { streaming: true, offline: true, words: true, sentences: true },
        };
        match timestamps {
            Timestamps::None => Ok(()),
            Timestamps::Words if !caps.words => Err(CliError::unsupported_option(format!(
                "--timestamps words is not supported by {} models",
                kind.as_str()
            ))),
            Timestamps::Sentences if !caps.sentences => Err(CliError::unsupported_option(format!(
                "--timestamps sentences is not supported by {} models",
                kind.as_str()
            ))),
            _ => Ok(()),
        }
    }

    fn mode_for(timestamps: Timestamps) -> TimestampMode {
        match timestamps {
            Timestamps::Sentences => TimestampMode::Sentences,
            Timestamps::Words => TimestampMode::Words,
            Timestamps::None => TimestampMode::Words,
        }
    }

    /// Offline transcription of 16 kHz mono samples.
    ///
    /// Streaming-only models are driven through their streaming interface in
    /// fixed chunks, which is the only path that export provides.
    pub fn transcribe(&mut self, samples: &[f32], timestamps: Timestamps) -> Result<Transcript> {
        Self::check_timestamps(self.kind(), timestamps)?;
        match self {
            Self::Ctc(model) => {
                let result = model
                    .transcribe_samples(samples.to_vec(), 16_000, 1, Some(Self::mode_for(timestamps)))
                    .map_err(inference_error)?;
                Ok(convert(result, timestamps, None))
            }
            Self::Tdt(model) => {
                let result = model
                    .transcribe_samples(samples.to_vec(), 16_000, 1, Some(Self::mode_for(timestamps)))
                    .map_err(inference_error)?;
                Ok(convert(result, timestamps, None))
            }
            Self::Unified(model) => {
                let result = model
                    .transcribe_samples(samples.to_vec(), 16_000, 1, Some(Self::mode_for(timestamps)))
                    .map_err(inference_error)?;
                Ok(convert(result, timestamps, None))
            }
            Self::Eou(model) => {
                let mut text = String::new();
                for chunk in samples.chunks(2_560) {
                    let delta = model.transcribe(chunk, true).map_err(inference_error)?;
                    text.push_str(delta.trim_end_matches(" [EOU]"));
                }
                Ok(Transcript { text: text.trim().to_string(), tokens: Vec::new(), language: None })
            }
            Self::Nemotron(model) => {
                let mut text = String::new();
                for chunk in samples.chunks(model.chunk_samples()) {
                    text.push_str(&model.transcribe_chunk(chunk).map_err(inference_error)?);
                }
                Ok(Transcript { text: text.trim().to_string(), tokens: Vec::new(), language: None })
            }
        }
    }

    /// Number of 16 kHz samples the streaming path prefers per call.
    pub fn chunk_samples(&self) -> usize {
        match self {
            Self::Eou(_) => 2_560,
            Self::Nemotron(model) => model.chunk_samples(),
            Self::Unified(model) => model.streaming_config().chunk_samples(),
            _ => 2_560,
        }
    }

    /// Push one chunk of streaming audio. The returned text is the delta emitted
    /// by this chunk; `eou` reports an end-of-utterance marker.
    pub fn push(&mut self, chunk: &[f32]) -> Result<(String, bool)> {
        match self {
            Self::Eou(model) => {
                let text = model.transcribe(chunk, true).map_err(inference_error)?;
                let eou = text.contains("[EOU]");
                Ok((text.replace(" [EOU]", "").replace("[EOU]", ""), eou))
            }
            Self::Nemotron(model) => {
                let text = model.transcribe_chunk(chunk).map_err(inference_error)?;
                Ok((text, false))
            }
            Self::Unified(model) => {
                let text = model.transcribe_chunk(chunk).map_err(inference_error)?;
                Ok((text, false))
            }
            Self::Ctc(_) | Self::Tdt(_) => Err(CliError::unsupported_option(
                "this model has no streaming interface; use --strategy vad-utterance",
            )),
        }
    }

    pub fn flush_stream(&mut self) -> Result<String> {
        match self {
            Self::Unified(model) => model.flush().map_err(inference_error),
            Self::Eou(_) | Self::Nemotron(_) => Ok(String::new()),
            Self::Ctc(_) | Self::Tdt(_) => Ok(String::new()),
        }
    }

    pub fn reset_stream(&mut self) {
        if let Self::Unified(model) = self {
            model.reset();
        }
    }
}

fn inference_error(error: parakeet_rs::Error) -> CliError {
    CliError::inference(format!("inference failed: {error}"))
}

fn convert(
    result: parakeet_rs::TranscriptionResult,
    timestamps: Timestamps,
    language: Option<String>,
) -> Transcript {
    let tokens = if timestamps == Timestamps::None {
        Vec::new()
    } else {
        result
            .tokens
            .iter()
            .map(|token| Token {
                text: token.text.clone(),
                start_ms: (token.start * 1000.0).round().max(0.0) as u64,
                end_ms: (token.end * 1000.0).round().max(0.0) as u64,
            })
            .collect()
    };
    Transcript { text: result.text.trim().to_string(), tokens, language }
}

/// Compile-time list of execution providers for `backends`.
pub fn available_backends() -> Vec<Value> {
    vec![
        json!({"id": "cpu", "available": true, "note": format!("always available; bundled ONNX Runtime {}", crate::runtime::VERSION)}),
        json!({"id": "auto", "available": true, "note": "resolves to cpu in this build"}),
        json!({"id": "coreml", "available": false, "note": "not compiled into this build"}),
        json!({"id": "cuda", "available": false, "note": "not compiled into this build (no CUDA toolchain at build time)"}),
        json!({"id": "tensorrt", "available": false, "note": "not compiled into this build"}),
        json!({"id": "directml", "available": false, "note": "not compiled into this build"}),
        json!({"id": "webgpu", "available": false, "note": "not compiled into this build"}),
        json!({"id": "vulkan", "available": false, "note": "not compiled into this build"}),
        json!({"id": "burn", "available": false, "note": "the burn backends are not compiled into this build"}),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_rejects_sentence_timestamps_before_loading() {
        let error = Engine::check_timestamps(ModelType::Ctc, Timestamps::Sentences).unwrap_err();
        assert!(error.to_string().contains("--timestamps sentences"), "{error}");
    }

    #[test]
    fn streaming_models_reject_word_timestamps() {
        let error = Engine::check_timestamps(ModelType::Eou, Timestamps::Words).unwrap_err();
        assert!(error.to_string().contains("--timestamps words"), "{error}");
    }

    #[test]
    fn tdt_accepts_every_timestamp_mode() {
        for mode in [Timestamps::None, Timestamps::Words, Timestamps::Sentences] {
            Engine::check_timestamps(ModelType::Tdt, mode).unwrap();
        }
    }

    #[test]
    fn unavailable_backends_are_refused_by_name() {
        for backend in [Backend::Burn, Backend::Cuda, Backend::WebGpu, Backend::DirectMl] {
            let error = provider_for(backend).unwrap_err();
            let message = error.to_string();
            assert!(message.contains(backend.as_str()), "{message}");
            assert!(message.contains("--backend cpu"), "{message}");
        }
        assert!(provider_for(Backend::Cpu).is_ok());
        assert!(provider_for(Backend::Auto).is_ok());
    }

    #[test]
    fn cpu_is_always_listed() {
        let backends = available_backends();
        let cpu = backends
            .iter()
            .find(|value| value["id"] == "cpu")
            .expect("cpu listed");
        assert_eq!(cpu["available"], true);
    }

    #[test]
    fn transcripts_without_timestamps_carry_no_tokens() {
        let result = parakeet_rs::TranscriptionResult {
            text: " hello".to_string(),
            tokens: vec![parakeet_rs::TimedToken {
                text: "hello".to_string(),
                start: 0.5,
                end: 1.25,
            }],
        };
        let plain = convert(result.clone(), Timestamps::None, None);
        assert_eq!(plain.text, "hello");
        assert!(plain.tokens.is_empty());
        let timed = convert(result, Timestamps::Words, Some("en".to_string()));
        assert_eq!(timed.tokens.len(), 1);
        assert_eq!(timed.tokens[0].start_ms, 500);
        assert_eq!(timed.tokens[0].end_ms, 1250);
        assert_eq!(timed.language.as_deref(), Some("en"));
    }
}
