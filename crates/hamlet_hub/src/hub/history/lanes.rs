//! The lanes of a history's graph: the column of each commit, and the
//! lines that join it to its children above and its parents below.

use std::collections::{HashMap, HashSet};

use hamlet_core::protocol::client::{
    AgentId, CommitId, History, HistoryCommit,
};

/// Whose line a stretch of the graph is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(in crate::hub) enum Owner {
    Main,
    Agent(AgentId),
    /// A branch whose agent is gone.
    Gone,
}

/// A stroke of one cell, to or from its middle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Piece {
    /// From the top edge down to the middle.
    Up,
    /// From the middle down to the bottom edge.
    Down,
    /// Across the whole cell through its middle.
    Across,
    /// From the left edge to the middle.
    Left,
    /// From the middle to the right edge.
    Right,
    /// From the top edge, turning to the left edge.
    TopLeft,
    /// From the top edge, turning to the right edge.
    TopRight,
    /// From the left edge, turning down to the bottom edge.
    LeftBottom,
    /// From the right edge, turning down to the bottom edge.
    RightBottom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dot {
    Commit,
    Merge,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Cell {
    pub pieces: Vec<(Piece, Owner)>,
    pub dot: Option<(Dot, Owner)>,
}

/// One commit's row of the graph, a cell per column.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct GraphRow {
    pub cells: Vec<Cell>,
}

/// Whose line each commit is on: `main`'s first parents, then each
/// agent's down to where it meets a line already owned.
pub(super) fn owners(history: &History) -> HashMap<CommitId, Owner> {
    let parents = parents(&history.commits);
    let tips =
        history.main.iter().map(|tip| (tip, Owner::Main)).chain(
            history.branches.iter().map(|branch| {
                (&branch.tip, Owner::Agent(branch.agent))
            }),
        );
    let mut owned = HashMap::new();
    for (tip, owner) in tips {
        let mut at = Some(tip);
        while let Some(id) = at {
            if owned.contains_key(id) {
                break;
            }
            owned.insert(id.clone(), owner);
            at = parents.get(id).and_then(|parents| parents.first());
        }
    }
    owned
}

/// The commits of each agent's branch that `main` lacks and its last
/// dream did not take home, but for the merges that took `main` in,
/// which learned nothing of their own.
pub(super) fn ahead(
    history: &History,
) -> HashMap<AgentId, HashSet<CommitId>> {
    let merges = history
        .commits
        .iter()
        .filter(|commit| commit.parents.len() > 1)
        .map(|commit| &commit.id)
        .collect::<HashSet<_>>();
    let parents = parents(&history.commits);
    let on_main = history
        .main
        .as_ref()
        .map(|main| reachable(&parents, main))
        .unwrap_or_default();
    history
        .branches
        .iter()
        .map(|branch| {
            let dreamed = branch
                .dreamed
                .as_ref()
                .map(|dreamed| reachable(&parents, dreamed))
                .unwrap_or_default();
            let mut own = reachable(&parents, &branch.tip);
            own.retain(|id| {
                !on_main.contains(id)
                    && !dreamed.contains(id)
                    && !merges.contains(id)
            });
            (branch.agent, own)
        })
        .collect()
}

fn parents(
    commits: &[HistoryCommit],
) -> HashMap<&CommitId, &[CommitId]> {
    commits
        .iter()
        .map(|commit| (&commit.id, commit.parents.as_slice()))
        .collect()
}

fn reachable(
    parents: &HashMap<&CommitId, &[CommitId]>,
    from: &CommitId,
) -> HashSet<CommitId> {
    let mut seen = HashSet::new();
    let mut next = vec![from.clone()];
    while let Some(id) = next.pop() {
        if let Some(up) = parents.get(&id) {
            next.extend(up.iter().cloned());
        }
        seen.insert(id);
    }
    seen
}

/// The commits `keep` keeps, each joined to the nearest kept commits
/// down its parents' first-parent lines, so their graph stays whole.
pub(super) fn kept(
    commits: &[HistoryCommit],
    keep: impl Fn(&HistoryCommit) -> bool,
) -> Vec<HistoryCommit> {
    let by_id = commits
        .iter()
        .map(|commit| (&commit.id, commit))
        .collect::<HashMap<_, _>>();
    let kept = commits
        .iter()
        .filter(|commit| keep(commit))
        .map(|commit| commit.id.clone())
        .collect::<HashSet<_>>();
    let nearest = |from: &CommitId| {
        let mut at = Some(from);
        while let Some(id) = at {
            if kept.contains(id) {
                return Some(id.clone());
            }
            at = by_id
                .get(id)
                .and_then(|commit| commit.parents.first());
        }
        None
    };
    commits
        .iter()
        .filter(|commit| kept.contains(&commit.id))
        .map(|commit| {
            let mut parents = Vec::<CommitId>::new();
            for parent in commit.parents.iter().filter_map(nearest) {
                if !parents.contains(&parent) {
                    parents.push(parent);
                }
            }
            HistoryCommit {
                parents,
                ..commit.clone()
            }
        })
        .collect()
}

/// The graph of `commits`, each before its parents, as rows of equal
/// width.
pub(super) fn layout(
    commits: &[HistoryCommit],
    owners: &HashMap<CommitId, Owner>,
) -> Vec<GraphRow> {
    let owner = |id: &CommitId| {
        owners.get(id).copied().unwrap_or(Owner::Gone)
    };
    let mut lanes = Vec::<Option<(CommitId, Owner)>>::new();
    let mut rows = Vec::with_capacity(commits.len());
    for commit in commits {
        let mut cells = vec![Cell::default(); lanes.len()];
        let waits_for = |lane: &Option<(CommitId, Owner)>| {
            lane.as_ref().is_some_and(|(id, _)| *id == commit.id)
        };
        let column = lanes
            .iter()
            .position(waits_for)
            .or_else(|| lanes.iter().position(Option::is_none))
            .unwrap_or(lanes.len());
        widen(&mut lanes, &mut cells, column + 1);
        for at in 0..lanes.len() {
            let Some((id, line)) = lanes[at].clone() else {
                continue;
            };
            if at == column || id != commit.id {
                cells[at].pieces.push((Piece::Up, line));
            } else {
                join(&mut cells, column, at, line, Side::Top);
                lanes[at] = None;
            }
        }
        let mine = owner(&commit.id);
        let dot = if commit.parents.len() > 1 {
            Dot::Merge
        } else {
            Dot::Commit
        };
        cells[column].dot = Some((dot, mine));
        lanes[column] = commit
            .parents
            .first()
            .map(|parent| (parent.clone(), mine));
        let mut opened = Vec::new();
        for parent in commit.parents.iter().skip(1) {
            let line = owner(parent);
            let found = lanes.iter().position(|lane| {
                lane.as_ref().is_some_and(|(id, _)| id == parent)
            });
            let to = match found {
                Some(at) => at,
                None => {
                    let at = (column + 1..lanes.len())
                        .find(|at| lanes[*at].is_none())
                        .unwrap_or(lanes.len());
                    widen(&mut lanes, &mut cells, at + 1);
                    lanes[at] = Some((parent.clone(), line));
                    opened.push(at);
                    at
                }
            };
            join(&mut cells, column, to, line, Side::Bottom);
        }
        for (at, lane) in lanes.iter().enumerate() {
            if let Some((_, line)) = lane
                && !opened.contains(&at)
            {
                cells[at].pieces.push((Piece::Down, *line));
            }
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(GraphRow { cells });
    }
    let width = rows.iter().map(|row| row.cells.len()).max();
    for row in &mut rows {
        row.cells.resize(width.unwrap_or_default(), Cell::default());
    }
    rows
}

fn widen(
    lanes: &mut Vec<Option<(CommitId, Owner)>>,
    cells: &mut Vec<Cell>,
    to: usize,
) {
    if lanes.len() < to {
        lanes.resize(to, None);
    }
    if cells.len() < to {
        cells.resize(to, Cell::default());
    }
}

/// Where a line between a commit's column and another lane turns.
#[derive(Clone, Copy)]
enum Side {
    /// It comes down the lane and turns to the commit.
    Top,
    /// It leaves the commit and turns down the lane.
    Bottom,
}

/// The line between `column` and `lane` across the cells of a row.
fn join(
    cells: &mut [Cell],
    column: usize,
    lane: usize,
    line: Owner,
    side: Side,
) {
    let right = lane > column;
    let (low, high) = if right {
        (column, lane)
    } else {
        (lane, column)
    };
    for cell in &mut cells[low + 1..high] {
        cell.pieces.push((Piece::Across, line));
    }
    let half = if right { Piece::Right } else { Piece::Left };
    cells[column].pieces.push((half, line));
    let turn = match (side, right) {
        (Side::Top, true) => Piece::TopLeft,
        (Side::Top, false) => Piece::TopRight,
        (Side::Bottom, true) => Piece::LeftBottom,
        (Side::Bottom, false) => Piece::RightBottom,
    };
    cells[lane].pieces.push((turn, line));
}

#[cfg(test)]
mod tests {
    use hamlet_core::protocol::client::{AgentBranch, CommitBy};

    use super::*;

    fn commit(id: &str, parents: &[&str]) -> HistoryCommit {
        HistoryCommit {
            id: CommitId(id.into()),
            parents: parents
                .iter()
                .map(|p| CommitId((*p).into()))
                .collect(),
            by: CommitBy::Realm,
            at: 0,
            title: String::new(),
            paths: Vec::new(),
        }
    }

    /// An agent's branch off a merge of another branch into `main`.
    #[test]
    fn a_branch_and_a_merge_keep_their_lanes() {
        let history = History {
            commits: vec![
                commit("a2", &["a1"]),
                commit("a1", &["m3"]),
                commit("m3", &["m2", "b1"]),
                commit("b1", &["m1"]),
                commit("m2", &["m1"]),
                commit("m1", &[]),
            ],
            more: false,
            main: Some(CommitId("m3".into())),
            branches: vec![AgentBranch {
                agent: AgentId(7),
                tip: CommitId("a2".into()),
                dreamed: None,
            }],
            versions: Vec::new(),
        };
        let owners = owners(&history);
        assert_eq!(
            owners[&CommitId("a1".into())],
            Owner::Agent(AgentId(7))
        );
        assert!(!owners.contains_key(&CommitId("b1".into())));
        let rows = layout(&history.commits, &owners);
        let columns = rows
            .iter()
            .map(|row| {
                row.cells.iter().position(|cell| cell.dot.is_some())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            columns,
            [Some(0), Some(0), Some(0), Some(1), Some(0), Some(0)]
        );
        // The merge leaves for b1's lane; m1 takes it back in.
        assert!(
            rows[2].cells[1]
                .pieces
                .contains(&(Piece::LeftBottom, Owner::Gone))
        );
        assert!(
            rows[5].cells[1]
                .pieces
                .contains(&(Piece::TopLeft, Owner::Gone))
        );
        assert_eq!(ahead(&history)[&AgentId(7)].len(), 2);
    }
}
