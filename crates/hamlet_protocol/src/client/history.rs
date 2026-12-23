//! A profile's history: its commits, and what one of them or an
//! agent's branch changed.

use hamlet_protocol_macros::wire;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::client::AgentId;

/// A commit of a profile's repository, by its full hexadecimal id.
#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(transparent)]
pub struct CommitId(
    #[schemars(length(min = 40, max = 64))] pub String,
);

/// A profile's latest commits on `main` and on its agents' branches.
#[wire]
pub struct History {
    /// Every commit before its parents, the newest first.
    pub commits: Vec<HistoryCommit>,
    /// Whether older commits were left out.
    pub more: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    pub main: Option<CommitId>,
    pub branches: Vec<AgentBranch>,
    pub versions: Vec<VersionAt>,
}

#[wire]
pub struct HistoryCommit {
    pub id: CommitId,
    pub parents: Vec<CommitId>,
    pub by: CommitBy,
    pub at: u64,
    /// The first line of its message.
    pub title: String,
    /// The paths it changed against its first parent.
    pub paths: Vec<String>,
}

/// Who made a commit.
#[wire]
#[derive(Eq)]
#[serde(tag = "kind")]
pub enum CommitBy {
    Chief { name: String },
    Agent { agent: AgentId },
    Dream,
    Realm,
}

/// The tip of an agent's branch.
#[wire]
pub struct AgentBranch {
    pub agent: AgentId,
    pub tip: CommitId,
    /// The branch commit its last dream took home: `main` holds what
    /// it and the commits before it learned.
    #[serde(deserialize_with = "Option::deserialize")]
    pub dreamed: Option<CommitId>,
}

/// The commit a version names.
#[wire]
pub struct VersionAt {
    pub name: String,
    pub commit: CommitId,
}

/// What a diff is of: a commit against its first parent, or an
/// agent's branch against where it left `main`.
#[wire]
#[derive(Eq, Hash)]
pub enum DiffOf {
    Commit(CommitId),
    Agent(AgentId),
}

#[wire]
pub struct Diff {
    pub files: Vec<DiffFile>,
}

/// One file of a diff, by its path in the repository.
#[wire]
pub struct DiffFile {
    pub path: String,
    pub text: DiffText,
}

/// The two sides of a file, when they are text short enough to show.
#[wire]
#[serde(tag = "kind")]
pub enum DiffText {
    Text {
        /// None for a file it adds.
        #[serde(deserialize_with = "Option::deserialize")]
        before: Option<String>,
        /// None for a file it removes.
        #[serde(deserialize_with = "Option::deserialize")]
        after: Option<String>,
    },
    Binary,
    Large,
}
