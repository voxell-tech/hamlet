//! Where the land puts the bazaar: near the terrace, on dry level
//! ground clear of every town and every other place.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::GROUNDS;
use crate::generator::land::Land;
use crate::generator::society::Society;

/// The bearing from the terrace's seaward way, in radians, that the
/// first spot tried lies on, landward and to its left.
const BEARING: f32 = 0.6;

/// How far each next bearing tried lies from the last, and how many
/// are tried.
const SWEEP: (f32, usize) = (0.3, 20);

/// How far farther out each next ring of bearings lies, and how
/// many rings are tried.
const RINGS: (f32, usize) = (8.0, 4);

/// The highest a hill may rise on the ground, as `Land::mound`
/// measures it.
const MOUND: f32 = 0.03;

/// The spot for the bazaar, `gap` clear of the terrace's slope: the
/// nearest to it that is dry, off the hills and clear of every
/// place, taken in or yet to be.
pub(super) fn site(
    land: &Land,
    society: &Society,
    gap: f32,
) -> Option<Vec2> {
    let terrace = land.terrace();
    let reach = terrace.radius + terrace.slope + GROUNDS + gap;
    let towns = land
        .sites
        .iter()
        .enumerate()
        .filter(|(_, site)| site.buildable)
        .map(|(k, site)| (site.at, land.claim(k)));
    let taken = society
        .claims
        .iter()
        .map(|claim| (claim.at, claim.radius))
        .chain(towns)
        .collect::<Vec<_>>();
    (0..RINGS.1)
        .flat_map(|ring| {
            let out = reach + ring as f32 * RINGS.0;
            (0..SWEEP.1).map(move |k| {
                // Alternately to the one side and to the other.
                let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                let turn = BEARING
                    + side * (k as f32 / 2.0).ceil() * SWEEP.0;
                (out, turn)
            })
        })
        .map(|(out, turn)| {
            let way = Vec2::new(-turn.sin(), -turn.cos());
            terrace.place(way * out)
        })
        .find(|&at| {
            taken.iter().all(|&(it, radius)| {
                it.distance(at) >= radius + GROUNDS
            }) && fits(land, at)
        })
}

/// True when the ground of the bazaar round `at` is dry, clear of
/// the rivers and off the hills.
fn fits(land: &Land, at: Vec2) -> bool {
    if land.river_dist(at) < GROUNDS + 2.0 {
        return false;
    }
    (0..8)
        .map(|i| {
            at + Vec2::from_angle(i as f32 / 8.0 * TAU) * GROUNDS
        })
        .chain([at])
        .all(|p| !land.is_water(p) && land.mound(p) <= MOUND)
}
