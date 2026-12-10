//! The plain words a chief reads of a held call before its details.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::gate::Call;
use super::{Danger, clip};
use crate::tools::catalogue::Society;
use crate::tools::mcp;

/// The argument in which an agent says what its call is for.
pub(crate) const REASON: &str = "reason_for_chief";

/// The most characters kept of what an agent wrote.
const LONGEST: usize = 200;

/// A held call in plain words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Overview {
    /// The words after the agent's name.
    pub says: String,
    /// What the agent says the call is for.
    pub reason: Option<String>,
    /// What makes the call risky.
    pub risk: Option<String>,
    /// What allowing the call lets happen.
    pub effect: Option<String>,
}

impl Overview {
    /// The [`Overview`] of `call`, which has `arguments`, with their
    /// text passed through `scrub`.
    pub fn of(
        call: &Call,
        arguments: &BTreeMap<String, Value>,
        danger: Danger,
        scrub: impl Fn(&str) -> String,
    ) -> Self {
        // A credential cut short is no longer found.
        let brief = |text: &str| clip(&scrub(text), LONGEST);
        let key = match call {
            Call::Society { .. } | Call::Parcel { .. } => {
                Some("reason")
            }
            Call::Added { added, .. } if !added.asks_reason => None,
            _ => Some(REASON),
        };
        Self {
            says: says(call, danger, &brief),
            reason: key
                .and_then(|key| arguments.get(key))
                .and_then(Value::as_str)
                .map(brief)
                .filter(|reason| !reason.is_empty()),
            risk: risk(call, danger).map(String::from),
            effect: effect(call, danger).map(String::from),
        }
    }
}

/// The schema of [`REASON`].
pub(crate) fn reason_schema() -> Value {
    json!({
        "type": "string",
        "description":
            "Always give this. What the call is for, in one short \
             sentence for a person who reads no code, such as \
             `Download the packages the tests need.` They read it \
             when the call waits for their permission.",
    })
}

/// Whether [`ask_reason`] can add to a tool's `parameters`: they have
/// properties, none of them its own [`REASON`].
pub(crate) fn takes_reason(
    parameters: &BTreeMap<String, Value>,
) -> bool {
    parameters
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|properties| !properties.contains_key(REASON))
}

/// Adds [`REASON`] to a tool's `parameters`.
pub(crate) fn ask_reason(parameters: &mut BTreeMap<String, Value>) {
    if let Some(Value::Object(properties)) =
        parameters.get_mut("properties")
    {
        properties.insert(REASON.into(), reason_schema());
    }
}

fn says(
    call: &Call,
    danger: Danger,
    brief: &dyn Fn(&str) -> String,
) -> String {
    match (danger, call) {
        (
            Danger::Reserved | Danger::Folder,
            Call::Society { tool, args },
        ) => format!("wants {}", act(*tool, args, brief)),
        (Danger::Act | Danger::Command, Call::Added { name, .. }) => {
            let name =
                brief(name.strip_prefix(mcp::PREFIX).unwrap_or(name));
            match name.split_once("__") {
                Some((server, tool)) => format!(
                    "wants to use {server} ({})",
                    tool.replace('_', " ")
                ),
                None => format!("wants to use {name}"),
            }
        }
        _ => danger.says().into(),
    }
}

/// A society act that waits for a chief, after `wants`.
fn act(
    tool: Society,
    args: &Value,
    brief: &dyn Fn(&str) -> String,
) -> String {
    let of = |key: &str| {
        brief(
            args.get(key).and_then(Value::as_str).unwrap_or_default(),
        )
    };
    use Society as S;
    match tool {
        S::ProposeFolder => {
            format!("the hamlet to work on {}", of("folder"))
        }
        S::AddAgent => "to add an agent".into(),
        S::EndAgent => format!("to end {}", of("agent")),
        S::EraseAgent => {
            format!("to erase {} for good", of("agent"))
        }
        S::MergeAgents => {
            format!("to merge {} into {}", of("absorbed"), of("into"))
        }
        S::SetPermissions => format!(
            "to set {}'s permissions to {}",
            of("agent"),
            of("permissions")
        ),
        S::OpenChannel => "to connect two agents".into(),
        S::CloseChannel => "to disconnect two agents".into(),
        S::RemoveHamlet => "to remove a hamlet".into(),
        S::EraseHamlet => "to erase a hamlet for good".into(),
        S::SetTier => "to change a hamlet's tier".into(),
        S::SetFolder => "to change a hamlet's folder".into(),
        S::ResetBudget => "to reset a budget".into(),
        S::EditLimits => "to edit the limits".into(),
        S::EditProfile => "to edit a profile".into(),
        S::Tag => "to name a version of a profile".into(),
        S::Revert => "to undo a change to a profile".into(),
        S::Purge => "to erase a file from a profile's history".into(),
        S::RemoveProfile => "to remove a profile".into(),
        S::EraseProfile => "to erase a profile for good".into(),
        S::EditSettings => "to edit the settings".into(),
        S::EditCharter => "to edit the charter".into(),
        other => format!("to {}", other.name().replace('_', " ")),
    }
}

/// What allowing `call` lets happen. An MCP server keeps to its own
/// entry's sandbox, or to none, so nothing is promised of one.
fn effect(call: &Call, danger: Danger) -> Option<&'static str> {
    match (danger, call) {
        (Danger::Network, _) => {
            Some("If you allow it, it can reach any website.")
        }
        (Danger::Command, Call::Shell { .. }) => Some(
            "If you allow it, it runs in the sandbox: it can change \
             files only in the hamlet's folders and its own \
             workspace.",
        ),
        _ => None,
    }
}

fn risk(call: &Call, danger: Danger) -> Option<&'static str> {
    match danger {
        Danger::Unconfined => Some("Runs outside the sandbox"),
        Danger::Act => Some("May change something outside Hamlet"),
        _ => {
            let Call::Society { tool, .. } = call else {
                return None;
            };
            use Society as S;
            match tool {
                S::EndAgent | S::MergeAgents => {
                    Some("Removes an agent")
                }
                S::RemoveHamlet => Some("Removes a hamlet"),
                S::RemoveProfile => Some("Removes a profile"),
                S::EraseAgent
                | S::EraseHamlet
                | S::EraseProfile
                | S::Purge => Some("Cannot be undone"),
                S::SetPermissions => Some(
                    "Changes what an agent may do without asking",
                ),
                _ => None,
            }
        }
    }
}
