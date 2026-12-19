//! Error taxonomy, exit codes and the single JSON error envelope.
//!
//! Every failure the CLI reports to a caller is one JSON object on stderr:
//! `{"protocol":1,"error":{"code":"...","message":"..."}}`. Diagnostics that
//! are not machine meaningful go to stderr as free text, never to stdout.

use serde_json::{json, Value};
use std::io::Write;

pub const EXIT_OK: i32 = 0;
pub const EXIT_ARGUMENTS: i32 = 2;
pub const EXIT_MODEL: i32 = 3;
pub const EXIT_AUDIO: i32 = 4;
pub const EXIT_INFERENCE: i32 = 5;
pub const EXIT_NETWORK: i32 = 6;
pub const EXIT_OUTPUT: i32 = 7;
pub const EXIT_INTERRUPTED: i32 = 130;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    /// Invalid arguments, unknown commands.
    #[error("{message}")]
    Arguments { message: String },
    /// A well formed option or option combination the selected adapter cannot honour.
    #[error("{message}")]
    UnsupportedOption { message: String },
    /// Model missing, malformed, mismatched or unable to hold the requested options.
    #[error("{message}")]
    Model { message: String, details: Option<Value> },
    /// Audio decoding, device, capture or permission failure.
    #[error("{message}")]
    Audio { message: String },
    /// Inference or protocol failure.
    #[error("{message}")]
    Inference { message: String },
    /// Download or network failure.
    #[error("{message}")]
    Network { message: String },
    /// Output file or stream failure.
    #[error("{message}")]
    Output { message: String },
    /// Aborted by a stop request or an interrupt.
    #[error("interrupted")]
    Interrupted,
}

impl CliError {
    pub fn arguments(message: impl Into<String>) -> Self {
        Self::Arguments { message: message.into() }
    }

    pub fn unsupported_option(message: impl Into<String>) -> Self {
        Self::UnsupportedOption { message: message.into() }
    }

    pub fn model(message: impl Into<String>) -> Self {
        Self::Model { message: message.into(), details: None }
    }

    pub fn model_with_details(message: impl Into<String>, details: Value) -> Self {
        Self::Model { message: message.into(), details: Some(details) }
    }

    pub fn audio(message: impl Into<String>) -> Self {
        Self::Audio { message: message.into() }
    }

    pub fn inference(message: impl Into<String>) -> Self {
        Self::Inference { message: message.into() }
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::Network { message: message.into() }
    }

    pub fn output(message: impl Into<String>) -> Self {
        Self::Output { message: message.into() }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Arguments { .. } => "invalid_arguments",
            Self::UnsupportedOption { .. } => "unsupported_option",
            Self::Model { .. } => "model_error",
            Self::Audio { .. } => "audio_error",
            Self::Inference { .. } => "inference_error",
            Self::Network { .. } => "network_error",
            Self::Output { .. } => "output_error",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Arguments { .. } | Self::UnsupportedOption { .. } => EXIT_ARGUMENTS,
            Self::Model { .. } => EXIT_MODEL,
            Self::Audio { .. } => EXIT_AUDIO,
            Self::Inference { .. } => EXIT_INFERENCE,
            Self::Network { .. } => EXIT_NETWORK,
            Self::Output { .. } => EXIT_OUTPUT,
            Self::Interrupted => EXIT_INTERRUPTED,
        }
    }

    pub fn to_envelope(&self) -> Value {
        let mut error = json!({
            "code": self.code(),
            "message": self.to_string(),
        });
        if let Self::Model { details: Some(details), .. } = self {
            error["details"] = details.clone();
        }
        json!({"protocol": 1, "error": error})
    }

    /// Report the failure as one JSON line on stderr and terminate with its status.
    pub fn exit(&self) -> ! {
        let line = format!("{}\n", self.to_envelope());
        {
            let stderr = std::io::stderr();
            let mut handle = stderr.lock();
            let _ = handle.write_all(line.as_bytes());
            let _ = handle.flush();
        }
        std::process::exit(self.exit_code());
    }
}

pub type Result<T> = std::result::Result<T, CliError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "error" => Some(Self::Error),
            "warn" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

/// Diagnostics that respect the configured level: `diagnostic!(current, level, ...)`.
#[macro_export]
macro_rules! diagnostic {
    ($current:expr, $level:expr, $($arg:tt)*) => {
        if $current >= $level {
            eprintln!("[{}] {}", $level.as_str(), format!($($arg)*));
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_follow_the_contract() {
        assert_eq!(CliError::arguments("x").exit_code(), 2);
        assert_eq!(CliError::unsupported_option("x").exit_code(), 2);
        assert_eq!(CliError::model("x").exit_code(), 3);
        assert_eq!(CliError::audio("x").exit_code(), 4);
        assert_eq!(CliError::inference("x").exit_code(), 5);
        assert_eq!(CliError::network("x").exit_code(), 6);
        assert_eq!(CliError::output("x").exit_code(), 7);
        assert_eq!(CliError::Interrupted.exit_code(), 130);
    }

    #[test]
    fn envelope_carries_protocol_and_code() {
        let value = CliError::model_with_details("bad", json!({"path": "/m"})).to_envelope();
        assert_eq!(value["protocol"], json!(1));
        assert_eq!(value["error"]["code"], json!("model_error"));
        assert_eq!(value["error"]["details"]["path"], json!("/m"));
    }
}
