//! A chief's, or a parent's, answer to what waits (H11, H48).

use anyhow::Result;
use hamlet_protocol::client::{Choice, Permission, Pick};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, WaitId};

use super::held;
use crate::app::follow_up::WakeHeldCall;
use crate::conversations::{
    self, Conversation, chats, inputs, questions, tasks,
};
use crate::core::Core;
use crate::realm::change::Change;
use crate::realm::settings::EffectiveSettings;
use crate::society::oversight::gate::{self, TurnGate};
use crate::society::oversight::{
    self, Danger, Ruling, Wait, WaitKind,
};
use crate::society::rejection::Rejection;
use crate::society::{addresses, authority};

/// The fault in a choice that cannot answer a wait so.
#[derive(Debug, thiserror::Error)]
enum Unanswerable {
    #[error("That cannot be answered that way; answer with {0}.")]
    NotThatWay(String),
    #[error("Only a chief answers this wait.")]
    ChiefOnly,
    #[error("Only a chief can give that for good; answer with {0}.")]
    Lasting(String),
    #[error("Use picks only for a reply, without text.")]
    PicksWithText,
    #[error("This wait does not take structured answers.")]
    NoPicks,
    #[error("Say what to reply.")]
    NoWords,
    #[error("This wait does not take a reply.")]
    NoReply,
    #[error(transparent)]
    Picks(#[from] questions::Unanswered),
}

/// `choices` as the commands that give them: `/allow /deny`.
fn names(choices: &[Choice]) -> String {
    choices
        .iter()
        .map(|choice| format!("/{}", Ruling::of(choice)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words of `choice` on `wait`: a reply's text, or the answer its
/// picks make, checked against what `by` may give.
fn words(
    wait: &Wait,
    choice: &Choice,
    text: &str,
    picks: Option<&[Pick]>,
    by: Actor,
) -> Result<std::result::Result<String, Unanswerable>> {
    let answers = wait.answers()?;
    let allowed = match by {
        Actor::Agent(_) => {
            let may = oversight::parent_choices(wait);
            if answers.contains(choice) && !may.contains(choice) {
                return Ok(Err(if may.is_empty() {
                    Unanswerable::ChiefOnly
                } else if *choice == Choice::Always {
                    Unanswerable::Lasting(names(&may))
                } else {
                    Unanswerable::NotThatWay(names(&may))
                }));
            }
            answers
                .into_iter()
                .filter(|choice| may.contains(choice))
                .collect()
        }
        _ => answers,
    };
    if !allowed.contains(choice) {
        return Ok(Err(if allowed.is_empty() {
            Unanswerable::ChiefOnly
        } else {
            Unanswerable::NotThatWay(names(&allowed))
        }));
    }
    let questions = wait.questions()?;
    if let Some(picks) = picks {
        if *choice != Choice::Reply || !text.is_empty() {
            return Ok(Err(Unanswerable::PicksWithText));
        }
        let Some(questions) = &questions else {
            return Ok(Err(Unanswerable::NoPicks));
        };
        return Ok(
            questions::answer(questions, picks).map_err(Into::into)
        );
    }
    if *choice != Choice::Reply {
        return Ok(Ok(text.into()));
    }
    if text.trim().is_empty() {
        return Ok(Err(Unanswerable::NoWords));
    }
    // A fault is answered in words, which a chief sends as a line
    // and a parent as a reply (H48).
    if wait.kind == WaitKind::Fault {
        return Ok(Ok(text.trim().to_owned()));
    }
    let Some(questions) = &questions else {
        return Ok(Err(Unanswerable::NoReply));
    };
    let words = Pick::Words { text: text.into() };
    if let Err(unanswered) = questions::answer(questions, &[words]) {
        return Ok(Err(unanswered.into()));
    }
    Ok(Ok(format!("{} {}", questions::ANSWERS, text.trim())))
}

/// Withdraws the chief's instruction of `task`, stopping its turn.
fn withdraw(
    cx: &mut Change<'_>,
    conversation: hamlet_store::ids::ConversationId,
    task: hamlet_store::ids::TaskId,
) -> Result<()> {
    let text = tasks::get(cx.db, task)?.text.unwrap_or_default();
    inputs::drop_kept(cx, conversation)?;
    if inputs::is_busy(cx.db, conversation)? {
        conversations::set_cancelling(cx.db, conversation, true)?;
        conversations::set_stopped(cx.db, conversation, true)?;
    }
    tasks::done(cx.db, task, cx.at)?;
    chats::notice(
        cx,
        conversation,
        &format!("The chief withdrew the instruction: {text}"),
    )?;
    Ok(())
}

/// A call a wait held, as its ruling finds it.
struct Ruled {
    call: held::Holding,
    conversation: Conversation,
    /// It reaches the network once let run.
    net: bool,
}

/// The effect of `by`'s `ruling` on `wait` of its own kind.
fn rule_wait(
    cx: &mut Change<'_>,
    env: &EffectiveSettings,
    wait: &Wait,
    ruling: Ruling,
    text: &str,
    by: Actor,
) -> Result<()> {
    // A fault answered in words goes on to the agent's conversation.
    if wait.kind == WaitKind::Fault
        && ruling == Ruling::Reply
        && let Some(agent) = wait.agent
    {
        chats::reply(cx, env, agent, by, text)?;
    }
    // A newcomer gone or let in since stays as it is.
    if wait.kind == WaitKind::Newcomer
        && ruling == Ruling::Welcome
        && let Some(profile) = wait.profile
    {
        let _ = crate::society::hall::welcome(cx, profile, text)?;
    }
    if wait.kind == WaitKind::McpServer
        && let (Some(asked), Some(conversation)) =
            (wait.asked()?, wait.conversation)
    {
        let name = &asked.name;
        let told = if ruling == Ruling::Allow {
            format!(
                "The chief added the MCP server {name}; its tools \
                 begin mcp__{name}__ once it starts."
            )
        } else {
            format!(
                "The chief did not add the MCP server {name}: {}",
                if text.is_empty() {
                    "no reason given"
                } else {
                    text
                }
            )
        };
        chats::notice(cx, conversation, &told)?;
    }
    if wait.kind == WaitKind::Objection {
        super::objections::rule(cx.db, wait.id, ruling, cx.at)?;
        if ruling == Ruling::Withdraw
            && let (Some(task), Some(conversation)) =
                (wait.task, wait.conversation)
        {
            withdraw(cx, conversation, task)?;
        }
    }
    Ok(())
}

/// The lasting grant an `/always` of the network or of running
/// unconfined gives the agent that waited. Only a chief gives one.
fn grant_always(
    cx: &mut Change<'_>,
    wait: &Wait,
    ruling: Ruling,
    by: Actor,
) -> Result<()> {
    let Actor::Chief(chief) = by else {
        return Ok(());
    };
    if ruling == Ruling::Always
        && let (
            Some(danger @ (Danger::Network | Danger::Unconfined)),
            Some(agent),
        ) = (wait.danger, wait.agent)
    {
        let permission = if danger == Danger::Network {
            Permission::Network
        } else {
            Permission::Unconfined
        };
        gate::give(cx.db, agent, &permission, chief, cx.at)?;
    }
    Ok(())
}

/// The effect of `by`'s `ruling` on each call `wait` held.
fn rule_calls(
    cx: &mut Change<'_>,
    wait: &Wait,
    ruling: Ruling,
    by: Actor,
    text: &str,
    ruled: &[Ruled],
) -> Result<()> {
    let mut struck = Vec::new();
    for Ruled {
        call,
        conversation,
        net,
    } in ruled
    {
        if ruling.is_allowing() {
            held::set_net(cx.db, &call.runtime, &call.key, *net)?;
        }
        if ruling == Ruling::Always
            && let Some(danger @ (Danger::Edit | Danger::Command)) =
                wait.danger
        {
            gate::grant_session(cx.db, conversation.id, by, danger)?;
        }
        if ruling == Ruling::Always
            && wait.danger == Some(Danger::Act)
        {
            gate::grant_tool(cx.db, conversation.id, by, &call.tool)?;
        }
        if ruling == Ruling::Deny
            && let Some(danger) = wait.danger
            && !struck.contains(&conversation.id)
        {
            let mut gate = TurnGate::of(
                cx.db,
                conversation.id,
                call.input.as_deref(),
            )?;
            let why = if text.is_empty() {
                "no reason given"
            } else {
                text
            };
            gate.refuse(danger, &wait.about, why);
            gate.keep(cx.db, conversation.id)?;
            struck.push(conversation.id);
        }
    }
    Ok(())
}

/// A wait `by` may answer, with what its ruling needs.
pub(crate) struct Answer {
    wait: Wait,
    /// The words a reply gives, scrubbed of secrets.
    text: String,
    ruling: Ruling,
    ruled: Vec<Ruled>,
}

/// Checks `by`'s `choice` on the open wait `id`: that it is `by`'s
/// to answer and may be answered so, the wait, its ruling and the
/// words a reply gives.
fn checked(
    db: &mut Db,
    by: Actor,
    id: &str,
    choice: &Choice,
    text: &str,
    picks: Option<&[Pick]>,
) -> Result<std::result::Result<(Wait, Ruling, String), Rejection>> {
    let Ok(number) = id.trim().trim_start_matches('#').parse::<i64>()
    else {
        return Ok(Err(Rejection::NoWait));
    };
    let Some(wait) =
        oversight::find(db, WaitId(number))?.filter(|wait| wait.open)
    else {
        return Ok(Err(Rejection::NoWait));
    };
    match by {
        Actor::Chief(_) => {
            if let Some(agent) = wait.agent
                && let Err(rejection) =
                    authority::reaches(db, by, agent)?
            {
                return Ok(Err(rejection));
            }
        }
        Actor::Agent(actor) => {
            if !authority::is_parent(db, by)? {
                return Ok(Err(Rejection::NotAParent));
            }
            if !authority::may_answer(db, by, wait.agent)? {
                let rejection = if wait.agent == Some(actor) {
                    Rejection::OwnWait
                } else {
                    let name = match wait.agent {
                        Some(agent) => addresses::name_of(db, agent)?,
                        None => "the realm".into(),
                    };
                    Rejection::NotYourWait { name }
                };
                return Ok(Err(rejection));
            }
        }
        Actor::Realm => {}
    }
    let text = match words(&wait, choice, text, picks, by)? {
        Ok(text) => text,
        Err(why) => {
            return Ok(Err(Rejection::WaitUnanswerable {
                why: why.to_string(),
            }));
        }
    };
    Ok(Ok((wait, Ruling::of(choice), text)))
}

/// The calls `wait` holds, each with its conversation and whether
/// it reaches the network once `ruling` lets it run.
fn held_calls(
    db: &mut Db,
    allow_net: bool,
    wait: &Wait,
    ruling: Ruling,
) -> Result<Vec<Ruled>> {
    let mut ruled = Vec::new();
    for call in held::holding(db, wait.id)? {
        let conversation = conversations::get(db, call.conversation)?;
        let net = ruling.is_allowing()
            && match wait.danger {
                Some(Danger::Network) => true,
                Some(Danger::Edit | Danger::Command) => {
                    allow_net
                        || gate::has_grant(
                            db,
                            conversation.agent,
                            &Permission::Network,
                        )?
                }
                _ => false,
            };
        ruled.push(Ruled {
            call,
            conversation,
            net,
        });
    }
    Ok(ruled)
}

/// Applies `answer` by `by` in `cx` with `env`; false when another
/// settled its wait first.
pub(crate) fn apply_answer(
    cx: &mut Change<'_>,
    env: &EffectiveSettings,
    answer: &Answer,
    by: Actor,
) -> Result<bool> {
    let Answer {
        wait,
        text,
        ruling,
        ruled,
    } = answer;
    if !oversight::settle(cx, wait.id, *ruling, text, by)? {
        return Ok(false);
    }
    rule_wait(cx, env, wait, *ruling, text, by)?;
    grant_always(cx, wait, *ruling, by)?;
    rule_calls(cx, wait, *ruling, by, text, ruled)?;
    Ok(true)
}

/// The words an answer gives: `Answered /<ruling>: <line>`.
fn words_of(
    db: &mut Db,
    wait: &Wait,
    ruling: Ruling,
) -> Result<String> {
    let by = match wait.agent {
        Some(agent) => addresses::name_of(db, agent)?,
        None => "the realm".into(),
    };
    Ok(format!(
        "Answered /{ruling}: {}",
        oversight::line(wait, &by, 80)
    ))
}

impl Core<'_, '_> {
    /// A chief's `choice` on the wait `id`, in the words a reply
    /// gives.
    pub(crate) fn answer_wait(
        &mut self,
        id: &str,
        choice: &Choice,
        text: Option<&str>,
        picks: Option<&[Pick]>,
    ) -> Result<std::result::Result<String, Rejection>> {
        let chief = self.realm.chief();
        let by = Actor::Chief(chief);
        let (answer, words) =
            match self.prepare_answer(by, id, choice, text, picks)? {
                Ok(found) => found,
                Err(rejection) => return Ok(Err(rejection)),
            };
        let settled = self.change(by, |cx, env| {
            apply_answer(cx, env, &answer, by)
        })?;
        if !settled {
            return Ok(Err(Rejection::NoWait));
        }
        self.after_answer(&answer)?;
        Ok(Ok(words))
    }

    /// Checks `by`'s `choice` on the wait `id` and gathers what
    /// answering it needs: the answer and the words of its reply.
    pub(crate) fn prepare_answer(
        &mut self,
        by: Actor,
        id: &str,
        choice: &Choice,
        text: Option<&str>,
        picks: Option<&[Pick]>,
    ) -> Result<std::result::Result<(Answer, String), Rejection>>
    {
        let checked = {
            let db = self.realm.store().connection();
            checked(db, by, id, choice, text.unwrap_or(""), picks)?
        };
        let (wait, ruling, text) = match checked {
            Ok(found) => found,
            Err(rejection) => return Ok(Err(rejection)),
        };
        let text =
            self.credentials.scrub_text(&text).trim().to_owned();
        // The server is added before the wait is settled, so a chief
        // can answer again when it cannot be.
        if wait.kind == WaitKind::McpServer
            && ruling == Ruling::Allow
            && let Some(asked) = wait.asked()?
            && let Err(rejection) = self.add_asked(&asked)
        {
            return Ok(Err(rejection));
        }
        let allow_net = self.env.settings.allow_net;
        let (ruled, words) = {
            let db = self.realm.store().connection();
            let ruled = held_calls(db, allow_net, &wait, ruling)?;
            let words = words_of(db, &wait, ruling)?;
            (ruled, words)
        };
        let answer = Answer {
            wait,
            text,
            ruling,
            ruled,
        };
        Ok(Ok((answer, words)))
    }

    /// Wakes what `answer` ruled on, once its change is kept.
    pub(crate) fn after_answer(
        &mut self,
        answer: &Answer,
    ) -> Result<()> {
        for ruled in &answer.ruled {
            self.wake_call(&ruled.call.runtime, &ruled.call.key);
        }
        if answer.wait.kind == WaitKind::Objection {
            if let (Some(task), Some(conversation)) =
                (answer.wait.task, answer.wait.conversation)
            {
                let db = self.realm.store().connection();
                let runtime =
                    conversations::get(db, conversation)?.runtime;
                self.wake_call(
                    &runtime,
                    &super::reviews::hold_key(task),
                );
            }
            // What the objection held may go to its runtime now.
            self.changed.runtime_answered = true;
        }
        Ok(())
    }

    /// Tells the runtime of a held call that its wait was answered,
    /// so a repeated request may get further, once the input's
    /// changes are sent.
    pub(crate) fn wake_call(&mut self, runtime: &str, key: &str) {
        self.wakes.write(WakeHeldCall {
            runtime: runtime.to_owned(),
            key: key.to_owned(),
        });
    }
}

#[cfg(test)]
mod tests {
    use diesel::prelude::*;
    use hamlet_protocol::client::{
        Offer, Permission, Question, Questions,
    };
    use hamlet_store::ids::{AgentId, ConversationId, WaitId};
    use hamlet_store::schema::{
        conversation, permission_grant, runtime, session_grant,
        session_tool_grant, tool_call, wait as wait_rows,
    };

    use super::*;
    use crate::calls::society::waits;
    use crate::realm::change::{done, reject};
    use crate::realm::settings::{Overrides, Settings};
    use crate::society::hamlet_agents::NewAgent;
    use crate::society::oversight::gate;
    use crate::society::workers::{self, Start, Starter};
    use crate::testing::Realm;

    /// The settings a test realm runs with.
    fn env() -> EffectiveSettings {
        EffectiveSettings {
            settings: Settings::default(),
            overrides: Overrides {
                faux: true,
                ..Overrides::default()
            },
        }
    }

    /// Raises an open wait of `agent`, or of the realm when none, as
    /// the realm.
    fn raised(
        realm: &mut Realm,
        kind: WaitKind,
        danger: Option<Danger>,
        agent: Option<AgentId>,
        answers: Vec<Choice>,
        questions: Option<Questions>,
        conversation: Option<ConversationId>,
    ) -> WaitId {
        let about = format!("a {kind} wait");
        realm
            .by(Actor::Realm, |cx| {
                let Some(agent) = agent else {
                    let id = diesel::insert_into(wait_rows::table)
                        .values((
                            wait_rows::kind.eq(kind),
                            wait_rows::danger.eq(danger),
                            wait_rows::about.eq(&about),
                            wait_rows::answers
                                .eq(serde_json::to_string(&answers)?),
                            wait_rows::questions.eq(questions
                                .as_ref()
                                .map(serde_json::to_string)
                                .transpose()?),
                            wait_rows::since.eq(cx.at),
                        ))
                        .returning(wait_rows::id)
                        .get_result(cx.db)?;
                    return Ok(Ok(id));
                };
                let id = oversight::raise(
                    cx,
                    oversight::Raise {
                        kind,
                        danger,
                        agent,
                        profile: None,
                        conversation,
                        task: None,
                        about,
                        change: None,
                        answers,
                        questions,
                        setup: None,
                        server: None,
                        overview: None,
                    },
                )?;
                Ok(Ok(id))
            })
            .unwrap()
    }

    /// A fault wait of `agent`, with the answers the server gives it.
    fn fault(realm: &mut Realm, agent: AgentId) -> WaitId {
        raised(
            realm,
            WaitKind::Fault,
            None,
            Some(agent),
            vec![Choice::Reply, Choice::Dismiss],
            None,
            None,
        )
    }

    /// An approval of `danger` for `agent`, in `conversation` when
    /// its held call matters.
    fn approval(
        realm: &mut Realm,
        danger: Danger,
        agent: AgentId,
        conversation: Option<ConversationId>,
    ) -> WaitId {
        raised(
            realm,
            WaitKind::Approval,
            Some(danger),
            Some(agent),
            danger.answers(),
            None,
            conversation,
        )
    }

    /// The one question `agent` put to the chief.
    fn question(realm: &mut Realm, agent: AgentId) -> WaitId {
        let put = Questions {
            message: "Which?".into(),
            questions: vec![Question {
                description: String::new(),
                options: vec![Offer {
                    description: String::new(),
                    title: "A".into(),
                }],
                question: "Which one?".into(),
                text_input: true,
            }],
        };
        raised(
            realm,
            WaitKind::Question,
            None,
            Some(agent),
            vec![Choice::Reply, Choice::Dismiss],
            Some(put),
            None,
        )
    }

    /// A chat of `agent` with the id `id`.
    fn chat(
        realm: &mut Realm,
        agent: AgentId,
        id: i64,
    ) -> ConversationId {
        let id = ConversationId(id);
        realm
            .by(Actor::Realm, |cx| {
                diesel::insert_into(runtime::table)
                    .values((
                        runtime::id.eq(format!("rt{id}")),
                        runtime::harness.eq("pi"),
                    ))
                    .execute(cx.db)?;
                diesel::insert_into(conversation::table)
                    .values((
                        conversation::id.eq(id),
                        conversation::agent.eq(agent),
                        conversation::kind.eq("chat"),
                        conversation::runtime.eq(format!("rt{id}")),
                        conversation::model.eq("{}"),
                        conversation::made.eq(cx.at),
                    ))
                    .execute(cx.db)?;
                chats::set(cx.db, agent, id)?;
                Ok(Ok(id))
            })
            .unwrap()
    }

    /// The call `tool` held on the wait `on` in `conversation`.
    fn held_call(
        realm: &mut Realm,
        on: WaitId,
        conversation: ConversationId,
        tool: &str,
    ) {
        realm
            .by(Actor::Realm, |cx| {
                diesel::insert_into(tool_call::table)
                    .values((
                        tool_call::runtime
                            .eq(format!("rt{conversation}")),
                        tool_call::key.eq(format!("k{}", on.0)),
                        tool_call::conversation.eq(conversation),
                        tool_call::digest.eq(Vec::<u8>::new()),
                        tool_call::tool.eq(tool),
                        tool_call::wait.eq(Some(on)),
                    ))
                    .execute(cx.db)?;
                Ok(Ok(()))
            })
            .unwrap();
    }

    /// `by`'s answer to `on` with `choice` and `text`, as the
    /// server applies it, with no call of the answer tool.
    fn answer(
        realm: &mut Realm,
        by: Actor,
        on: WaitId,
        choice: Choice,
        text: &str,
    ) -> Result<String, Rejection> {
        let id = on.to_string();
        realm.by(by, |cx| {
            let (wait, ruling, text) =
                done!(checked(cx.db, by, &id, &choice, text, None));
            let ruled = held_calls(cx.db, false, &wait, ruling)?;
            let answer = Answer {
                wait,
                text,
                ruling,
                ruled,
            };
            if !apply_answer(cx, &env(), &answer, by)? {
                reject!(Rejection::NoWait);
            }
            Ok(Ok(words_of(cx.db, &answer.wait, ruling)?))
        })
    }

    /// The wait `id`, as it is kept.
    fn kept_wait(realm: &mut Realm, id: WaitId) -> Wait {
        oversight::find(realm.db(), id).unwrap().unwrap()
    }

    /// The words `read_waits` returns to `by`.
    fn read(
        realm: &mut Realm,
        by: Actor,
    ) -> Result<String, Rejection> {
        waits::read(realm.db(), by).unwrap()
    }

    /// A hamlet of `docs` led by ada, with bob under ada, kit under
    /// bob and a worker of bob, and another hamlet `ops` led by eve,
    /// with fay under eve.
    struct Tree {
        realm: Realm,
        docs: NewAgent,
        bob: NewAgent,
        kit: NewAgent,
        worker: AgentId,
        ops: NewAgent,
        fay: NewAgent,
    }

    fn tree() -> Tree {
        let mut realm = Realm::new();
        let docs = realm.found("docs", "ada");
        let bob = realm.add_agent(&docs, "bob");
        let kit = realm.add_agent(&bob, "kit");
        let ops = realm.found("ops", "eve");
        let fay = realm.add_agent(&ops, "fay");
        let worker = realm
            .by(Actor::Agent(bob.agent), |cx| {
                workers::start(
                    cx,
                    Start {
                        starter: Starter::Agent(bob.agent),
                        hamlet: Some(docs.hamlet.clone()),
                        brief: "Count.".into(),
                        tools: Vec::new(),
                        model: None,
                        waits: false,
                        call: None,
                    },
                )
            })
            .unwrap();
        Tree {
            realm,
            docs,
            bob,
            kit,
            worker,
            ops,
            fay,
        }
    }

    #[test]
    fn a_parent_reads_and_answers_the_waits_of_its_subtree_only() {
        let Tree {
            mut realm,
            docs,
            bob,
            kit,
            worker,
            ops,
            fay,
        } = tree();
        let ada = Actor::Agent(docs.agent);
        let hand = Actor::Agent(realm.hand);
        let chief = Actor::Chief(realm.chief);

        // A wait of kit's is seen by ada, bob and the Hand; not by
        // eve of another hamlet, nor by kit itself, which has no one
        // under it.
        let kits = fault(&mut realm, kit.agent);
        let seen = read(&mut realm, ada).unwrap();
        assert!(seen.contains(&format!("#{kits} fault:")), "{seen}");
        assert!(
            seen.contains("answer with: /reply /dismiss"),
            "{seen}"
        );
        assert!(
            read(&mut realm, Actor::Agent(bob.agent))
                .unwrap()
                .contains(&format!("#{kits}"))
        );
        assert!(
            read(&mut realm, hand)
                .unwrap()
                .contains(&format!("#{kits}"))
        );
        assert_eq!(
            read(&mut realm, Actor::Agent(ops.agent)).unwrap(),
            "Nothing waits for the agents under you."
        );
        assert_eq!(
            read(&mut realm, Actor::Agent(kit.agent)),
            Err(Rejection::NotAParent)
        );

        // A parent sees the waits of the workers its subtree started.
        let worker_wait = fault(&mut realm, worker);
        assert!(
            read(&mut realm, ada)
                .unwrap()
                .contains(&format!("#{worker_wait}"))
        );
        assert!(
            read(&mut realm, Actor::Agent(bob.agent))
                .unwrap()
                .contains(&format!("#{worker_wait}"))
        );
        // A parent dismisses a fault of a child: it closes, and the
        // record says the parent ruled, not a chief.
        let words =
            answer(&mut realm, ada, kits, Choice::Dismiss, "")
                .unwrap();
        assert!(words.starts_with("Answered /dismiss: "), "{words}");
        let done = kept_wait(&mut realm, kits);
        assert!(!done.open);
        assert_eq!(done.how, Some(Ruling::Dismiss));
        assert_eq!(done.by_agent, Some(docs.agent));
        assert_eq!(done.chief, None);
        assert!(done.settled.is_some());
        let db = realm.db();
        let views = oversight::views(db).unwrap();
        assert!(views.iter().all(|view| view.id != kits.to_string()));
        assert!(
            read(&mut realm, ada)
                .unwrap()
                .contains(&format!("#{worker_wait}"))
        );

        // A parent cannot answer a wait outside its subtree, nor its
        // own, nor the realm's; the Hand answers them all.
        let kits_again = fault(&mut realm, kit.agent);
        let eve = Actor::Agent(ops.agent);
        let eve_wait = fault(&mut realm, ops.agent);
        let fays = fault(&mut realm, fay.agent);
        let name = {
            let db = realm.db();
            addresses::name_of(db, kit.agent).unwrap()
        };
        assert_eq!(
            answer(&mut realm, eve, kits_again, Choice::Dismiss, ""),
            Err(Rejection::NotYourWait { name })
        );
        assert!(kept_wait(&mut realm, kits_again).open);
        let name = {
            let db = realm.db();
            addresses::name_of(db, fay.agent).unwrap()
        };
        assert_eq!(
            answer(&mut realm, ada, fays, Choice::Dismiss, ""),
            Err(Rejection::NotYourWait { name })
        );
        assert!(kept_wait(&mut realm, fays).open);
        answer(&mut realm, eve, fays, Choice::Dismiss, "").unwrap();
        assert!(!kept_wait(&mut realm, fays).open);
        let own = fault(&mut realm, docs.agent);
        assert_eq!(
            answer(&mut realm, ada, own, Choice::Dismiss, ""),
            Err(Rejection::OwnWait)
        );
        assert!(kept_wait(&mut realm, own).open);
        let realms = raised(
            &mut realm,
            WaitKind::Fault,
            None,
            None,
            vec![Choice::Reply, Choice::Dismiss],
            None,
            None,
        );
        assert_eq!(
            answer(&mut realm, ada, realms, Choice::Dismiss, ""),
            Err(Rejection::NotYourWait {
                name: "the realm".into()
            })
        );
        assert!(kept_wait(&mut realm, realms).open);
        assert_eq!(
            answer(
                &mut realm,
                Actor::Agent(kit.agent),
                kits_again,
                Choice::Dismiss,
                ""
            ),
            Err(Rejection::NotAParent)
        );
        assert!(kept_wait(&mut realm, kits_again).open);
        assert!(
            read(&mut realm, hand)
                .unwrap()
                .contains(&format!("#{realms}"))
        );
        answer(&mut realm, hand, realms, Choice::Dismiss, "")
            .unwrap();
        assert!(!kept_wait(&mut realm, realms).open);
        answer(&mut realm, hand, eve_wait, Choice::Dismiss, "")
            .unwrap();
        assert!(!kept_wait(&mut realm, eve_wait).open);

        // A chief answers as before, and the record says so.
        answer(&mut realm, chief, kits_again, Choice::Dismiss, "")
            .unwrap();
        let answered = kept_wait(&mut realm, kits_again);
        assert!(!answered.open);
        assert_eq!(answered.chief, Some(realm.chief));
        assert_eq!(answered.by_agent, None);

        // Nothing is left for ada to read.
        answer(&mut realm, ada, worker_wait, Choice::Dismiss, "")
            .unwrap();
        let left = read(&mut realm, ada).unwrap();
        assert_eq!(left, "Nothing waits for the agents under you.");
    }

    #[test]
    fn a_parent_gives_only_what_a_parent_may_and_a_chief_gives_all() {
        let Tree {
            mut realm,
            docs,
            bob,
            kit,
            ..
        } = tree();
        let ada = Actor::Agent(docs.agent);
        let chief = Actor::Chief(realm.chief);
        let _ = kit;

        // Never the network or running unconfined for good: refused
        // in words, the wait stays open and no grant is kept.
        for (danger, permission) in [
            (Danger::Network, Permission::Network),
            (Danger::Unconfined, Permission::Unconfined),
        ] {
            let on = approval(&mut realm, danger, bob.agent, None);
            let refused =
                answer(&mut realm, ada, on, Choice::Always, "");
            assert_eq!(
                refused,
                Err(Rejection::WaitUnanswerable {
                    why: "Only a chief can give that for good; \
                          answer with /allow /deny."
                        .into()
                })
            );
            assert!(kept_wait(&mut realm, on).open);
            assert!(
                !gate::has_grant(realm.db(), bob.agent, &permission)
                    .unwrap()
            );
            let kept = permission_grant::table
                .count()
                .get_result::<i64>(realm.db())
                .unwrap();
            assert_eq!(kept, 0);
            // Once is a parent's to allow.
            answer(&mut realm, ada, on, Choice::Allow, "").unwrap();
            assert!(!kept_wait(&mut realm, on).open);
            assert!(
                !gate::has_grant(realm.db(), bob.agent, &permission)
                    .unwrap()
            );
        }
        // A chief still gives the network for good.
        let on =
            approval(&mut realm, Danger::Network, bob.agent, None);
        answer(&mut realm, chief, on, Choice::Always, "").unwrap();
        assert!(
            gate::has_grant(
                realm.db(),
                bob.agent,
                &Permission::Network
            )
            .unwrap()
        );

        // Always for an edit or a command lasts for the conversation
        // only, and the grant says the parent gave it.
        let conversation = chat(&mut realm, bob.agent, 21);
        let on = approval(
            &mut realm,
            Danger::Edit,
            bob.agent,
            Some(conversation),
        );
        held_call(&mut realm, on, conversation, "write");
        answer(&mut realm, ada, on, Choice::Always, "").unwrap();
        let db = realm.db();
        assert_eq!(
            gate::session_granted(db, conversation).unwrap(),
            (true, false)
        );
        let by = session_grant::table
            .select((session_grant::conversation, session_grant::by))
            .load::<(ConversationId, Actor)>(db)
            .unwrap();
        assert_eq!(by, vec![(conversation, ada)]);

        // The acts of an MCP tool likewise.
        let on = approval(
            &mut realm,
            Danger::Act,
            bob.agent,
            Some(conversation),
        );
        held_call(&mut realm, on, conversation, "mcp__x__y");
        answer(&mut realm, ada, on, Choice::Always, "").unwrap();
        let db = realm.db();
        assert!(
            gate::tool_granted(db, conversation, "mcp__x__y")
                .unwrap()
        );
        let by = session_tool_grant::table
            .select(session_tool_grant::by)
            .load::<Actor>(db)
            .unwrap();
        assert_eq!(by, vec![ada]);

        // A chief's own grant says a chief gave it.
        let on = approval(
            &mut realm,
            Danger::Command,
            bob.agent,
            Some(conversation),
        );
        held_call(&mut realm, on, conversation, "bash");
        answer(&mut realm, chief, on, Choice::Always, "").unwrap();
        let by = session_grant::table
            .select(session_grant::by)
            .load::<Actor>(realm.db())
            .unwrap();
        assert!(by.contains(&chief));

        // An objection, a newcomer and an MCP server are a chief's.
        let objection = raised(
            &mut realm,
            WaitKind::Objection,
            None,
            Some(bob.agent),
            vec![Choice::Go, Choice::Withdraw],
            None,
            None,
        );
        for choice in [Choice::Go, Choice::Withdraw] {
            assert_eq!(
                answer(&mut realm, ada, objection, choice, ""),
                Err(Rejection::WaitUnanswerable {
                    why: "Only a chief answers this wait.".into()
                })
            );
            assert!(kept_wait(&mut realm, objection).open);
        }
        assert_eq!(
            answer(
                &mut realm,
                ada,
                objection,
                Choice::Reply,
                "go on"
            ),
            Err(Rejection::WaitUnanswerable {
                why: "Only a chief answers this wait.".into()
            })
        );
        assert!(kept_wait(&mut realm, objection).open);
        answer(&mut realm, chief, objection, Choice::Go, "").unwrap();
        let done = kept_wait(&mut realm, objection);
        assert_eq!(done.how, Some(Ruling::Go));
        assert_eq!(done.chief, Some(realm.chief));
        let newcomer = raised(
            &mut realm,
            WaitKind::Newcomer,
            None,
            Some(bob.agent),
            vec![Choice::Welcome, Choice::Dismiss],
            None,
            None,
        );
        let server = raised(
            &mut realm,
            WaitKind::McpServer,
            None,
            Some(bob.agent),
            vec![Choice::Allow, Choice::Deny],
            None,
            None,
        );
        for on in [newcomer, server] {
            for choice in
                [Choice::Allow, Choice::Dismiss, Choice::Reply]
            {
                assert_eq!(
                    answer(&mut realm, ada, on, choice, ""),
                    Err(Rejection::WaitUnanswerable {
                        why: "Only a chief answers this wait.".into()
                    })
                );
            }
            assert!(kept_wait(&mut realm, on).open);
        }

        // What waits because it is the chief's own is a chief's too:
        // a reserved act, a send over the cap and a folder.
        for danger in [Danger::Reserved, Danger::Send, Danger::Folder]
        {
            let on = approval(&mut realm, danger, bob.agent, None);
            let refused =
                answer(&mut realm, ada, on, Choice::Allow, "");
            assert_eq!(
                refused,
                Err(Rejection::WaitUnanswerable {
                    why: "Only a chief answers this wait.".into()
                })
            );
            assert!(kept_wait(&mut realm, on).open);
            answer(&mut realm, chief, on, Choice::Allow, "").unwrap();
            assert!(!kept_wait(&mut realm, on).open);
        }
    }

    #[test]
    fn a_parent_answers_a_question_with_words_or_picks_only_by_reply()
    {
        let Tree {
            mut realm,
            docs,
            bob,
            ..
        } = tree();
        let ada = Actor::Agent(docs.agent);
        let on = question(&mut realm, bob.agent);

        // The listing offers a parent /reply alone.
        let seen = read(&mut realm, ada).unwrap();
        assert!(seen.contains("question:"), "{seen}");
        assert!(seen.contains("answer with: /reply"), "{seen}");
        assert!(!seen.contains("/dismiss"), "{seen}");

        // Not /dismiss, though a chief may dismiss a question.
        assert_eq!(
            answer(&mut realm, ada, on, Choice::Dismiss, ""),
            Err(Rejection::WaitUnanswerable {
                why: "That cannot be answered that way; answer with \
                      /reply."
                    .into()
            })
        );
        assert!(kept_wait(&mut realm, on).open);
        answer(&mut realm, ada, on, Choice::Reply, "B").unwrap();
        let done = kept_wait(&mut realm, on);
        assert_eq!(done.by_agent, Some(docs.agent));
        assert!(done.text.unwrap().contains("B"));

        // With picks.
        let on = question(&mut realm, bob.agent);
        let picks = [Pick::Offer { index: 0 }];
        let id = on.to_string();
        realm
            .by(ada, |cx| {
                let (wait, ruling, text) = done!(checked(
                    cx.db,
                    ada,
                    &id,
                    &Choice::Reply,
                    "",
                    Some(&picks)
                ));
                let ruled = held_calls(cx.db, false, &wait, ruling)?;
                let answer = Answer {
                    wait,
                    text,
                    ruling,
                    ruled,
                };
                apply_answer(cx, &env(), &answer, ada)?;
                Ok(Ok(()))
            })
            .unwrap();
        let done = kept_wait(&mut realm, on);
        assert!(done.text.unwrap().contains("A"));
    }

    /// The turns `conversation` is owed, in order.
    fn owed(
        realm: &mut Realm,
        conversation: ConversationId,
    ) -> Vec<inputs::Input> {
        inputs::owed(
            realm.db(),
            conversation,
            inputs::Resend::Nothing,
            |_| false,
        )
        .unwrap()
        .into_iter()
        .filter(inputs::Input::is_turn)
        .collect()
    }

    #[test]
    fn a_fault_replied_by_a_chief_or_a_parent_goes_on_to_the_agent() {
        let Tree {
            mut realm,
            docs,
            bob,
            ..
        } = tree();
        let ada = Actor::Agent(docs.agent);
        let chief = Actor::Chief(realm.chief);
        let conversation = chat(&mut realm, bob.agent, 31);
        assert!(owed(&mut realm, conversation).is_empty());

        // A chief's reply is a chief's line with its words.
        let on = raised(
            &mut realm,
            WaitKind::Fault,
            None,
            Some(bob.agent),
            vec![Choice::Reply, Choice::Dismiss],
            None,
            Some(conversation),
        );
        let words = answer(
            &mut realm,
            chief,
            on,
            Choice::Reply,
            "Fix the test.",
        )
        .unwrap();
        assert!(words.starts_with("Answered /reply: "), "{words}");
        let done = kept_wait(&mut realm, on);
        assert_eq!(done.how, Some(Ruling::Reply));
        assert_eq!(done.chief, Some(realm.chief));
        assert_eq!(done.by_agent, None);
        assert_eq!(done.text.as_deref(), Some("Fix the test."));
        // The fault no longer shows to a client.
        assert!(
            oversight::views(realm.db())
                .unwrap()
                .iter()
                .all(|view| view.id != on.to_string())
        );
        let got = owed(&mut realm, conversation);
        let [input] = &got[..] else {
            panic!("one turn: {got:?}");
        };
        assert_eq!(input.kind, inputs::InputKind::Chief);
        assert_eq!(input.content, "Fix the test.");
        let conversations::marks::Mark::Chief {
            chief: by, text, ..
        } = input.mark().unwrap()
        else {
            panic!("a chief's line");
        };
        let chief_id = realm.chief;
        let chief_name = {
            let db = realm.db();
            crate::society::chiefs::find(db, chief_id)
                .unwrap()
                .unwrap()
                .name
        };
        assert_eq!(by, chief_name);
        assert_eq!(text, "Fix the test.");

        // A parent's reply is headed with its name, and lifts a stop
        // or hold so the agent runs.
        let on = raised(
            &mut realm,
            WaitKind::Fault,
            None,
            Some(bob.agent),
            vec![Choice::Reply, Choice::Dismiss],
            None,
            Some(conversation),
        );
        {
            let db = realm.db();
            conversations::set_stopped(db, conversation, true)
                .unwrap();
            conversations::set_cancelling(db, conversation, true)
                .unwrap();
        }
        realm
            .chief(|cx| {
                conversations::hold(cx, conversation)?;
                Ok(Ok(()))
            })
            .unwrap();
        answer(
            &mut realm,
            ada,
            on,
            Choice::Reply,
            "Here is the fix.",
        )
        .unwrap();
        let done = kept_wait(&mut realm, on);
        assert_eq!(done.how, Some(Ruling::Reply));
        assert_eq!(done.chief, None);
        assert_eq!(done.by_agent, Some(docs.agent));
        assert_eq!(done.text.as_deref(), Some("Here is the fix."));
        assert!(oversight::views(realm.db()).unwrap().is_empty());
        let parent = {
            let db = realm.db();
            addresses::name_of(db, docs.agent).unwrap()
        };
        let got = owed(&mut realm, conversation);
        let [input] = &got[..] else {
            panic!("one turn: {got:?}");
        };
        assert_eq!(
            input.content,
            format!("[A reply from {parent}]\n\nHere is the fix.")
        );
        let conversations::marks::Mark::Reply {
            from,
            author,
            text,
            ..
        } = input.mark().unwrap()
        else {
            panic!("a reply");
        };
        assert_eq!(from, docs.agent);
        assert_eq!(author, parent);
        assert_eq!(text, "Here is the fix.");
        let kept =
            conversations::get(realm.db(), conversation).unwrap();
        assert!(!kept.stopped);
        assert!(!kept.cancelling);
        assert!(!kept.held);
        assert_eq!(
            kept.runs_first.as_deref(),
            Some(input.request.as_str())
        );
    }

    #[test]
    fn a_fault_dismissed_just_clears() {
        let Tree {
            mut realm,
            docs,
            bob,
            ..
        } = tree();
        let ada = Actor::Agent(docs.agent);
        let chief = Actor::Chief(realm.chief);
        let conversation = chat(&mut realm, bob.agent, 32);
        // A reply needs words.
        let on = raised(
            &mut realm,
            WaitKind::Fault,
            None,
            Some(bob.agent),
            vec![Choice::Reply, Choice::Dismiss],
            None,
            Some(conversation),
        );
        assert_eq!(
            answer(&mut realm, ada, on, Choice::Reply, "  "),
            Err(Rejection::WaitUnanswerable {
                why: "Say what to reply.".into()
            })
        );
        assert!(kept_wait(&mut realm, on).open);
        // A parent's dismissal closes it and adds no turn.
        answer(&mut realm, ada, on, Choice::Dismiss, "").unwrap();
        let done = kept_wait(&mut realm, on);
        assert!(!done.open);
        assert_eq!(done.how, Some(Ruling::Dismiss));
        assert_eq!(done.by_agent, Some(docs.agent));
        assert!(oversight::views(realm.db()).unwrap().is_empty());
        assert!(owed(&mut realm, conversation).is_empty());
        // As does a chief's.
        let on = raised(
            &mut realm,
            WaitKind::Fault,
            None,
            Some(bob.agent),
            vec![Choice::Reply, Choice::Dismiss],
            None,
            Some(conversation),
        );
        answer(&mut realm, chief, on, Choice::Dismiss, "").unwrap();
        assert!(!kept_wait(&mut realm, on).open);
        assert!(owed(&mut realm, conversation).is_empty());
    }
}
