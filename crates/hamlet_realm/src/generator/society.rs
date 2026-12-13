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
use super::layout::{HALL_PLOT, first_plot, plot, street_of};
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
    /// The agent it answers to, whose street it lives on. None for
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
        (0..land.set.town.plots)
            .find(|&k| self.is_free(land, town, k))
    }

    /// The plot for a new house of an agent that answers to
    /// `parent`: at the end of its parent's street, or, for a child
    /// of the lead, the first street of its own. When that street
    /// is full, or there is none left, the street with the fewest
    /// houses that has room.
    fn plot_for(
        &self,
        land: &Land,
        town: &Town,
        parent: Option<AgentId>,
    ) -> Option<u32> {
        let set = &land.set.town;
        let street_free = |street: u32| {
            (0..set.street_slots)
                .map(|slot| first_plot(set, street) + slot)
                .find(|&k| self.is_free(land, town, k))
        };
        let houses = |street: u32| {
            self.agents_of(town.id)
                .filter(|a| {
                    street_of(set, a.plot)
                        .is_some_and(|(of, _)| of == street)
                })
                .count()
        };
        let parent = parent
            .and_then(|id| self.agent(id))
            .filter(|a| a.town == town.id && !a.archived);
        // Along its parent's street, when the parent has one.
        if let Some((street, _)) =
            parent.and_then(|a| street_of(set, a.plot))
            && let Some(k) = street_free(street)
        {
            return Some(k);
        }
        // A street of its own, while one is bare.
        if parent.is_none_or(|a| a.plot == HALL_PLOT)
            && let Some(k) = (0..set.streets)
                .filter(|&street| houses(street) == 0)
                .find_map(street_free)
        {
            return Some(k);
        }
        // Else the quietest street that has room.
        (0..set.streets)
            .filter(|&street| street_free(street).is_some())
            .min_by_key(|&street| houses(street))
            .and_then(street_free)
            .or_else(|| self.free_plot(land, town))
    }

    /// Clears what is left of the houses that stood on a plot.
    fn clear(&mut self, town: TownId, plot: u32) {
        for a in &mut self.agents {
            if a.archived && a.town == town && a.plot == plot {
                a.cleared = true;
            }
        }
    }

    /// True when a town has a plot left for one more agent.
    pub(crate) fn has_room(&self, land: &Land, town: TownId) -> bool {
        self.town(town)
            .is_some_and(|town| self.free_plot(land, town).is_some())
    }

    /// Adds an agent that answers to its lead, with a house and a
    /// road to it. None when the town has no plot left.
    pub fn add_agent(
        &mut self,
        land: &Land,
        town: TownId,
    ) -> Option<AgentId> {
        self.add_child(land, town, None)
    }

    /// Adds an agent that answers to `parent`, or to the lead when
    /// there is none in the town, with a house at the end of its
    /// parent's street and a road to its parent. None when the town
    /// has no plot left.
    pub fn add_child(
        &mut self,
        land: &Land,
        town: TownId,
        parent: Option<AgentId>,
    ) -> Option<AgentId> {
        let t = self.town(town)?.clone();
        let parent = self.parent_in(&t, parent);
        let plot = self.plot_for(land, &t, Some(parent))?;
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
    /// move to the end of their new street, and its road goes to
    /// its new parent. Unchanged when it is a lead, answers to
    /// `parent` already, or `parent` is under it.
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
        if let Some(old) = me.parent {
            self.roads.retain(|r| r.pair != Pair::new(agent, old));
        }
        if let Some(a) = self.agent_mut(agent) {
            a.parent = Some(new);
        }
        self.add_road(agent, new);
        // They leave their houses, and are housed again in order:
        // the agent first, so that those under it follow its street.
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
            let plot =
                self.plot_for(land, &town, parent).unwrap_or(old);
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

    /// Takes a town out of the world with everyone in it, its hall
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
    /// A lead cannot be removed.
    pub fn remove_agent(&mut self, id: AgentId) -> Outcome {
        if self.towns.iter().any(|t| t.lead == id) {
            return Outcome::Unchanged;
        }
        let Some(agent) = self.agent_mut(id) else {
            return Outcome::Unchanged;
        };
        agent.archived = true;
        let up = agent.parent;
        self.roads.retain(|r| !r.pair.has_end(id));
        // Those that answered to it answer to what it did.
        let kids = self
            .agents
            .iter()
            .filter(|a| a.parent == Some(id) && !a.archived)
            .map(|a| a.id)
            .collect::<Vec<_>>();
        for kid in kids {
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
        let taken =
            self.agents_of(town.id).any(|a| a.plot == agent.plot);
        let plot = if taken || agent.cleared {
            match self.plot_for(land, &town, agent.parent) {
                Some(plot) => plot,
                None => return Outcome::Unchanged,
            }
        } else {
            agent.plot
        };
        self.clear(town.id, plot);
        let parent = (town.lead != id)
            .then(|| self.parent_in(&town, agent.parent));
        if let Some(agent) = self.agent_mut(id) {
            agent.archived = false;
            agent.cleared = false;
            agent.into = None;
            agent.plot = plot;
            agent.parent = parent;
        }
        if let Some(parent) = parent {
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
    /// of both, and `gone`'s house is archived.
    pub fn merge(&mut self, kept: AgentId, gone: AgentId) -> Outcome {
        let is_lead = |id| self.towns.iter().any(|t| t.lead == id);
        if kept == gone || is_lead(gone) {
            return Outcome::Unchanged;
        }
        let kids = self
            .agents
            .iter()
            .filter(|a| a.parent == Some(gone) && !a.archived)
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
        for kid in kids {
            if let Some(a) = self.agent_mut(kid) {
                a.parent = Some(kept);
            }
        }
        if self.remove_agent(gone) == Outcome::Unchanged {
            return Outcome::Unchanged;
        }
        for (pair, level) in moved {
            match self.roads.iter_mut().find(|r| r.pair == pair) {
                Some(r) => r.level = r.level.max(level),
                None => self.roads.push(Road { pair, level }),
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
