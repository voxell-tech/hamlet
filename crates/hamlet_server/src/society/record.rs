//! The record: every decision of a chief, the Hand or a parent, with
//! its reason (H17).

use anyhow::Result;
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_store::Db;
use hamlet_store::ids::{
    Actor, AgentId, HamletId, ProfileId, TaskId,
};
use hamlet_store::schema::decision;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use strum::{Display, EnumString, IntoStaticStr};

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
pub(crate) enum DecisionKind {
    Founded,
    NamedHamlet,
    PlacedHamlet,
    RemovedHamlet,
    RestoredHamlet,
    ErasedHamlet,
    Tier,
    Folder,
    Access,
    Limits,
    ProfileMade,
    /// A newcomer let into the Hall.
    Welcomed,
    /// A newcomer, or a profile sent back, kept at the harbor.
    TurnedAway,
    ProfileArchived,
    ProfileRestored,
    ProfileErased,
    ProfileEdited,
    ProfileNamed,
    Tagged,
    Reverted,
    Forked,
    /// A profile of the Hall made of what an agent has become.
    MadeProfile,
    Purged,
    Added,
    Ended,
    Merged,
    Split,
    Restored,
    Erased,
    Seated,
    Reparented,
    Model,
    Tools,
    Allowance,
    Pinned,
    AgentNamed,
    Adopted,
    Purpose,
    /// A chief took back a message another agent sent.
    Withdrew,
    /// A device was paired with the server (S32).
    Paired,
    /// A device was revoked (S33).
    Revoked,
    // Channels are gone; their decisions are kept and read as they
    // were.
    Channel,
    Unchannel,
    ChannelAgreed,
    ChannelRefused,
}
hamlet_store::named_text!(DecisionKind);

/// A decision to keep.
#[derive(Clone, Debug, Default)]
pub(crate) struct Decision {
    pub hamlet: Option<HamletId>,
    pub kind: Option<DecisionKind>,
    pub subject: Option<AgentId>,
    pub other: Option<AgentId>,
    pub profile: Option<ProfileId>,
    pub reason: String,
    pub task: Option<TaskId>,
    pub detail: Option<Value>,
}

impl Decision {
    pub fn new(kind: DecisionKind, reason: &str) -> Self {
        Self {
            kind: Some(kind),
            reason: reason.to_owned(),
            ..Self::default()
        }
    }

    pub fn hamlet(mut self, hamlet: &HamletId) -> Self {
        self.hamlet = Some(hamlet.clone());
        self
    }

    pub fn subject(mut self, agent: AgentId) -> Self {
        self.subject = Some(agent);
        self
    }

    pub fn other(mut self, agent: AgentId) -> Self {
        self.other = Some(agent);
        self
    }

    pub fn profile(mut self, profile: ProfileId) -> Self {
        self.profile = Some(profile);
        self
    }

    pub fn detail(mut self, detail: Value) -> Self {
        self.detail = Some(detail);
        self
    }
}

/// A decision as the record keeps it.
#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = decision)]
pub(crate) struct Kept {
    pub id: i64,
    pub at: i64,
    pub hamlet: Option<HamletId>,
    pub actor: Actor,
    pub kind: DecisionKind,
    pub subject: Option<AgentId>,
    pub other: Option<AgentId>,
    pub profile: Option<ProfileId>,
    pub reason: String,
    pub task: Option<TaskId>,
    pub detail: Option<String>,
}

pub(crate) fn keep(
    cx: &mut Change<'_>,
    decision: Decision,
) -> Result<()> {
    let kind =
        decision.kind.expect("a decision is made with its kind");
    diesel::insert_into(decision::table)
        .values((
            decision::at.eq(cx.at),
            decision::hamlet.eq(&decision.hamlet),
            decision::actor.eq(cx.actor),
            decision::kind.eq(kind),
            decision::subject.eq(decision.subject),
            decision::other.eq(decision.other),
            decision::profile.eq(decision.profile),
            decision::reason.eq(&decision.reason),
            decision::task.eq(decision.task),
            decision::detail
                .eq(decision.detail.map(|d| d.to_string())),
        ))
        .execute(cx.db)?;
    if let Some(hamlet) = decision.hamlet {
        cx.touched.hamlets.insert(hamlet);
    }
    Ok(())
}

/// The decisions of `hamlet` since `since`, oldest first.
pub(crate) fn of_hamlet(
    db: &mut Db,
    hamlet: &HamletId,
    since: i64,
) -> Result<Vec<Kept>> {
    Ok(decision::table
        .filter(decision::hamlet.eq(hamlet))
        .filter(decision::at.ge(since))
        .order(decision::id)
        .select(Kept::as_select())
        .load(db)?)
}

/// How many agents of `hamlet` agents ended or merged away since
/// `since`.
pub(crate) fn removals_by_agents(
    db: &mut Db,
    hamlet: &HamletId,
    since: i64,
) -> Result<i64> {
    Ok(decision::table
        .filter(decision::hamlet.eq(hamlet))
        .filter(decision::at.ge(since))
        .filter(
            decision::kind
                .eq_any([DecisionKind::Ended, DecisionKind::Merged]),
        )
        .filter(decision::actor.like("agent:%"))
        .count()
        .get_result(db)?)
}

/// The decisions of `hamlet` since `since` as lines of words.
pub(crate) fn lines(
    db: &mut Db,
    hamlet: &HamletId,
    since: i64,
) -> Result<String> {
    let mut lines = Vec::new();
    for kept in of_hamlet(db, hamlet, since)? {
        let who = super::addresses::actor_name(db, Some(kept.actor))?;
        let subject = match kept.subject {
            Some(subject) => super::addresses::name_of(db, subject)?,
            None => String::new(),
        };
        let reason = if kept.reason.is_empty() {
            String::new()
        } else {
            format!(": {}", kept.reason)
        };
        lines.push(format!(
            "- {who} {} {subject}{reason}",
            kept.kind.done()
        ));
    }
    Ok(if lines.is_empty() {
        "Nothing is decided yet.".into()
    } else {
        lines.join("\n")
    })
}

impl DecisionKind {
    /// What a decision of this kind did, after who made it.
    pub fn done(self) -> &'static str {
        match self {
            Self::Founded => "founded the hamlet under",
            Self::Added => "added",
            Self::Ended => "ended",
            Self::Merged => "merged",
            Self::Split => "split",
            Self::Restored => "restored",
            Self::Erased => "erased",
            Self::Seated => "gave the office to",
            Self::Reparented => "moved under",
            Self::Model => "chose the model of",
            Self::Access => "changed the permissions of",
            Self::Tools => "changed the tools of",
            Self::Allowance => "set the allowance of",
            Self::Channel => "opened a channel from",
            Self::Unchannel => "closed a channel from",
            Self::ChannelAgreed => "agreed a channel from",
            Self::ChannelRefused => "refused a channel for",
            Self::Pinned => "pinned",
            Self::Adopted => "changed the profile of",
            Self::AgentNamed | Self::ProfileNamed => "renamed",
            Self::Purpose => "changed the purpose of",
            Self::MadeProfile => "made a profile of the Hall of",
            Self::Withdrew => "took back a message to",
            Self::Paired => "paired the device",
            Self::Revoked => "revoked the device",
            _ => "changed",
        }
    }
}
