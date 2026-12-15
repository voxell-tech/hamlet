use hamlet_store::ids::{Actor, AgentId, ConversationId};
use hamlet_store::schema::tool_call;

use super::*;
use crate::conversations::inputs::{Input, Resend, Status};
use crate::conversations::messages::{self, MessageKind, Send};
use crate::conversations::{briefs, completion};
use crate::realm::settings::{Overrides, Settings};
use crate::society::rejection::Rejection;
use crate::society::workers::{self, Start, Starter};
use crate::testing::Realm;

fn env() -> EffectiveSettings {
    EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    }
}

fn say_to(realm: &mut Realm, agent: AgentId, id: &str) -> Said {
    let (env, chief) = (env(), realm.chief);
    realm
        .chief(|cx| {
            Ok(Ok(say(cx, &env, agent, chief, id, "Go on.")?))
        })
        .unwrap()
}

/// The requests of the turns `conversation` owes.
fn next(
    realm: &mut Realm,
    conversation: ConversationId,
) -> Vec<String> {
    inputs::owed(realm.db(), conversation, Resend::Nothing, |_| false)
        .unwrap()
        .into_iter()
        .filter(Input::is_turn)
        .map(|input| input.request)
        .collect()
}

#[test]
fn a_stop_holds_the_queue_until_a_chiefs_line_runs_first_or_a_resume()
{
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    let waiting = say_to(&mut realm, lead, "r2");
    let conversation = running.conversation;
    let db = realm.db();
    conversations::bound(db, conversation, "c1", "pi", "1").unwrap();
    inputs::admitted(
        db,
        conversation,
        &running.request,
        "s1",
        Status::Placed,
        None,
        None,
    )
    .unwrap();
    let stopped =
        realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    assert_eq!(stopped, 1);
    // A stop before the runtime reports the end does not count twice.
    let again = realm
        .chief(|cx| Ok(Ok(stop(cx, lead, &[conversation])?)))
        .unwrap();
    assert_eq!(again, 0);
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("stopped"),
        None,
    )
    .unwrap();
    assert!(next(&mut realm, conversation).is_empty());
    let after = say_to(&mut realm, lead, "r3");
    assert_eq!(next(&mut realm, conversation), [after.request]);
    realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    assert!(next(&mut realm, conversation).is_empty());
    realm.chief(|cx| Ok(Ok(resume(cx, lead)?))).unwrap();
    assert_eq!(next(&mut realm, conversation), [waiting.request]);
}

/// Starts a turn on the line `said` and has its runtime admit it.
fn run(realm: &mut Realm, said: &Said) {
    let db = realm.db();
    conversations::bound(db, said.conversation, "c1", "pi", "1")
        .unwrap();
    inputs::admitted(
        db,
        said.conversation,
        &said.request,
        "s1",
        Status::Placed,
        None,
        None,
    )
    .unwrap();
}

#[test]
fn a_line_said_during_a_turn_steers_it_in_its_task() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let steer = say_to(&mut realm, lead, "r2");
    assert_eq!(steer.task, running.task);
    assert_eq!(
        next(&mut realm, conversation),
        std::slice::from_ref(&steer.request)
    );
    // Once the runtime queues it, it is not sent again, and it shows
    // as waiting until the runtime places it.
    inputs::admitted(
        realm.db(),
        conversation,
        &steer.request,
        "s2",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    assert!(next(&mut realm, conversation).is_empty());
    assert!(
        inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == steer.request)
    );
    assert!(
        inputs::placed(realm.db(), conversation, &steer.request)
            .unwrap()
    );
    assert!(
        !inputs::placed(realm.db(), conversation, &steer.request)
            .unwrap()
    );
    assert!(
        !inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == steer.request)
    );
    // Its task is answered only when both ended.
    assert!(inputs::task_is_open(realm.db(), running.task).unwrap());
}

#[test]
fn a_line_said_with_no_turn_running_starts_one() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let steer = say_to(&mut realm, lead, "r1");
    assert_eq!(
        next(&mut realm, steer.conversation),
        std::slice::from_ref(&steer.request)
    );
    let line =
        inputs::find(realm.db(), steer.conversation, &steer.request)
            .unwrap()
            .unwrap();
    assert!(!line.steer);
}

#[test]
fn a_line_said_to_a_stopped_turn_is_the_next_turns() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    let steer = say_to(&mut realm, lead, "r2");
    assert_ne!(steer.task, running.task);
    let kept =
        inputs::find(realm.db(), steer.conversation, &steer.request)
            .unwrap()
            .unwrap();
    assert!(!kept.steer);
    inputs::settled(
        realm.db(),
        running.conversation,
        &running.request,
        Status::Unanswered,
        Some("stopped"),
        None,
    )
    .unwrap();
    assert_eq!(
        next(&mut realm, running.conversation),
        [steer.request]
    );
}

/// A chief's line said to `agent`, queued behind its running turn.
fn queue_to(realm: &mut Realm, agent: AgentId, id: &str) -> Said {
    let (env, chief) = (env(), realm.chief);
    realm
        .chief(|cx| {
            Ok(Ok(say_with(
                cx,
                &env,
                agent,
                chief,
                id,
                &Line::words("Later."),
                Delivery {
                    queue: true,
                    defer_compaction: false,
                },
            )?))
        })
        .unwrap()
}

fn steer_now_of(
    realm: &mut Realm,
    agent: AgentId,
    said: &Said,
) -> Result<(), Rejection> {
    let chief = realm.chief;
    let item = format!("{}{}", super::super::QUEUED, said.request);
    realm.chief(|cx| steer_now(cx, agent, chief, &item))
}

#[test]
fn a_queued_line_waits_and_send_now_makes_it_a_steer() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let queued = queue_to(&mut realm, lead, "r2");
    // It has a task of its own and waits for the turn to end.
    assert_ne!(queued.task, running.task);
    assert!(next(&mut realm, conversation).is_empty());
    steer_now_of(&mut realm, lead, &queued).unwrap();
    // Now it is sent into the running turn, and shows as steering.
    assert_eq!(
        next(&mut realm, conversation),
        std::slice::from_ref(&queued.request)
    );
    let shown = inputs::queued(realm.db(), conversation).unwrap();
    assert!(
        shown.iter().any(|i| i.request == queued.request && i.steer)
    );
    // A line already sent in is refused.
    assert!(steer_now_of(&mut realm, lead, &queued).is_err());
}

#[test]
fn send_now_after_the_turn_ended_leaves_the_line_the_next_turn() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let queued = queue_to(&mut realm, lead, "r2");
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Done,
        None,
        None,
    )
    .unwrap();
    steer_now_of(&mut realm, lead, &queued).unwrap();
    assert_eq!(
        next(&mut realm, conversation),
        std::slice::from_ref(&queued.request)
    );
}

#[test]
fn send_now_is_refused_for_a_line_a_stop_holds() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let queued = queue_to(&mut realm, lead, "r2");
    realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    assert!(steer_now_of(&mut realm, lead, &queued).is_err());
    let kept = inputs::find(
        realm.db(),
        queued.conversation,
        &queued.request,
    )
    .unwrap()
    .unwrap();
    assert!(!kept.steer);
}

/// Asks to take back the chief's line `said`, as the window does.
fn withdraw_of(
    realm: &mut Realm,
    agent: AgentId,
    said: &Said,
    sending: &[(ConversationId, String)],
) -> Result<Withdrawal, Rejection> {
    let chief = realm.chief;
    let item = format!("{}{}", super::super::QUEUED, said.request);
    realm.chief(|cx| withdraw(cx, agent, chief, &item, sending))
}

#[test]
fn a_queued_line_is_taken_back_without_its_runtime() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let queued = queue_to(&mut realm, lead, "r2");
    assert_eq!(
        withdraw_of(&mut realm, lead, &queued, &[]),
        Ok(Withdrawal::Dropped)
    );
    assert!(
        !inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == queued.request)
    );
    // Its task, which was its own, is answered.
    assert!(
        tasks::get(realm.db(), queued.task)
            .unwrap()
            .done_at
            .is_some()
    );
    assert!(
        tasks::get(realm.db(), running.task)
            .unwrap()
            .done_at
            .is_none()
    );
    assert_eq!(
        withdraw_of(&mut realm, lead, &queued, &[]),
        Err(Rejection::NotQueued)
    );
}

#[test]
fn a_steer_its_runtime_holds_is_asked_back_from_there() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let steer = say_to(&mut realm, lead, "r2");
    // Sent, and its admission not heard.
    let sending = [(conversation, steer.request.clone())];
    assert_eq!(
        withdraw_of(&mut realm, lead, &steer, &sending),
        Err(Rejection::BeingSent)
    );
    inputs::admitted(
        realm.db(),
        conversation,
        &steer.request,
        "s2",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        withdraw_of(&mut realm, lead, &steer, &[]),
        Ok(Withdrawal::Ask {
            conversation,
            request: steer.request.clone(),
            submission: "s2".into(),
        })
    );
    // Nothing changed until the runtime answers.
    assert!(
        inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == steer.request)
    );
}

#[test]
fn a_steer_placed_before_the_withdrawal_stays_and_is_refused() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let steer = say_to(&mut realm, lead, "r2");
    inputs::admitted(
        realm.db(),
        conversation,
        &steer.request,
        "s2",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    assert!(
        inputs::placed(realm.db(), conversation, &steer.request)
            .unwrap()
    );
    assert_eq!(
        withdraw_of(&mut realm, lead, &steer, &[]),
        Err(Rejection::AlreadyRead)
    );
    // The line that began the turn was read from the start.
    assert_eq!(
        withdraw_of(&mut realm, lead, &running, &[]),
        Err(Rejection::AlreadyRead)
    );
}

#[test]
fn a_steer_taken_back_leaves_its_turn_and_task_as_they_were() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let steer = say_to(&mut realm, lead, "r2");
    inputs::admitted(
        realm.db(),
        conversation,
        &steer.request,
        "s2",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    // What the runtime's answer does.
    assert!(
        inputs::settled(
            realm.db(),
            conversation,
            &steer.request,
            Status::Unanswered,
            Some("withdrawn"),
            None,
        )
        .unwrap()
    );
    let env = env();
    realm
        .chief(|cx| {
            completion::follow(
                cx,
                &env,
                conversation,
                &steer.request,
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    assert!(
        !inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == steer.request)
    );
    // The turn runs on: its task stays open and it did not fail.
    assert!(inputs::task_is_open(realm.db(), running.task).unwrap());
    assert!(
        tasks::get(realm.db(), running.task)
            .unwrap()
            .done_at
            .is_none()
    );
    assert!(
        conversations::get(realm.db(), conversation)
            .unwrap()
            .last
            .is_none()
    );
}

/// A notification from `lead` to `worker` as the call `key`, which
/// steers when `steer`.
fn notify_worker(
    realm: &mut Realm,
    lead: AgentId,
    worker: AgentId,
    key: &str,
    steer: bool,
) -> messages::Message {
    let env = env();
    realm
        .by(Actor::Agent(lead), |cx| {
            let from = current(cx, &env, lead)?;
            let task =
                tasks::mint(cx, Origin::Notice, lead, None, None)?;
            diesel::insert_into(tool_call::table)
                .values((
                    tool_call::runtime.eq("pi"),
                    tool_call::key.eq(key),
                    tool_call::conversation.eq(from),
                    tool_call::digest.eq(Vec::<u8>::new()),
                    tool_call::tool.eq("notify"),
                ))
                .execute(cx.db)?;
            Ok(Ok(messages::send(
                cx,
                &env,
                Send {
                    kind: MessageKind::Notification,
                    runtime: "pi",
                    key,
                    sender: lead,
                    receiver: worker,
                    from,
                    address: "",
                    task,
                    text: "Look in docs/ too.",
                    images: &[],
                    steer,
                },
            )?))
        })
        .unwrap()
}

#[test]
fn a_notification_to_a_workers_running_turn_steers_it() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let env = env();
    let worker = realm
        .chief(|cx| {
            let id = workers::start(
                cx,
                Start {
                    starter: Starter::Agent(lead),
                    hamlet: None,
                    brief: "Count the files".into(),
                    tools: Vec::new(),
                    model: None,
                    waits: false,
                    call: None,
                },
            )?;
            if let Ok(id) = id {
                briefs::give(
                    cx,
                    &env,
                    id,
                    "Count the files",
                    "ada",
                    None,
                )?;
            }
            Ok(id)
        })
        .unwrap();
    let conversation = of(realm.db(), worker).unwrap().unwrap();
    // Before the worker's turn runs, a notification is no steer.
    let early = notify_worker(&mut realm, lead, worker, "k1", true);
    let kept = inputs::find(
        realm.db(),
        conversation,
        early.input.as_ref().unwrap(),
    )
    .unwrap()
    .unwrap();
    assert!(!kept.steer);
    // While it runs, the notification is sent into the turn.
    let brief = inputs::queued(realm.db(), conversation).unwrap()[0]
        .request
        .clone();
    conversations::bound(realm.db(), conversation, "w1", "pi", "1")
        .unwrap();
    inputs::admitted(
        realm.db(),
        conversation,
        &brief,
        "s1",
        Status::Placed,
        None,
        None,
    )
    .unwrap();
    let steered = notify_worker(&mut realm, lead, worker, "k2", true);
    let request = steered.input.unwrap();
    let kept = inputs::find(realm.db(), conversation, &request)
        .unwrap()
        .unwrap();
    assert!(kept.steer);
    assert!(next(&mut realm, conversation).contains(&request));
    // A notification that does not ask to steer waits for the turn.
    let waiting =
        notify_worker(&mut realm, lead, worker, "k3", false);
    let request = waiting.input.unwrap();
    assert!(!next(&mut realm, conversation).contains(&request));
}

#[test]
fn a_failed_request_comes_back_without_a_turn() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let env = env();
    let task = realm
        .by(Actor::Agent(lead), |cx| {
            let from = current(cx, &env, lead)?;
            let task =
                tasks::mint(cx, Origin::Notice, lead, None, None)?;
            diesel::insert_into(tool_call::table)
                .values((
                    tool_call::runtime.eq("pi"),
                    tool_call::key.eq("k1"),
                    tool_call::conversation.eq(from),
                    tool_call::digest.eq(Vec::<u8>::new()),
                    tool_call::tool.eq("request"),
                ))
                .execute(cx.db)?;
            let send = Send {
                kind: MessageKind::Request,
                runtime: "pi",
                key: "k1",
                sender: lead,
                receiver: bo,
                from,
                address: "",
                task,
                text: "Carry on.",
                images: &[],
                steer: false,
            };
            messages::send(cx, &env, send)?;
            Ok(Ok(task))
        })
        .unwrap();
    let repeats = |realm: &mut Realm| {
        messages::repeats(realm.db(), lead, bo, task, "Carry on.")
            .unwrap()
    };
    assert!(repeats(&mut realm));
    let theirs = of(realm.db(), bo).unwrap().unwrap();
    let request = inputs::queued(realm.db(), theirs).unwrap()[0]
        .request
        .clone();
    inputs::settled(
        realm.db(),
        theirs,
        &request,
        Status::Unanswered,
        Some("no_model"),
        None,
    )
    .unwrap();
    realm
        .chief(|cx| {
            completion::follow(cx, &env, theirs, &request)?;
            Ok(Ok(()))
        })
        .unwrap();
    let ours = of(realm.db(), lead).unwrap().unwrap();
    let owed =
        inputs::owed(realm.db(), ours, Resend::Nothing, |_| false)
            .unwrap();
    let [response] = &owed[..] else {
        panic!("one input: {owed:?}");
    };
    assert_eq!(response.kind, InputKind::ErrorResponse);
    assert!(!inputs::is_busy(realm.db(), ours).unwrap());
    // A request that failed may be sent again.
    assert!(!repeats(&mut realm));
}
