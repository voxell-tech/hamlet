//! The thread that downloads the speech model, loads it and listens,
//! and the link the window polls it by.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{
    self, Receiver, RecvTimeoutError, Sender, TryRecvError,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hamlet_dictation::{
    CancelToken, Config, Dictation, Error, Event, ModelKind,
    Transcriber, model,
};

use super::state::{self, Model, Msg, Problem};

/// How long the thread waits for an event before it looks at whether
/// it is to stop.
const LOOK: Duration = Duration::from_millis(100);

/// The folder the models are kept in.
pub(super) fn models_dir() -> Option<PathBuf> {
    state::models_in(&hamlet_update::folder()?)
}

/// The file of the model in `dir`, if there is one.
pub(super) fn model_in(dir: &Path) -> Option<PathBuf> {
    model::find(dir).map(|(_, path)| path)
}

/// What a dictation starts from.
pub(super) struct Launch {
    pub dir: PathBuf,
    /// The model of an earlier dictation.
    pub loaded: Option<Transcriber>,
    /// Whether the chief agreed to download a missing model.
    pub download: bool,
    pub vocabulary: Vec<String>,
}

/// The way to a dictation's thread: its messages, and the means to
/// stop it. Dropping it stops the thread and the microphone.
pub(super) struct Link {
    // A receiver is not `Sync`, which a resource must be.
    messages: Mutex<Receiver<Msg>>,
    cancel: CancelToken,
    stop: Arc<AtomicBool>,
}

impl Link {
    /// The messages that came, and whether the thread has ended.
    pub(super) fn drain(&self) -> (Vec<Msg>, bool) {
        let Ok(messages) = self.messages.lock() else {
            return (Vec::new(), true);
        };
        let mut came = Vec::new();
        loop {
            match messages.try_recv() {
                Ok(msg) => came.push(msg),
                Err(TryRecvError::Empty) => return (came, false),
                Err(TryRecvError::Disconnected) => {
                    return (came, true);
                }
            }
        }
    }

    /// Turns the microphone off; speech under way is still
    /// transcribed.
    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Ends the thread, and a download under way.
    pub(super) fn cancel(&self) {
        self.stop();
        self.cancel.cancel();
    }

    /// A link with no thread, and the sender of its messages.
    #[cfg(test)]
    pub(super) fn detached() -> (Sender<Msg>, Link) {
        let (sender, messages) = mpsc::channel();
        let link = Link {
            messages: Mutex::new(messages),
            cancel: CancelToken::default(),
            stop: Arc::new(AtomicBool::new(false)),
        };
        (sender, link)
    }

    /// Whether the thread was told to stop.
    #[cfg(test)]
    pub(super) fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Starts the thread of a dictation.
pub(super) fn start(launch: Launch) -> Result<Link, Problem> {
    let (sender, messages) = mpsc::channel();
    let cancel = CancelToken::default();
    let stop = Arc::new(AtomicBool::new(false));
    std::thread::Builder::new()
        .name("dictation".into())
        .spawn({
            let (cancel, stop) = (cancel.clone(), stop.clone());
            move || work(launch, &sender, &cancel, &stop)
        })
        .map_err(|error| Problem::Device(error.to_string()))?;
    Ok(Link {
        messages: Mutex::new(messages),
        cancel,
        stop,
    })
}

/// Makes the model ready, listens, and reports until the last words
/// are transcribed, or until nobody listens to the reports.
fn work(
    launch: Launch,
    reports: &Sender<Msg>,
    cancel: &CancelToken,
    stop: &AtomicBool,
) {
    let send = |msg| reports.send(msg).is_ok();
    let transcriber = match launch.loaded {
        Some(loaded) => loaded,
        None => {
            let found = match launch.download {
                true => {
                    model::ensure(&launch.dir, cancel, |progress| {
                        send(Msg::Downloading {
                            model: model_of(progress.kind),
                            got: progress.downloaded,
                            total: progress.total,
                        });
                    })
                }
                false => match model::find(&launch.dir) {
                    Some((_, path)) => Ok(path),
                    None => {
                        send(Msg::Problem(Problem::Download(
                            "The model file is gone.".into(),
                        )));
                        return;
                    }
                },
            };
            let path = match found {
                Ok(path) => path,
                Err(Error::Cancelled) => return,
                Err(error) => {
                    send(Msg::Problem(problem(&error)));
                    return;
                }
            };
            if stop.load(Ordering::Relaxed) || !send(Msg::Loading) {
                return;
            }
            let loaded = match Transcriber::load(&path) {
                Ok(loaded) => loaded,
                Err(error) => {
                    send(Msg::Problem(problem(&error)));
                    return;
                }
            };
            // Whisper's Metal state aborts a process that exits
            // with it loaded.
            #[cfg(target_os = "macos")]
            hamlet_dictation::metal_teardown::skip_metal_teardown();
            if !send(Msg::Loaded(loaded.clone())) {
                return;
            }
            loaded
        }
    };
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let config = Config {
        vocabulary: launch.vocabulary,
        ..Config::default()
    };
    let (dictation, events) =
        match Dictation::start(config, transcriber) {
            Ok(started) => started,
            Err(error) => {
                send(Msg::Problem(problem(&error)));
                return;
            }
        };
    if !send(Msg::Listening) {
        return;
    }
    let mut microphone = Some(dictation);
    loop {
        // Dropping the dictation stops the microphone, and the
        // events end after the last transcription.
        if stop.load(Ordering::Relaxed) {
            drop(microphone.take());
        }
        let msg = match events.recv_timeout(LOOK) {
            Ok(Event::Level(level)) => Msg::Level(level),
            Ok(Event::Transcript(text)) => Msg::Transcript(text),
            Ok(Event::MicSilent) => Msg::Problem(Problem::MicSilent),
            Ok(Event::Failed(error)) => {
                Msg::Problem(Problem::Transcribe(error.to_string()))
            }
            Ok(Event::SpeechStarted)
            | Err(RecvTimeoutError::Timeout) => {
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !send(msg) {
            return;
        }
    }
}

fn model_of(kind: ModelKind) -> Model {
    match kind {
        ModelKind::Small => Model::Small,
        ModelKind::Base => Model::Base,
    }
}

/// What `error` is to the chief.
fn problem(error: &Error) -> Problem {
    let detail = error.to_string();
    match error {
        Error::NoInputDevice => Problem::NoMic,
        Error::Download { .. }
        | Error::ShortDownload { .. }
        | Error::Io { .. } => Problem::Download(detail),
        Error::LoadModel { .. } | Error::ModelPath(_) => {
            Problem::Load(detail)
        }
        Error::Transcribe(_) => Problem::Transcribe(detail),
        Error::Device(_)
        | Error::SampleFormat(_)
        | Error::Thread(_)
        | Error::CaptureEnded
        | Error::Cancelled => Problem::Device(detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_microphone_is_told_as_such_and_a_failed_download_by_its_message()
     {
        assert_eq!(problem(&Error::NoInputDevice), Problem::NoMic);
        let short = Error::ShortDownload {
            url: "u".into(),
            got: 1,
            expected: 2,
        };
        assert_eq!(
            problem(&short),
            Problem::Download(short.to_string())
        );
    }

    #[test]
    fn a_link_reports_its_messages_and_the_end_of_its_thread() {
        let (sender, link) = Link::detached();
        sender.send(Msg::Loading).unwrap();
        sender.send(Msg::Level(0.5)).unwrap();
        let (came, ended) = link.drain();
        assert_eq!((came.len(), ended), (2, false));
        drop(sender);
        assert!(link.drain().1);
    }

    #[test]
    fn dropping_a_link_stops_its_thread() {
        let (_sender, link) = Link::detached();
        let stop = link.stop.clone();
        drop(link);
        assert!(stop.load(Ordering::Relaxed));
    }
}
