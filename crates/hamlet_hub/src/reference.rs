//! Addresses of hamlets, agents and profiles, copied, and drawn as
//! mentions: `@agent#3` as the agent's name.

use bevy::app::{App, PreUpdate};
use bevy::ecs::entity::Entity;
use bevy::ecs::lifecycle::RemovedComponents;
use bevy::ecs::name::Name;
use bevy::ecs::query::{Changed, Or};
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use hamlet_core::client::realm::{
    self as agents, HamletId, Identity, Lead, Left, Profile, Shown,
};
use hamlet_core::desktop::clipboard::CopyRich;
use hamlet_core::panels::PanelSystems;
use hamlet_core::protocol::address::{Address, is_mention};
use hamlet_core::ui::AnyView;
use hamlet_core::ui::markdown::{AgentLinks, mention};

use crate::convo::{talk_to, talk_to_hand};
use crate::hub;

/// The attribute rich text carries the words of a reference in.
const ATTRIBUTE: &str = "data-hamlet-reference";

pub(crate) fn plugin(app: &mut App) {
    app.insert_resource(links()).add_systems(
        PreUpdate,
        named_moved.in_set(PanelSystems::Bind),
    );
}

/// The addresses the chat takes as mentions, and the names it draws
/// them as.
pub(crate) fn links() -> AgentLinks {
    AgentLinks {
        is_address: is_mention,
        name: name_of_address,
        address: address_of_mention,
        generation: 0,
    }
}

/// What a mention opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Named {
    Agent(Entity),
    Profile(Entity),
}

/// The canonical address for a mention token, including aliases.
fn address_of_mention(world: &World, text: &str) -> Option<String> {
    if let Some(address) =
        hamlet_core::client::names::mention(world, text)
    {
        return Some(address);
    }
    match named(world, text) {
        Some(Named::Agent(agent)) => {
            Some(agents::name_of(world, agent))
        }
        Some(Named::Profile(profile)) => {
            Some(agents::profile_address(
                world.get::<Profile>(profile)?.0.id,
            ))
        }
        None => None,
    }
}

/// The name of what `address` names, as a mention is drawn.
fn name_of_address(world: &World, address: &str) -> Option<String> {
    let canonical = address_of_mention(world, address)?;
    match named(world, &canonical)? {
        Named::Agent(agent) => Some(agents::shown_of(world, agent)),
        Named::Profile(profile) => {
            Some(world.get::<Profile>(profile)?.0.name.clone())
        }
    }
}

/// Opens what the mention of `address` names: a chat with an agent,
/// the Hand, or a profile.
pub(crate) fn open_address(world: &mut World, address: &str) {
    match named(world, address) {
        Some(Named::Agent(agent))
            if agents::hand(world) == Some(agent) =>
        {
            talk_to_hand(world);
        }
        Some(Named::Agent(agent)) => talk_to(world, agent),
        Some(Named::Profile(profile)) => {
            hub::open_profile(world, profile);
        }
        None => {}
    }
}

/// Copies `hamlet` as `hamlet <id> (<name>)`.
pub(crate) fn copy_hamlet(world: &mut World, hamlet: Entity) {
    let Some(id) =
        world.get::<HamletId>(hamlet).map(|id| id.0.clone())
    else {
        return;
    };
    let name = agents::shown_of(world, hamlet);
    copy(world, format!("hamlet {id} ({name})"));
}

/// Copies `agent` as the mention of its address, `@agent#3`.
pub(crate) fn copy_agent(world: &mut World, agent: Entity) {
    // An agent's name, which commands know it by, is its address.
    let address = agents::name_of(world, agent);
    if address.is_empty() {
        return;
    }
    copy(world, format!("@{address}"));
}

fn copy(world: &mut World, text: String) {
    let escaped = escape(&text);
    let html =
        format!("<span {ATTRIBUTE}=\"{escaped}\">{escaped}</span>");
    world.trigger(CopyRich { text, html });
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The living agent or the profile `address` names.
fn named(world: &World, address: &str) -> Option<Named> {
    let agent = match address.parse::<Address>().ok()? {
        Address::Profile(id) => {
            return agents::profile(world, id).map(Named::Profile);
        }
        Address::Hand => agents::hand(world),
        Address::Lead { hamlet } => agents::lead_of(world, &hamlet?),
        address @ (Address::Agent(_) | Address::Worker(_)) => {
            agents::named(world, &address.to_string())
        }
    }?;
    world
        .get::<Left>(agent)
        .is_none()
        .then_some(Named::Agent(agent))
}

/// The name of `agent` as a plain mention in the chat.
pub(crate) fn agent_mention(world: &World, agent: Entity) -> AnyView {
    mention(agents::shown_of(world, agent))
}

/// Has mentions drawn again when what they name changes.
fn named_moved(
    moved: Query<
        (),
        Or<(
            Changed<Name>,
            Changed<Shown>,
            Changed<Left>,
            Changed<Lead>,
            Changed<Profile>,
        )>,
    >,
    mut gone: (
        RemovedComponents<Identity>,
        RemovedComponents<Lead>,
        RemovedComponents<Profile>,
    ),
    mut links: ResMut<AgentLinks>,
) {
    let lost = gone.0.read().count()
        + gone.1.read().count()
        + gone.2.read().count();
    if lost > 0 || !moved.is_empty() {
        links.generation = links.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::panel_app;

    /// A file's name has a dot, as a `hamlet.agent` mention does.
    #[test]
    fn a_picture_or_file_written_with_a_dot_is_no_mention() {
        use hamlet_core::ui::markdown::{Kind, Target, parse};

        for path in
            ["/repo/target/day.png", "<a b/day.png>", "day.png"]
        {
            let blocks = parse(
                &format!("**Day**\n![Town by day]({path})"),
                links().is_address,
            );
            assert!(
                matches!(
                    &blocks.last().unwrap().kind,
                    Kind::Picture { .. }
                ),
                "{path}: {blocks:?}"
            );
        }
        for path in ["/repo/src/main.rs", "main.rs"] {
            let blocks =
                parse(&format!("[it]({path})"), links().is_address);
            let Kind::Paragraph(spans) = &blocks[0].kind else {
                panic!("{blocks:?}");
            };
            assert_eq!(
                spans[0].link,
                Some(Target::Path(path.into()))
            );
        }
    }

    #[test]
    fn a_mention_alias_resolves_to_its_agents_address_and_name() {
        let mut app = panel_app();
        let world = app.world_mut();
        let home = hamlet_core::client::realm::hamlet(world, "home")
            .unwrap();
        world.entity_mut(home).insert(Name::new("Fynix"));
        let lead = agents::named(world, "agent#2").unwrap();
        world.entity_mut(lead).insert(Shown("Fynix Lead".into()));
        app.update();
        let world = app.world();
        assert_eq!(
            address_of_mention(world, "Fynix.Fynix Lead").as_deref(),
            Some("agent#2")
        );
        assert_eq!(
            name_of_address(world, "Fynix.Fynix Lead").as_deref(),
            Some("Fynix Lead")
        );
        assert_eq!(address_of_mention(world, "Fynix nobody"), None);
    }

    #[test]
    fn a_mention_is_named_by_what_its_address_names() {
        let mut app = panel_app();
        let ada = agents::named(app.world_mut(), "agent#2").unwrap();
        let world = app.world();
        assert_eq!(
            name_of_address(world, "agent#2"),
            Some(agents::shown_of(world, ada))
        );
        assert_eq!(name_of_address(world, "agent#99"), None);
        assert_eq!(name_of_address(world, "nobody"), None);
    }
}
