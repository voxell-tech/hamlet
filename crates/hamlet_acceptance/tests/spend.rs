//! Spend caps: a model call is not made once a budget or an
//! allowance is spent. The models are a loopback endpoint that
//! bills each answer, since the faux model is free.

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use hamlet_testing::openai::{self, Endpoint, Response};
use serde_json::json;

fn words_of(text: &str) -> Response {
    Response {
        text: text.into(),
        ..Response::default()
    }
}

/// The last notice of a chat, once it is there.
async fn last_notice(
    client: &mut Client,
    chat: &ChatRef,
    containing: &str,
) -> String {
    client
        .until(&format!("a notice about {containing}"), |c| {
            c.items(chat).iter().any(|i| {
                i.kind == ItemKind::Notice
                    && i.text.contains(containing)
            })
        })
        .await;
    client
        .items(chat)
        .into_iter()
        .rev()
        .find(|i| i.kind == ItemKind::Notice)
        .unwrap()
        .text
}

#[tokio::test]
async fn the_realms_budget_stops_the_hand_until_it_starts_again() {
    let mut endpoint = Endpoint::start().await;
    endpoint
        .enqueue([words_of("First."), words_of("After the reset.")]);
    let mut s = Session::with_endpoint(&endpoint).await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    let cap = openai::COST * 0.7;
    s.chief.limit(None, "budget", "cost", json!(cap)).await;
    s.chief.tell(hand, "One.").await;
    s.chief.shows(&now, "First.").await;
    s.chief.idle("hand").await;
    assert!(s.chief.agent("hand").unwrap().spent.micros > 0);

    // The budget is spent, so the next line makes no model call.
    s.chief.tell(hand, "Two.").await;
    let notice = last_notice(&mut s.chief, &now, "budget").await;
    assert!(notice.contains("/reset-budget"), "{notice}");
    s.chief
        .wait_for("the aborted turn", |w| w.agent == Some(hand))
        .await;
    assert_eq!(endpoint.completions(1).await.len(), 1);

    s.chief.command(hand, "/reset-budget").await;
    s.chief.tell(hand, "Three.").await;
    s.chief.shows(&now, "After the reset.").await;
}

#[tokio::test]
async fn an_agents_allowance_stops_its_calls_and_a_parent_may_set_it()
{
    let mut endpoint = Endpoint::start().await;
    endpoint.enqueue([words_of("Noted.")]);
    let mut s = Session::with_endpoint(&endpoint).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let cy = s.add_agent(ada, "cy", "dig").await;
    let reply =
        s.chief.command(ada, "/allowance agent#3 0.001").await;
    assert_eq!(reply, "`agent#3` may spend <$0.01 a period.");
    s.chief
        .until("its allowance shown", |c| {
            c.agent("agent#3")
                .is_some_and(|cy| cy.allowance == Some(0.001))
        })
        .await;
    let now = chat(cy);
    s.chief.open(&now).await;
    s.chief.tell(cy, "Say something.").await;
    s.chief.shows(&now, "Noted.").await;
    s.chief.tell(cy, "Say more.").await;
    let notice = last_notice(&mut s.chief, &now, "allowance").await;
    assert!(
        notice.contains("Its parent or a chief can raise it"),
        "{notice}"
    );
    assert_eq!(endpoint.completions(1).await.len(), 1);
    s.chief.command(ada, "/allowance agent#3 none").await;
}

/// The system message of a completion request.
fn system(request: &openai::Request) -> String {
    let body = request.body.as_ref().unwrap();
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "system")
        .map(|m| m["content"].to_string())
        .unwrap()
}

#[tokio::test]
async fn spending_leaves_the_prompt_as_it_was_and_read_budget_tells_it()
 {
    let mut endpoint = Endpoint::start().await;
    let arguments = json!({}).to_string();
    endpoint.enqueue([
        words_of("Noted."),
        Response {
            text: String::new(),
            finish: "tool_calls".into(),
            calls: vec![json!({
                "index": 0, "id": "call_budget", "type": "function",
                "function": {"name": "read_budget", "arguments": arguments}
            })],
            ..Response::default()
        },
        words_of("Read."),
    ]);
    let mut s = Session::with_endpoint(&endpoint).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let cy = s.add_agent(ada, "cy", "dig").await;
    s.chief.command(ada, "/allowance agent#3 2").await;
    let now = chat(cy);
    s.chief.open(&now).await;
    s.chief.tell(cy, "Say something.").await;
    s.chief.shows(&now, "Noted.").await;
    s.chief.idle("agent#3").await;
    s.chief.tell(cy, "What may you spend?").await;
    s.chief.shows(&now, "Read.").await;

    let requests = endpoint.completions(3).await;
    // The first call cost something, and the next input's prompt is
    // the same, so a provider's prompt cache holds across inputs.
    assert_eq!(system(&requests[0]), system(&requests[1]));
    let told = requests[2].body.as_ref().unwrap()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .map(|m| m["content"].to_string())
        .unwrap();
    assert!(
        told.contains("Your spend this period: <$0.01."),
        "{told}"
    );
    assert!(told.contains("Your allowance"), "{told}");
    assert!(told.contains("$2.00"), "{told}");
}

#[tokio::test]
async fn realm_changes_leave_the_prompt_stable_and_read_realm_shows_them()
 {
    let mut endpoint = Endpoint::start().await;
    endpoint.enqueue([
        words_of("Noted."),
        Response {
            finish: "tool_calls".into(),
            calls: vec![json!({
                "index": 0, "id": "call_realm", "type": "function",
                "function": { "name": "read_realm", "arguments": "{}" }
            })],
            ..Response::default()
        },
        words_of("Read."),
    ]);
    let mut s = Session::with_endpoint(&endpoint).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let bea = s.found("engine", "bea", "keep the engine").await;
    let chat = chat(ada);
    s.chief.open(&chat).await;
    s.chief.tell(ada, "Say something.").await;
    s.chief.shows(&chat, "Noted.").await;
    s.chief.idle(&format!("agent#{}", ada.0)).await;

    s.add_agent(bea, "cy", "dig").await;
    s.chief.tell(ada, "Read the other hamlets.").await;
    s.chief.shows(&chat, "Read.").await;

    let requests = endpoint.completions(3).await;
    assert_eq!(system(&requests[0]), system(&requests[1]));
    let told = requests[2].body.as_ref().unwrap()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .map(|m| m["content"].to_string())
        .unwrap();
    assert!(told.contains("engine"), "{told}");
    assert!(told.contains("2 agents"), "{told}");
}
