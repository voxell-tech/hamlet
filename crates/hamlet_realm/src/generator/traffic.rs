//! Robots out on the roads with messages, and where each robot
//! stands.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::land::Land;
use super::layout::End;
use super::loading::Loading;
use super::society::{AgentId, Pair, Society};
use super::sync::{Drawn, RoadDrawn};
use super::{Kit, road};
use crate::Clock;
use crate::meshes::Meshing;
use crate::palette::Palette;

/// A robot carrying a message along a way of roads and coming back.
pub struct Trip {
    /// The road it is on now.
    pub pair: Pair,
    pub walker: AgentId,
    /// The door the road it is on is walked from: the walker's own
    /// on the first road, and on a longer way, the next stop's.
    pub from: AgentId,
    /// The doors of its way, the walker's first.
    route: Vec<AgentId>,
    /// The road of its way it is on: the one from `route[leg]`.
    leg: usize,
    /// Distance walked from the door `from`.
    pub(super) gone: f32,
    /// Where the leg starts and ends along its road, in distance
    /// from the door `from`: the platform the way turns at where an
    /// end is on the way through, and the door where it is the way's
    /// own.
    pub(super) lo: f32,
    pub(super) hi: f32,
    pub(super) back: bool,
    /// A share of the road to start at, until the road's length is
    /// known.
    part: Option<f32>,
    /// True when it goes by cart: the road is one between towns, too
    /// long to walk.
    pub(super) rides: bool,
}

impl Trip {
    /// Goes to the road of its way from `route[leg]`.
    fn step_to(&mut self, leg: usize) {
        self.leg = leg;
        self.from = self.route[leg];
        self.pair = Pair::new(self.route[leg], self.route[leg + 1]);
    }

    /// The place of its robot on `road`, and the way it faces.
    pub(super) fn stand(&self, road: &RoadDrawn) -> (Vec3, Quat) {
        let from_start = road.first == self.from;
        let s = if from_start {
            self.gone
        } else {
            road.route.total() - self.gone
        };
        let (p, tan) = road.route.at(s);
        let tan = if from_start != self.back { tan } else { -tan };
        (
            p + Vec3::Y * road::groove_lift(road.level, 0),
            Quat::from_rotation_y(tan.x.atan2(tan.z)),
        )
    }
}

/// Messages on the road right now.
#[derive(Resource, Default)]
pub struct Trips {
    pub trips: Vec<Trip>,
}

impl Trips {
    /// Sends `walker` along its road to the other end and back.
    pub fn send(&mut self, pair: Pair, walker: AgentId) {
        self.send_part(pair, walker, 0.0);
    }

    /// Sends the walker, the first of `way`, from door to door along
    /// it to the last, and back the same way.
    pub fn send_way(&mut self, way: Vec<AgentId>) {
        if let [walker, next, ..] = way[..]
            && !self.trips.iter().any(|t| t.walker == walker)
        {
            self.trips.push(Trip {
                pair: Pair::new(walker, next),
                walker,
                from: walker,
                route: way,
                leg: 0,
                gone: 0.0,
                lo: 0.0,
                hi: f32::INFINITY,
                back: false,
                part: None,
                rides: false,
            });
        }
    }

    /// As [`Trips::send`], with the walker already `part` of the
    /// way along.
    pub fn send_part(
        &mut self,
        pair: Pair,
        walker: AgentId,
        part: f32,
    ) {
        if pair.has_end(walker)
            && !self.trips.iter().any(|t| t.walker == walker)
        {
            let other =
                if pair.0 == walker { pair.1 } else { pair.0 };
            self.trips.push(Trip {
                pair,
                walker,
                from: walker,
                route: vec![walker, other],
                leg: 0,
                gone: 0.0,
                lo: 0.0,
                hi: f32::INFINITY,
                back: false,
                part: Some(part),
                rides: false,
            });
        }
    }
}

/// The end of the road an agent has its plot at.
fn end_of(society: &Society, id: AgentId) -> Option<End> {
    let agent = society.agent(id)?;
    Some(End {
        site: society.town(agent.town)?.site,
        plot: agent.plot,
    })
}

/// Whether a leg starts a way and whether it ends one.
#[derive(Clone, Copy)]
struct WayEnds {
    first: bool,
    last: bool,
}

/// The stretch of `road` the robot walks on this leg: where it
/// starts and ends, in distance from the door of `from`. At either
/// end, a plot the way only passes is left at its platform, and one
/// the way is for is walked to its door.
fn leg_bounds(
    land: &Land,
    society: &Society,
    road: &RoadDrawn,
    from: AgentId,
    to: AgentId,
    way: WayEnds,
) -> (f32, f32) {
    let total = road.route.total();
    let turn = |id: AgentId, at_way_end: bool| -> f32 {
        if at_way_end {
            return 0.0;
        }
        let Some(end) = end_of(society, id) else {
            return 0.0;
        };
        let Some(s) = road.route.platform_s(land, end) else {
            return 0.0;
        };
        if road.first == id { s } else { total - s }
    };
    let lo = turn(from, way.first);
    let hi = total - turn(to, way.last);
    (lo, hi.min(total))
}

/// Sets where the leg the trip is on starts and ends along its road,
/// and keeps `gone` inside them.
fn settle_leg(
    land: &Land,
    society: &Society,
    drawn: &Drawn,
    trip: &mut Trip,
) {
    let Some(road) = drawn.roads.get(&trip.pair) else {
        return;
    };
    let (lo, hi) = leg_bounds(
        land,
        society,
        road,
        trip.from,
        trip.route[trip.leg + 1],
        WayEnds {
            first: trip.leg == 0,
            last: trip.leg + 2 >= trip.route.len(),
        },
    );
    if trip.lo != lo {
        trip.lo = lo;
    }
    if trip.hi != hi {
        trip.hi = hi;
    }
    if let Some(part) = trip.part.take() {
        trip.gone = part * road.route.total();
    }
    if trip.gone < trip.lo {
        trip.gone = trip.lo;
    }
    if trip.gone > trip.hi {
        trip.gone = trip.hi;
    }
}

pub(super) fn run_traffic(
    time: Res<Time>,
    clock: Res<Clock>,
    land: Res<Land>,
    drawn: Res<Drawn>,
    loading: Res<Loading>,
    society: Res<Society>,
    mut traffic: ResMut<Trips>,
) {
    let town = |agent| society.agent(agent).map(|a| a.town);
    for trip in &mut traffic.trips {
        settle_leg(&land, &society, &drawn, trip);
        trip.rides = town(trip.pair.0) != town(trip.pair.1);
    }
    if clock.frozen || traffic.trips.is_empty() {
        return;
    }
    let set = &land.set.road;
    traffic.trips.retain_mut(|trip| {
        let Some(road) = drawn.roads.get(&trip.pair) else {
            // It waits for a road that is still being built.
            return loading.builds.road(trip.pair).is_some();
        };
        let speed = if trip.rides {
            // A cart gets going out of a town and slows into one.
            let total = road.route.total();
            let near = trip.gone.min(total - trip.gone).max(0.0);
            let share = (near / set.ride_ramp).clamp(0.0, 1.0);
            // However far the towns lie apart, the ride is short.
            let ride = set.ride_speed.max(total / set.ride_time);
            set.walk_speed
                + (ride - set.walk_speed) * share * (2.0 - share)
        } else {
            set.walk_speed
        };
        let step = speed * time.delta_secs();
        if trip.back {
            trip.gone -= step;
            if trip.gone > trip.lo {
                return true;
            }
            // Home from the last door of a road: on to the road
            // before it, from its far end.
            match trip.leg.checked_sub(1) {
                Some(leg) => {
                    trip.step_to(leg);
                    trip.lo = 0.0;
                    trip.hi = f32::INFINITY;
                    match drawn.roads.get(&trip.pair) {
                        Some(road) => trip.gone = road.route.total(),
                        // Its length is not known yet.
                        None => trip.part = Some(1.0),
                    }
                    settle_leg(&land, &society, &drawn, trip);
                    true
                }
                None => false,
            }
        } else {
            trip.gone += step;
            if trip.gone >= trip.hi {
                if trip.leg + 2 < trip.route.len() {
                    trip.step_to(trip.leg + 1);
                    trip.gone = 0.0;
                    trip.lo = 0.0;
                    trip.hi = f32::INFINITY;
                    settle_leg(&land, &society, &drawn, trip);
                } else {
                    trip.back = true;
                }
            }
            true
        }
    });
}

/// A cart for the roads between towns: a plank box on four wheels
/// that a robot stands in.
pub(super) fn cart(pal: &Palette) -> Meshing {
    let mut meshing = Meshing::new();
    let (wide, long, deep) = (0.42, 0.56, 0.2);
    let floor = 0.14;
    let plank = 0.035;
    let turn = Quat::IDENTITY;
    // The bed, and a wall on each side of it.
    meshing.rbox(
        Vec3::new(0.0, floor, 0.0),
        Vec3::new(wide, plank, long),
        0.012,
        turn,
        pal.timber_dark,
        0.3,
    );
    for side in [-1.0, 1.0] {
        meshing.rbox(
            Vec3::new(side * wide, floor + deep, 0.0),
            Vec3::new(plank, deep, long),
            0.012,
            turn,
            pal.timber,
            0.2,
        );
        meshing.rbox(
            Vec3::new(0.0, floor + deep, side * long),
            Vec3::new(wide, deep, plank),
            0.012,
            turn,
            pal.timber,
            0.2,
        );
        // A brass band along the top of each long side.
        meshing.rbox(
            Vec3::new(side * wide, floor + 2.0 * deep, 0.0),
            Vec3::new(plank * 1.3, 0.018, long * 1.02),
            0.006,
            turn,
            pal.brass,
            0.0,
        );
        for end in [-1.0, 1.0] {
            let hub = Vec3::new(side * wide, 0.12, end * long * 0.62);
            meshing.tube(
                hub,
                hub + Vec3::X * side * 0.07,
                0.12,
                0.12,
                10,
                pal.brass,
                true,
            );
        }
    }
    meshing
}

/// Keeps a cart under every robot that is riding one.
pub(super) fn carts(
    mut commands: Commands,
    kit: Res<Kit>,
    drawn: Res<Drawn>,
    traffic: Res<Trips>,
    mut carts: Local<HashMap<AgentId, Entity>>,
    mut places: Query<&mut Transform>,
) {
    carts.retain(|rider, cart| {
        let rides = traffic
            .trips
            .iter()
            .any(|trip| trip.walker == *rider && trip.rides);
        if !rides {
            commands.entity(*cart).try_despawn();
        }
        rides
    });
    for trip in traffic.trips.iter().filter(|trip| trip.rides) {
        let Some(road) = drawn.roads.get(&trip.pair) else {
            continue;
        };
        let (at, turned) = trip.stand(road);
        let place =
            Transform::from_translation(at).with_rotation(turned);
        match carts.get(&trip.walker) {
            Some(cart) => {
                if let Ok(mut was) = places.get_mut(*cart)
                    && *was != place
                {
                    *was = place;
                }
            }
            None => {
                let cart = commands
                    .spawn((
                        Mesh3d(kit.cart.clone()),
                        MeshMaterial3d(kit.matte.clone()),
                        place,
                    ))
                    .id();
                carts.insert(trip.walker, cart);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::building::{Cost, Course};
    use crate::generator::layout::{HALL_PLOT, Route, plot};
    use crate::generator::society::RoadLevel;
    use crate::generator::testing;

    fn road(
        land: &Land,
        society: &Society,
        a: AgentId,
        b: AgentId,
    ) -> RoadDrawn {
        let first = if end_of(society, a) <= end_of(society, b) {
            a
        } else {
            b
        };
        let ends = (
            end_of(society, a).unwrap(),
            end_of(society, b).unwrap(),
        );
        RoadDrawn {
            entity: Entity::PLACEHOLDER,
            groove: Entity::PLACEHOLDER,
            level: RoadLevel::Paved,
            course: Course::of(land, ends),
            cost: Cost { tris: 0, bytes: 0 },
            route: Route::between(land, ends.0, ends.1),
            span: None,
            first,
        }
    }

    #[test]
    fn a_way_through_a_parent_turns_at_its_platform_and_one_to_it_goes_to_its_door()
     {
        let mut land = testing::land(1);
        let mut society = Society::default();
        let town = society.found_town(&mut land);
        let lead = society.town(town).unwrap().lead;
        let a = society.add_child(&land, town, Some(lead)).unwrap();
        let b = society.add_child(&land, town, Some(lead)).unwrap();
        let site = society.town(town).unwrap().site;
        let centre = land.sites[site].at;
        let hall_door = plot(&land, site, HALL_PLOT).door();
        // A walk from a to b goes a -> lead -> b.
        let way = society.way(a, b).unwrap();
        assert_eq!(way, [a, lead, b]);
        let down = road(&land, &society, a, lead);
        // Where the robot is when its gone is `gone`, as arc length
        // from the road's start.
        let arc = |road: &RoadDrawn, from: AgentId, gone: f32| {
            if road.first == from {
                gone
            } else {
                road.route.total() - gone
            }
        };
        let (lo, hi) = leg_bounds(
            &land,
            &society,
            &down,
            a,
            lead,
            WayEnds {
                first: true,
                last: false,
            },
        );
        assert_eq!(lo, 0.0);
        let (p, _) = down.route.at(arc(&down, a, hi));
        let at = Vec2::new(p.x, p.z);
        // It turns on the common, away from the hall's door.
        assert!(
            at.distance(centre) < land.set.town.plaza_radius,
            "turns at {at:?}, the common is at {centre:?}"
        );
        assert!(
            at.distance(hall_door) > 1.0,
            "turns at {at:?}, the hall's door is at {hall_door:?}"
        );
        // The next leg starts where the one before it stopped.
        let up = road(&land, &society, lead, b);
        let (lo, _) = leg_bounds(
            &land,
            &society,
            &up,
            lead,
            b,
            WayEnds {
                first: false,
                last: true,
            },
        );
        let (p, _) = up.route.at(arc(&up, lead, lo));
        let next = Vec2::new(p.x, p.z);
        assert!(next.distance(centre) < land.set.town.plaza_radius);
        assert!(
            next.distance(hall_door) > 1.0,
            "{next:?} {hall_door:?}"
        );
        // A walk to the lead's own house goes all the way to its
        // door.
        let (_, hi) = leg_bounds(
            &land,
            &society,
            &down,
            a,
            lead,
            WayEnds {
                first: true,
                last: true,
            },
        );
        let (p, _) = down.route.at(arc(&down, a, hi));
        let end = Vec2::new(p.x, p.z);
        assert!(
            end.distance(hall_door) < 0.5,
            "ends at {end:?}, the hall's door is at {hall_door:?}"
        );
    }
}
