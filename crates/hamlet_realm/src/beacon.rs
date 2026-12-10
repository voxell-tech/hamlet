//! What stirs in the realm, read from any height: a marker over the
//! house of each agent that works, waits for the chief or failed, and
//! a count over each hamlet's common. Balloons and signs are read
//! only near, so these are made to be read far: they keep their size
//! on the screen, stand still, and appear as the balloons go.

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy::ui::UiSystems;
use hamlet_core::assets::tint;
use hamlet_core::client::realm::{
    Busy, Faulted, Kind, Lead, Left, LivesIn,
};
use hamlet_core::client::waits::{RaisedBy, Waiting};
use hamlet_core::protocol::client::AgentKind;
use hamlet_society::pick::Thing;

use super::label::{self, Lens};
use super::pick::{Footprint, Named};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<BeaconSettings>().add_systems(
        PostUpdate,
        (keep, place_beacons, place_badges)
            .chain()
            .before(UiSystems::Layout),
    );
}

/// How the markers look and from how far they are shown.
#[derive(
    Resource, Clone, Copy, PartialEq, Debug, serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct BeaconSettings {
    /// Camera distance over a house from which a marker begins to
    /// show, and from which it shows in full: where the balloons and
    /// the signs are fading away.
    pub from: f32,
    pub to: f32,
    /// The same for a hamlet's count, which takes the place of the
    /// names.
    pub count_from: f32,
    pub count_to: f32,
    /// Sides of the marker of work, and of one that waits for the
    /// chief, in pixels.
    pub dot: f32,
    pub ring: f32,
    /// Width of the ring that waits for the chief.
    pub ring_edge: f32,
    /// Spread and blur of the glow about a marker, in pixels.
    pub glow: f32,
    /// How much of its colour the glow has.
    pub glow_share: f32,
    #[serde(with = "tint")]
    pub working: Color,
    #[serde(with = "tint")]
    pub needs_you: Color,
    #[serde(with = "tint")]
    pub failed: Color,
    /// The paper and the ink of a count.
    #[serde(with = "tint")]
    pub paper: Color,
    #[serde(with = "tint")]
    pub ink: Color,
}

/// What an agent is at, which a marker shows. The later, the more
/// the chief has to do with it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Stir {
    Working,
    Failed,
    NeedsYou,
}

/// What is known of an agent.
#[derive(Clone, Copy, Default, Debug)]
pub struct Known {
    pub busy: bool,
    pub faulted: bool,
    /// Something it raised waits for the chief.
    pub waiting: bool,
}

impl Stir {
    /// What an agent is at: waiting for the chief outweighs working,
    /// and working outweighs a failure it is trying again after.
    pub fn of(known: Known) -> Option<Self> {
        if known.waiting {
            Some(Self::NeedsYou)
        } else if known.busy {
            Some(Self::Working)
        } else if known.faulted {
            Some(Self::Failed)
        } else {
            None
        }
    }
}

/// The marker over the house of an agent that is at something.
#[derive(Component)]
pub struct Beacon {
    agent: Entity,
    stir: Stir,
}

/// The count over the common of a hamlet.
#[derive(Component)]
pub struct Badge {
    hamlet: Entity,
    tally: Tally,
    words: Entity,
}

/// How many agents of a hamlet are at each thing.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Tally {
    pub working: usize,
    pub failed: usize,
    pub needs_you: usize,
}

impl Tally {
    fn add(&mut self, stir: Stir) {
        match stir {
            Stir::Working => self.working += 1,
            Stir::Failed => self.failed += 1,
            Stir::NeedsYou => self.needs_you += 1,
        }
    }

    /// The most urgent thing any of them is at.
    fn most(self) -> Option<Stir> {
        if self.needs_you > 0 {
            Some(Stir::NeedsYou)
        } else if self.failed > 0 {
            Some(Stir::Failed)
        } else if self.working > 0 {
            Some(Stir::Working)
        } else {
            None
        }
    }

    /// What a count says, the most urgent first: "1 needs you · 3
    /// working".
    pub fn words(self) -> String {
        let mut parts = Vec::new();
        if self.needs_you > 0 {
            parts.push(format!("{} needs you", self.needs_you));
        }
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        if self.working > 0 {
            parts.push(format!("{} working", self.working));
        }
        parts.join(" · ")
    }
}

/// How much of a marker shows at camera distance `far`: none up to
/// `from`, all from `to`, and a smooth way between.
pub fn shown(far: f32, from: f32, to: f32) -> f32 {
    let t = ((far - from) / (to - from).max(f32::EPSILON))
        .clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How a marker looks.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    side: f32,
    edge: f32,
    round: f32,
    fill: Color,
    border: Color,
    glow: Color,
    turn: f32,
}

fn look(stir: Stir, set: &BeaconSettings, shown: f32) -> Look {
    let colour = |colour: Color| colour.with_alpha(shown);
    let glow =
        |colour: Color| colour.with_alpha(shown * set.glow_share);
    match stir {
        // A small round, filled.
        Stir::Working => Look {
            side: set.dot,
            edge: 0.0,
            round: set.dot / 2.0,
            fill: colour(set.working),
            border: Color::NONE,
            glow: glow(set.working),
            turn: 0.0,
        },
        // A ring about the paper's dark: a call to the chief.
        Stir::NeedsYou => Look {
            side: set.ring,
            edge: set.ring_edge,
            round: set.ring / 2.0,
            fill: colour(set.paper),
            border: colour(set.needs_you),
            glow: glow(set.needs_you),
            turn: 0.0,
        },
        // A diamond, which no other marker is.
        Stir::Failed => Look {
            side: set.dot,
            edge: 0.0,
            round: 2.0,
            fill: colour(set.failed),
            border: Color::NONE,
            glow: glow(set.failed),
            turn: 45.0,
        },
    }
}

/// What each agent that has a house is at, and the tally of each
/// hamlet's agents.
fn stirs(
    agents: &Query<
        (Entity, &Kind, Option<&LivesIn>, Has<Busy>, Has<Faulted>),
        Without<Left>,
    >,
    waiting: &Query<&RaisedBy, With<Waiting>>,
) -> (BTreeMap<Entity, Stir>, BTreeMap<Entity, Tally>) {
    let waits = waiting
        .iter()
        .map(|by| by.0)
        .collect::<std::collections::BTreeSet<_>>();
    let mut each = BTreeMap::new();
    let mut tallies = BTreeMap::<Entity, Tally>::new();
    for (agent, kind, lives, busy, faulted) in agents {
        if kind.0 == AgentKind::Hand {
            continue;
        }
        let known = Known {
            busy,
            faulted,
            waiting: waits.contains(&agent),
        };
        let Some(stir) = Stir::of(known) else {
            continue;
        };
        if kind.0 == AgentKind::Hamlet {
            each.insert(agent, stir);
        }
        if let Some(lives) = lives {
            tallies.entry(lives.0).or_default().add(stir);
        }
    }
    (each, tallies)
}

/// Keeps a marker over each agent that is at something, and a count
/// over each hamlet that has such agents.
fn keep(
    mut commands: Commands,
    set: Res<BeaconSettings>,
    agents: Query<
        (Entity, &Kind, Option<&LivesIn>, Has<Busy>, Has<Faulted>),
        Without<Left>,
    >,
    waiting: Query<&RaisedBy, With<Waiting>>,
    mut beacons: Query<(Entity, &mut Beacon)>,
    mut badges: Query<(Entity, &mut Badge)>,
    mut texts: Query<&mut Text>,
) {
    let (each, tallies) = stirs(&agents, &waiting);
    for (entity, mut beacon) in &mut beacons {
        match each.get(&beacon.agent) {
            Some(&stir) => {
                if beacon.stir != stir {
                    beacon.stir = stir;
                }
            }
            None => commands.entity(entity).try_despawn(),
        }
    }
    for (&agent, &stir) in &each {
        if !beacons.iter().any(|(_, beacon)| beacon.agent == agent) {
            commands.spawn((
                Beacon { agent, stir },
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(Color::NONE),
                BoxShadow::default(),
                UiTransform::default(),
                ZIndex(0),
                Pickable::IGNORE,
                Visibility::Hidden,
            ));
        }
    }
    for (entity, mut badge) in &mut badges {
        match tallies.get(&badge.hamlet) {
            Some(&tally) => {
                if badge.tally != tally {
                    badge.tally = tally;
                    if let Ok(mut text) = texts.get_mut(badge.words) {
                        text.0 = tally.words();
                    }
                }
            }
            None => commands.entity(entity).try_despawn(),
        }
    }
    for (&hamlet, &tally) in &tallies {
        if badges.iter().any(|(_, badge)| badge.hamlet == hamlet) {
            continue;
        }
        let words = commands
            .spawn((
                Text::new(tally.words()),
                TextFont {
                    weight: FontWeight::SEMIBOLD,
                    ..TextFont::from_font_size(12.0)
                },
                TextColor(set.ink),
                Pickable::IGNORE,
            ))
            .id();
        commands
            .spawn((
                Badge {
                    hamlet,
                    tally,
                    words,
                },
                Node {
                    position_type: PositionType::Absolute,
                    padding: UiRect::new(px(9), px(8), px(3), px(3)),
                    border: UiRect::new(px(3), px(1), px(1), px(1)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(Color::NONE),
                ZIndex(0),
                Pickable::IGNORE,
                Visibility::Hidden,
            ))
            .add_child(words);
    }
}

/// Holds each marker over the house of its agent, in the look of
/// what the agent is at.
fn place_beacons(
    set: Res<BeaconSettings>,
    lens: Lens,
    houses: Query<
        (Entity, &Thing, &Footprint, &GlobalTransform),
        With<Named>,
    >,
    leads: Query<(), With<Lead>>,
    mut beacons: Query<(
        &Beacon,
        &mut Node,
        &mut Visibility,
        &mut BackgroundColor,
        &mut BorderColor,
        &mut BoxShadow,
        &mut UiTransform,
        &mut ZIndex,
    )>,
) {
    let (camera, view) = lens.camera();
    let eye = view.translation();
    for (
        beacon,
        mut node,
        mut visibility,
        mut fill,
        mut border,
        mut shadow,
        mut turn,
        mut order,
    ) in &mut beacons
    {
        let own = Thing::House(beacon.agent);
        let hall = leads.contains(beacon.agent);
        let found = houses
            .iter()
            .find(|(_, thing, ..)| **thing == own)
            .or_else(|| {
                houses.iter().find(|(_, thing, ..)| {
                    hall && **thing == Thing::Cottage
                })
            })
            .and_then(|(house, _, room, was)| {
                let top = lens.stands(house, was).translation()
                    + Vec3::Y * (room.height - room.lift);
                let far = eye.distance(top);
                let point = camera.world_to_panel(&view, top)?;
                Some((point, far))
            });
        let shown = found
            .map_or(0.0, |(_, far)| shown(far, set.from, set.to));
        let Some((point, far)) = found.filter(|_| shown > 0.01)
        else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let look = look(beacon.stir, &set, shown);
        let side = px(look.side);
        if node.width != side || node.height != side {
            node.width = side;
            node.height = side;
        }
        let edge = UiRect::all(px(look.edge));
        if node.border != edge {
            node.border = edge;
        }
        let round = BorderRadius::all(px(look.round));
        if node.border_radius != round {
            node.border_radius = round;
        }
        if fill.0 != look.fill {
            fill.0 = look.fill;
        }
        let edges = BorderColor::all(look.border);
        if *border != edges {
            *border = edges;
        }
        let glow = BoxShadow::new(
            look.glow,
            px(0),
            px(0),
            px(set.glow / 2.0),
            px(set.glow),
        );
        if *shadow != glow {
            *shadow = glow;
        }
        let turned =
            UiTransform::from_rotation(Rot2::degrees(look.turn));
        if *turn != turned {
            *turn = turned;
        }
        order.set_if_neq(ZIndex(-1 - (far * 10.0) as i32));
        // Just over the roof's top, so a sign over the house stays
        // clear of it.
        let corner =
            (point + Vec2::new(-look.side / 2.0, -2.0)).round();
        label::put(&mut node, corner);
        visibility.set_if_neq(Visibility::Visible);
    }
}

/// Holds each count over the common of its hamlet.
fn place_badges(
    set: Res<BeaconSettings>,
    lens: Lens,
    commons: Query<
        (Entity, &Thing, &Footprint, &GlobalTransform),
        With<Named>,
    >,
    mut badges: Query<(
        &Badge,
        &mut Node,
        &mut Visibility,
        &mut BackgroundColor,
        &mut BorderColor,
        &ComputedNode,
        &mut ZIndex,
    )>,
    mut inks: Query<&mut TextColor>,
) {
    let (camera, view) = lens.camera();
    let eye = view.translation();
    for (
        badge,
        mut node,
        mut visibility,
        mut fill,
        mut border,
        computed,
        mut order,
    ) in &mut badges
    {
        let own = Thing::Common(badge.hamlet);
        let found = commons
            .iter()
            .find(|(_, thing, ..)| **thing == own)
            .and_then(|(common, _, room, was)| {
                let top = lens.stands(common, was).translation()
                    + Vec3::Y * (room.height - room.lift);
                let far = eye.distance(top);
                let point = camera.world_to_panel(&view, top)?;
                Some((point, far))
            });
        let shown = found.map_or(0.0, |(_, far)| {
            shown(far, set.count_from, set.count_to)
        });
        let (Some((point, far)), Some(stir)) =
            (found.filter(|_| shown > 0.01), badge.tally.most())
        else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let paper = set.paper.with_alpha(shown * 0.92);
        if fill.0 != paper {
            fill.0 = paper;
        }
        let bar = match stir {
            Stir::Working => set.working,
            Stir::Failed => set.failed,
            Stir::NeedsYou => set.needs_you,
        };
        let edges = BorderColor {
            left: bar.with_alpha(shown),
            ..BorderColor::all(set.ink.with_alpha(0.14 * shown))
        };
        if *border != edges {
            *border = edges;
        }
        if let Ok(mut ink) = inks.get_mut(badge.words) {
            let words = set.ink.with_alpha(shown);
            if ink.0 != words {
                ink.0 = words;
            }
        }
        order.set_if_neq(ZIndex(-1 - (far * 10.0) as i32));
        label::put(&mut node, label::above(computed, point, 6.0));
        visibility.set_if_neq(Visibility::Visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waits_for_the_chief_outweighs_work_and_work_a_failure() {
        let of = |busy, faulted, waiting| {
            Stir::of(Known {
                busy,
                faulted,
                waiting,
            })
        };
        assert_eq!(of(false, false, false), None);
        assert_eq!(of(true, false, false), Some(Stir::Working));
        assert_eq!(of(false, true, false), Some(Stir::Failed));
        // Trying again after a failure is working.
        assert_eq!(of(true, true, false), Some(Stir::Working));
        assert_eq!(of(true, true, true), Some(Stir::NeedsYou));
        assert!(Stir::NeedsYou > Stir::Failed);
        assert!(Stir::Failed > Stir::Working);
    }

    #[test]
    fn a_marker_shows_only_beyond_where_balloons_are_read() {
        assert_eq!(shown(50.0, 110.0, 200.0), 0.0);
        assert_eq!(shown(110.0, 110.0, 200.0), 0.0);
        assert_eq!(shown(200.0, 110.0, 200.0), 1.0);
        assert_eq!(shown(1500.0, 110.0, 200.0), 1.0);
        let middle = shown(155.0, 110.0, 200.0);
        assert!((middle - 0.5).abs() < 1e-6);
        // It never shrinks back as the camera goes on rising.
        let mut last = 0.0;
        for far in (0..400).step_by(10) {
            let now = shown(far as f32, 110.0, 200.0);
            assert!(now >= last);
            last = now;
        }
    }

    #[test]
    fn a_count_says_the_most_urgent_first_and_leaves_out_none() {
        let tally = Tally {
            working: 3,
            failed: 0,
            needs_you: 1,
        };
        assert_eq!(tally.words(), "1 needs you · 3 working");
        assert_eq!(tally.most(), Some(Stir::NeedsYou));
        let tally = Tally {
            working: 2,
            ..Tally::default()
        };
        assert_eq!(tally.words(), "2 working");
        assert_eq!(tally.most(), Some(Stir::Working));
        let tally = Tally {
            working: 1,
            failed: 2,
            needs_you: 0,
        };
        assert_eq!(tally.words(), "2 failed · 1 working");
        assert_eq!(tally.most(), Some(Stir::Failed));
        assert_eq!(Tally::default().words(), "");
        assert_eq!(Tally::default().most(), None);
    }

    fn settings() -> BeaconSettings {
        BeaconSettings {
            from: 110.0,
            to: 200.0,
            count_from: 200.0,
            count_to: 300.0,
            dot: 10.0,
            ring: 16.0,
            ring_edge: 3.0,
            glow: 12.0,
            glow_share: 0.5,
            working: Color::srgb(0.0, 1.0, 0.0),
            needs_you: Color::srgb(1.0, 0.7, 0.0),
            failed: Color::srgb(1.0, 0.0, 0.0),
            paper: Color::BLACK,
            ink: Color::WHITE,
        }
    }

    #[test]
    fn each_stir_has_a_shape_of_its_own() {
        let set = settings();
        let working = look(Stir::Working, &set, 1.0);
        let waits = look(Stir::NeedsYou, &set, 1.0);
        let failed = look(Stir::Failed, &set, 1.0);
        // A round, a ring that is larger and edged, a turned square.
        assert_eq!(working.round * 2.0, working.side);
        assert_eq!(working.edge, 0.0);
        assert!(waits.side > working.side && waits.edge > 0.0);
        assert_eq!(waits.round * 2.0, waits.side);
        assert_eq!(failed.turn, 45.0);
        assert!(failed.round < failed.side / 2.0);
        // Faded out, nothing of it is drawn.
        let gone = look(Stir::NeedsYou, &set, 0.0);
        assert_eq!(gone.fill.alpha(), 0.0);
        assert_eq!(gone.glow.alpha(), 0.0);
    }

    #[test]
    fn the_designed_settings_read_and_order_their_distances() {
        let set = BeaconSettings::default();
        assert!(set.from < set.to);
        assert!(set.to <= set.count_from + 1e-3);
        assert!(set.count_from < set.count_to);
        assert!(set.ring > set.dot);
    }

    #[test]
    fn a_marker_and_a_count_are_kept_for_what_is_at_work() {
        let mut app = App::new();
        app.init_resource::<BeaconSettings>()
            .add_systems(Update, keep);
        let world = app.world_mut();
        let hamlet = world.spawn_empty().id();
        let busy =
            world.spawn((Kind::default(), LivesIn(hamlet), Busy));
        let busy = busy.id();
        world.spawn((Kind::default(), LivesIn(hamlet), Busy));
        world.spawn((Kind::default(), LivesIn(hamlet), Faulted));
        // Idle, and gone: no marker.
        world.spawn((Kind::default(), LivesIn(hamlet)));
        world.spawn((Kind::default(), LivesIn(hamlet), Busy, Left));
        // A worker works for its hamlet, but has no house.
        world.spawn((Kind(AgentKind::Worker), LivesIn(hamlet), Busy));
        app.update();
        let world = app.world_mut();
        let mut beacons = world
            .query::<&Beacon>()
            .iter(world)
            .map(|beacon| beacon.stir)
            .collect::<Vec<_>>();
        beacons.sort();
        assert_eq!(
            beacons,
            [Stir::Working, Stir::Working, Stir::Failed]
        );
        let badge = world.query::<&Badge>().single(world).unwrap();
        assert_eq!(badge.tally.words(), "1 failed · 3 working");
        let words = world.get::<Text>(badge.words).unwrap();
        assert_eq!(words.0, "1 failed · 3 working");

        // It stops, and the marker and the count go with it.
        world.entity_mut(busy).remove::<Busy>();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&Beacon>().iter(world).count(), 2);
        let badge = world.query::<&Badge>().single(world).unwrap();
        assert_eq!(badge.tally.words(), "1 failed · 2 working");
    }
}
