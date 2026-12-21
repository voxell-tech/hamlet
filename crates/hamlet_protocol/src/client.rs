//! The client protocol: messages exchanged by the window or CLI and
//! the server. `docs/protocol.md` describes it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Version;

pub mod discovery;
pub mod transcript;

mod chat;
mod devices;
mod documents;
mod files;
mod hash_id;
mod history;
mod images;
mod imports;
mod limits;
mod mcp;
mod request_id;
mod settings;
mod state;
mod terminals;
mod waits;
mod web;
mod web_ide;

pub use chat::*;
pub use devices::*;
pub use documents::*;
pub use files::*;
pub use history::*;
pub use images::*;
pub use imports::*;
pub use limits::*;
pub use mcp::*;
pub use request_id::*;
pub use settings::*;
pub use state::*;
pub use terminals::*;
pub use waits::*;
pub use web::*;
pub use web_ide::*;

impl ClientMessage {
    /// The id of this request, if it has one.
    pub fn id(&self) -> Option<&RequestId> {
        match self {
            Self::Hello(_)
            | Self::Prove(_)
            | Self::Pair(_)
            | Self::Close(_)
            | Self::WebWindow(_)
            | Self::Web(_)
            | Self::Terminal(
                Terminal::Input { .. }
                | Terminal::Resize { .. }
                | Terminal::Unwatch { .. },
            ) => None,
            Self::Say(Say { id, .. })
            | Self::PutImage(PutImage { id, .. })
            | Self::PutImagePart(PutImagePart { id, .. })
            | Self::PutFile(PutFile { id, .. })
            | Self::PutFilePart(PutFilePart { id, .. })
            | Self::Answer(Answer { id, .. })
            | Self::Stop(Stop { id, .. })
            | Self::Resume(Resume { id, .. })
            | Self::Rewind(Rewind { id, .. })
            | Self::Compact(Compact { id, .. })
            | Self::Withdraw(Withdraw { id, .. })
            | Self::SteerNow(SteerNow { id, .. })
            | Self::ImportProject(ImportProject { id, .. })
            | Self::Retry(Retry { id, .. })
            | Self::Mcp(Mcp { id, .. })
            | Self::Edit(
                Edit::Charter { id, .. }
                | Edit::Character { id, .. }
                | Edit::Memory { id, .. }
                | Edit::Limits(
                    EditLimits::Set { id, .. }
                    | EditLimits::Whole { id, .. },
                )
                | Edit::Settings { id, .. }
                | Edit::Catalogue { id, .. },
            )
            | Self::Open(Open { id, .. })
            | Self::Login(
                Login::Start { id, .. }
                | Login::Reply { id, .. }
                | Login::Cancel { id, .. }
                | Login::Forget { id, .. },
            )
            | Self::Check(
                Check::Model { id, .. }
                | Check::Connection { id }
                | Check::Limits { id },
            )
            | Self::Read(
                Read::Prompt { id, .. }
                | Read::Models { id, .. }
                | Read::Image { id, .. }
                | Read::Papers { id, .. }
                | Read::Charter { id }
                | Read::History { id, .. }
                | Read::Diff { id, .. },
            )
            | Self::MoveWorktrees(MoveWorktrees { id })
            | Self::Terminal(
                Terminal::Open { id, .. }
                | Terminal::Watch { id, .. }
                | Terminal::Close { id, .. }
                | Terminal::Cancel { id, .. }
                | Terminal::Rename { id, .. },
            )
            | Self::WebIde(WebIde { id, .. })
            | Self::Device(
                DeviceRequest::Invite { id, .. }
                | DeviceRequest::Revoke { id, .. }
                | DeviceRequest::Rename { id, .. },
            ) => Some(id),
        }
    }
}

impl ServerMessage {
    /// The request this message answers, if any.
    pub fn to(&self) -> Option<&RequestId> {
        match self {
            Self::Reply(reply) => Some(&reply.to),
            Self::Fault(fault) => fault.to.as_ref(),
            Self::Transcript(transcript) => transcript.to.as_ref(),
            Self::Login(login) => login.to.as_ref(),
            Self::Terminal(output) => output.to.as_ref(),
            Self::Read(
                ReadResult::Prompt { to, .. }
                | ReadResult::Models { to, .. }
                | ReadResult::Image { to, .. }
                | ReadResult::Papers { to, .. }
                | ReadResult::Charter { to, .. }
                | ReadResult::History { to, .. }
                | ReadResult::Diff { to, .. },
            ) => Some(to),
            Self::Invitation(invitation) => Some(&invitation.to),
            Self::State(_)
            | Self::Welcome(_)
            | Self::Challenge(_)
            | Self::Paired(_)
            | Self::Change(_)
            | Self::Turn(_)
            | Self::Web(_) => None,
        }
    }
}

/// The client protocol version this server speaks.
pub const VERSION: Version = Version::new(0, 1, 0);

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum ClientMessage {
    #[serde(rename = "hello")]
    Hello(Hello),
    /// The answer to a `challenge`, as the next message after the
    /// `hello` that brought it.
    #[serde(rename = "prove")]
    Prove(Prove),
    #[serde(rename = "say")]
    Say(Say),
    #[serde(rename = "put-image")]
    PutImage(PutImage),
    #[serde(rename = "put-image-part")]
    PutImagePart(PutImagePart),
    #[serde(rename = "put-file")]
    PutFile(PutFile),
    #[serde(rename = "put-file-part")]
    PutFilePart(PutFilePart),
    #[serde(rename = "answer")]
    Answer(Answer),
    #[serde(rename = "stop")]
    Stop(Stop),
    #[serde(rename = "resume")]
    Resume(Resume),
    #[serde(rename = "rewind")]
    Rewind(Rewind),
    #[serde(rename = "compact")]
    Compact(Compact),
    #[serde(rename = "withdraw")]
    Withdraw(Withdraw),
    #[serde(rename = "steer-now")]
    SteerNow(SteerNow),
    #[serde(rename = "import-project")]
    ImportProject(ImportProject),
    #[serde(rename = "retry")]
    Retry(Retry),
    #[serde(rename = "edit")]
    Edit(Edit),
    #[serde(rename = "open")]
    Open(Open),
    #[serde(rename = "close")]
    Close(Close),
    #[serde(rename = "login")]
    Login(Login),
    #[serde(rename = "check")]
    Check(Check),
    #[serde(rename = "read")]
    Read(Read),
    #[serde(rename = "move-worktrees")]
    MoveWorktrees(MoveWorktrees),
    #[serde(rename = "terminal")]
    Terminal(Terminal),
    #[serde(rename = "mcp")]
    Mcp(Mcp),
    #[serde(rename = "web-ide")]
    WebIde(WebIde),
    #[serde(rename = "web-window")]
    WebWindow(WebWindow),
    #[serde(rename = "web")]
    Web(WebAnswer),
    /// The first message in place of `hello` for a device not paired
    /// yet.
    #[serde(rename = "pair")]
    Pair(Pair),
    #[serde(rename = "device")]
    Device(DeviceRequest),
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "type", deny_unknown_fields)]
#[expect(
    clippy::large_enum_variant,
    reason = "a wire type; a box would show in every pattern"
)]
pub enum ServerMessage {
    #[serde(rename = "state")]
    State(State),
    #[serde(rename = "change")]
    Change(Changes),
    #[serde(rename = "turn")]
    Turn(Turn),
    #[serde(rename = "transcript")]
    Transcript(Transcript),
    #[serde(rename = "reply")]
    Reply(Reply),
    #[serde(rename = "login")]
    Login(LoginProgress),
    #[serde(rename = "read")]
    Read(ReadResult),
    #[serde(rename = "fault")]
    Fault(Fault),
    #[serde(rename = "terminal")]
    Terminal(TerminalOutput),
    #[serde(rename = "web")]
    Web(WebAsk),
    #[serde(rename = "welcome")]
    Welcome(Welcome),
    /// What a device that said `hello` with its `device` must sign.
    #[serde(rename = "challenge")]
    Challenge(Challenge),
    #[serde(rename = "paired")]
    Paired(Paired),
    #[serde(rename = "invitation")]
    Invitation(Invitation),
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    /// The connection token, which is the local device's. Exactly
    /// one of `token` and `device` is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// A paired device logging in: the server answers with a
    /// `challenge`, and the next message is a `prove`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceId>,
    pub v: Version,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    /// The id a file is kept under once its last part arrived, or
    /// as it was begun when it has no bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "present")]
    #[schemars(with = "FileId")]
    pub file: Option<FileId>,
    /// The files of the line a rewind took back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<AttachedFile>,
    /// The id an image is kept under once its last part arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "present")]
    #[schemars(with = "ImageId")]
    pub image: Option<ImageId>,
    /// The images of the line a rewind took back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<AttachedImage>,
    pub kind: ReplyKind,
    pub text: String,
    pub to: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "present")]
    #[schemars(with = "String")]
    pub upload: Option<String>,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum ReplyKind {
    #[serde(rename = "notice")]
    Notice,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "rewound")]
    Rewound,
    /// The address a web IDE can be reached at, as its text.
    #[serde(rename = "address")]
    Address,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Fault {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "present")]
    #[schemars(with = "RequestId")]
    pub to: Option<RequestId>,
}

pub(crate) fn present<'de, D, T>(
    deserializer: D,
) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
