use bevy::prelude::*;

use super::*;
use crate::generator::land::Unfit;
use crate::generator::layout::{End, HALL_PLOT, Placing, Route};
use crate::generator::testing;

fn land() -> Land {
    testing::land(1)
}

fn small(land: &mut Land) -> Society {
    let mut s = Society::default();
    let t = s.found_town(land);
    for _ in 0..5 {
        s.add_agent(land, t).unwrap();
    }
    s
}

#[test]
fn what_an_agent_is_doing_is_no_part_of_the_shape() {
    let mut land = land();
    let mut s = small(&mut land);
    let shape = s.shape();
    s.set_state(AgentId(1), KeeperState::Working);
    assert_eq!(s.shape(), shape);
    s.set_level(Pair::new(AgentId(0), AgentId(1)), RoadLevel::Paved);
    assert_ne!(s.shape(), shape);
}

#[test]
fn the_way_between_two_agents_is_up_the_tree_and_down_and_over_the_leads()
 {
    let mut land = land();
    let mut s = small(&mut land);
    let lead = s.towns[0].lead;
    let ids = s
        .agents_of(TownId(0))
        .map(|a| a.id)
        .filter(|id| *id != lead)
        .collect::<Vec<_>>();
    let (a, b) = (ids[0], ids[1]);
    assert_eq!(s.way(a, a), Some(vec![a]));
    assert_eq!(s.way(a, lead), Some(vec![a, lead]));
    assert_eq!(s.way(lead, a), Some(vec![lead, a]));
    assert_eq!(s.way(a, b), Some(vec![a, lead, b]));

    // Another town is reached through the two leads.
    s.found_town(&mut land);
    let far = s.towns[1].lead;
    let mut roads = std::mem::take(&mut s.roads);
    roads.retain(|r| {
        s.agent(r.pair.0).map(|x| x.town)
            == s.agent(r.pair.1).map(|x| x.town)
    });
    s.roads = roads;
    assert_eq!(s.way(a, far), None);
    s.add_road(lead, far);
    assert_eq!(s.way(a, far), Some(vec![a, lead, far]));
    assert_eq!(s.way(b, far), Some(vec![b, lead, far]));
    s.remove_agent(&land, a);
    assert_eq!(s.way(a, far), None);
}

#[test]
fn growth_moves_nothing() {
    let mut land = land();
    let mut s = small(&mut land);
    let before = s.agents.clone();
    let t2 = s.found_town(&mut land);
    s.add_agent(&land, TownId(0)).unwrap();
    s.add_agent(&land, t2).unwrap();
    s.add_road(AgentId(1), AgentId(3));
    s.remove_agent(&land, AgentId(2));
    s.add_agent(&land, TownId(0)).unwrap();
    for old in before {
        let now = s.agent(old.id).unwrap();
        assert_eq!((now.town, now.plot), (old.town, old.plot));
    }
    // The newcomer built where the ruin was, and cleared it.
    let ruin = s.agent(AgentId(2)).unwrap();
    assert!(ruin.cleared);
    let on_it =
        s.agents_of(TownId(0)).filter(|a| a.plot == ruin.plot);
    assert_eq!(on_it.count(), 1);
    // Brought back, it stands on a plot of its own.
    let plot = ruin.plot;
    assert_eq!(s.restore(&land, AgentId(2)), Outcome::Changed);
    let back = s.agent(AgentId(2)).unwrap();
    assert!(!back.archived && !back.cleared);
    assert_ne!(back.plot, plot);
    assert_eq!(
        s.agents_of(TownId(0))
            .filter(|a| a.plot == back.plot)
            .count(),
        1
    );
    // Everyone has a road to the lead of its town.
    for t in &s.towns {
        for a in s.agents_of(t.id).filter(|a| a.id != t.lead) {
            assert!(s.road(Pair::new(a.id, t.lead)).is_some());
        }
    }
}

#[test]
fn merging_keeps_the_roads_of_both() {
    let mut land = land();
    let mut s = small(&mut land);
    // Agent 6 answers to agent 2, and its road is used.
    let kid =
        s.add_child(&land, TownId(0), Some(AgentId(2))).unwrap();
    s.set_level(Pair::new(AgentId(2), kid), RoadLevel::Rail);
    assert_eq!(
        s.merge(&land, AgentId(1), AgentId(2)),
        Outcome::Changed
    );
    assert!(s.agent(AgentId(2)).unwrap().archived);
    assert_eq!(s.agent(AgentId(2)).unwrap().into, Some(AgentId(1)));
    assert_eq!(s.agent(AgentId(1)).unwrap().wings, 1);
    // What answered to the agent merged away answers to the one it
    // went into, by a road of the same use.
    assert_eq!(s.agent(kid).unwrap().parent, Some(AgentId(1)));
    let kept = s.road(Pair::new(AgentId(1), kid)).unwrap();
    assert_eq!(kept.level, RoadLevel::Rail);
    assert!(s.roads.iter().all(|r| !r.pair.has_end(AgentId(2))));

    assert_eq!(
        s.split(&land, AgentId(1), AgentId(2)),
        Outcome::Changed
    );
    assert!(!s.agent(AgentId(2)).unwrap().archived);
    assert_eq!(s.agent(AgentId(2)).unwrap().into, None);
    assert_eq!(s.agent(AgentId(1)).unwrap().wings, 0);
    assert!(s.road(Pair::new(AgentId(0), AgentId(2))).is_some());
}

#[test]
fn towns_are_founded_where_they_always_were() {
    let mut land = land();
    let first = land.clone();
    let mut s = Society::default();
    let sites = first
        .sites
        .iter()
        .enumerate()
        .filter(|(_, site)| site.buildable)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    for &site in &sites {
        let id = s.found_town(&mut land);
        let town = s.town(id).unwrap();
        assert_eq!(town.site, site);
        assert_eq!(land.sites[site].at, first.sites[site].at);
        assert_eq!(land.sites[site].turn, first.sites[site].turn);
    }
    // The land was not touched: every plot is where it was.
    assert_eq!(land.sites, first.sites);
    for &site in &sites[..5] {
        for k in 0..land.set.town.first_plots() {
            assert_eq!(plot(&land, site, k), plot(&first, site, k));
        }
    }
}

#[test]
fn there_is_always_room_for_one_more_town() {
    let mut land = land();
    let mut s = small(&mut land);
    let apart = land.set.town.keep_apart;
    for n in 1..90 {
        let before = s
            .towns
            .iter()
            .map(|t| (t.id, t.site, land.sites[t.site].clone()))
            .collect::<Vec<_>>();
        let agents = s.agents.clone();
        let id = s.found_town(&mut land);
        assert_eq!(s.towns.len(), n + 1);
        // Nothing that stood moved or turned.
        for (town, site, stood) in before {
            assert_eq!(s.town(town).unwrap().site, site);
            assert_eq!(land.sites[site], stood);
        }
        for old in agents {
            let now = s.agent(old.id).unwrap();
            assert_eq!((now.town, now.plot), (old.town, old.plot));
        }
        let site = s.town(id).unwrap().site;
        let at = land.sites[site].at;
        assert!(!land.is_water(at));
        // A town readied past the first sites keeps its
        // distance and has plots to build on.
        if site >= 37 {
            for other in s.towns.iter().filter(|t| t.id != id) {
                let d = land.sites[other.site].at.distance(at);
                assert!(d >= apart, "{d} apart");
            }
            let usable = (0..land.set.town.first_plots())
                .filter(|&k| plot(&land, site, k).usable)
                .count();
            assert!(usable > 20, "{usable} plots");
        }
        // It is joined to every other town.
        let lead = s.town(id).unwrap().lead;
        for other in s.towns.iter().filter(|t| t.id != id) {
            assert!(s.road(Pair::new(lead, other.lead)).is_some());
        }
    }
    assert!(land.sites.len() > 90);
}

/// Open ground far from every town, for a town to be set down
/// on.
fn meadow(land: &Land, s: &Society, town: TownId) -> Vec2 {
    (0..900)
        .map(|i| {
            Vec2::from_angle(i as f32) * (150.0 + i as f32 * 0.4)
        })
        .find(|&p| {
            s.fits(land, Ground::Town(town), p).is_ok()
                // Not on the town's own site, which another may take.
                && s.towns.iter().all(|t| {
                    land.sites[t.site].at.distance(p)
                        >= land.set.town.keep_apart
                })
        })
        .unwrap()
}

#[test]
fn a_moved_town_keeps_everyone_and_everything_and_lands_where_put() {
    let mut land = land();
    let mut s = small(&mut land);
    let far = s.found_town(&mut land);
    s.add_agent(&land, far).unwrap();
    s.add_road(AgentId(1), AgentId(3));
    s.remove_agent(&land, AgentId(4));
    let town = TownId(0);
    let site = s.town(town).unwrap().site;
    let was = land.sites[site].clone();
    let before = s.clone();
    let other = land.sites[s.town(far).unwrap().site].clone();
    let to = meadow(&land, &s, town);

    assert_eq!(s.move_town(&mut land, town, to), Ok(()));
    // Nothing of the society changed: who lives where, on which
    // plot, and which roads there are.
    assert_eq!(s, before);
    assert_eq!(land.sites[site].at, to);
    assert_eq!(land.sites[site].turn, was.turn);
    assert_eq!(land.sites[s.town(far).unwrap().site], other);
    // Every house stands as it stood about the common, on dry
    // and level ground.
    let mut back = land.clone();
    back.move_site(site, was.at);
    for agent in s.agents.iter().filter(|a| a.town == town) {
        let (now, then) = (
            plot(&land, site, agent.plot),
            plot(&back, site, agent.plot),
        );
        assert!((now.at - to).distance(then.at - was.at) < 1e-3);
        assert!((now.yaw - then.yaw).abs() < 1e-4);
        assert!(now.usable);
    }
    // Its roads reach it where it is now.
    let lead = s.town(town).unwrap().lead;
    let across = s.town(far).unwrap().lead;
    let end = |agent: AgentId| {
        let a = s.agent(agent).unwrap();
        End {
            site: s.town(a.town).unwrap().site,
            plot: a.plot,
        }
    };
    let route = Route::between(&land, end(lead), end(across));
    let door = plot(&land, site, HALL_PLOT).door();
    let ends = [route.line.pts[0], *route.line.pts.last().unwrap()];
    assert!(
        ends.iter().any(|p| p.xz().distance(door) < 0.5),
        "{ends:?} {door}"
    );
    let inside = Route::between(&land, end(lead), end(AgentId(1)));
    for p in &inside.line.pts {
        assert!(p.xz().distance(to) < land.set.town.radius + 2.0);
    }
    // Set down again where it was, it is as it was.
    assert_eq!(s.move_town(&mut land, town, was.at), Ok(()));
    assert_eq!(land.sites[site], was);
}

#[test]
fn a_town_is_not_set_down_on_water_or_on_another_place() {
    let mut land = land();
    let mut s = small(&mut land);
    let other = s.found_town(&mut land);
    let town = TownId(0);
    let site = s.town(town).unwrap().site;
    let stood = land.sites.clone();
    let rejected = |s: &mut Society, land: &mut Land, to, why| {
        assert_eq!(s.move_town(land, town, to), Err(why));
        assert_eq!(land.sites, stood);
    };

    let river = (0..4000)
        .map(|i| Vec2::new(i as f32 * 0.5 - 1000.0, 40.0))
        .find(|&p| land.river_dist(p) < 1.0 && !land.by_terrace(p))
        .unwrap();
    rejected(&mut s, &mut land, river, Unfit::Water);

    let there = land.sites[s.town(other).unwrap().site].at;
    let beside = (0..16)
        .map(|k| there + Vec2::from_angle(k as f32 * 0.4) * 9.0)
        .find(|&p| land.suits(p).is_ok())
        .unwrap();
    rejected(&mut s, &mut land, beside, Unfit::Crowded);
    let peak = (0..4000)
        .map(|i| {
            Vec2::from_angle(i as f32) * (150.0 + i as f32 * 0.2)
        })
        .find(|&p| {
            land.mound(p) > 0.5 && land.suits(p) == Err(Unfit::Steep)
        })
        .unwrap();
    rejected(&mut s, &mut land, peak, Unfit::Steep);

    // Nor on ground something else holds, and nothing is
    // founded there.
    let to = meadow(&land, &s, town);
    s.claims.push(Claim {
        place: Ground::Chief,
        at: to + Vec2::new(10.0, 0.0),
        radius: 12.0,
    });
    rejected(&mut s, &mut land, to, Unfit::Crowded);
    // Nor on the terrace.
    let terrace = land.terrace().at;
    assert_eq!(
        s.fits(&land, Ground::Town(town), terrace),
        Err(Unfit::Terrace)
    );
    assert_eq!(land.sites[site], stood[site]);
    let home = stood
        .iter()
        .position(|site| {
            site.buildable
                && !s
                    .towns
                    .iter()
                    .any(|t| land.sites[t.site].at == site.at)
        })
        .unwrap();
    s.claims.push(Claim {
        place: Ground::Chief,
        at: stood[home].at,
        radius: 12.0,
    });
    let next = s.found_town(&mut land);
    assert_ne!(s.town(next).unwrap().site, home);
}

#[test]
fn a_town_that_grows_pushes_the_towns_after_it_aside() {
    let mut land = land();
    let mut s = Society::default();
    let first = s.found_town(&mut land);
    let second = s.found_town(&mut land);
    let site = |s: &Society, t: TownId| s.town(t).unwrap().site;
    let (a, b) = (site(&s, first), site(&s, second));
    let apart =
        |land: &Land| land.sites[a].at.distance(land.sites[b].at);
    let was = apart(&land);
    // The first grows past a step: the second, founded after it,
    // gives way by as much, and the first stays.
    let lead = s.town(first).unwrap().lead;
    let sub = s.add_child(&land, first, Some(lead)).unwrap();
    for _ in 0..30 {
        s.add_child(&land, first, Some(sub)).unwrap();
    }
    land.settle(&s.settled(&land));
    let grown = land.sites[a].radius - land.set.town.radius;
    assert!(grown > 0.0);
    assert_eq!(land.sites[a].at, land.sites[a].place);
    assert!(
        apart(&land)
            >= was.min(land.set.town.keep_apart) + grown - 1e-3
    );
    assert!(land.sites[b].has_moved() && !land.sites[b].is_pinned());
}

#[test]
fn a_town_is_founded_clear_of_one_that_was_moved() {
    let mut land = land();
    let mut s = small(&mut land);
    let first = s.town(TownId(0)).unwrap().site;
    let free = (0..land.sites.len())
        .find(|&i| i != first && land.sites[i].buildable)
        .unwrap();
    let near = (0..16)
        .map(|k| {
            land.sites[free].at
                + Vec2::from_angle(k as f32 * 0.4) * 8.0
        })
        .find(|&p| s.fits(&land, Ground::Town(TownId(0)), p).is_ok())
        .unwrap();
    assert_eq!(s.move_town(&mut land, TownId(0), near), Ok(()));
    let next = s.found_town(&mut land);
    let site = s.town(next).unwrap().site;
    assert_ne!(site, free);
    assert!(
        land.sites[site].at.distance(near)
            >= land.set.town.keep_apart
    );
    // One that the record sets down takes the site it would
    // have had, and stands where the record says.
    let to = meadow(&land, &s, next);
    let third = s.found_town_at(&mut land, to);
    let site = s.town(third).unwrap().site;
    assert_eq!(site, free);
    assert_eq!(land.sites[site].at, to);
    // A town that is removed leaves its site free at its own
    // place again.
    s.remove_town(third);
    let again = s.found_town(&mut land);
    let site = s.town(again).unwrap().site;
    assert_eq!(land.sites[site].at, land.sites[site].home);
}

/// Where an agent's house stands.
fn placing(land: &Land, s: &Society, agent: AgentId) -> Placing {
    Placing::of(&land.set.town, s.agent(agent).unwrap().plot)
}

/// The cluster an agent's house is in.
fn cluster(land: &Land, s: &Society, agent: AgentId) -> Option<u32> {
    placing(land, s, agent).cluster()
}

#[test]
fn the_leads_agents_ring_the_common_and_a_parent_moves_to_a_cluster_of_its_own()
 {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    // Three agents of the lead, on the ring round the common.
    let subs = (0..3)
        .map(|_| s.add_child(&land, t, Some(lead)).unwrap())
        .collect::<Vec<_>>();
    for &sub in &subs {
        assert!(matches!(placing(&land, &s, sub), Placing::Ring(_)));
    }
    // Agents come to answer to the second: it moves to the middle
    // of a cluster, they live about it, and nothing else moves.
    let before = s.agents.clone();
    let under = (0..3)
        .map(|_| s.add_child(&land, t, Some(subs[1])).unwrap())
        .collect::<Vec<_>>();
    let Placing::Cluster(c, 0) = placing(&land, &s, subs[1]) else {
        panic!("{:?}", placing(&land, &s, subs[1]));
    };
    for &agent in &under {
        let Placing::Cluster(of, slot) = placing(&land, &s, agent)
        else {
            panic!("{:?}", placing(&land, &s, agent));
        };
        assert_eq!(of, c);
        assert!(slot > 0);
    }
    for old in before.iter().filter(|a| a.id != subs[1]) {
        assert_eq!(s.agent(old.id).unwrap().plot, old.plot);
    }
    assert!(s.is_parent(subs[1]) && !s.is_parent(subs[0]));
    // Every road is a parent and its child, and each has one.
    for road in &s.roads {
        assert!(s.is_tree_road(road.pair), "{:?}", road.pair);
    }
    for agent in s.agents.iter().filter(|a| a.id != lead) {
        let parent = agent.parent.unwrap();
        assert!(s.road(Pair::new(agent.id, parent)).is_some());
    }
    // A subtree is the agent and all that answer to it.
    let mut tree = s.subtree(subs[1]);
    tree.sort();
    assert_eq!(tree.len(), 4);
    assert!(tree.contains(&subs[1]) && !tree.contains(&subs[0]));
}

#[test]
fn a_full_ring_sends_the_lead_s_agents_to_middles_and_a_cluster_grows_rows()
 {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    let set = land.set.town.clone();
    // More agents of the lead than the ring holds: the extra ones
    // take the middles of clusters.
    let kids = (0..set.ring + 2)
        .map(|_| s.add_child(&land, t, Some(lead)).unwrap())
        .collect::<Vec<_>>();
    let ringed = kids
        .iter()
        .filter(|&&kid| {
            matches!(placing(&land, &s, kid), Placing::Ring(_))
        })
        .count();
    assert_eq!(ringed, set.ring as usize);
    // A parent's cluster never fills: past the houses in front of
    // its middle, its newcomers take rows behind it, further out,
    // and the town's radius grows with them.
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    let sub = s.add_child(&land, t, Some(lead)).unwrap();
    let kids = (0..set.cluster_slots * 4)
        .map(|_| s.add_child(&land, t, Some(sub)).unwrap())
        .collect::<Vec<_>>();
    assert!(placing(&land, &s, sub).is_middle());
    for kid in &kids {
        assert_eq!(cluster(&land, &s, *kid), cluster(&land, &s, sub));
    }
    let town = s.town(t).unwrap();
    let middle = land.sites[town.site].at;
    let from = |agent: AgentId| {
        let k = s.agent(agent).unwrap().plot;
        plot(&land, town.site, k).at.distance(middle)
    };
    assert!(from(*kids.last().unwrap()) > from(sub));
    assert!(s.radius(&land, town) > set.radius);
}

#[test]
fn an_agent_given_a_new_parent_takes_those_under_it_to_the_new_cluster()
 {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    let a = s.add_child(&land, t, Some(lead)).unwrap();
    let b = s.add_child(&land, t, Some(lead)).unwrap();
    let kid = s.add_child(&land, t, Some(a)).unwrap();
    let grand = s.add_child(&land, t, Some(kid)).unwrap();
    // An agent deeper down lives in the cluster it is under.
    assert!(cluster(&land, &s, a).is_some());
    assert_eq!(cluster(&land, &s, kid), cluster(&land, &s, a));
    assert_eq!(cluster(&land, &s, grand), cluster(&land, &s, a));
    assert_eq!(s.reparent(&land, kid, b), Outcome::Changed);
    // It and the agent under it live in the cluster b moved to, and
    // the road to a is gone and one to b laid.
    assert!(matches!(placing(&land, &s, b), Placing::Cluster(_, 0)));
    for agent in [kid, grand] {
        assert_eq!(cluster(&land, &s, agent), cluster(&land, &s, b));
    }
    assert!(s.road(Pair::new(kid, a)).is_none());
    assert!(s.road(Pair::new(kid, b)).is_some());
    assert_eq!(s.agent(grand).unwrap().parent, Some(kid));
    // No two houses share a plot.
    let mut plots =
        s.agents_of(t).map(|a| a.plot).collect::<Vec<_>>();
    plots.sort();
    plots.dedup();
    assert_eq!(plots.len(), s.agents_of(t).count());
    // Not under itself, not the lead, not again.
    assert_eq!(s.reparent(&land, b, grand), Outcome::Unchanged);
    assert_eq!(s.reparent(&land, lead, a), Outcome::Unchanged);
    assert_eq!(s.reparent(&land, kid, b), Outcome::Unchanged);
}

#[test]
fn what_answered_to_an_agent_that_is_removed_answers_to_its_parent() {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    let sub = s.add_child(&land, t, Some(lead)).unwrap();
    let kid = s.add_child(&land, t, Some(sub)).unwrap();
    assert_eq!(s.remove_agent(&land, sub), Outcome::Changed);
    assert_eq!(s.agent(kid).unwrap().parent, Some(lead));
    assert!(s.road(Pair::new(kid, lead)).is_some());
    assert!(s.roads.iter().all(|r| !r.pair.has_end(sub)));
    // It moves out of the cluster it was in, to the ring.
    assert!(matches!(placing(&land, &s, kid), Placing::Ring(_)));
}

#[test]
fn a_new_lead_answers_to_no_one_and_the_old_to_it() {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let old = s.town(t).unwrap().lead;
    let new = s.add_child(&land, t, Some(old)).unwrap();
    assert_eq!(s.seat(new), Outcome::Changed);
    assert_eq!(s.agent(new).unwrap().parent, None);
    assert_eq!(s.agent(old).unwrap().parent, Some(new));
    assert_eq!(s.agent(new).unwrap().plot, HALL_PLOT);
    assert!(s.road(Pair::new(old, new)).is_some());
    // One from deeper down leaves the road to its parent behind.
    let mid = s.add_child(&land, t, Some(new)).unwrap();
    let deep = s.add_child(&land, t, Some(mid)).unwrap();
    assert_eq!(s.seat(deep), Outcome::Changed);
    assert!(s.road(Pair::new(deep, mid)).is_none());
    assert!(s.roads.iter().all(|r| s.is_tree_road(r.pair)));
}

#[test]
fn a_merge_keeps_the_tree_whole() {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    // A parent merged into an agent under it: that agent takes its
    // place under the lead, and its road.
    let sub = s.add_child(&land, t, Some(lead)).unwrap();
    let kid = s.add_child(&land, t, Some(sub)).unwrap();
    let other = s.add_child(&land, t, Some(sub)).unwrap();
    assert_eq!(s.merge(&land, kid, sub), Outcome::Changed);
    assert_eq!(s.agent(kid).unwrap().parent, Some(lead));
    assert_eq!(s.agent(other).unwrap().parent, Some(kid));
    assert!(s.road(Pair::new(kid, lead)).is_some());
    // A parent merged into an agent on the ring: that agent moves to
    // the middle it leaves, so those under it stay about it.
    let sub = s.add_child(&land, t, Some(lead)).unwrap();
    let under = s.add_child(&land, t, Some(sub)).unwrap();
    let leaf = s.add_child(&land, t, Some(lead)).unwrap();
    assert!(matches!(placing(&land, &s, leaf), Placing::Ring(_)));
    let middle = s.agent(sub).unwrap().plot;
    assert_eq!(s.merge(&land, leaf, sub), Outcome::Changed);
    assert_eq!(s.agent(leaf).unwrap().plot, middle);
    assert_eq!(cluster(&land, &s, under), cluster(&land, &s, leaf));
    assert!(s.roads.iter().all(|r| s.is_tree_road(r.pair)));
    // A parent merged into one further down: that one takes its
    // place, and what stood between answers to it.
    let a = s.add_child(&land, t, Some(lead)).unwrap();
    let c = s.add_child(&land, t, Some(a)).unwrap();
    let g = s.add_child(&land, t, Some(c)).unwrap();
    assert_eq!(s.merge(&land, g, a), Outcome::Changed);
    assert_eq!(s.agent(g).unwrap().parent, Some(lead));
    assert_eq!(s.agent(c).unwrap().parent, Some(g));
    assert!(s.road(Pair::new(g, lead)).is_some());
    assert!(s.roads.iter().all(|r| s.is_tree_road(r.pair)));
}

/// True when the segments `a`-`b` and `c`-`d` cross.
fn cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    // Segments that run along each other, as roads to one door do,
    // are not crossing.
    let clear = |x: f32| x.abs() > 0.02;
    let (c1, c2) = (side(a, b, c), side(a, b, d));
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    [c1, c2, d1, d2].into_iter().all(clear)
        && c1 * c2 < 0.0
        && d1 * d2 < 0.0
}

#[test]
fn the_roads_of_a_busy_hamlet_do_not_cross() {
    let mut land = land();
    let mut s = Society::default();
    let t = s.found_town(&mut land);
    let lead = s.town(t).unwrap().lead;
    let subs = (0..5)
        .map(|_| s.add_child(&land, t, Some(lead)).unwrap())
        .collect::<Vec<_>>();
    for (i, &sub) in subs.iter().enumerate() {
        for k in 0..(2 + i % 3) {
            // The first agent of the first cluster has one of its
            // own.
            if let Some(kid) = s.add_child(&land, t, Some(sub))
                && i + k == 0
            {
                s.add_child(&land, t, Some(kid));
            }
        }
    }
    // And three of the lead's that lead none, on the ring.
    for _ in 0..3 {
        s.add_child(&land, t, Some(lead)).unwrap();
    }
    assert!(s.agents_of(t).count() > 20);
    let site = s.town(t).unwrap().site;
    let lines = s
        .roads
        .iter()
        .map(|r| {
            let end = |id: AgentId| End {
                site,
                plot: s.agent(id).unwrap().plot,
            };
            let route =
                Route::between(&land, end(r.pair.0), end(r.pair.1));
            let line = route
                .line
                .pts
                .iter()
                .map(|v| Vec2::new(v.x, v.z))
                .collect::<Vec<_>>();
            (r.pair, line)
        })
        .collect::<Vec<_>>();
    let mut crossings = Vec::new();
    for (i, (pa, la)) in lines.iter().enumerate() {
        for (pb, lb) in &lines[i + 1..] {
            // Roads of one agent meet at its door.
            if pa.has_end(pb.0) || pa.has_end(pb.1) {
                continue;
            }
            let crossed = la.windows(2).any(|a| {
                lb.windows(2).any(|b| cross(a[0], a[1], b[0], b[1]))
            });
            if crossed {
                crossings.push((*pa, *pb));
            }
        }
    }
    assert!(crossings.is_empty(), "roads cross: {crossings:?}");
}
