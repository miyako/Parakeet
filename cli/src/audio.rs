//! Audio decoding, channel mixdown, resampling and utterance segmentation.
//!
//! Parakeet expects 16 kHz mono audio. Everything else is converted here, before
//! any model sees it, so an audio format problem can never be mistaken for a
//! model problem.

use crate::error::{CliError, Result};
use std::path::Path;

pub const TARGET_RATE: u32 = 16_000;
pub const FRAME_MS: u32 = 20;

#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub samples: Vec<f32>,
    pub rate: u32,
    pub channels: u16,
}

impl AudioBuffer {
    pub fn duration_ms(&self) -> u64 {
        if self.rate == 0 || self.channels == 0 {
            return 0;
        }
        (self.samples.len() as u64 * 1000) / (u64::from(self.rate) * u64::from(self.channels))
    }

    pub fn into_mono_16k(self) -> Vec<f32> {
        let mono = mixdown(&self.samples, self.channels);
        resample(&mono, self.rate, TARGET_RATE)
    }
}

pub fn mixdown(samples: &[f32], channels: u16) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let channels = usize::from(channels);
    samples
        .chunks(channels)
        .map(|chunk| chunk.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Decode a WAV file into interleaved float samples in [-1, 1].
pub fn decode_wav(path: &Path) -> Result<AudioBuffer> {
    let reader = hound::WavReader::open(path).map_err(|error| {
        CliError::audio(format!(
            "could not read --input \"{}\": {error}",
            path.display()
        ))
    })?;
    let spec = reader.spec();
    if spec.channels == 0 || spec.sample_rate == 0 {
        return Err(CliError::audio(format!(
            "--input \"{}\" has an unsupported WAV header",
            path.display()
        )));
    }
    if spec.channels > 8 {
        return Err(CliError::audio(format!(
            "--input \"{}\" has {} channels; at most 8 are supported",
            path.display(),
            spec.channels
        )));
    }
    let samples = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => read_float(reader)?,
        (hound::SampleFormat::Int, 8) => read_int(reader, 8)?,
        (hound::SampleFormat::Int, 16) => read_int(reader, 16)?,
        (hound::SampleFormat::Int, 24) => read_int(reader, 24)?,
        (hound::SampleFormat::Int, 32) => read_int(reader, 32)?,
        (format, bits) => {
            return Err(CliError::audio(format!(
                "--input \"{}\" uses {bits}-bit {format:?} samples, which is not supported",
                path.display()
            )))
        }
    };
    if samples.is_empty() {
        return Err(CliError::audio(format!(
            "--input \"{}\" contains no audio frames",
            path.display()
        )));
    }
    Ok(AudioBuffer { samples, rate: spec.sample_rate, channels: spec.channels })
}

fn read_float(mut reader: hound::WavReader<std::io::BufReader<std::fs::File>>) -> Result<Vec<f32>> {
    reader
        .samples::<f32>()
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| CliError::audio(format!("could not decode float samples: {error}")))
}

fn read_int(
    mut reader: hound::WavReader<std::io::BufReader<std::fs::File>>,
    bits: u16,
) -> Result<Vec<f32>> {
    let scale = 1.0f32 / (1i64 << (bits - 1)) as f32;
    match bits {
        8 => reader
            .samples::<i8>()
            .map(|sample| sample.map(|value| (value as f32 + 128.0) / 128.0 - 1.0))
            .collect::<std::result::Result<Vec<_>, _>>(),
        _ => reader
            .samples::<i32>()
            .map(|sample| sample.map(|value| value as f32 * scale))
            .collect::<std::result::Result<Vec<_>, _>>(),
    }
    .map_err(|error| CliError::audio(format!("could not decode {bits}-bit samples: {error}")))
}

/// Windowed-sinc resampling. Enough quality for speech recognition and no
/// platform dependency beyond `libm`.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() || from == 0 || to == 0 {
        return input.to_vec();
    }
    let ratio = f64::from(to) / f64::from(from);
    let output_len = ((input.len() as f64) * ratio).round() as usize;
    let half_width = 16usize;
    let cutoff = ratio.min(1.0) * 0.95;
    let mut output = Vec::with_capacity(output_len);
    for index in 0..output_len {
        let position = index as f64 / ratio;
        let centre = position.floor();
        let mut accumulator = 0.0f64;
        let mut weight_sum = 0.0f64;
        let start = centre as isize - half_width as isize + 1;
        let end = centre as isize + half_width as isize;
        for tap in start..=end {
            if tap < 0 || tap as usize >= input.len() {
                continue;
            }
            let distance = position - tap as f64;
            let window = if distance.abs() >= half_width as f64 {
                0.0
            } else {
                0.5 + 0.5 * (std::f64::consts::PI * distance / half_width as f64).cos()
            };
            let argument = std::f64::consts::PI * distance * cutoff;
            let sinc = if argument.abs() < 1e-12 { 1.0 } else { argument.sin() / argument };
            let weight = sinc * window;
            accumulator += f64::from(input[tap as usize]) * weight;
            weight_sum += weight;
        }
        output.push(if weight_sum.abs() > 1e-12 {
            (accumulator / weight_sum) as f32
        } else {
            0.0
        });
    }
    output
}

/// Streaming resampler: keeps a small context so block boundaries do not
/// produce clicks.
pub struct BlockResampler {
    from: u32,
    to: u32,
    context: Vec<f32>,
}

impl BlockResampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { from, to, context: Vec::new() }
    }

    pub fn push(&mut self, block: &[f32]) -> Vec<f32> {
        if self.from == self.to || block.is_empty() {
            return block.to_vec();
        }
        let mut combined = Vec::with_capacity(self.context.len() + block.len());
        combined.extend_from_slice(&self.context);
        combined.extend_from_slice(block);
        let output = resample(&combined, self.from, self.to);
        let skipped = ((self.context.len() as f64) * f64::from(self.to) / f64::from(self.from)).round() as usize;
        let keep = 16usize.min(block.len());
        self.context = block[block.len() - keep..].to_vec();
        output.into_iter().skip(skipped).collect()
    }
}

pub fn dbfs(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return -120.0;
    }
    let sum: f64 = frame.iter().map(|sample| f64::from(*sample) * f64::from(*sample)).sum();
    let rms = (sum / frame.len() as f64).sqrt();
    if rms <= 1e-9 {
        return -120.0;
    }
    (20.0 * rms.log10()) as f32
}

#[derive(Debug, Clone, Copy)]
pub struct SegmentationParams {
    pub threshold_db: f32,
    pub margin_db: f32,
    pub hangover_ms: u32,
    pub pre_roll_ms: u32,
    pub min_utterance_ms: u32,
    pub max_utterance_ms: u32,
    pub rate: u32,
}

impl Default for SegmentationParams {
    fn default() -> Self {
        Self {
            threshold_db: -45.0,
            margin_db: 10.0,
            hangover_ms: 600,
            pre_roll_ms: 300,
            min_utterance_ms: 200,
            max_utterance_ms: 20_000,
            rate: TARGET_RATE,
        }
    }
}

#[derive(Debug)]
pub struct Utterance {
    pub start_ms: u64,
    pub end_ms: u64,
    pub samples: Vec<f32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SegmentEvent {
    Started,
    Finished,
}

/// Energy based segmentation into complete utterances.
///
/// The detector is intentionally simple and predictable: a frame is speech when
/// its level is above `threshold_db`, and speech ends after `hangover_ms` of
/// frames below `threshold_db - margin_db`.
pub struct Segmenter {
    params: SegmentationParams,
    frame_len: usize,
    frame: Vec<f32>,
    frames_seen: u64,
    pre_roll: Vec<f32>,
    pre_roll_len: usize,
    current: Vec<f32>,
    current_start_sample: u64,
    in_speech: bool,
    silence_frames: u32,
    hangover_frames: u32,
    min_frames: u32,
    max_frames: u32,
    pre_roll_frames: u32,
}

impl Segmenter {
    pub fn new(params: SegmentationParams) -> Self {
        let frame_len = ((u64::from(params.rate) * u64::from(FRAME_MS)) / 1000) as usize;
        let frames_for = |ms: u32| -> u32 {
            if frame_len == 0 {
                1
            } else {
                ((u64::from(params.rate) * u64::from(ms)) / (1000 * frame_len as u64)) as u32
            }
        };
        Self {
            frame_len,
            frame: Vec::with_capacity(frame_len),
            frames_seen: 0,
            pre_roll: Vec::new(),
            pre_roll_len: frames_for(params.pre_roll_ms) as usize * frame_len,
            current: Vec::new(),
            current_start_sample: 0,
            in_speech: false,
            silence_frames: 0,
            hangover_frames: frames_for(params.hangover_ms),
            min_frames: frames_for(params.min_utterance_ms),
            max_frames: frames_for(params.max_utterance_ms).max(1),
            pre_roll_frames: frames_for(params.pre_roll_ms),
            params,
        }
    }

    /// Feed mono 16 kHz samples; returns every event produced by this call.
    pub fn push(&mut self, samples: &[f32], events: &mut Vec<(SegmentEvent, Option<Utterance>)>) {
        for sample in samples {
            self.frame.push(*sample);
            if self.frame.len() < self.frame_len {
                continue;
            }
            let frame = std::mem::take(&mut self.frame);
            self.frames_seen += 1;
            let level = dbfs(&frame);
            let speaking = level > self.params.threshold_db;
            let quiet = level < self.params.threshold_db - self.params.margin_db;
            if speaking {
                self.silence_frames = 0;
            } else if quiet {
                self.silence_frames += 1;
            }
            if !self.in_speech {
                self.pre_roll.extend_from_slice(&frame);
                let overflow = self.pre_roll.len().saturating_sub(self.pre_roll_len.max(self.frame_len * 4));
                if overflow > 0 {
                    self.pre_roll.drain(0..overflow);
                }
                if speaking {
                    self.in_speech = true;
                    self.current = std::mem::take(&mut self.pre_roll);
                    let frames_in_buffer = self.current.len() / self.frame_len;
                    let frames_total = self.frames_seen;
                    let buffered = frames_in_buffer as u64;
                    let utterance_frames = buffered.min(self.pre_roll_frames as u64 + 1);
                    let start_frame = frames_total.saturating_sub(utterance_frames);
                    self.current_start_sample = start_frame * self.frame_len as u64;
                    events.push((SegmentEvent::Started, None));
                }
            } else {
                self.current.extend_from_slice(&frame);
                let silent_run = self.silence_frames >= self.hangover_frames;
                let too_long = (self.current.len() / self.frame_len) as u32 >= self.max_frames;
                if silent_run || too_long {
                    if let Some(utterance) = self.finish() {
                        events.push((SegmentEvent::Finished, Some(utterance)));
                    }
                }
            }
        }
    }

    fn finish(&mut self) -> Option<Utterance> {
        self.in_speech = false;
        self.silence_frames = 0;
        self.pre_roll.clear();
        let samples = std::mem::take(&mut self.current);
        let frames = (samples.len() / self.frame_len) as u32;
        if frames < self.min_frames {
            return None;
        }
        let start_samples = self.current_start_sample;
        let end_samples = start_samples + samples.len() as u64;
        let rate = u64::from(self.params.rate);
        Some(Utterance {
            start_ms: start_samples * 1000 / rate,
            end_ms: end_samples * 1000 / rate,
            samples,
        })
    }

    /// Close a pending utterance at end of stream.
    pub fn flush(&mut self) -> Option<Utterance> {
        if !self.in_speech {
            return None;
        }
        self.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f32, ms: u32, amplitude: f32) -> Vec<f32> {
        let count = (u64::from(rate) * u64::from(ms) / 1000) as usize;
        (0..count)
            .map(|index| {
                amplitude
                    * (2.0 * std::f32::consts::PI * hz * index as f32 / rate as f32).sin()
            })
            .collect()
    }

    #[test]
    fn mixdown_averages_channels() {
        let interleaved = vec![1.0, 0.0, 0.5, 0.5];
        assert_eq!(mixdown(&interleaved, 2), vec![0.5, 0.5]);
        assert_eq!(mixdown(&interleaved, 1), interleaved);
    }

    #[test]
    fn resample_halves_length_and_preserves_level() {
        let input = tone(48_000, 440.0, 200, 0.5);
        let output = resample(&input, 48_000, 16_000);
        assert_eq!(output.len(), input.len() / 3);
        let peak = output.iter().fold(0.0f32, |acc, value| acc.max(value.abs()));
        assert!((peak - 0.5).abs() < 0.08, "peak {peak}");
    }

    #[test]
    fn resample_is_identity_at_the_same_rate() {
        let input = tone(16_000, 440.0, 50, 0.2);
        assert_eq!(resample(&input, 16_000, 16_000), input);
    }

    #[test]
    fn block_resampler_matches_one_shot_output_length() {
        let input = tone(48_000, 300.0, 400, 0.3);
        let one_shot = resample(&input, 48_000, 16_000);
        let mut resampler = BlockResampler::new(48_000, 16_000);
        let mut streamed = Vec::new();
        for block in input.chunks(4_800) {
            streamed.extend(resampler.push(block));
        }
        let difference = (one_shot.len() as i64 - streamed.len() as i64).abs();
        assert!(difference <= 4, "one shot {} streamed {}", one_shot.len(), streamed.len());
        let peak = streamed.iter().fold(0.0f32, |acc, value| acc.max(value.abs()));
        assert!((peak - 0.3).abs() < 0.1, "peak {peak}");
    }

    #[test]
    fn dbfs_of_silence_is_the_floor() {
        assert_eq!(dbfs(&[0.0; 320]), -120.0);
        let full = dbfs(&[1.0; 320]);
        assert!(full.abs() < 0.01, "{full}");
    }

    #[test]
    fn segmenter_emits_one_utterance_for_a_speech_burst() {
        let params = SegmentationParams::default();
        let mut segmenter = Segmenter::new(params);
        let mut events = Vec::new();
        let silence = vec![0.0f32; 16_000];
        segmenter.push(&silence, &mut events);
        assert!(events.is_empty());
        let speech = tone(16_000, 220.0, 800, 0.4);
        segmenter.push(&speech, &mut events);
        assert!(events.iter().any(|(event, _)| *event == SegmentEvent::Started));
        segmenter.push(&vec![0.0f32; 16_000], &mut events);
        let utterances: Vec<&Utterance> = events
            .iter()
            .filter_map(|(event, utterance)| {
                if *event == SegmentEvent::Finished {
                    utterance.as_ref()
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(utterances.len(), 1);
        assert!(utterances[0].samples.len() >= 16_000 * 8 / 10);
        assert!(utterances[0].end_ms > utterances[0].start_ms);
    }

    #[test]
    fn segmenter_splits_a_long_utterance_at_the_maximum() {
        let params = SegmentationParams { max_utterance_ms: 500, min_utterance_ms: 100, ..Default::default() };
        let mut segmenter = Segmenter::new(params);
        let mut events = Vec::new();
        let speech = tone(16_000, 220.0, 2_000, 0.4);
        segmenter.push(&speech, &mut events);
        let finished = events
            .iter()
            .filter(|(event, _)| *event == SegmentEvent::Finished)
            .count();
        assert!(finished >= 3, "finished {finished}");
    }
}
