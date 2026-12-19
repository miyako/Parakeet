//! Microphone discovery, capture and permission reporting.
//!
//! Capture is deliberately thin: samples are converted to mono f32 at the device
//! rate and handed to the caller. Resampling to 16 kHz happens next to inference.

use crate::error::{CliError, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::Sender;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub channels: u16,
    pub rate: u32,
}

impl DeviceInfo {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "default": self.is_default,
            "channels": self.channels,
            "sampleRate": self.rate,
        })
    }
}

fn device_name(device: &cpal::Device) -> String {
    match device.description() {
        Ok(description) => description.name().to_string(),
        Err(_) => device.to_string(),
    }
}

pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_id = host
        .default_input_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let devices = host
        .input_devices()
        .map_err(|error| CliError::audio(format!("could not enumerate input devices: {error}")))?;
    let mut result = Vec::new();
    for device in devices {
        let name = device_name(&device);
        let id = match device.id() {
            Ok(id) => id.to_string(),
            Err(_) => name.clone(),
        };
        let (channels, rate) = match device.default_input_config() {
            Ok(config) => (config.channels(), config.sample_rate()),
            Err(_) => (0, 0),
        };
        let is_default = default_id.as_deref() == Some(id.as_str());
        result.push(DeviceInfo { id, name, is_default, channels, rate });
    }
    Ok(result)
}

fn select_device(id: &str) -> Result<(cpal::Device, String)> {
    let host = cpal::default_host();
    if id == "default" || id.is_empty() {
        let device = host
            .default_input_device()
            .ok_or_else(|| CliError::audio("no default audio input device is available"))?;
        let name = device_name(&device);
        return Ok((device, name));
    }
    let devices = host
        .input_devices()
        .map_err(|error| CliError::audio(format!("could not enumerate input devices: {error}")))?;
    for device in devices {
        let name = device_name(&device);
        let matches_id = device
            .id()
            .map(|candidate| candidate.to_string() == id)
            .unwrap_or(false);
        if matches_id || name == id {
            return Ok((device, name));
        }
    }
    Err(CliError::audio(format!(
        "--device \"{id}\" was not found; run `parakeet-cli devices`"
    )))
}

pub struct Capture {
    pub rate: u32,
    pub channels: u16,
    pub name: String,
    stream: cpal::Stream,
}

impl Capture {
    pub fn pause(&self) {
        let _ = self.stream.pause();
    }

    pub fn resume(&self) {
        let _ = self.stream.play();
    }
}

/// Prefer 16 kHz when the device offers it: the model wants 16 kHz, so a native
/// 16 kHz stream avoids resampling the live audio entirely.
fn preferred_config(device: &cpal::Device, sample_format: cpal::SampleFormat) -> Option<cpal::StreamConfig> {
    let ranges = device.supported_input_configs().ok()?;
    for range in ranges {
        if range.sample_format() != sample_format {
            continue;
        }
        let supports_16k = range.min_sample_rate() <= 16_000 && range.max_sample_rate() >= 16_000;
        if supports_16k && range.channels() <= 2 {
            return Some(cpal::StreamConfig {
                channels: range.channels(),
                sample_rate: 16_000,
                buffer_size: cpal::BufferSize::Default,
            });
        }
    }
    None
}

/// Start capture. Samples arrive interleaved as f32 at `Capture::rate`; the
/// stream stops when the value is dropped.
pub fn start(
    device_id: &str,
    sender: Sender<Vec<f32>>,
    overflow: Arc<AtomicU64>,
    paused: Arc<AtomicBool>,
) -> Result<Capture> {
    let (device, name) = select_device(device_id)?;
    let supported = device.default_input_config().map_err(|error| {
        CliError::audio(format!("device \"{name}\" has no usable input configuration: {error}"))
    })?;
    let sample_format = supported.sample_format();
    let config = preferred_config(&device, sample_format).unwrap_or_else(|| supported.config());
    let channels = config.channels;
    let rate = config.sample_rate;
    let sender_for_data = sender.clone();
    let error_callback = move |error: cpal::Error| {
        let _ = sender.send(Vec::new());
        eprintln!("[error] audio capture error: {error}");
    };
    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            let paused = Arc::clone(&paused);
            let overflow = Arc::clone(&overflow);
            device.build_input_stream(
                config,
                move |data: &[f32], _| {
                    if paused.load(Ordering::Relaxed) {
                        return;
                    }
                    if sender_for_data.send(data.to_vec()).is_err() {
                        overflow.fetch_add(1, Ordering::Relaxed);
                    }
                },
                error_callback,
                None,
            )
        }
        cpal::SampleFormat::I16 => {
            let paused = Arc::clone(&paused);
            device.build_input_stream(
                config,
                move |data: &[i16], _| {
                    if paused.load(Ordering::Relaxed) {
                        return;
                    }
                    let converted: Vec<f32> =
                        data.iter().map(|sample| f32::from(*sample) / 32768.0).collect();
                    let _ = sender_for_data.send(converted);
                },
                error_callback,
                None,
            )
        }
        cpal::SampleFormat::I32 => {
            let paused = Arc::clone(&paused);
            device.build_input_stream(
                config,
                move |data: &[i32], _| {
                    if paused.load(Ordering::Relaxed) {
                        return;
                    }
                    let converted: Vec<f32> = data
                        .iter()
                        .map(|sample| *sample as f32 / 2_147_483_648.0)
                        .collect();
                    let _ = sender_for_data.send(converted);
                },
                error_callback,
                None,
            )
        }
        other => {
            return Err(CliError::audio(format!(
                "device \"{name}\" reports an unsupported sample format ({other:?})"
            )))
        }
    }
    .map_err(|error| {
        CliError::audio(format!(
            "could not open device \"{name}\": {error} (microphone permission or another application may be blocking it)"
        ))
    })?;
    stream.play().map_err(|error| {
        CliError::audio(format!("could not start capture on \"{name}\": {error}"))
    })?;
    Ok(Capture { rate, channels, name, stream })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Microphone {
    Granted,
    Denied,
    Restricted,
    NotDetermined,
    Unknown,
}

impl Microphone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Restricted => "restricted",
            Self::NotDetermined => "not_determined",
            Self::Unknown => "unknown",
        }
    }

    pub fn can_request(self) -> bool {
        matches!(self, Self::NotDetermined)
    }
}

pub fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        std::env::consts::OS
    }
}

#[cfg(target_os = "macos")]
mod permission {
    use super::Microphone;
    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use std::sync::mpsc;
    use std::time::Duration;

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeAudio: *const AnyObject;
    }

    fn capture_device_class() -> Option<&'static AnyClass> {
        AnyClass::get(c"AVCaptureDevice")
    }

    fn audio_media_type() -> *const AnyObject {
        unsafe { AVMediaTypeAudio }
    }

    pub fn status() -> Microphone {
        let Some(class) = capture_device_class() else {
            return Microphone::Unknown;
        };
        let code: isize = unsafe { msg_send![class, authorizationStatusForMediaType: audio_media_type()] };
        match code {
            0 => Microphone::NotDetermined,
            1 => Microphone::Restricted,
            2 => Microphone::Denied,
            3 => Microphone::Granted,
            _ => Microphone::Unknown,
        }
    }

    pub fn request() -> Microphone {
        let current = status();
        if current != Microphone::NotDetermined {
            return current;
        }
        let Some(class) = capture_device_class() else {
            return Microphone::Unknown;
        };
        let (sender, receiver) = mpsc::channel::<bool>();
        let block = RcBlock::new(move |granted: Bool| {
            let _ = sender.send(granted.as_bool());
        });
        unsafe {
            let _: () = msg_send![
                class,
                requestAccessForMediaType: audio_media_type(),
                completionHandler: &*block
            ];
        }
        match receiver.recv_timeout(Duration::from_secs(120)) {
            Ok(true) => Microphone::Granted,
            Ok(false) => Microphone::Denied,
            Err(_) => status(),
        }
    }
}

#[cfg(target_os = "windows")]
mod permission {
    use super::Microphone;

    pub fn status() -> Microphone {
        // Windows exposes microphone privacy through packaged capabilities, not
        // a queryable per-application API, so opening the device is the probe.
        Microphone::Unknown
    }

    pub fn request() -> Microphone {
        match super::list_devices() {
            Ok(devices) if devices.is_empty() => Microphone::Denied,
            _ => Microphone::Unknown,
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod permission {
    use super::Microphone;

    pub fn status() -> Microphone {
        Microphone::Unknown
    }

    pub fn request() -> Microphone {
        Microphone::Unknown
    }
}

pub fn permission_status() -> Microphone {
    permission::status()
}

pub fn request_permission() -> Microphone {
    permission::request()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_labels_are_stable() {
        assert_eq!(Microphone::Granted.as_str(), "granted");
        assert_eq!(Microphone::NotDetermined.as_str(), "not_determined");
        assert!(Microphone::NotDetermined.can_request());
        assert!(!Microphone::Denied.can_request());
    }

    #[test]
    fn platform_is_named() {
        assert!(["macOS", "Windows", "linux", "freebsd"].contains(&platform_name()));
    }

    #[test]
    fn unknown_device_is_named_in_the_error() {
        let error = select_device("parakeet-definitely-missing-device").unwrap_err();
        assert!(error.to_string().contains("parakeet-definitely-missing-device"), "{error}");
    }
}
