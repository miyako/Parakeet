//! The versioned NDJSON event envelope written on stdout by `serve`.
//!
//! stdout carries nothing but complete JSON objects, one per line, each flushed
//! immediately. Diagnostics never reach stdout.

use crate::error::{CliError, Result};
use chrono::{Local, SecondsFormat};
use serde_json::{Map, Value};
use std::io::{self, BufWriter, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const PROTOCOL: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Ready,
    Status,
    Speech,
    Partial,
    Final,
    /// Reserved by the protocol: emitted only by a diarizing adapter, and this
    /// build ships none, so the variant exists for callers that decode events.
    #[allow(dead_code)]
    Speaker,
    Stats,
    Warning,
    Error,
    Stopped,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Status => "status",
            Self::Speech => "speech",
            Self::Partial => "partial",
            Self::Final => "final",
            Self::Speaker => "speaker",
            Self::Stats => "stats",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Stopped => "stopped",
        }
    }
}

pub fn timestamp_now() -> String {
    Local::now().to_rfc3339_opts(SecondsFormat::Millis, false)
}

/// Serialised event writer with strictly increasing sequence numbers.
pub struct Writer {
    sink: Mutex<Box<dyn Write + Send>>,
    sequence: AtomicU64,
}

impl Writer {
    pub fn stdout() -> Self {
        Self {
            sink: Mutex::new(Box::new(BufWriter::new(io::stdout()))),
            sequence: AtomicU64::new(0),
        }
    }

    /// Test seam: write events to any sink instead of stdout.
    #[cfg(test)]
    pub fn to_sink(sink: Box<dyn Write + Send>) -> Self {
        Self {
            sink: Mutex::new(sink),
            sequence: AtomicU64::new(0),
        }
    }

    #[cfg(test)]
    pub fn to_file(path: &std::path::Path) -> Self {
        let file = std::fs::File::create(path).expect("create event sink");
        Self::to_sink(Box::new(file))
    }

    pub fn next_sequence(&self) -> u64 {
        self.sequence.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Write one event. `seq` is allocated by `next_sequence` so callers that
    /// need an ordered pair (partial followed by final) can reserve numbers.
    pub fn write_event(
        &self,
        kind: &Kind,
        session: &str,
        seq: u64,
        fields: Map<String, Value>,
    ) -> Result<()> {
        let mut envelope = Map::new();
        envelope.insert("protocol".into(), Value::from(PROTOCOL));
        envelope.insert("kind".into(), Value::from(kind.as_str()));
        envelope.insert("seq".into(), Value::from(seq));
        envelope.insert("session".into(), Value::from(session));
        envelope.insert("timestamp".into(), Value::from(timestamp_now()));
        for (key, value) in fields {
            envelope.insert(key, value);
        }
        let mut line = serde_json::to_string(&Value::Object(envelope))
            .map_err(|error| CliError::inference(format!("could not serialise an event: {error}")))?;
        line.push('\n');
        let mut sink = self
            .sink
            .lock()
            .map_err(|_| CliError::inference("the event writer was poisoned"))?;
        sink.write_all(line.as_bytes())
            .and_then(|()| sink.flush())
            .map_err(|error| CliError::output(format!("could not write to stdout: {error}")))
    }

    pub fn emit(&self, kind: &Kind, session: &str, fields: Map<String, Value>) -> Result<()> {
        let seq = self.next_sequence();
        self.write_event(kind, session, seq, fields)
    }
}

pub fn fields(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    map
}

/// One-shot machine readable result used by the non-`serve` commands.
pub fn print_json(value: &Value) -> Result<()> {
    let line = serde_json::to_string(value)
        .map_err(|error| CliError::output(format!("could not serialise output: {error}")))?;
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    handle
        .write_all(format!("{line}\n").as_bytes())
        .and_then(|()| handle.flush())
        .map_err(|error| CliError::output(format!("could not write to stdout: {error}")))
}

/// Write one-shot output to a file or stdout honouring `--overwrite`.
pub fn write_output(path: Option<&std::path::Path>, contents: &str, overwrite: bool) -> Result<()> {
    match path {
        None => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            handle
                .write_all(contents.as_bytes())
                .and_then(|()| handle.flush())
                .map_err(|error| CliError::output(format!("could not write to stdout: {error}")))
        }
        Some(path) => {
            if path.exists() && !overwrite {
                return Err(CliError::output(format!(
                    "output file \"{}\" already exists; pass --overwrite to replace it",
                    path.display()
                )));
            }
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        CliError::output(format!(
                            "could not create output folder \"{}\": {error}",
                            parent.display()
                        ))
                    })?;
                }
            }
            std::fs::write(path, contents).map_err(|error| {
                CliError::output(format!(
                    "could not write output file \"{}\": {error}",
                    path.display()
                ))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_carries_protocol_kind_seq_and_session() {
        let dir = std::env::temp_dir().join(format!("parakeet-events-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.ndjson");
        let writer = Writer::to_file(&path);
        writer
            .emit(&Kind::Status, "session-1", fields(vec![("state", Value::from("running"))]))
            .unwrap();
        drop(writer);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(text.ends_with('\n'));
        let value: Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!(value["protocol"], Value::from(1));
        assert_eq!(value["kind"], Value::from("status"));
        assert_eq!(value["seq"], Value::from(1));
        assert_eq!(value["session"], Value::from("session-1"));
        assert_eq!(value["state"], Value::from("running"));
        assert!(value["timestamp"].as_str().unwrap().len() > 10);
    }

    #[test]
    fn sequence_numbers_are_strictly_increasing() {
        let writer = Writer::stdout();
        assert_eq!(writer.next_sequence(), 1);
        assert_eq!(writer.next_sequence(), 2);
    }

    #[test]
    fn refusing_to_overwrite_existing_output() {
        let dir = std::env::temp_dir().join(format!("parakeet-protocol-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.txt");
        std::fs::write(&path, "keep").unwrap();
        let error = write_output(Some(&path), "new", false).unwrap_err();
        assert!(error.to_string().contains("--overwrite"), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep");
        write_output(Some(&path), "new", true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
