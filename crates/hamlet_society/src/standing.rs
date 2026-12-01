//! What an agent is doing, as one glyph, tone and word.

use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use hamlet_core::client::realm::{Busy, Faulted, Left, name_of};
use hamlet_core::client::waits::Waiting;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::protocol::client::WaitDetail;
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::icons::Glyph;

/// What an agent is doing, the most pressing first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Standing {
    Waits,
    Stopped,
    Works,
    Rests,
    Gone,
    /// Gone into another agent.
    Merged,
    /// A profile the Hand turned away.
    Turned,
}

impl Standing {
    /// What `agent` is doing.
    pub fn of(world: &World, agent: Entity) -> Self {
        Self::raised(world, agent, waits(world, agent))
    }

    /// What `agent` is doing, which has raised `waits`.
    pub fn raised(
        world: &World,
        agent: Entity,
        waits: usize,
    ) -> Self {
        if world.get::<Left>(agent).is_some() {
            Self::Gone
        } else if waits > 0 {
            Self::Waits
        } else if world.get::<Faulted>(agent).is_some() {
            Self::Stopped
        } else if world.get::<Busy>(agent).is_some() {
            Self::Works
        } else {
            Self::Rests
        }
    }

    /// The most pressing of `all`, or at rest when there are none.
    pub fn of_all(all: impl IntoIterator<Item = Self>) -> Self {
        all.into_iter()
            .filter(|one| {
                !matches!(
                    one,
                    Self::Gone | Self::Merged | Self::Turned
                )
            })
            .min_by_key(|one| *one as u8)
            .unwrap_or(Self::Rests)
    }

    pub fn glyph(self) -> Glyph {
        match self {
            Self::Waits => Glyph::Bell,
            Self::Stopped => Glyph::Stop,
            Self::Works => Glyph::Bolt,
            Self::Rests => Glyph::Moon,
            Self::Gone | Self::Turned => Glyph::Gone,
            Self::Merged => Glyph::Merge,
        }
    }

    /// Its status kind.
    pub fn kind(self) -> StatusKind {
        match self {
            Self::Waits => StatusKind::Attention,
            Self::Stopped | Self::Turned => StatusKind::Danger,
            Self::Merged => StatusKind::Merged,
            Self::Works => StatusKind::Warning,
            Self::Rests | Self::Gone => StatusKind::Rest,
        }
    }

    /// The colour of its mark, by the tone of its status.
    pub fn tone(self) -> Tone {
        self.kind().tone()
    }

    /// The colour of the words that say it.
    pub fn words(self) -> Tone {
        self.kind().words()
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Waits => "Needs you",
            Self::Stopped => "Stopped",
            Self::Works => "At work",
            Self::Rests => "At rest",
            Self::Gone => "Gone",
            Self::Merged => "Merged",
            Self::Turned => "Turned away",
        }
    }
}

/// What `count` waits for the chief do, after their number.
pub fn need_you(count: usize) -> &'static str {
    if count == 1 { "needs you" } else { "need you" }
}

/// How many waits `agent` has raised, newcomers' left out.
pub fn waits(world: &World, agent: Entity) -> usize {
    let address = name_of(world, agent);
    world.try_query::<&Waiting>().map_or(0, |mut waiting| {
        waiting
            .iter(world)
            .filter(|wait| {
                wait.by == address
                    && !matches!(
                        wait.detail,
                        WaitDetail::Newcomer { .. }
                    )
            })
            .count()
    })
}

/// A hamlet's standing from its agents living, at work and waiting.
pub fn of_hamlet(
    living: usize,
    working: usize,
    waiting: usize,
) -> (Glyph, String, StatusKind) {
    let count = match living {
        1 => "1 agent".to_string(),
        n => format!("{n} agents"),
    };
    let (state, words) = match (waiting, working) {
        (0, 0) => (Standing::Rests, format!("{count}, all at rest")),
        (0, n) => (Standing::Works, format!("{count}, {n} at work")),
        (w, _) => {
            let words = format!("{count}, {w} {}", need_you(w));
            (Standing::Waits, words)
        }
    };
    (state.glyph(), words, state.kind())
}
