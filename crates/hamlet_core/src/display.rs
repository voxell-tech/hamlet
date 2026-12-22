//! How the window draws: whether it waits for the display, the most
//! frames a second, and how often it updates.

use std::time::Duration;

use bevy::app::App;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::SystemSet;
use bevy::state::app::AppExtStates;
use bevy::state::state::{ComputedStates, States};
use hamlet_ui::frames::FrameNeed;
use serde::{Deserialize, Serialize};

pub fn plugin(app: &mut App) {
    app.init_state::<WorldPace>()
        .init_state::<WebPace>()
        .init_state::<Interaction>()
        .init_state::<UiPace>()
        .init_state::<WindowFocus>()
        .add_computed_state::<Pacing>()
        .init_resource::<FrameNeed>();
}

/// How often the visible realm needs frames.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum WorldPace {
    #[default]
    Hidden,
    Near,
    Far,
}

/// Whether a Web page is visible.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum WebPace {
    #[default]
    Hidden,
    Shown,
}

/// Whether input needs display-rate frames.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum Interaction {
    #[default]
    Idle,
    Active,
}

/// What the UI and delayed tasks need: nothing, a low-power wake for
/// a pending timer, or live frames for motion.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum UiPace {
    #[default]
    Idle,
    Waiting,
    Busy,
}

/// The system set that evaluates FrameNeed into UiPace.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PacingEval;

/// Whether the window has the focus.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum WindowFocus {
    #[default]
    Focused,
    Unfocused,
}

/// How often the window draws.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pacing {
    Sleeping,
    Waiting,
    Behind,
    Sixty,
    Interactive,
}

impl ComputedStates for Pacing {
    type SourceStates =
        (WorldPace, WebPace, Interaction, UiPace, WindowFocus);

    fn compute(
        (world, web, interaction, ui, focus): Self::SourceStates,
    ) -> Option<Self> {
        let web = web == WebPace::Shown;
        let busy = ui == UiPace::Busy;
        let waiting = ui == UiPace::Waiting;
        let visible = web || world != WorldPace::Hidden || busy;
        let interactive = focus == WindowFocus::Focused
            && interaction == Interaction::Active
            && (web || world != WorldPace::Far);
        Some(if interactive {
            Self::Interactive
        } else if visible {
            if focus == WindowFocus::Unfocused && !web {
                Self::Behind
            } else {
                Self::Sixty
            }
        } else if waiting {
            Self::Waiting
        } else {
            Self::Sleeping
        })
    }
}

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

/// The most frames a second the window draws. The window never draws
/// more than sixty.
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
    #[default]
    #[serde(alias = "display")]
    Sixty,
    Thirty,
}

impl FrameCap {
    pub const ALL: [Self; 2] = [Self::Sixty, Self::Thirty];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sixty => "60 fps",
            Self::Thirty => "30 fps",
        }
    }

    /// The time one frame takes at the cap.
    pub fn interval(self) -> Duration {
        match self {
            Self::Sixty => Duration::from_secs_f64(1.0 / 60.0),
            Self::Thirty => Duration::from_secs_f64(1.0 / 30.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn frame_cap_never_exceeds_sixty() {
        assert_eq!(FrameCap::default(), FrameCap::Sixty);
        assert_eq!(
            FrameCap::Sixty.interval(),
            Duration::from_secs_f64(1.0 / 60.0)
        );
        assert_eq!(
            FrameCap::Thirty.interval(),
            Duration::from_secs_f64(1.0 / 30.0)
        );
    }

    fn pacing(
        world: WorldPace,
        web: WebPace,
        interaction: Interaction,
    ) -> Pacing {
        Pacing::compute((
            world,
            web,
            interaction,
            UiPace::Idle,
            WindowFocus::Focused,
        ))
        .unwrap()
    }

    #[test]
    fn pacing_uses_the_highest_visible_need() {
        assert_eq!(
            pacing(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Idle,
            ),
            Pacing::Sleeping
        );
        assert_eq!(
            pacing(
                WorldPace::Near,
                WebPace::Hidden,
                Interaction::Idle,
            ),
            Pacing::Sixty
        );
        assert_eq!(
            pacing(
                WorldPace::Near,
                WebPace::Hidden,
                Interaction::Active,
            ),
            Pacing::Interactive
        );
        assert_eq!(
            pacing(
                WorldPace::Far,
                WebPace::Hidden,
                Interaction::Active,
            ),
            Pacing::Sixty
        );
        assert_eq!(
            pacing(
                WorldPace::Hidden,
                WebPace::Shown,
                Interaction::Active,
            ),
            Pacing::Interactive
        );
    }

    #[test]
    fn ui_motion_and_focus_shape_the_pace() {
        let pace = |world, web, interaction, ui, focus| {
            Pacing::compute((world, web, interaction, ui, focus))
                .unwrap()
        };
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Idle,
                UiPace::Busy,
                WindowFocus::Focused,
            ),
            Pacing::Sixty
        );
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Active,
                UiPace::Busy,
                WindowFocus::Focused,
            ),
            Pacing::Interactive
        );
        assert_eq!(
            pace(
                WorldPace::Near,
                WebPace::Hidden,
                Interaction::Idle,
                UiPace::Idle,
                WindowFocus::Unfocused,
            ),
            Pacing::Behind
        );
        assert_eq!(
            pace(
                WorldPace::Far,
                WebPace::Hidden,
                Interaction::Active,
                UiPace::Busy,
                WindowFocus::Unfocused,
            ),
            Pacing::Behind
        );
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Shown,
                Interaction::Idle,
                UiPace::Idle,
                WindowFocus::Unfocused,
            ),
            Pacing::Sixty
        );
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Idle,
                UiPace::Waiting,
                WindowFocus::Focused,
            ),
            Pacing::Waiting
        );
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Shown,
                Interaction::Idle,
                UiPace::Waiting,
                WindowFocus::Unfocused,
            ),
            Pacing::Sixty
        );
    }
}
