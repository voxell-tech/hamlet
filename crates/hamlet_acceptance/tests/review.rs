//! A parent's review of a chief's line to an agent under it, and a
//! chief's workers.

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use hamlet_testing::words;
use serde_json::json;

/// A hamlet whose lead, agent 2, reviews every chief's line to the
/// agent under it, agent 3, whose chat is open.
async fn reviewing(faux: Faux) -> (Session, AgentId) {
    let mut s = Session::start(faux).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let bob = s.add_agent(ada, "bob", "write tests").await;
    assert_eq!(bob.0, 3);
    let reply = s
        .chief
        .limit(Some("docs"), "asking", "review", json!("always"))
        .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    s.chief.open(&chat(bob)).await;
    (s, bob)
}

#[tokio::test]
async fn a_line_its_agents_parent_passes_asks_nothing_of_the_chief() {
    let (mut s, bob) = reviewing(
        Faux::new()
            .agent(3, [words("Plain done.")])
            .kind("errand", [words("PASS")]),
    )
    .await;
    s.chief.tell(bob, "Plain line.").await;
    s.chief.shows(&chat(bob), "Plain done.").await;
    s.chief
        .until("the parent's review", |c| {
            c.agent("agent#2").is_some_and(|a| a.spent.tokens > 0)
        })
        .await;
    s.chief.settle(std::time::Duration::from_millis(500)).await;
    assert!(s.chief.waits().is_empty());
}

#[tokio::test]
async fn a_parent_may_object_to_a_chiefs_line_to_its_agent() {
    // The work goes on until the chief rules: an objection to
    // finished work is dropped.
    let (mut s, bob) = reviewing(
        Faux::new()
            .agent(3, [words("Odd done.").held_until("ruled")])
            .kind(
                "errand",
                [words("OBJECT: the odd line breaks the plan.")],
            ),
    )
    .await;
    s.chief.tell(bob, "Odd line.").await;
    let objection = s
        .chief
        .wait_for("the parent's objection", |w| {
            matches!(w.detail, WaitDetail::Objection {})
        })
        .await;
    assert_eq!(objection.agent, Some(bob));
    assert!(
        objection.about.contains(
            "agent#2 (ada) objects: the odd line breaks the plan."
        ),
        "{}",
        objection.about
    );
    assert_eq!(objection.answers, [Choice::Go, Choice::Withdraw]);
    s.chief.command(bob, "/go carry on").await;
    std::fs::write(s.home.side().join("ruled"), "").unwrap();
    s.chief.shows(&chat(bob), "Odd done.").await;
}

#[tokio::test]
async fn a_parent_does_not_review_unless_the_limits_say_so() {
    let mut s = Session::start(
        Faux::new()
            .agent(3, [words("Done.")])
            .kind("errand", [words("OBJECT: never asked.")]),
    )
    .await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let bob = s.add_agent(ada, "bob", "write tests").await;
    let now = chat(bob);
    s.chief.open(&now).await;
    s.chief.tell(bob, "Any line.").await;
    s.chief.shows(&now, "Done.").await;
    s.chief.settle(std::time::Duration::from_millis(500)).await;
    assert!(s.chief.waits().is_empty());
}

#[tokio::test]
async fn a_chief_starts_a_worker_and_reads_its_answer() {
    let mut s = Session::start(
        Faux::new().kind("worker", [words("Counted: 3 files.")]),
    )
    .await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    s.chief.rejected(ada, "/worker").await;
    let said = s.chief.command(ada, "/worker count the files").await;
    assert!(said.starts_with("Started worker#3;"), "{said}");
    let worker = s.chief.id("worker#3");
    let now = chat(worker);
    s.chief.open(&now).await;
    s.chief.shows(&now, "Counted: 3 files.").await;
    let texts = s.chief.texts(&now);
    assert!(
        texts.iter().any(|t| t.contains("count the files")),
        "{texts:?}"
    );
    s.chief
        .until("the worker has answered", |c| {
            c.agent("worker#3").is_some_and(|w| {
                w.left
                    .as_ref()
                    .is_some_and(|l| l.how == LeftHow::Answered)
            })
        })
        .await;
    let worker = s.chief.agent("worker#3").unwrap();
    assert_eq!(worker.kind, AgentKind::Worker);
    assert_eq!(worker.parent, None);
}
