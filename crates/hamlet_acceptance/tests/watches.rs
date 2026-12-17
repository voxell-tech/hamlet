//! Watches: an agent registers one and ends its turn, and the server
//! wakes its conversation once, across a crash too (H49).

use std::time::Duration;

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use serde_json::json;

fn watch(after_s: u64, note: &str) -> hamlet_testing::Step {
    call(
        "watch",
        json!({"kind": "timer", "after_s": after_s, "note": note}),
    )
}

#[tokio::test]
async fn a_timer_wakes_the_conversation_once() {
    let mut s = Session::start(Faux::new().responses([
        watch(1, "tea is ready"),
        words("Waiting."),
        words("Woke."),
    ]))
    .await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Wait for tea.").await;
    s.chief.shows(&now, "Waiting.").await;
    s.chief.shows(&now, "Woke.").await;
    s.chief.idle("hand").await;
    // The wake is a message of the watch, not of the chief.
    let items = s.chief.items(&now);
    let woke = items
        .iter()
        .find(|item| item.text.contains("tea is ready"))
        .expect("the wake");
    assert_eq!(woke.kind, ItemKind::User);
    assert!(woke.chief.is_none());
    assert!(woke.text.contains("watch#1 fired"));
    // Once: nothing wakes it again.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        s.chief
            .items(&now)
            .iter()
            .filter(|item| item.text.contains("tea is ready"))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_cancelled_watch_wakes_nobody() {
    let mut s = Session::start(Faux::new().responses([
        watch(2, "never"),
        call("cancel_watch", json!({"id": "watch#1"})),
        words("Cancelled."),
    ]))
    .await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Wait, then don't.").await;
    s.chief.shows(&now, "Cancelled.").await;
    s.chief.idle("hand").await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!s.chief.items(&now).iter().any(|item| {
        item.text.contains("never")
            && item.kind == ItemKind::User
            && item.chief.is_none()
    }));
}

#[tokio::test]
async fn a_watch_survives_a_crash_and_wakes_after_it() {
    let mut home = Home::new();
    let first = Faux::new()
        .responses([watch(5, "after the crash"), words("Waiting.")]);
    let mut server = home.serve(&first, &[]).await;
    let mut chief = Client::join(&server).await;
    let hand = chief.hand();
    let now = chat(hand);
    chief.open(&now).await;
    chief.tell(hand, "Wait through a crash.").await;
    chief.shows(&now, "Waiting.").await;
    chief.idle("hand").await;
    server.kill();

    let server = home
        .serve(&Faux::new().responses([words("Woke.")]), &[])
        .await;
    let mut chief = Client::join(&server).await;
    chief.open(&now).await;
    chief.shows(&now, "Woke.").await;
    assert!(
        chief
            .items(&now)
            .iter()
            .any(|item| item.text.contains("watch#1 fired"))
    );
}
