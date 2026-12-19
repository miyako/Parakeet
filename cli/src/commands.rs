//! One-shot commands. Every command writes machine readable JSON on stdout and
//! diagnostics on stderr.

use crate::args::{Command, ParsedArgs};
use crate::capture;
use crate::config::{self, Format, ModelType, Options, Source, Timestamps};
use crate::download;
use crate::engine::{self, Engine, Transcript};
use crate::error::{CliError, Result};
use crate::model::{self, Variant};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const DEFAULT_MODEL_ID: &str = "nvidia/parakeet-tdt-0.6b-v3";

pub fn version_payload() -> Value {
    json!({
        "protocol": 1,
        "version": crate::CLI_VERSION,
        "cli": "parakeet-cli",
        "defaultModel": DEFAULT_MODEL_ID,
        "parakeet-rs": "0.5.0",
        "onnxruntime": crate::runtime::VERSION,
    })
}

pub fn run(command: Command, parsed: &ParsedArgs) -> Result<i32> {
    match command {
        Command::Version => {
            crate::protocol::print_json(&version_payload())?;
            Ok(crate::error::EXIT_OK)
        }
        Command::Help => {
            print!("{}", crate::args::HELP);
            Ok(crate::error::EXIT_OK)
        }
        Command::Devices => devices(parsed),
        Command::Permission => permission(parsed),
        Command::Backends => {
            let payload = json!({"protocol": 1, "backends": engine::available_backends()});
            crate::protocol::print_json(&payload)?;
            Ok(crate::error::EXIT_OK)
        }
        Command::ModelsList => models_list(parsed),
        Command::ModelsInfo => models_info(parsed),
        Command::ModelsValidate => models_validate(parsed),
        Command::ModelsDownload => models_download(parsed),
        Command::Check => check(parsed),
        Command::Transcribe => transcribe(parsed),
        Command::Serve => crate::serve::run(parsed),
        Command::Doctor => doctor(parsed),
    }
}

fn models_list(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let cache = options.cache_dir.clone();
    let models: Vec<Value> = model::REGISTRY
        .iter()
        .map(|entry| {
            let directory = config::model_dir(&cache, entry.id);
            let installed = directory.join("manifest.json").is_file();
            json!({
                "id": entry.id,
                "family": entry.family,
                "adapter": entry.adapter,
                "mode": entry.mode,
                "languages": entry.languages,
                "timestamps": entry.timestamps,
                "speakers": entry.speakers,
                "status": entry.status,
                "requiredFiles": entry.required_files,
                "installed": installed,
                "path": if installed { Value::from(directory.to_string_lossy()) } else { Value::Null },
                "notes": entry.notes,
            })
        })
        .collect();
    let payload = json!({
        "protocol": 1,
        "cacheDir": cache.to_string_lossy(),
        "models": models,
    });
    crate::protocol::print_json(&payload)?;
    Ok(crate::error::EXIT_OK)
}

/// Resolve the model directory from `--model`, `--model-id` or the default.
pub fn resolve_model(options: &Options) -> Result<PathBuf> {
    if let Some(path) = &options.model {
        if !config::is_absolute_existing_model(path) {
            return Err(CliError::model_with_details(
                format!("--model \"{}\" is not an existing directory", path.display()),
                json!({"path": path.to_string_lossy(), "reason": "not_a_directory"}),
            ));
        }
        return Ok(path.clone());
    }
    let id = options.model_id.clone().unwrap_or_else(|| DEFAULT_MODEL_ID.to_string());
    let directory = config::model_dir(&options.cache_dir, &id);
    if !directory.is_dir() {
        return Err(CliError::model_with_details(
            format!(
                "model \"{id}\" is not installed in \"{}\"; run `parakeet-cli models download --model-id {id}`",
                options.cache_dir.display()
            ),
            json!({"id": id, "cacheDir": options.cache_dir.to_string_lossy(), "reason": "not_installed"}),
        ));
    }
    Ok(directory)
}

pub fn resolve_kind(options: &Options, directory: &Path) -> Result<ModelType> {
    let info = model::validate(directory, options.model_type)?;
    Ok(info.kind)
}

fn models_info(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let payload = match (&options.model, &options.model_id) {
        (Some(_), _) => {
            let directory = resolve_model(&options)?;
            let info = model::inspect(&directory, options.model_type)?;
            json!({"protocol": 1, "source": "path", "model": info.to_json()})
        }
        (None, Some(id)) => {
            let entry = model::entry(id).ok_or_else(|| {
                CliError::model(format!("unknown model id \"{id}\""))
            })?;
            let directory = config::model_dir(&options.cache_dir, id);
            let installed = directory.join("manifest.json").is_file();
            let mut model_json = json!({
                "id": entry.id,
                "family": entry.family,
                "adapter": entry.adapter,
                "mode": entry.mode,
                "languages": entry.languages,
                "timestamps": entry.timestamps,
                "speakers": entry.speakers,
                "status": entry.status,
                "requiredFiles": entry.required_files,
                "notes": entry.notes,
                "installed": installed,
                "path": if installed { Value::from(directory.to_string_lossy()) } else { Value::Null },
            });
            if let Some(source) = &entry.source {
                model_json["source"] = json!({
                    "repository": source.repository,
                    "revision": source.revision,
                    "fp32": source.fp32,
                    "fp16": source.fp16,
                    "int8": source.int8,
                });
            }
            json!({"protocol": 1, "source": "registry", "model": model_json})
        }
        (None, None) => {
            return Err(CliError::arguments(
                "models info needs --model <folder> or --model-id <id>",
            ))
        }
    };
    crate::protocol::print_json(&payload)?;
    Ok(crate::error::EXIT_OK)
}

fn models_validate(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let directory = resolve_model(&options)?;
    let info = model::inspect(&directory, options.model_type)?;
    let valid = info.missing.is_empty();
    let payload = json!({
        "protocol": 1,
        "model": info.to_json(),
        "valid": valid,
    });
    crate::protocol::print_json(&payload)?;
    Ok(if valid { 0 } else { 1 })
}

fn models_download(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let id = parsed
        .get("id")
        .or(options.model_id.as_deref())
        .ok_or_else(|| CliError::arguments("models download needs --id <repository>"))?
        .to_string();
    let variant_text = parsed.get("variant").unwrap_or("fp32");
    let variant = Variant::parse(variant_text).ok_or_else(|| {
        CliError::arguments(format!(
            "invalid value \"{variant_text}\" for --variant: variant must be one of fp32, fp16, int8"
        ))
    })?;
    let request = download::Request::from_parts(
        &id,
        variant,
        &options.cache_dir,
        parsed.get("endpoint"),
        options.offline,
        options.overwrite,
        options.log_level,
    );
    let payload = download::download(&request)?;
    crate::protocol::print_json(&payload)?;
    Ok(crate::error::EXIT_OK)
}

fn devices(parsed: &ParsedArgs) -> Result<i32> {
    let devices = capture::list_devices()?;
    let payload = json!({
        "protocol": 1,
        "platform": capture::platform_name(),
        "devices": devices.iter().map(|device| device.to_json()).collect::<Vec<_>>(),
    });
    crate::protocol::print_json(&payload)?;
    let _ = parsed;
    Ok(crate::error::EXIT_OK)
}

fn permission(parsed: &ParsedArgs) -> Result<i32> {
    let request = parsed.has("request");
    let status = if request {
        capture::request_permission()
    } else {
        capture::permission_status()
    };
    let payload = json!({
        "protocol": 1,
        "platform": capture::platform_name(),
        "status": status.as_str(),
        "canRequest": status.can_request(),
        "requested": request,
        "hint": match status {
            capture::Microphone::Denied | capture::Microphone::Restricted => {
                "Allow microphone access for this application in the system privacy settings, then try again."
            }
            capture::Microphone::NotDetermined => {
                "Run `parakeet-cli permission --request` to show the system prompt."
            }
            capture::Microphone::Granted => "Microphone access is available.",
            capture::Microphone::Unknown => {
                "This platform does not expose a queryable microphone permission; capture is the probe."
            }
        },
    });
    crate::protocol::print_json(&payload)?;
    Ok(crate::error::EXIT_OK)
}

fn check(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let mut checks: Vec<Value> = Vec::new();
    let mut ok = true;

    let directory = match resolve_model(&options) {
        Ok(directory) => {
            checks.push(json!({"name": "model_path", "status": "passed", "detail": directory.to_string_lossy()}));
            Some(directory)
        }
        Err(error) => {
            checks.push(json!({"name": "model_path", "status": "failed", "detail": error.to_string()}));
            ok = false;
            None
        }
    };

    let mut kind = options.model_type;
    if let Some(directory) = &directory {
        match model::inspect(directory, options.model_type) {
            Ok(info) => {
                kind = info.kind;
                if info.missing.is_empty() {
                    checks.push(json!({"name": "model_files", "status": "passed", "detail": info.kind.as_str()}));
                } else {
                    ok = false;
                    checks.push(json!({
                        "name": "model_files",
                        "status": "failed",
                        "detail": format!("missing {}", info.missing.join(", ")),
                    }));
                }
            }
            Err(error) => {
                ok = false;
                checks.push(json!({"name": "model_files", "status": "failed", "detail": error.to_string()}));
            }
        }
    }

    if options.load {
        if let Some(directory) = &directory {
            match Engine::load(directory, kind, options.backend, options.threads) {
                Ok(engine) => checks.push(json!({
                    "name": "model_load",
                    "status": "passed",
                    "detail": engine.to_json(directory),
                })),
                Err(error) => {
                    ok = false;
                    checks.push(json!({"name": "model_load", "status": "failed", "detail": error.to_string()}));
                }
            }
        }
    } else {
        checks.push(json!({"name": "model_load", "status": "not_run", "detail": "pass --load to load the model"}));
    }

    if options.source == Source::Mic || options.source == Source::File {
        match capture::permission_status() {
            capture::Microphone::Granted => {
                checks.push(json!({"name": "microphone_permission", "status": "passed", "detail": "granted"}))
            }
            capture::Microphone::NotDetermined => checks.push(json!({
                "name": "microphone_permission",
                "status": "not_run",
                "detail": "run `parakeet-cli permission --request`",
            })),
            other => {
                if options.source == Source::Mic {
                    ok = false;
                }
                checks.push(json!({
                    "name": "microphone_permission",
                    "status": if options.source == Source::Mic { "failed" } else { "not_run" },
                    "detail": other.as_str(),
                }))
            }
        }
    }

    let payload = json!({"protocol": 1, "ok": ok, "checks": checks});
    crate::protocol::print_json(&payload)?;
    Ok(if ok { 0 } else { 1 })
}

fn doctor(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let cache = options.cache_dir.clone();
    let installed: Vec<Value> = model::REGISTRY
        .iter()
        .filter(|entry| config::model_dir(&cache, entry.id).join("manifest.json").is_file())
        .map(|entry| Value::from(entry.id))
        .collect();
    let payload = json!({
        "protocol": 1,
        "cli": version_payload(),
        "platform": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "family": std::env::consts::FAMILY,
        },
        "cacheDir": cache.to_string_lossy(),
        "modelsDir": options.models_dir().to_string_lossy(),
        "installedModels": installed,
        "microphone": capture::permission_status().as_str(),
        "devices": capture::list_devices().map(|list| list.len()).unwrap_or(0),
        "backends": engine::available_backends(),
        "options": options.to_json(),
    });
    crate::protocol::print_json(&payload)?;
    Ok(crate::error::EXIT_OK)
}

pub fn format_transcript(transcript: &Transcript, format: Format) -> Result<String> {
    match format {
        Format::Text => Ok(format!("{}\n", transcript.text)),
        Format::Json => {
            let mut payload = transcript.to_json(true);
            payload["protocol"] = json!(1);
            Ok(format!("{payload}\n"))
        }
        Format::Jsonl => Ok(format!(
            "{}\n",
            json!({"protocol": 1, "text": transcript.text, "tokens": transcript.tokens.len()})
        )),
        Format::Srt => {
            if transcript.tokens.is_empty() {
                return Err(CliError::unsupported_option(
                    "--format srt needs --timestamps words, which this model produces",
                ));
            }
            Ok(subtitles(transcript, true))
        }
        Format::Vtt => {
            if transcript.tokens.is_empty() {
                return Err(CliError::unsupported_option(
                    "--format vtt needs --timestamps words, which this model produces",
                ));
            }
            Ok(subtitles(transcript, false))
        }
    }
}

fn stamp(milliseconds: u64, vtt: bool) -> String {
    let hours = milliseconds / 3_600_000;
    let minutes = (milliseconds / 60_000) % 60;
    let seconds = (milliseconds / 1_000) % 60;
    let millis = milliseconds % 1_000;
    let separator = if vtt { '.' } else { ',' };
    format!("{hours:02}:{minutes:02}:{seconds:02}{separator}{millis:03}")
}

fn subtitles(transcript: &Transcript, vtt: bool) -> String {
    const MAX_LINE_MS: u64 = 6_000;
    const MAX_LINE_TOKENS: usize = 6;
    let mut output = String::new();
    if vtt {
        output.push_str("WEBVTT\n\n");
    }
    let mut lines: Vec<(u64, u64, String)> = Vec::new();
    let mut current: Vec<&crate::engine::Token> = Vec::new();
    let mut window_start = transcript.tokens.first().map(|token| token.start_ms).unwrap_or(0);
    for token in &transcript.tokens {
        current.push(token);
        let end_ms = token.end_ms;
        let too_long = end_ms.saturating_sub(window_start) >= MAX_LINE_MS;
        let ends_sentence = token.text.trim_end().ends_with(['.', '!', '?']);
        let long_enough = current.len() >= MAX_LINE_TOKENS;
        if too_long || (ends_sentence && long_enough && current.len() >= 3) {
            let text = current
                .iter()
                .map(|token| token.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
            lines.push((window_start, end_ms, text));
            current.clear();
            window_start = end_ms;
        }
    }
    if !current.is_empty() {
        let end_ms = current.last().map(|token| token.end_ms).unwrap_or(window_start);
        let text = current
            .iter()
            .map(|token| token.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        lines.push((window_start, end_ms, text));
    }
    for (index, (start, end, text)) in lines.into_iter().enumerate() {
        output.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index + 1,
            stamp(start, vtt),
            stamp(end, vtt),
            text
        ));
    }
    output
}

fn transcribe(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    let input = options.input.clone().ok_or_else(|| {
        CliError::arguments("transcribe needs --input <file.wav>; use serve for live audio")
    })?;
    let directory = resolve_model(&options)?;
    let kind = resolve_kind(&options, &directory)?;
    Engine::check_timestamps(kind, options.timestamps)?;
    let audio = crate::audio::decode_wav(&input)?;
    let audio_ms = audio.duration_ms();
    let samples = audio.clone().into_mono_16k();
    if samples.is_empty() {
        return Err(CliError::audio(format!(
            "--input \"{}\" decoded to zero samples",
            input.display()
        )));
    }
    let mut engine = Engine::load(&directory, kind, options.backend, options.threads)?;
    let timestamps = if options.timestamps == Timestamps::None {
        Timestamps::None
    } else {
        options.timestamps
    };
    let started = std::time::Instant::now();
    let transcript = engine.transcribe(&samples, timestamps)?;
    let elapsed = started.elapsed().as_secs_f64();
    let rtf = if audio_ms == 0 { 0.0 } else { elapsed / (audio_ms as f64 / 1000.0) };
    crate::diagnostic!(
        options.log_level,
        crate::error::LogLevel::Info,
        "transcribed {:.2} s of audio in {:.2} s (rtf {rtf:.2})",
        audio_ms as f64 / 1000.0,
        elapsed
    );
    if transcript.text.trim().is_empty() {
        crate::diagnostic!(
            options.log_level,
            crate::error::LogLevel::Warn,
            "the model produced no text for {}",
            input.display()
        );
    }
    let body = format_transcript(&transcript, options.format)?;
    crate::protocol::write_output(options.output.as_deref(), &body, options.overwrite)?;
    Ok(crate::error::EXIT_OK)
}
