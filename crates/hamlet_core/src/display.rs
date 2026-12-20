//! How the window draws: whether it waits for the display, the most
//! frames a second, and how often it updates when nothing moves.

use std::time::Duration;

use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::SystemSet;
use serde::{Deserialize, Serialize};

/// Whether the window waits for the display before it shows each
/// frame, so that no frame shows torn. On unless the chief turned it
/// off.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Vsync(pub bool);

impl Default for Vsync {
    fn default() -> Self {
        Self(true)
    }
}

/// The most frames a second the window draws.
#[derive(
    Resource,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    Default,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum FrameCap {
    /// As fast as the screen and the work allow.
    #[default]
    Display,
    Sixty,
    Thirty,
}

impl FrameCap {
    pub const ALL: [Self; 3] =
        [Self::Display, Self::Sixty, Self::Thirty];

    pub fn name(self) -> &'static str {
        match self {
            Self::Display => "Display",
            Self::Sixty => "60 fps",
            Self::Thirty => "30 fps",
        }
    }

    /// The time one frame takes at the cap, if there is one.
    pub fn interval(self) -> Option<Duration> {
        match self {
            Self::Display => None,
            Self::Sixty => Some(Duration::from_secs_f64(1.0 / 60.0)),
            Self::Thirty => Some(Duration::from_secs_f64(1.0 / 30.0)),
        }
    }
}

/// The longest the window waits for an update while it has the focus
/// and nothing asks for a frame.
pub const FOCUSED_WAIT: Duration = Duration::from_millis(50);

/// The longest it waits while it has not the focus.
pub const UNFOCUSED_WAIT: Duration = Duration::from_millis(250);

/// Where a part sets how often the window updates from what it shows.
/// A part that must draw every frame for something of its own sets it
/// after this.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Pace;
