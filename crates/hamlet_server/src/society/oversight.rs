//! What waits for a chief (H11, H10, H34).

pub(crate) mod gate;
pub(crate) mod overview;

use anyhow::{Context, Result};
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_protocol::client::{
    self as protocol, Choice, Lasting, Questions, WaitDanger,
    WaitDetail,
};
use hamlet_store::Db;
use hamlet_store::ids::{
    Actor, AgentId, ChiefId, ConversationId, ProfileId, TaskId,
    WaitId,
};
use hamlet_store::schema::wait;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumString, IntoStaticStr};

use crate::conversations::{self, Kind};
use crate::realm::change::Change;
use crate::society::addresses::{self, wire_agent, wire_profile};
use crate::society::oversight::overview::Overview;
use crate::society::{hamlet_agents, workers};

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    AsExpression,
    FromSqlRow,
    IntoStaticStr,
    EnumString,
    Display,
)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
#[diesel(sql_type = Text)]
pub(crate) enum WaitKind {
    /// A call the gate holds for a chief to let run.
    Approval,
    /// A turn that failed, which a chief can only dismiss.
    Fault,
    /// `request_chief`'s questions.
    Question,
    /// An objection to a chief's instruction.
    Objection,
    /// A profile an agent made, waiting at the harbor to be let
    /// into the Hall.
    Newcomer,
    /// An MCP server an agent asks a chief to add (C36).
    McpServer,
}
hamlet_store::named_text!(WaitKind);

/// What an approval would let through.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    AsExpression,
    FromSqlRow,
    IntoStaticStr,
    EnumString,
    Display,
)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
#[diesel(sql_type = Text)]
pub(crate) enum Danger {
    Network,
    Unconfined,
    /// An act a chief keeps for itself (H22), or one of a burst of
    /// ends and merges.
    Reserved,
    /// An edit in a hamlet's folder that the agent's permissions
    /// hold.
    Edit,
    /// A command that the agent's permissions hold.
    Command,
    /// Files sent to another agent, over the cap of one send.
    Send,
    /// A call of an MCP tool that may change something outside the
    /// realm (C36).
    Act,
    /// A folder an agent proposes for its hamlet to work on.
    Folder,
}
hamlet_store::named_text!(Danger);

impl Danger {
    /// The words after the agent's name.
    pub fn says(self) -> &'static str {
        match self {
            Self::Network => "wants to use the internet",
            Self::Unconfined => "wants to run outside the sandbox",
            Self::Reserved => "wants to do what waits for you",
            Self::Edit => "wants to edit",
            Self::Command => "wants to run a command",
            Self::Send => "wants to send files",
            Self::Act => "wants to use a tool",
            Self::Folder => "wants the hamlet to work on a folder",
        }
    }

    /// What `always` lets go: an edit, a command or the acts of one
    /// tool for the rest of the conversation, the network until it is
    /// revoked.
    pub fn lasting(self) -> Option<Lasting> {
        match self {
            Self::Edit | Self::Command | Self::Act => {
                Some(Lasting::Conversation)
            }
            Self::Network | Self::Unconfined => Some(Lasting::Grant),
            Self::Reserved | Self::Send | Self::Folder => None,
        }
    }

    /// The answers a chief may give.
    pub fn answers(self) -> Vec<Choice> {
        match self.lasting() {
            Some(_) => {
                vec![Choice::Allow, Choice::Always, Choice::Deny]
            }
            None => vec![Choice::Allow, Choice::Deny],
        }
    }

    fn wire(self) -> WaitDanger {
        match self {
            Self::Network => WaitDanger::Network,
            Self::Unconfined => WaitDanger::Unconfined,
            Self::Reserved => WaitDanger::Reserved,
            Self::Edit => WaitDanger::Edit,
            Self::Command => WaitDanger::Command,
            Self::Send => WaitDanger::Send,
            Self::Act => WaitDanger::Act,
            Self::Folder => WaitDanger::Folder,
        }
    }
}

/// How a wait ended: a chief's answer, or the agent that raised it
/// gone.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    AsExpression,
    FromSqlRow,
    IntoStaticStr,
    EnumString,
    Display,
)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
#[diesel(sql_type = Text)]
pub(crate) enum Ruling {
    Allow,
    Always,
    Deny,
    Go,
    Withdraw,
    Reply,
    Dismiss,
    /// A newcomer was let into the Hall.
    Welcome,
    /// The turn that raised it was stopped.
    Stopped,
    /// The agent that raised it ended.
    Ended,
    /// A rewind took the turn that raised it back.
    Rewound,
}
hamlet_store::named_text!(Ruling);

impl Ruling {
    pub fn of(choice: &Choice) -> Self {
        match choice {
            Choice::Allow => Self::Allow,
            Choice::Always => Self::Always,
            Choice::Deny => Self::Deny,
            Choice::Go => Self::Go,
            Choice::Withdraw => Self::Withdraw,
            Choice::Reply => Self::Reply,
            Choice::Dismiss => Self::Dismiss,
            Choice::Welcome => Self::Welcome,
        }
    }

    /// Whether the call it rules on runs.
    pub fn is_allowing(self) -> bool {
        matches!(self, Self::Allow | Self::Always | Self::Go)
    }
}

/// The choices a parent, or the Hand, may give `wait` (H48): a
/// fault is dismissed or replied to, a question is answered, and an
/// approval is allowed or denied, and allowed always only for an
/// edit, a command or the acts of a tool, which lasts for the
/// conversation alone. What is a chief's own has none: an objection,
/// a newcomer, an MCP server, a folder proposed, a send over the cap
/// and an act the chief's limits reserve.
pub(crate) fn parent_choices(wait: &Wait) -> Vec<Choice> {
    match (wait.kind, wait.danger) {
        (WaitKind::Fault, _) => vec![Choice::Reply, Choice::Dismiss],
        (WaitKind::Question, _) => vec![Choice::Reply],
        (
            WaitKind::Approval,
            Some(Danger::Network | Danger::Unconfined),
        ) => vec![Choice::Allow, Choice::Deny],
        (
            WaitKind::Approval,
            Some(Danger::Edit | Danger::Command | Danger::Act),
        ) => vec![Choice::Allow, Choice::Always, Choice::Deny],
        _ => Vec::new(),
    }
}

/// The choices `by` may give `wait`: a chief every one it allows, a
/// parent or the Hand only those a parent may give.
pub(crate) fn choices_for(
    wait: &Wait,
    by: Actor,
) -> Result<Vec<Choice>> {
    let answers = wait.answers()?;
    Ok(match by {
        Actor::Agent(_) => {
            let may = parent_choices(wait);
            answers
                .into_iter()
                .filter(|choice| may.contains(choice))
                .collect()
        }
        _ => answers,
    })
}

#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = wait)]
pub(crate) struct Wait {
    pub id: WaitId,
    pub kind: WaitKind,
    pub danger: Option<Danger>,
    pub agent: Option<AgentId>,
    /// The newcomer it is about.
    pub profile: Option<ProfileId>,
    /// The conversation it was raised in.
    pub conversation: Option<ConversationId>,
    pub task: Option<TaskId>,
    pub about: String,
    pub change: Option<String>,
    pub answers: String,
    pub questions: Option<String>,
    pub setup: Option<String>,
    /// The MCP server a `mcp-server` wait requests, as an [`Asked`].
    pub server: Option<String>,
    /// The plain words of an approval, as an [`Overview`].
    pub overview: Option<String>,
    pub since: i64,
    pub asked: i64,
    pub open: bool,
    pub how: Option<Ruling>,
    pub text: Option<String>,
    pub chief: Option<ChiefId>,
    /// The agent that ruled on it, when a parent did.
    pub by_agent: Option<AgentId>,
    pub settled: Option<i64>,
}

impl Wait {
    pub fn answers(&self) -> Result<Vec<Choice>> {
        Ok(serde_json::from_str(&self.answers)?)
    }

    /// The MCP server it requests.
    pub fn asked(&self) -> Result<Option<Asked>> {
        self.server
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(Into::into)
    }

    /// The plain words of an approval; none when it was raised before
    /// they were kept.
    pub fn overview(&self) -> Result<Option<Overview>> {
        self.overview
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(Into::into)
    }

    pub fn questions(&self) -> Result<Option<Questions>> {
        self.questions
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(Into::into)
    }

    /// The line of its text a one-line view quotes: an edit's file,
    /// or an objection's instruction.
    pub fn subject(&self) -> &str {
        let mut lines = self.about.lines();
        match (self.kind, self.danger) {
            (WaitKind::Approval, Some(Danger::Edit)) => {
                lines.next().unwrap_or_default()
            }
            (WaitKind::Objection, _) => {
                lines.nth(1).unwrap_or(&self.about)
            }
            _ => &self.about,
        }
    }
}

/// A wait to raise.
#[derive(Clone, Debug)]
pub(crate) struct Raise {
    pub kind: WaitKind,
    pub danger: Option<Danger>,
    pub agent: AgentId,
    /// The newcomer a `newcomer` wait is about.
    pub profile: Option<ProfileId>,
    pub conversation: Option<ConversationId>,
    pub task: Option<TaskId>,
    pub about: String,
    pub change: Option<String>,
    pub answers: Vec<Choice>,
    pub questions: Option<Questions>,
    /// A cause a chief sets up once for every agent it stops.
    pub setup: Option<protocol::Setup>,
    /// The MCP server a `mcp-server` wait requests.
    pub server: Option<Asked>,
    /// The plain words of an approval.
    pub overview: Option<Overview>,
}

/// An MCP server an agent requests: its name and its entry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Asked {
    pub name: String,
    pub entry: protocol::McpEntry,
}

/// Raises `raise`, or raises again the open wait that is about the
/// same of the same agent.
pub(crate) fn raise(
    cx: &mut Change<'_>,
    raise: Raise,
) -> Result<WaitId> {
    // A server asked for again with another command is another wait.
    let server = raise
        .server
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let same = wait::table
        .filter(wait::open.eq(true))
        .filter(wait::kind.eq(raise.kind))
        .filter(wait::agent.eq(raise.agent))
        .filter(wait::about.eq(&raise.about))
        .filter(wait::danger.is(raise.danger))
        .filter(wait::profile.is(raise.profile))
        .filter(wait::conversation.is(raise.conversation))
        .filter(wait::server.is(&server))
        .select(wait::id)
        .first::<WaitId>(cx.db)
        .optional()?;
    cx.touched.agents.insert(raise.agent);
    if let Some(id) = same {
        diesel::update(wait::table.find(id))
            .set(wait::asked.eq(wait::asked + 1))
            .execute(cx.db)?;
        return Ok(id);
    }
    let questions = raise
        .questions
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    Ok(diesel::insert_into(wait::table)
        .values((
            wait::kind.eq(raise.kind),
            wait::danger.eq(raise.danger),
            wait::agent.eq(raise.agent),
            wait::profile.eq(raise.profile),
            wait::conversation.eq(raise.conversation),
            wait::task.eq(raise.task),
            wait::about.eq(&raise.about),
            wait::change.eq(&raise.change),
            wait::answers.eq(serde_json::to_string(&raise.answers)?),
            wait::questions.eq(questions),
            wait::setup.eq(raise
                .setup
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?),
            wait::server.eq(&server),
            wait::overview.eq(raise
                .overview
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?),
            wait::since.eq(cx.at),
        ))
        .returning(wait::id)
        .get_result(cx.db)?)
}

pub(crate) fn find(db: &mut Db, id: WaitId) -> Result<Option<Wait>> {
    Ok(wait::table
        .find(id)
        .select(Wait::as_select())
        .first(db)
        .optional()?)
}

/// Every wait still open, oldest first.
pub(crate) fn open(db: &mut Db) -> Result<Vec<Wait>> {
    Ok(wait::table
        .filter(wait::open.eq(true))
        .order(wait::id)
        .select(Wait::as_select())
        .load(db)?)
}

/// Ends the open wait `id` as `ruling`, with `by`'s words.
pub(crate) fn settle(
    cx: &mut Change<'_>,
    id: WaitId,
    ruling: Ruling,
    text: &str,
    by: Actor,
) -> Result<bool> {
    let chief = match by {
        Actor::Chief(chief) => Some(chief),
        _ => None,
    };
    let by_agent = match by {
        Actor::Agent(agent) => Some(agent),
        _ => None,
    };
    let ended = diesel::update(
        wait::table.find(id).filter(wait::open.eq(true)),
    )
    .set((
        wait::open.eq(false),
        wait::how.eq(ruling),
        wait::text.eq(text),
        wait::chief.eq(chief),
        wait::by_agent.eq(by_agent),
        wait::settled.eq(cx.at),
    ))
    .execute(cx.db)?;
    if let Some(agent) = wait::table
        .find(id)
        .select(wait::agent)
        .first::<Option<AgentId>>(cx.db)?
    {
        cx.touched.agents.insert(agent);
    }
    Ok(ended == 1)
}

/// Ends every open fault wait of `conversation` as `Reply`, with the
/// words of the line `by` sent that answers it (H48).
pub(crate) fn reply_faults(
    cx: &mut Change<'_>,
    conversation: ConversationId,
    text: &str,
    by: Actor,
) -> Result<()> {
    let open = wait::table
        .filter(wait::open.eq(true))
        .filter(wait::kind.eq(WaitKind::Fault))
        .filter(wait::conversation.eq(conversation))
        .select(wait::id)
        .load::<WaitId>(cx.db)?;
    for id in open {
        settle(cx, id, Ruling::Reply, text, by)?;
    }
    Ok(())
}

/// Ends every open wait `agent` raised, as `ruling` (H34).
pub(crate) fn lapse(
    cx: &mut Change<'_>,
    agent: AgentId,
    ruling: Ruling,
) -> Result<()> {
    let ended = diesel::update(
        wait::table
            .filter(wait::agent.eq(agent))
            .filter(wait::open.eq(true)),
    )
    .set((
        wait::open.eq(false),
        wait::how.eq(ruling),
        wait::settled.eq(cx.at),
    ))
    .execute(cx.db)?;
    if ended > 0 {
        cx.touched.agents.insert(agent);
    }
    Ok(())
}

/// Ends every open wait raised in `conversation`, as `ruling`.
pub(crate) fn lapse_in(
    cx: &mut Change<'_>,
    conversation: ConversationId,
    ruling: Ruling,
) -> Result<()> {
    diesel::update(
        wait::table
            .filter(wait::conversation.eq(conversation))
            .filter(wait::open.eq(true)),
    )
    .set((
        wait::open.eq(false),
        wait::how.eq(ruling),
        wait::settled.eq(cx.at),
    ))
    .execute(cx.db)?;
    Ok(())
}

/// One line for `wait`, quoting at most `most` characters of its
/// subject.
pub(crate) fn line(wait: &Wait, by: &str, most: usize) -> String {
    let subject = clip(wait.subject(), most);
    match (wait.kind, wait.danger) {
        (WaitKind::Approval, Some(danger)) => {
            let says = wait.overview().ok().flatten().map_or_else(
                || danger.says().to_owned(),
                |overview| overview.says,
            );
            format!("{by} {says} `{subject}`")
        }
        (WaitKind::Approval, None) => {
            format!("{by} wants to `{subject}`")
        }
        (WaitKind::Objection, _) => {
            format!("{by} objects: {subject}")
        }
        (WaitKind::Question, _) => {
            format!("{by} has a question: {subject}")
        }
        (WaitKind::Fault, _) => format!("{by} failed: {subject}"),
        (WaitKind::Newcomer, _) => {
            format!("{subject}, whom {by} made, waits at the harbor")
        }
        (WaitKind::McpServer, _) => {
            format!("{by} asks for the MCP server `{subject}`")
        }
    }
}

/// `text` on one line, cut to `most` characters.
fn clip(text: &str, most: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= most {
        return flat;
    }
    let mut cut = flat.chars().take(most).collect::<String>();
    cut.push('…');
    cut
}

/// The open waits as a client sees them.
pub(crate) fn views(db: &mut Db) -> Result<Vec<protocol::Wait>> {
    open(db)?.iter().map(|wait| view(db, wait)).collect()
}

/// Whether the commands of `agent` run outside the sandbox.
fn is_unconfined(db: &mut Db, agent: AgentId) -> Result<bool> {
    // A worker's run as those of the agent that started it.
    let runs_as = workers::find(db, agent)?
        .and_then(|worker| worker.starter)
        .unwrap_or(agent);
    Ok(hamlet_agents::find(db, runs_as)?
        .is_some_and(|agent| agent.access.is_full()))
}

fn view(db: &mut Db, wait: &Wait) -> Result<protocol::Wait> {
    let by = match wait.agent {
        Some(agent) => addresses::address_of(db, agent)?,
        None => "the realm".into(),
    };
    let chat = match wait.conversation {
        Some(id) => {
            let kept = conversations::get(db, id)?;
            (kept.kind == Kind::Chat).then(|| protocol::ChatRef {
                with: wire_agent(kept.agent),
            })
        }
        None => None,
    };
    let answers = wait.answers()?;
    let detail = match wait.kind {
        WaitKind::Approval => {
            let danger = wait.danger.with_context(|| {
                format!("wait {} has no danger", wait.id)
            })?;
            let Overview {
                says,
                reason,
                risk,
                effect,
            } = wait.overview()?.unwrap_or_else(|| Overview {
                says: match danger {
                    // Windows show these with no subject.
                    Danger::Reserved | Danger::Folder => format!(
                        "{}: {}",
                        danger.says(),
                        clip(wait.subject(), 80)
                    ),
                    _ => danger.says().into(),
                },
                reason: None,
                risk: None,
                effect: None,
            });
            WaitDetail::Approval {
                always: danger
                    .lasting()
                    .filter(|_| answers.contains(&Choice::Always)),
                danger: danger.wire(),
                says,
                reason,
                risk,
                effect: match wait.agent {
                    // Its agent has had full access since.
                    Some(agent)
                        if danger == Danger::Command
                            && is_unconfined(db, agent)? =>
                    {
                        None
                    }
                    _ => effect,
                },
            }
        }
        WaitKind::Fault => WaitDetail::Fault {
            setup: wait
                .setup
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
        },
        WaitKind::Question => WaitDetail::Question {
            questions: wait.questions()?.unwrap_or(Questions {
                message: String::new(),
                questions: Vec::new(),
            }),
        },
        WaitKind::Objection => WaitDetail::Objection {},
        WaitKind::Newcomer => WaitDetail::Newcomer {
            profile: wire_profile(wait.profile.with_context(
                || format!("wait {} has no profile", wait.id),
            )?),
        },
        WaitKind::McpServer => {
            let Asked { name, entry } =
                wait.asked()?.with_context(|| {
                    format!("wait {} has no server", wait.id)
                })?;
            WaitDetail::McpServer { name, entry }
        }
    };
    let change = wait
        .change
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .with_context(|| format!("wait {}'s change", wait.id))?;
    Ok(protocol::Wait {
        id: wait.id.to_string(),
        by,
        agent: wait.agent.map(wire_agent),
        about: wait.about.clone(),
        subject: wait.subject().into(),
        change,
        answers,
        since: u64::try_from(wait.since)?,
        asked: u64::try_from(wait.asked)?,
        chat,
        detail,
    })
}
