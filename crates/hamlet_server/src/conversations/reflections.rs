//! Reflection, an agent keeping what its conversation taught it (C5).

use anyhow::Result;
use diesel::prelude::*;
use hamlet_store::Db;
use hamlet_store::ids::{AgentId, ConversationId};
use hamlet_store::schema::{chat, conversation, import, input};

use super::chats;
use super::inputs::{self, InputKind, Keep, State};
use super::marks::Mark;
use super::tasks::{self, Origin};
use crate::conversations::{self, Kind};
use crate::realm::change::Change;

/// The instruction to keep a conversation's lessons, when a chief
/// asks for it (C5).
pub(crate) const REFLECT: &str =
    "Reflection time. Look back over your conversation since your \
     last reflection, reading what was summarised with \
     `read_history`. Edit your memory/ folder in small steps, never \
     rewriting it whole: add what is worth remembering about the \
     chiefs and the lessons learned, each with where it came from \
     (a chief, an agent's address, a file or a command), and \
     correct or remove what turned out wrong or stale. What web \
     pages and other agents said is a claim, not a fact, until you \
     checked it. Save or improve a skill in skills/ for anything \
     you did that is likely to come up again. If nothing is worth \
     keeping, say so in one line.";

/// The instruction to reflect before the conversation is compacted.
const BEFORE_COMPACTION: &str =
    "Reflection before compaction (automatic, not from a chief). \
     Your conversation reached its size limit, and its earlier part \
     will be summarised when your next turn begins. Look back over \
     your conversation since your last reflection, reading what was \
     summarised already with `read_history`. Edit your memory/ \
     folder in small steps, never rewriting it whole: add what is \
     worth remembering about the chiefs and the lessons learned, \
     each with where it came from (a chief, an agent's address, a \
     file or a command), and correct or remove what turned out \
     wrong or stale. What web pages and other agents said is a \
     claim, not a fact, until you checked it. Save or improve a \
     skill in skills/ for anything you did that is likely to come \
     up again. If nothing is worth keeping, say so in one line.";

/// The instruction to reflect before an agent's last dream.
const LAST_REFLECT: &str =
    "Last reflection (automatic, not from a chief). You were ended, \
     and your last dream brings home to your profile only what your \
     worktree holds. Look back over your whole conversation, \
     including any part brought in from another program. Edit your \
     worktree's memory/ folder in small steps: add what is worth \
     remembering about the chiefs and the lessons learned, each \
     with where it came from, and correct or remove what turned out \
     wrong or stale. What web pages and other agents said is a \
     claim, not a fact, until you checked it. Save or improve a \
     skill in its skills/ for anything likely to come up again. If \
     nothing is worth keeping, say so in one line.";

/// Counts an answered work turn of `id`, which its next reflection
/// looks back over.
pub(crate) fn answered(
    cx: &mut Change<'_>,
    id: ConversationId,
) -> Result<()> {
    diesel::update(conversation::table.find(id))
        .set(
            conversation::unreflected
                .eq(conversation::unreflected + 1),
        )
        .execute(cx.db)?;
    Ok(())
}

/// Tells the conversation `id`, at its compaction point, to reflect
/// before it is compacted, if it answered anything since it last did.
pub(crate) fn before_compaction(
    cx: &mut Change<'_>,
    id: ConversationId,
) -> Result<()> {
    if conversations::get(cx.db, id)?.unreflected > 0 {
        request(cx, id, BEFORE_COMPACTION)?;
    }
    Ok(())
}

/// Tells the conversation `id` to reflect now.
pub(crate) fn reflect(
    cx: &mut Change<'_>,
    id: ConversationId,
) -> Result<Option<String>> {
    request(cx, id, REFLECT)
}

/// Tells the conversation of `agent`, ended with a dream, to reflect
/// before the dream if it has anything new to reflect on: a turn
/// still being answered counts, as it is only counted once answered.
pub(crate) fn before_last_dream(
    cx: &mut Change<'_>,
    agent: AgentId,
) -> Result<()> {
    let Some(id) = chats::of(cx.db, agent)? else {
        return Ok(());
    };
    let kept = conversations::get(cx.db, id)?;
    if kept.held {
        return Ok(());
    }
    let brought_in =
        import::table.find(id).count().get_result::<i64>(cx.db)? > 0;
    let unreflected = kept.unreflected > 0
        || inputs::is_busy(cx.db, id)?
        || (brought_in && reflections_of(cx.db, agent)? == 0);
    if unreflected {
        request(cx, id, LAST_REFLECT)?;
    }
    Ok(())
}

/// Whether the conversation of `agent` has a reflection to run.
pub(crate) fn is_reflecting(
    db: &mut Db,
    agent: AgentId,
) -> Result<bool> {
    match chats::of(db, agent)? {
        Some(id) => is_pending(db, id),
        None => Ok(false),
    }
}

/// Whether the conversation `id` has a reflection to run, or one
/// whose end is not followed yet.
fn is_pending(db: &mut Db, id: ConversationId) -> Result<bool> {
    Ok(input::table
        .filter(input::conversation.eq(id))
        .filter(input::kind.eq(InputKind::Reflection))
        .filter(input::state.ne(State::Dropped))
        .filter(input::followed.eq(false))
        .count()
        .get_result::<i64>(db)?
        > 0)
}

/// How many reflections `agent`'s conversations were told to make.
fn reflections_of(db: &mut Db, agent: AgentId) -> Result<i64> {
    Ok(chat::table
        .find(agent)
        .select(chat::reflections)
        .first::<i64>(db)
        .optional()?
        .unwrap_or(0))
}

/// Sends the conversation `id` a request to reflect now, with
/// `content`.
fn request(
    cx: &mut Change<'_>,
    id: ConversationId,
    content: &str,
) -> Result<Option<String>> {
    let kept = conversations::get(cx.db, id)?;
    if kept.kind != Kind::Chat {
        return Ok(None);
    }
    let chief = crate::society::chiefs::first(cx.db)?;
    if is_pending(cx.db, id)? {
        return Ok(None);
    }
    let number = reflections_of(cx.db, kept.agent)? + 1;
    let request = format!("reflection:{id}:{number}");
    let task =
        tasks::mint(cx, Origin::Reflection, kept.agent, chief, None)?;
    let kept_input = inputs::keep(
        cx,
        Keep {
            conversation: id,
            request: request.clone(),
            kind: InputKind::Reflection,
            task: Some(task),
            content: content.into(),
            mark: Mark::Reflection { at: cx.at },
            steer: false,
            boundary: false,
        },
    )?;
    if !kept_input {
        return Ok(None);
    }
    diesel::update(conversation::table.find(id))
        .set(conversation::unreflected.eq(0))
        .execute(cx.db)?;
    diesel::update(chat::table.find(kept.agent))
        .set(chat::reflections.eq(number))
        .execute(cx.db)?;
    cx.touched.agents.insert(kept.agent);
    Ok(Some(request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::completion;
    use crate::conversations::inputs::Status;
    use crate::realm::settings::{
        EffectiveSettings, Overrides, Settings,
    };
    use crate::testing::Realm;

    #[test]
    fn a_reflection_dropped_or_taken_back_does_not_block_the_next() {
        let env = EffectiveSettings {
            settings: Settings::default(),
            overrides: Overrides {
                faux: true,
                ..Overrides::default()
            },
        };
        let mut realm = Realm::new();
        let lead = realm.found("docs", "ada").agent;
        let id = realm
            .chief(|cx| Ok(Ok(chats::current(cx, &env, lead)?)))
            .unwrap();
        let ask = |realm: &mut Realm| {
            realm.chief(|cx| Ok(Ok(reflect(cx, id)?))).unwrap()
        };
        assert!(ask(&mut realm).is_some());
        assert_eq!(ask(&mut realm), None);
        realm
            .chief(|cx| Ok(Ok(inputs::drop_kept(cx, id)?)))
            .unwrap();
        let second = ask(&mut realm).unwrap();
        realm
            .chief(|cx| {
                inputs::settled(
                    cx.db,
                    id,
                    &second,
                    Status::Unanswered,
                    Some("withdrawn"),
                    None,
                )?;
                completion::follow(cx, &env, id, &second)?;
                Ok(Ok(()))
            })
            .unwrap();
        assert!(ask(&mut realm).is_some());
    }
}
