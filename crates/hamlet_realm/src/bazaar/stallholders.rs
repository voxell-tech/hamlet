//! The stallholders of the stalls, each on the rig of a chief's
//! mascot in a look of its own, who keep to their trades and wave at
//! a chief who comes to their stalls.

mod dress;

use std::f32::consts::{PI, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::RequestRedraw;

use super::build::{STALLHOLDER, at_work};
use super::pitch::Making;
use super::{BazaarSettings, CUSTOMER, Counter, Stall};
use crate::Clock;
use crate::chief::mascot::{self, Doing, Pose, Stance};
use crate::chief::{
    ChiefSettings, Cloak, Hat, Holds, Light, Look, Mascot,
};
use crate::meshes::smoothstep;
use crate::pick::{Selected, Thing};

/// Each stallholder's dress, in the order of [`Stall::ALL`].
const LOOKS: [Look; 6] = [
    Look {
        cloak: Cloak::Plum,
        light: Light::ALL[1],
        hat: Hat::Bare,
        holds: Holds::Nothing,
    },
    Look {
        cloak: Cloak::Ember,
        light: Light::ALL[0],
        hat: Hat::Bare,
        holds: Holds::Nothing,
    },
    Look {
        cloak: Cloak::Slate,
        light: Light::ALL[3],
        hat: Hat::Bare,
        holds: Holds::Nothing,
    },
    Look {
        cloak: Cloak::Moss,
        light: Light::ALL[4],
        hat: Hat::Hood,
        holds: Holds::Quill,
    },
    Look {
        cloak: Cloak::Rose,
        light: Light::ALL[2],
        hat: Hat::Bare,
        holds: Holds::Book,
    },
    Look {
        cloak: Cloak::Mustard,
        light: Light::ALL[1],
        hat: Hat::Bare,
        holds: Holds::Nothing,
    },
];

/// The way a stallholder faces when it is not at its work: out over
/// the plaza, a little toward its counter.
const REST: f32 = -0.3;

/// The stallholder of a stall.
#[derive(Component, Clone, Copy, Debug)]
pub struct Stallholder {
    pub stall: Stall,
    /// The counter it holds.
    counter: Entity,
    /// The clock time its stall was chosen, while it is.
    called: Option<f32>,
    /// The way it faces, as a rotation about Y from +Z.
    facing: f32,
    /// What it does, the pose it was last drawn in, the pose it
    /// eases from and the clock time that began.
    doing: Doing,
    shown: Pose,
    from: Pose,
    changed: f32,
    /// The clock time it last moved.
    seen: f32,
}

/// What the stallholder of `stall` does at its own clock time `t`
/// while nobody comes to it, and whether it is at its work.
fn habit(stall: Stall, t: f32) -> (Doing, bool) {
    let (long, working, work, rest) = match stall {
        // Gazes into its great orb, then cries its minds.
        Stall::Models => (15.0, 7.0, Doing::Gaze, Doing::Attend),
        // Bends to the robot it builds, then stands back.
        Stall::Agents => (16.0, 10.0, Doing::Tend, Doing::Idle),
        // Works its grindstone, then looks about.
        Stall::Tools => (14.0, 9.0, Doing::Tend, Doing::Idle),
        // Reads at its lectern, then looks about.
        Stall::Skills => (16.0, 10.0, Doing::Read, Doing::Idle),
        // Talks up its land, then reads its ledger.
        Stall::Hamlets => (14.0, 7.0, Doing::Read, Doing::Attend),
        // Fusses over the figure on its turntable, then cries its
        // outfits.
        Stall::Outfits => (15.0, 8.0, Doing::Tend, Doing::Attend),
    };
    match t.rem_euclid(long) < working {
        true => (work, true),
        false => (rest, false),
    }
}

/// The stallholder's own clock: each a few seconds apart, so that no
/// two change together.
fn own(stall: Stall, t: f32) -> f32 {
    t + stall as usize as f32 * 3.7
}

/// True when the stallholder of `stall` is at its work at clock time
/// `t`.
pub(super) fn working(stall: Stall, t: f32) -> bool {
    habit(stall, own(stall, t)).1
}

/// `from` turned toward `to` by no more than `most`, the short way
/// round.
fn turned(from: f32, to: f32, most: f32) -> f32 {
    let gap = (to - from + PI).rem_euclid(TAU) - PI;
    from + gap.clamp(-most, most)
}

/// Stands the stallholder of `stall` in `small` of `counter`, in its
/// dress and with what it wears and holds for its trade.
pub(super) fn stand(
    commands: &mut Commands,
    making: &mut Making,
    (counter, small): (Entity, Entity),
    stall: Stall,
) {
    let (holder, rig) = making.figure(
        commands,
        small,
        LOOKS[stall as usize],
        STALLHOLDER,
    );
    let pose = Pose::of(Doing::Idle, 0.0);
    commands.entity(holder).insert((
        Stallholder {
            stall,
            counter,
            called: None,
            facing: REST,
            doing: Doing::Idle,
            shown: pose,
            from: pose,
            changed: f32::MIN,
            seen: 0.0,
        },
        rig,
    ));
    let worn = dress::worn(making.pal, stall);
    for (part, mesh, lit) in [
        (rig.head, worn.head, false),
        (rig.item, worn.held, false),
        (rig.item, worn.glows, true),
    ] {
        if mesh.is_empty() {
            continue;
        }
        let material = match lit {
            true => making.gleam.clone(),
            false => making.stock.matte.clone(),
        };
        let mut part = commands.spawn((
            Mesh3d(making.meshes.add(mesh.build())),
            MeshMaterial3d(material),
            ChildOf(part),
        ));
        if lit {
            part.insert(NotShadowCaster);
        }
    }
}

/// Has each stallholder keep to its trade, or turn to a chief who
/// comes to its stall and wave, then listen. The same system that
/// places a chief's mascot places it.
pub(super) fn tend(
    clock: Res<Clock>,
    chief: Res<ChiefSettings>,
    set: Res<BazaarSettings>,
    selected: Res<Selected>,
    counters: Query<&GlobalTransform, With<Counter>>,
    mascots: Query<&GlobalTransform, With<Mascot>>,
    mut holders: Query<(
        &mut Stallholder,
        &mut Transform,
        &mut Stance,
    )>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let now = clock.t;
    let mut moving = false;
    for (mut holder, mut at, mut stance) in &mut holders {
        let stall = holder.stall;
        let called = match selected.0 == Some(Thing::Stall(stall)) {
            true => holder.called.or(Some(now)),
            false => None,
        };
        holder.called = called;
        let t = own(stall, now);
        let (doing, yaw) = match called {
            Some(since) => {
                // The chief's mascot when it has come, or the spot
                // it will stand on.
                let them = counters
                    .get(holder.counter)
                    .map(|place| {
                        let inward = place.affine().inverse();
                        mascots
                            .iter()
                            .map(|m| {
                                inward
                                    .transform_point3(m.translation())
                            })
                            .filter(|p| {
                                p.xz().distance(CUSTOMER.xz())
                                    < set.near
                            })
                            .min_by(|a, b| {
                                a.distance(CUSTOMER)
                                    .total_cmp(&b.distance(CUSTOMER))
                            })
                            .unwrap_or(CUSTOMER)
                    })
                    .unwrap_or(STALLHOLDER + Vec3::Z);
                let way = them - STALLHOLDER;
                let doing = match now - since < set.waves {
                    true => Doing::Wave,
                    false => Doing::Attend,
                };
                (doing, way.x.atan2(way.z))
            }
            None => {
                let (doing, busy) = habit(stall, t);
                (doing, if busy { at_work() } else { REST })
            }
        };
        let dt = (now - holder.seen).clamp(0.0, 0.1);
        holder.seen = now;
        let facing = turned(holder.facing, yaw, set.turn * dt);
        moving |= (facing - holder.facing).abs() > 1e-4
            || doing == Doing::Wave;
        holder.facing = facing;
        if holder.doing != doing {
            holder.from = holder.shown;
            holder.doing = doing;
            holder.changed = now;
        }
        let eased = smoothstep(0.0, set.blend, now - holder.changed);
        let pose = holder.from.toward(&Pose::of(doing, t), eased);
        moving |= eased < 1.0;
        holder.shown = pose;
        let to = Transform::from_translation(STALLHOLDER)
            .with_rotation(Quat::from_rotation_y(facing));
        if *at != to {
            *at = to;
        }
        stance.set_if_neq(Stance {
            pose,
            size: chief.size,
            crest: mascot::crest(LOOKS[stall as usize].hat),
        });
    }
    if moving {
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stallholder_turns_the_short_way_and_no_further_than_it_may()
    {
        // From just short of a half turn one way to just past it the
        // other: the short way is across the back.
        let from = PI - 0.1;
        let to = -PI + 0.1;
        let step = turned(from, to, 0.05);
        assert!((step - (from + 0.05)).abs() < 1e-5, "{step}");
        let there = turned(from, to, 1.0);
        assert!((there - (from + 0.2)).abs() < 1e-5, "{there}");
    }
}
