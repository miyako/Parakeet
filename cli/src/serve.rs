//! `serve`: live JSONL event stream from a microphone or a file.
//!
//! The event loop owns all mutable state; capture runs on its own callback and
//! control commands arrive on stdin as JSON lines.

use crate::args::ParsedArgs;
use crate::audio::{self, BlockResampler, SegmentationParams, SegmentEvent, Segmenter, Utterance};
use crate::capture;
use crate::commands;
use crate::config::{Options, Source, Strategy, Vad};
use crate::engine::{Capabilities, Engine, Transcript};
use crate::error::{CliError, LogLevel, Result};
use crate::protocol::{fields, Kind, Writer};
use crossbeam_channel::{bounded, unbounded, Receiver, RecvTimeoutError, Sender};
use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Control {
    Pause,
    Resume,
    Flush,
    Stats,
    Stop,
}

fn control_reader(sender: Sender<Control>) {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let command = parsed
            .get("cmd")
            .or_else(|| parsed.get("command"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let control = match command {
            "pause" => Control::Pause,
            "resume" => Control::Resume,
            "flush" => Control::Flush,
            "get_stats" | "getStats" => Control::Stats,
            "stop" | "terminate" => Control::Stop,
            _ => continue,
        };
        if sender.send(control).is_err() {
            break;
        }
    }
    let _ = sender.send(Control::Stop);
}

struct Stats {
    audio_samples: u64,
    processed_samples: u64,
    started: Instant,
}

impl Stats {
    fn new() -> Self {
        Self { audio_samples: 0, processed_samples: 0, started: Instant::now() }
    }

    fn to_json(&self, rate: u32) -> Value {
        let audio_seconds = self.audio_samples as f64 / f64::from(rate);
        let processed_seconds = self.processed_samples as f64 / 16_000.0;
        let wall = self.started.elapsed().as_secs_f64();
        let rtf = if audio_seconds > 0.0 { processed_seconds.max(wall.min(processed_seconds.max(wall))) / audio_seconds } else { 0.0 };
        json!({
            "audioSeconds": (audio_seconds * 1000.0).round() / 1000.0,
            "processedSeconds": (processed_seconds * 1000.0).round() / 1000.0,
            "rtf": (rtf * 1000.0).round() / 1000.0,
        })
    }
}

struct Session {
    writer: Writer,
    id: String,
    next_utterance: u64,
    transcript: String,
    audio_rate: u32,
    language: String,
    stats: Stats,
}

impl Session {
    fn utterance_id(&mut self) -> String {
        let id = format!("utt-{:06}", self.next_utterance);
        self.next_utterance += 1;
        id
    }

    fn emit_final(&mut self, id: &str, t0: u64, t1: u64, text: &str, tokens: Value) -> Result<()> {
        if !text.trim().is_empty() {
            if !self.transcript.is_empty() {
                self.transcript.push(' ');
            }
            self.transcript.push_str(text.trim());
        }
        self.writer.emit(
            &Kind::Final,
            &self.id,
            fields(vec![
                ("id", Value::from(id)),
                ("t0", Value::from(t0)),
                ("t1", Value::from(t1)),
                ("text", Value::from(text.trim())),
                ("language", Value::from(self.language.clone())),
                ("isFinal", Value::from(true)),
                ("durationMs", Value::from(t1.saturating_sub(t0))),
                ("speakerId", Value::Null),
                ("tokens", tokens),
            ]),
        )
    }

    fn emit_stats(&mut self) -> Result<()> {
        let payload = self.stats.to_json(self.audio_rate);
        let mut map = serde_json::Map::new();
        if let Value::Object(entries) = payload {
            map = entries;
        }
        self.writer.emit(&Kind::Stats, &self.id, map)
    }
}

pub fn run(parsed: &ParsedArgs) -> Result<i32> {
    let options = Options::from_args(parsed)?;
    if options.source == Source::Stdin {
        return Err(CliError::unsupported_option(
            "--source stdin is not supported; raw PCM needs explicit framing",
        ));
    }
    if options.source == Source::File && options.input.is_none() {
        return Err(CliError::arguments(
            "--source file needs --input <file.wav>",
        ));
    }
    let directory = commands::resolve_model(&options)?;
    let kind = commands::resolve_kind(&options, &directory)?;
    Engine::check_timestamps(kind, options.timestamps)?;
    let capabilities = capabilities_for(kind);
    let mut engine = Engine::load(&directory, kind, options.backend, options.threads)?;
    validate_strategy(&options, capabilities)?;

    let writer = Writer::stdout();
    let mut session = Session {
        writer,
        id: uuid::Uuid::new_v4().to_string(),
        next_utterance: 1,
        transcript: String::new(),
        audio_rate: audio::TARGET_RATE,
        language: options.language.clone(),
        stats: Stats::new(),
    };
    session.writer.emit(
        &Kind::Ready,
        &session.id,
        fields(vec![
            ("version", Value::from(crate::CLI_VERSION)),
            ("model", Value::from(directory.to_string_lossy().to_string())),
            ("modelType", Value::from(kind.as_str())),
            ("language", Value::from(options.language.clone())),
            ("backend", Value::from(options.backend.as_str())),
            ("source", Value::from(options.source.as_str())),
            (
                "capabilities",
                json!({
                    "streaming": capabilities.streaming,
                    "offline": capabilities.offline,
                    "words": capabilities.words,
                    "sentences": capabilities.sentences,
                    "partials": options.partial_interval_ms > 0,
                }),
            ),
        ]),
    )?;

    let (control_sender, control_receiver) = unbounded();
    std::thread::spawn(move || control_reader(control_sender));

    match options.source {
        Source::File => serve_file(&options, &mut engine, &mut session, control_receiver),
        Source::Mic => serve_mic(&options, &mut engine, &mut session, control_receiver),
        Source::Stdin => unreachable!("stdin is rejected above"),
    }
}

fn capabilities_for(kind: crate::config::ModelType) -> Capabilities {
    use crate::config::ModelType::*;
    match kind {
        Ctc => Capabilities { streaming: false, offline: true, words: true, sentences: false },
        Tdt => Capabilities { streaming: false, offline: true, words: true, sentences: true },
        Unified => Capabilities { streaming: true, offline: true, words: true, sentences: true },
        Eou | Nemotron => Capabilities { streaming: true, offline: false, words: false, sentences: false },
        _ => Capabilities { streaming: false, offline: true, words: false, sentences: false },
    }
}

fn validate_strategy(options: &Options, capabilities: Capabilities) -> Result<()> {
    match options.strategy {
        Strategy::NativeStream if !capabilities.streaming => Err(CliError::unsupported_option(
            "--strategy native-stream needs a streaming model; this model is offline only",
        )),
        Strategy::VadUtterance if options.vad == Vad::Off => Err(CliError::unsupported_option(
            "--strategy vad-utterance needs --vad energy or auto",
        )),
        Strategy::Auto if !capabilities.streaming && options.vad == Vad::Off => {
            Err(CliError::unsupported_option(
                "this model cannot stream and --vad off leaves no segmentation strategy",
            ))
        }
        _ => Ok(()),
    }
}

fn use_streaming(options: &Options, capabilities: Capabilities) -> bool {
    match options.strategy {
        Strategy::NativeStream => true,
        Strategy::VadUtterance | Strategy::OfflineChunked => false,
        Strategy::Auto => capabilities.streaming,
    }
}

struct LiveState {
    rate: u32,
    channels: u16,
    segmenter: Option<Segmenter>,
    resampler: BlockResampler,
    stream_buffer: Vec<f32>,
    utterance_id: Option<String>,
    utterance_t0: u64,
    utterance_text: String,
    partial_timer: Instant,
    stats_timer: Instant,
    paused: bool,
    finished: usize,
}

impl LiveState {
    fn new(options: &Options, rate: u32, channels: u16, streaming: bool) -> Self {
        let segmenter = if streaming && options.strategy == Strategy::NativeStream {
            None
        } else {
            Some(Segmenter::new(SegmentationParams {
                threshold_db: options.vad_threshold_db,
                margin_db: options.vad_margin_db,
                hangover_ms: options.vad_hangover_ms,
                pre_roll_ms: options.pre_roll_ms,
                min_utterance_ms: options.min_utterance_ms,
                max_utterance_ms: options.max_utterance_ms,
                rate,
            }))
        };
        Self {
            rate,
            channels,
            segmenter,
            resampler: BlockResampler::new(rate, audio::TARGET_RATE),
            stream_buffer: Vec::new(),
            utterance_id: None,
            utterance_t0: 0,
            utterance_text: String::new(),
            partial_timer: Instant::now(),
            stats_timer: Instant::now(),
            paused: false,
            finished: 0,
        }
    }
}

fn feed(
    options: &Options,
    session: &mut Session,
    engine: &mut Engine,
    state: &mut LiveState,
    block: &[f32],
) -> Result<()> {
    if state.paused {
        return Ok(());
    }
    let mono = audio::mixdown(block, state.channels);
    session.stats.audio_samples += mono.len() as u64;
    let streaming = use_streaming(options, engine.capabilities());
    if streaming {
        let converted = state.resampler.push(&mono);
        state.stream_buffer.extend_from_slice(&converted);
        session.stats.processed_samples += converted.len() as u64;
        let chunk = engine.chunk_samples().max(1_600);
        while state.stream_buffer.len() >= chunk {
            let piece: Vec<f32> = state.stream_buffer.drain(..chunk).collect();
            if state.utterance_id.is_none() {
                let id = session.utterance_id();
                let t0 = ((session.stats.audio_samples as f64 / f64::from(session.audio_rate)) * 1000.0) as u64;
                session.writer.emit(
                    &Kind::Speech,
                    &session.id,
                    fields(vec![
                        ("state", Value::from("started")),
                        ("id", Value::from(id.clone())),
                        ("t0", Value::from(t0)),
                    ]),
                )?;
                state.utterance_id = Some(id);
                state.utterance_t0 = t0;
            }
            let (delta, eou) = engine.push(&piece)?;
            if !delta.is_empty() {
                state.utterance_text.push_str(&delta);
                if options.partial_interval_ms > 0
                    && state.partial_timer.elapsed() >= Duration::from_millis(u64::from(options.partial_interval_ms))
                {
                    emit_partial(options, session, state)?;
                    state.partial_timer = Instant::now();
                }
            }
            if eou && !state.utterance_text.trim().is_empty() {
                close_utterance(options, session, state)?;
            }
        }
    } else {
        let mut events: Vec<(SegmentEvent, Option<Utterance>)> = Vec::new();
        if let Some(segmenter) = state.segmenter.as_mut() {
            segmenter.push(&mono, &mut events);
        }
        for (event, utterance) in events {
            match event {
                SegmentEvent::Started => {
                    let id = session.utterance_id();
                    let t0 = utterance_start_hint(state, session);
                    session.writer.emit(
                        &Kind::Speech,
                        &session.id,
                        fields(vec![
                            ("state", Value::from("started")),
                            ("id", Value::from(id.clone())),
                            ("t0", Value::from(t0)),
                        ]),
                    )?;
                    state.utterance_id = Some(id);
                    state.utterance_t0 = t0;
                }
                SegmentEvent::Finished => {
                    if let Some(utterance) = utterance {
                        emit_utterance(options, session, engine, state, &utterance)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn utterance_start_hint(state: &LiveState, session: &Session) -> u64 {
    if let Some(id) = &state.utterance_id {
        let _ = id;
        return state.utterance_t0;
    }
    ((session.stats.audio_samples as f64 / f64::from(session.audio_rate)) * 1000.0) as u64
}

fn emit_utterance(
    _options: &Options,
    session: &mut Session,
    engine: &mut Engine,
    state: &mut LiveState,
    utterance: &Utterance,
) -> Result<()> {
    let mono = audio::mixdown(&utterance.samples, 1);
    let samples = audio::resample(&mono, state.rate, audio::TARGET_RATE);
    let transcript: Transcript = engine.transcribe(&samples, crate::config::Timestamps::None)?;
    session.stats.processed_samples += samples.len() as u64;
    let id = state
        .utterance_id
        .clone()
        .unwrap_or_else(|| format!("utt-{:06}", session.next_utterance));
    let tokens = json!([]);
    session.emit_final(&id, utterance.start_ms, utterance.end_ms, &transcript.text, tokens)?;
    state.finished += 1;
    state.utterance_id = None;
    state.utterance_text.clear();
    Ok(())
}

fn emit_partial(options: &Options, session: &mut Session, state: &mut LiveState) -> Result<()> {
    if let Some(id) = state.utterance_id.clone() {
        let t1 = ((session.stats.audio_samples as f64 / f64::from(session.audio_rate)) * 1000.0) as u64;
        let text = state.utterance_text.trim().to_string();
        session.writer.emit(
            &Kind::Partial,
            &session.id,
            fields(vec![
                ("id", Value::from(id)),
                ("t0", Value::from(state.utterance_t0)),
                ("t1", Value::from(t1)),
                ("text", Value::from(text)),
                ("language", Value::from(options.language.clone())),
                ("isFinal", Value::from(false)),
            ]),
        )?;
    }
    Ok(())
}

fn close_utterance(options: &Options, session: &mut Session, state: &mut LiveState) -> Result<()> {
    let Some(id) = state.utterance_id.clone() else {
        return Ok(());
    };
    let text = state.utterance_text.trim().to_string();
    let t1 = ((session.stats.audio_samples as f64 / f64::from(session.audio_rate)) * 1000.0) as u64;
    session.emit_final(&id, state.utterance_t0, t1, &text, json!([]))?;
    let _ = options;
    state.finished += 1;
    state.utterance_id = None;
    state.utterance_text.clear();
    Ok(())
}

fn emit_stopped(session: &mut Session, reason: &str) -> Result<()> {
    let audio_seconds = session.stats.audio_samples as f64 / f64::from(session.audio_rate);
    let wall_seconds = session.stats.started.elapsed().as_secs_f64();
    session.writer.emit(
        &Kind::Stopped,
        &session.id,
        fields(vec![
            ("reason", Value::from(reason)),
            ("audioSeconds", Value::from((audio_seconds * 1000.0).round() / 1000.0)),
            ("wallSeconds", Value::from((wall_seconds * 1000.0).round() / 1000.0)),
            ("transcript", Value::from(session.transcript.clone())),
        ]),
    )
}

fn finish(options: &Options, session: &mut Session, engine: &mut Engine, state: &mut LiveState) -> Result<()> {
    if use_streaming(options, engine.capabilities()) {
        let tail = engine.flush_stream()?;
        if !tail.is_empty() {
            state.utterance_text.push_str(&tail);
        }
        if !state.utterance_text.trim().is_empty() {
            close_utterance(options, session, state)?;
        }
    } else if let Some(segmenter) = state.segmenter.as_mut() {
        if let Some(utterance) = segmenter.flush() {
            emit_utterance(options, session, engine, state, &utterance)?;
        }
    }
    Ok(())
}

fn serve_file(
    options: &Options,
    engine: &mut Engine,
    session: &mut Session,
    controls: Receiver<Control>,
) -> Result<i32> {
    let input = options
        .input
        .clone()
        .ok_or_else(|| CliError::arguments("--source file needs --input <file.wav>"))?;
    let decoded = audio::decode_wav(&input)?;
    session.audio_rate = decoded.rate;
    let rate = decoded.rate;
    let mut state = LiveState::new(options, rate, 1, use_streaming(options, engine.capabilities()));
    let mono = audio::mixdown(&decoded.samples, decoded.channels);
    let block = 4_800usize.max((u64::from(rate) / 10) as usize);
    for chunk in mono.chunks(block) {
        if crate::signals::interrupted() {
            finish(options, session, engine, &mut state)?;
            emit_stopped(session, "interrupted")?;
            return Err(CliError::Interrupted);
        }
        while let Ok(control) = controls.try_recv() {
            if let Some(reason) = apply_control(&control, options, session, engine, &mut state)? {
                finish(options, session, engine, &mut state)?;
                emit_stopped(session, &reason)?;
                return Ok(crate::error::EXIT_OK);
            }
        }
        feed(options, session, engine, &mut state, chunk)?;
    }
    finish(options, session, engine, &mut state)?;
    emit_stopped(session, "end_of_input")?;
    Ok(crate::error::EXIT_OK)
}

fn apply_control(
    control: &Control,
    options: &Options,
    session: &mut Session,
    engine: &mut Engine,
    state: &mut LiveState,
) -> Result<Option<String>> {
    match control {
        Control::Pause => {
            state.paused = true;
            session
                .writer
                .emit(&Kind::Status, &session.id, fields(vec![("state", Value::from("paused"))]))?;
            Ok(None)
        }
        Control::Resume => {
            state.paused = false;
            session
                .writer
                .emit(&Kind::Status, &session.id, fields(vec![("state", Value::from("running"))]))?;
            Ok(None)
        }
        Control::Stats => {
            session.emit_stats()?;
            Ok(None)
        }
        Control::Flush => {
            if use_streaming(options, engine.capabilities()) {
                let tail = engine.flush_stream()?;
                if !tail.is_empty() {
                    state.utterance_text.push_str(&tail);
                }
                if !state.utterance_text.trim().is_empty() {
                    close_utterance(options, session, state)?;
                }
                engine.reset_stream();
            } else if let Some(segmenter) = state.segmenter.as_mut() {
                if let Some(utterance) = segmenter.flush() {
                    emit_utterance(options, session, engine, state, &utterance)?;
                }
            }
            session
                .writer
                .emit(&Kind::Status, &session.id, fields(vec![("state", Value::from("flushed"))]))?;
            Ok(None)
        }
        Control::Stop => Ok(Some("stopped_by_command".to_string())),
    }
}

fn serve_mic(
    options: &Options,
    engine: &mut Engine,
    session: &mut Session,
    controls: Receiver<Control>,
) -> Result<i32> {
    let (sender, receiver): (Sender<Vec<f32>>, Receiver<Vec<f32>>) = bounded(64);
    let overflow = Arc::new(AtomicU64::new(0));
    let paused = Arc::new(AtomicBool::new(false));
    let capture = capture::start(&options.device, sender, Arc::clone(&overflow), Arc::clone(&paused))?;
    let rate = capture.rate;
    session.audio_rate = rate;
    crate::diagnostic!(
        options.log_level,
        LogLevel::Info,
        "capturing from \"{}\" at {} Hz, {} channel(s)",
        capture.name,
        capture.rate,
        capture.channels
    );
    let channels = capture.channels;
    let mut state = LiveState::new(options, rate, channels, use_streaming(options, engine.capabilities()));
    let mut capture = Some(capture);
    let mut interrupted = false;
    let stats_interval = Duration::from_millis(u64::from(options.stats_interval_ms));
    loop {
        let mut stop_reason: Option<String> = None;
        while let Ok(control) = controls.try_recv() {
            if let Some(reason) = apply_control(&control, options, session, engine, &mut state)? {
                stop_reason = Some(reason);
                break;
            }
            if matches!(control, Control::Pause) {
                if let Some(active) = capture.as_ref() {
                    active.pause();
                    paused.store(true, Ordering::Relaxed);
                }
            }
            if matches!(control, Control::Resume) {
                if let Some(active) = capture.as_ref() {
                    active.resume();
                    paused.store(false, Ordering::Relaxed);
                }
            }
        }
        if stop_reason.is_none() && crate::signals::interrupted() {
            stop_reason = Some("interrupted".to_string());
            interrupted = true;
        }
        if stop_reason.is_some() {
            break;
        }
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(block) => {
                if block.is_empty() {
                    crate::diagnostic!(options.log_level, LogLevel::Warn, "audio capture stopped unexpectedly");
                    session.writer.emit(
                        &Kind::Error,
                        &session.id,
                        fields(vec![
                            ("code", Value::from("capture_error")),
                            ("message", Value::from("audio capture stopped unexpectedly")),
                            ("fatal", Value::from(true)),
                        ]),
                    )?;
                    stop_reason = Some("capture_error".to_string());
                } else {
                    feed(options, session, engine, &mut state, &block)?;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                stop_reason = Some("capture_closed".to_string());
            }
        }
        if options.stats_interval_ms > 0 && state.stats_timer.elapsed() >= stats_interval {
            session.emit_stats()?;
            state.stats_timer = Instant::now();
        }
        let dropped = overflow.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            session.writer.emit(
                &Kind::Warning,
                &session.id,
                fields(vec![
                    ("code", Value::from("audio_overflow")),
                    ("message", Value::from(format!("dropped {dropped} frames because inference fell behind"))),
                ]),
            )?;
        }
        if let Some(reason) = stop_reason {
            drop(capture.take());
            finish(options, session, engine, &mut state)?;
            emit_stopped(session, &reason)?;
            if interrupted {
                return Err(CliError::Interrupted);
            }
            return Ok(crate::error::EXIT_OK);
        }
    }
    drop(capture.take());
    finish(options, session, engine, &mut state)?;
    emit_stopped(session, "stopped_by_command")?;
    Ok(crate::error::EXIT_OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Backend, Diarization, Format, Timestamps, Vad};

    fn options(strategy: Strategy, vad: Vad) -> Options {
        Options {
            model: None,
            model_id: None,
            model_type: crate::config::ModelType::Auto,
            source: Source::Mic,
            input: None,
            language: "auto".to_string(),
            backend: Backend::Auto,
            device: "default".to_string(),
            threads: 0,
            timestamps: Timestamps::None,
            diarization: Diarization::Off,
            strategy,
            chunk_ms: None,
            vad,
            vad_threshold_db: -45.0,
            vad_margin_db: 10.0,
            vad_hangover_ms: 600,
            pre_roll_ms: 300,
            min_utterance_ms: 200,
            max_utterance_ms: 20_000,
            partial_interval_ms: 0,
            max_queue_ms: 5_000,
            stats_interval_ms: 0,
            format: Format::Json,
            output: None,
            cache_dir: std::path::PathBuf::from("/tmp/parakeet-test"),
            offline: false,
            overwrite: false,
            load: false,
            log_level: LogLevel::Warn,
        }
    }

    const OFFLINE: Capabilities = Capabilities { streaming: false, offline: true, words: true, sentences: true };
    const STREAMING: Capabilities = Capabilities { streaming: true, offline: false, words: false, sentences: false };

    #[test]
    fn native_stream_needs_a_streaming_model() {
        let error = validate_strategy(&options(Strategy::NativeStream, Vad::Auto), OFFLINE).unwrap_err();
        assert!(error.to_string().contains("native-stream"), "{error}");
    }

    #[test]
    fn vad_strategy_needs_vad() {
        let error = validate_strategy(&options(Strategy::VadUtterance, Vad::Off), STREAMING).unwrap_err();
        assert!(error.to_string().contains("vad"), "{error}");
    }

    #[test]
    fn auto_prefers_streaming_when_the_model_streams() {
        assert!(use_streaming(&options(Strategy::Auto, Vad::Auto), STREAMING));
        assert!(!use_streaming(&options(Strategy::Auto, Vad::Auto), OFFLINE));
        assert!(!use_streaming(&options(Strategy::VadUtterance, Vad::Energy), STREAMING));
    }
}
