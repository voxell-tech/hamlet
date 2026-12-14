//! A chief's conversation with the Hand: lines and answers, failed
//! and stopped turns, and reflection.

use std::time::Duration;

use hamlet_acceptance::*;
use hamlet_protocol::client::*;

fn kinds(client: &Client, chat: &ChatRef) -> Vec<(ItemKind, String)> {
    client
        .items(chat)
        .into_iter()
        .map(|item| (item.kind, item.text))
        .collect()
}

fn said(kind: ItemKind, text: &str) -> (ItemKind, String) {
    (kind, text.into())
}

#[tokio::test]
async fn the_hand_answers_and_a_second_connection_sees_the_chat() {
    let mut s = Session::start(
        Faux::new().responses([words("Hello, chief.")]),
    )
    .await;
    let hand = s.hand();
    let hand_chat = chat(hand);
    assert!(s.chief.open(&hand_chat).await.items.is_empty());
    s.chief.tell(hand, "Hi").await;
    s.chief.shows(&hand_chat, "Hello, chief.").await;
    s.chief
        .until("the turn over", |c| !c.is_working(&hand_chat))
        .await;
    let items = s.chief.items(&hand_chat);
    assert_eq!(items[0].kind, ItemKind::User);
    assert_eq!(items[0].chief.as_deref(), Some("chief"));
    assert_eq!(items[1].kind, ItemKind::Assistant);
    s.chief.idle("hand").await;
    assert!(s.chief.agent("hand").unwrap().spent.tokens > 0);

    let mut other = s.join().await;
    let page = other.open(&hand_chat).await;
    assert_eq!(
        page.items
            .iter()
            .map(|i| i.text.as_str())
            .collect::<Vec<_>>(),
        ["Hi", "Hello, chief."]
    );
    assert!(!page.working);
}

#[tokio::test]
async fn a_failed_turn_waits_for_a_chief_and_retry_carries_on() {
    let mut s = Session::start(Faux::new().responses([
        failure("the model fell over"),
        words("Recovered."),
        words(""),
    ]))
    .await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Go").await;
    let fault = s
        .chief
        .wait_for("the fault", |w| {
            matches!(w.detail, WaitDetail::Fault { .. })
        })
        .await;
    assert_eq!(fault.about, "its model failed: the model fell over");
    assert_eq!(fault.agent, Some(hand));
    assert_eq!(fault.answers, [Choice::Dismiss]);
    s.chief
        .until("the error shown", |c| {
            kinds(c, &now).contains(&said(
                ItemKind::Error,
                "the model fell over",
            ))
        })
        .await;

    assert_eq!(s.chief.command(hand, "/retry").await, "Carrying on.");
    s.chief.shows(&now, "Recovered.").await;

    // An empty final answer fails its turn as well.
    s.chief.tell(hand, "And again").await;
    s.chief
        .wait_for("the empty answer", |w| {
            w.about.contains("answered with nothing")
        })
        .await;

    // Both faults stay until dismissed.
    assert_eq!(s.chief.waits().len(), 2);
    s.chief.command(hand, "/dismiss #1").await;
    s.chief.command(hand, "/dismiss").await;
    s.chief.until("no waits", |c| c.waits().is_empty()).await;
}

#[tokio::test]
async fn stop_ends_a_running_turn() {
    let mut s =
        Session::start(Faux::new().responses([
            words("Slow.").stalled(3000),
            words("Quick."),
        ]))
        .await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Take your time").await;
    s.chief.until("work", |c| c.is_working(&now)).await;
    assert_eq!(
        s.chief.command(hand, "/stop").await,
        "Stopped 1 running turn."
    );
    s.chief.until("rest", |c| !c.is_working(&now)).await;
    assert!(!s.chief.texts(&now).contains(&"Slow.".into()));
    assert_eq!(
        s.chief.command(hand, "/stop all").await,
        "Stopped 0 running turns."
    );
}

#[tokio::test]
async fn the_hand_reflects_when_its_context_reaches_the_cap() {
    let mut s = Session::start(Faux::new().responses([
        words("A."),
        words("Remembered."),
        words("B."),
    ]))
    .await;
    let reply = s
        .chief
        .request(|id| {
            ClientMessage::Edit(Edit::Settings {
                id,
                set: EditSettingsSet {
                    context_cap: Some(1),
                    ..EditSettingsSet::default()
                },
            })
        })
        .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    // The chief keeps this turn whole, so only the reflection
    // follows.
    s.chief
        .send(ClientMessage::Say(Say {
            defer_compaction: true,
            files: Vec::new(),
            id: RequestId::new(),
            images: Vec::new(),
            queue: false,
            to: hand,
            text: "one".into(),
        }))
        .await;
    s.chief.shows(&now, "A.").await;
    s.chief.shows(&now, "Remembered.").await;
    assert!(s.chief.texts(&now).contains(&"reflection".into()));
    // One reflection answers the turns since the last.
    s.chief.settle(Duration::from_millis(300)).await;
    let reflections = s
        .chief
        .texts(&now)
        .iter()
        .filter(|t| *t == "reflection")
        .count();
    assert_eq!(reflections, 1);
}

#[tokio::test]
async fn rewind_takes_the_chat_back_to_before_a_line() {
    let mut s = Session::start(Faux::new().agent(
        1,
        [words("First."), words("Second."), words("Third.")],
    ))
    .await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "One").await;
    s.chief.shows(&now, "First.").await;
    s.chief.tell(hand, "Two").await;
    s.chief.shows(&now, "Second.").await;
    s.chief.idle("hand").await;
    let items = s.chief.items(&now);
    let line = |text: &str| {
        items
            .iter()
            .find(|i| i.kind == ItemKind::User && i.text == text)
            .unwrap()
            .clone()
    };
    let two = line("Two");
    assert_eq!(two.rewindable, Some(true));

    // Only a chief's own line can be taken back.
    let answer = items
        .iter()
        .find(|i| i.kind == ItemKind::Assistant)
        .unwrap();
    let reply = s.chief.rewind(&now, &answer.id).await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
    let reply = s.chief.rewind(&now, "nowhere").await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);

    let reply = s.chief.rewind(&now, &two.id).await;
    assert_eq!(
        (reply.kind, reply.text.as_str()),
        (ReplyKind::Rewound, "Two")
    );
    s.chief
        .until("the chat without its second line", |c| {
            let texts = c.texts(&now);
            texts.contains(&"First.".into())
                && !texts.contains(&"Two".into())
                && !texts.contains(&"Second.".into())
        })
        .await;

    // The line sent again carries on from there.
    s.chief.tell(hand, "Two, again").await;
    s.chief.shows(&now, "Third.").await;
    let texts = s.chief.texts(&now);
    assert_eq!(
        texts,
        ["One", "First.", "Two, again", "Third."],
        "{texts:?}"
    );
}
