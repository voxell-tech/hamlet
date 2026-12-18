//! Dictation: the microphone in, transcripts out, on two threads.
//!
//! The capture thread owns the microphone. It resamples the audio to
//! 16 kHz, reports its level, and cuts it into segments by voice
//! activity. The transcription thread runs each finished segment
//! through whisper. Both end when the [`Dictation`] is dropped, after
//! the transcription of the segment in flight.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::error::Error;
use crate::level::{self, Meter};
use crate::mic::Mic;
use crate::resample::Resampler;
use crate::segment::{
    self, SegmentEvent, Segmenter, SegmenterConfig,
};
use crate::text;
use crate::transcriber::Transcriber;

/// Blocks the microphone's callback may queue ahead of the capture
/// thread.
const QUEUED_BLOCKS: usize = 512;
/// Exact zeros for this long, from a microphone that has opened, are
/// a missing permission.
const SILENT_MIC: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Default)]
pub struct Config {
    /// The microphone's name ([`crate::mic::list_inputs`]); the
    /// system's default when `None` or not connected.
    pub input: Option<String>,
    /// Terms whisper should spell right, most recent first
    /// ([`text::vocabulary_prompt`]).
    pub vocabulary: Vec<String>,
    pub segmenter: SegmenterConfig,
}

/// What a [`Dictation`] reports.
#[derive(Debug)]
pub enum Event {
    /// The microphone's smoothed level, 0..1, about 30 times a
    /// second.
    Level(f32),
    /// Speech began.
    SpeechStarted,
    /// The words of a segment. Never empty.
    Transcript(String),
    /// The microphone delivers only zeros: on macOS, the app lacks
    /// microphone permission.
    MicSilent,
    /// A transcription failed; the dictation goes on.
    Failed(Error),
}

/// A running dictation: dropping it stops the microphone. The
/// [`Event`] receiver ends once the last transcription is sent.
pub struct Dictation {
    stop: Arc<AtomicBool>,
    device: String,
}

impl Dictation {
    /// Opens the microphone and starts the threads; returns once the
    /// microphone is open.
    pub fn start(
        config: Config,
        transcriber: Transcriber,
    ) -> Result<(Dictation, Receiver<Event>), Error> {
        let stop = Arc::new(AtomicBool::new(false));
        let (events_tx, events_rx) = mpsc::channel();
        let (segments_tx, segments_rx) = mpsc::channel::<Vec<f32>>();
        let (opened_tx, opened_rx) = mpsc::channel();

        let prompt = text::vocabulary_prompt(&config.vocabulary);
        let transcribe_events = events_tx.clone();
        std::thread::Builder::new()
            .name("dictation-transcribe".into())
            .spawn(move || {
                transcribe_loop(
                    &transcriber,
                    &prompt,
                    segments_rx,
                    transcribe_events,
                );
            })
            .map_err(Error::Thread)?;

        let capture_stop = stop.clone();
        std::thread::Builder::new()
            .name("dictation-capture".into())
            .spawn(move || {
                capture_loop(
                    config,
                    &capture_stop,
                    opened_tx,
                    segments_tx,
                    events_tx,
                );
            })
            .map_err(Error::Thread)?;

        let device = match opened_rx.recv() {
            Ok(Ok(device)) => device,
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err(Error::CaptureEnded),
        };
        Ok((Dictation { stop, device }, events_rx))
    }

    /// The name of the microphone in use.
    pub fn device(&self) -> &str {
        &self.device
    }

    /// Stops the microphone; speech under way is still transcribed.
    pub fn stop(self) {}
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn transcribe_loop(
    transcriber: &Transcriber,
    prompt: &str,
    segments: Receiver<Vec<f32>>,
    events: Sender<Event>,
) {
    for audio in segments {
        let event = match transcriber.transcribe(&audio, prompt) {
            Ok(text) if text.is_empty() => continue,
            Ok(text) => Event::Transcript(text),
            Err(e) => Event::Failed(e),
        };
        if events.send(event).is_err() {
            return;
        }
    }
}

fn capture_loop(
    config: Config,
    stop: &AtomicBool,
    opened: Sender<Result<String, Error>>,
    segments: Sender<Vec<f32>>,
    events: Sender<Event>,
) {
    let (blocks_tx, blocks_rx) = mpsc::sync_channel(QUEUED_BLOCKS);
    // Kept here: the stream may not be `Send`.
    let mic = match Mic::open(config.input.as_deref(), blocks_tx) {
        Ok(mic) => mic,
        Err(e) => {
            let _ = opened.send(Err(e));
            return;
        }
    };
    if opened.send(Ok(mic.name.clone())).is_err() {
        return;
    }
    let mut resampler = Resampler::new(mic.rate, crate::RATE);
    let mut segmenter =
        Segmenter::new(segment::earshot_detector(), config.segmenter);
    let mut meter = Meter::default();
    let mut audio = vec![];
    let mut last_report = Instant::now();
    let opened_at = Instant::now();
    let (mut peak, mut heard_sound, mut warned) =
        (0.0f32, false, false);
    let every = Duration::from_millis(level::EVERY_MS);
    // A closed events channel means nobody listens: stop.
    let send = |event| events.send(event).is_ok();
    while !stop.load(Ordering::Relaxed) {
        match blocks_rx.recv_timeout(every) {
            Ok(block) => {
                meter.add(&block);
                if !heard_sound {
                    peak = block
                        .iter()
                        .fold(peak, |p, s| p.max(s.abs()));
                    heard_sound = peak > 0.0;
                    if !heard_sound
                        && !warned
                        && opened_at.elapsed() > SILENT_MIC
                    {
                        warned = true;
                        if !send(Event::MicSilent) {
                            break;
                        }
                    }
                }
                audio.clear();
                resampler.process(&block, &mut audio);
                for event in segmenter.push(&audio) {
                    let delivered = match event {
                        SegmentEvent::Started => {
                            send(Event::SpeechStarted)
                        }
                        SegmentEvent::Finished(a) => {
                            segments.send(a).is_ok()
                        }
                        SegmentEvent::Discarded => true,
                    };
                    if !delivered {
                        return;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if last_report.elapsed() >= every {
            last_report = Instant::now();
            if !send(Event::Level(meter.report())) {
                return;
            }
        }
    }
    for event in segmenter.flush() {
        if let SegmentEvent::Finished(a) = event {
            let _ = segments.send(a);
        }
    }
}
