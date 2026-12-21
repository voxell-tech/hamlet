//! What a server keeps across a stop and a crash: the realm, the
//! chats, and the waits with the calls held on them.

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use serde_json::json;

fn addresses(state: &State) -> Vec<(String, AgentId, bool)> {
    state
        .agents
        .iter()
        .map(|a| (a.address.clone(), a.id, a.left.is_some()))
        .collect()
}

#[tokio::test]
async fn a_wait_and_its_held_call_survive_a_crash() {
    let mut home = Home::new();
    let held = Faux::new().agent(
        2,
        [
            call("bash", json!({"command": "echo curl x >> out", "network": true})),
            words("Finished."),
        ],
    );
    let mut server = home.serve(&held, &[("HAMLET_NET", "0")]).await;
    let mut chief = Client::join(&server).await;
    let hand = chief.hand();
    chief
        .command(hand, "/create-hamlet docs: keep the docs")
        .await;
    chief
        .until("the lead", |c| c.agent("agent#2").is_some())
        .await;
    let ada = chief.id("agent#2");
    let now = chat(ada);
    chief.open(&now).await;
    chief.tell(ada, "Fetch it.").await;
    let wait = chief.wait_for("the approval", |_| true).await;
    let before = chief.realm();
    let worktree = format!("hamlets/{}/2", before.hamlets[0].id);
    server.kill();

    let server = home
        .serve(
            &Faux::new().agent(2, [words("Finished.")]),
            &[("HAMLET_NET", "0")],
        )
        .await;
    let mut chief = Client::join(&server).await;
    let after = chief.realm();
    assert_eq!(addresses(&after), addresses(&before));
    assert_eq!(after.waits, std::slice::from_ref(&wait));
    chief.open(&now).await;
    assert!(chief.texts(&now).contains(&"Fetch it.".to_string()));
    assert!(!home.file(&format!("{worktree}/out")).exists());
    chief.choose(&wait.id, Choice::Allow, None).await;
    chief.shows(&now, "Finished.").await;
    // The command ran once, after the answer.
    assert_eq!(
        std::fs::read_to_string(
            home.file(&format!("{worktree}/out"))
        )
        .unwrap(),
        "curl x\n"
    );
    assert!(chief.waits().is_empty());
}

#[tokio::test]
async fn the_realm_comes_back_as_it_was_after_a_stop() {
    let mut s = Session::start(Faux::new().responses([
        words("Hello."),
        call(
            "found_hamlet",
            json!({"name": "bog", "profile": "profile#2", "purpose": "drain"}),
        ),
        words("Founded."),
    ]))
    .await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Hi.").await;
    s.chief.shows(&now, "Hello.").await;
    s.chief.command(hand, "/profile new bo: A digger.").await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    s.add_agent(ada, "cy", "dig").await;
    s.chief.command(ada, "/tier 100").await;
    s.chief.command(ada, "/end agent#3 done").await;
    s.chief
        .limit(Some("docs"), "asking", "questions", json!(5))
        .await;
    s.chief.tell(hand, "Found one.").await;
    s.chief.shows(&now, "Founded.").await;
    s.chief.idle("hand").await;
    let before = s.chief.realm();
    let items = s.chief.items(&now);

    assert_eq!(s.server.stop().await, Some(0));
    let server = s.home.serve(&Faux::new(), &[]).await;
    let mut chief = Client::join(&server).await;
    let after = chief.realm();
    assert_eq!(addresses(&after), addresses(&before));
    assert_eq!(after.profiles, before.profiles);
    assert_eq!(after.hand, before.hand);
    assert_eq!(after.limits, before.limits);
    assert_eq!(
        after
            .hamlets
            .iter()
            .map(|h| (&h.id, h.tier, h.lead))
            .collect::<Vec<_>>(),
        before
            .hamlets
            .iter()
            .map(|h| (&h.id, h.tier, h.lead))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        chief.hamlet("docs").unwrap().limits.asking.questions,
        5
    );
    let page = chief.open(&now).await;
    assert_eq!(page.items, items);
    // Ids go on from where they were: nothing is made twice.
    let newest =
        before.profiles.iter().map(|s| s.id.0).max().unwrap();
    chief.command(chief.hand(), "/profile new dee").await;
    chief.until("dee", |c| c.profile("dee").is_some()).await;
    assert!(chief.profile("dee").unwrap().id.0 > newest);
}
