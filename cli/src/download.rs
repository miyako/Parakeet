//! Hugging Face acquisition of model files.
//!
//! Downloads are pinned to an immutable revision recorded in the registry, go
//! to a `.part` file first, and only replace the destination after the byte
//! count matches what the server announced. A manifest written last marks the
//! directory as complete; a partially downloaded directory is never reported as
//! installed.

use crate::config::model_dir;
use crate::error::{CliError, LogLevel, Result};
use crate::model::{self, Variant};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_ENDPOINT: &str = "https://huggingface.co";

pub struct Request {
    pub id: String,
    pub variant: Variant,
    pub cache_dir: PathBuf,
    pub endpoint: String,
    pub token: Option<String>,
    pub offline: bool,
    pub overwrite: bool,
    pub log_level: LogLevel,
}

fn token_from_environment() -> Option<String> {
    for name in ["HF_TOKEN", "HUGGING_FACE_HUB_TOKEN"] {
        if let Ok(value) = std::env::var(name) {
            if !value.trim().is_empty() {
                return Some(value.trim().to_string());
            }
        }
    }
    None
}

impl Request {
    pub fn from_parts(
        id: &str,
        variant: Variant,
        cache_dir: &Path,
        endpoint: Option<&str>,
        offline: bool,
        overwrite: bool,
        log_level: LogLevel,
    ) -> Self {
        Self {
            id: id.to_string(),
            variant,
            cache_dir: cache_dir.to_path_buf(),
            endpoint: endpoint
                .unwrap_or(DEFAULT_ENDPOINT)
                .trim_end_matches('/')
                .to_string(),
            token: token_from_environment(),
            offline,
            overwrite,
            log_level,
        }
    }
}

const ATTEMPTS: u32 = 4;
const CHUNK: usize = 1 << 20;
/// Large model files arrive slowly; the read timeout is per socket read, not for
/// the whole transfer.
const READ_TIMEOUT: Duration = Duration::from_secs(180);

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(READ_TIMEOUT)
        .timeout_write(READ_TIMEOUT)
        .build()
}

fn fetch(request: &Request, url: &str, agent: &ureq::Agent, range: Option<u64>) -> Result<ureq::Response> {
    let mut call = agent.get(url);
    if let Some(offset) = range {
        call = call.set("Range", &format!("bytes={offset}-"));
    }
    if let Some(token) = &request.token {
        call = call.set("Authorization", &format!("Bearer {token}"));
    }
    call.call().map_err(|error| match error {
        ureq::Error::Status(status, response) => CliError::network(format!(
            "downloading {url} failed with HTTP {status}: {}",
            response.status_text()
        )),
        ureq::Error::Transport(transport) => {
            CliError::network(format!("downloading {url} failed: {transport}"))
        }
    })
}

/// Download one file, resuming a `.part` file left by an interrupted attempt.
fn download_file(request: &Request, url: &str, destination: &Path) -> Result<u64> {
    if request.offline {
        return Err(CliError::network(format!(
            "--offline is set, refusing to download {url}"
        )));
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::output(format!("could not create \"{}\": {error}", parent.display()))
        })?;
    }
    let part = destination.with_extension("part");
    let label = destination
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let agent = agent();
    let mut attempt = 0;
    loop {
        attempt += 1;
        let resume_from = std::fs::metadata(&part).map(|meta| meta.len()).unwrap_or(0);
        let range = if resume_from > 0 { Some(resume_from) } else { None };
        let response = match fetch(request, url, &agent, range) {
            Ok(response) => response,
            Err(error) if attempt < ATTEMPTS => {
                eprintln!("[warn] {error}; retrying ({attempt}/{ATTEMPTS})");
                std::thread::sleep(Duration::from_secs(2 * u64::from(attempt)));
                continue;
            }
            Err(error) => return Err(error),
        };
        let resumed = resume_from > 0 && response.status() == 206;
        let announced = response
            .header("Content-Length")
            .and_then(|value| value.parse::<u64>().ok())
            .map(|length| if resumed { length + resume_from } else { length });
        let mut sink = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&part)
            .map_err(|error| {
                CliError::output(format!("could not open \"{}\": {error}", part.display()))
            })?;
        if !resumed {
            sink.set_len(0).map_err(|error| {
                CliError::output(format!("could not truncate \"{}\": {error}", part.display()))
            })?;
        }
        let mut written = if resumed { resume_from } else { 0 };
        let mut reader = response.into_reader();
        let mut buffer = vec![0u8; CHUNK];
        let mut failure = None;
        let mut next_report = written + 32 * CHUNK as u64;
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    if let Err(error) = sink.write_all(&buffer[..read]) {
                        failure = Some(CliError::output(format!(
                            "could not write \"{}\": {error}",
                            part.display()
                        )));
                        break;
                    }
                    written += read as u64;
                    if request.log_level >= LogLevel::Info && written >= next_report {
                        next_report = written + 32 * CHUNK as u64;
                        match announced {
                            Some(total) if total > 0 => eprintln!(
                                "[info] {label}: {:.1} MB / {:.1} MB ({:.1}%)",
                                written as f64 / 1e6,
                                total as f64 / 1e6,
                                written as f64 * 100.0 / total as f64
                            ),
                            _ => eprintln!("[info] {label}: {:.1} MB", written as f64 / 1e6),
                        }
                    }
                }
                Err(error) => {
                    failure = Some(CliError::network(format!("reading {url} failed: {error}")));
                    break;
                }
            }
        }
        if let Err(error) = sink.flush() {
            failure = Some(CliError::output(format!(
                "could not flush \"{}\": {error}",
                part.display()
            )));
        }
        drop(sink);
        if let Some(error) = failure {
            if attempt < ATTEMPTS {
                eprintln!("[warn] {error}; retrying ({attempt}/{ATTEMPTS})");
                std::thread::sleep(Duration::from_secs(2 * u64::from(attempt)));
                continue;
            }
            return Err(error);
        }
        if let Some(total) = announced {
            if total != written {
                if attempt < ATTEMPTS {
                    eprintln!(
                        "[warn] {label} stopped at {written} of {total} bytes; resuming ({attempt}/{ATTEMPTS})"
                    );
                    continue;
                }
                let _ = std::fs::remove_file(&part);
                return Err(CliError::network(format!(
                    "downloading {url} was truncated: wrote {written} of {total} bytes"
                )));
            }
        }
        std::fs::rename(&part, destination).map_err(|error| {
            CliError::output(format!(
                "could not move \"{}\" into place: {error}",
                part.display()
            ))
        })?;
        return Ok(written);
    }
}

pub fn download(request: &Request) -> Result<Value> {
    let entry = model::supported_entry(&request.id)?;
    let source = entry.source.as_ref().ok_or_else(|| {
        CliError::model(format!(
            "model \"{}\" has no published download source",
            request.id
        ))
    })?;
    let files: &[&str] = match request.variant {
        Variant::Fp32 => source.fp32,
        Variant::Fp16 => source.fp16,
        Variant::Int8 => source.int8,
    };
    if files.is_empty() {
        return Err(CliError::model(format!(
            "model \"{}\" does not publish a {} variant; try fp32",
            request.id,
            request.variant.as_str()
        )));
    }
    let destination = model_dir(&request.cache_dir, &request.id);
    let manifest_path = destination.join("manifest.json");
    if manifest_path.is_file() && !request.overwrite {
        let existing: Value = std::fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| json!({}));
        return Ok(json!({
            "protocol": 1,
            "id": request.id,
            "path": destination.to_string_lossy(),
            "variant": request.variant.as_str(),
            "repository": source.repository,
            "revision": source.revision,
            "files": existing.get("files").cloned().unwrap_or_else(|| json!([])),
            "downloaded": false,
        }));
    }
    std::fs::create_dir_all(&destination).map_err(|error| {
        CliError::output(format!(
            "could not create model folder \"{}\": {error}",
            destination.display()
        ))
    })?;
    let mut recorded = Vec::new();
    for file in files {
        let url = format!(
            "{}/{}/resolve/{}/{}{}",
            request.endpoint, source.repository, source.revision, source.prefix, file
        );
        let target = destination.join(file);
        let bytes = download_file(request, &url, &target)?;
        recorded.push(json!({"name": file, "bytes": bytes}));
    }
    let manifest = json!({
        "protocol": 1,
        "id": request.id,
        "family": entry.family,
        "adapter": entry.adapter,
        "variant": request.variant.as_str(),
        "repository": source.repository,
        "revision": source.revision,
        "files": recorded,
    });
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest)
            .map_err(|error| CliError::output(format!("could not serialise the manifest: {error}")))?,
    )
    .map_err(|error| {
        CliError::output(format!(
            "could not write \"{}\": {error}",
            manifest_path.display()
        ))
    })?;
    Ok(json!({
        "protocol": 1,
        "id": request.id,
        "path": destination.to_string_lossy(),
        "variant": request.variant.as_str(),
        "repository": source.repository,
        "revision": source.revision,
        "files": manifest["files"],
        "downloaded": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_model_is_rejected_before_any_network_access() {
        let request = Request::from_parts(
            "nvidia/does-not-exist",
            Variant::Fp32,
            Path::new("/tmp/parakeet-test-cache"),
            None,
            true,
            false,
            LogLevel::Warn,
        );
        let error = download(&request).unwrap_err();
        assert!(error.to_string().contains("unknown model id"), "{error}");
    }

    #[test]
    fn unsupported_model_is_rejected() {
        let request = Request::from_parts(
            "nvidia/multitalker-parakeet-streaming-0.6b-v1",
            Variant::Fp32,
            Path::new("/tmp/parakeet-test-cache"),
            None,
            true,
            false,
            LogLevel::Warn,
        );
        let error = download(&request).unwrap_err();
        assert!(error.to_string().contains("unsupported"), "{error}");
    }

    #[test]
    fn a_missing_variant_is_named() {
        let request = Request::from_parts(
            "nvidia/parakeet-ctc-0.6b",
            Variant::Int8,
            Path::new("/tmp/parakeet-test-cache"),
            None,
            true,
            false,
            LogLevel::Warn,
        );
        let error = download(&request).unwrap_err();
        assert!(error.to_string().contains("int8"), "{error}");
    }

    #[test]
    fn offline_mode_refuses_network_access() {
        let request = Request::from_parts(
            "nvidia/parakeet-tdt-0.6b-v3",
            Variant::Int8,
            Path::new("/tmp/parakeet-test-cache"),
            None,
            true,
            true,
            LogLevel::Warn,
        );
        let error = download(&request).unwrap_err();
        assert!(error.to_string().contains("--offline"), "{error}");
    }
}
