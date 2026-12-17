//! Cutting 16 kHz mono audio into spoken segments by voice activity.
//!
//! A [`Segmenter`] cuts its input into frames of [`FRAME`] samples
//! (the detector's size) and scores each. Speech starts after a run
//! of voiced frames and ends after a stretch of silence; the segment
//! keeps a little audio from before the start and after the end.

use std::collections::VecDeque;

/// Samples in a frame, as earshot takes them.
pub const FRAME: usize = earshot::FRAME_SIZE;

const FRAME_MS: f64 = FRAME as f64 * 1000.0 / crate::RATE as f64;

/// A frame's probability of holding speech, 0..1.
pub trait VoiceDetector {
    /// `frame` has [`FRAME`] samples.
    fn probability(&mut self, frame: &[f32]) -> f32;
}

impl VoiceDetector for earshot::Detector {
    fn probability(&mut self, frame: &[f32]) -> f32 {
        self.predict(frame).as_f32()
    }
}

impl<D: VoiceDetector + ?Sized> VoiceDetector for Box<D> {
    fn probability(&mut self, frame: &[f32]) -> f32 {
        (**self).probability(frame)
    }
}

/// The detector the dictation uses.
pub fn earshot_detector() -> Box<dyn VoiceDetector + Send> {
    Box::new(earshot::Detector::default_boxed())
}

#[derive(Debug, Clone)]
pub struct SegmenterConfig {
    /// A frame is voiced when its probability is at least this,
    /// outside a segment.
    pub on: f32,
    /// A frame in a segment is silent when its probability is below
    /// this.
    pub off: f32,
    /// Voiced time that starts a segment, ms.
    pub onset_ms: f64,
    /// Silent frames tolerated inside the run that starts a segment.
    pub dropouts: u32,
    /// Silence that ends a segment, ms.
    pub end_ms: f64,
    /// Less voiced time than this is a click or a cough, not a
    /// segment.
    pub min_speech_ms: f64,
    /// A longer segment is cut here, and the speech goes on in the
    /// next.
    pub max_ms: f64,
    /// Audio kept from before the start, ms.
    pub preroll_ms: f64,
    /// Silence kept after the last voiced frame, ms.
    pub tail_ms: f64,
}

impl Default for SegmenterConfig {
    fn default() -> Self {
        SegmenterConfig {
            on: 0.5,
            off: 0.35,
            onset_ms: 192.0,
            dropouts: 2,
            end_ms: 800.0,
            min_speech_ms: 300.0,
            max_ms: 30_000.0,
            preroll_ms: 300.0,
            tail_ms: 200.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SegmentEvent {
    /// Speech began.
    Started,
    /// Speech ended: the segment's audio at 16 kHz.
    Finished(Vec<f32>),
    /// What began as speech was too short to be.
    Discarded,
}

pub struct Segmenter<D> {
    config: SegmenterConfig,
    detector: D,
    /// Samples of a frame not yet whole.
    pending: Vec<f32>,
    /// The latest frames before a segment, newest last.
    preroll: VecDeque<Vec<f32>>,
    /// Voiced frames in the run that may start a segment.
    run: u32,
    misses: u32,
    segment: Option<Active>,
}

struct Active {
    audio: Vec<f32>,
    voiced: u32,
    silent_run: u32,
}

impl<D: VoiceDetector> Segmenter<D> {
    pub fn new(detector: D, config: SegmenterConfig) -> Self {
        Segmenter {
            config,
            detector,
            pending: vec![],
            preroll: VecDeque::new(),
            run: 0,
            misses: 0,
            segment: None,
        }
    }

    /// Whether a segment is under way.
    pub fn is_speaking(&self) -> bool {
        self.segment.is_some()
    }

    /// The audio of the segment under way.
    pub fn current(&self) -> Option<&[f32]> {
        self.segment.as_ref().map(|s| s.audio.as_slice())
    }

    /// Feeds samples, of any count, and returns what they completed.
    pub fn push(&mut self, samples: &[f32]) -> Vec<SegmentEvent> {
        let mut events = vec![];
        self.pending.extend_from_slice(samples);
        let pending = std::mem::take(&mut self.pending);
        let (frames, rest) = pending.as_chunks::<FRAME>();
        for frame in frames {
            self.frame(frame, &mut events);
        }
        self.pending = rest.to_vec();
        events
    }

    /// Ends the segment under way at the end of the input, and
    /// forgets the audio not yet a frame.
    pub fn flush(&mut self) -> Vec<SegmentEvent> {
        self.pending.clear();
        let mut events = vec![];
        self.finish(&mut events);
        self.reset_run();
        events
    }

    fn frame(
        &mut self,
        frame: &[f32],
        events: &mut Vec<SegmentEvent>,
    ) {
        let probability = self.detector.probability(frame);
        let Some(active) = &mut self.segment else {
            self.idle_frame(frame, probability, events);
            return;
        };
        active.audio.extend_from_slice(frame);
        if probability < self.config.off {
            active.silent_run += 1;
        } else {
            active.silent_run = 0;
            active.voiced += 1;
        }
        let ended = f64::from(active.silent_run) * FRAME_MS
            >= self.config.end_ms;
        let too_long = active.audio.len() as f64 * 1000.0
            / f64::from(crate::RATE)
            >= self.config.max_ms;
        if ended || too_long {
            self.finish(events);
        }
    }

    fn idle_frame(
        &mut self,
        frame: &[f32],
        probability: f32,
        events: &mut Vec<SegmentEvent>,
    ) {
        let keep = (self.config.preroll_ms / FRAME_MS).ceil()
            as usize
            + (self.config.onset_ms / FRAME_MS).ceil() as usize
            + self.config.dropouts as usize;
        self.preroll.push_back(frame.to_vec());
        while self.preroll.len() > keep {
            self.preroll.pop_front();
        }
        if probability >= self.config.on {
            self.run += 1;
            self.misses = 0;
        } else if self.run > 0 && self.misses < self.config.dropouts {
            self.misses += 1;
        } else {
            self.reset_run();
        }
        if f64::from(self.run) * FRAME_MS >= self.config.onset_ms {
            // The segment starts a little before the onset run.
            let lead = (self.config.preroll_ms / FRAME_MS).ceil()
                as usize
                + self.run as usize
                + self.misses as usize;
            let skip = self.preroll.len().saturating_sub(lead);
            let audio =
                self.preroll.drain(skip..).flatten().collect();
            self.segment = Some(Active {
                audio,
                voiced: self.run,
                silent_run: self.misses,
            });
            self.preroll.clear();
            self.reset_run();
            events.push(SegmentEvent::Started);
        }
    }

    fn reset_run(&mut self) {
        self.run = 0;
        self.misses = 0;
    }

    fn finish(&mut self, events: &mut Vec<SegmentEvent>) {
        let Some(mut active) = self.segment.take() else {
            return;
        };
        if f64::from(active.voiced) * FRAME_MS
            < self.config.min_speech_ms
        {
            events.push(SegmentEvent::Discarded);
            return;
        }
        // Trailing silence beyond the tail is not kept.
        let tail = (self.config.tail_ms / FRAME_MS).ceil() as usize;
        let silent = active.silent_run as usize;
        let drop = silent.saturating_sub(tail) * FRAME;
        active
            .audio
            .truncate(active.audio.len().saturating_sub(drop));
        events.push(SegmentEvent::Finished(active.audio));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Voiced when the frame is loud: stands in for the model so the
    /// segmentation is tested on generated audio.
    struct Loud;

    impl VoiceDetector for Loud {
        fn probability(&mut self, frame: &[f32]) -> f32 {
            let rms = (frame.iter().map(|s| s * s).sum::<f32>()
                / frame.len() as f32)
                .sqrt();
            if rms > 0.05 { 1.0 } else { 0.0 }
        }
    }

    const RATE: usize = crate::RATE as usize;

    fn silence(secs: f32) -> Vec<f32> {
        vec![0.0; (secs * RATE as f32) as usize]
    }

    fn voice(secs: f32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize)
            .map(|i| {
                (2.0 * std::f32::consts::PI * 220.0 * i as f32
                    / RATE as f32)
                    .sin()
                    * 0.4
            })
            .collect()
    }

    fn segmenter() -> Segmenter<Loud> {
        Segmenter::new(Loud, SegmenterConfig::default())
    }

    fn run(
        segmenter: &mut Segmenter<Loud>,
        audio: &[f32],
    ) -> Vec<SegmentEvent> {
        let mut events = segmenter.push(audio);
        events.extend(segmenter.flush());
        events
    }

    fn lengths(events: &[SegmentEvent]) -> Vec<Option<usize>> {
        events
            .iter()
            .map(|e| match e {
                SegmentEvent::Finished(a) => Some(a.len()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn speech_between_silences_is_one_segment() {
        let mut audio = silence(1.0);
        audio.extend(voice(1.5));
        audio.extend(silence(2.0));
        let events = run(&mut segmenter(), &audio);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], SegmentEvent::Started);
        let SegmentEvent::Finished(segment) = &events[1] else {
            panic!("{events:?}");
        };
        // 1.5 s of voice, 300 ms before it and 200 ms after, to a
        // frame.
        let secs = segment.len() as f32 / RATE as f32;
        assert!((secs - 2.0).abs() < 0.1, "{secs} s");
        // The voice is in the middle of it.
        let loud = segment.iter().filter(|s| s.abs() > 0.05).count();
        assert!(loud > RATE * 13 / 10);
    }

    #[test]
    fn a_click_is_not_speech() {
        let mut audio = silence(0.5);
        audio.extend(voice(0.1));
        audio.extend(silence(1.5));
        assert!(run(&mut segmenter(), &audio).is_empty());
    }

    #[test]
    fn a_brief_burst_starts_and_is_discarded() {
        let mut audio = silence(0.5);
        audio.extend(voice(0.25));
        audio.extend(silence(1.5));
        assert_eq!(
            run(&mut segmenter(), &audio),
            [SegmentEvent::Started, SegmentEvent::Discarded]
        );
    }

    #[test]
    fn a_pause_inside_a_sentence_does_not_split_it() {
        let mut audio = voice(1.0);
        audio.extend(silence(0.4));
        audio.extend(voice(1.0));
        audio.extend(silence(1.5));
        let events = run(&mut segmenter(), &audio);
        assert_eq!(events.len(), 2, "{:?}", lengths(&events));
    }

    #[test]
    fn a_long_pause_makes_two_segments() {
        let mut audio = voice(1.0);
        audio.extend(silence(1.5));
        audio.extend(voice(1.0));
        audio.extend(silence(1.5));
        let events = run(&mut segmenter(), &audio);
        let finished = lengths(&events).into_iter().flatten().count();
        assert_eq!(finished, 2);
    }

    #[test]
    fn flush_ends_speech_under_way() {
        let mut segmenter = segmenter();
        assert_eq!(
            segmenter.push(&voice(1.0)),
            [SegmentEvent::Started]
        );
        assert!(segmenter.is_speaking());
        assert!(segmenter.current().is_some_and(|a| !a.is_empty()));
        let events = segmenter.flush();
        assert!(matches!(&events[..], [SegmentEvent::Finished(_)]));
        assert!(!segmenter.is_speaking());
    }

    #[test]
    fn a_long_segment_is_cut() {
        let config = SegmenterConfig {
            max_ms: 2000.0,
            ..SegmenterConfig::default()
        };
        let mut segmenter = Segmenter::new(Loud, config);
        let mut events = segmenter.push(&voice(5.0));
        events.extend(segmenter.flush());
        let finished = lengths(&events).into_iter().flatten().count();
        assert!(finished >= 2, "{events:?}");
    }

    #[test]
    fn the_size_of_the_pieces_does_not_matter() {
        let mut audio = silence(0.7);
        audio.extend(voice(1.2));
        audio.extend(silence(1.2));
        audio.extend(voice(0.8));
        audio.extend(silence(1.2));
        let whole = run(&mut segmenter(), &audio);
        let mut pieces = segmenter();
        let mut events = vec![];
        for piece in audio.chunks(333) {
            events.extend(pieces.push(piece));
        }
        events.extend(pieces.flush());
        assert_eq!(events, whole);
    }

    #[test]
    fn earshot_finds_no_speech_in_silence() {
        let mut segmenter = Segmenter::new(
            earshot_detector(),
            SegmenterConfig::default(),
        );
        let mut events = segmenter.push(&silence(2.0));
        events.extend(segmenter.flush());
        assert!(events.is_empty(), "{events:?}");
    }
}
