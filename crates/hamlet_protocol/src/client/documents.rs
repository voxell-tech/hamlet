//! Edits and reads of the chief's documents.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::client::{
    AgentId, Bought, Diff, DiffOf, Endpoint, History, ImageBytes,
    ImageId, ImageInput, ImageSize, Listed, OutfitSet, PackableTool,
    PackagePart, Packing, Price, ProfileId, RequestId, Skill, Wearer,
};

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "doc", deny_unknown_fields)]
pub enum Edit {
    #[serde(rename = "charter")]
    Charter {
        id: RequestId,
        #[serde(deserialize_with = "Option::deserialize")]
        text: Option<String>,
    },
    /// A profile's character, as a commit on its `main`.
    #[serde(rename = "character")]
    Character {
        id: RequestId,
        profile: ProfileId,
        text: String,
    },
    /// A memory file of a profile's `main` or an agent's worktree, by
    /// its path under `memory/`; empty text removes it.
    #[serde(rename = "memory")]
    Memory {
        id: RequestId,
        of: Keeper,
        path: String,
        text: String,
    },
    #[serde(rename = "limits")]
    Limits(EditLimits),
    #[serde(rename = "settings")]
    Settings { id: RequestId, set: EditSettingsSet },
    #[serde(rename = "catalogue")]
    Catalogue {
        id: RequestId,
        model: String,
        set: EditCatalogueSet,
    },
    /// What an agent of a hamlet or a hamlet wears.
    #[serde(rename = "outfit")]
    Outfit {
        id: RequestId,
        set: OutfitSet,
        wearer: Wearer,
    },
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(untagged, deny_unknown_fields)]
pub enum EditLimits {
    Set {
        /// The hamlet whose limits these are, or the realm's when
        /// absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "String")]
        hamlet: Option<String>,
        id: RequestId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "String")]
        reason: Option<String>,
        set: LimitsEdit,
    },
    Whole {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "String")]
        hamlet: Option<String>,
        id: RequestId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "String")]
        reason: Option<String>,
        whole: std::collections::BTreeMap<String, serde_json::Value>,
    },
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LimitsEdit {
    pub key: String,
    pub section: String,
    pub value: serde_json::Value,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct EditSettingsSet {
    /// The model a new agent under a parent runs; empty for `model`.
    #[serde(rename = "agentModel")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "String")]
    pub agent_model: Option<String>,
    #[serde(rename = "allowNet")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "bool")]
    pub allow_net: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "String", length(max = 4000))]
    pub character: Option<String>,
    #[serde(rename = "contextCap")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "i64", range(min = 0))]
    pub context_cap: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "Option<crate::Effort>")]
    pub effort: Option<Option<crate::Effort>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "Vec<Endpoint>")]
    pub endpoints: Option<Vec<Endpoint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "String")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "crate::client::Newcomers")]
    pub newcomers: Option<crate::client::Newcomers>,
    /// The model a worker runs unless it is given one; empty for its
    /// starter's.
    #[serde(rename = "workerModel")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "String")]
    pub worker_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "Option<EditSettingsSetWorkspace>")]
    pub workspace: Option<Option<EditSettingsSetWorkspace>>,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct EditSettingsSetWorkspace {
    pub token: String,
    pub url: String,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct EditCatalogueSet {
    /// What the model takes of images, as the chief says; none for
    /// what its listing says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "Option<ImageInput>")]
    pub images: Option<Option<ImageInput>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "String")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "Option<Price>")]
    pub price: Option<Option<Price>>,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "what", deny_unknown_fields)]
pub enum Read {
    #[serde(rename = "prompt")]
    Prompt { agent: AgentId, id: RequestId },
    #[serde(rename = "models")]
    Models {
        id: RequestId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "bool")]
        refresh: Option<bool>,
    },
    #[serde(rename = "papers")]
    Papers {
        of: Keeper,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "bool")]
        full: Option<bool>,
        id: RequestId,
    },
    #[serde(rename = "charter")]
    Charter { id: RequestId },
    #[serde(rename = "history")]
    History { profile: ProfileId, id: RequestId },
    #[serde(rename = "diff")]
    Diff {
        profile: ProfileId,
        of: DiffOf,
        id: RequestId,
    },
    #[serde(rename = "image")]
    Image {
        id: RequestId,
        image: ImageId,
        /// The original when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::client::present")]
        #[schemars(with = "ImageSize")]
        size: Option<ImageSize>,
    },
    /// What was bought at the bazaar's server and settled.
    #[serde(rename = "bought")]
    Bought { id: RequestId },
    /// The tools added by hand that can be packed for sale.
    #[serde(rename = "tools")]
    Tools { id: RequestId },
    /// A package for sale, answered in [`PackagePart`]s.
    #[serde(rename = "package")]
    Package { id: RequestId, of: Packing },
    /// The home's OpenRouter key sealed with a Hamlet account's data
    /// key, as [`crate::vault::DataKey::seal`] seals it, to be kept
    /// by the bazaar's server.
    #[serde(rename = "sealed")]
    Sealed {
        /// The data key, as [`crate::vault::DataKey::to_base64`]
        /// writes it.
        #[serde(rename = "dataKey")]
        data_key: String,
        id: RequestId,
    },
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(untagged, deny_unknown_fields)]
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
    Bought {
        bought: Vec<Bought>,
        to: RequestId,
    },
    Tools {
        tools: Vec<PackableTool>,
        to: RequestId,
    },
    Package {
        package: PackagePart,
        to: RequestId,
    },
    /// The home's OpenRouter key sealed, or `null` when the home has
    /// none.
    Sealed {
        #[serde(deserialize_with = "Option::deserialize")]
        sealed: Option<String>,
        to: RequestId,
    },
}

/// A part of a composed prompt, in the order the model reads it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PromptSection {
    /// Where it comes from, such as `charter`, `character`, `memory`
    /// or `skills`.
    pub name: String,
    pub text: String,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Charter {
    pub own: bool,
    pub text: String,
}

/// Whose knowledge an edit or a read is of: a profile's `main`, or an
/// agent's worktree laid over its profile.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Keeper {
    Profile(ProfileId),
    Agent(AgentId),
}

/// A profile's knowledge, or what an agent sees of it in its
/// worktree.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Papers {
    pub character: String,
    /// The paths of the files the agent's worktree changed, added or
    /// removed against its profile; empty for a profile.
    pub learned: Vec<String>,
    pub memory: Vec<MemoryFile>,
    pub skills: Vec<Skill>,
}

/// A file under `memory/`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct MemoryFile {
    /// Its front matter's `description:` line.
    pub description: String,
    /// Its path under `memory/`.
    pub path: String,
    pub text: String,
}
