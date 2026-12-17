//! Each society tool's arguments, whose doc comments a model reads.

use std::collections::BTreeMap;

use hamlet_protocol::client::{Choice, Pick};
use hamlet_protocol::runtime::{ToolSpec, ToolSpecReplay};
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::society::rejection::Rejection;
use crate::society::roster::Scope;
use crate::tools::catalogue::{FACTS, Society};

/// How a description of an argument that names an agent begins.
const AN_ADDRESS: &str = "An agent's address";
const ADDRESS: &str = "An agent's address: `hand`, `lead`, \
                       `lead@<hamlet id>`, `agent#<id>` or \
                       `worker#<id>`; or, for an agent of a hamlet, \
                       `<hamlet name>.<agent name>` as \
                       `read_agents` shows them, whatever the case.";
const REASON: &str =
    "Why, in a sentence, if it helps; the record keeps it.";
const PATHS: &str = "Files or folders in your worktree or your \
                     hamlet's folder, copied into the receiver's \
                     inbox; the message says where. Links are not \
                     followed. Over 32 MiB or 1000 files waits for \
                     a chief.";
const PROFILE: &str = "The profile's address, `profile#<id>`.";
const HAMLET: &str = "The hamlet's id.";

fn yes() -> bool {
    true
}

/// Send a notification to any agent of a living hamlet, or to the
/// Hand; to a worker you started, it steers the turn it is running.
/// It starts a turn of theirs; you do not wait, and expect no
/// response.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Notify {
    #[schemars(description = ADDRESS)]
    pub to: String,
    /// The notification.
    pub text: String,
    #[serde(default)]
    #[schemars(description = PATHS)]
    pub paths: Vec<String>,
}

/// Send a request to any agent of a living hamlet, or to the Hand.
/// It returns at
/// once; the answer comes later as a response that starts a turn of
/// yours, or as an error response on your next turn. End your turn if
/// you have nothing else to do.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Request {
    #[schemars(description = ADDRESS)]
    pub to: String,
    /// The request. To hand work down: the goal, the files the
    /// receiver alone may change, how to check the result, and what
    /// to answer, with the paths and command output that show it.
    pub text: String,
    #[serde(default)]
    #[schemars(description = PATHS)]
    pub paths: Vec<String>,
}

/// Start a worker on a task: a helper with your tools that works in a
/// scratch folder and where you work, then answers once. With `wait`,
/// you wait for its answer; else it comes later as a response. Suits
/// reading, searching and checking; a cheaper model often does.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct StartWorker {
    /// What the worker is to do: the goal, the files it may change,
    /// how to check the result, and what to answer, with the paths
    /// and command output that show it.
    pub task: String,
    /// Your built-in tools it may use; all of them when left out.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Its model, as `provider::id`; the realm's worker model when
    /// left out, else yours.
    #[serde(default)]
    pub model: String,
    /// How hard its model thinks; yours when left out.
    #[serde(default)]
    #[schemars(extend("enum" = [
        "off", "minimal", "low", "medium", "high", "xhigh", "max"
    ]))]
    pub effort: String,
    /// Wait for its answer.
    #[serde(default)]
    pub wait: bool,
}

/// Offer a skill from your skills/ folder to the library, where every
/// agent can read it. The librarian judges it.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SubmitSkill {
    /// The skill's folder name under skills/.
    pub skill: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
    /// The task you used it on and how it went: the command you ran
    /// and what it gave.
    pub used: String,
}

/// Ask the chief to add an MCP server, a program whose tools every
/// agent is then offered. The chief sees its command and reach, and
/// adds it or refuses; you are told which in this chat. Never put a
/// token or other secret in this call: name the variables that need
/// one, and the chief gives their values.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RequestMcpServer {
    /// Its name: 1 to 24 lowercase letters, digits and `-`, as in
    /// `github`.
    pub name: String,
    /// The program and its arguments, as in `["npx", "-y",
    /// "@modelcontextprotocol/server-github"]`.
    pub command: Vec<String>,
    /// The environment variables it needs a value for, such as
    /// `GITHUB_PERSONAL_ACCESS_TOKEN`.
    #[serde(default)]
    pub env: Vec<String>,
    /// Whether it reaches the network.
    #[serde(default)]
    pub net: bool,
    /// Paths it reads besides its own folder, absolute.
    #[serde(default)]
    pub fs_ro: Vec<String>,
    /// Paths it writes besides its own folder, absolute.
    #[serde(default)]
    pub fs_rw: Vec<String>,
    /// What its tools are for: the chief reads it.
    pub reason: String,
}

/// Send the librarian a request for the skills in the library that
/// help with something.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RequestLibrarian {
    /// What you need a skill for.
    pub text: String,
}

/// Register a durable watch and end your turn: you are woken in this
/// conversation, once, when the condition holds, the watch fails, or
/// its timeout passes. It survives a server restart. A `timer` watch
/// fires after `after_s` seconds. A `command` watch runs `command`
/// every `interval_s` seconds in your workplace, under your own
/// permissions (a chief may be asked, as for the shell), until
/// `until` holds. Registering again with the same `key`, or with no
/// key and the same words, returns the active watch.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Watch {
    /// `timer` or `command`.
    #[schemars(extend("enum" = ["timer", "command"]))]
    pub kind: String,
    /// What you are waiting for, in a sentence; you are woken with
    /// it.
    pub note: String,
    /// A name that makes registering again a no-op while the watch
    /// is active.
    #[serde(default)]
    pub key: Option<String>,
    /// A timer's delay in seconds.
    #[serde(default)]
    pub after_s: Option<u64>,
    /// A command watch's shell command, polled every `interval_s`.
    #[serde(default)]
    pub command: Option<String>,
    /// Seconds between polls: at least 5, 30 when left out.
    #[serde(default)]
    pub interval_s: Option<u64>,
    /// When a command watch fires: `exit0` (the command exits 0,
    /// the default), `match` (its output matches `pattern`) or
    /// `change` (its output differs from the first poll's).
    #[serde(default)]
    #[schemars(extend("enum" = ["exit0", "match", "change"]))]
    pub until: Option<String>,
    /// A regular expression, for `until` `match`.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Seconds before a command watch gives up and wakes you as
    /// timed out: at most a week, an hour when left out.
    #[serde(default)]
    pub timeout_s: Option<u64>,
    /// Whether the command may reach the network.
    #[serde(default)]
    pub network: bool,
}

/// Read your active watches and the last few that ended.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadWatches {}

/// Cancel one of your active watches; you are not woken for it.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct CancelWatch {
    /// The watch's id, as `watch#7` or `7`.
    pub id: String,
}

/// Read what you may spend: your hamlet's or the realm's spend this
/// period against its budget, your own, your allowance and your
/// task's cap. A call over any of them is rejected.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadBudget {}

/// Read the profiles you may add, and the other hamlets and their
/// leads if you are a lead or the Hand.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadRealm {}

/// Read your own conversation's earlier messages, those a summary
/// replaced too, oldest first: those holding `query`, else those
/// before `before`, else those the latest summary replaced.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadHistory {
    /// Words to find, in any case. A long entry they match shows the
    /// part around them, so searching finds what a cut entry left
    /// out.
    #[serde(default)]
    pub query: Option<String>,
    /// Read the messages numbered below this one.
    #[serde(default)]
    pub before: Option<i64>,
}

/// Find agents or hamlets to send to. Each agent is given with its
/// name, address, hamlet, parent, purpose and standing next to you;
/// each hamlet with its name, lead and how many agents it holds. A
/// `query` finds them as the window's `@` does: by a part of the
/// agent's name, the hamlet's, or both as `hamlet.agent`, in any
/// case. Send to one by its address, or by `<hamlet name>.<agent
/// name>`.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadAgents {
    /// Where to look: `hamlet` (your own, the default), `subtree`
    /// (you and everything under you), `parents` (your parent and
    /// those above it, up to the Hand), `hamlets` (the realm's
    /// hamlets with their leads) or `all` (every agent).
    #[serde(default)]
    pub scope: Scope,
    /// Words to find, such as `mill`, `ada` or `mill.ada`; empty for
    /// every one in the scope.
    #[serde(default)]
    pub query: String,
}

/// Read what waits for the agents under you: each open wait's
/// number, kind, who raised it, what it is about and the answers you
/// may give. Only a parent, or the Hand, reads waits; the Hand sees
/// all.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadWaits {}

/// Answer a wait raised by an agent under you, or, as the Hand, by
/// any agent. Give its number as `read_waits` shows it, and a ruling
/// the wait allows: `reply` to a fault with words the agent goes on
/// from, or `dismiss` it; `reply` to a question, with words or picks;
/// `allow` or `deny` an approval, and `always` an edit, a command or
/// a tool's acts for that conversation alone. The network and
/// running unconfined are a chief's to give for good, and an
/// objection, a newcomer, an MCP server, a folder proposed, a send
/// over the cap and an act the chief's limits reserve are a chief's
/// to answer.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct AnswerWait {
    /// The wait's number, as `read_waits` shows it: `#12` or `12`.
    pub id: String,
    /// The ruling: `allow`, `always`, `deny`, `reply` or `dismiss`,
    /// as the wait allows.
    pub choice: Choice,
    /// Words for a reply, or the reason for a refusal.
    #[serde(default)]
    pub text: String,
    /// Structured answers to a question that takes them; only with
    /// `reply` and no text.
    #[serde(default)]
    pub picks: Option<Vec<Pick>>,
}

/// Object to the chief's instruction you are working on, with your
/// reason. The chief rules: go on, or withdraw it.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Object {
    /// Why the instruction should not be done.
    pub reason: String,
}

/// Propose a folder on this machine for your hamlet to work on, with
/// your reason. A chief answers: when it agrees, the folder is added
/// to the ones the hamlet works on, and you and your hamlet's agents
/// may edit it and run commands in it. Relative paths keep going to
/// the first folder.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ProposeFolder {
    /// The folder's absolute path.
    pub folder: String,
    /// Why the hamlet needs it.
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Make a new profile of the Hall, to add an agent of next. Without
/// a character it starts from the realm's own. A profile you make may
/// wait at the harbor until it is let into the Hall; its agents work
/// all the same.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct CreateProfile {
    /// A short name, one line with no colon. It is a label and may
    /// repeat.
    pub name: String,
    /// Who the profile is and how it works.
    #[serde(default)]
    pub character: String,
}

/// Add an agent of a profile to your hamlet under you, or under an
/// agent of your tree. Leave out `profile` to add a blank agent
/// instead, which starts from the realm's character and the library's
/// skills and is not a profile of the Hall; do so only when no
/// profile in `read_realm` does the work.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct AddAgent {
    /// The profile's address, `profile#<id>`, with `@<version>` to
    /// pin a version.
    #[serde(default)]
    pub profile: String,
    /// A blank agent's name, in place of `profile`.
    #[serde(default)]
    pub name: String,
    /// What the agent is for.
    pub purpose: String,
    /// The agent it answers to; you when left out.
    #[serde(default)]
    pub under: String,
    /// The hamlet, for the Hand.
    #[serde(default)]
    pub hamlet: String,
}

/// Make a profile of the Hall from what an agent under you learned: a
/// blank agent's own profile joins it; an agent of a Hall profile
/// starts a new profile with its memory and skills, and stays where
/// it is. It may wait at the harbor until let in.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct MakeProfile {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// The profile's name; the agent's when left out.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Make an agent an agent of another profile of the Hall, as if it
/// had been added of it, keeping only what it learned (H47). Without
/// `agent` you adopt yourself; with `agent` only a parent over it,
/// or the Hand, may adopt it. Its character becomes the profile's
/// from its next turn, and what it learned joins the profile at its
/// next dream.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Adopt {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// The agent to adopt; you yourself when left out.
    #[serde(default)]
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// End an agent under you; its worktree and branch are archived. It
/// reflects and dreams once more to bring what it learned home to its
/// profile, and you are notified of what it brought.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EndAgent {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// False ends it without its last dream, and its profile gets
    /// nothing of what it learned.
    #[serde(default = "yes")]
    pub dream: bool,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Merge one agent under you into another: the kept agent takes what
/// the other learned and its agents.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct MergeAgents {
    #[schemars(description = ADDRESS)]
    pub absorbed: String,
    #[schemars(description = ADDRESS)]
    pub into: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Choose the model an agent under you runs; leave out `model` for
/// its hamlet's.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetModel {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// The model, as `provider::id`.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Set how far an agent under you goes without asking a chief; a
/// chief approves it first. `supervised`: each edit and command
/// waits; `accept-edits`: edits run, commands wait; `auto`: edits and
/// commands run in the sandbox; `full`: no sandbox, network open.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetPermissions {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[schemars(extend("enum" = [
        "supervised", "accept-edits", "auto", "full"
    ]))]
    pub permissions: String,
}

/// Turn tools off or back on for an agent under you; `mcp__<server>`
/// names every tool of an MCP server.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetTools {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[serde(default)]
    pub off: Vec<String>,
    #[serde(default)]
    pub on: Vec<String>,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Give an agent under you an allowance in dollars for the budget's
/// period, or none.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetAllowance {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[serde(default)]
    pub dollars: Option<f64>,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Give yourself, or an agent under you, a short name shown in the
/// world; leave out `name` for the profile's name.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RenameAgent {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// At most 24 letters.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Change what an agent under you is for. Its purpose is shown to it
/// in its place and to everyone who looks at it.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetPurpose {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// What it is for now, in a few words or lines.
    pub purpose: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Move an agent, and the agents under it, under another agent of
/// the same hamlet.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReparentAgent {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[schemars(description = ADDRESS)]
    pub under: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Found a hamlet with a profile as its lead, or a blank agent when
/// `profile` is left out.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct FoundHamlet {
    /// The name it is shown by: one line, up to 40 characters, no
    /// colon. Its id is made for it.
    pub name: String,
    /// The address, `profile#<id>`, of the profile its lead is an
    /// agent of.
    #[serde(default)]
    pub profile: String,
    /// What the hamlet is for.
    pub purpose: String,
}

/// Make an agent its hamlet's lead.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetLead {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Remove a hamlet and end its agents; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RemoveHamlet {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Bring a removed hamlet back.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RestoreHamlet {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Erase a removed hamlet for good; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EraseHamlet {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
}

/// Give a hamlet another name to be shown by.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct NameHamlet {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
    /// One line, up to 40 characters, no colon.
    pub name: String,
}

/// Set a hamlet down elsewhere on the island.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct MoveHamlet {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
    pub x: f64,
    pub z: f64,
}

/// Set how many agents a hamlet holds; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetTier {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
    #[schemars(extend("enum" = [50, 100, 200, 500]))]
    pub tier: u32,
}

/// Make one folder the only one a hamlet works on, or none; a chief
/// approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetFolder {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
    /// A folder on this machine; none when left out.
    #[serde(default)]
    pub folder: String,
}

/// Start a hamlet's budget period again, or the realm's; a chief
/// approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ResetBudget {
    /// The hamlet's id; the realm's budget when left out.
    #[serde(default)]
    pub hamlet: String,
}

/// Set one limit of a hamlet, or of the realm, by its section and key
/// in the Settings; a chief approves it first. A hamlet's: `budget`
/// `cost` (dollars or null), `minutes` (whole number or null),
/// `period` (`day` or `month`); `reserved` `add`, `end`, `merge`
/// (true or false); `asking` `questions`, `refusals` (whole numbers),
/// `review` (`always`, `remote` or `never`); and with no section
/// `model` (a model or null), `toldDays`, `protectedMinutes` (whole
/// numbers). The realm's: the `budget` keys. An agent's permissions
/// are not limits: `set_permissions` sets them.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EditLimits {
    /// The hamlet's id; the realm's limits when left out.
    #[serde(default)]
    pub hamlet: String,
    /// The section, such as `budget`, `reserved` or `asking`; empty
    /// for a key outside every section.
    #[serde(default)]
    pub section: String,
    /// The limit, such as `cost` of `budget`.
    pub key: String,
    /// Its new value.
    pub value: Value,
}

/// Read a hamlet's record: every decision with its reason.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadRecord {
    #[schemars(description = HAMLET)]
    pub hamlet: String,
}

/// List a profile's files, or read one, at its `main` or a version.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadProfile {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// A file to read.
    #[serde(default)]
    pub path: String,
    /// A version or commit.
    #[serde(default)]
    pub version: String,
}

/// Write a file of a profile's `main`; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EditProfile {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// The file.
    pub path: String,
    /// Its new text; empty removes it.
    pub content: String,
    /// What the change does.
    pub message: String,
}

/// Name the profile's `main` as a version; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Tag {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// The version's name.
    pub tag: String,
    /// What it holds.
    #[serde(default)]
    pub note: String,
}

/// Undo a commit of a profile's `main`; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Revert {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// The commit or version to undo.
    pub commit: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// List a profile's versions and the latest commits of its `main`.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Versions {
    #[schemars(description = PROFILE)]
    pub profile: String,
}

/// Make a new profile from a version of another.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Fork {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// A version or commit; `main` when left out.
    #[serde(default)]
    pub version: String,
    /// The new profile's name.
    pub name: String,
}

/// Take a file or folder out of a profile's whole history and its
/// agents' worktrees; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Purge {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// The path in the profile.
    pub path: String,
}

/// Let a profile waiting at the harbor into the Hall.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Welcome {
    #[schemars(description = PROFILE)]
    pub profile: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Keep a profile at the harbor, or send one back there from the
/// Hall. Its agents work all the same.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct TurnAway {
    #[schemars(description = PROFILE)]
    pub profile: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Give a profile a new name.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct NameProfile {
    #[schemars(description = PROFILE)]
    pub profile: String,
    /// One line, up to 40 characters, no colon.
    pub name: String,
}

/// Archive a profile and end its agents; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RemoveProfile {
    #[schemars(description = PROFILE)]
    pub profile: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Bring an archived profile back with its agents.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RestoreProfile {
    #[schemars(description = PROFILE)]
    pub profile: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Erase an archived profile for good; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EraseProfile {
    #[schemars(description = PROFILE)]
    pub profile: String,
}

/// Hold an agent at a version of its profile, or let it follow `main`
/// again.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Pin {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// The version, or `main`.
    pub version: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Bring an ended agent back, or split a merged one out again.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct RestoreAgent {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// Erase an ended agent for good; a chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EraseAgent {
    #[schemars(description = ADDRESS)]
    pub agent: String,
}

/// Choose how hard an agent's model thinks; `none` for the realm's
/// setting.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetEffort {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    #[schemars(extend("enum" = [
        "off", "minimal", "low", "medium", "high", "xhigh", "max", "none"
    ]))]
    pub effort: String,
}

/// Turn an agent's fast tier on or off.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SetFast {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    pub fast: bool,
}

/// Have an agent bring what it learned home to its profile, or a
/// profile's agents do so and the profile tidy its `main`, even with
/// dreams off.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Dream {
    /// An agent's address, or a profile's, `profile#<id>`.
    pub who: String,
}

/// Have an agent keep what its conversation taught it now.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Reflect {
    #[schemars(description = ADDRESS)]
    pub agent: String,
}

/// Stop an agent's running work, or every agent's but yours with
/// `all`. A stopped agent takes nothing it is sent until a chief's
/// line or `resume`.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Stop {
    /// An agent's address, or `all`.
    pub agent: String,
}

/// Let a stopped agent take what waits for it again, or every
/// stopped agent but you with `all`.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Resume {
    /// An agent's address, or `all`.
    pub agent: String,
}

/// Write a memory file of an agent's worktree; empty content removes
/// it.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EditMemory {
    #[schemars(description = ADDRESS)]
    pub agent: String,
    /// The path under `memory/`.
    pub path: String,
    /// Its new text.
    pub content: String,
}

/// Read the prompt of an agent's conversation.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadPrompt {
    #[schemars(description = ADDRESS)]
    pub agent: String,
}

/// Read what an agent knows in its worktree: its character, memory
/// and skills, and what it learned that its profile's `main` lacks.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadPapers {
    #[schemars(description = ADDRESS)]
    pub agent: String,
}

/// Change the realm's settings; what is left out stays. A chief
/// approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EditSettings {
    /// The realm's model, as `provider::id`, which the Hand and new
    /// leads run.
    #[serde(default)]
    pub model: Option<String>,
    /// The model new agents under a parent run; empty for `model`.
    #[serde(default)]
    pub agent_model: Option<String>,
    /// The model workers run unless given one; empty for their
    /// starter's.
    #[serde(default)]
    pub worker_model: Option<String>,
    #[serde(default)]
    #[schemars(extend("enum" = [
        "off", "minimal", "low", "medium", "high", "xhigh", "max", "none"
    ]))]
    pub effort: Option<String>,
    /// The tokens a conversation holds before it is compacted, at
    /// most; 0 for the model's window alone.
    #[serde(default)]
    pub context_cap: Option<u64>,
    /// Who lets a newcomer into the Hall.
    #[serde(default)]
    #[schemars(extend("enum" = ["open", "chief", "hand"]))]
    pub newcomers: Option<String>,
    /// The character a blank profile starts from.
    #[serde(default)]
    pub character: Option<String>,
}

/// Replace the realm's charter, which every agent's prompt begins
/// with; empty for the default. A chief approves it first.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct EditCharter {
    /// The whole charter.
    pub text: String,
}

/// Read the realm's charter.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadCharter {}

/// List the models agents can run, with what each takes and costs.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct ReadModels {}

/// Take a skill off the library's shelves.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct Unshelve {
    /// The skill's name.
    pub skill: String,
    #[serde(default)]
    #[schemars(description = REASON)]
    pub reason: String,
}

/// [`Called`] and each tool's schema, from the argument types.
macro_rules! called {
    ($($tool:ident),* $(,)?) => {
        /// A call of a society tool, with its arguments read.
        pub(crate) enum Called {
            $($tool($tool),)*
        }

        impl Called {
            pub fn read(
                tool: Society,
                arguments: &BTreeMap<String, Value>,
            ) -> Result<Self, Rejection> {
                let given = given(arguments);
                match tool {
                    $(Society::$tool => {
                        Ok(Self::$tool(parse(tool, given)?))
                    })*
                    // `request_chief` reads its own arguments.
                    Society::RequestChief => {
                        Err(Rejection::Unsupported {
                            what: format!("the tool {}", tool.name()),
                        })
                    }
                }
            }
        }

        fn schema(tool: Society) -> Option<Schema> {
            let generator = SchemaSettings::draft07()
                .with(|settings| settings.meta_schema = None)
                .into_generator();
            match tool {
                $(Society::$tool => {
                    Some(generator.into_root_schema_for::<$tool>())
                })*
                Society::RequestChief => None,
            }
        }
    };
}

called!(
    Notify,
    Request,
    StartWorker,
    SubmitSkill,
    RequestLibrarian,
    RequestMcpServer,
    Watch,
    ReadWatches,
    CancelWatch,
    ReadBudget,
    ReadRealm,
    ReadHistory,
    ReadAgents,
    ReadWaits,
    AnswerWait,
    Object,
    ProposeFolder,
    CreateProfile,
    MakeProfile,
    Adopt,
    AddAgent,
    EndAgent,
    MergeAgents,
    SetModel,
    SetPermissions,
    SetTools,
    SetAllowance,
    RenameAgent,
    SetPurpose,
    ReparentAgent,
    FoundHamlet,
    SetLead,
    RemoveHamlet,
    RestoreHamlet,
    EraseHamlet,
    NameHamlet,
    MoveHamlet,
    SetTier,
    SetFolder,
    ResetBudget,
    EditLimits,
    ReadRecord,
    ReadProfile,
    EditProfile,
    Tag,
    Revert,
    Versions,
    Fork,
    Purge,
    Welcome,
    TurnAway,
    NameProfile,
    RemoveProfile,
    RestoreProfile,
    EraseProfile,
    Pin,
    RestoreAgent,
    EraseAgent,
    SetEffort,
    SetFast,
    Dream,
    Reflect,
    Stop,
    Resume,
    EditMemory,
    ReadPrompt,
    ReadPapers,
    EditSettings,
    EditCharter,
    ReadCharter,
    ReadModels,
    Unshelve,
);

/// The arguments of `tool` that name an agent: those described as an
/// agent's address, and the agent a new one answers to.
pub(crate) fn agent_fields(tool: Society) -> Vec<String> {
    let Some(schema) = schema(tool) else {
        return Vec::new();
    };
    let Some(Value::Object(properties)) =
        schema.to_value().get("properties").cloned()
    else {
        return Vec::new();
    };
    properties
        .into_iter()
        .filter(|(field, property)| {
            let described = property
                .get("description")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with(AN_ADDRESS));
            described
                || (tool == Society::AddAgent && field == "under")
        })
        .map(|(field, _)| field)
        .collect()
}

/// The arguments kept untrimmed.
const VERBATIM: [&str; 1] = ["content"];

/// `arguments` trimmed, without nulls.
fn given(arguments: &BTreeMap<String, Value>) -> Value {
    Value::Object(
        arguments
            .iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| {
                let value = match value {
                    Value::String(text)
                        if !VERBATIM.contains(&key.as_str()) =>
                    {
                        Value::String(text.trim().to_owned())
                    }
                    other => other.clone(),
                };
                (key.clone(), value)
            })
            .collect(),
    )
}

fn parse<A: DeserializeOwned>(
    tool: Society,
    given: Value,
) -> Result<A, Rejection> {
    serde_json::from_value(given).map_err(|error| {
        Rejection::ArgumentsUnfit {
            tool: tool.name().into(),
            error: error.to_string(),
        }
    })
}

/// Every society tool but `request_chief`, as a model is offered it.
pub(crate) fn specs() -> Vec<ToolSpec> {
    FACTS
        .iter()
        .filter_map(|facts| {
            let schema = schema(facts.tool)?;
            let (description, parameters) = offered(schema);
            Some(ToolSpec {
                name: facts.name.into(),
                description,
                parameters,
                replay: if facts.replays {
                    ToolSpecReplay::Safe
                } else {
                    ToolSpecReplay::Unsafe
                },
                retain: None,
            })
        })
        .collect()
}

/// The tool's description and parameters from `schema`.
fn offered(schema: Schema) -> (String, BTreeMap<String, Value>) {
    let mut value = schema.to_value();
    plain(&mut value);
    let Value::Object(mut map) = value else {
        return (String::new(), BTreeMap::new());
    };
    let description = match map.remove("description") {
        Some(Value::String(text)) => text,
        _ => String::new(),
    };
    map.remove("title");
    // Some providers want `properties` even when empty.
    map.entry("properties")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    (description, map.into_iter().collect())
}

/// Strips formats, defaults and nullable types from `schema` and
/// unwraps its descriptions.
fn plain(schema: &mut Value) {
    let Value::Object(map) = schema else {
        return;
    };
    map.remove("format");
    map.remove("default");
    if let Some(Value::Array(types)) = map.get("type")
        && let [kind] = types
            .iter()
            .filter(|kind| kind.as_str() != Some("null"))
            .collect::<Vec<_>>()[..]
    {
        let kind = kind.clone();
        map.insert("type".into(), kind);
    }
    if let Some(Value::String(text)) = map.get_mut("description") {
        *text = unwrapped(text);
    }
    if let Some(Value::Object(properties)) = map.get_mut("properties")
    {
        properties.values_mut().for_each(plain);
    }
    if let Some(items) = map.get_mut("items") {
        plain(items);
    }
}

fn unwrapped(text: &str) -> String {
    text.split("\n\n")
        .map(|paragraph| {
            paragraph.split('\n').collect::<Vec<_>>().join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(tool: Society) -> Vec<String> {
        let mut fields = agent_fields(tool);
        fields.sort();
        fields
    }

    #[test]
    fn the_arguments_that_name_an_agent_are_found_by_tool() {
        assert_eq!(fields(Society::SetPermissions), ["agent"]);
        assert_eq!(fields(Society::EndAgent), ["agent"]);
        assert_eq!(
            fields(Society::MergeAgents),
            ["absorbed", "into"]
        );
        assert!(fields(Society::ReadAgents).is_empty());
        assert_eq!(fields(Society::Notify), ["to"]);
        assert_eq!(fields(Society::Request), ["to"]);
        assert_eq!(
            fields(Society::ReparentAgent),
            ["agent", "under"]
        );
        assert_eq!(fields(Society::AddAgent), ["under"]);
        assert_eq!(fields(Society::Adopt), ["agent"]);
        assert_eq!(fields(Society::EraseAgent), ["agent"]);
        assert_eq!(fields(Society::RestoreAgent), ["agent"]);
        assert!(fields(Society::StartWorker).is_empty());
        assert!(fields(Society::RequestChief).is_empty());
    }
}
