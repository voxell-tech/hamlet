//! Compaction at the realm's context cap (C28), and the reflection
//! before it (C5).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use agent_runtime_protocol::{self as runtime, ModelRef};
use anyhow::Result;
use bevy_app::App;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::{Res, ResMut};
use hamlet_store::ids::{Actor, ConversationId};

use super::inputs::{self, InputKind};
use super::{Conversation, Kind, chats, models, reflections};
use crate::app::timers::AddTimer;
use crate::core::Core;

/// How long a Claude subscription's prompt cache keeps a conversation
/// its program has not called.
const CACHE_HOLDS: Duration = Duration::from_secs(60 * 60);

/// How long before its cache expires an idle conversation near its
/// compaction point is compacted.
const BEFORE_EXPIRY: Duration = Duration::from_secs(5 * 60);

/// The provider whose prompt cache holds for [`CACHE_HOLDS`].
const HOUR_CACHE: &str = "claude";

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Compactions>()
        .add_timer(idle_due, compact_idle);
}

/// What compaction waits on, by conversation.
#[derive(Resource, Default)]
pub(crate) struct Compactions {
    /// Asked to compact, with their context not since fallen below
    /// their compaction point, and whether their summary was seen
    /// being made.
    asked: HashMap<ConversationId, bool>,
    /// At rest near their compaction point, with their cache holding
    /// an hour: when their last turn ended, and their context then.
    idle: HashMap<ConversationId, (Instant, u64)>,
    /// Reflecting before they are compacted, idle.
    reflecting: HashSet<ConversationId>,
    /// Come to rest at their compaction point, so their next turn
    /// compacts them.
    due: HashSet<ConversationId>,
}

/// The tokens at which a conversation is compacted: the realm's `cap`
/// or its model's `window` less a quarter, whichever is less; 0 caps
/// nothing. The runtime compacts on its own only past the window less
/// the fifth kept for an answer, so this point comes first.
pub(crate) fn point(cap: u64, window: Option<u64>) -> Option<u64> {
    let held = window.filter(|w| *w > 0).map(|w| w - w / 4);
    match (cap, held) {
        (0, held) => held,
        (cap, Some(held)) => Some(cap.min(held)),
        (cap, None) => Some(cap),
    }
}

/// Whether a conversation at rest with `context` waits to be
/// compacted before its cache expires.
fn waits_idle(model: &ModelRef, context: u64, point: u64) -> bool {
    model.provider == HOUR_CACHE && context >= point - point / 4
}

impl Core<'_, '_> {
    /// Follows the context `live` measured for `conversation`. At its
    /// compaction point a chat at rest reflects, and its next turn
    /// that neither reflects nor was kept whole by its chief has the
    /// conversation compacted; a turn that runs a quarter past the
    /// point has it compacted then. Near the point, an idle
    /// conversation whose cache holds an hour waits to be compacted
    /// before that ends.
    pub(crate) fn follow_context(
        &mut self,
        compactions: &mut Compactions,
        conversation: &Conversation,
        live: &runtime::Live,
    ) -> Result<()> {
        let id = conversation.id;
        let rest = !live.running
            && live.pending == 0
            && live.partial.is_none();
        let Some(context) = live.context else {
            if !rest {
                compactions.idle.remove(&id);
            }
            return Ok(());
        };
        if conversation.kind == Kind::Errand {
            return Ok(());
        }
        let model = self.model_now(conversation)?;
        let Some(point) = self.point_of(&model) else {
            return Ok(());
        };
        if rest && compactions.reflecting.remove(&id) {
            return self.compact(compactions, id);
        }
        if rest && waits_idle(&model, context, point) {
            // From the end of its last turn, which a later word at
            // rest leaves be.
            compactions
                .idle
                .entry(id)
                .or_insert_with(|| (Instant::now(), context))
                .1 = context;
        } else {
            compactions.idle.remove(&id);
        }
        if context < point {
            compactions.asked.remove(&id);
            compactions.due.remove(&id);
            return Ok(());
        }
        if let Some(seen) = compactions.asked.get_mut(&id) {
            if live.compacting {
                *seen = true;
                return Ok(());
            }
            // A summary seen being made that left the context at the
            // point failed: the next chance asks again.
            if !*seen {
                return Ok(());
            }
            compactions.asked.remove(&id);
        }
        if live.compacting {
            return Ok(());
        }
        if rest {
            compactions.due.insert(id);
            if conversation.kind == Kind::Chat {
                self.change(Actor::Realm, |cx, _| {
                    reflections::before_compaction(cx, id)
                })?;
            }
            return Ok(());
        }
        // A turn that crossed the point ends first, so the chat can
        // reflect at rest before it is compacted.
        if !compactions.due.contains(&id)
            && context < point + point / 4
        {
            return Ok(());
        }
        let db = self.realm.store().connection();
        let turn = inputs::in_turn(db, id)?;
        if turn.is_empty() {
            return Ok(());
        }
        // Neither a reflection's turn nor one a chief kept whole,
        // by its first line or one steering it, is compacted; nor is
        // a turn begun before a reflection that still waits.
        for input in &turn {
            if input.kind == InputKind::Reflection
                || input.mark()?.defers_compaction()
            {
                return Ok(());
            }
        }
        if inputs::queued(db, id)?
            .iter()
            .any(|input| input.kind == InputKind::Reflection)
        {
            return Ok(());
        }
        self.compact(compactions, id)
    }

    /// The model `conversation` runs now: a chat's or a worker's
    /// follows its agent's choice, which can change after it began.
    fn model_now(
        &mut self,
        conversation: &Conversation,
    ) -> Result<ModelRef> {
        match conversation.kind {
            Kind::Chat | Kind::Worker => {
                let db = self.realm.store().connection();
                Ok(models::choose(
                    db,
                    &self.env.settings,
                    &self.env.overrides,
                    conversation.agent,
                )?
                .model)
            }
            Kind::Errand | Kind::Dream => conversation.model(),
        }
    }

    /// The compaction point of a conversation of `model`, under the
    /// realm's settings now.
    fn point_of(&self, model: &ModelRef) -> Option<u64> {
        point(
            self.env.settings.context_cap,
            self.providers.window(model),
        )
    }

    /// Asks `id` to compact now.
    fn compact(
        &mut self,
        compactions: &mut Compactions,
        id: ConversationId,
    ) -> Result<()> {
        self.change(Actor::Realm, |cx, _| {
            chats::compact_conversation(cx, id)
        })?;
        compactions.asked.insert(id, false);
        Ok(())
    }
}

/// When the next idle conversation is compacted before its cache
/// expires.
fn idle_due(compactions: Res<Compactions>) -> Option<Instant> {
    compactions
        .idle
        .values()
        .map(|(at, _)| *at)
        .min()
        .map(|at| at + CACHE_HOLDS - BEFORE_EXPIRY)
}

/// Compacts the idle conversations whose cache is about to let go and
/// that still wait near their point under the settings now; a chat
/// with turns it has not reflected on reflects first.
fn compact_idle(
    mut core: Core,
    mut compactions: ResMut<Compactions>,
) -> Result<()> {
    let now = Instant::now();
    let due = compactions
        .idle
        .iter()
        .filter(|(_, (at, _))| {
            *at + CACHE_HOLDS - BEFORE_EXPIRY <= now
        })
        .map(|(id, (at, context))| (*id, *at, *context))
        .collect::<Vec<_>>();
    for (id, at, context) in due {
        compactions.idle.remove(&id);
        // Its cache let go already: compacting now costs what the
        // next turn would.
        if at + CACHE_HOLDS <= now {
            continue;
        }
        let db = core.realm.store().connection();
        if inputs::is_busy(db, id)? {
            continue;
        }
        let conversation = super::get(db, id)?;
        let model = core.model_now(&conversation)?;
        let waits = core
            .point_of(&model)
            .is_some_and(|point| waits_idle(&model, context, point));
        if !waits {
            continue;
        }
        if conversation.kind == Kind::Chat
            && conversation.unreflected > 0
        {
            core.change(Actor::Realm, |cx, _| {
                reflections::before_compaction(cx, id)
            })?;
            compactions.reflecting.insert(id);
        } else {
            core.compact(&mut compactions, id)?;
        }
    }
    Ok(())
}
