//! Speech to text from the microphone.
//!
//! [`Dictation`] runs a capture thread (the microphone, resampled to
//! 16 kHz, cut into segments by voice activity) and a transcription
//! thread (whisper.cpp), and reports [`Event`]s. The pieces it is
//! built from are public: [`mic`], [`resample`], [`segment`],
//! [`transcriber`] and [`model`].
//!
//! The model is a file in a directory the caller names:
//! [`model::ensure`] downloads it there when it is missing.

pub mod error;
pub mod level;
#[cfg(target_os = "macos")]
pub mod metal_teardown;
pub mod mic;
pub mod model;
pub mod resample;
pub mod segment;
pub mod session;
pub mod text;
pub mod transcriber;

pub use error::Error;
pub use model::{CancelToken, ModelKind, Progress};
pub use session::{Config, Dictation, Event};
pub use transcriber::Transcriber;

/// The sample rate of the segmenter and of whisper.
pub const RATE: u32 = 16_000;
