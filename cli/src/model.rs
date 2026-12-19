//! Model registry, local inspection and Hugging Face acquisition.
//!
//! The registry is the single source of truth for what the CLI claims to
//! support. A model that is listed but not implemented is reported as
//! `unsupported`; it is never silently degraded to another adapter.

use crate::config::ModelType;
use crate::error::{CliError, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Fp32,
    Fp16,
    Int8,
}

impl Variant {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "fp32" => Some(Self::Fp32),
            "fp16" => Some(Self::Fp16),
            "int8" => Some(Self::Int8),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fp32 => "fp32",
            Self::Fp16 => "fp16",
            Self::Int8 => "int8",
        }
    }
}

pub struct ModelSource {
    pub repository: &'static str,
    /// Immutable Hugging Face commit the download is pinned to.
    pub revision: &'static str,
    /// Folder inside the repository that holds this model's files.
    pub prefix: &'static str,
    pub fp32: &'static [&'static str],
    pub fp16: &'static [&'static str],
    pub int8: &'static [&'static str],
}

pub struct RegistryEntry {
    pub id: &'static str,
    pub family: &'static str,
    pub adapter: &'static str,
    pub mode: &'static [&'static str],
    pub languages: &'static [&'static str],
    pub timestamps: &'static [&'static str],
    pub speakers: bool,
    pub status: &'static str,
    pub required_files: &'static [&'static str],
    pub source: Option<ModelSource>,
    pub notes: &'static str,
}

const TDT_V3_LANGUAGES: &[&str] = &[
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt",
    "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk",
];

pub const REGISTRY: &[RegistryEntry] = &[
    RegistryEntry {
        id: "nvidia/parakeet-tdt-0.6b-v3",
        family: "parakeet-tdt",
        adapter: "tdt",
        mode: &["offline"],
        languages: TDT_V3_LANGUAGES,
        timestamps: &["none", "sentences", "words"],
        speakers: false,
        status: "supported",
        required_files: &["encoder-model.onnx", "encoder-model.onnx.data", "decoder_joint-model.onnx", "vocab.txt"],
        source: Some(ModelSource {
            repository: "istupakov/parakeet-tdt-0.6b-v3-onnx",
            revision: "12905fe4f1766394867ef901b8ef4673a1f4fe2b",
            prefix: "",
            fp32: &["encoder-model.onnx", "encoder-model.onnx.data", "decoder_joint-model.onnx", "vocab.txt"],
            fp16: &["encoder-model.fp16.onnx", "decoder_joint-model.fp16.onnx", "vocab.txt"],
            int8: &["encoder-model.int8.onnx", "decoder_joint-model.int8.onnx", "vocab.txt"],
        }),
        notes: "Default model. 0.6B TDT, 25 European languages, offline.",
    },
    RegistryEntry {
        id: "nvidia/parakeet-ctc-0.6b",
        family: "parakeet-ctc",
        adapter: "ctc",
        mode: &["offline"],
        languages: &["en"],
        timestamps: &["none", "words"],
        speakers: false,
        status: "supported",
        required_files: &["model.onnx", "model.onnx_data", "tokenizer.json"],
        source: Some(ModelSource {
            repository: "altunenes/parakeet-rs",
            revision: "6dc29320cd91b7f89552bd27cf2042faebc65f70",
            prefix: "parakeet-ctc-0.6b/",
            fp32: &["model.onnx", "model.onnx_data", "tokenizer.json"],
            fp16: &[],
            int8: &[],
        }),
        notes: "English CTC. Cannot predict punctuation, so sentence timestamps are unavailable.",
    },
    RegistryEntry {
        id: "nvidia/parakeet_realtime_eou_120m-v1",
        family: "parakeet-eou",
        adapter: "eou",
        mode: &["streaming"],
        languages: &["en"],
        timestamps: &["none"],
        speakers: false,
        status: "supported",
        required_files: &["encoder.onnx", "decoder_joint.onnx", "tokenizer.json"],
        source: Some(ModelSource {
            repository: "altunenes/parakeet-rs",
            revision: "6dc29320cd91b7f89552bd27cf2042faebc65f70",
            prefix: "realtime_eou_120m-v1-onnx/",
            fp32: &["encoder.onnx", "decoder_joint.onnx", "tokenizer.json"],
            fp16: &[],
            int8: &[],
        }),
        notes: "Genuine streaming model with end-of-utterance detection.",
    },
    RegistryEntry {
        id: "nvidia/nemotron-speech-streaming-en-0.6b",
        family: "nemotron",
        adapter: "nemotron",
        mode: &["streaming"],
        languages: &["en"],
        timestamps: &["none"],
        speakers: false,
        status: "supported",
        required_files: &["encoder.onnx", "encoder.onnx.data", "decoder_joint.onnx", "tokenizer.model", "config.json"],
        source: Some(ModelSource {
            repository: "altunenes/parakeet-rs",
            revision: "6dc29320cd91b7f89552bd27cf2042faebc65f70",
            prefix: "nemotron-speech-streaming-en-0.6b/",
            fp32: &["encoder.onnx", "encoder.onnx.data", "decoder_joint.onnx", "tokenizer.model", "config.json"],
            fp16: &[],
            int8: &[],
        }),
        notes: "Verbatim streaming transcript: keeps fillers such as um and uh.",
    },
    RegistryEntry {
        id: "nvidia/parakeet-unified-en-0.6b",
        family: "parakeet-unified",
        adapter: "unified",
        mode: &["offline", "streaming"],
        languages: &["en"],
        timestamps: &["none", "sentences", "words"],
        speakers: false,
        status: "supported",
        required_files: &["encoder.onnx", "encoder.onnx.data", "decoder_joint.onnx", "tokenizer.model", "vocab.txt"],
        source: Some(ModelSource {
            repository: "altunenes/parakeet-rs",
            revision: "6dc29320cd91b7f89552bd27cf2042faebc65f70",
            prefix: "parakeet-unified-en-0.6b/",
            fp32: &["encoder.onnx", "encoder.onnx.data", "decoder_joint.onnx", "tokenizer.model", "vocab.txt"],
            fp16: &[],
            int8: &[],
        }),
        notes: "One model for offline files and buffered streaming.",
    },
    RegistryEntry {
        id: "nvidia/multitalker-parakeet-streaming-0.6b-v1",
        family: "parakeet-multitalker",
        adapter: "multitalker",
        mode: &["streaming"],
        languages: &["en"],
        timestamps: &["none"],
        speakers: true,
        status: "unsupported",
        required_files: &["encoder.onnx", "decoder_joint.onnx", "tokenizer.model"],
        source: None,
        notes: "Per-speaker streaming needs the diarization model; not enabled in this release.",
    },
    RegistryEntry {
        id: "nvidia/Nemotron-3-Diarization",
        family: "sortformer",
        adapter: "sortformer",
        mode: &["offline", "streaming"],
        languages: &[],
        timestamps: &[],
        speakers: true,
        status: "unsupported",
        required_files: &["nemotron3_diar_v3.onnx"],
        source: None,
        notes: "Speaker diarization is not enabled in this release.",
    },
    RegistryEntry {
        id: "CohereLabs/cohere-transcribe-2.0-nano",
        family: "cohere",
        adapter: "cohere",
        mode: &["offline"],
        languages: &["en", "fr", "de", "es", "it", "pt", "nl", "pl", "ja", "ko", "zh", "ru", "ar", "hi"],
        timestamps: &["none", "sentences"],
        speakers: false,
        status: "unsupported",
        required_files: &["encoder_model.onnx", "decoder_model_merged.onnx", "alignment_head.onnx", "tokenizer.json"],
        source: None,
        notes: "Optional extension; not enabled in this release.",
    },
    RegistryEntry {
        id: "nvidia/parakeet-tdt_ctc-0.6b-ja",
        family: "parakeet-tdt-ctc",
        adapter: "unknown",
        mode: &["offline"],
        languages: &["ja"],
        timestamps: &["none"],
        speakers: false,
        status: "unsupported",
        required_files: &[],
        source: None,
        notes: "Japanese checkpoint; the Rust loader has not been validated against it.",
    },
];

pub fn entry(id: &str) -> Option<&'static RegistryEntry> {
    REGISTRY.iter().find(|item| item.id == id)
}

pub fn supported_entry(id: &str) -> Result<&'static RegistryEntry> {
    let found = entry(id)
        .ok_or_else(|| CliError::model(format!("unknown model id \"{id}\"")))?;
    if found.status != "supported" {
        return Err(CliError::model(format!(
            "model \"{id}\" is listed as {} and is not usable in this release: {}",
            found.status, found.notes
        )));
    }
    Ok(found)
}

fn has(dir: &Path, name: &str) -> bool {
    dir.join(name).is_file()
}

/// Detect the engine adapter from the files a directory actually holds.
pub fn detect(dir: &Path) -> Option<ModelType> {
    if has(dir, "model.onnx") || has(dir, "model.int8.onnx") || has(dir, "model.fp16.onnx") {
        return Some(ModelType::Ctc);
    }
    if has(dir, "vocab.txt")
        && (has(dir, "encoder-model.onnx")
            || has(dir, "encoder-model.int8.onnx")
            || has(dir, "encoder-model.fp16.onnx"))
    {
        if has(dir, "tokenizer.model") {
            return Some(ModelType::Unified);
        }
        return Some(ModelType::Tdt);
    }
    if has(dir, "encoder.onnx") && has(dir, "decoder_joint.onnx") {
        if has(dir, "tokenizer.model") && has(dir, "config.json") {
            return Some(ModelType::Nemotron);
        }
        if has(dir, "vocab.txt") {
            return Some(ModelType::Unified);
        }
        if has(dir, "tokenizer.json") {
            return Some(ModelType::Eou);
        }
    }
    None
}

pub fn required_files(kind: ModelType) -> &'static [&'static str] {
    match kind {
        ModelType::Ctc => &["model.onnx", "model.onnx_data", "tokenizer.json"],
        ModelType::Tdt => &["encoder-model.onnx", "decoder_joint-model.onnx", "vocab.txt"],
        ModelType::Eou => &["encoder.onnx", "decoder_joint.onnx", "tokenizer.json"],
        ModelType::Nemotron => &["encoder.onnx", "decoder_joint.onnx", "tokenizer.model"],
        ModelType::Unified => &["encoder.onnx", "decoder_joint.onnx", "vocab.txt"],
        _ => &[],
    }
}

#[derive(Debug, Clone)]
pub struct ModelInfo {
    pub path: PathBuf,
    pub kind: ModelType,
    pub files: Vec<String>,
    pub missing: Vec<String>,
    pub manifest_id: Option<String>,
}

impl ModelInfo {
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path.to_string_lossy(),
            "type": self.kind.as_str(),
            "files": self.files,
            "missing": self.missing,
            "id": self.manifest_id,
            "valid": self.missing.is_empty(),
        })
    }
}

/// Inspect a model directory without loading weights.
pub fn inspect(path: &Path, requested: ModelType) -> Result<ModelInfo> {
    if !path.exists() {
        return Err(CliError::model_with_details(
            format!("model directory \"{}\" does not exist", path.display()),
            json!({"path": path.to_string_lossy(), "reason": "missing"}),
        ));
    }
    if !path.is_dir() {
        return Err(CliError::model_with_details(
            format!("--model \"{}\" is not a directory", path.display()),
            json!({"path": path.to_string_lossy(), "reason": "not_a_directory"}),
        ));
    }
    let detected = detect(path);
    let kind = match (requested, detected) {
        (ModelType::Auto, Some(kind)) => kind,
        (ModelType::Auto, None) => {
            return Err(CliError::model_with_details(
                format!(
                    "--model \"{}\" does not contain a recognisable Parakeet ONNX layout",
                    path.display()
                ),
                json!({"path": path.to_string_lossy(), "reason": "unrecognised_layout"}),
            ))
        }
        (requested, Some(detected)) if requested != detected => {
            return Err(CliError::model_with_details(
                format!(
                    "--model-type {} does not match the files in \"{}\" (detected {})",
                    requested.as_str(),
                    path.display(),
                    detected.as_str()
                ),
                json!({"path": path.to_string_lossy(), "requested": requested.as_str(), "detected": detected.as_str()}),
            ))
        }
        (requested, _) => requested,
    };
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            if entry.path().is_file() {
                if let Some(name) = entry.file_name().to_str() {
                    files.push(name.to_string());
                }
            }
        }
    }
    files.sort();
    let missing: Vec<String> = required_files(kind)
        .iter()
        .filter(|name| !has(path, name) && !file_present_by_family(path, kind, name))
        .map(|name| name.to_string())
        .collect();
    let manifest_id = std::fs::read_to_string(path.join("manifest.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("id").and_then(Value::as_str).map(str::to_string));
    Ok(ModelInfo { path: path.to_path_buf(), kind, files, missing, manifest_id })
}

/// A quantised export may stand in for the full precision name of the same graph.
fn file_present_by_family(dir: &Path, kind: ModelType, required: &str) -> bool {
    let substitutions: &[(&str, &[&str])] = match kind {
        ModelType::Tdt => &[
            ("encoder-model.onnx", &["encoder-model.onnx", "encoder-model.int8.onnx", "encoder-model.fp16.onnx"]),
            ("decoder_joint-model.onnx", &["decoder_joint-model.onnx", "decoder_joint-model.int8.onnx", "decoder_joint-model.fp16.onnx"]),
        ],
        ModelType::Ctc => &[("model.onnx", &["model.onnx", "model.int8.onnx", "model.fp16.onnx"])],
        _ => &[],
    };
    substitutions
        .iter()
        .find(|(name, _)| *name == required)
        .map(|(_, candidates)| candidates.iter().any(|candidate| has(dir, candidate)))
        .unwrap_or(false)
}

pub fn validate(path: &Path, requested: ModelType) -> Result<ModelInfo> {
    let info = inspect(path, requested)?;
    if !info.missing.is_empty() {
        return Err(CliError::model_with_details(
            format!(
                "--model \"{}\" is missing required files: {}",
                path.display(),
                info.missing.join(", ")
            ),
            json!({"path": path.to_string_lossy(), "missing": info.missing, "type": info.kind.as_str()}),
        ));
    }
    Ok(info)
}
