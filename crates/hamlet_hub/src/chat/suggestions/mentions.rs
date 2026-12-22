//! The agents the field names after `@`: every living agent but the
//! one the chat is with, the Hand, its parent, its children and its
//! hamlet first, found by a part of the name, of its hamlet's name,
//! `hamlet.agent`, or the start of the address, and put in as their
//! chips.

use bevy::ecs::entity::Entity;
use bevy::ecs::name::Name;
use bevy::ecs::query::{With, Without};
use bevy::ecs::world::World;
use hamlet_core::client::realm::{
    self as agents, Identity, Left, LivesIn,
};
use hamlet_core::protocol::fuzzy;
use hamlet_core::protocol::signs::Sign;

use super::{Entry, Pick, Source};

pub(super) struct Mentions;

impl Source for Mentions {
    const SIGN: Sign = Sign::Mention;
    const LISTS: &str = "agents (name or hamlet.agent)";

    fn entries(world: &World, hub: Entity, rest: &str) -> Vec<Entry> {
        let Some(agent) =
            crate::convo::of(world, hub).map(|convo| convo.agent)
        else {
            return Vec::new();
        };
        let Some(mut living) = world.try_query_filtered::<
            (Entity, &Name, Option<&LivesIn>),
            (With<Identity>, Without<Left>),
        >() else {
            return Vec::new();
        };
        let mut found = living
            .iter(world)
            .filter(|(other, ..)| *other != agent)
            .filter_map(|(entity, address, home)| {
                let shown = agents::shown_of(world, entity);
                let address = address.as_str().to_owned();
                let hamlet =
                    home.map(|home| agents::shown_of(world, home.0));
                let score = fuzzy::score(
                    rest,
                    hamlet.as_deref(),
                    &shown,
                    &address,
                )?;
                let kin = agents::kin(world, agent, entity);
                Some(((kin, score), shown, address, hamlet))
            })
            .collect::<Vec<_>>();
        // The nearest first, then the closest matches.
        found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        found
            .into_iter()
            .map(|(_, shown, address, hamlet)| Entry {
                title: format!("@{shown}"),
                detail: match hamlet {
                    Some(hamlet) => format!("{address} in {hamlet}"),
                    None => address.clone(),
                },
                pick: Pick::Mention {
                    shown,
                    address: address.clone(),
                },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use hamlet_core::client::realm::{Shown, hamlet, named};

    use super::*;
    use crate::testing::{panel_app, seat_hand};

    /// The titles listed for `rest` in the hand's chat, where
    /// agent#2 is "Hamlet Lead" in the hamlet "Hamlet".
    fn listed(rest: &str) -> Vec<String> {
        let mut app = panel_app();
        seat_hand(&mut app);
        let world = app.world_mut();
        let lead = named(world, "agent#2").unwrap();
        world.entity_mut(lead).insert(Shown("Hamlet Lead".into()));
        let home = hamlet(world, "home").unwrap();
        world.entity_mut(home).insert(Name::new("Hamlet"));
        let hub = crate::testing::hub(&mut app);
        Mentions::entries(app.world(), hub, rest)
            .into_iter()
            .map(|entry| entry.title)
            .collect()
    }

    #[test]
    fn picking_an_agent_puts_its_mention_in_the_field() {
        let mut app = panel_app();
        seat_hand(&mut app);
        let world = app.world_mut();
        let lead = named(world, "agent#2").unwrap();
        world.entity_mut(lead).insert(Shown("Hamlet Lead".into()));
        let hub = crate::testing::hub(&mut app);
        let picks = Mentions::entries(app.world(), hub, "lea")
            .into_iter()
            .map(|entry| match entry.pick {
                Pick::Mention { shown, address } => {
                    format!("{shown} <{address}>")
                }
                _ => String::new(),
            })
            .collect::<Vec<_>>();
        assert!(
            picks.contains(&"Hamlet Lead <agent#2>".to_string()),
            "{picks:?}"
        );
    }

    #[test]
    fn a_hamlet_dot_and_a_part_of_the_name_lists_the_agent() {
        for rest in
            ["hamlet.lea", "ham.lea", "hamlet.", ".lead", "lea"]
        {
            assert!(
                listed(rest).contains(&"@Hamlet Lead".to_string()),
                "{rest}"
            );
        }
        assert!(listed("other.lea").is_empty());
        assert!(
            listed("hamlet lead")
                .contains(&"@Hamlet Lead".to_string())
        );
    }
}
