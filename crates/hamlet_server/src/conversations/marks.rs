//! What an input is, kept beside it by its runtime, untyped.

use anyhow::{Context, Result};
use hamlet_protocol::client::{
    AttachedFile, AttachedImage, ItemEvent, ItemMessage,
};
use hamlet_protocol::runtime;
use hamlet_store::ids::AgentId;
use serde::{Deserialize, Serialize};

/// The mark of an input or a write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub(crate) enum Mark {
    /// A chief's line.
    #[serde(rename = "hamlet.chief")]
    Chief {
        chief: String,
        text: String,
        at: i64,
        /// The images the line carried, at their places in `text`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<AttachedImage>,
        /// The files the line carried, at their places in `text`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<AttachedFile>,
        /// Whether the chief put off compaction for this line's
        /// turn.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        defer_compaction: bool,
        /// The device the line came from, which `chief` stays apart
        /// from: lines are matched to a chief by its name (S34).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Stamp>,
    },
    /// A failed or stopped turn carried on.
    #[serde(rename = "hamlet.retry")]
    Retry { at: i64 },
    #[serde(rename = "hamlet.reflection")]
    Reflection { at: i64 },
    /// Words for people alone, which the model never sees (C30).
    #[serde(rename = "hamlet.notice")]
    Notice { text: String, at: i64 },
    #[serde(rename = "hamlet.notification")]
    Notification(From),
    /// A watch of the agent's own ended, which wakes it.
    #[serde(rename = "hamlet.watch")]
    Watch(From),
    #[serde(rename = "hamlet.request")]
    Request(From),
    #[serde(rename = "hamlet.response")]
    Response(From),
    /// Why a request or a worker has no answer.
    #[serde(rename = "hamlet.error-response")]
    ErrorResponse(From),
    /// A one-off call's instructions.
    #[serde(rename = "hamlet.errand")]
    Errand { at: i64 },
    /// A worker's task, from whoever started it.
    #[serde(rename = "hamlet.worker")]
    Worker { author: String, at: i64 },
    /// A parent's or the Hand's reply to a failed turn.
    #[serde(rename = "hamlet.reply")]
    Reply {
        from: AgentId,
        author: String,
        text: String,
        at: i64,
    },
    #[serde(rename = "hamlet.dream")]
    Dream { at: i64 },
    /// A chief's message in a conversation brought in from another
    /// program (C35).
    #[serde(rename = "hamlet.earlier")]
    Earlier { chief: String, at: i64 },
    /// A tool call another program made, for people alone (C35).
    #[serde(rename = "hamlet.step")]
    Step {
        tool: String,
        summary: String,
        at: i64,
    },
    /// A summary asked of the conversation now.
    #[serde(rename = "hamlet.compaction")]
    Compaction { at: i64 },
    /// The conversation of an agent merged into this one.
    #[serde(rename = "hamlet.merged")]
    Merged {
        from: AgentId,
        author: String,
        at: i64,
    },
    /// A change to the agent, for people alone, between its turns.
    #[serde(rename = "hamlet.event")]
    Event { event: ItemEvent, at: i64 },
}

/// The device a chief's line came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    pub id: i64,
    pub name: String,
}

/// Who a message from another agent is from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct From {
    pub from: AgentId,
    /// The sender as a transcript shows it.
    pub author: String,
    /// Its words without the heading the model reads them under.
    pub text: String,
    pub at: i64,
    /// The images sent with it, by their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

impl From {
    /// The images sent with it.
    pub fn images(&self) -> Vec<AttachedImage> {
        self.images
            .iter()
            .filter_map(|image| image.parse().ok())
            .map(AttachedImage::last)
            .collect()
    }
}

impl Mark {
    /// The mark of the protocol's `mark`; `None` for a kind outside
    /// `hamlet.`, which the server does not make.
    pub fn of(mark: &runtime::Mark) -> Result<Option<Self>> {
        if !mark.kind.starts_with("hamlet.") {
            return Ok(None);
        }
        serde_json::from_value(serde_json::to_value(mark)?)
            .map(Some)
            .with_context(|| {
                format!("reading a `{}` mark", mark.kind)
            })
    }

    pub fn wire(&self) -> runtime::Mark {
        serde_json::from_value(
            serde_json::to_value(self)
                .expect("a mark has only string keys"),
        )
        .expect("each mark's data is an object")
    }

    /// The images a chief's line or an agent's message carried.
    pub fn images(&self) -> Vec<AttachedImage> {
        match self {
            Self::Chief { images, .. } => images.clone(),
            Self::Notification(from) | Self::Request(from) => {
                from.images()
            }
            _ => Vec::new(),
        }
    }

    /// The files a chief's line carried.
    pub fn files(&self) -> Vec<AttachedFile> {
        match self {
            Self::Chief { files, .. } => files.clone(),
            _ => Vec::new(),
        }
    }

    /// The words a model reads for a message from another agent.
    pub fn heading(&self) -> Option<String> {
        if let Self::Reply { author, text, .. } = self {
            return Some(format!(
                "[A reply from {author}]\n\n{text}"
            ));
        }
        let (heading, from) = match self {
            Self::Notification(from) => (
                format!("[A notification from {}]", from.author),
                from,
            ),
            Self::Watch(from) => (
                format!("[A watch of yours ended: {}]", from.author),
                from,
            ),
            Self::Request(from) => (
                format!(
                    "[A request from {}; your final answer goes \
                     back to it as the response]",
                    from.author
                ),
                from,
            ),
            Self::Response(from) => {
                (format!("[A response from {}]", from.author), from)
            }
            Self::ErrorResponse(from) => (
                format!("[An error response from {}]", from.author),
                from,
            ),
            _ => return None,
        };
        Some(format!("{heading}\n\n{}", from.text))
    }

    /// What it is, when it is a message from another agent.
    pub fn message(&self) -> Option<ItemMessage> {
        Some(match self {
            Self::Notification(_) | Self::Watch(_) => {
                ItemMessage::Notification
            }
            Self::Request(_) => ItemMessage::Request,
            Self::Response(_) => ItemMessage::Response,
            Self::ErrorResponse(_) => ItemMessage::ErrorResponse,
            _ => return None,
        })
    }

    /// Whether a chief put off compaction for its turn (C28).
    pub fn defers_compaction(&self) -> bool {
        matches!(
            self,
            Self::Chief {
                defer_compaction: true,
                ..
            }
        )
    }

    /// Whether its turn is one a chief asked for.
    pub fn is_chief_turn(&self) -> bool {
        matches!(self, Self::Chief { .. } | Self::Retry { .. })
    }

    /// Whether its turn does work an agent may learn from: a chief's
    /// line or another agent's message.
    pub fn is_work_turn(&self) -> bool {
        self.is_chief_turn()
            || matches!(
                self,
                Self::Notification(_)
                    | Self::Watch(_)
                    | Self::Request(_)
                    | Self::Response(_)
                    | Self::Reply { .. }
            )
    }

    /// When it was made.
    pub fn at(&self) -> i64 {
        match self {
            Self::Chief { at, .. }
            | Self::Retry { at }
            | Self::Reflection { at }
            | Self::Notice { at, .. }
            | Self::Errand { at }
            | Self::Worker { at, .. }
            | Self::Reply { at, .. }
            | Self::Dream { at }
            | Self::Earlier { at, .. }
            | Self::Step { at, .. }
            | Self::Compaction { at }
            | Self::Merged { at, .. }
            | Self::Event { at, .. } => *at,
            Self::Notification(from)
            | Self::Watch(from)
            | Self::Request(from)
            | Self::Response(from)
            | Self::ErrorResponse(from) => from.at,
        }
    }

    /// The mark of an item that may have none.
    pub fn of_item(
        mark: Option<&runtime::Mark>,
    ) -> Result<Option<Self>> {
        mark.map_or(Ok(None), Self::of)
    }
}
