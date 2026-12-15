//! What of the realm's can be sold: its agents, its hamlets and the
//! tools added by hand, each marked when a listing of the chief's
//! already sells it.

use bevy::ecs::entity::Entity;
use bevy::ecs::query::{With, Without};
use bevy::ecs::world::World;
use hamlet_client::realm::{
    HamletAgent, HouseSkills, Identity, Left, LivesIn, Purpose,
    lead_of, shown_of,
};
use hamlet_protocol::client::Packing;

use crate::bazaar::market::deal::hamlets_of;
use crate::bazaar::market::lot::{Kind, Meta, Sold};
use crate::bazaar::market::versions::shown;
use crate::bazaar::market::{Housed, Market};

/// The most letters of a hamlet's kind, which the realm's server
/// holds it to.
const KIND_LETTERS: usize = 60;

/// Something of the realm's that can be sold.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Item {
    /// The agent's id, the hamlet's id, or the tool's name.
    pub key: String,
    pub name: String,
    /// What it does, or what it holds.
    pub about: String,
    pub counts: Vec<String>,
    /// A listing of the chief's sells it already.
    pub listed: bool,
    pub wares: Packing,
}

/// The realm's items of `kind`.
pub(crate) fn items_of(world: &World, kind: Kind) -> Vec<Item> {
    let mine = &world.resource::<Market>().mine;
    let mut items = match kind {
        Kind::Agent => agents(world),
        Kind::Hamlet => hamlets(world),
        Kind::Tools => tools(world),
    };
    for item in &mut items {
        item.listed = mine
            .iter()
            .filter(|sold| sold.listing.kind == kind)
            .any(|sold| sells(world, sold, item));
    }
    items
}

/// The item of the realm's that `sold` sells, if it is still there:
/// the one it was made from at this desk, else the one its package
/// names, else the one its title names.
pub(crate) fn source_of(world: &World, sold: &Sold) -> Option<Item> {
    let all = items_of(world, sold.listing.kind);
    let made = world
        .resource::<super::Desk>()
        .sources
        .get(&sold.listing.id);
    all.iter()
        .find(|item| Some(&item.key) == made)
        .or_else(|| all.iter().find(|item| named_by(sold, item)))
        .cloned()
}

/// Whether `sold` sells `item`.
fn sells(world: &World, sold: &Sold, item: &Item) -> bool {
    let made = world
        .resource::<super::Desk>()
        .sources
        .get(&sold.listing.id);
    Some(&item.key) == made || named_by(sold, item)
}

/// Whether the package or the title of `sold` names `item`.
fn named_by(sold: &Sold, item: &Item) -> bool {
    let slug = slug(&item.name);
    let package = match sold.listing.meta() {
        Some(Meta::Agent(agent)) => Some(agent.name.as_str()),
        Some(Meta::Hamlet(hamlet)) => Some(hamlet.name.as_str()),
        _ => None,
    };
    let by_package = package.is_some_and(|named| {
        named == slug || named.starts_with(&format!("{slug}-"))
    });
    by_package || shown(sold).title.eq_ignore_ascii_case(&item.name)
}

/// `name` as the bazaar names a package: lowercase letters and
/// digits, a `-` between words.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for letter in name.chars() {
        if letter.is_ascii_alphanumeric() {
            out.push(letter.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(32).collect()
}

fn counted(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        _ => format!("{count} {noun}s"),
    }
}

/// A living agent of the realm.
struct Living {
    id: u64,
    name: String,
    hamlet: String,
    purpose: String,
    skills: usize,
}

/// The living agents of the realm, by hamlet then name.
fn living(world: &World) -> Vec<Living> {
    let Some(mut query) = world.try_query_filtered::<(
        Entity,
        &Identity,
        &LivesIn,
    ), (With<HamletAgent>, Without<Left>)>() else {
        return Vec::new();
    };
    let mut all = query
        .iter(world)
        .map(|(agent, identity, lives)| Living {
            id: identity.0.0,
            name: shown_of(world, agent),
            hamlet: shown_of(world, lives.0),
            purpose: world
                .get::<Purpose>(agent)
                .map_or(String::new(), |one| one.0.clone()),
            skills: world
                .get::<HouseSkills>(agent)
                .map_or(0, |one| one.0.len()),
        })
        .collect::<Vec<_>>();
    all.sort_by(|a, b| {
        (&a.hamlet, &a.name, a.id).cmp(&(&b.hamlet, &b.name, b.id))
    });
    all
}

fn agents(world: &World) -> Vec<Item> {
    living(world)
        .into_iter()
        .map(|agent| Item {
            key: agent.id.to_string(),
            about: match agent.purpose.is_empty() {
                true => format!("{} of {}", agent.name, agent.hamlet),
                false => agent.purpose,
            },
            counts: vec![counted(agent.skills, "skill")],
            listed: false,
            wares: Packing::Agent {
                agent: hamlet_protocol::client::AgentId(agent.id),
                notes: false,
            },
            name: agent.name,
        })
        .collect()
}

fn hamlets(world: &World) -> Vec<Item> {
    let living = living(world);
    hamlets_of(world)
        .into_iter()
        .map(|(id, name)| {
            let here = living
                .iter()
                .filter(|agent| agent.hamlet == name)
                .count();
            let about = lead_of(world, &id)
                .and_then(|lead| world.get::<Purpose>(lead))
                .map(|one| one.0.trim().to_string())
                .filter(|one| !one.is_empty())
                .unwrap_or_else(|| format!("The hamlet {name}"));
            let kind =
                about.chars().take(KIND_LETTERS).collect::<String>();
            Item {
                key: id.clone(),
                about,
                counts: vec![counted(here, "agent")],
                listed: false,
                wares: Packing::Hamlet {
                    hamlet: id,
                    kind,
                    notes: false,
                },
                name,
            }
        })
        .collect()
}

fn tools(world: &World) -> Vec<Item> {
    let Some(Ok(tools)) = &world.resource::<Housed>().tools else {
        return Vec::new();
    };
    tools
        .iter()
        .map(|tool| Item {
            key: tool.name.clone(),
            name: tool.name.clone(),
            about: tool.description.clone(),
            counts: Vec::new(),
            listed: false,
            wares: Packing::Tools {
                tools: vec![tool.name.clone()],
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_slugged_as_the_bazaar_names_a_package() {
        assert_eq!(slug("Lighthouse Keeper"), "lighthouse-keeper");
        assert_eq!(slug("  Tutor -- Owl! "), "tutor-owl");
        assert_eq!(slug("!!!"), "");
    }
}
