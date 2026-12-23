use std::time::Instant;

use bevy_ecs::entity::Entity;
use diesel::prelude::*;
use hamlet_protocol::client::{Doing, ServerMessage, State, Update};
use hamlet_protocol::runtime::{self, Block};
use hamlet_store::ids::{Actor, AgentId};
use hamlet_store::schema::{attempt, usage};

use crate::app::clock;
use crate::conversations::{self, chats, items};
use crate::runtimes::Runtime;
use crate::runtimes::handlers::FromRuntime;
use crate::society::addresses::wire_agent;
use crate::society::hamlet_agents::{self, ProfileChoice, Spec};
use crate::society::hamlets::{self, Founding};
use crate::testing::Served;

/// Founds `hamlets` hamlets of `size` agents each, every agent of a
/// profile of its own; returns the agents.
fn society(
    served: &mut Served,
    hamlets: usize,
    size: usize,
) -> Vec<AgentId> {
    let mut core = served.core();
    let chief = core.realm.chief();
    let mut agents = Vec::new();
    for hamlet in 0..hamlets {
        let lead = core
            .attempt(Actor::Chief(chief), |cx, _| {
                hamlets::found(
                    cx,
                    Founding {
                        name: format!("hamlet {hamlet}"),
                        chief,
                        lead: ProfileChoice::Blank {
                            name: format!("lead {hamlet}"),
                            character: "Careful.".into(),
                        },
                        purpose: "Build it".into(),
                    },
                )
            })
            .unwrap()
            .unwrap();
        agents.push(lead.agent);
        for added in 1..size {
            let spec = Spec {
                hamlet: lead.hamlet.clone(),
                parent: Some(lead.agent),
                profile: ProfileChoice::Blank {
                    name: format!("agent {hamlet}.{added}"),
                    character: String::new(),
                },
                purpose: "Help".into(),
                reason: String::new(),
                owner: chief,
            };
            let agent = core
                .attempt(Actor::Chief(chief), |cx, _| {
                    hamlet_agents::add(cx, spec)
                })
                .unwrap()
                .unwrap();
            agents.push(agent.agent);
        }
    }
    served.settle();
    agents
}

/// Binds the chat of each of `agents` to the harness's runtime as
/// `c-<index>`; returns the runtime's entity.
fn bind(served: &mut Served, agents: &[AgentId]) -> Entity {
    let mut core = served.core();
    let mut runtime = None;
    for (index, agent) in agents.iter().enumerate() {
        let conversation = core
            .change(Actor::Realm, |cx, env| {
                chats::current(cx, env, *agent)
            })
            .unwrap();
        let db = core.realm.store().connection();
        conversations::bound(
            db,
            conversation,
            &format!("c-{index}"),
            "pi",
            "1",
        )
        .unwrap();
        runtime = Some(
            conversations::get(db, conversation).unwrap().runtime,
        );
    }
    served.settle();
    let runtime = Runtime::down(runtime.unwrap());
    served.server.app.world_mut().spawn(runtime).id()
}

/// A line of `runtime` saying that conversation `handle` writes
/// `said`.
fn live(
    runtime: Entity,
    handle: &str,
    said: &str,
) -> FromRuntime<runtime::Live> {
    FromRuntime {
        from: runtime,
        message: runtime::Live {
            compacting: false,
            context: None,
            conversation: handle.into(),
            id: format!("live-{handle}"),
            partial: Some(runtime::Partial {
                at: 1,
                blocks: vec![Block::Text { text: said.into() }],
            }),
            pending: 0,
            running: true,
            v: runtime::VERSION,
        },
    }
}

/// The state a client holds once it took in `sent`.
fn held(mut state: Option<State>, sent: &[ServerMessage]) -> State {
    for message in sent {
        match message {
            ServerMessage::State(whole) => {
                state = Some(whole.clone());
            }
            ServerMessage::Change(changes) => {
                let held =
                    state.as_mut().expect("a whole state first");
                for update in &changes.changes {
                    held.apply(update);
                }
                held.epoch = changes.epoch;
                held.revision = changes.revision;
            }
            _ => {}
        }
    }
    state.expect("a whole state")
}

/// The changes among `sent`.
fn updates(sent: &[ServerMessage]) -> Vec<Update> {
    sent.iter()
        .filter_map(|message| match message {
            ServerMessage::Change(changes) => {
                Some(changes.changes.clone())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// Asserts that `held` is `served`'s whole state. How much of a
/// budget's period is gone moves with the clock alone, so a state
/// sent a moment earlier may differ there.
fn assert_whole(mut held: State, served: &mut Served) {
    let whole = served.core().compose().unwrap();
    for (held, whole) in held.hamlets.iter_mut().zip(&whole.hamlets) {
        held.budget.gone = whole.budget.gone;
    }
    assert_eq!(held, whole);
}

#[tokio::test]
async fn a_line_of_one_agent_sends_only_that_agent() {
    let mut served = Served::new();
    let agents = society(&mut served, 2, 3);
    let runtime = bind(&mut served, &agents[..1]);
    let before = held(None, &served.sent());
    served.run(live(runtime, "c-0", "Reading the plan."));
    let sent = served.sent();
    let [Update::Agent { agent }] = &updates(&sent)[..] else {
        panic!("one agent's update: {sent:#?}");
    };
    assert_eq!(agent.id, wire_agent(agents[0]));
    assert_eq!(agent.saying.text, "Reading the plan.");
    let after = held(Some(before), &sent);
    assert_whole(after, &mut served);
}

#[tokio::test]
async fn a_kept_call_shows_what_its_agent_does() {
    let mut served = Served::new();
    let agents = society(&mut served, 1, 2);
    let runtime = bind(&mut served, &agents[..1]);
    served.run(live(runtime, "c-0", "Reading the plan."));
    let shown = held(None, &served.sent());
    let item = serde_json::from_value(serde_json::json!({
        "at": 2,
        "blocks": [{
            "type": "call",
            "id": "call-1",
            "name": "read",
            "arguments": {"path": "plan.md"},
        }],
        "entry": "entry-1",
        "kind": "assistant",
        "text": "",
    }))
    .unwrap();
    served.run(FromRuntime {
        from: runtime,
        message: runtime::Kept {
            conversation: "c-0".into(),
            id: "kept-1".into(),
            item,
            v: runtime::VERSION,
        },
    });
    let sent = served.sent();
    let [Update::Agent { agent }] = &updates(&sent)[..] else {
        panic!("one agent's update: {sent:#?}");
    };
    assert_eq!(agent.activity.doing, Doing::ReadFile);
    let after = held(Some(shown), &sent);
    assert_whole(after, &mut served);
}

#[tokio::test]
async fn an_input_that_keeps_a_change_sends_all_it_changed() {
    let mut served = Served::new();
    let agents = society(&mut served, 2, 3);
    let runtime = bind(&mut served, &agents[..2]);
    let mut shown = held(None, &served.sent());
    served.run(live(runtime, "c-0", "Reading the plan."));
    shown = held(Some(shown), &served.sent());
    let mut core = served.core();
    let chief = core.realm.chief();
    let hamlet = hamlets::all(core.realm.store().connection())
        .unwrap()
        .remove(1)
        .id;
    let spec = Spec {
        hamlet,
        parent: Some(agents[3]),
        profile: ProfileChoice::Blank {
            name: "newcomer".into(),
            character: String::new(),
        },
        purpose: "Help".into(),
        reason: String::new(),
        owner: chief,
    };
    let added = core
        .attempt(Actor::Chief(chief), |cx, _| {
            hamlet_agents::add(cx, spec)
        })
        .unwrap()
        .unwrap();
    served.run(live(runtime, "c-1", "Writing the tests."));
    let sent = served.sent();
    let changed = updates(&sent);
    for agent in [agents[1], added.agent] {
        assert!(
            changed.iter().any(|update| matches!(
                update,
                Update::Agent { agent: shown } if shown.id == wire_agent(agent)
            )),
            "{agent:?} in {changed:#?}"
        );
    }
    assert!(
        changed
            .iter()
            .any(|update| matches!(update, Update::Hamlet { .. })),
        "{changed:#?}"
    );
    let after = held(Some(shown), &sent);
    assert_whole(after, &mut served);
}

#[tokio::test]
async fn a_failure_read_into_memory_shows_its_agent_failed() {
    let mut served = Served::new();
    let agents = society(&mut served, 1, 2);
    let mut core = served.core();
    let conversation = core
        .change(Actor::Realm, |cx, env| {
            chats::current(cx, env, agents[1])
        })
        .unwrap();
    let item = serde_json::from_value(serde_json::json!({
        "at": 2,
        "blocks": [{"type": "text", "text": "It broke."}],
        "entry": "entry-1",
        "kind": "assistant",
        "stop": "error",
        "text": "",
    }))
    .unwrap();
    items::keep(core.realm.store().connection(), conversation, &item)
        .unwrap();
    served.settle();
    let shown = held(None, &served.sent());
    // As opening the chat does: read into memory, with no change.
    served.core().live(conversation).unwrap();
    served.settle();
    let sent = served.sent();
    let [Update::Agent { agent }] = &updates(&sent)[..] else {
        panic!("one agent's update: {sent:#?}");
    };
    assert_eq!(agent.id, wire_agent(agents[1]));
    assert!(agent.faulted);
    let after = held(Some(shown), &sent);
    assert_whole(after, &mut served);
}

#[tokio::test]
async fn a_failed_errand_does_not_show_its_agent_failed() {
    let mut served = Served::new();
    let agents = society(&mut served, 1, 2);
    let mut core = served.core();
    let chat = core
        .change(Actor::Realm, |cx, env| {
            chats::current(cx, env, agents[1])
        })
        .unwrap();
    let kept =
        conversations::get(core.realm.store().connection(), chat)
            .unwrap();
    let model = kept.model().unwrap();
    let errand = core
        .change(Actor::Realm, |cx, _| {
            let mut opening = conversations::Begin::new(
                agents[1],
                conversations::Kind::Errand,
            );
            opening.errand = Some((
                "review".into(),
                "review:1".into(),
                "x".into(),
            ));
            conversations::begin(
                cx,
                opening,
                &kept.runtime,
                &model,
                None,
            )
        })
        .unwrap();
    let item = serde_json::from_value(serde_json::json!({
        "at": 2,
        "blocks": [],
        "entry": "entry-1",
        "kind": "assistant",
        "stop": "error",
        "text": "",
    }))
    .unwrap();
    items::keep(core.realm.store().connection(), errand, &item)
        .unwrap();
    // As opening it does: read into memory, with no change.
    served.core().live(errand).unwrap();
    served.settle();
    let sent = served.sent();
    let state = held(None, &sent);
    let agent = state
        .agents
        .iter()
        .find(|agent| agent.id == wire_agent(agents[1]))
        .expect("the agent is shown");
    assert!(
        !agent.faulted,
        "a failed review is no fault of the agent"
    );
}

#[tokio::test]
async fn a_line_after_a_while_sends_what_the_clock_changed() {
    let mut served = Served::new();
    let agents = society(&mut served, 1, 3);
    let lead = agents[0];
    let runtime = bind(&mut served, &agents[2..]);
    let mut core = served.core();
    let hamlet =
        hamlet_agents::get(core.realm.store().connection(), lead)
            .unwrap()
            .hamlet;
    // What the hamlet spent today.
    core.change(Actor::Agent(lead), |cx, env| {
        let from = chats::current(cx, env, lead)?;
        diesel::insert_into(attempt::table)
            .values((
                attempt::runtime.eq("pi"),
                attempt::key.eq("a1"),
                attempt::conversation.eq(from),
                attempt::agent.eq(lead),
                attempt::payer.eq(&hamlet),
                attempt::provider.eq("faux"),
                attempt::model.eq("faux-1"),
                attempt::price.eq("{}"),
                attempt::at.eq(clock::now()),
            ))
            .execute(cx.db)?;
        diesel::insert_into(usage::table)
            .values((
                usage::runtime.eq("pi"),
                usage::key.eq("a1"),
                usage::ordinal.eq(0),
                usage::input.eq(10),
                usage::output.eq(10),
                usage::cache_read.eq(0),
                usage::cache_write.eq(0),
                usage::micros.eq(1_000_000),
                usage::ms.eq(1_000),
                usage::estimated.eq(false),
                usage::detail.eq("{}"),
                usage::at.eq(clock::now()),
            ))
            .execute(cx.db)?;
        Ok(())
    })
    .unwrap();
    served.settle();
    let shown = held(None, &served.sent());
    // Days pass with no input: the spend leaves the budget's period.
    let mut core = served.core();
    diesel::update(usage::table)
        .set(usage::at.eq(clock::now() - clock::days(3)))
        .execute(core.realm.store().connection())
        .unwrap();
    core.clients.composed_at =
        Instant::now().checked_sub(super::FRESH);
    served.run(live(runtime, "c-0", "Still reading."));
    let sent = served.sent();
    assert!(
        updates(&sent)
            .iter()
            .any(|update| matches!(update, Update::Hamlet { .. })),
        "{sent:#?}"
    );
    let after = held(Some(shown), &sent);
    assert_whole(after, &mut served);
}
