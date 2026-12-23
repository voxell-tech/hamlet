//! The client protocol: messages exchanged by the window or CLI and
//! the server. `docs/protocol.md` describes it.

use hamlet_protocol_macros::wire;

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

    /// The words of a reply or a fault.
    pub fn words(&self) -> Option<&str> {
        match self {
            Self::Reply(reply) => Some(&reply.text),
            Self::Fault(fault) => Some(&fault.text),
            _ => None,
        }
    }

    /// Why the server did not do what was asked, if it did not.
    pub fn rejection(&self) -> Option<&str> {
        match self {
            Self::Reply(reply) if reply.kind != ReplyKind::Error => {
                None
            }
            _ => self.words(),
        }
    }
}

/// The client protocol version this server speaks.
pub const VERSION: Version = Version::new(0, 1, 0);

#[wire]
#[serde(tag = "type")]
pub enum ClientMessage {
    Hello(Hello),
    /// The answer to a `challenge`, as the next message after the
    /// `hello` that brought it.
    Prove(Prove),
    Say(Say),
    PutImage(PutImage),
    PutImagePart(PutImagePart),
    PutFile(PutFile),
    PutFilePart(PutFilePart),
    Answer(Answer),
    Stop(Stop),
    Resume(Resume),
    Rewind(Rewind),
    Compact(Compact),
    Withdraw(Withdraw),
    SteerNow(SteerNow),
    ImportProject(ImportProject),
    Retry(Retry),
    Edit(Edit),
    Open(Open),
    Close(Close),
    Login(Login),
    Check(Check),
    Read(Read),
    MoveWorktrees(MoveWorktrees),
    Terminal(Terminal),
    Mcp(Mcp),
    WebIde(WebIde),
    WebWindow(WebWindow),
    Web(WebAnswer),
    /// The first message in place of `hello` for a device not paired
    /// yet.
    Pair(Pair),
    Device(DeviceRequest),
}

#[wire]
#[serde(tag = "type")]
#[expect(
    clippy::large_enum_variant,
    reason = "a wire type; a box would show in every pattern"
)]
pub enum ServerMessage {
    State(State),
    Change(Changes),
    Turn(Turn),
    Transcript(Transcript),
    Reply(Reply),
    Login(LoginProgress),
    Read(ReadResult),
    Fault(Fault),
    Terminal(TerminalOutput),
    Web(WebAsk),
    Welcome(Welcome),
    /// What a device that said `hello` with its `device` must sign.
    Challenge(Challenge),
    Paired(Paired),
    Invitation(Invitation),
}

#[wire]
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

#[wire]
pub struct Reply {
    /// The id a file is kept under once its last part arrived, or
    /// as it was begun when it has no bytes.
    pub file: Option<FileId>,
    /// The files of the line a rewind took back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<AttachedFile>,
    /// The id an image is kept under once its last part arrived.
    pub image: Option<ImageId>,
    /// The images of the line a rewind took back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<AttachedImage>,
    pub kind: ReplyKind,
    pub text: String,
    pub to: RequestId,
    pub upload: Option<String>,
}

impl Reply {
    /// A reply of words alone.
    pub fn new(
        to: RequestId,
        kind: ReplyKind,
        text: impl Into<String>,
    ) -> Self {
        Self {
            file: None,
            files: Vec::new(),
            image: None,
            images: Vec::new(),
            kind,
            text: text.into(),
            to,
            upload: None,
        }
    }
}

#[wire]
pub enum ReplyKind {
    Notice,
    Error,
    Rewound,
    /// The address a web IDE can be reached at, as its text.
    Address,
}

#[wire]
pub struct Fault {
    pub text: String,
    pub to: Option<RequestId>,
}
