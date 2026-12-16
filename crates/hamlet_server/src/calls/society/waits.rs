//! A parent's and the Hand's waits: reading the waits of their
//! subtree and answering them (H48).

use anyhow::Result;
use hamlet_store::Db;
use hamlet_store::ids::Actor;

use super::Call;
use super::args::AnswerWait;
use crate::calls::answer;
use crate::core::Core;
use crate::realm::change::{Done, done, reject};
use crate::society::oversight::{self, Ruling};
use crate::society::rejection::Rejection;
use crate::society::{addresses, authority};

/// The open waits `by` may answer, in words: each one's number, kind,
/// who raised it, what it is about and the answers `by` may give. A
/// parent sees the waits of its subtree; the Hand sees all.
pub(crate) fn read(
    db: &mut Db,
    by: Actor,
) -> Result<std::result::Result<String, Rejection>> {
    let hand = authority::is_hand(db, by)?;
    let Actor::Agent(caller) = by else {
        return Ok(Err(Rejection::NotAParent));
    };
    if !authority::is_parent(db, by)? {
        return Ok(Err(Rejection::NotAParent));
    }
    let scope = if hand {
        Vec::new()
    } else {
        authority::subtree(db, caller)?
    };
    let mut lines = Vec::new();
    for wait in oversight::open(db)? {
        let mine = hand
            || wait.agent.is_some_and(|agent| scope.contains(&agent));
        if !mine {
            continue;
        }
        let by_name = match wait.agent {
            Some(agent) => addresses::name_of(db, agent)?,
            None => "the realm".into(),
        };
        let choices = oversight::choices_for(&wait, by)?;
        let answers = if choices.is_empty() {
            "a chief answers this".into()
        } else {
            let named = choices
                .iter()
                .map(|choice| format!("/{}", Ruling::of(choice)))
                .collect::<Vec<_>>()
                .join(" ");
            format!("answer with: {named}")
        };
        lines.push(format!(
            "- #{} {}: {}\n  {answers}",
            wait.id,
            wait.kind,
            oversight::line(&wait, &by_name, 80)
        ));
    }
    Ok(Ok(if lines.is_empty() {
        if hand {
            "Nothing waits.".into()
        } else {
            "Nothing waits for the agents under you.".into()
        }
    } else {
        lines.join("\n")
    }))
}

impl Core<'_, '_> {
    /// `read_waits`: the open waits of the caller's subtree.
    pub(super) fn read_waits(
        &mut self,
        call: &Call<'_>,
    ) -> Done<String> {
        let by = Actor::Agent(call.conversation.agent);
        let db = self.realm.store().connection();
        Ok(read(db, by)?.map(super::cut))
    }

    /// `answer_wait`: answers one wait of the caller's subtree.
    pub(super) fn answer_wait_tool(
        &mut self,
        call: &Call<'_>,
        args: AnswerWait,
    ) -> Done<String> {
        let AnswerWait {
            id,
            choice,
            text,
            picks,
        } = args;
        let by = Actor::Agent(call.conversation.agent);
        let picks = picks.filter(|picks| !picks.is_empty());
        let (answer, words) = done!(self.prepare_answer(
            by,
            &id,
            &choice,
            Some(&text),
            picks.as_deref(),
        ));
        let made = self.carry(call, |cx, env| {
            if !answer::apply_answer(cx, env, &answer, by)? {
                reject!(Rejection::NoWait);
            }
            Ok(Ok(words))
        })?;
        if made.is_err() {
            return Ok(made);
        }
        self.after_answer(&answer)?;
        Ok(made)
    }
}
