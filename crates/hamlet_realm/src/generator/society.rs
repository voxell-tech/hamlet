//! The society the world is drawn from: towns, agents and the roads
//! between them.

mod places;
#[cfg(test)]
mod tests;

use std::hash::{DefaultHasher, Hash, Hasher};

use bevy::prelude::*;

pub use self::places::{Claim, Ground};
use super::house::{HouseSettings, Remains};
use super::land::Land;
use super::layout::{Placing, plot};
use crate::keeper::KeeperState;
use crate::keeper::work::Work;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub struct AgentId(pub u32);

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub struct TownId(pub u32);

/// The use of a road.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub enum RoadLevel {
    /// Unused and growing over.
    Overgrown,
    Dirt,
    Paved,
    Rail,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Town {
    pub id: TownId,
    /// The site it was founded on. Never changes: a town that is
    /// moved takes its site along.
    pub site: usize,
    pub lead: AgentId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: AgentId,
    pub town: TownId,
    /// The plot its house stands on. Changes only when it moves
    /// town, trades houses with the lead on becoming one, or is
    /// given a new parent.
    pub plot: u32,
    /// The agent it answers to, in whose cluster it lives. None for
    /// a lead.
    pub parent: Option<AgentId>,
    pub state: KeeperState,
    /// Its task while it works.
    pub work: Work,
    /// Removed or merged away. Its plot is free for a newcomer.
    pub archived: bool,
    /// A newcomer has built on its plot since it left, so nothing
    /// of its house remains.
    pub cleared: bool,
    /// The agent it was merged into, while it is archived.
    pub into: Option<AgentId>,
    /// Houses merged into this one.
    pub wings: u8,
}

impl Agent {
    /// The remains of its house once it has gone out. None while it
    /// lives.
    pub fn remains(&self, set: &HouseSettings) -> Option<Remains> {
        if !self.archived {
            return None;
        }
        if self.cleared {
            return Some(Remains::Bare);
        }
        Some(match self.into {
            Some(_) => set.merged,
            None => set.removed,
        })
    }
}

/// The two agents a road joins, lower id first.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub struct Pair(pub AgentId, pub AgentId);

impl Pair {
    pub fn new(a: AgentId, b: AgentId) -> Self {
        if a <= b { Self(a, b) } else { Self(b, a) }
    }

    pub fn has_end(&self, id: AgentId) -> bool {
        self.0 == id || self.1 == id
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Road {
    pub pair: Pair,
    pub level: RoadLevel,
}

/// Everything the world shows.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Society {
    pub towns: Vec<Town>,
    pub agents: Vec<Agent>,
    pub roads: Vec<Road>,
    /// Ground no town may stand on.
    pub claims: Vec<Claim>,
    next_agent: u32,
    next_town: u32,
}

/// Whether agents answer to an agent, which decides where one of the
/// lead's lives: on the ring, or at a cluster's middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeRole {
    Parent,
    Leaf,
}

/// The outcome of a change asked of the [`Society`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Changed,
    /// Nothing was changed: what was asked does not hold.
    Unchanged,
}

impl Society {
    /// A number for everything that decides what is built: all but
    /// what each agent is doing.
    pub(super) fn shape(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.towns.hash(&mut hasher);
        self.roads.hash(&mut hasher);
        self.agents.len().hash(&mut hasher);
        for a in &self.agents {
            (a.id, a.town, a.plot, a.parent).hash(&mut hasher);
            (a.archived, a.cleared, a.into, a.wings)
                .hash(&mut hasher);
        }
        hasher.finish()
    }

    pub fn town(&self, id: TownId) -> Option<&Town> {
        self.towns.iter().find(|t| t.id == id)
    }

    /// The index of the agent `id` in `agents`, which are kept in the
    /// order they were given their ids.
    fn index(&self, id: AgentId) -> Option<usize> {
        self.agents.binary_search_by_key(&id, |a| a.id).ok()
    }

    pub fn agent(&self, id: AgentId) -> Option<&Agent> {
        self.index(id).map(|at| &self.agents[at])
    }

    fn agent_mut(&mut self, id: AgentId) -> Option<&mut Agent> {
        self.index(id).map(|at| &mut self.agents[at])
    }

    /// The living agents of a town.
    pub fn agents_of(
        &self,
        town: TownId,
    ) -> impl Iterator<Item = &Agent> {
        self.agents
            .iter()
            .filter(move |a| a.town == town && !a.archived)
    }

    /// True when `pair` is a parent and its child: the roads of a
    /// town are its tree.
    pub fn is_tree_road(&self, pair: Pair) -> bool {
        let answers = |child: AgentId, parent: AgentId| {
            self.agent(child)
                .is_some_and(|a| a.parent == Some(parent))
        };
        answers(pair.0, pair.1) || answers(pair.1, pair.0)
    }

    pub fn road(&self, pair: Pair) -> Option<&Road> {
        self.roads.iter().find(|r| r.pair == pair)
    }

    /// The doors from `from` to `to` along the roads, both
    /// included, by the fewest roads: up a tree to the common
    /// ancestor and down, and through the leads between towns.
    /// None when the roads do not join them.
    pub fn way(
        &self,
        from: AgentId,
        to: AgentId,
    ) -> Option<Vec<AgentId>> {
        let live = |id| self.agent(id).is_some_and(|a| !a.archived);
        if !live(from) || !live(to) {
            return None;
        }
        let mut came =
            std::collections::BTreeMap::from([(from, from)]);
        let mut next = std::collections::VecDeque::from([from]);
        while let Some(at) = next.pop_front() {
            if at == to {
                break;
            }
            for road in &self.roads {
                let other = match road.pair {
                    Pair(a, b) if a == at => b,
                    Pair(a, b) if b == at => a,
                    _ => continue,
                };
                if live(other) && !came.contains_key(&other) {
                    came.insert(other, at);
                    next.push_back(other);
                }
            }
        }
        if !came.contains_key(&to) {
            return None;
        }
        let mut way = vec![to];
        let mut at = to;
        while at != from {
            at = came[&at];
            way.push(at);
        }
        way.reverse();
        Some(way)
    }

    fn spawn_agent(
        &mut self,
        town: TownId,
        plot: u32,
        parent: Option<AgentId>,
    ) -> AgentId {
        let id = AgentId(self.next_agent);
        self.next_agent += 1;
        self.agents.push(Agent {
            id,
            town,
            plot,
            parent,
            state: KeeperState::Rest,
            work: Work::default(),
            archived: false,
            cleared: false,
            into: None,
            wings: 0,
        });
        id
    }

    /// Whether plot `k` of `town` is fit to build on and holds no
    /// house. What is left of a house that is gone holds none.
    fn is_free(&self, land: &Land, town: &Town, k: u32) -> bool {
        plot(land, town.site, k).usable
            && !self.agents_of(town.id).any(|a| a.plot == k)
    }

    /// The lowest plot of a town that is fit to build on and holds
    /// no house.
    fn free_plot(&self, land: &Land, town: &Town) -> Option<u32> {
        (0..self.bound(land, town))
            .find(|&k| self.is_free(land, town, k))
    }

    /// The plots worth looking at for a new house: past those built
    /// on, two more rounds of every cluster's rows, so every cluster
    /// has room in them.
    fn bound(&self, land: &Land, town: &Town) -> u32 {
        let set = &land.set.town;
        // A house being moved has no plot meanwhile (`reparent`).
        let built = self
            .agents
            .iter()
            .filter(|a| a.town == town.id && !a.cleared)
            .filter(|a| a.plot != u32::MAX)
            .map(|a| a.plot + 1)
            .max()
            .unwrap_or(0);
        built.max(set.first_plots())
            + 2 * set.all_clusters() * set.cluster_slots
    }

    /// The radius a town builds within: out past its farthest house,
    /// ruins included.
    pub fn radius(&self, land: &Land, town: &Town) -> f32 {
        let set = &land.set.town;
        let far = self
            .agents
            .iter()
            .filter(|a| a.town == town.id && !a.cleared)
            .map(|a| set.reach_of(a.plot))
            .fold(0.0, f32::max);
        set.radius_for(far)
    }

    /// Whether a living agent answers to `agent`.
    pub(crate) fn is_parent(&self, agent: AgentId) -> bool {
        self.agents
            .iter()
            .any(|a| !a.archived && a.parent == Some(agent))
    }

    /// Its place in the tree, for `plot_for`.
    fn role(&self, agent: AgentId) -> TreeRole {
        if self.is_parent(agent) {
            TreeRole::Parent
        } else {
            TreeRole::Leaf
        }
    }

    /// The lowest free middle of a cluster of `town`: of the first
    /// clusters, then of the outer ones.
    fn free_middle(&self, land: &Land, town: &Town) -> Option<u32> {
        let set = &land.set.town;
        (0..set.all_clusters())
            .map(|c| set.cluster_plot(c, 0))
            .find(|&k| self.is_free(land, town, k))
    }

    /// The plot for a new house of an agent that answers to
    /// `parent`. An agent of the lead lives on the ring round the
    /// common, or, as a parent, at the middle of a cluster of its
    /// own. An agent under another lives in its parent's cluster, as
    /// near its parent as there is room; a cluster grows rows behind
    /// its middle without end. Where those are wet, the free house
    /// nearest its parent that is no cluster's middle; the middles
    /// are kept for the lead's agents.
    fn plot_for(
        &self,
        land: &Land,
        town: &Town,
        parent: Option<AgentId>,
        role: TreeRole,
    ) -> Option<u32> {
        let set = &land.set.town;
        let free = |k: &u32| self.is_free(land, town, *k);
        let ring = || (1..=set.ring).find(free);
        let parent = parent
            .and_then(|id| self.agent(id))
            .filter(|a| a.town == town.id && !a.archived);
        // The free plot of `plots` nearest the parent's house.
        let nearest = |plots: &mut dyn Iterator<Item = u32>| {
            let at = plot(land, town.site, parent?.plot).at;
            let d = |k: u32| plot(land, town.site, k).at.distance(at);
            plots.filter(free).min_by(|a, b| d(*a).total_cmp(&d(*b)))
        };
        let not_middle = |k: &u32| !Placing::of(set, *k).is_middle();
        let bound = self.bound(land, town);
        match parent {
            None => ring().or_else(|| self.free_plot(land, town)),
            Some(p) if p.id == town.lead => {
                let first = match role {
                    TreeRole::Parent => {
                        self.free_middle(land, town).or_else(ring)
                    }
                    TreeRole::Leaf => ring()
                        .or_else(|| self.free_middle(land, town)),
                };
                first.or_else(|| self.free_plot(land, town))
            }
            Some(p) => {
                let houses = |c| {
                    (1..)
                        .map(move |slot| set.cluster_plot(c, slot))
                        .take_while(move |&k| k < bound)
                };
                let own = match Placing::of(set, p.plot) {
                    // About its middle, the nearest the way in first.
                    Placing::Cluster(c, 0) => houses(c).find(free),
                    Placing::Cluster(c, _) => nearest(&mut houses(c)),
                    _ => None,
                };
                own.or_else(|| {
                    nearest(&mut (1..bound).filter(not_middle))
                })
            }
        }
    }

    /// Whether `agent` is a living agent of the lead that lives on
    /// the ring.
    fn is_on_ring(
        &self,
        land: &Land,
        town: &Town,
        agent: AgentId,
    ) -> bool {
        self.agent(agent).is_some_and(|a| {
            !a.archived
                && a.parent == Some(town.lead)
                && matches!(
                    Placing::of(&land.set.town, a.plot),
                    Placing::Ring(_)
                )
        })
    }

    /// Moves `agent` to plot `k`, clearing what was left there.
    fn rehouse(&mut self, town: TownId, agent: AgentId, k: u32) {
        self.clear(town, k);
        if let Some(a) = self.agent_mut(agent) {
            a.plot = k;
        }
    }

    /// Moves an agent of the lead that lives on the ring to the
    /// middle of a cluster of its own, as agents come to answer to
    /// it. Unchanged when it lives elsewhere or no middle is free.
    fn promote(&mut self, land: &Land, town: &Town, agent: AgentId) {
        if !self.is_on_ring(land, town, agent) {
            return;
        }
        if let Some(k) = self.free_middle(land, town) {
            self.rehouse(town.id, agent, k);
        }
    }

    /// Clears what is left of the houses that stood on a plot.
    fn clear(&mut self, town: TownId, plot: u32) {
        for a in &mut self.agents {
            if a.archived && a.town == town && a.plot == plot {
                a.cleared = true;
            }
        }
    }

    /// Adds an agent that answers to its lead, with a house and a
    /// road to it. None when every plot looked at is wet.
    pub fn add_agent(
        &mut self,
        land: &Land,
        town: TownId,
    ) -> Option<AgentId> {
        self.add_child(land, town, None)
    }

    /// Adds an agent that answers to `parent`, or to the lead when
    /// there is none in the town, with a house in its parent's
    /// cluster and a road to its parent. A parent on the ring moves
    /// to a cluster of its own first. None when every plot looked at
    /// is wet.
    pub fn add_child(
        &mut self,
        land: &Land,
        town: TownId,
        parent: Option<AgentId>,
    ) -> Option<AgentId> {
        let t = self.town(town)?.clone();
        let parent = self.parent_in(&t, parent);
        self.promote(land, &t, parent);
        let plot =
            self.plot_for(land, &t, Some(parent), TreeRole::Leaf)?;
        self.clear(town, plot);
        let id = self.spawn_agent(town, plot, Some(parent));
        self.add_road(id, parent);
        Some(id)
    }

    /// `parent` if it is a living agent of `town`, else its lead.
    fn parent_in(
        &self,
        town: &Town,
        parent: Option<AgentId>,
    ) -> AgentId {
        parent
            .filter(|id| {
                self.agent(*id)
                    .is_some_and(|a| a.town == town.id && !a.archived)
            })
            .unwrap_or(town.lead)
    }

    /// The living agents that answer to `agent`, as it does itself
    /// or through others, in the order they were given ids.
    pub fn subtree(&self, agent: AgentId) -> Vec<AgentId> {
        let mut found = vec![agent];
        let mut at = 0;
        while at < found.len() {
            let of = found[at];
            let kids = self
                .agents
                .iter()
                .filter(|a| !a.archived && a.parent == Some(of))
                .map(|a| a.id)
                .filter(|id| !found.contains(id))
                .collect::<Vec<_>>();
            found.extend(kids);
            at += 1;
        }
        found
    }

    /// Makes `agent` answer to `parent`: it and the agents under it
    /// move to the new parent's cluster, or to a cluster of their
    /// own under the lead, and its road goes to its new parent.
    /// Unchanged when it is a lead, answers to `parent` already,
    /// `parent` is under it, or one of them has no house to go to
    /// and its own has been taken.
    pub fn reparent(
        &mut self,
        land: &Land,
        agent: AgentId,
        parent: AgentId,
    ) -> Outcome {
        let Some(me) = self.agent(agent).cloned() else {
            return Outcome::Unchanged;
        };
        let Some(town) = self.town(me.town).cloned() else {
            return Outcome::Unchanged;
        };
        let new = self.parent_in(&town, Some(parent));
        let under = self.subtree(agent);
        if town.lead == agent
            || me.archived
            || me.parent == Some(new)
            || under.contains(&new)
        {
            return Outcome::Unchanged;
        }
        let before = self.clone();
        if let Some(old) = me.parent {
            self.roads.retain(|r| r.pair != Pair::new(agent, old));
        }
        if let Some(a) = self.agent_mut(agent) {
            a.parent = Some(new);
        }
        self.add_road(agent, new);
        // They leave their houses, and are housed again in order:
        // the agent first, so that those under it follow it.
        let was = under
            .iter()
            .filter_map(|id| Some((*id, self.agent(*id)?.plot)))
            .collect::<Vec<_>>();
        for (id, _) in &was {
            if let Some(a) = self.agent_mut(*id) {
                a.plot = u32::MAX;
            }
        }
        for (id, old) in was {
            let parent = self.agent(id).and_then(|a| a.parent);
            if let Some(parent) = parent {
                self.promote(land, &town, parent);
            }
            let role = self.role(id);
            let kept = || {
                let taken =
                    self.agents_of(town.id).any(|a| a.plot == old);
                (!taken).then_some(old)
            };
            let Some(plot) = self
                .plot_for(land, &town, parent, role)
                .or_else(kept)
            else {
                *self = before;
                return Outcome::Unchanged;
            };
            if let Some(a) = self.agent_mut(id) {
                a.plot = plot;
            }
            self.clear(town.id, plot);
        }
        Outcome::Changed
    }

    /// Lays a dirt road, unless the two already have one.
    pub fn add_road(&mut self, a: AgentId, b: AgentId) -> Outcome {
        let pair = Pair::new(a, b);
        let live = |id| self.agent(id).is_some_and(|a| !a.archived);
        if a == b || !live(a) || !live(b) || self.road(pair).is_some()
        {
            return Outcome::Unchanged;
        }
        self.roads.push(Road {
            pair,
            level: RoadLevel::Dirt,
        });
        Outcome::Changed
    }

    pub fn set_level(&mut self, pair: Pair, level: RoadLevel) {
        if let Some(r) =
            self.roads.iter_mut().find(|r| r.pair == pair)
        {
            r.level = level;
        }
    }

    pub fn set_state(&mut self, id: AgentId, state: KeeperState) {
        if let Some(a) = self.agent_mut(id) {
            a.state = state;
        }
    }

    pub fn set_work(&mut self, id: AgentId, work: Work) {
        if let Some(a) = self.agent_mut(id) {
            a.work = work;
        }
    }

    /// Removes a town from the world with everyone in it, its hall
    /// and the roads to it. Its site is free to be founded on again.
    pub(crate) fn remove_town(&mut self, id: TownId) -> Outcome {
        if self.town(id).is_none() {
            return Outcome::Unchanged;
        }
        let gone = self
            .agents
            .iter()
            .filter(|a| a.town == id)
            .map(|a| a.id)
            .collect::<Vec<_>>();
        self.roads.retain(|r| {
            !gone.iter().any(|agent| r.pair.has_end(*agent))
        });
        self.agents.retain(|a| a.town != id);
        self.towns.retain(|t| t.id != id);
        Outcome::Changed
    }

    /// Makes `agent` its town's lead: it and the lead before it
    /// trade houses, so the lead lives in the hall. Unchanged when
    /// it is the lead already or lives in another town.
    pub fn seat(&mut self, agent: AgentId) -> Outcome {
        let Some(new) = self.agent(agent).cloned() else {
            return Outcome::Unchanged;
        };
        let Some(old) = self
            .town(new.town)
            .map(|town| town.lead)
            .filter(|old| *old != agent)
            .and_then(|old| self.agent(old).cloned())
        else {
            return Outcome::Unchanged;
        };
        // The new lead answers to no one and the old answers to it.
        // A road to the parent it had below the old lead goes: that
        // parent still answers to the old lead.
        if let Some(up) = new.parent.filter(|up| *up != old.id) {
            self.roads.retain(|r| r.pair != Pair::new(agent, up));
        }
        if let Some(was) = self.agent_mut(old.id) {
            was.plot = new.plot;
            was.parent = Some(agent);
        }
        if let Some(now) = self.agent_mut(agent) {
            now.plot = old.plot;
            now.parent = None;
        }
        self.add_road(old.id, agent);
        if let Some(town) =
            self.towns.iter_mut().find(|town| town.id == new.town)
        {
            town.lead = agent;
        }
        Outcome::Changed
    }

    /// Archives an agent: its house becomes a ruin and its roads go.
    /// Those that answered to it answer to its parent, and move as
    /// `reparent` moves them. A lead cannot be removed.
    pub fn remove_agent(
        &mut self,
        land: &Land,
        id: AgentId,
    ) -> Outcome {
        if self.towns.iter().any(|t| t.lead == id) {
            return Outcome::Unchanged;
        }
        let Some(agent) = self.agent_mut(id) else {
            return Outcome::Unchanged;
        };
        agent.archived = true;
        let up = agent.parent;
        self.roads.retain(|r| !r.pair.has_end(id));
        let kids = self
            .agents
            .iter()
            .filter(|a| a.parent == Some(id) && !a.archived)
            .map(|a| a.id)
            .collect::<Vec<_>>();
        for kid in kids {
            let moved = up.is_some_and(|up| {
                self.reparent(land, kid, up) == Outcome::Changed
            });
            if moved {
                continue;
            }
            // No house to go to: it stays where it is.
            if let Some(a) = self.agent_mut(kid) {
                a.parent = up;
            }
            if let Some(up) = up {
                self.add_road(kid, up);
            }
        }
        Outcome::Changed
    }

    /// Brings an archived agent back, with a road to its parent, or
    /// to its lead when that has gone too.
    /// Its house stands where it stood, or on another plot if a
    /// newcomer has built there since. Unchanged when its town has no
    /// plot left for it.
    pub fn restore(&mut self, land: &Land, id: AgentId) -> Outcome {
        let Some(agent) = self.agent(id).cloned() else {
            return Outcome::Unchanged;
        };
        let Some(town) = self.town(agent.town).cloned() else {
            return Outcome::Unchanged;
        };
        // Its parent, or the lead when that has gone too, both for
        // its plot and for its road.
        let parent = (town.lead != id)
            .then(|| self.parent_in(&town, agent.parent));
        let taken =
            self.agents_of(town.id).any(|a| a.plot == agent.plot);
        let plot = if taken || agent.cleared {
            if let Some(parent) = parent {
                self.promote(land, &town, parent);
            }
            let role = self.role(id);
            // Anywhere at all before not at all.
            let plot = self
                .plot_for(land, &town, parent, role)
                .or_else(|| self.free_plot(land, &town));
            match plot {
                Some(plot) => plot,
                None => return Outcome::Unchanged,
            }
        } else {
            agent.plot
        };
        self.clear(town.id, plot);
        if let Some(agent) = self.agent_mut(id) {
            agent.archived = false;
            agent.cleared = false;
            agent.into = None;
            agent.plot = plot;
            agent.parent = parent;
        }
        if let Some(parent) = parent {
            self.promote(land, &town, parent);
            self.add_road(id, parent);
        }
        Outcome::Changed
    }

    /// Undoes a merge: `gone` comes back and `kept` loses the wing.
    /// The roads stay as they are.
    pub fn split(
        &mut self,
        land: &Land,
        kept: AgentId,
        gone: AgentId,
    ) -> Outcome {
        if self.restore(land, gone) == Outcome::Unchanged {
            return Outcome::Unchanged;
        }
        if let Some(a) = self.agent_mut(kept) {
            a.wings = a.wings.saturating_sub(1);
        }
        Outcome::Changed
    }

    /// Merges `gone` into `kept`: `kept` gains a wing and the roads
    /// of both, and `gone`'s house is archived. The agents that
    /// answered to `gone` answer to `kept`; a `kept` anywhere under
    /// `gone` takes its place under `gone`'s parent. A `kept` on the
    /// ring that comes to have agents under it moves to `gone`'s
    /// cluster middle, or another free one.
    pub fn merge(
        &mut self,
        land: &Land,
        kept: AgentId,
        gone: AgentId,
    ) -> Outcome {
        let is_lead = |id| self.towns.iter().any(|t| t.lead == id);
        if kept == gone || is_lead(gone) {
            return Outcome::Unchanged;
        }
        let Some(was) = self.agent(gone).cloned() else {
            return Outcome::Unchanged;
        };
        let up = was.parent;
        let kept_under = self.subtree(gone).contains(&kept);
        let kids = self
            .agents
            .iter()
            .filter(|a| {
                a.parent == Some(gone) && !a.archived && a.id != kept
            })
            .map(|a| a.id)
            .collect::<Vec<_>>();
        let town_of = |id: AgentId| self.agent(id).map(|a| a.town);
        let moved = self
            .roads
            .iter()
            .filter(|r| r.pair.has_end(gone) && !r.pair.has_end(kept))
            // Inside a town only the tree has roads: those of the
            // agents that answered to `gone` go to `kept`.
            .filter(|r| {
                let other = if r.pair.0 == gone {
                    r.pair.1
                } else {
                    r.pair.0
                };
                kids.contains(&other)
                    || town_of(other) != town_of(gone)
                    || (kept_under && Some(other) == up)
            })
            .map(|r| {
                let other = if r.pair.0 == gone {
                    r.pair.1
                } else {
                    r.pair.0
                };
                (Pair::new(kept, other), r.level)
            })
            .collect::<Vec<_>>();
        if kept_under && let Some(a) = self.agent_mut(kept) {
            a.parent = up;
        }
        let gained = !kids.is_empty();
        for kid in kids {
            if let Some(a) = self.agent_mut(kid) {
                a.parent = Some(kept);
            }
        }
        if self.remove_agent(land, gone) == Outcome::Unchanged {
            return Outcome::Unchanged;
        }
        for (pair, level) in moved {
            match self.roads.iter_mut().find(|r| r.pair == pair) {
                Some(r) => r.level = r.level.max(level),
                None => self.roads.push(Road { pair, level }),
            }
        }
        if gained && let Some(town) = self.town(was.town).cloned() {
            let middle =
                Placing::of(&land.set.town, was.plot).is_middle();
            if middle && self.is_on_ring(land, &town, kept) {
                self.rehouse(town.id, kept, was.plot);
            } else {
                self.promote(land, &town, kept);
            }
        }
        if let Some(a) = self.agent_mut(kept) {
            a.wings += 1;
        }
        if let Some(a) = self.agent_mut(gone) {
            a.into = Some(kept);
        }
        Outcome::Changed
    }
}
