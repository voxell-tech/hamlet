//! The runtime protocol: the messages the server and a harness
//! runtime send each other, one JSON object per line.
//!
//! A harness written in Rust uses these types directly. The pi
//! harness validates messages against
//! `harnesses/pi/src/protocol-schema.ts`, the JSON Schema of these
//! types that `cargo test -p hamlet_protocol` writes.

use hamlet_protocol_macros::wire;

mod conversations;
mod handshake;
mod items;
mod models;
mod prompt;
mod providers;
mod tools;

pub use conversations::*;
pub use handshake::*;
pub use items::*;
pub use models::*;
pub use prompt::*;
pub use providers::*;
pub use tools::*;

use crate::Version;

/// The runtime protocol version this server speaks.
pub const VERSION: Version = Version::new(0, 1, 0);

/// A message the server sends a runtime.
#[wire]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    ProviderRequest(ProviderRequest),
    ProviderControl(ProviderControl),
    CredentialResult(CredentialResult),
    Welcome(Welcome),
    Tools(Tools),
    Rejected(Rejected),
    Create(Create),
    Submit(Submit),
    Write(Write),
    Compact(Compact),
    Configure(Configure),
    Fork(Fork),
    Cancel(Cancel),
    Withdraw(Withdraw),
    History(History),
    Close(Close),
    Status(Status),
    Answered(Answered),
    Allowed(Allowed),
    Waiting(Waiting),
    Rejection(Rejection),
    Result(Result),
    Allowance(Allowance),
    Stopped(Stopped),
    Charged(Charged),
    Scrubbed(Scrubbed),
    Sections(Sections),
    Verdict(Verdict),
    Error(ProtocolError),
}

/// A message a runtime sends the server.
#[wire]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuntimeMessage {
    ProviderResult(ProviderResult),
    ProviderEvent(ProviderEvent),
    Limits(LimitsSeen),
    CredentialRequest(CredentialRequest),
    Hello(Hello),
    Created(Created),
    Admitted(Admitted),
    Configured(Configured),
    Cancelled(Cancelled),
    Withdrawn(Withdrawn),
    Page(Page),
    Statuses(Statuses),
    Allow(Allow),
    Operation(Operation),
    Attempt(Attempt),
    Usage(UsageReport),
    Scrub(Scrub),
    Prompt(Prompt),
    Kept(Kept),
    Live(Live),
    Settled(Settled),
    Yield(Yield),
    Error(ProtocolError),
}

/// A message that could not be handled, in either direction; `re`
/// names it when its id was readable.
#[wire]
pub struct ProtocolError {
    pub code: ErrorCode,
    #[schemars(length(min = 1))]
    pub id: String,
    pub message: String,
    pub re: Option<String>,
    pub v: Version,
}

/// The reason a message could not be handled.
#[wire]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Malformed,
    UnknownConversation,
    Unsupported,
    Failed,
}
