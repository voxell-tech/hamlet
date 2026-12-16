//! The land: height, rivers, town sites and the corridors between
//! them. It has no edge: every part of it follows from the seed and
//! from where the sites lie.

mod corridor;
mod terrain;
#[cfg(test)]
mod tests;

use std::f32::consts::TAU;
use std::ops::Deref;
use std::sync::Arc;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::GeneratorSettings;
use super::noise::{key, perlin, signed, unit};
use crate::meshes::smoothstep;
use crate::palette::Palette;

/// The shape of the land.
#[derive(Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandSettings {
    pub water_y: f32,
    /// Ground height of every town's centre.
    pub site_y: f32,
    /// Distance between neighbouring town sites.
    pub site_spacing: f32,
    /// Rings of sites the land has around the middle one before any
    /// more are asked for.
    pub site_rings: i32,
    /// The terrace: how far its middle lies from the island's
    /// middle, its radius, how far its top stands over the plains,
    /// and the width of the slope down from its top.
    pub terrace_out: f32,
    pub terrace_radius: f32,
    pub terrace_rise: f32,
    pub terrace_slope: f32,
    /// Side of one tile of ground at its finest.
    pub chunk: f32,
    /// Width of a cell of the finest grid the ground is drawn in, up
    /// close. Everything stands on the ground it draws. A whole
    /// number of them spans a tile.
    pub cell: f32,
    /// The height the plains lie about.
    pub plain_y: f32,
    /// The hills of the plains and the fine grain over them, each as
    /// the scale of its noise and its height.
    pub hills: (f32, f32),
    pub grain: (f32, f32),
    /// Each island: how far its land reaches from its middle and
    /// from what stands on it, the wobble of its coast as the scale
    /// of its noise and how far it reaches, and the depth under the
    /// water of the floor off the shore and far out.
    pub island: f32,
    pub coast: (f32, f32),
    pub shelf: f32,
    pub sea_floor: f32,
    /// The least and the most width of the skirt an island's rim
    /// falls to the sea floor in: steep where narrow, gentle where
    /// wide.
    pub rim: (f32, f32),
    /// How far the edges of hills and of the coast are pushed in and
    /// out, so that they wander.
    pub ragged: f32,
    /// Reach of the home plains from the middle. Hills stand only
    /// beyond.
    pub plains: f32,
    /// The wobble of the home plains' edge, as the scale of its
    /// noise and how far it reaches.
    pub edge: (f32, f32),
    /// The hills beyond the plains, each a stroke: the side of the
    /// cells one may stand in and the share of cells with one; the
    /// most length of its line; the least and the most height of its
    /// top, width of its level top about the line, and angle of its
    /// skirt, in degrees.
    pub mounds: (f32, f32),
    pub mound_length: f32,
    pub mound_height: (f32, f32),
    pub mound_size: (f32, f32),
    pub mound_skirt: (f32, f32),
    /// Distance between one river and the next.
    pub river_gap: f32,
    /// A river's bends, as the scale of the noise and how far it
    /// reaches: the broad ones and the tight ones.
    pub bends: (f32, f32),
    pub kinks: (f32, f32),
    /// The scale of the noise a river drifts by.
    pub drift_scale: f32,
    /// Farthest a river may wander from its own line, besides its
    /// bends. Well under half the gap, so no two meet.
    pub river_drift: f32,
    /// Variation of the land beyond the home plains from one region
    /// to the next: the thinning or thickening of its woods, and the
    /// share of its grass that turns to heath.
    pub wilds: f32,
    pub heath: f32,
    /// Side of a cell of the grid trees are scattered on, and where
    /// the corner of its first cell lies from the middle of its
    /// island.
    pub tree_cell: f32,
    pub tree_origin: f32,
}

/// A cell of the grid the land lays its sites and corridors on.
type Cell = (i32, i32);

/// The rise by the sea that the Lighthouse, the Hall, the library and
/// the first Hearth stand on: a level top over the plains whose edge
/// wanders a little, with a grassy slope down from it all round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terrace {
    pub at: Vec2,
    pub radius: f32,
    /// The height of its top.
    pub y: f32,
    /// The width of the slope from its top's edge down to the ground
    /// about it.
    pub slope: f32,
    /// The way from the island's middle out to it and on to sea.
    pub seaward: Vec2,
    /// The seed its edge wanders by.
    seed: u32,
}

impl Terrace {
    /// The most its edge wanders in or out of its radius.
    pub const WANDER: f32 = 2.5;

    /// The scale of the edge's wandering, in waves a metre.
    pub const WANDER_SCALE: f32 = 0.09;

    /// `local`, measured in the terrace's frame, whose +Z is
    /// seaward and +X to its right, as a place on the land.
    pub fn place(&self, local: Vec2) -> Vec2 {
        let right = Vec2::new(self.seaward.y, -self.seaward.x);
        self.at + right * local.x + self.seaward * local.y
    }

    /// The turn about the vertical of something on the terrace that
    /// faces `local`'s way in its frame.
    pub fn turn(&self, local: Vec2) -> f32 {
        let way = self.place(local) - self.at;
        way.x.atan2(way.y)
    }

    /// How much of the terrace's height stands at `p`: all of it on
    /// its top, falling away down its slope, `margin` wider.
    pub fn share(&self, p: Vec2, margin: f32) -> f32 {
        let wander = Self::WANDER
            * perlin(p * Self::WANDER_SCALE, self.seed + 66);
        let edge = self.radius + wander;
        smoothstep(
            edge + self.slope + margin,
            edge,
            p.distance(self.at),
        )
    }
}

/// The cove cut into the terrace's seaward side, the Lighthouse
/// tucked into its head: a round of sea water just wide enough for
/// the Lighthouse and its ramp, opening by a narrow inlet that widens
/// as it runs out to the open sea, its walls rough rock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cove {
    /// The middle of its round head, where the Lighthouse stands.
    pub at: Vec2,
    /// The way out of it to sea.
    pub out: Vec2,
    /// The height of its bed, under the water.
    pub bed: f32,
    /// The seed its walls wander by.
    seed: u32,
}

impl Cove {
    /// The way from the terrace's middle to the cove's head, in the
    /// terrace's frame, whose +Z is seaward.
    const BEARING: Vec2 = Vec2::new(-0.25, 1.0);

    /// The radius of its head, about the Lighthouse's ramp.
    pub const HEAD: f32 = 4.0;

    /// Half the inlet's width by the head and out at sea, and how far
    /// out from the head it opens from the one to the other.
    pub const NARROW: f32 = 2.0;
    pub const WIDE: f32 = 6.5;
    pub const OPENS: (f32, f32) = (4.0, 15.0);

    /// The width over which its walls rise to the ground about it,
    /// and how far the inlet runs out to sea.
    pub const EASE: f32 = 0.9;
    pub const LENGTH: f32 = 45.0;

    /// How far its walls wander in or out, and the scale they wander
    /// at, in waves a metre.
    pub const WANDER: f32 = 0.7;
    pub const WANDER_SCALE: f32 = 0.35;

    /// How deep its bed lies under the water.
    const DEPTH: f32 = 1.6;

    /// How much of the way down to its bed the ground at `p` is cut:
    /// all of it inside, none past its walls.
    pub fn share(&self, p: Vec2) -> f32 {
        let off = p - self.at;
        let along = off.dot(self.out).clamp(0.0, Self::LENGTH);
        let (open, wide) = Self::OPENS;
        let half = Self::NARROW
            + (Self::WIDE - Self::NARROW)
                * smoothstep(open, wide, along);
        let inlet = off.distance(self.out * along) - half;
        let head = off.length() - Self::HEAD;
        // Its walls only ever wander back, so that they never close
        // in on the Lighthouse or the pier.
        let back = Self::WANDER
            * (0.5
                + 0.5
                    * perlin(p * Self::WANDER_SCALE, self.seed + 67));
        smoothstep(Self::EASE, 0.0, inlet.min(head) - back)
    }
}

/// A piece of land with water all round it.
#[derive(Clone, Debug, PartialEq)]
pub struct Island {
    /// The points its land reaches about: its middle, the origin,
    /// then the towns on it.
    pub shores: Vec<Vec2>,
}

/// Where a point stands on the land: its place, and how far inside
/// the coast it lies.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub local: Vec2,
    pub inside: f32,
}

/// Level ground for a town.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    /// Where it stands: its place, or pushed clear of the towns laid
    /// down before it (`LandData::lay_out`).
    pub at: Vec2,
    /// The town's own rotation, so towns do not line up.
    pub turn: f32,
    /// False where another site crowds it.
    pub buildable: bool,
    /// Its place until it is moved.
    pub home: Vec2,
    /// Where its town was set down: `home`, or where a chief moved
    /// it.
    pub place: Vec2,
    /// The radius its town builds within
    /// (`TownSettings::radius_for`).
    pub radius: f32,
    cell: Cell,
}

impl Site {
    pub fn has_moved(&self) -> bool {
        self.at != self.home
    }

    /// True when a chief set its town down away from its home. The
    /// towns about it give way to it.
    pub fn is_pinned(&self) -> bool {
        self.place != self.home
    }
}

/// Reason a town cannot stand somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// On water, or with a house in it.
    Water,
    /// On a hill.
    Steep,
    /// On top of another town, or of something else that holds its
    /// ground.
    Crowded,
    /// On the terrace, or so far toward it that the island would
    /// grow past it.
    Terrace,
}

/// The lie of the land for one seed, shared with the background
/// tasks that build the ground and find the trees.
#[derive(Resource, Clone)]
pub struct Land(Arc<LandData>);

impl Land {
    pub fn new(
        seed: u32,
        set: GeneratorSettings,
        pal: Palette,
    ) -> Self {
        Land(Arc::new(LandData::new(seed, set, pal)))
    }

    /// Readies one more site and returns its number: the nearest
    /// cell to the middle of the island that suits a town, lies clear
    /// of every site's claim and is not `taken`.
    pub(crate) fn open_site(
        &mut self,
        taken: impl Fn(Vec2) -> bool,
    ) -> usize {
        let room = self.set.town.keep_apart * 0.5;
        let mut ring = 0;
        let found = loop {
            let free = self.ring(ring).into_iter().find_map(|cell| {
                let home = self.hex_at(cell.0, cell.1);
                let open = !(0..self.sites.len()).any(|s| {
                    self.sites[s].at.distance(home)
                        < room + self.claim(s)
                }) && self.suits(home).is_ok()
                    && !taken(home);
                open.then_some((cell, home))
            });
            if let Some(found) = free {
                break found;
            }
            ring += 1;
        };
        let (cell, home) = found;
        let turn = self.turn_of(cell);
        let radius = self.set.town.radius;
        let land = Arc::make_mut(&mut self.0);
        land.sites.push(Site {
            at: home,
            turn,
            buildable: true,
            home,
            place: home,
            radius,
            cell,
        });
        land.index();
        land.sites.len() - 1
    }

    /// Sets a site's town down at `to`, and the level ground with
    /// it. The ground it leaves is as the land would have it, and
    /// the towns in its way are pushed aside.
    pub(crate) fn move_site(&mut self, site: usize, to: Vec2) {
        if self.sites.get(site).is_none_or(|s| s.place == to) {
            return;
        }
        let land = Arc::make_mut(&mut self.0);
        land.sites[site].place = to;
        land.lay_out();
        land.gather();
    }

    /// Keeps each round of ground level and clear of trees, and lets
    /// go of any held before that is not among them.
    pub fn hold(&mut self, rounds: &[(Vec2, f32)]) {
        if self.held() == rounds {
            return;
        }
        let land = Arc::make_mut(&mut self.0);
        land.holds.clear();
        land.holds = rounds
            .iter()
            .map(|&(at, radius)| Hold {
                at,
                radius,
                y: land.height(at),
            })
            .collect();
    }

    /// Grows the island about the sites in `settled`, which have
    /// towns, each with the radius its town builds within, in the
    /// order the towns were founded. Lets go of the land about any
    /// others.
    pub fn settle(&mut self, settled: &[(usize, f32)]) {
        if self.settled == settled {
            return;
        }
        let land = Arc::make_mut(&mut self.0);
        land.settled = settled.to_vec();
        let base = land.set.town.radius;
        for site in &mut land.sites {
            site.radius = base;
        }
        for &(site, radius) in settled {
            if let Some(site) = land.sites.get_mut(site) {
                site.radius = radius;
            }
        }
        land.lay_out();
        land.gather();
    }
}

impl Deref for Land {
    type Target = LandData;

    fn deref(&self) -> &LandData {
        &self.0
    }
}

#[derive(Clone)]
pub struct LandData {
    pub seed: u32,
    /// The settings it was built from.
    pub set: GeneratorSettings,
    /// The sites of the island.
    pub sites: Vec<Site>,
    island: Island,
    terrace: Terrace,
    cove: Cove,
    river_dir: Vec2,
    /// The sites that reach into each square of ground.
    near: HashMap<Cell, Vec<u32>>,
    /// The most any site's radius has grown past a town's first.
    grown: f32,
    /// Ground held level by something that is not a town.
    holds: Vec<Hold>,
    /// The sites that have a town, which the island reaches about,
    /// each with its radius, in the order the towns were founded.
    settled: Vec<(usize, f32)>,
    pub pal: Palette,
}

/// A round of ground kept level and clear of trees, as a site is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold {
    at: Vec2,
    radius: f32,
    /// The height it is kept at: the land's own at its middle.
    y: f32,
}

/// Distance past a hold's edge over which the ground eases back to
/// its own lie.
const HOLD_EASE: f32 = 7.0;

/// Open ground a town keeps between its edge and the foot of the
/// terrace's slope.
const TERRACE_CLEAR: f32 = 6.0;

/// Distance a road between towns keeps from a hold's edge.
const HOLD_CLEAR: f32 = 3.0;

const HEX_DIRS: [Cell; 6] =
    [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

fn hex_ring(q: i32, r: i32) -> i32 {
    (q.abs() + r.abs() + (q + r).abs()) / 2
}

impl LandData {
    fn new(seed: u32, set: GeneratorSettings, pal: Palette) -> Self {
        let a = unit(key(&[seed, 11])) * TAU;
        let rings = set.land.site_rings;
        let spacing = set.land.site_spacing;
        let mut land = Self {
            seed,
            set,
            sites: Vec::new(),
            island: Island {
                shores: vec![Vec2::ZERO],
            },
            terrace: Terrace {
                at: Vec2::ZERO,
                radius: 0.0,
                y: 0.0,
                slope: 0.0,
                seaward: Vec2::Y,
                seed,
            },
            cove: Cove {
                at: Vec2::ZERO,
                out: Vec2::Y,
                bed: 0.0,
                seed,
            },
            river_dir: Vec2::new(a.cos(), a.sin()),
            near: HashMap::default(),
            grown: 0.0,
            holds: Vec::new(),
            settled: Vec::new(),
            pal,
        };
        land.terrace = land.lay_terrace();
        land.cove = land.lay_cove();
        // Outward from the middle, so the first towns are neighbours.
        for ring in 0..=rings {
            for cell in land.ring(ring) {
                let home = land.hex_at(cell.0, cell.1);
                let crowded = land
                    .sites
                    .iter()
                    .any(|s| s.at.distance(home) < spacing * 0.8);
                land.sites.push(Site {
                    at: home,
                    turn: land.turn_of(cell),
                    buildable: !crowded && !land.by_terrace(home),
                    home,
                    place: home,
                    radius: land.set.town.radius,
                    cell,
                });
            }
        }
        land.index();
        land
    }

    /// The cells at `ring` steps from the middle one, in the order
    /// their sites are numbered.
    fn ring(&self, ring: i32) -> Vec<Cell> {
        let mut cells = Vec::new();
        for q in -ring..=ring {
            for r in -ring..=ring {
                if hex_ring(q, r) == ring {
                    cells.push((q, r));
                }
            }
        }
        cells.sort_by_key(|&(q, r)| {
            let p = self.hex_at(q, r);
            (p.y.atan2(p.x) * 1000.0) as i32
        });
        cells
    }

    fn turn_of(&self, (q, r): Cell) -> f32 {
        unit(key(&[self.seed, 13, q as u32, r as u32])) * TAU
    }

    /// Reach of a site's hold on the ground and on what grows there.
    fn reach(&self) -> f32 {
        let town = &self.set.town;
        (town.radius + 15.0).max(town.gate_radius + 12.0)
            + 1.0
            + self.grown
    }

    /// The round of ground the town of `site` claims: its radius and
    /// the room kept about it.
    pub fn claim(&self, site: usize) -> f32 {
        let town = &self.set.town;
        let grown = self.sites[site].radius - town.radius;
        town.keep_apart * 0.5 + grown
    }

    /// The plots of the town of `site` that may stand within its
    /// radius
    /// ([`TownSettings::plots_within`](super::layout::TownSettings::plots_within)).
    pub fn plots(&self, site: usize) -> u32 {
        self.set.town.plots_within(self.sites[site].radius)
    }

    /// Sets each settled site where it stands: at its place, or,
    /// where that is in the claim of a town laid down before it,
    /// pushed out along one way, away from that claim, until it is
    /// clear of every claim laid before it. Towns a
    /// chief set down are laid first, then the rest, each in the
    /// order they were founded. Two towns at their homes keep the
    /// distance the land gave them, and as much again as they have
    /// grown.
    fn lay_out(&mut self) {
        let (base, room) =
            (self.set.town.radius, self.set.town.keep_apart * 0.5);
        for site in &mut self.sites {
            site.at = site.place;
        }
        let order = self
            .settled
            .iter()
            .map(|&(site, _)| site)
            .filter(|&s| {
                self.sites.get(s).is_some_and(Site::is_pinned)
            })
            .chain(self.settled.iter().map(|&(site, _)| site).filter(
                |&s| {
                    self.sites.get(s).is_some_and(|s| !s.is_pinned())
                },
            ))
            .collect::<Vec<_>>();
        let mut laid = Vec::<usize>::new();
        for i in order {
            let place = self.sites[i].place;
            // The claim laid before that `at` lies in: its middle,
            // and how far from it `i` must stand.
            let inside = |at: Vec2| {
                laid.iter().find_map(|&j| {
                    let (a, b) = (&self.sites[i], &self.sites[j]);
                    let apart = if a.is_pinned() || b.is_pinned() {
                        room * 2.0
                    } else {
                        a.home.distance(b.home).min(room * 2.0)
                    };
                    let given =
                        apart + (a.radius - base) + (b.radius - base);
                    (b.at.distance(at) < given - 1e-3)
                        .then_some((b.at, given))
                })
            };
            let mut at = place;
            if let Some((first, _)) = inside(place) {
                // Out along one way, away from the first claim it is
                // in, past each claim the way runs into. A straight
                // way leaves a round claim once, so this ends clear
                // of them all.
                let way = (place - first)
                    .try_normalize()
                    .or_else(|| place.try_normalize())
                    .unwrap_or(Vec2::X);
                while let Some((other, given)) = inside(at) {
                    let o = at - other;
                    let along = o.dot(way);
                    let out = -along
                        + (along * along - o.length_squared()
                            + given * given)
                            .max(0.0)
                            .sqrt();
                    at += way * (out + 1e-2);
                }
            }
            self.sites[i].at = at;
            laid.push(i);
        }
        self.index();
    }

    /// Notes which sites reach into which square of ground.
    fn index(&mut self) {
        let base = self.set.town.radius;
        self.grown = self
            .sites
            .iter()
            .map(|site| site.radius - base)
            .fold(0.0, f32::max);
        let reach = self.reach();
        let mut near = HashMap::<Cell, Vec<u32>>::default();
        for (i, site) in self.sites.iter().enumerate() {
            let lo = ((site.at - reach) / reach).floor();
            let hi = ((site.at + reach) / reach).floor();
            for x in lo.x as i32..=hi.x as i32 {
                for z in lo.y as i32..=hi.y as i32 {
                    near.entry((x, z)).or_default().push(i as u32);
                }
            }
        }
        self.near = near;
    }

    /// Distance from `p` to the nearest site, less what its radius
    /// has grown past a town's first, so that a grown town holds its
    /// ground as far out as it builds. Very large where none is
    /// within reach.
    pub(crate) fn site_dist(&self, p: Vec2) -> f32 {
        let square = (p / self.reach()).floor();
        let Some(ids) =
            self.near.get(&(square.x as i32, square.y as i32))
        else {
            return f32::MAX;
        };
        let base = self.set.town.radius;
        ids.iter()
            .map(|&i| {
                let site = &self.sites[i as usize];
                site.at.distance(p) - (site.radius - base)
            })
            .fold(f32::MAX, f32::min)
    }

    /// Distance from `p` to the middle of the nearest site, however
    /// far its town has grown. Very large where none is within
    /// reach.
    pub(crate) fn middle_dist(&self, p: Vec2) -> f32 {
        let square = (p / self.reach()).floor();
        let Some(ids) =
            self.near.get(&(square.x as i32, square.y as i32))
        else {
            return f32::MAX;
        };
        ids.iter()
            .map(|&i| self.sites[i as usize].at.distance_squared(p))
            .fold(f32::MAX, f32::min)
            .sqrt()
    }

    /// The place of a cell's site: a jittered hex grid about the
    /// island's middle, moved back from the river.
    fn hex_at(&self, q: i32, r: i32) -> Vec2 {
        let turn = unit(key(&[self.seed, 12])) * TAU;
        let grid = Vec2::new(
            q as f32 + r as f32 * 0.5,
            r as f32 * 0.866_025_4,
        ) * self.set.land.site_spacing;
        let jitter = Vec2::new(
            signed(key(&[self.seed, 14, q as u32, r as u32])),
            signed(key(&[self.seed, 15, q as u32, r as u32])),
        ) * 6.0;
        let p = Vec2::from_angle(turn).rotate(grid) + jitter;
        self.clear_of_river(p, self.set.town.radius + 3.0)
    }

    /// The cell whose middle `p` is nearest, jitter aside.
    fn cell_of(&self, p: Vec2) -> Cell {
        let turn = unit(key(&[self.seed, 12])) * TAU;
        let grid = Vec2::from_angle(-turn).rotate(p)
            / self.set.land.site_spacing;
        let r = grid.y / 0.866_025_4;
        let q = grid.x - r * 0.5;
        // Rounded as a cube coordinate, so the nearest hexagon wins.
        let s = -q - r;
        let (mut rq, mut rr, rs) = (q.round(), r.round(), s.round());
        let (dq, dr, ds) =
            ((rq - q).abs(), (rr - r).abs(), (rs - s).abs());
        if dq > dr && dq > ds {
            rq = -rr - rs;
        } else if dr > ds {
            rr = -rq - rs;
        }
        (rq as i32, rr as i32)
    }

    /// The sites that have a town, each with its radius, in the
    /// order the towns were founded.
    pub fn settled(&self) -> &[(usize, f32)] {
        &self.settled
    }

    /// The way the rivers run.
    pub(crate) fn river_dir(&self) -> Vec2 {
        self.river_dir
    }

    /// Each round of held ground: its middle, its radius and the
    /// height it is held at.
    pub(crate) fn hold_levels(
        &self,
    ) -> impl Iterator<Item = Vec4> + '_ {
        self.holds
            .iter()
            .map(|h| Vec4::new(h.at.x, h.at.y, h.radius, h.y))
    }

    /// The island.
    pub fn island(&self) -> &Island {
        &self.island
    }

    /// The terrace by the harbor.
    pub fn terrace(&self) -> &Terrace {
        &self.terrace
    }

    /// The cove the Lighthouse stands in.
    pub fn cove(&self) -> &Cove {
        &self.cove
    }

    /// The cove at the terrace's seaward edge: its head at the least
    /// reach of the terrace's top on [`Cove::BEARING`], so that the
    /// ground past its wall on the landward side is the top, running
    /// out away from the terrace's middle.
    fn lay_cove(&self) -> Cove {
        let terrace = &self.terrace;
        let out = (terrace.place(Cove::BEARING) - terrace.at)
            .normalize_or(terrace.seaward);
        Cove {
            at: terrace.at + out * (terrace.radius - Terrace::WANDER),
            out,
            bed: self.set.land.water_y - Cove::DEPTH,
            seed: self.seed,
        }
    }

    /// The points the island reaches about.
    pub fn shores(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.island.shores.iter().copied()
    }

    /// How far the land can lie from the island's middle: from its
    /// farthest shore, out by the island's reach, the coast's
    /// wobble and the most the smooth joining of the reaches adds.
    pub fn extent(&self) -> f32 {
        let set = &self.set.land;
        let out = self.shores().map(Vec2::length).fold(
            self.terrace.at.length() + self.terrace.radius,
            f32::max,
        );
        out + set.island * 1.3 + set.coast.1 + set.ragged
    }

    /// The water's edge on the straight way from `from` along `way`:
    /// out to the first water, then back in to the last dry ground.
    pub fn coast_from(&self, from: Vec2, way: Vec2) -> Vec2 {
        const STEP: f32 = 0.5;
        let reach = self.extent() * 2.0;
        let mut out = 0.0;
        while out < reach && !self.is_water(from + way * out) {
            out += STEP;
        }
        while out > 0.0 && self.is_water(from + way * out) {
            out -= STEP;
        }
        from + way * out
    }

    /// Where the terrace stands: out from the middle toward the sea
    /// on the first bearing, of twelve from the seed's, whose ground
    /// no river runs near.
    fn lay_terrace(&self) -> Terrace {
        let set = &self.set.land;
        let first = unit(key(&[self.seed, 16])) * TAU;
        let clear = set.terrace_radius + set.terrace_slope + 20.0;
        let terrace = |k: u32| {
            let seaward =
                Vec2::from_angle(first + k as f32 * TAU / 12.0);
            Terrace {
                at: seaward * set.terrace_out,
                radius: set.terrace_radius,
                y: set.plain_y + set.terrace_rise,
                slope: set.terrace_slope,
                seaward,
                seed: self.seed,
            }
        };
        (0..12)
            .map(terrace)
            .find(|terrace| self.river_dist(terrace.at) > clear)
            .unwrap_or_else(|| terrace(0))
    }

    /// True when a town at `at` would stand on the terrace or so far
    /// toward it that the island would grow past it to the sea.
    pub fn by_terrace(&self, at: Vec2) -> bool {
        let terrace = &self.terrace;
        let room = self.set.town.radius + TERRACE_CLEAR;
        let foot = terrace.radius + Terrace::WANDER + terrace.slope;
        at.distance(terrace.at) < foot + room
            || at.dot(terrace.seaward)
                > (terrace.at.length() + terrace.radius) * 0.4
    }

    /// Sets the island's shores to its middle and the towns on it,
    /// each with the rim of what it has grown.
    fn gather(&mut self) {
        let base = self.set.town.radius;
        let towns = self
            .settled
            .iter()
            .filter_map(|&(i, _)| self.sites.get(i))
            .flat_map(|site| {
                let grown = site.radius - base;
                let rim = (grown > 0.0).then(|| {
                    (0..6).map(move |i| {
                        site.at
                            + Vec2::from_angle(i as f32 / 6.0 * TAU)
                                * grown
                    })
                });
                std::iter::once(site.at)
                    .chain(rim.into_iter().flatten())
            });
        self.island.shores =
            std::iter::once(Vec2::ZERO).chain(towns).collect();
    }

    /// The rounds of ground that are held, each with its radius.
    pub fn held(&self) -> Vec<(Vec2, f32)> {
        self.rounds().collect()
    }

    /// The rounds of [`LandData::held`], one by one.
    pub fn rounds(&self) -> impl Iterator<Item = (Vec2, f32)> + '_ {
        self.holds.iter().map(|h| (h.at, h.radius))
    }

    /// True when `p` lies on held ground or the terrace, or within
    /// `margin` of either.
    pub fn is_held(&self, p: Vec2, margin: f32) -> bool {
        let terrace = &self.terrace;
        terrace.share(p, margin) > 0.0
            || self
                .holds
                .iter()
                .any(|h| h.at.distance(p) < h.radius + margin)
    }

    /// Difference of the ground about a hold of `radius` from the
    /// land's own.
    pub(crate) fn hold_reach(radius: f32) -> f32 {
        radius + HOLD_EASE
    }
}
