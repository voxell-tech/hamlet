//! A parent's review of a chief's instruction to an agent under it
//! (H10).

use anyhow::Result;
use diesel::prelude::*;
use hamlet_store::ids::{Actor, AgentId, TaskId};
use hamlet_store::schema::{objection, wait};

use super::objections::OBJECTING;
use crate::conversations::errands::{self, Errand};
use crate::conversations::marks::Mark;
use crate::conversations::{
    self, Conversation, Kind, inputs, models,
};
use crate::core::Core;
use crate::providers::{FAUX, is_local};
use crate::society::limits::{self, Review};
use crate::society::{addresses, hamlet_agents};

/// The errand a parent's review is.
pub(crate) const REVIEW: &str = "review";

/// The owner of the review of the instruction of `task`.
fn owner(task: TaskId) -> String {
    format!("review:{task}")
}

/// The task whose instruction the review of `owner` is of.
pub(crate) fn task_of(owner: &str) -> Option<TaskId> {
    owner.strip_prefix("review:")?.parse().ok().map(TaskId)
}

/// The key a turn's model call waits under while its instruction is
/// held.
pub(crate) fn hold_key(task: TaskId) -> String {
    format!("task:{task}")
}

impl Core<'_, '_> {
    /// Before a model call of `conversation` in the turn of
    /// `submission`: the parent's review of a chief's instruction,
    /// begun once, and the hold while a chief considers an objection
    /// to it, as its key and words.
    pub(crate) fn before_prompt(
        &mut self,
        conversation: &Conversation,
        submission: Option<&str>,
    ) -> Result<Option<(String, String)>> {
        let Some(submission) = submission else {
            return Ok(None);
        };
        let db = self.realm.store().connection();
        let Some(input) =
            inputs::by_submission(db, conversation.id, submission)?
        else {
            return Ok(None);
        };
        let (Mark::Chief { chief, text, .. }, Some(task)) =
            (input.mark()?, input.task)
        else {
            return Ok(None);
        };
        let open = objection::table
            .inner_join(wait::table)
            .filter(objection::task.eq(task))
            .filter(objection::ruling.is_null())
            .filter(wait::open.eq(true))
            .count()
            .get_result::<i64>(db)?
            > 0;
        if open {
            return Ok(Some((hold_key(task), OBJECTING.into())));
        }
        if conversation.kind != Kind::Chat {
            return Ok(None);
        }
        let Some(agent) =
            hamlet_agents::find(db, conversation.agent)?
        else {
            return Ok(None);
        };
        let Some(parent) = agent.parent else {
            return Ok(None);
        };
        let owner = owner(task);
        let begun =
            conversations::errand(db, REVIEW, &owner)?.is_some();
        if begun || !self.is_reviewing(parent, &agent.hamlet)? {
            return Ok(None);
        }
        let db = self.realm.store().connection();
        let name = addresses::name_of(db, agent.agent)?;
        let parent_name = addresses::name_of(db, parent)?;
        let mut under = Vec::new();
        for each in crate::society::tree::under(db, parent)? {
            let found = hamlet_agents::get(db, each)?;
            under.push(format!(
                "- {}: {}",
                addresses::name_of(db, each)?,
                found.purpose
            ));
        }
        let instructions = format!(
            "You are `{parent_name}`, the parent of `{name}`, added \
             to {}. A chief has just instructed `{name}` directly. \
             The work has begun already, and the chief always \
             decides. If the instruction is a mistake for the work \
             under you, answer `OBJECT: <reason>`. Otherwise answer \
             `PASS`. Most instructions are fine.\n\n# The agents \
             under you\n{}",
            agent.purpose.trim_end_matches('.'),
            under.join("\n")
        );
        let question = format!("{chief} told `{name}`: {text}");
        self.change(Actor::Agent(parent), |cx, env| {
            errands::run(
                cx,
                env,
                Errand {
                    kind: REVIEW,
                    owner: &owner,
                    agent: parent,
                    instructions: &instructions,
                    content: &question,
                    task: Some(task),
                },
            )
        })?;
        Ok(None)
    }

    /// Tells whether `parent` reviews instructions to its agents in
    /// `hamlet`: always, never, or when its model is served from
    /// another machine.
    fn is_reviewing(
        &mut self,
        parent: AgentId,
        hamlet: &hamlet_store::ids::HamletId,
    ) -> Result<bool> {
        let db = self.realm.store().connection();
        Ok(match limits::of(db, hamlet)?.asking.review {
            Review::Always => true,
            Review::Never => false,
            Review::Remote => {
                let choice = models::choose(
                    db,
                    &self.env.settings,
                    &self.env.overrides,
                    parent,
                )?;
                choice.model.provider != FAUX
                    && !is_local(choice.model.base_url.as_deref())
            }
        })
    }
}
