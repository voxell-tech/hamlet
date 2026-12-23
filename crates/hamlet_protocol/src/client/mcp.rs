//! The MCP servers the realm lists (C36): how each is, and what a
//! chief changes in the list.

use std::collections::BTreeMap;

use hamlet_protocol_macros::wire;

use crate::client::RequestId;

/// The MCP servers the realm lists, as a client shows them.
#[wire]
#[derive(Default)]
pub struct McpView {
    pub servers: Vec<McpServerView>,
    /// What in the list does not load, and what keeps a server's
    /// tools from being offered.
    pub faults: Vec<String>,
    /// The servers other programs on the server's machine list that
    /// the realm's list does not, as found when a chief last asked.
    pub found: Vec<McpFound>,
}

/// A server of the list, and how it is.
#[wire]
pub struct McpServerView {
    pub name: String,
    pub entry: McpEntry,
    pub state: McpState,
    /// The tools it last listed, offered as they are named.
    pub tools: Vec<McpToolView>,
    /// The address a chief signs in at, while a sign-in to it waits.
    pub sign_in: Option<String>,
}

/// A server's entry in `mcp/servers.json`.
#[wire]
#[derive(Default)]
pub struct McpEntry {
    /// The program and its arguments; empty for a server reached by
    /// `url`.
    #[schemars(length(max = 256))]
    pub command: Vec<String>,
    /// The address of a server reached over streamable HTTP instead
    /// of a program.
    #[schemars(length(min = 1, max = 2048))]
    pub url: Option<String>,
    /// The headers each request to `url` carries, their values as
    /// `env`'s are.
    #[schemars(length(max = 64))]
    pub headers: BTreeMap<String, Option<String>>,
    /// Its environment. The server never sends a value: each is
    /// `null` in a view, and `null` in an [`McpAct::Put`] keeps the
    /// value the entry has.
    #[schemars(length(max = 256))]
    pub env: BTreeMap<String, Option<String>>,
    /// Names copied from the environment of the server.
    #[schemars(length(max = 256))]
    pub inherit_env: Vec<String>,
    /// Paths it may read, from its own folder.
    #[schemars(length(max = 256))]
    pub fs_ro: Vec<String>,
    /// Paths it may write, from its own folder.
    #[schemars(length(max = 256))]
    pub fs_rw: Vec<String>,
    pub net: bool,
    /// How long a call may take, when not the default.
    #[schemars(range(min = 1))]
    pub timeout_secs: Option<u64>,
    /// Tools whose calls run without asking, though the server does
    /// not say they only read; `*` for every tool.
    #[schemars(length(max = 1024))]
    pub allow: Vec<String>,
    /// Tools whose calls always wait for a chief; `*` for every
    /// tool.
    #[schemars(length(max = 1024))]
    pub ask: Vec<String>,
}

/// How a server is.
#[wire]
#[serde(tag = "now")]
pub enum McpState {
    Starting,
    Up,
    /// It stopped, and starts again at `again`, in milliseconds since
    /// the epoch.
    Down {
        reason: String,
        again: i64,
    },
}

/// A tool of a server.
#[wire]
pub struct McpToolView {
    /// The name models call it by.
    pub name: String,
    /// Its name on the server, which `allow` and `ask` take.
    pub tool: String,
    pub description: String,
    /// Each call waits for a chief.
    pub acts: bool,
}

/// A server another program lists.
#[wire]
pub struct McpFound {
    /// The program, as a person reads its name.
    pub source: String,
    /// Its name in the realm's list.
    pub name: String,
    /// Its entry, with no value of its environment; none when Hamlet
    /// cannot run it.
    pub entry: Option<McpEntry>,
    /// Why Hamlet cannot run it.
    pub unrunnable: Option<String>,
}

/// A chief's change to the list of MCP servers.
#[wire]
pub struct Mcp {
    pub id: RequestId,
    pub act: McpAct,
}

#[wire]
#[serde(tag = "do")]
#[expect(
    clippy::large_enum_variant,
    reason = "a wire type; a box would show in every pattern"
)]
pub enum McpAct {
    /// Adds the server `name`, or changes its entry.
    Put {
        #[schemars(length(min = 1, max = 24))]
        name: String,
        entry: McpEntry,
    },
    Remove {
        #[schemars(length(min = 1, max = 24))]
        name: String,
    },
    /// Stops the server and starts it again at once.
    Restart {
        #[schemars(length(min = 1, max = 24))]
        name: String,
    },
    /// Begins a sign-in with OAuth to the server `name`, reached by a
    /// url; its address shows in [`McpServerView::sign_in`]. With
    /// `pasted`, passes the waiting sign-in the address the chief's
    /// browser ended on, when it could not reach the server's
    /// machine.
    SignIn {
        #[schemars(length(min = 1, max = 24))]
        name: String,
        #[schemars(length(min = 1, max = 8192))]
        pasted: Option<String>,
    },
    /// Looks for the servers other programs list, into
    /// [`McpView::found`].
    Find,
    /// Adds the found servers `names`, their values with them, or
    /// every one found that runs when it names none.
    Import {
        #[schemars(length(max = 256))]
        names: Vec<String>,
    },
}
