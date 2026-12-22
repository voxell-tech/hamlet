//! The server's words with the addresses in them read as names.
//!
//! The server writes of agents by their addresses, as `agent#59`, in
//! waits, notices and tool calls. A chief knows an agent by its name,
//! so the window shows the name where the address was written.

use std::collections::HashMap;

use bevy_app::{App, PreUpdate};
use bevy_ecs::name::Name;
use bevy_ecs::prelude::*;
use bevy_ecs::system::{SystemParam, SystemState};
use hamlet_protocol::address::{Address, named_parts, same_name};

use crate::realm::{
    HamletId, Kind, Lead, LivesIn, Profile, Shown, profile_address,
};

/// The agents and profiles the window has seen go, by address, with
/// the names they had, so a line about one still names it.
#[derive(Resource, Default)]
struct Remembered(HashMap<String, String>);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Remembered>()
        .init_resource::<Names>()
        .add_observer(remember::<Shown>)
        .add_observer(remember::<Profile>)
        .add_systems(PreUpdate, keep.run_if(moved));
}

/// Keeps the name of an agent or a profile as it goes.
fn remember<C: Component + Named>(
    gone: On<Remove<C>>,
    named: Query<(&Name, &C)>,
    mut remembered: ResMut<Remembered>,
) {
    if let Ok((name, component)) = named.get(gone.entity) {
        let (address, shown) = component.called(name);
        remembered.0.insert(address, shown);
    }
}

/// A component of an agent or a profile, with its `Name`, says its
/// address and what it is shown by.
trait Named {
    fn called(&self, name: &Name) -> (String, String);
}

impl Named for Shown {
    /// An agent's `Name` is its address.
    fn called(&self, name: &Name) -> (String, String) {
        (name.as_str().to_string(), self.0.clone())
    }
}

impl Named for Profile {
    /// A profile's `Name` is its name.
    fn called(&self, name: &Name) -> (String, String) {
        (profile_address(self.0.id), name.as_str().to_string())
    }
}

/// Whether a name or an address may have changed.
fn moved(
    changed: Query<
        (),
        Or<(
            Changed<Shown>,
            Changed<Name>,
            Changed<Profile>,
            Added<Lead>,
        )>,
    >,
    remembered: Res<Remembered>,
) -> bool {
    !changed.is_empty() || remembered.is_changed()
}

/// Keeps the [`Names`] resource to the realm.
fn keep(directory: Directory, mut names: ResMut<Names>) {
    *names = directory.names();
}

/// Everything that is named by an address.
#[derive(SystemParam)]
struct Directory<'w, 's> {
    remembered: Res<'w, Remembered>,
    agents: Query<
        'w,
        's,
        (
            &'static Name,
            &'static Shown,
            Has<Lead>,
            Option<&'static LivesIn>,
        ),
        With<Kind>,
    >,
    hamlets: Query<'w, 's, (&'static HamletId, &'static Name)>,
    profiles: Query<'w, 's, (&'static Name, &'static Profile)>,
}

impl Directory<'_, '_> {
    fn names(&self) -> Names {
        let mut found = self
            .remembered
            .0
            .iter()
            .map(|(address, name)| (address.clone(), name.clone()))
            .collect::<Vec<_>>();
        let mut aliases = Vec::new();
        for (address, shown, lead, lives) in &self.agents {
            found.push((
                address.as_str().to_string(),
                shown.0.clone(),
            ));
            let hamlet = lives.and_then(|lives| {
                self.hamlets
                    .get(lives.0)
                    .ok()
                    .map(|(id, name)| (&id.0, name.as_str()))
            });
            if let Some((id, name)) = hamlet {
                if lead {
                    aliases.push((
                        format!("lead@{id}"),
                        address.as_str().to_string(),
                    ));
                }
                let address = address.as_str().to_string();
                let name = name.to_string();
                aliases.push((
                    hamlet_alias(&name, &shown.0),
                    address.clone(),
                ));
                aliases.push((hamlet_alias(id, &shown.0), address));
            }
        }
        found.extend(
            self.profiles
                .iter()
                .map(|(name, profile)| profile.called(name)),
        );
        Names::from_pairs(found, aliases)
    }
}

/// The names the addresses of a realm are shown as.
#[derive(Resource, Debug, Default, PartialEq, Eq)]
pub struct Names {
    shown: HashMap<String, Called>,
}

fn hamlet_alias(hamlet: &str, agent: &str) -> String {
    format!("{}.{}", hamlet.trim(), agent.trim()).to_lowercase()
}

/// What an address is shown as.
#[derive(Debug, PartialEq, Eq)]
struct Called {
    /// The name, with its address after it where two share it.
    shown: String,
    name: String,
    address: String,
}

impl Names {
    /// The names of the agents, leads and profiles the window knows,
    /// as it knows them now, read from the world itself.
    pub fn of(world: &mut World) -> Self {
        SystemState::<Directory>::new(world)
            .get(world)
            .map(|directory| directory.names())
            .unwrap_or_default()
    }

    /// The names of `pairs` of address and name, and of the
    /// `aliases` (alias, address) that are other addresses of the
    /// same. A name two share is shown with its address after it, to
    /// tell them apart; a name that is its address is left out.
    pub fn from_pairs(
        pairs: impl IntoIterator<Item = (String, String)>,
        aliases: impl IntoIterator<Item = (String, String)>,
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
        // An agent and a profile of one name are told apart already.
        let profile = |address: &str| address.starts_with("profile#");
        let mut count = HashMap::<(bool, &str), usize>::new();
        for (address, name) in &pairs {
            *count.entry((profile(address), name)).or_default() += 1;
        }
        let mut shown = pairs
            .iter()
            .map(|(address, name)| {
                let shown =
                    match count[&(profile(address), name.as_str())] {
                        1 => name.clone(),
                        _ => format!("{name} ({address})"),
                    };
                (
                    address.clone(),
                    Called {
                        shown,
                        name: name.clone(),
                        address: address.clone(),
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        for (alias, address) in aliases {
            if let Some(found) = shown.get(&address) {
                let found = Called {
                    shown: found.shown.clone(),
                    name: found.name.clone(),
                    address: found.address.clone(),
                };
                shown.insert(alias.to_lowercase(), found);
            }
        }
        Self { shown }
    }

    /// What `address` is shown as, if it is known.
    pub fn name(&self, address: &str) -> Option<&str> {
        self.shown.get(address).map(|found| found.shown.as_str())
    }

    /// The address for a mention `token`, without its `@`: an
    /// address, a lead alias, or a unique `<hamlet>.<agent>` name.
    pub fn mention(&self, token: &str) -> Option<String> {
        let token = token.to_lowercase();
        if let Some(found) = self.shown.get(&token) {
            return Some(found.address.clone());
        }
        for (hamlet, agent) in named_parts(&token) {
            let alias = hamlet_alias(hamlet, agent);
            if let Some(found) = self.shown.get(&alias) {
                return Some(found.address.clone());
            }
        }
        let mut matches = self
            .shown
            .values()
            .filter(|found| same_name(&found.name, &token));
        let first = matches.next()?;
        matches
            .all(|other| other.address == first.address)
            .then(|| first.address.clone())
    }

    /// The display name for a mention token, if it names someone.
    pub fn mention_name(&self, token: &str) -> Option<String> {
        let address = self.mention(token)?;
        self.shown.get(&address).map(|found| found.shown.clone())
    }

    /// `text` with each address of a known agent, worker, lead or
    /// profile written as its name. The name an address is written
    /// with, as in `agent#3 (Mira)`, is not said twice.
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
            rest = &found[length..];
            match self.shown.get(&found[..length]) {
                Some(known) => {
                    said.push_str(&known.shown);
                    if let Some(after) = rest
                        .strip_prefix(" (")
                        .and_then(|r| r.strip_prefix(&known.name))
                        .and_then(|r| r.strip_prefix(')'))
                    {
                        rest = after;
                    }
                }
                None => said.push_str(&found[..length]),
            }
        }
        said.push_str(rest);
        said
    }
}

/// The canonical address for a mention token, without its `@`.
pub fn mention(world: &World, token: &str) -> Option<String> {
    world.get_resource::<Names>()?.mention(token)
}

/// The current display name for a mention token, without its `@`.
pub fn mention_name(world: &World, token: &str) -> Option<String> {
    world.get_resource::<Names>()?.mention_name(token)
}

/// `text` with the addresses in it said as names, as far as the
/// window knows them.
pub fn say(world: &World, text: &str) -> String {
    world
        .get_resource::<Names>()
        .map_or_else(|| text.to_string(), |names| names.say(text))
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

    fn names_of(pairs: &[(&str, &str)]) -> Names {
        names(pairs)
    }

    fn names(pairs: &[(&str, &str)]) -> Names {
        Names::from_pairs(
            pairs.iter().map(|(a, n)| (a.to_string(), n.to_string())),
            [],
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
        let names = Names::from_pairs(
            [
                ("agent#2".to_string(), "Sol".to_string()),
                ("profile#4".to_string(), "Scout".to_string()),
                ("hand".to_string(), "Tower".to_string()),
            ],
            [("lead@abc-1".to_string(), "agent#2".to_string())],
        );
        assert_eq!(
            names.say("lead@abc-1 asks profile#4, not hand."),
            "Sol asks Scout, not hand."
        );
        // A lead under two addresses is one agent, not two of a name.
        assert_eq!(names.say("agent#2"), "Sol");
    }

    #[test]
    fn mention_aliases_resolve_to_the_canonical_address_and_name() {
        let names = Names::from_pairs(
            [
                ("agent#2".to_string(), "Sol".to_string()),
                ("agent#4".to_string(), "Scout".to_string()),
            ],
            [
                ("fynix.sol".to_string(), "agent#2".to_string()),
                ("fynix.scout".to_string(), "agent#4".to_string()),
            ],
        );
        assert_eq!(names.mention("agent#2"), Some("agent#2".into()));
        assert_eq!(
            names.mention("FYNIX.SOL"),
            Some("agent#2".into())
        );
        assert_eq!(
            names.mention_name("fynix.sol"),
            Some("Sol".into())
        );
        assert_eq!(names.mention("fynix"), None);
        // A unique shown name is an alias too.
        assert_eq!(names.mention("sol"), Some("agent#2".into()));
    }

    #[test]
    fn a_shared_name_does_not_resolve_as_an_alias() {
        let names =
            names_of(&[("agent#1", "Mira"), ("agent#2", "Mira")]);
        assert_eq!(names.mention("mira"), None);
    }

    #[test]
    fn a_name_written_after_its_address_is_said_once() {
        let names = names(&[("agent#3", "Mira"), ("agent#4", "Ada")]);
        assert_eq!(
            names.say("copied agent#3 (Mira) and agent#4 (Mira)."),
            "copied Mira and Ada (Mira)."
        );
        let twins =
            names_of(&[("agent#1", "Mira"), ("agent#2", "Mira")]);
        assert_eq!(
            twins.say("agent#1 (Mira) went"),
            "Mira (agent#1) went"
        );
    }
}
