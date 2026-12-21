//! Inputs: what a conversation is given, kept before it is sent and
//! taken in once, in order (S23).

use anyhow::Result;
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_store::Db;
use hamlet_store::ids::{AgentId, ConversationId, TaskId};
use hamlet_store::schema::{conversation, input};
use serde::{Deserialize, Serialize};
use strum::{Display, EnumString, IntoStaticStr};

use super::Kind;
use super::marks::Mark;
use crate::realm::change::Change;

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
pub(crate) enum InputKind {
    Chief,
    Retry,
    Reflection,
    Notice,
    Notification,
    Request,
    Response,
    /// Why a request or a worker has no answer.
    ErrorResponse,
    Errand,
    Worker,
    Dream,
    /// A summary of the conversation's earlier part, asked now.
    Compaction,
    /// What an agent merged into this one said and did.
    Merged,
    /// A watch the agent registered ended: its wake.
    Watch,
}
hamlet_store::named_text!(InputKind);

/// The kinds of input no turn answers.
const NOT_TURNS: [InputKind; 4] = [
    InputKind::Notice,
    InputKind::Merged,
    InputKind::ErrorResponse,
    InputKind::Compaction,
];

impl InputKind {
    /// Whether its turn runs ahead of the others queued.
    fn is_first(self) -> bool {
        matches!(self, Self::Chief | Self::Retry)
    }
}

/// Where an input is on its way to its runtime.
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
pub(crate) enum State {
    Kept,
    Admitted,
    /// Never to be sent: its conversation was stopped first.
    Dropped,
}
hamlet_store::named_text!(State);

/// What its runtime last said of an admitted input.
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
pub(crate) enum Status {
    Queued,
    Placed,
    Done,
    Unanswered,
}
hamlet_store::named_text!(Status);

impl Status {
    pub fn is_ended(self) -> bool {
        matches!(self, Self::Done | Self::Unanswered)
    }
}

#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = input)]
pub(crate) struct Input {
    pub conversation: ConversationId,
    pub request: String,
    pub ordinal: i64,
    pub kind: InputKind,
    pub task: Option<TaskId>,
    pub content: String,
    pub mark: String,
    pub steer: bool,
    pub boundary: bool,
    pub state: State,
    pub submission: Option<String>,
    pub status: Option<Status>,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub followed: bool,
}

impl Input {
    pub fn mark(&self) -> Result<Mark> {
        Ok(serde_json::from_str(&self.mark)?)
    }

    /// Whether it is written into the transcript, unanswered.
    pub fn is_write(&self) -> bool {
        matches!(
            self.kind,
            InputKind::Notice
                | InputKind::Merged
                | InputKind::ErrorResponse
        )
    }

    /// Whether a turn answers it.
    pub fn is_turn(&self) -> bool {
        !NOT_TURNS.contains(&self.kind)
    }

    pub fn is_ended(&self) -> bool {
        self.status.is_some_and(Status::is_ended)
    }
}

/// An input to keep.
#[derive(Clone, Debug)]
pub(crate) struct Keep {
    pub conversation: ConversationId,
    /// The server's id for it, which its kind begins.
    pub request: String,
    pub kind: InputKind,
    pub task: Option<TaskId>,
    pub content: String,
    pub mark: Mark,
    /// Whether it steers a running turn.
    pub steer: bool,
    /// Whether a notice ends a turn's queue in the transcript.
    pub boundary: bool,
}

/// Stores an input last. Returns `false` when its request was kept
/// already.
pub(crate) fn keep(cx: &mut Change<'_>, keep: Keep) -> Result<bool> {
    let ordinal = input::table
        .filter(input::conversation.eq(keep.conversation))
        .select(diesel::dsl::max(input::ordinal))
        .first::<Option<i64>>(cx.db)?
        .map_or(0, |last| last + 1);
    let kept = diesel::insert_into(input::table)
        .values((
            input::conversation.eq(keep.conversation),
            input::request.eq(&keep.request),
            input::ordinal.eq(ordinal),
            input::kind.eq(keep.kind),
            input::task.eq(keep.task),
            input::content.eq(&keep.content),
            input::mark.eq(serde_json::to_string(&keep.mark)?),
            input::steer.eq(keep.steer),
            input::boundary.eq(keep.boundary),
            input::state.eq(State::Kept),
        ))
        .on_conflict_do_nothing()
        .execute(cx.db)?;
    if kept == 1 {
        cx.touched.queues.insert(keep.conversation);
    }
    Ok(kept == 1)
}

pub(crate) fn find(
    db: &mut Db,
    conversation: ConversationId,
    request: &str,
) -> Result<Option<Input>> {
    Ok(input::table
        .find((conversation, request))
        .select(Input::as_select())
        .first(db)
        .optional()?)
}

/// The conversation the instruction of `task` was given in.
pub(crate) fn of_task(
    db: &mut Db,
    task: TaskId,
) -> Result<Option<ConversationId>> {
    Ok(input::table
        .filter(input::task.eq(task))
        .order(input::ordinal)
        .select(input::conversation)
        .first(db)
        .optional()?)
}

/// The input its runtime calls `submission`.
pub(crate) fn by_submission(
    db: &mut Db,
    conversation: ConversationId,
    submission: &str,
) -> Result<Option<Input>> {
    Ok(input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::submission.eq(submission))
        .select(Input::as_select())
        .first(db)
        .optional()?)
}

/// The inputs a runtime is sent again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resend {
    Nothing,
    /// Those it admitted whose end was not heard, so it answers them
    /// again.
    Unended,
}

/// A conversation's hold and the input that runs first.
struct Hold {
    /// No queued turn starts.
    held: bool,
    /// The input that runs before the rest queued.
    first: Option<String>,
}

fn hold_of(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Hold> {
    let (held, first) = conversation::table
        .find(conversation)
        .select((conversation::held, conversation::runs_first))
        .first::<(bool, Option<String>)>(db)?;
    Ok(Hold { held, first })
}

/// What `conversation` is owed, in order: its kept writes, a
/// compaction once no turn runs or is on its way, and at most one
/// turn, which waits for a compaction kept before it (C23).
pub(crate) fn owed(
    db: &mut Db,
    conversation: ConversationId,
    resend: Resend,
    sent: impl Fn(&str) -> bool,
) -> Result<Vec<Input>> {
    let hold = hold_of(db, conversation)?;
    let rows = input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::state.ne(State::Dropped))
        .order(input::ordinal)
        .select(Input::as_select())
        .load::<Input>(db)?;
    // A line the runtime holds in its inbox is waiting for the next
    // boundary, not a turn running now: a turn that fails leaves it
    // there. A runtime that begins again is sent every admitted line
    // whose end was not heard, a line it holds queued too, so it
    // answers it again.
    let admitted = rows
        .iter()
        .filter(|row| {
            row.is_turn()
                && row.state == State::Admitted
                && !row.is_ended()
        })
        .collect::<Vec<_>>();
    let open = admitted
        .iter()
        .filter(|row| row.status != Some(Status::Queued))
        .copied()
        .collect::<Vec<_>>();
    let reconcile = resend == Resend::Unended && !admitted.is_empty();
    let mut owed = rows
        .iter()
        .filter(|row| {
            row.state == State::Kept
                && !row.is_turn()
                && row.kind != InputKind::Compaction
        })
        .cloned()
        .collect::<Vec<_>>();
    let compactions = rows
        .iter()
        .filter(|row| {
            row.state == State::Kept
                && row.kind == InputKind::Compaction
        })
        .collect::<Vec<_>>();
    let waiting = rows
        .iter()
        .filter(|row| row.state == State::Kept && row.is_turn())
        .collect::<Vec<_>>();
    // A compaction the chief asked for is given between turns, never
    // in the middle of one; a stop does not hold it (C23).
    let on_way = waiting.iter().find(|row| sent(&row.request));
    if !reconcile && open.is_empty() && on_way.is_none() {
        owed.extend(compactions.iter().map(|row| (*row).clone()));
    }
    if reconcile {
        owed.extend(admitted.into_iter().cloned());
    }
    if reconcile || !open.is_empty() {
        // A line that steers does not wait for the turn to end: its
        // runtime places it after the call the turn is making.
        if !hold.held {
            owed.extend(
                waiting
                    .iter()
                    .filter(|row| row.steer)
                    .copied()
                    .cloned(),
            );
        }
    } else if let Some(on_way) = on_way {
        owed.push((*on_way).clone());
    } else if !hold.held
        && compactions.is_empty()
        && let Some(next) =
            in_turn_order(waiting, hold.first.as_deref()).first()
    {
        owed.push((*next).clone());
    }
    owed.sort_by_key(|row| row.ordinal);
    Ok(owed)
}

/// `waiting` in the order their turns run: `first`, then a chief's,
/// then the rest as they came.
fn in_turn_order<'a>(
    mut waiting: Vec<&'a Input>,
    first: Option<&str>,
) -> Vec<&'a Input> {
    waiting.sort_by_key(|row| {
        (
            row.kind != InputKind::Compaction,
            Some(row.request.as_str()) != first,
            !row.kind.is_first(),
            row.ordinal,
        )
    });
    waiting
}

/// The inputs of `conversation` that wait for a turn, and the
/// compactions that wait for the turns to end, in the order they run.
pub(crate) fn queued(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Vec<Input>> {
    let first = hold_of(db, conversation)?.first;
    let rows = input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::state.ne(State::Dropped))
        .filter(
            input::status
                .is_null()
                .or(input::status.eq(Status::Queued)),
        )
        .order(input::ordinal)
        .select(Input::as_select())
        .load::<Input>(db)?;
    Ok(in_turn_order(
        rows.iter()
            .filter(|row| {
                row.is_turn() || row.kind == InputKind::Compaction
            })
            .collect(),
        first.as_deref(),
    )
    .into_iter()
    .cloned()
    .collect())
}

/// Takes the kept input `request` out of its queue for good.
pub(crate) fn withdraw(
    cx: &mut Change<'_>,
    conversation: ConversationId,
    request: &str,
) -> Result<()> {
    diesel::update(
        input::table
            .find((conversation, request))
            .filter(input::state.eq(State::Kept)),
    )
    .set(input::state.eq(State::Dropped))
    .execute(cx.db)?;
    cx.touched.queues.insert(conversation);
    Ok(())
}

/// Whether `conversation` runs a turn now: an input its runtime has
/// placed with no end heard.
pub(crate) fn is_running(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<bool> {
    Ok(running(db, conversation)?.is_some())
}

/// The input of the turn `conversation` runs now, if any: one sent
/// its runtime which is placed (or whose placement was not heard
/// yet). A line its runtime holds queued waits for the next boundary
/// and is no turn running, even when the turn it would have steered
/// has ended.
pub(crate) fn running(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Option<Input>> {
    Ok(input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::state.eq(State::Admitted))
        .filter(input::kind.ne_all(NOT_TURNS))
        .filter(
            input::status
                .is_null()
                .or(input::status.eq(Status::Placed)),
        )
        .order(input::ordinal)
        .select(Input::as_select())
        .first(db)
        .optional()?)
}

/// The input whose turn `conversation` runs now, which a chief's line
/// steers.
pub(crate) fn running_turn(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Option<Input>> {
    running(db, conversation)
}

/// Whether `conversation` has a turn input its runtime holds with no
/// end heard: one running, or one it keeps queued in its inbox.
pub(crate) fn sent(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<bool> {
    Ok(input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::state.eq(State::Admitted))
        .filter(input::kind.ne_all(NOT_TURNS))
        .filter(
            input::status.is_null().or(input::status
                .ne(Status::Done)
                .and(input::status.ne(Status::Unanswered))),
        )
        .count()
        .get_result::<i64>(db)?
        > 0)
}

/// The inputs of the turn `conversation` runs now: the one that began
/// it and the lines that steer it.
pub(crate) fn in_turn(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Vec<Input>> {
    Ok(input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::state.ne(State::Dropped))
        .filter(input::kind.ne_all(NOT_TURNS))
        .filter(
            input::state
                .eq(State::Admitted)
                .or(input::steer.eq(true)),
        )
        .filter(
            input::status.is_null().or(input::status
                .ne(Status::Done)
                .and(input::status.ne(Status::Unanswered))),
        )
        .order(input::ordinal)
        .select(Input::as_select())
        .load(db)?)
}

/// Makes the kept input `request` a steer, which `owed` sends into
/// the running turn.
pub(crate) fn steer(
    cx: &mut Change<'_>,
    conversation: ConversationId,
    request: &str,
) -> Result<()> {
    diesel::update(
        input::table
            .find((conversation, request))
            .filter(input::state.eq(State::Kept)),
    )
    .set(input::steer.eq(true))
    .execute(cx.db)?;
    cx.touched.queues.insert(conversation);
    Ok(())
}

/// Whether an input of `task` is neither dropped nor ended.
pub(crate) fn task_is_open(
    db: &mut Db,
    task: TaskId,
) -> Result<bool> {
    Ok(input::table
        .filter(input::task.eq(task))
        .filter(input::state.ne(State::Dropped))
        .filter(input::kind.ne_all(NOT_TURNS))
        .filter(
            input::status.is_null().or(input::status
                .ne(Status::Done)
                .and(input::status.ne(Status::Unanswered))),
        )
        .count()
        .get_result::<i64>(db)?
        > 0)
}

/// Stores that the runtime placed the line `request` in the
/// conversation, so it no longer waits and its turn runs. Returns
/// whether it had not been placed before.
pub(crate) fn placed(
    db: &mut Db,
    conversation: ConversationId,
    request: &str,
) -> Result<bool> {
    Ok(diesel::update(
        input::table
            .find((conversation, request))
            .filter(input::state.ne(State::Dropped))
            .filter(
                input::status
                    .is_null()
                    .or(input::status.eq(Status::Queued)),
            ),
    )
    .set((
        input::state.eq(State::Admitted),
        input::status.eq(Status::Placed),
    ))
    .execute(db)?
        == 1)
}

/// Stores what its runtime said of an input it admitted. Returns
/// whether the input has ended now and had not before.
pub(crate) fn admitted(
    db: &mut Db,
    conversation: ConversationId,
    request: &str,
    submission: &str,
    status: Status,
    reason: Option<&str>,
    detail: Option<&str>,
) -> Result<bool> {
    let Some(kept) = find(db, conversation, request)? else {
        return Ok(false);
    };
    if kept.state == State::Dropped || kept.is_ended() {
        return Ok(false);
    }
    // A line that steers may be placed before its admission is heard.
    let status = match (kept.status, status) {
        (Some(Status::Placed), Status::Queued) => Status::Placed,
        _ => status,
    };
    diesel::update(input::table.find((conversation, request)))
        .set((
            input::state.eq(State::Admitted),
            input::submission.eq(submission),
            input::status.eq(status),
            input::reason.eq(reason),
            input::detail.eq(detail),
        ))
        .execute(db)?;
    Ok(status.is_ended())
}

/// Stores that the input `request` ended. Returns whether it had not
/// ended before.
pub(crate) fn settled(
    db: &mut Db,
    conversation: ConversationId,
    request: &str,
    status: Status,
    reason: Option<&str>,
    detail: Option<&str>,
) -> Result<bool> {
    let Some(kept) = find(db, conversation, request)? else {
        return Ok(false);
    };
    if kept.is_ended() {
        return Ok(false);
    }
    diesel::update(input::table.find((conversation, request)))
        .set((
            input::state.eq(State::Admitted),
            input::status.eq(status),
            input::reason.eq(reason),
            input::detail.eq(detail),
        ))
        .execute(db)?;
    Ok(true)
}

/// Drops every input of `conversation` not admitted yet, returning
/// their requests.
pub(crate) fn drop_kept(
    cx: &mut Change<'_>,
    conversation: ConversationId,
) -> Result<Vec<String>> {
    let requests = input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::state.eq(State::Kept))
        .select(input::request)
        .load::<String>(cx.db)?;
    diesel::update(
        input::table
            .filter(input::conversation.eq(conversation))
            .filter(input::state.eq(State::Kept)),
    )
    .set(input::state.eq(State::Dropped))
    .execute(cx.db)?;
    cx.touched.queues.insert(conversation);
    Ok(requests)
}

/// Whether `conversation` has a turn kept or running.
pub(crate) fn is_busy(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<bool> {
    Ok(open(db, &[conversation])? > 0)
}

/// Whether `agent` has a turn running or on its way. What a stop
/// holds in a conversation waits for a chief, not for a turn, so it
/// does not make the agent busy, and neither does an errand, a
/// background model call made for it (a parent's review of a chief's
/// instruction, a verdict) that is no turn of its own.
pub(crate) fn is_agent_busy(
    db: &mut Db,
    agent: AgentId,
) -> Result<bool> {
    let rows = conversation::table
        .filter(conversation::agent.eq(agent))
        .filter(conversation::kind.ne(Kind::Errand))
        .select((conversation::id, conversation::held))
        .load::<(ConversationId, bool)>(db)?;
    let held = rows
        .iter()
        .filter(|(_, held)| *held)
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let ids = rows.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let waiting = if held.is_empty() {
        0
    } else {
        input::table
            .filter(input::conversation.eq_any(&held))
            .filter(input::state.eq(State::Kept))
            .filter(input::kind.ne_all(NOT_TURNS))
            .filter(input::status.is_null())
            .count()
            .get_result::<i64>(db)?
    };
    Ok(open(db, &ids)? > waiting)
}

/// How many inputs to answer of `conversations` are neither dropped
/// nor ended: the turns kept or running now. A line the runtime holds
/// queued is waiting for the next boundary, not a turn being worked
/// on, so a turn that ended in failure does not keep its agent busy.
fn open(
    db: &mut Db,
    conversations: &[ConversationId],
) -> Result<i64> {
    Ok(input::table
        .filter(input::conversation.eq_any(conversations))
        .filter(input::state.ne(State::Dropped))
        .filter(input::kind.ne_all(NOT_TURNS))
        .filter(
            input::status
                .is_null()
                .or(input::status.eq(Status::Placed)),
        )
        .count()
        .get_result(db)?)
}

/// The inputs that ended and were not followed yet.
pub(crate) fn unfollowed(db: &mut Db) -> Result<Vec<Input>> {
    Ok(input::table
        .filter(input::followed.eq(false))
        .filter(
            input::status
                .eq(Status::Done)
                .or(input::status.eq(Status::Unanswered)),
        )
        .order((input::conversation, input::ordinal))
        .select(Input::as_select())
        .load(db)?)
}

/// Marks the input followed, once. Returns whether it was not before.
pub(crate) fn follow(
    db: &mut Db,
    conversation: ConversationId,
    request: &str,
) -> Result<bool> {
    Ok(diesel::update(
        input::table
            .find((conversation, request))
            .filter(input::followed.eq(false)),
    )
    .set(input::followed.eq(true))
    .execute(db)?
        == 1)
}
