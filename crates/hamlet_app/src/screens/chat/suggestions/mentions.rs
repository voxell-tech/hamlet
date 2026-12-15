//! The agents the field names after `@`: every living agent but the
//! one the chat is with, the Hand, its parent, its children and its
//! hamlet first, found by a part of the name, of its hamlet's name,
//! `hamlet.agent`, or the start of the address, and put in as their
//! chips.

use bevy::ecs::entity::Entity;
use bevy::ecs::name::Name;
use bevy::ecs::query::{With, Without};
use bevy::ecs::world::World;
use hamlet_client::realm::{self as agents, Identity, Left, LivesIn};
use hamlet_protocol::fuzzy;
use hamlet_protocol::signs::Sign;

use super::{Entry, Pick, Source};

pub(super) struct Mentions;

impl Source for Mentions {
    const SIGN: Sign = Sign::Mention;
    const LISTS: &str = "agents";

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
                pick: Pick::Reference {
                    words: match shown == address {
                        true => address.clone(),
                        false => format!("{address} ({shown})"),
                    },
                    address,
                },
            })
            .collect()
    }
}
