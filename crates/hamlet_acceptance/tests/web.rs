//! The agents' web tools: the server asks the window the chief used
//! last that draws Web panels to act on the agent's page, and returns
//! the agent the window's answer.

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use serde_json::json;

/// The tools the chat of `chat` shows, with how each ended.
fn tools(
    chief: &Client,
    chat: &ChatRef,
) -> Vec<(String, Option<String>)> {
    chief
        .items(chat)
        .into_iter()
        .filter_map(|item| item.tool)
        .map(|tool| (tool.name, tool.failure))
        .collect()
}

/// The asks the server sent this client.
fn asks(chief: &Client) -> Vec<WebAsk> {
    chief
        .messages()
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Web(ask) => Some(ask.clone()),
            _ => None,
        })
        .collect()
}

/// A session whose window draws Web panels, where an agent told
/// `line` answers from `faux`, with its chat and what the server then
/// asked the window.
async fn asked(faux: Faux, line: &str) -> (Session, ChatRef, WebAsk) {
    let mut s = Session::start(faux).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let now = chat(ada);
    s.chief.open(&now).await;
    s.chief.send(ClientMessage::WebWindow(WebWindow {})).await;
    s.chief.tell(ada, line).await;
    s.chief
        .until("the server to ask the window", |c| {
            !asks(c).is_empty()
        })
        .await;
    let ask = asks(&s.chief).remove(0);
    (s, now, ask)
}

/// Answers `ask` as the window with `text`, and sees the turn end.
async fn answer(
    s: &mut Session,
    chat: &ChatRef,
    ask: WebAsk,
    text: &str,
) {
    s.chief
        .send(ClientMessage::Web(WebAnswer {
            to: ask.id,
            text: text.into(),
            failed: false,
        }))
        .await;
    s.chief.shows(chat, "Done.").await;
}

#[tokio::test]
async fn web_open_is_refused_with_no_window_that_draws_web_panels() {
    let faux = Faux::new().agent(
        2,
        [
            call("web_open", json!({"address": "localhost:5173"})),
            words("Done."),
        ],
    );
    let mut s = Session::start(faux).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let now = chat(ada);
    s.chief.open(&now).await;
    s.chief.tell(ada, "Look at the site.").await;
    s.chief.shows(&now, "Done.").await;
    let tools = tools(&s.chief, &now);
    assert_eq!(tools.len(), 1, "{tools:?}");
    assert_eq!(tools[0].0, "web_open");
    assert!(
        tools[0]
            .1
            .as_deref()
            .is_some_and(|words| words.contains("No window")),
        "{tools:?}"
    );
    assert!(asks(&s.chief).is_empty());
}

#[tokio::test]
async fn web_open_asks_the_window_in_front_and_gives_its_answer() {
    let faux = Faux::new().agent(
        2,
        [
            call(
                "web_open",
                json!({"address": "localhost:5173/app"}),
            ),
            words("Done."),
        ],
    );
    // The network is off, as this test expects.
    let mut s =
        Session::start_with(faux, &[("HAMLET_NET", "0")]).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let now = chat(ada);
    s.chief.open(&now).await;
    s.chief.send(ClientMessage::WebWindow(WebWindow {})).await;
    s.chief.tell(ada, "Look at the site.").await;
    s.chief
        .until("the server to ask for a page", |c| {
            !asks(c).is_empty()
        })
        .await;
    let ask = asks(&s.chief).remove(0);
    assert_eq!(ask.agent, ada);
    assert!(!ask.net, "a page on this machine needs no network");
    assert_eq!(
        ask.act,
        WebAct::Open {
            address: "http://localhost:5173/app".into(),
        }
    );
    answer(&mut s, &now, ask, "Loaded http://localhost:5173/app.")
        .await;
    assert_eq!(
        tools(&s.chief, &now),
        [("web_open".to_owned(), None)]
    );
}

#[tokio::test]
async fn a_page_on_another_machine_waits_for_the_chief_without_the_network()
 {
    let faux = Faux::new().agent(
        2,
        [
            call("web_open", json!({"address": "example.com"})),
            words("Done."),
        ],
    );
    // The network is off, as this test expects.
    let mut s =
        Session::start_with(faux, &[("HAMLET_NET", "0")]).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    s.chief.send(ClientMessage::WebWindow(WebWindow {})).await;
    s.chief.tell(ada, "Look at example.com.").await;
    s.chief
        .until("the call to wait for the chief", |c| {
            !c.realm().waits.is_empty()
        })
        .await;
    assert!(asks(&s.chief).is_empty());
}

#[tokio::test]
async fn web_read_asks_for_the_page_and_gives_what_the_window_read() {
    let faux = Faux::new().agent(
        2,
        [call("web_read", json!({"html": true})), words("Done.")],
    );
    let (mut s, now, ask) = asked(faux, "Read the page.").await;
    assert_eq!(ask.act, WebAct::Read { html: true });
    answer(&mut s, &now, ask, "Title: Docs").await;
    assert_eq!(
        tools(&s.chief, &now),
        [("web_read".to_owned(), None)]
    );
}

#[tokio::test]
async fn web_console_asks_for_the_page_console() {
    let faux = Faux::new()
        .agent(2, [call("web_console", json!({})), words("Done.")]);
    let (mut s, now, ask) = asked(faux, "Look at the console.").await;
    assert_eq!(ask.act, WebAct::Console {});
    answer(&mut s, &now, ask, "[error] boom (app.js:3)").await;
    assert_eq!(
        tools(&s.chief, &now),
        [("web_console".to_owned(), None)]
    );
}

#[tokio::test]
async fn web_wait_asks_for_text_and_holds_to_thirty_seconds() {
    let faux = Faux::new().agent(
        2,
        [
            call("web_wait", json!({"text": "Saved", "seconds": 90})),
            words("Done."),
        ],
    );
    let (mut s, now, ask) = asked(faux, "Wait for it.").await;
    assert_eq!(
        ask.act,
        WebAct::Wait {
            text: Some("Saved".into()),
            selector: None,
            seconds: WEB_WAIT_MOST,
        }
    );
    answer(&mut s, &now, ask, "The page shows \"Saved\".").await;
    assert_eq!(
        tools(&s.chief, &now),
        [("web_wait".to_owned(), None)]
    );
}

#[tokio::test]
async fn web_click_asks_for_the_element_by_its_number() {
    let faux = Faux::new().agent(
        2,
        [call("web_click", json!({"target": 7})), words("Done.")],
    );
    let (mut s, now, ask) = asked(faux, "Click it.").await;
    assert_eq!(ask.act, WebAct::Click { target: "7".into() });
    answer(&mut s, &now, ask, "Clicked the link \"Second page\".")
        .await;
    assert_eq!(
        tools(&s.chief, &now),
        [("web_click".to_owned(), None)]
    );
}

#[tokio::test]
async fn web_type_asks_for_the_field_text_and_submit() {
    let faux = Faux::new().agent(
        2,
        [
            call(
                "web_type",
                json!({"target": "#email", "text": "ada@example.com", "submit": true}),
            ),
            words("Done."),
        ],
    );
    let (mut s, now, ask) = asked(faux, "Sign up.").await;
    assert_eq!(
        ask.act,
        WebAct::Type {
            target: "#email".into(),
            text: "ada@example.com".into(),
            submit: true,
        }
    );
    answer(&mut s, &now, ask, "Typed into the field email.").await;
    assert_eq!(
        tools(&s.chief, &now),
        [("web_type".to_owned(), None)]
    );
}
