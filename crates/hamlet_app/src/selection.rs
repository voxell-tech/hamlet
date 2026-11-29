//! The selection kept between launches, by names that last, and made
//! again once the world has what it names.

use std::time::Duration;

use bevy::app::{App, PreUpdate, Startup, Update};
use bevy::ecs::entity::Entity;
use bevy::ecs::name::Name;
use bevy::ecs::query::{Has, With};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::schedule::{IntoScheduleConfigs, SystemCondition};
use bevy::ecs::system::{Query, Res, ResMut};
use bevy::ecs::world::World;
use bevy::time::{Real, Time};
use hamlet_client::realm::{HamletAgent, HamletId, Left};
use hamlet_core::panels::{DeskCapture, PanelSystems};
use hamlet_core::pick::{Selected, Thing, select};
use hamlet_core::remember::RememberAppExt;
use hamlet_core::roll::Roll;
use hamlet_realm::chief;
use serde::{Deserialize, Serialize};

/// The time a remembered selection is looked for before it is given
/// up: an agent removed since never comes. Longer than the first
/// reconnection tries, for a window opened before its server listens.
const PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Pending>()
        .remember::<Kept>("selected")
        .add_systems(Startup, seek)
        .add_systems(
            PreUpdate,
            reselect
                .run_if(|pending: Res<Pending>| pending.is_seeking())
                .in_set(PanelSystems::Follow),
        )
        // Nothing is noted over what is still to be selected again.
        .add_systems(
            Update,
            note_selected
                .run_if(
                    resource_changed::<Selected>
                        .or_eager(resource_changed::<Roll>),
                )
                .run_if(|pending: Res<Pending>| !pending.is_seeking())
                .after(DeskCapture),
        );
}

/// Something that was selected, by a name that lasts from one
/// launch to the next.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "what", content = "of", rename_all = "lowercase")]
pub enum Chosen {
    /// The first hamlet's lead, and its hall.
    Lead,
    Hall,
    /// An agent and its house, by the agent's address.
    Agent(String),
    House(String),
    /// The ruin of one that is gone.
    Ruin(String),
    /// A hamlet's common, by the hamlet's id.
    Hamlet(String),
    /// This window's chief, and its Hearth.
    Chief,
    Hearth,
}

/// The selection to make again once the world has it. Nothing is
/// selected until then.
#[derive(Resource, Default)]
pub(crate) struct Pending {
    chosen: Option<Chosen>,
    /// The real time it was first looked for.
    began: Option<Duration>,
}

impl Pending {
    /// A remembered selection is still looked for.
    pub(crate) fn is_seeking(&self) -> bool {
        self.chosen.is_some()
    }
}

/// The selection, by the names it is kept under.
#[derive(
    Resource, Clone, Default, PartialEq, Debug, Serialize, Deserialize,
)]
pub(crate) struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chosen: Option<Chosen>,
}

impl Chosen {
    /// `thing` by the addresses and ids it will still have at the
    /// next launch.
    fn of(
        names: &Query<&Name>,
        hamlets: &Query<&HamletId>,
        thing: Thing,
    ) -> Option<Chosen> {
        let name = |of: Entity| {
            names.get(of).ok().map(|name| name.as_str().to_string())
        };
        Some(match thing {
            Thing::Keeper => Chosen::Lead,
            Thing::Cottage => Chosen::Hall,
            Thing::Agent(agent) => Chosen::Agent(name(agent)?),
            Thing::House(agent) => Chosen::House(name(agent)?),
            Thing::Ruin(agent) => Chosen::Ruin(name(agent)?),
            Thing::Common(hamlet) => {
                Chosen::Hamlet(hamlets.get(hamlet).ok()?.0.clone())
            }
            Thing::Chief(_) => Chosen::Chief,
            Thing::ChiefPlace(_) => Chosen::Hearth,
            Thing::Library
            | Thing::Hand
            | Thing::Profile(_)
            | Thing::Clockwork(_)
            | Thing::Workbench(_) => {
                return None;
            }
        })
    }

    /// The thing it names, once the world has it.
    fn thing(&self, world: &mut World) -> Option<Thing> {
        // An agent by its address, living or gone as asked.
        let agent = |world: &mut World, name: &str, gone: bool| {
            world
                .query_filtered::<(Entity, &Name, Has<Left>), With<HamletAgent>>()
                .iter(world)
                .find(|(_, called, left)| {
                    called.as_str() == name && *left == gone
                })
                .map(|(agent, ..)| agent)
        };
        Some(match self {
            Chosen::Lead => Thing::Keeper,
            Chosen::Hall => Thing::Cottage,
            Chosen::Agent(name) => {
                Thing::Agent(agent(world, name, false)?)
            }
            Chosen::House(name) => {
                Thing::House(agent(world, name, false)?)
            }
            Chosen::Ruin(name) => {
                Thing::Ruin(agent(world, name, true)?)
            }
            Chosen::Hamlet(name) => Thing::Common(
                hamlet_client::realm::hamlet(world, name)?,
            ),
            Chosen::Chief | Chosen::Hearth => {
                let name = hamlet_hub::convo::chief_name(world);
                let chief = chief::named(world, &name)?;
                match self {
                    Chosen::Chief => Thing::Chief(chief),
                    _ => Thing::ChiefPlace(chief),
                }
            }
        })
    }
}

/// Looks for what was selected when the window last closed.
fn seek(kept: Res<Kept>, mut pending: ResMut<Pending>) {
    pending.chosen.clone_from(&kept.chosen);
}

/// Selects again what was selected when the window last closed, once
/// its hamlet and agents are in the world.
pub(crate) fn reselect(world: &mut World) {
    let Some(chosen) = world.resource::<Pending>().chosen.clone()
    else {
        return;
    };
    if world.resource::<Selected>().0.is_some() {
        // The chief was quicker.
        world.resource_mut::<Pending>().chosen = None;
        return;
    }
    match chosen.thing(world) {
        Some(thing) => {
            select(world, Some(thing));
            world.resource_mut::<Pending>().chosen = None;
        }
        None => {
            let now = world.resource::<Time<Real>>().elapsed();
            let mut pending = world.resource_mut::<Pending>();
            if now - *pending.began.get_or_insert(now) > PATIENCE {
                pending.chosen = None;
            }
        }
    }
}

/// Notes what is selected by its lasting names.
pub(crate) fn note_selected(
    selected: Res<Selected>,
    names: Query<&Name>,
    hamlets: Query<&HamletId>,
    mut kept: ResMut<Kept>,
) {
    let chosen = selected
        .0
        .and_then(|thing| Chosen::of(&names, &hamlets, thing));
    if kept.chosen != chosen {
        kept.chosen = chosen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_selected_is_selected_again_once_it_is_there() {
        let mut world = World::new();
        world.init_resource::<Time<Real>>();
        world.init_resource::<Selected>();
        world.init_resource::<hamlet_core::pick::Also>();
        world.init_resource::<Kept>();
        world.insert_resource(Pending {
            chosen: Some(Chosen::House("scout".into())),
            began: None,
        });
        // Its agent is not in the world yet: nothing is selected.
        reselect(&mut world);
        assert_eq!(world.resource::<Selected>().0, None);
        let scout =
            world.spawn((Name::new("scout"), HamletAgent)).id();
        reselect(&mut world);
        let house = Thing::House(scout);
        assert_eq!(world.resource::<Selected>().0, Some(house));
        assert!(world.resource::<Pending>().chosen.is_none());
        // And it is kept under the same name for the next launch.
        world.run_system_cached(note_selected).unwrap();
        assert_eq!(
            world.resource::<Kept>().chosen,
            Some(Chosen::House("scout".into()))
        );

        // One that never comes is given up, and nothing is selected.
        select(&mut world, None);
        world.insert_resource(Pending {
            chosen: Some(Chosen::Agent("nobody".into())),
            began: None,
        });
        reselect(&mut world);
        world.resource_mut::<Time<Real>>().advance_by(PATIENCE);
        reselect(&mut world);
        assert!(world.resource::<Pending>().is_seeking());
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(16));
        reselect(&mut world);
        assert!(!world.resource::<Pending>().is_seeking());
        assert_eq!(world.resource::<Selected>().0, None);
    }
}
