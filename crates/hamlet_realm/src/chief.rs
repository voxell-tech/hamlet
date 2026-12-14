//! A chief in the world (docs/chief.md): its place, the Hearth, its
//! mascot, and the Wickstep that carries the mascot to whoever the
//! chief talks to.

mod dress;
pub mod look;
pub mod mascot;
pub mod place;
mod settle;
#[cfg(test)]
mod tests;
pub mod wickstep;

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use bevy::prelude::*;

pub use self::look::{Cloak, Hat, Holds, Light, Look};
pub use self::wickstep::{Mascot, Phase, Stay};
use crate::generator::land::Land;
use crate::hand::PlaySettings;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ChiefSettings>()
        .init_resource::<PlaySettings>()
        .add_observer(settle::leave)
        .add_systems(Startup, wickstep::prepare)
        .add_systems(
            Update,
            (
                settle::settle.in_set(Settling),
                settle::hold_ground.run_if(
                    resource_changed::<Land>
                        .or_eager(resource_changed::<ChiefSettings>)
                        .or_eager(any_match_filter::<Changed<Place>>)
                        .or_eager(any_component_removed::<Place>)
                        .or_eager(any_match_filter::<Added<Grounds>>)
                        .or_eager(any_component_removed::<Grounds>),
                ),
                dress::dress,
                wickstep::step,
                (dress::animate, wickstep::cast, dress::light),
                mascot::stand,
            )
                .chain()
                .in_set(crate::RealmSystems::Act),
        );
}

/// On a place that is not a town and not on the terrace: the middle
/// and the radius of the ground it keeps level and clear of trees.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Grounds(pub Vec2, pub f32);

/// A chief's place, its mascot and the Wickstep that carries it.
#[derive(Resource, Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChiefSettings {
    /// The mascot's size, over the size it is built at.
    pub size: f32,
    /// Seconds a Wickstep takes to go out, stays dark, and takes to
    /// come in.
    pub out_time: f32,
    pub dark_time: f32,
    pub in_time: f32,
    /// The rune circle of a Wickstep: its reach, how far over the
    /// ground it lies and how bright it is.
    pub rune_radius: f32,
    pub rune_lift: f32,
    pub rune_light: f32,
    /// The motes of a Wickstep: how many at full quality, the
    /// seconds each lasts, how high they rise, how far they spread
    /// and their size.
    pub motes: u32,
    pub mote_time: f32,
    pub mote_rise: f32,
    pub mote_spread: f32,
    pub mote_size: f32,
    /// The wick, and the motes with it: how bright it is drawn, the
    /// light it throws and how far, and how many times brighter
    /// it flares on arriving.
    pub wick_light: f32,
    pub lamp: f32,
    pub lamp_range: f32,
    pub flare: f32,
    /// Brightness of the orb on a chief's roof and of the waystone's
    /// ring, and of the lantern over the gate after dark.
    pub orb_light: f32,
    pub waystone_light: f32,
    pub lantern_light: f32,
    /// Beside an agent: the mascot's offset to its side and toward
    /// the camera, the stray of the agent before it is followed on
    /// foot, its distance before the mascot hurries, and the
    /// farthest the mascot goes on foot. Past that it goes by a
    /// Wickstep.
    pub beside: f32,
    pub before: f32,
    pub slack: f32,
    pub restep: f32,
    pub afoot: f32,
    /// Distance toward the camera from its agent of the point the
    /// mascot faces, so that its face shows.
    pub cheat: f32,
    /// By a hamlet's common: how far from its middle the mascot
    /// stands, and the seconds before it walks on to another spot.
    pub stroll: (f32, f32),
    /// Speeds of the mascot's walk and turn, and the seconds it
    /// takes to ease from one motion into the next. After an agent
    /// that gets ahead it walks faster, up to a robot's fastest.
    pub walk_speed: f32,
    pub turn_rate: f32,
    pub blend: f32,
    /// The least and the most seconds it stays at one spot of its
    /// grounds.
    pub linger: (f32, f32),
    /// The radius of the wall about a chief's grounds.
    pub grounds: f32,
    /// The box a pointer can hit for the mascot, and the radius and
    /// height of the room the house takes.
    pub mascot_box: Vec3,
    pub house: (f32, f32),
}

/// A human the world knows, by the name they sign in with.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Chief {
    pub name: String,
}

/// On the chief this app belongs to: the one whose place the hand
/// sets down.
#[derive(Component, Clone, Copy, Debug)]
pub struct Player;

/// The agent a chief is talking to, whose side its mascot keeps.
/// Nobody while it is at home.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beside(pub Option<Entity>);

/// The chiefs' looks kept under the window's folder, as read once at
/// launch and kept since.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// By the name each chief's files are kept under.
    looks: HashMap<String, Look>,
}

impl Kept {
    /// What `view` keeps. A file that is missing keeps nothing; one
    /// that does not parse is an error naming it.
    pub fn read(view: &Path) -> Result<Self> {
        let mut kept = Self::default();
        let chiefs = view.join("chiefs");
        let entries = match std::fs::read_dir(&chiefs) {
            Ok(entries) => {
                entries.collect::<std::io::Result<Vec<_>>>()
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Ok(Vec::new())
            }
            Err(e) => Err(e),
        };
        let entries = Context::with_context(entries, || {
            format!("reading {}", chiefs.display())
        })?;
        for entry in entries {
            let path = entry.path();
            let Some(name) =
                path.file_stem().and_then(|s| s.to_str())
            else {
                continue;
            };
            if path.extension().and_then(|s| s.to_str())
                == Some("toml")
            {
                let look = text(&path)?.map(|text| {
                    toml::from_str::<Look>(&text)
                        .map_err(|e| unparsed(&path, e.message()))
                });
                if let Some(look) = look.transpose()? {
                    kept.looks.insert(name.into(), look);
                }
            }
        }
        Ok(kept)
    }

    /// The look kept for `name`, else the first look.
    pub fn look(&self, name: &str) -> Look {
        self.looks
            .get(&look::kept_name(name))
            .copied()
            .unwrap_or_default()
    }

    /// Notes that `look` is kept for `name`.
    pub fn keep_look(&mut self, name: &str, look: Look) {
        self.looks.insert(look::kept_name(name), look);
    }
}

/// The text of `file`; `None` when there is no such file.
fn text(file: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Context::with_context(Err(e), || {
            format!("reading {}", file.display())
        }),
    }
}

/// The error of a kept file that does not parse.
pub fn unparsed(file: &Path, why: &str) -> anyhow::Error {
    anyhow!(
        "{} does not parse: {why}. Fix it or remove it.",
        file.display()
    )
}

/// On a chief whose place and mascot are in the world.
#[derive(Component, Clone, Copy, Debug)]
pub struct Settled {
    pub place: Entity,
    pub mascot: Entity,
}

/// A chief's place. Its entity carries the mesh of the house and
/// the grounds.
#[derive(Component, Clone, Debug)]
pub struct Place {
    pub chief: Entity,
    panes: Entity,
    /// The middle of the ground it holds against the towns.
    held: Vec2,
    /// The light of the orb on its roof and of its waystone, and
    /// the glass of its gate's lantern.
    orb: Handle<StandardMaterial>,
    ring: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
}

/// The systems that give a new chief its place. They run before
/// any town is founded, so that a town never takes a chief's site.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Settling;

/// Brings the chief `name` into the world, looking like `look`.
pub fn arrive(world: &mut World, name: &str, look: Look) -> Entity {
    world
        .spawn((
            Chief {
                name: name.to_string(),
            },
            Name::new(name.to_string()),
            look,
            Beside::default(),
        ))
        .id()
}

/// The chief called `name`, if the world knows one.
pub fn named(world: &mut World, name: &str) -> Option<Entity> {
    world
        .query::<(Entity, &Chief)>()
        .iter(world)
        .find(|(_, chief)| chief.name == name)
        .map(|(entity, _)| entity)
}
