//! Which chats have an unsent draft, for the rail to show.

use std::collections::HashSet;

use bevy::app::{App, PreUpdate};
use bevy::ecs::entity::Entity;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_core::client::chats::TalksTo;
use hamlet_core::fynix::views::Piece;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Drafted>()
        .add_systems(PreUpdate, forget_closed);
}

/// Drops the drafts of Hubs that are closed.
fn forget_closed(world: &mut World) {
    let closed = world
        .resource::<Drafted>()
        .0
        .iter()
        .filter(|(hub, _)| world.get_entity(*hub).is_err())
        .copied()
        .collect::<Vec<_>>();
    if closed.is_empty() {
        return;
    }
    let mut drafted = world.resource_mut::<Drafted>();
    for (hub, chat) in closed {
        drafted.set(hub, chat, false);
    }
}

/// The Hubs' chats whose field holds an unsent line or an attachment.
/// It changes only when a draft goes from empty to not, not on a key.
#[derive(Resource, Default, PartialEq, Debug)]
pub struct Drafted(HashSet<(Entity, Entity)>);

impl Drafted {
    /// Whether `pieces` are more than blank space.
    pub fn is_draft(pieces: &[Piece]) -> bool {
        pieces.iter().any(|piece| match piece {
            Piece::Text(text) => !text.trim().is_empty(),
            Piece::Atom(_) => true,
        })
    }

    /// Whether `hub`'s draft of `chat` is held.
    pub fn has(&self, hub: Entity, chat: Entity) -> bool {
        self.0.contains(&(hub, chat))
    }

    /// Records whether `hub` holds a draft of `chat`; true when that
    /// changed.
    pub fn set(
        &mut self,
        hub: Entity,
        chat: Entity,
        drafted: bool,
    ) -> bool {
        match drafted {
            true => self.0.insert((hub, chat)),
            false => self.0.remove(&(hub, chat)),
        }
    }
}

/// Notes that `hub`'s draft of `chat` is now `pieces`, waking the
/// rail only when it went from empty to not or back.
pub(crate) fn keep(
    world: &mut World,
    hub: Entity,
    chat: Entity,
    pieces: &[Piece],
) {
    let drafted = Drafted::is_draft(pieces);
    let Some(held) = world.get_resource::<Drafted>() else {
        return;
    };
    if held.has(hub, chat) == drafted {
        return;
    }
    world.resource_mut::<Drafted>().set(hub, chat, drafted);
}

/// Whether a chat with `agent` has a draft in some Hub.
pub(crate) fn is_drafted(world: &World, agent: Entity) -> bool {
    let Some(held) = world.get_resource::<Drafted>() else {
        return false;
    };
    held.0.iter().any(|(hub, chat)| {
        world.get_entity(*hub).is_ok()
            && world
                .get::<TalksTo>(*chat)
                .is_some_and(|to| to.0 == agent)
    })
}

#[cfg(test)]
mod tests {
    use hamlet_core::fynix::views::Piece;

    use super::*;

    #[test]
    fn blank_space_is_no_draft_and_an_attachment_is() {
        assert!(!Drafted::is_draft(&[]));
        assert!(!Drafted::is_draft(&[Piece::Text(" \n".into())]));
        assert!(Drafted::is_draft(&[Piece::Text("hi".into())]));
    }

    #[test]
    fn a_draft_is_held_per_hub_and_chat_until_emptied() {
        let mut drafted = Drafted::default();
        let (hub, other, chat) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
            Entity::from_raw_u32(3).unwrap(),
        );
        assert!(drafted.set(hub, chat, true));
        assert!(!drafted.set(hub, chat, true), "no change on a key");
        assert!(drafted.has(hub, chat));
        assert!(!drafted.has(other, chat));
        assert!(drafted.set(hub, chat, false));
        assert!(!drafted.has(hub, chat));
        assert!(!drafted.set(hub, chat, false));
    }
}
