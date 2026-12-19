use std::path::PathBuf;

/// What can go wrong in dictation.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no microphone")]
    NoInputDevice,
    #[error("audio device: {0}")]
    Device(String),
    #[error("the microphone's sample format ({0}) is not supported")]
    SampleFormat(String),
    #[error("loading the whisper model {path}: {source}")]
    LoadModel {
        path: PathBuf,
        source: whisper_rs::WhisperError,
    },
    #[error("whisper: {0}")]
    Transcribe(#[source] whisper_rs::WhisperError),
    #[error("the model path {0} is not UTF-8")]
    ModelPath(PathBuf),
    #[error("download of {url}: {source}")]
    Download {
        url: String,
        source: Box<ureq::Error>,
    },
    #[error(
        "download of {url} stopped after {got} of {expected} bytes"
    )]
    ShortDownload {
        url: String,
        got: u64,
        expected: u64,
    },
    #[error("the download was cancelled")]
    Cancelled,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("a dictation thread did not start: {0}")]
    Thread(std::io::Error),
    #[error(
        "the dictation capture thread ended before it opened the \
         microphone"
    )]
    CaptureEnded,
}
