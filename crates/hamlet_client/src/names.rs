//! The server's words with the addresses in them read as names.
//!
//! The server writes of agents by their addresses, as `agent#59`, in
//! waits, notices and tool calls. A chief knows an agent by its name,
//! so the window shows the name where the address was written.

use std::collections::HashMap;

use bevy_app::App;
use bevy_ecs::name::Name;
use bevy_ecs::prelude::*;
use hamlet_protocol::address::Address;

use crate::realm::{Kind, Lead, Profile, Shown, hamlet_of};

/// The agents and profiles the window has seen go, by address, with
/// the names they had, so a line about one still names it.
#[derive(Resource, Default)]
struct Remembered(HashMap<String, String>);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Remembered>()
        .add_observer(remember::<Shown>)
        .add_observer(remember::<Profile>);
}

/// Keeps the name of an agent or a profile as it goes.
fn remember<C: Component + Named>(
    gone: On<Remove<C>>,
    named: Query<(&Name, &C)>,
    mut remembered: ResMut<Remembered>,
) {
    if let Ok((address, shown)) = named.get(gone.entity) {
        remembered
            .0
            .insert(address.as_str().to_string(), shown.shown());
    }
}

/// What a component of an agent or a profile is shown by.
trait Named {
    fn shown(&self) -> String;
}

impl Named for Shown {
    fn shown(&self) -> String {
        self.0.clone()
    }
}

impl Named for Profile {
    fn shown(&self) -> String {
        self.0.name.clone()
    }
}

/// The names the addresses of a realm are shown as.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Names {
    shown: HashMap<String, String>,
}

impl Names {
    /// The names of the agents, leads and profiles the window knows,
    /// as it knows them now. An agent that is gone is not here, so
    /// its address stays as written.
    pub fn of(world: &mut World) -> Self {
        let mut found = world
            .resource::<Remembered>()
            .0
            .iter()
            .map(|(address, name)| (address.clone(), name.clone()))
            .collect::<Vec<_>>();
        let mut agents =
            world.query::<(Entity, &Name, &Shown, &Kind)>();
        let agents = agents
            .iter(world)
            .map(|(agent, name, shown, _)| {
                (agent, name.as_str().to_string(), shown.0.clone())
            })
            .collect::<Vec<_>>();
        for (agent, address, shown) in agents {
            if world.get::<Lead>(agent).is_some()
                && let Some(hamlet) = hamlet_of(world, agent)
            {
                found.push((format!("lead@{hamlet}"), shown.clone()));
            }
            found.push((address, shown));
        }
        let mut profiles = world.query::<(&Name, &Profile)>();
        found.extend(profiles.iter(world).map(|(name, profile)| {
            (name.as_str().to_string(), profile.0.name.clone())
        }));
        Self::from_pairs(found)
    }

    /// The names of `pairs` of address and name. A name two share is
    /// shown with its address after it, to tell them apart; a name
    /// that is its address is left out.
    pub fn from_pairs(
        pairs: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        let pairs = pairs
            .into_iter()
            .filter(|(address, name)| {
                address != name
                    && !name.trim().is_empty()
                    && address.parse::<Address>().is_ok_and(|a| {
                        !matches!(
                            a,
                            Address::Hand
                                | Address::Lead { hamlet: None }
                        )
                    })
            })
            .collect::<HashMap<_, _>>();
        let mut count = HashMap::<&str, usize>::new();
        for name in pairs.values() {
            *count.entry(name).or_default() += 1;
        }
        let shown = pairs
            .iter()
            .map(|(address, name)| {
                let shown = match count[name.as_str()] {
                    1 => name.clone(),
                    _ => format!("{name} ({address})"),
                };
                (address.clone(), shown)
            })
            .collect();
        Self { shown }
    }

    /// `text` with each address of a known agent, worker, lead or
    /// profile written as its name.
    pub fn say(&self, text: &str) -> String {
        if self.shown.is_empty() {
            return text.to_string();
        }
        let mut said = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = next_address(rest) {
            let (before, found) = rest.split_at(at);
            said.push_str(before);
            let length = address_length(found);
            match self.shown.get(&found[..length]) {
                Some(name) => said.push_str(name),
                None => said.push_str(&found[..length]),
            }
            rest = &found[length..];
            // The text before the next one has no address, and a
            // letter before one makes it a part of a longer word.
            if length == 0 {
                break;
            }
        }
        said.push_str(rest);
        said
    }
}

const STARTS: [&str; 4] = ["agent#", "worker#", "profile#", "lead@"];

/// Where the first address that is no part of a longer word begins.
fn next_address(text: &str) -> Option<usize> {
    let mut from = 0;
    while from < text.len() {
        let (at, _) = STARTS
            .iter()
            .filter_map(|start| {
                text[from..].find(start).map(|at| (from + at, start))
            })
            .min_by_key(|(at, _)| *at)?;
        let joined =
            text[..at].chars().next_back().is_some_and(|c| {
                c.is_alphanumeric()
                    || c == '_'
                    || c == '#'
                    || c == '@'
            });
        if !joined && address_length(&text[at..]) > 0 {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// The bytes of the address at the start of `text`, or 0.
fn address_length(text: &str) -> usize {
    let Some(start) = STARTS.iter().find(|s| text.starts_with(*s))
    else {
        return 0;
    };
    let body = &text[start.len()..];
    let digits = *start != "lead@";
    let length = body
        .bytes()
        .take_while(|b| match digits {
            true => b.is_ascii_digit(),
            false => b.is_ascii_alphanumeric() || *b == b'-',
        })
        .count();
    // A longer word, as `agent#59x`, is none of ours.
    let after = body[length..].chars().next();
    match length > 0
        && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        true => start.len() + length,
        false => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(pairs: &[(&str, &str)]) -> Names {
        Names::from_pairs(
            pairs.iter().map(|(a, n)| (a.to_string(), n.to_string())),
        )
    }

    #[test]
    fn an_address_is_written_as_its_name() {
        let names =
            names(&[("agent#59", "Mira"), ("agent#7", "Ada")]);
        assert_eq!(
            names.say("hand wants to erase agent#59 for good"),
            "hand wants to erase Mira for good"
        );
        assert_eq!(
            names.say("to merge `agent#59` into agent#7."),
            "to merge `Mira` into Ada."
        );
    }

    #[test]
    fn an_unknown_address_or_a_longer_word_stays() {
        let names = names(&[("agent#5", "Mira")]);
        for text in [
            "agent#59",
            "agent#5x",
            "myagent#5",
            "agent#",
            "agent# 5",
            "hand and lead",
        ] {
            assert_eq!(names.say(text), text);
        }
        assert_eq!(names.say("agent#5, agent#5."), "Mira, Mira.");
    }

    #[test]
    fn two_agents_of_one_name_are_told_apart() {
        let names =
            names(&[("agent#1", "Mira"), ("agent#2", "Mira")]);
        assert_eq!(names.say("end agent#1"), "end Mira (agent#1)");
        assert_eq!(names.say("end agent#2"), "end Mira (agent#2)");
    }

    #[test]
    fn leads_and_profiles_are_named_too() {
        let names = names(&[
            ("lead@abc-1", "Sol"),
            ("profile#4", "Scout"),
            ("hand", "Tower"),
        ]);
        assert_eq!(
            names.say("lead@abc-1 asks profile#4, not hand."),
            "Sol asks Scout, not hand."
        );
    }
}
