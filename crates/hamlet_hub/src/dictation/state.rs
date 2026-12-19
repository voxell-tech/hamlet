//! What a dictation is doing, apart from the threads that do it and
//! the views that show it.

use std::path::{Path, PathBuf};

use bevy::ecs::entity::Entity;
use hamlet_dictation::Transcriber;

use hamlet_core::ui::widgets::ellipsis::short;

/// The steps the microphone's level is shown in.
pub(super) const STEPS: u8 = 5;

/// The most letters of an engine message a toast repeats.
const DETAIL: usize = 160;

/// The folder inside Hamlet's cache the models are kept in.
const FOLDER: &str = "whisper";

/// A model, by the size the chief is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Model {
    Small,
    Base,
}

impl Model {
    pub(super) fn megabytes(self) -> u64 {
        match self {
            Model::Small => 466,
            Model::Base => 142,
        }
    }
}

/// The chat a dictation is for, in the Hub it was started in. Its
/// words go there only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Origin {
    pub hub: Entity,
    pub chat: Entity,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase {
    /// The first use: the chief has not yet agreed to the download.
    Consent,
    Downloading {
        model: Model,
        got: u64,
        total: Option<u64>,
    },
    /// The model is loaded, and the microphone opened.
    Loading,
    Listening {
        level: f32,
    },
    /// The microphone is off; speech under way is still transcribed.
    Finishing,
}

/// What the dictation's thread reports.
pub(super) enum Msg {
    Downloading {
        model: Model,
        got: u64,
        total: Option<u64>,
    },
    Loading,
    /// The model, kept for the next dictation.
    Loaded(Transcriber),
    Listening,
    Level(f32),
    Transcript(String),
    Problem(Problem),
}

/// What went wrong, told to the chief in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    NoMic,
    Device(String),
    MicSilent,
    NoFolder,
    Download(String),
    Load(String),
    Transcribe(String),
    /// Words that had no chat left to go to.
    Closed,
}

impl Problem {
    /// Whether the dictation cannot go on.
    fn is_fatal(&self) -> bool {
        !matches!(self, Problem::Transcribe(_))
    }

    /// The heading and the line of the toast that tells it.
    pub(super) fn words(&self) -> (String, String) {
        let with = |line: &str, detail: &str| {
            format!("{line} {}", short(detail, DETAIL))
        };
        let (head, line) = match self {
            Problem::NoMic => (
                "No microphone",
                "Hamlet found no microphone to listen to. Connect \
                 one and try again."
                    .to_string(),
            ),
            Problem::Device(detail) => (
                "The microphone could not be opened",
                with(
                    "Another program may be using it. Try again.",
                    detail,
                ),
            ),
            Problem::MicSilent if cfg!(target_os = "macos") => (
                "Hamlet hears only silence",
                "Allow Hamlet to use the microphone in System \
                 Settings, under Privacy & Security, then try \
                 again. Check that it is not muted."
                    .to_string(),
            ),
            Problem::MicSilent => (
                "Hamlet hears only silence",
                "Check that the microphone is not muted and that \
                 Hamlet may use it, then try again."
                    .to_string(),
            ),
            Problem::NoFolder => (
                "Dictation has no place to keep its model",
                "Hamlet found no cache folder for this account."
                    .to_string(),
            ),
            Problem::Download(detail) => (
                "The speech model could not be downloaded",
                with("Check the connection and try again.", detail),
            ),
            Problem::Load(detail) => (
                "The speech model could not be loaded",
                with(
                    "Its file may be damaged: delete it to download \
                     it again.",
                    detail,
                ),
            ),
            Problem::Transcribe(detail) => (
                "Dictation missed some words",
                with("Speak again.", detail),
            ),
            Problem::Closed => (
                "Dictated words were dropped",
                "The chat they were for is closed.".to_string(),
            ),
        };
        (head.to_string(), line)
    }
}

/// What a message asks the app to do.
#[derive(Debug, PartialEq)]
pub(super) enum Effect {
    Insert(String),
    Tell(Problem),
    /// Stops the dictation for good.
    End,
}

/// A dictation under way, as the messages of its thread have left
/// it.
#[derive(Debug, PartialEq)]
pub(super) struct Run {
    pub origin: Origin,
    pub phase: Phase,
    /// Whether a failed transcription was told already.
    told: bool,
}

impl Run {
    pub(super) fn new(origin: Origin, phase: Phase) -> Self {
        Self {
            origin,
            phase,
            told: false,
        }
    }

    pub(super) fn apply(&mut self, msg: Msg) -> Vec<Effect> {
        let listening = matches!(self.phase, Phase::Listening { .. });
        let finishing = self.phase == Phase::Finishing;
        match msg {
            Msg::Downloading { model, got, total } if !listening => {
                if !finishing {
                    self.phase =
                        Phase::Downloading { model, got, total };
                }
            }
            Msg::Loading if !listening && !finishing => {
                self.phase = Phase::Loading;
            }
            Msg::Listening if !finishing => {
                self.phase = Phase::Listening { level: 0.0 };
            }
            Msg::Level(level) if listening => {
                self.phase = Phase::Listening {
                    level: level.clamp(0.0, 1.0),
                };
            }
            Msg::Transcript(text) => {
                return vec![Effect::Insert(text)];
            }
            Msg::Problem(problem) if problem.is_fatal() => {
                return vec![Effect::Tell(problem), Effect::End];
            }
            Msg::Problem(problem) if !self.told => {
                self.told = true;
                return vec![Effect::Tell(problem)];
            }
            Msg::Downloading { .. }
            | Msg::Loading
            | Msg::Loaded(_)
            | Msg::Listening
            | Msg::Level(_)
            | Msg::Problem(_) => {}
        }
        Vec::new()
    }

    pub(super) fn face(&self) -> Face {
        match self.phase {
            Phase::Listening { level } => Face::Listening(
                (level * f32::from(STEPS)).round() as u8,
            ),
            Phase::Consent
            | Phase::Downloading { .. }
            | Phase::Loading
            | Phase::Finishing => Face::Busy,
        }
    }

    pub(super) fn strip(&self) -> Option<Strip> {
        match self.phase {
            Phase::Consent => Some(Strip::Consent),
            Phase::Downloading { model, got, total } => {
                Some(Strip::Download {
                    model,
                    percent: total.filter(|total| *total > 0).map(
                        |total| (got.min(total) * 100 / total) as u8,
                    ),
                })
            }
            Phase::Loading => Some(Strip::Loading),
            Phase::Listening { .. } | Phase::Finishing => None,
        }
    }
}

/// How the microphone's button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Face {
    Idle,
    /// Waiting for the chief, the download, the model or the last
    /// words.
    Busy,
    /// Listening, the level in [`STEPS`].
    Listening(u8),
}

/// The line above the composer that tells what dictation waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Strip {
    Consent,
    Download { model: Model, percent: Option<u8> },
    Loading,
}

/// What pressing the microphone's button does first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    /// The model is loaded already.
    Listen,
    /// The model is on disk and is to be loaded.
    Load,
    /// The model is to be downloaded, once the chief agrees.
    Ask,
}

impl Start {
    /// The first step, given whether a model is loaded and the file
    /// of one on disk.
    pub(super) fn of(loaded: bool, on_disk: Option<&Path>) -> Self {
        match (loaded, on_disk) {
            (true, _) => Start::Listen,
            (false, Some(_)) => Start::Load,
            (false, None) => Start::Ask,
        }
    }
}

/// The folder the models are kept in, beside the folder updates
/// are kept in, in the platform's cache for Hamlet.
pub(super) fn models_in(updates: &Path) -> Option<PathBuf> {
    Some(updates.parent()?.join(FOLDER))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Run {
        Run::new(
            Origin {
                hub: Entity::from_raw_u32(1).unwrap(),
                chat: Entity::from_raw_u32(2).unwrap(),
            },
            Phase::Loading,
        )
    }

    #[test]
    fn the_first_use_asks_and_a_loaded_model_does_not_load_again() {
        let file = Path::new("ggml-small.en.bin");
        assert_eq!(Start::of(false, None), Start::Ask);
        assert_eq!(Start::of(false, Some(file)), Start::Load);
        assert_eq!(Start::of(true, None), Start::Listen);
    }

    #[test]
    fn models_are_kept_beside_the_updates_in_the_cache() {
        assert_eq!(
            models_in(Path::new("/cache/Hamlet/updates")),
            Some(PathBuf::from("/cache/Hamlet/whisper"))
        );
        assert_eq!(models_in(Path::new("/")), None);
    }

    #[test]
    fn a_download_reports_its_percent_and_the_model_it_fell_back_to()
    {
        let mut run = run();
        run.apply(Msg::Downloading {
            model: Model::Small,
            got: 466,
            total: Some(1000),
        });
        assert_eq!(
            run.strip(),
            Some(Strip::Download {
                model: Model::Small,
                percent: Some(46)
            })
        );
        run.apply(Msg::Downloading {
            model: Model::Base,
            got: 5,
            total: None,
        });
        assert_eq!(
            run.strip(),
            Some(Strip::Download {
                model: Model::Base,
                percent: None
            })
        );
        run.apply(Msg::Loading);
        assert_eq!(run.strip(), Some(Strip::Loading));
    }

    #[test]
    fn listening_shows_the_level_in_steps_and_late_reports_change_nothing_after_stopping()
     {
        let mut run = run();
        assert_eq!(run.face(), Face::Busy);
        run.apply(Msg::Listening);
        run.apply(Msg::Level(0.5));
        assert_eq!(run.face(), Face::Listening(3));
        run.apply(Msg::Level(7.0));
        assert_eq!(run.face(), Face::Listening(STEPS));
        assert_eq!(run.strip(), None);
        run.phase = Phase::Finishing;
        run.apply(Msg::Level(0.2));
        run.apply(Msg::Listening);
        run.apply(Msg::Loading);
        assert_eq!(run.phase, Phase::Finishing);
    }

    #[test]
    fn words_spoken_before_stopping_are_inserted_after_it() {
        let mut run = run();
        run.phase = Phase::Finishing;
        assert_eq!(
            run.apply(Msg::Transcript("hello".into())),
            vec![Effect::Insert("hello".into())]
        );
    }

    #[test]
    fn a_failed_transcription_is_told_once_and_the_rest_end_the_dictation()
     {
        let mut run = run();
        let slip = || Msg::Problem(Problem::Transcribe("x".into()));
        assert_eq!(
            run.apply(slip()),
            vec![Effect::Tell(Problem::Transcribe("x".into()))]
        );
        assert_eq!(run.apply(slip()), vec![]);
        assert_eq!(
            run.apply(Msg::Problem(Problem::MicSilent)),
            vec![Effect::Tell(Problem::MicSilent), Effect::End]
        );
    }

    #[test]
    fn an_engine_message_is_cut_short_in_the_toast() {
        let long = "word ".repeat(200);
        let (_, line) = Problem::Download(long).words();
        assert!(line.chars().count() < 260, "{line}");
    }
}
