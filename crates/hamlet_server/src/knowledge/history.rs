//! A profile's history as a chief reads it: its latest commits, and
//! what a commit or an agent's branch changed.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use hamlet_git::{BlobId, CommitId, FileChange, MAIN, Repository};
use hamlet_protocol::client as protocol;
use hamlet_store::ids::{Actor, AgentId, ChiefId};

use super::branch;

/// The most commits a history lists.
const MOST_COMMITS: usize = 300;

/// The most bytes a side of a file in a diff carries.
const MOST_BYTES: usize = 256 * 1024;

/// The commits of `main` and of every agent's branch in the
/// repository at `path`, with `chiefs`' names for their authors and
/// the branch commit each agent's last dream took home, `dreamed`.
pub(crate) fn history(
    path: &Path,
    chiefs: &HashMap<ChiefId, String>,
    dreamed: &HashMap<AgentId, String>,
) -> Result<protocol::History> {
    let repo = Repository::open(path)?;
    let main = repo.tip(MAIN)?;
    let branches = repo
        .branches()?
        .into_iter()
        .filter_map(|(name, tip)| {
            let agent = name.strip_prefix("agents/")?.parse().ok()?;
            Some((protocol::AgentId(agent), tip))
        })
        .collect::<Vec<_>>();
    let tips = main
        .into_iter()
        .chain(branches.iter().map(|(_, tip)| *tip))
        .collect::<Vec<_>>();
    let commits = repo.history(&tips, MOST_COMMITS)?;
    let more = commits.len() == MOST_COMMITS;
    let commits = commits
        .into_iter()
        .map(|commit| {
            let paths = repo
                .diff(commit.parents.first().copied(), commit.id)?
                .iter()
                .map(|change| change.path().to_owned())
                .collect();
            Ok(protocol::HistoryCommit {
                id: commit_id(commit.id),
                parents: commit
                    .parents
                    .iter()
                    .copied()
                    .map(commit_id)
                    .collect(),
                by: by(&commit.author, chiefs),
                at: u64::try_from(commit.at).unwrap_or_default(),
                title: commit
                    .message
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                paths,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let versions = repo
        .versions()?
        .into_iter()
        .map(|version| protocol::VersionAt {
            name: version.name,
            commit: commit_id(version.commit),
        })
        .collect();
    Ok(protocol::History {
        commits,
        more,
        main: main.map(commit_id),
        branches: branches
            .into_iter()
            .map(|(agent, tip)| protocol::AgentBranch {
                agent,
                tip: commit_id(tip),
                dreamed: i64::try_from(agent.0)
                    .ok()
                    .and_then(|id| dreamed.get(&AgentId(id)))
                    .map(|commit| protocol::CommitId(commit.clone())),
            })
            .collect(),
        versions,
    })
}

/// What a diff is of, in the repository's ids.
pub(crate) enum DiffOf {
    Commit(String),
    Agent(AgentId),
}

/// The files `of` changed in the repository at `path`; none when it
/// has no such commit or branch.
pub(crate) fn diff(
    path: &Path,
    of: &DiffOf,
) -> Result<Option<protocol::Diff>> {
    let repo = Repository::open(path)?;
    let (from, to) = match of {
        DiffOf::Commit(id) => {
            let Some(to) = repo.resolve(id)? else {
                return Ok(None);
            };
            let parent = repo
                .history(&[to], 1)?
                .first()
                .and_then(|commit| commit.parents.first().copied());
            (parent, to)
        }
        DiffOf::Agent(agent) => {
            let Some(tip) = repo.tip(&branch(*agent))? else {
                return Ok(None);
            };
            let base = match repo.tip(MAIN)? {
                Some(main) => repo.merge_base(main, tip)?,
                None => None,
            };
            (base, tip)
        }
    };
    let files = repo
        .diff(from, to)?
        .into_iter()
        .map(|change| {
            let (before, after) = match &change {
                FileChange::Added { blob, .. } => (None, Some(*blob)),
                FileChange::Changed { from, to, .. } => {
                    (Some(*from), Some(*to))
                }
                FileChange::Removed { blob, .. } => {
                    (Some(*blob), None)
                }
            };
            Ok(protocol::DiffFile {
                path: change.path().to_owned(),
                text: text(&repo, before, after)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(protocol::Diff { files }))
}

/// The two sides of a file, as text when both are short text.
fn text(
    repo: &Repository,
    before: Option<BlobId>,
    after: Option<BlobId>,
) -> Result<protocol::DiffText> {
    let side = |blob: Option<BlobId>| -> Result<Option<Vec<u8>>> {
        blob.map(|blob| repo.blob(blob)).transpose()
    };
    let (before, after) = (side(before)?, side(after)?);
    let sides = [&before, &after];
    if sides
        .iter()
        .flat_map(|side| side.iter())
        .any(|bytes| bytes.len() > MOST_BYTES)
    {
        return Ok(protocol::DiffText::Large);
    }
    let words = |side: Option<Vec<u8>>| side.map(String::from_utf8);
    match (words(before).transpose(), words(after).transpose()) {
        (Ok(before), Ok(after)) => {
            Ok(protocol::DiffText::Text { before, after })
        }
        _ => Ok(protocol::DiffText::Binary),
    }
}

/// Who `author` names: a chief, an agent, a dream or the realm.
fn by(
    author: &str,
    chiefs: &HashMap<ChiefId, String>,
) -> protocol::CommitBy {
    if author.starts_with("dream:") {
        return protocol::CommitBy::Dream;
    }
    match author.parse::<Actor>() {
        Ok(Actor::Chief(chief)) => protocol::CommitBy::Chief {
            name: chiefs
                .get(&chief)
                .cloned()
                .unwrap_or_else(|| author.to_owned()),
        },
        Ok(Actor::Agent(agent)) => u64::try_from(agent.0).map_or(
            protocol::CommitBy::Realm,
            |agent| protocol::CommitBy::Agent {
                agent: protocol::AgentId(agent),
            },
        ),
        Ok(Actor::Realm) | Err(_) => protocol::CommitBy::Realm,
    }
}

fn commit_id(id: CommitId) -> protocol::CommitId {
    protocol::CommitId(id.to_string())
}
