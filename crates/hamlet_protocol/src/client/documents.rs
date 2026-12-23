//! Edits and reads of the chief's documents.

use hamlet_protocol_macros::wire;

use crate::client::{
    AgentId, Diff, DiffOf, Endpoint, History, ImageBytes, ImageId,
    ImageInput, ImageSize, Listed, Price, ProfileId, RequestId,
    Skill,
};

#[wire]
#[serde(tag = "doc")]
pub enum Edit {
    Charter {
        id: RequestId,
        #[serde(deserialize_with = "Option::deserialize")]
        text: Option<String>,
    },
    /// A profile's character, as a commit on its `main`.
    Character {
        id: RequestId,
        profile: ProfileId,
        text: String,
    },
    /// A memory file of a profile's `main` or an agent's worktree, by
    /// its path under `memory/`; empty text removes it.
    Memory {
        id: RequestId,
        of: Keeper,
        path: String,
        text: String,
    },
    Limits(EditLimits),
    Settings {
        id: RequestId,
        set: EditSettingsSet,
    },
    Catalogue {
        id: RequestId,
        model: String,
        set: EditCatalogueSet,
    },
}

#[wire]
#[serde(untagged)]
pub enum EditLimits {
    Set {
        /// The hamlet whose limits these are, or the realm's when
        /// absent.
        hamlet: Option<String>,
        id: RequestId,
        reason: Option<String>,
        set: LimitsEdit,
    },
    Whole {
        hamlet: Option<String>,
        id: RequestId,
        reason: Option<String>,
        whole: std::collections::BTreeMap<String, serde_json::Value>,
    },
}

#[wire]
pub struct LimitsEdit {
    pub key: String,
    pub section: String,
    pub value: serde_json::Value,
}

#[wire]
#[derive(Default)]
pub struct EditSettingsSet {
    /// The model a new agent under a parent runs; empty for `model`.
    pub agent_model: Option<String>,
    pub allow_net: Option<bool>,
    #[schemars(length(max = 4000))]
    pub character: Option<String>,
    #[schemars(range(min = 0))]
    pub context_cap: Option<i64>,
    pub effort: Option<Option<crate::Effort>>,
    pub endpoints: Option<Vec<Endpoint>>,
    pub model: Option<String>,
    pub newcomers: Option<crate::client::Newcomers>,
    /// The model a worker runs unless it is given one; empty for its
    /// starter's.
    pub worker_model: Option<String>,
    pub workspace: Option<Option<EditSettingsSetWorkspace>>,
}

#[wire]
pub struct EditSettingsSetWorkspace {
    pub token: String,
    pub url: String,
}

#[wire]
pub struct EditCatalogueSet {
    /// What the model takes of images, as the chief says; none for
    /// what its listing says.
    pub images: Option<Option<ImageInput>>,
    pub note: Option<String>,
    pub price: Option<Option<Price>>,
}

#[wire]
#[serde(tag = "what")]
pub enum Read {
    Prompt {
        agent: AgentId,
        id: RequestId,
    },
    Models {
        id: RequestId,
        refresh: Option<bool>,
    },
    Papers {
        of: Keeper,
        full: Option<bool>,
        id: RequestId,
    },
    Charter {
        id: RequestId,
    },
    History {
        profile: ProfileId,
        id: RequestId,
    },
    Diff {
        profile: ProfileId,
        of: DiffOf,
        id: RequestId,
    },
    Image {
        id: RequestId,
        image: ImageId,
        /// The original when absent.
        size: Option<ImageSize>,
    },
}

#[wire]
#[serde(untagged)]
pub enum ReadResult {
    Prompt {
        prompt: Vec<PromptSection>,
        to: RequestId,
    },
    Models {
        models: Vec<Listed>,
        to: RequestId,
    },
    Image {
        image: ImageBytes,
        to: RequestId,
    },
    Papers {
        papers: Papers,
        to: RequestId,
    },
    Charter {
        charter: Charter,
        to: RequestId,
    },
    History {
        history: History,
        to: RequestId,
    },
    Diff {
        diff: Diff,
        to: RequestId,
    },
}

/// A part of a composed prompt, in the order the model reads it.
#[wire]
pub struct PromptSection {
    /// Where it comes from, such as `charter`, `character`, `memory`
    /// or `skills`.
    pub name: String,
    pub text: String,
}

#[wire]
pub struct Charter {
    pub own: bool,
    pub text: String,
}

/// Whose knowledge an edit or a read is of: a profile's `main`, or an
/// agent's worktree laid over its profile.
#[wire]
#[derive(Copy, Eq)]
pub enum Keeper {
    Profile(ProfileId),
    Agent(AgentId),
}

/// A profile's knowledge, or what an agent sees of it in its
/// worktree.
#[wire]
pub struct Papers {
    pub character: String,
    /// The paths of the files the agent's worktree changed, added or
    /// removed against its profile; empty for a profile.
    pub learned: Vec<String>,
    pub memory: Vec<MemoryFile>,
    pub skills: Vec<Skill>,
}

/// A file under `memory/`.
#[wire]
pub struct MemoryFile {
    /// Its front matter's `description:` line.
    pub description: String,
    /// Its path under `memory/`.
    pub path: String,
    pub text: String,
}
