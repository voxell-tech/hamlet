//! The places of things in a town and the run of a road between two
//! doors. A plot depends only on the seed, its site and its number; a
//! route only on the two plots it joins.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::land::Land;
use super::noise::{key, signed};
use crate::meshes::Line;

/// The layout of a town.
#[derive(Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TownSettings {
    /// Radius inside which a town builds and the ground is gentled.
    pub radius: f32,
    /// Distance from the centre at which roads join a corridor.
    pub gate_radius: f32,
    /// Houses round the common, for the lead's agents that have
    /// none under them, and their distance from the centre.
    pub ring: u32,
    pub ring_out: f32,
    /// Clusters round the common, between the houses of the ring:
    /// one for each of the lead's agents that has agents under it.
    pub clusters: u32,
    /// Houses of a cluster, the one at its middle included.
    pub cluster_slots: u32,
    /// Distance of a cluster's middle from the centre.
    pub cluster_out: f32,
    /// Distance of a cluster's houses from its middle, and the turn
    /// about it from one house to the next, in degrees.
    pub cluster_reach: f32,
    pub cluster_turn: f32,
    /// The small paved round in front of a cluster middle's door:
    /// its radius, the distance of its middle from the house's, and
    /// the height of its paving above the ground.
    pub pad_radius: f32,
    pub pad_out: f32,
    pub pad_lift: f32,
    /// How far a house stands off its place, and how far its door
    /// turns off its way, at most.
    pub plot_jitter: f32,
    pub door_jitter: f32,
    pub plaza_radius: f32,
    /// Height of the common's paving above the ground.
    pub plaza_lift: f32,
    /// Distance of the hall from the centre.
    pub hall_out: f32,
    /// Distance from a house's middle to where its roads end.
    pub door_out: f32,
    /// Room kept clear around a house's middle for the house itself.
    pub house_radius: f32,
    /// Room a road keeps from whatever it goes round.
    pub road_clearance: f32,
    /// Room a robot crossing open ground keeps from whatever it goes
    /// round.
    pub robot_clearance: f32,
    /// The board on the common, in the town's frame, with the
    /// radius roads keep clear.
    pub board: (Vec2, f32),
    /// The place the common's lantern hangs at, in the town's frame.
    pub lamp: Vec3,
    /// The least distance between the middle of a town that is set
    /// down and the middle of any other.
    pub keep_apart: f32,
}

impl TownSettings {
    /// Plots a town has: the hall, the ring and the clusters'.
    pub fn plots(&self) -> u32 {
        1 + self.ring + self.clusters * self.cluster_slots
    }

    /// How far from its middle the farthest house of a town stands.
    /// A town's ground is claimed out to [`TownSettings::radius`],
    /// which must hold it.
    pub fn extent(&self) -> f32 {
        self.ring_out.max(self.cluster_out + self.cluster_reach)
    }

    /// The turn of house `slot` of a cluster about its middle from
    /// the way in from the common: the houses gather in front of the
    /// middle's door, either side of the way in and then further
    /// round, so the road in comes straight to the door.
    fn slot_turn(&self, slot: u32) -> f32 {
        let k = slot.saturating_sub(1);
        let side = if k.is_multiple_of(2) { 1.0 } else { -1.0 };
        side * (k / 2 + 1) as f32 * self.cluster_turn.to_radians()
    }

    /// The plot of house `slot` of cluster `cluster`; slot 0 is its
    /// middle.
    pub fn cluster_plot(&self, cluster: u32, slot: u32) -> u32 {
        1 + self.ring + cluster * self.cluster_slots + slot
    }
}

/// The plot of a town's first lead, on the common.
pub const HALL_PLOT: u32 = 0;

/// Where a plot stands in its town.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing {
    Hall,
    /// The house of the ring round the common.
    Ring(u32),
    /// A cluster and the house of it, 0 at its middle.
    Cluster(u32, u32),
    /// Past the last plot.
    Beyond,
}

impl Placing {
    /// Where plot `k` of a town laid out by `town` stands.
    pub fn of(town: &TownSettings, k: u32) -> Self {
        let Some(j) = k.checked_sub(1) else {
            return Self::Hall;
        };
        if j < town.ring {
            return Self::Ring(j);
        }
        let j = j - town.ring;
        // A town of no clusters, or clusters of no houses, has
        // nothing past its ring.
        match j.checked_div(town.cluster_slots) {
            Some(c) if c < town.clusters => {
                Self::Cluster(c, j % town.cluster_slots)
            }
            _ => Self::Beyond,
        }
    }

    /// The cluster it is in.
    pub fn cluster(self) -> Option<u32> {
        match self {
            Self::Cluster(c, _) => Some(c),
            _ => None,
        }
    }

    /// A cluster's middle, kept for the lead's agents.
    pub fn is_middle(self) -> bool {
        matches!(self, Self::Cluster(_, 0))
    }
}

/// A place for one house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plot {
    pub at: Vec2,
    /// The way the door faces, as a rotation about Y from +Z.
    pub yaw: f32,
    /// False where the ground is wet or too far out.
    pub usable: bool,
    /// Distance from its middle to where its roads end.
    pub door_out: f32,
}

impl Plot {
    pub fn facing(&self) -> Vec2 {
        Vec2::new(self.yaw.sin(), self.yaw.cos())
    }

    pub fn door(&self) -> Vec2 {
        self.at + self.facing() * self.door_out
    }

    /// The spot the house's robot stands at when it has nothing to
    /// do.
    pub(crate) fn porch(&self) -> Vec2 {
        self.at
            + self.facing() * (self.door_out - 0.5)
            + self.facing().perp() * 1.45
    }
}

/// A point of the town at `site`, given in the town's own frame.
pub(crate) fn in_town(land: &Land, site: usize, local: Vec2) -> Vec2 {
    let s = &land.sites[site];
    s.at + Vec2::from_angle(s.turn).rotate(local)
}

/// The share of a turn round the common at which the `i`th of `n`
/// places stands. Every other place comes first, from the one
/// across the common from the hall, so the first few stand evenly
/// round and the one behind the hall comes last.
fn spread(i: u32, n: u32) -> f32 {
    let odd = n / 2;
    let at = if i < odd { 2 * i + 1 } else { 2 * (i - odd) };
    at as f32 / n.max(1) as f32
}

/// Plot `k` of the town at `site`. The hall stands on the common,
/// the ring of houses round it, and the clusters round them: a
/// house at each cluster's middle and the rest about it, their doors
/// toward its pad. A plot depends only on the seed, the site and its
/// number; which agent stands on which is the tree's to say
/// (`Society::add_child`).
pub fn plot(land: &Land, site: usize, k: u32) -> Plot {
    let seed = land.seed;
    let town = &land.set.town;
    let door_out = town.door_out;
    let hall = in_town(land, site, Vec2::new(0.0, -town.hall_out));
    if k == HALL_PLOT {
        let f = (land.sites[site].at - hall).normalize();
        return Plot {
            at: hall,
            yaw: f.x.atan2(f.y),
            usable: true,
            door_out,
        };
    }
    let (sk, kk) = (site as u32, k);
    let jitter = |k: u32| {
        Vec2::new(
            signed(key(&[seed, 31, sk, k])),
            signed(key(&[seed, 32, sk, k])),
        ) * town.plot_jitter
    };
    let placing = Placing::of(town, k);
    // Where it stands in the town's frame, and what its door looks
    // toward: the common, or its cluster middle's pad.
    let (local, toward) = match placing {
        Placing::Ring(i) => {
            let a = spread(i, town.ring) * TAU;
            (Vec2::from_angle(a) * town.ring_out, Vec2::ZERO)
        }
        Placing::Cluster(c, slot) => {
            let at = spread(c, town.clusters);
            let a = at * TAU + 0.5 * TAU / town.clusters as f32;
            let middle = Vec2::from_angle(a) * town.cluster_out;
            if slot == 0 {
                (middle, Vec2::ZERO)
            } else {
                let turn = a + PI + town.slot_turn(slot);
                let about =
                    Vec2::from_angle(turn) * town.cluster_reach;
                let stands = middle + jitter(town.cluster_plot(c, 0));
                let pad = stands - stands.normalize() * town.pad_out;
                (middle + about, pad)
            }
        }
        Placing::Hall | Placing::Beyond => {
            return Plot {
                at: land.sites[site].at,
                yaw: 0.0,
                usable: false,
                door_out,
            };
        }
    };
    let local = local + jitter(kk);
    let at = in_town(land, site, local);
    let f = (in_town(land, site, toward) - at).normalize();
    // A door a little off, but a cluster's middle square on to the
    // common, so its pad lies clear of the houses about it.
    let off = if placing.is_middle() {
        0.0
    } else {
        town.door_jitter
    };
    let yaw = f.x.atan2(f.y) + signed(key(&[seed, 33, sk, kk])) * off;
    let dry = [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
        .iter()
        .all(|&d| {
            land.height(at + d * 3.0) > land.set.land.water_y + 0.7
        });
    Plot {
        at,
        yaw,
        usable: dry && local.length() < town.radius - 1.5,
        door_out,
    }
}

/// The small paved round in front of a cluster middle's door.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    /// Its middle.
    pub at: Vec2,
    /// The height of its paving.
    pub top: f32,
    /// How far below its paving its skirt reaches.
    pub skirt: f32,
}

/// The pad of plot `k` when it is a cluster's middle. Its paving
/// lies level above the highest ground under it, and never below the
/// house's own ground, so neither the grass nor the door's flagstones
/// cover it; its skirt reaches past the lowest.
pub fn pad(land: &Land, site: usize, k: u32) -> Option<Pad> {
    let town = &land.set.town;
    if !Placing::of(town, k).is_middle() {
        return None;
    }
    let p = plot(land, site, k);
    let at = p.at + p.facing() * town.pad_out;
    let ground = core::iter::once(at)
        .chain((0..12).map(|i| {
            let turn = i as f32 / 12.0 * TAU;
            at + Vec2::from_angle(turn) * town.pad_radius
        }))
        .map(|q| land.surface(q))
        .collect::<Vec<_>>();
    let high = ground
        .iter()
        .copied()
        .fold(land.on_ground(p.at).y, f32::max);
    let low = ground.iter().copied().fold(f32::INFINITY, f32::min);
    let top = high + town.pad_lift;
    Some(Pad {
        at,
        top,
        skirt: top - low + town.pad_lift,
    })
}

/// Things on the common that roads go round: the board, with its
/// radius.
pub(crate) fn common_fixtures(
    land: &Land,
    site: usize,
) -> [(Vec2, f32); 1] {
    let town = &land.set.town;
    let (at, radius) = town.board;
    [(in_town(land, site, at), radius)]
}

/// Everything a road through the town at `site` must go round.
fn obstacles(land: &Land, site: usize) -> Vec<(Vec2, f32)> {
    let town = &land.set.town;
    let clear = town.road_clearance;
    let mut out = (0..town.plots())
        .map(|k| (plot(land, site, k).at, town.house_radius + clear))
        .collect::<Vec<_>>();
    out.extend(
        common_fixtures(land, site)
            .iter()
            .map(|&(p, r)| (p, r + clear)),
    );
    out
}

/// A way from the end of `head` to the start of `tail` that bends
/// round `obstacles`. The points of `head` and `tail` stay put.
pub(super) fn dodge(
    head: &[Vec2],
    tail: &[Vec2],
    obstacles: &[(Vec2, f32)],
) -> Vec<Vec2> {
    let (from, to) = (*head.last().unwrap(), tail[0]);
    let n = (from.distance(to) / 1.5).ceil().max(2.0) as usize;
    let mut pts = head.to_vec();
    pts.extend((1..n).map(|i| from.lerp(to, i as f32 / n as f32)));
    pts.extend_from_slice(tail);
    let free = head.len()..pts.len() - tail.len();
    let along = (to - from).normalize_or_zero();
    let push = |pts: &mut Vec<Vec2>| {
        for i in free.clone() {
            for &(c, r) in obstacles {
                let d = pts[i] - c;
                let len = d.length();
                if len < r {
                    // A point dead on the middle leaves to one side.
                    let out = if len > 1e-3 {
                        d / len
                    } else {
                        along.perp()
                    };
                    pts[i] = c + out * r;
                }
            }
        }
    };
    for _ in 0..60 {
        push(&mut pts);
        for i in free.clone() {
            let mid = (pts[i - 1] + pts[i + 1]) * 0.5;
            pts[i] = pts[i].lerp(mid, 0.5);
        }
    }
    for _ in 0..3 {
        push(&mut pts);
    }
    pts
}

/// The two fixed points a road starts with at a door: the door, and
/// a step straight out from it.
fn stem(land: &Land, p: &Plot) -> [Vec2; 2] {
    let town = &land.set.town;
    let out = town.house_radius + town.road_clearance + 0.35;
    [p.door(), p.at + p.facing() * out]
}

/// One end of a road: a plot in the town at a site.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub struct End {
    pub site: usize,
    pub plot: u32,
}

/// A road's line over the ground.
pub struct Route {
    pub line: Line,
    /// Height of the road's surface at each point of `line`.
    pub y: Vec<f32>,
    /// Height of each point above the ground: above zero on bridges
    /// and their ramps.
    pub raised: Vec<f32>,
    /// True where the paving of a common or a pad covers the road.
    pub on_plaza: Vec<bool>,
}

impl Route {
    /// The route between two ends. The order of the ends does not
    /// matter.
    pub fn between(land: &Land, a: End, b: End) -> Self {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let (pa, pb) =
            (plot(land, a.site, a.plot), plot(land, b.site, b.plot));
        let (sa, mut sb) = (stem(land, &pa), stem(land, &pb));
        sb.reverse();
        let way = if a.site == b.site {
            let mut round = obstacles(land, a.site);
            // Only a road to the hall comes on to the common. One
            // between two houses goes round it.
            if a.plot != HALL_PLOT && b.plot != HALL_PLOT {
                let town = &land.set.town;
                round.push((
                    land.sites[a.site].at,
                    // The smoothing of the line cuts a little in.
                    town.plaza_radius + town.road_clearance * 1.8,
                ));
            }
            dodge(&sa, &sb, &round)
        } else {
            let mid = land.corridor(a.site, b.site);
            let (first, last) = (mid[0], *mid.last().unwrap());
            let mut way =
                dodge(&sa, &[first], &obstacles(land, a.site));
            way.extend_from_slice(&mid[1..mid.len() - 1]);
            way.extend(dodge(&[last], &sb, &obstacles(land, b.site)));
            way
        };
        let pads = [a, b]
            .iter()
            .filter_map(|end| pad(land, end.site, end.plot))
            .collect::<Vec<_>>();
        Self::over(land, &way, [a.site, b.site], &pads)
    }

    /// The road along `way`, which ends at the commons of `ends` and
    /// runs on to the paving of `pads`.
    fn over(
        land: &Land,
        way: &[Vec2],
        ends: [usize; 2],
        pads: &[Pad],
    ) -> Self {
        let (water, town) = (land.set.land.water_y, &land.set.town);
        let line = Line::spline(way, 0.5);
        let at = |i: usize| Vec2::new(line.pts[i].x, line.pts[i].z);
        let n = line.pts.len();
        let ground =
            (0..n).map(|i| land.surface(at(i))).collect::<Vec<_>>();
        let wet = ground
            .iter()
            .map(|&g| g < water + 0.3)
            .collect::<Vec<_>>();
        let mut y = ground.clone();
        // A deck over water, eased down to the banks on both sides.
        if wet.contains(&true) {
            let mut near = vec![false; n];
            for i in (0..n).filter(|&i| wet[i]) {
                y[i] = water + land.set.road.deck;
                for slot in near
                    .iter_mut()
                    .take((i + 24).min(n))
                    .skip(i.saturating_sub(24))
                {
                    *slot = true;
                }
            }
            for _ in 0..80 {
                for i in 1..n - 1 {
                    if near[i] && !wet[i] {
                        let mid = (y[i - 1] + y[i + 1]) * 0.5;
                        y[i] = ground[i].max(mid);
                    }
                }
            }
        }
        let raised =
            (0..n).map(|i| y[i] - ground[i]).collect::<Vec<_>>();
        // Only the towns it joins have paving for it to run under.
        // A site it passes on the way, as a road to a town that was
        // moved may, is open ground.
        let mut on_plaza = (0..n)
            .map(|i| {
                ends.iter().any(|&site| {
                    land.sites[site].at.distance(at(i))
                        < town.plaza_radius - 0.25
                })
            })
            .collect::<Vec<_>>();
        for i in 0..n {
            if on_plaza[i] {
                y[i] = land.set.land.site_y + town.plaza_lift;
            }
        }
        for i in 0..n {
            let paved = pads.iter().find(|pad| {
                pad.at.distance(at(i)) < town.pad_radius - 0.25
            });
            if let Some(pad) = paved {
                on_plaza[i] = true;
                y[i] = pad.top;
            }
        }
        Self {
            line,
            y,
            raised,
            on_plaza,
        }
    }

    pub fn total(&self) -> f32 {
        self.line.total()
    }

    /// The point on the road's surface at arc length `s`, and the
    /// direction of travel.
    pub fn at(&self, s: f32) -> (Vec3, Vec3) {
        let (p, tan) = self.line.at(s);
        let i = self
            .line
            .len
            .partition_point(|&l| l < s)
            .clamp(1, self.y.len() - 1);
        let span =
            (self.line.len[i] - self.line.len[i - 1]).max(1e-6);
        let k = ((s - self.line.len[i - 1]) / span).clamp(0.0, 1.0);
        let y = self.y[i - 1] + (self.y[i] - self.y[i - 1]) * k;
        (Vec3::new(p.x, y, p.z), tan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::testing;

    /// The roads of the tree: from the hall to each house of the
    /// ring and each cluster's middle, and from a middle to the
    /// houses about it.
    fn tree_roads(land: &Land) -> Vec<(u32, u32)> {
        let town = &land.set.town;
        let mut roads = (1..=town.ring)
            .map(|k| (HALL_PLOT, k))
            .collect::<Vec<_>>();
        for c in 0..town.clusters {
            let middle = town.cluster_plot(c, 0);
            roads.push((HALL_PLOT, middle));
            for slot in 1..town.cluster_slots {
                roads.push((middle, town.cluster_plot(c, slot)));
            }
        }
        roads
    }

    #[test]
    fn clusters_stand_round_the_common_and_their_houses_face_its_pad()
    {
        let land = testing::land(1);
        let town = &land.set.town;
        assert!(
            town.extent() < town.radius - 1.5,
            "houses out to {} in a town of {}",
            town.extent(),
            town.radius
        );
        let spots = (0..town.plots())
            .map(|k| plot(&land, 0, k).at)
            .collect::<Vec<_>>();
        for (a, b) in (0..spots.len())
            .flat_map(|a| (a + 1..spots.len()).map(move |b| (a, b)))
        {
            assert!(
                spots[a].distance(spots[b]) > town.house_radius * 2.0,
                "houses {a} and {b} touch"
            );
        }
        for c in 0..town.clusters {
            let pad = pad(&land, 0, town.cluster_plot(c, 0)).unwrap();
            for slot in 1..town.cluster_slots {
                let k = town.cluster_plot(c, slot);
                assert_eq!(
                    Placing::of(town, k),
                    Placing::Cluster(c, slot)
                );
                let p = plot(&land, 0, k);
                let to = (pad.at - p.at).normalize();
                assert!(
                    p.facing().dot(to) > 0.95,
                    "house {k} looks away"
                );
            }
        }
        // A middle's pad stands clear of every other house.
        for c in 0..town.clusters {
            let middle = town.cluster_plot(c, 0);
            let pad = pad(&land, 0, middle).unwrap();
            let at = pad.at;
            assert!(
                pad.top > land.surface(at),
                "the pad of {middle} is buried"
            );
            for k in (0..town.plots()).filter(|&k| k != middle) {
                let d = spots[k as usize].distance(at);
                assert!(
                    d > town.pad_radius + town.house_radius,
                    "the pad of {middle} at {d} of house {k}"
                );
            }
        }
        assert_eq!(pad(&land, 0, town.cluster_plot(0, 1)), None);
        assert_eq!(Placing::of(town, HALL_PLOT), Placing::Hall);
        assert_eq!(Placing::of(town, town.plots()), Placing::Beyond);
    }

    #[test]
    fn a_road_of_the_tree_goes_round_the_houses_and_one_between_clusters_round_the_common()
     {
        let land = testing::land(1);
        let (middle, plaza) =
            (land.sites[0].at, land.set.town.plaza_radius);
        let nearest = |a: u32, b: u32| {
            let (ea, eb) =
                (End { site: 0, plot: a }, End { site: 0, plot: b });
            let route = Route::between(&land, ea, eb);
            route.line.nearest(middle.x, middle.y).0
        };
        let clear_of_houses = |a: u32, b: u32| {
            let (ea, eb) =
                (End { site: 0, plot: a }, End { site: 0, plot: b });
            let route = Route::between(&land, ea, eb);
            for k in (0..land.set.town.plots())
                .filter(|&k| k != a && k != b)
            {
                let c = plot(&land, 0, k).at;
                let (d, _) = route.line.nearest(c.x, c.y);
                assert!(
                    d > land.set.town.house_radius,
                    "road {a}-{b} at {d} of house {k}"
                );
            }
        };
        for (a, b) in tree_roads(&land) {
            clear_of_houses(a, b);
        }
        // Houses of different clusters go round the common, though
        // the tree has no road between them.
        let town = &land.set.town;
        for a in 0..town.clusters {
            for b in a + 1..town.clusters {
                let (pa, pb) = (
                    town.cluster_plot(a, 2),
                    town.cluster_plot(b, 2),
                );
                let d = nearest(pa, pb);
                assert!(d > plaza, "road {pa}-{pb} at {d}");
            }
        }
        assert!(
            nearest(HALL_PLOT, town.cluster_plot(0, 0)) < plaza + 3.0
        );
    }

    #[test]
    fn a_road_to_a_moved_town_is_whole_where_it_passes_a_site() {
        let mut land = testing::land(1);
        let reach = land.set.town.plaza_radius + 2.0;
        // A town set down beyond another site, as seen from the
        // first: its road runs past that site.
        let (first, by) = (land.sites[0].at, land.sites[2].at);
        let to = by + (by - first).normalize() * 110.0;
        land.move_site(3, to);
        let route = Route::between(
            &land,
            End { site: 0, plot: 0 },
            End { site: 3, plot: 0 },
        );
        let points = (0..route.line.pts.len()).map(|i| {
            let p = route.line.pts[i];
            (Vec2::new(p.x, p.z), route.on_plaza[i])
        });
        let mut passed = false;
        for (p, paved) in points {
            let ends = p.distance(first).min(p.distance(to));
            passed |= p.distance(by) < reach;
            // Paving covers it at the commons it joins and nowhere
            // else.
            assert!(!paved || ends < reach, "cut at {p}");
        }
        assert!(passed, "the road does not pass the site");
    }
}
