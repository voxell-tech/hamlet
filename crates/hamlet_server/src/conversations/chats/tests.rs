use hamlet_store::ids::{Actor, AgentId, ConversationId};
use hamlet_store::schema::{
    decision, input as input_table, tool_call,
};

use super::*;
use crate::conversations::inputs::{Input, Resend, Status};
use crate::conversations::marks::From;
use crate::conversations::messages::{self, MessageKind, Send};
use crate::conversations::{briefs, completion};
use crate::realm::settings::{Overrides, Settings};
use crate::society::oversight;
use crate::society::record::DecisionKind;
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
                    device: None,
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

/// Everything `conversation` owes its runtime, as (kind, request).
fn owes(
    realm: &mut Realm,
    conversation: ConversationId,
) -> Vec<(InputKind, String)> {
    inputs::owed(realm.db(), conversation, Resend::Nothing, |_| false)
        .unwrap()
        .into_iter()
        .filter(|input| input.kind != InputKind::Notice)
        .map(|input| (input.kind, input.request))
        .collect()
}

fn compact_of(realm: &mut Realm, agent: AgentId) -> bool {
    let env = env();
    realm.chief(|cx| Ok(Ok(compact(cx, &env, agent)?))).unwrap()
}

/// The request of the one compaction `conversation` waits to give.
fn compaction(
    realm: &mut Realm,
    conversation: ConversationId,
) -> String {
    inputs::queued(realm.db(), conversation)
        .unwrap()
        .into_iter()
        .find(|input| input.kind == InputKind::Compaction)
        .unwrap()
        .request
}

#[test]
fn a_compaction_asked_during_a_turn_waits_for_its_end_and_runs_before_the_next_line()
 {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    assert!(compact_of(&mut realm, lead));
    // Waiting, it is shown first among the queued items, and no
    // runtime is sent it meanwhile.
    let request = compaction(&mut realm, conversation);
    assert!(owes(&mut realm, conversation).is_empty());
    // A line queued after it waits behind it.
    let (env, chief) = (env(), realm.chief);
    let later = realm
        .chief(|cx| {
            Ok(Ok(say_with(
                cx,
                &env,
                lead,
                chief,
                "r2",
                &Line::words("Later."),
                Delivery {
                    queue: true,
                    defer_compaction: false,
                    device: None,
                },
            )?))
        })
        .unwrap();
    let shown = inputs::queued(realm.db(), conversation).unwrap();
    assert_eq!(shown[0].request, request);
    assert_eq!(shown[1].request, later.request);
    // Once the turn ends the compaction is given alone, then the
    // line.
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Done,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        owes(&mut realm, conversation),
        [(InputKind::Compaction, request.clone())]
    );
    inputs::admitted(
        realm.db(),
        conversation,
        &request,
        "s2",
        Status::Done,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        owes(&mut realm, conversation),
        [(InputKind::Chief, later.request)]
    );
}

#[test]
fn a_compaction_asked_with_no_turn_running_is_given_at_once() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let said = say_to(&mut realm, lead, "r1");
    run(&mut realm, &said);
    inputs::settled(
        realm.db(),
        said.conversation,
        &said.request,
        Status::Done,
        None,
        None,
    )
    .unwrap();
    assert!(!compact_of(&mut realm, lead));
    let request = compaction(&mut realm, said.conversation);
    assert_eq!(
        owes(&mut realm, said.conversation),
        [(InputKind::Compaction, request)]
    );
}

#[test]
fn a_compaction_runs_after_a_stop_once_the_turn_ended() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    assert!(compact_of(&mut realm, lead));
    let request = compaction(&mut realm, conversation);
    // The turn is still ending: it waits.
    assert!(owes(&mut realm, conversation).is_empty());
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("stopped"),
        None,
    )
    .unwrap();
    // The hold keeps queued lines back, not a compaction.
    assert_eq!(
        owes(&mut realm, conversation),
        [(InputKind::Compaction, request)]
    );
}

#[test]
fn a_queued_compaction_can_be_taken_back() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    compact_of(&mut realm, lead);
    let request = compaction(&mut realm, conversation);
    let chief = realm.chief;
    let item = format!("{}{}", super::super::QUEUED, request);
    realm
        .chief(|cx| withdraw(cx, lead, chief, &item, &[]))
        .unwrap();
    assert!(
        inputs::queued(realm.db(), conversation).unwrap().is_empty()
    );
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Done,
        None,
        None,
    )
    .unwrap();
    assert!(owes(&mut realm, conversation).is_empty());
    // It is not a line a chief can send into the turn.
    assert!(steer_now_of_item(&mut realm, lead, &item).is_err());
}

fn steer_now_of_item(
    realm: &mut Realm,
    agent: AgentId,
    item: &str,
) -> Result<(), Rejection> {
    let chief = realm.chief;
    realm.chief(|cx| steer_now(cx, agent, chief, item))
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
        Ok(Withdrawal::Dropped { wake: Vec::new() })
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

#[test]
fn a_turn_that_fails_leaves_a_line_its_runtime_holds_no_busy_turn() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let steer = say_to(&mut realm, lead, "r2");
    assert_eq!(steer.task, running.task);
    // The runtime holds the steer in its inbox while the turn runs.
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
    assert!(inputs::is_agent_busy(realm.db(), lead).unwrap());
    // The turn fails with a model error, and its runtime leaves the
    // steer in its inbox: no boundary places it.
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("model_error"),
        None,
    )
    .unwrap();
    // Neither a turn running nor a line kept: the agent is not
    // working.
    assert!(!inputs::is_running(realm.db(), conversation).unwrap());
    assert!(!inputs::is_busy(realm.db(), conversation).unwrap());
    assert!(!inputs::is_agent_busy(realm.db(), lead).unwrap());
    // It is still shown as waiting, and the next line sent starts a
    // turn of its own: the runtime places the waiting one first.
    assert!(
        inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == steer.request)
    );
    let after = say_to(&mut realm, lead, "r3");
    assert_ne!(after.task, running.task);
    let kept = inputs::find(realm.db(), conversation, &after.request)
        .unwrap()
        .unwrap();
    assert!(!kept.steer);
    assert_eq!(
        next(&mut realm, conversation),
        std::slice::from_ref(&after.request)
    );
}

#[test]
fn a_queued_line_its_runtime_holds_is_asked_back_from_there() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let queued = queue_to(&mut realm, lead, "r2");
    inputs::admitted(
        realm.db(),
        conversation,
        &queued.request,
        "s2",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    // The turn fails, leaving the line in the runtime's inbox.
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("model_error"),
        None,
    )
    .unwrap();
    // The chief may still take the line back: the runtime is asked.
    assert_eq!(
        withdraw_of(&mut realm, lead, &queued, &[]),
        Ok(Withdrawal::Ask {
            conversation,
            request: queued.request.clone(),
            submission: "s2".into(),
        })
    );
}

#[test]
fn a_queued_line_placed_behind_a_turn_is_the_turn_running() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let queued = queue_to(&mut realm, lead, "r2");
    // The runtime holds it behind the turn while the turn runs.
    inputs::admitted(
        realm.db(),
        conversation,
        &queued.request,
        "s2",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    // The turn answers; the runtime places the queued line and starts
    // its turn.
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Done,
        None,
        None,
    )
    .unwrap();
    assert!(
        inputs::placed(realm.db(), conversation, &queued.request)
            .unwrap()
    );
    assert!(inputs::is_running(realm.db(), conversation).unwrap());
    assert!(inputs::is_agent_busy(realm.db(), lead).unwrap());
    assert!(
        !inputs::queued(realm.db(), conversation)
            .unwrap()
            .iter()
            .any(|input| input.request == queued.request)
    );
}

#[test]
fn a_runtime_that_begins_again_is_told_every_line_without_an_end() {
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
    let again = inputs::owed(
        realm.db(),
        conversation,
        Resend::Unended,
        |_| false,
    )
    .unwrap();
    assert_eq!(
        again
            .iter()
            .filter(|input| input.is_turn())
            .map(|input| input.request.clone())
            .collect::<Vec<_>>(),
        [running.request.clone(), steer.request.clone()]
    );
    assert!(next(&mut realm, conversation).is_empty());
}

#[test]
fn a_stop_takes_back_a_line_its_runtime_still_holds() {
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
    // The turn fails, and its runtime holds the steer queued.
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("model_error"),
        None,
    )
    .unwrap();
    // The agent is not working, yet a stop asks the runtime to take
    // the line back and holds the queue.
    assert!(!inputs::is_agent_busy(realm.db(), lead).unwrap());
    let stopped =
        realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    assert_eq!(stopped, 1);
    let kept = conversations::get(realm.db(), conversation).unwrap();
    assert!(kept.cancelling);
    assert!(kept.stopped);
    assert!(kept.held);
    // The runtime withdraws it, aborted, and the stop ends.
    inputs::settled(
        realm.db(),
        conversation,
        &steer.request,
        Status::Unanswered,
        Some("aborted"),
        None,
    )
    .unwrap();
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
    let kept = conversations::get(realm.db(), conversation).unwrap();
    assert!(!kept.stopped);
    assert!(matches!(kept.last, Some(conversations::Last::Stopped)));
    assert!(!inputs::is_agent_busy(realm.db(), lead).unwrap());
    // Nothing is left to stop.
    assert_eq!(
        realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap(),
        0
    );
}

#[test]
fn a_stop_lasts_until_every_line_its_runtime_held_has_ended() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let first = queue_to(&mut realm, lead, "r2");
    let second = queue_to(&mut realm, lead, "r3");
    for (line, submission) in [(&first, "s2"), (&second, "s3")] {
        inputs::admitted(
            realm.db(),
            conversation,
            &line.request,
            submission,
            Status::Queued,
            None,
            None,
        )
        .unwrap();
    }
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("model_error"),
        None,
    )
    .unwrap();
    assert_eq!(
        realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap(),
        1
    );
    let env = env();
    let follow = |realm: &mut Realm, request: &str| {
        inputs::settled(
            realm.db(),
            conversation,
            request,
            Status::Unanswered,
            Some("aborted"),
            None,
        )
        .unwrap();
        realm
            .chief(|cx| {
                completion::follow(cx, &env, conversation, request)?;
                Ok(Ok(()))
            })
            .unwrap();
    };
    // The first line ending leaves the stop, and the other with it.
    follow(&mut realm, &first.request);
    let kept = conversations::get(realm.db(), conversation).unwrap();
    assert!(kept.stopped);
    assert!(matches!(kept.last, Some(conversations::Last::Stopped)));
    // The last line ends as stopped too, not as a failed turn.
    follow(&mut realm, &second.request);
    let kept = conversations::get(realm.db(), conversation).unwrap();
    assert!(!kept.stopped);
    assert!(matches!(kept.last, Some(conversations::Last::Stopped)));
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

#[test]
fn a_chief_line_after_a_fault_answers_it_and_runs() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let first = say_to(&mut realm, lead, "r1");
    run(&mut realm, &first);
    let conversation = first.conversation;
    inputs::settled(
        realm.db(),
        conversation,
        &first.request,
        Status::Unanswered,
        Some("error"),
        None,
    )
    .unwrap();
    let env = env();
    realm
        .chief(|cx| {
            completion::follow(
                cx,
                &env,
                conversation,
                &first.request,
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    let waits = oversight::open(realm.db()).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(waits[0].kind, oversight::WaitKind::Fault);
    // A chief's ordinary line runs, and is the answer to the fault.
    let after = say_to(&mut realm, lead, "r2");
    assert_eq!(next(&mut realm, conversation), [after.request]);
    assert!(oversight::open(realm.db()).unwrap().is_empty());
    let answered =
        oversight::find(realm.db(), waits[0].id).unwrap().unwrap();
    assert_eq!(answered.how, Some(oversight::Ruling::Reply));
    assert_eq!(answered.chief, Some(realm.chief));
    assert_eq!(answered.by_agent, None);
    assert_eq!(answered.text.as_deref(), Some("Go on."));
}

/// A message of `kind` from `from` to `to` as the call `key`: what it
/// kept.
fn message_to(
    realm: &mut Realm,
    from: AgentId,
    to: AgentId,
    kind: MessageKind,
    key: &str,
) -> messages::Message {
    let env = env();
    realm
        .by(Actor::Agent(from), |cx| {
            let ours = current(cx, &env, from)?;
            let task =
                tasks::mint(cx, Origin::Notice, from, None, None)?;
            diesel::insert_into(tool_call::table)
                .values((
                    tool_call::runtime.eq("pi"),
                    tool_call::key.eq(key),
                    tool_call::conversation.eq(ours),
                    tool_call::digest.eq(Vec::<u8>::new()),
                    tool_call::tool.eq("request"),
                ))
                .execute(cx.db)?;
            Ok(Ok(messages::send(
                cx,
                &env,
                Send {
                    kind,
                    runtime: "pi",
                    key,
                    sender: from,
                    receiver: to,
                    from: ours,
                    address: "",
                    task,
                    text: "Carry on.",
                    images: &[],
                    steer: false,
                },
            )?))
        })
        .unwrap()
}

/// Takes back the queued input `request` of `agent`.
fn withdraw_input(
    realm: &mut Realm,
    agent: AgentId,
    request: &str,
) -> Result<Withdrawal, Rejection> {
    let chief = realm.chief;
    let item = format!("{}{request}", super::super::QUEUED);
    realm.chief(|cx| withdraw(cx, agent, chief, &item, &[]))
}

/// The inputs `agent`'s conversation owes that a turn answers.
fn owed_turns(realm: &mut Realm, agent: AgentId) -> Vec<Input> {
    let conversation = of(realm.db(), agent).unwrap().unwrap();
    inputs::owed(realm.db(), conversation, Resend::Nothing, |_| false)
        .unwrap()
        .into_iter()
        .filter(Input::is_turn)
        .collect()
}

#[test]
fn a_chief_takes_back_a_queued_notification() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let sent = message_to(
        &mut realm,
        lead,
        bo,
        MessageKind::Notification,
        "k1",
    );
    let other = message_to(
        &mut realm,
        lead,
        bo,
        MessageKind::Notification,
        "k2",
    );
    let request = sent.input.clone().unwrap();
    assert!(matches!(
        withdraw_input(&mut realm, bo, &request),
        Ok(Withdrawal::Dropped { wake }) if wake.is_empty()
    ));
    // Nothing is delivered of it, and the sender's other line stays.
    let owed = owed_turns(&mut realm, bo);
    assert!(owed.iter().all(|input| input.request != request));
    assert!(
        owed.iter().any(|input| Some(&input.request) == other.input.as_ref())
    );
    assert_eq!(
        withdraw_input(&mut realm, bo, &request),
        Err(Rejection::NotQueued)
    );
}

#[test]
fn the_sender_of_a_request_taken_back_is_answered_with_an_error() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let sent =
        message_to(&mut realm, lead, bo, MessageKind::Request, "k1");
    let request = sent.input.clone().unwrap();
    let ours = of(realm.db(), lead).unwrap().unwrap();
    assert!(withdraw_input(&mut realm, bo, &request).is_ok());
    let found =
        messages::find(realm.db(), "pi", "k1").unwrap().unwrap();
    assert_eq!(found.failure.as_deref(), Some(messages::WITHDRAWN));
    // Its sender has the error and starts no turn for it.
    let owed =
        inputs::owed(realm.db(), ours, Resend::Nothing, |_| false)
            .unwrap();
    assert!(
        owed.iter()
            .any(|input| input.kind == InputKind::ErrorResponse)
    );
    assert!(!inputs::is_busy(realm.db(), ours).unwrap());
    // The request is not awaited and the sender may send it again.
    assert!(
        !messages::repeats(
            realm.db(),
            lead,
            bo,
            sent.task,
            "Carry on."
        )
        .unwrap()
    );
}

#[test]
fn a_queued_response_is_taken_back() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let conversation = realm
        .chief(|cx| Ok(Ok(current(cx, &env(), lead)?)))
        .unwrap();
    realm
        .chief(|cx| {
            let from = From {
                from: bo,
                author: "bo".into(),
                text: "Done.".into(),
                at: cx.at,
                images: Vec::new(),
            };
            let mark = Mark::Response(from);
            inputs::keep(
                cx,
                Keep {
                    conversation,
                    request: "response:1".into(),
                    kind: InputKind::Response,
                    task: None,
                    content: mark.heading().unwrap_or_default(),
                    mark,
                    steer: false,
                    boundary: false,
                },
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    assert!(matches!(
        withdraw_input(&mut realm, lead, "response:1"),
        Ok(Withdrawal::Dropped { .. })
    ));
    assert!(
        owed_turns(&mut realm, lead)
            .iter()
            .all(|input| input.request != "response:1")
    );
}

#[test]
fn a_message_its_runtime_holds_is_asked_back_and_ends_withdrawn() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let env = env();
    let sent =
        message_to(&mut realm, lead, bo, MessageKind::Request, "k1");
    let request = sent.input.clone().unwrap();
    let theirs = of(realm.db(), bo).unwrap().unwrap();
    conversations::bound(realm.db(), theirs, "c1", "pi", "1")
        .unwrap();
    inputs::admitted(
        realm.db(),
        theirs,
        &request,
        "s1",
        Status::Queued,
        None,
        None,
    )
    .unwrap();
    assert!(matches!(
        withdraw_input(&mut realm, bo, &request),
        Ok(Withdrawal::Ask { .. })
    ));
    // The runtime took it back from its inbox.
    inputs::settled(
        realm.db(),
        theirs,
        &request,
        Status::Unanswered,
        Some("withdrawn"),
        None,
    )
    .unwrap();
    realm
        .chief(|cx| {
            completion::follow(cx, &env, theirs, &request)?;
            Ok(Ok(()))
        })
        .unwrap();
    let found =
        messages::find(realm.db(), "pi", "k1").unwrap().unwrap();
    assert_eq!(found.failure.as_deref(), Some(messages::WITHDRAWN));
}

#[test]
fn a_message_already_placed_is_not_taken_back() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let sent = message_to(
        &mut realm,
        lead,
        bo,
        MessageKind::Notification,
        "k1",
    );
    let request = sent.input.clone().unwrap();
    let theirs = of(realm.db(), bo).unwrap().unwrap();
    conversations::bound(realm.db(), theirs, "c1", "pi", "1")
        .unwrap();
    inputs::admitted(
        realm.db(),
        theirs,
        &request,
        "s1",
        Status::Placed,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        withdraw_input(&mut realm, bo, &request),
        Err(Rejection::AlreadyRead)
    );
}

/// Sends the queued input `request` of `agent` now.
fn send_now_input(
    realm: &mut Realm,
    agent: AgentId,
    request: &str,
) -> Result<(), Rejection> {
    let chief = realm.chief;
    let item = format!("{}{request}", super::super::QUEUED);
    realm.chief(|cx| steer_now(cx, agent, chief, &item))
}

/// Whether the kept input `request` of `agent` is a steer.
fn is_steer(
    realm: &mut Realm,
    agent: AgentId,
    request: &str,
) -> bool {
    let conversation = of(realm.db(), agent).unwrap().unwrap();
    inputs::find(realm.db(), conversation, request)
        .unwrap()
        .unwrap()
        .steer
}

#[test]
fn a_chief_sends_a_queued_notification_or_request_now() {
    for (kind, key) in [
        (MessageKind::Notification, "k1"),
        (MessageKind::Request, "k2"),
    ] {
        let mut realm = Realm::new();
        let founded = realm.found("docs", "ada");
        let (lead, bo) =
            (founded.agent, realm.add_agent(&founded, "bo").agent);
        let sent = message_to(&mut realm, lead, bo, kind, key);
        let request = sent.input.clone().unwrap();
        assert!(!is_steer(&mut realm, bo, &request));
        send_now_input(&mut realm, bo, &request).unwrap();
        assert!(is_steer(&mut realm, bo, &request));
        assert_eq!(
            send_now_input(&mut realm, bo, &request),
            Err(Rejection::AlreadySteering)
        );
    }
}

#[test]
fn a_chief_sends_a_queued_response_now() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let conversation = realm
        .chief(|cx| Ok(Ok(current(cx, &env(), lead)?)))
        .unwrap();
    realm
        .chief(|cx| {
            let mark = Mark::Response(From {
                from: bo,
                author: "bo".into(),
                text: "Done.".into(),
                at: cx.at,
                images: Vec::new(),
            });
            inputs::keep(
                cx,
                Keep {
                    conversation,
                    request: "response:1".into(),
                    kind: InputKind::Response,
                    task: None,
                    content: mark.heading().unwrap_or_default(),
                    mark,
                    steer: false,
                    boundary: false,
                },
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    send_now_input(&mut realm, lead, "response:1").unwrap();
    assert!(is_steer(&mut realm, lead, "response:1"));
}

#[test]
fn send_now_is_refused_for_a_message_a_stop_holds() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let sent = message_to(
        &mut realm,
        lead,
        bo,
        MessageKind::Notification,
        "k1",
    );
    let request = sent.input.clone().unwrap();
    realm.chief(|cx| Ok(Ok(stop(cx, bo, &[])?))).unwrap();
    assert_eq!(
        send_now_input(&mut realm, bo, &request),
        Err(Rejection::HeldByStop)
    );
    assert!(!is_steer(&mut realm, bo, &request));
}

#[test]
fn a_notification_stored_as_the_realm_keeps_it_is_taken_back() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let (lead, bo) =
        (founded.agent, realm.add_agent(&founded, "bo").agent);
    let sent = message_to(
        &mut realm,
        lead,
        bo,
        MessageKind::Notification,
        "k1",
    );
    let request = sent.input.clone().unwrap();
    // The mark as a realm stores it.
    let stored = format!(
        r#"{{"kind":"hamlet.notification","data":{{"from":{},"author":"agent#{} (ada)","text":"Hi","at":1}}}}"#,
        lead.0, lead.0
    );
    let theirs = of(realm.db(), bo).unwrap().unwrap();
    diesel::update(
        input_table::table.find((theirs, request.as_str())),
    )
    .set(input_table::mark.eq(stored))
    .execute(realm.db())
    .unwrap();
    assert!(matches!(
        withdraw_input(&mut realm, bo, &request),
        Ok(Withdrawal::Dropped { .. })
    ));
    let kept = decision::table
        .filter(decision::kind.eq(DecisionKind::Withdrew))
        .count()
        .get_result::<i64>(realm.db())
        .unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn lines_a_stop_holds_do_not_make_the_agent_busy() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    let conversation = running.conversation;
    let _queued = queue_to(&mut realm, lead, "r2");
    assert!(inputs::is_agent_busy(realm.db(), lead).unwrap());
    realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    // The running turn ends on its stop; the queued line is held.
    inputs::settled(
        realm.db(),
        conversation,
        &running.request,
        Status::Unanswered,
        Some("aborted"),
        None,
    )
    .unwrap();
    assert!(!inputs::is_agent_busy(realm.db(), lead).unwrap());
    // It waits for a chief, and runs again once resumed.
    realm.chief(|cx| Ok(Ok(resume(cx, lead)?))).unwrap();
    assert!(inputs::is_agent_busy(realm.db(), lead).unwrap());
}

#[test]
fn a_turn_a_stop_has_not_ended_still_makes_the_agent_busy() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let running = say_to(&mut realm, lead, "r1");
    run(&mut realm, &running);
    realm.chief(|cx| Ok(Ok(stop(cx, lead, &[])?))).unwrap();
    assert!(inputs::is_agent_busy(realm.db(), lead).unwrap());
}

#[test]
fn an_errand_for_an_agent_does_not_make_it_busy_but_a_turn_does() {
    use crate::conversations::errands::{self, Errand};

    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let env = env();
    realm
        .by(Actor::Agent(lead), |cx| {
            Ok(Ok(errands::run(
                cx,
                &env,
                Errand {
                    kind: "review",
                    owner: "review:1",
                    agent: lead,
                    instructions: "Review it.",
                    content: "The chief told ada: go.",
                    task: None,
                },
            )?))
        })
        .unwrap();
    // The review's one input is open, yet the lead is not working.
    assert!(!inputs::is_agent_busy(realm.db(), lead).unwrap());
    say_to(&mut realm, lead, "r1");
    assert!(inputs::is_agent_busy(realm.db(), lead).unwrap());
}
