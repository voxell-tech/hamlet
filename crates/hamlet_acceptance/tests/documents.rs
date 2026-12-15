//! The chief's documents: reads and edits of the charter, characters,
//! memory, limits, settings and the catalogue, and what an agent's
//! prompt makes of them.

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use serde_json::json;

/// A reply to the edit `make` builds.
async fn edit(
    client: &mut Client,
    make: impl Fn(RequestId) -> Edit,
) -> Reply {
    client.request(|id| ClientMessage::Edit(make(id))).await
}

fn memory(description: &str, body: &str) -> String {
    format!("---\ndescription: {description}\n---\n{body}\n")
}

#[tokio::test]
async fn edits_the_charter_character_and_memory_and_the_prompt_follows()
 {
    let mut s = Session::start(Faux::new()).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let profile = s.chief.profile("ada").unwrap().id;
    let reply = edit(&mut s.chief, |id| Edit::Charter {
        id,
        text: Some("Be brief.".into()),
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    let reply = edit(&mut s.chief, |id| Edit::Character {
        id,
        profile,
        text: "Calm.".into(),
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    let tea = memory("Tea", "Earl grey.");
    let reply = edit(&mut s.chief, |id| Edit::Memory {
        id,
        of: Keeper::Profile(profile),
        path: "tea.md".into(),
        text: tea.clone(),
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    // An agent's own memory is its worktree's, which it alone has
    // learned.
    let own = memory("Own", "An agent's note.");
    edit(&mut s.chief, |id| Edit::Memory {
        id,
        of: Keeper::Agent(ada),
        path: "own.md".into(),
        text: own.clone(),
    })
    .await;

    let papers = s.chief.papers(Keeper::Profile(profile)).await;
    assert_eq!(papers.character, "Calm.");
    assert_eq!(papers.memory.len(), 1);
    assert_eq!(papers.memory[0].path, "tea.md");
    assert_eq!(papers.memory[0].description, "Tea");
    assert!(papers.learned.is_empty());
    let papers = s.chief.papers(Keeper::Agent(ada)).await;
    assert_eq!(papers.character, "Calm.");
    let learned = papers
        .learned
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert!(learned.contains(&"memory/own.md"), "{learned:?}");
    assert!(papers.memory.iter().any(|m| m.path == "own.md"));

    let prompt = s.chief.prompt(ada).await;
    assert!(prompt.starts_with("Be brief."), "{prompt}");
    assert!(prompt.contains("# Your character\nCalm."), "{prompt}");
    assert!(prompt.contains("You are `agent#2 (ada)`"), "{prompt}");

    let ServerMessage::Read(ReadResult::Charter { charter, .. }) =
        s.chief.read(|id| Read::Charter { id }).await
    else {
        panic!("a charter");
    };
    assert_eq!(
        (charter.own, charter.text.as_str()),
        (true, "Be brief.")
    );
    // The built-in charter comes back when the chief's is taken away.
    edit(&mut s.chief, |id| Edit::Charter { id, text: None }).await;
    let ServerMessage::Read(ReadResult::Charter { charter, .. }) =
        s.chief.read(|id| Read::Charter { id }).await
    else {
        panic!("a charter");
    };
    assert!(!charter.own);
    assert!(charter.text.contains("`bash`"), "{}", charter.text);

    // An empty text removes a memory file; a path outside memory/ is
    // rejected.
    edit(&mut s.chief, |id| Edit::Memory {
        id,
        of: Keeper::Profile(profile),
        path: "tea.md".into(),
        text: String::new(),
    })
    .await;
    assert!(
        s.chief
            .papers(Keeper::Profile(profile))
            .await
            .memory
            .is_empty()
    );
    let reply = edit(&mut s.chief, |id| Edit::Memory {
        id,
        of: Keeper::Profile(profile),
        path: "../CHARACTER.md".into(),
        text: "x".into(),
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Error);
}

#[tokio::test]
async fn edits_limits_one_key_or_whole_and_rejects_misshapen_ones() {
    let mut s = Session::start(Faux::new()).await;
    s.found("docs", "ada", "keep the docs").await;
    let docs = s.chief.hamlet_id("docs");
    let reply = s
        .chief
        .limit(Some("docs"), "budget", "cost", json!(2))
        .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    s.chief
        .until("the new cost", |c| {
            let docs = c.hamlet("docs").unwrap();
            docs.limits.budget.cost == Some(2.0)
                && docs.budget.summary
                    == "Hamlet today: $0.00 of $2.00"
                && docs.budget.caps.micros == Some(2_000_000)
        })
        .await;

    let mut whole =
        serde_json::to_value(s.chief.hamlet("docs").unwrap().limits)
            .unwrap()
            .as_object()
            .unwrap()
            .clone();
    whole.insert("toldDays".into(), json!(2));
    whole.insert(
        "budget".into(),
        json!({"cost": 3, "minutes": 10, "period": "day"}),
    );
    let reply = edit(&mut s.chief, |id| {
        Edit::Limits(EditLimits::Whole {
            hamlet: Some(docs.clone()),
            id,
            reason: Some("a longer day".into()),
            whole: whole.clone().into_iter().collect(),
        })
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    s.chief
        .until("the whole limits", |c| {
            let docs = c.hamlet("docs").unwrap();
            docs.limits.told_days == 2
                && docs.limits.budget.cost == Some(3.0)
                && docs.limits.budget.minutes == Some(10)
                && docs.budget.caps.ms == Some(600_000)
        })
        .await;

    let before = s.chief.messages().len();
    let reply = s
        .chief
        .limit(Some("docs"), "budget", "mystery", json!(1))
        .await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
    let reply = s
        .chief
        .limit(Some("docs"), "asking", "questions", json!("many"))
        .await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
    let reply = s
        .chief
        .limit(Some("nowhere"), "budget", "cost", json!(2))
        .await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
    assert!(
        !s.chief.messages()[before..]
            .iter()
            .any(|m| matches!(m, ServerMessage::Change(_))),
        "a rejected edit changes nothing"
    );

    let before = s.chief.messages().len();
    let reply = s
        .chief
        .limit(Some("docs"), "budget", "cost", json!(-1))
        .await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
    assert_eq!(reply.text, "a budget cannot be less than zero");
    let reply = s
        .chief
        .limit(Some("docs"), "asking", "questions", json!(-1))
        .await;
    assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
    assert!(
        !s.chief.messages()[before..]
            .iter()
            .any(|m| matches!(m, ServerMessage::Change(_))),
        "a rejected limit changes nothing"
    );

    // The realm has limits of its own.
    let reply = s.chief.limit(None, "budget", "cost", json!(9)).await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    s.chief
        .until("the realm's budget", |c| {
            c.realm().limits.budget.cost == Some(9.0)
        })
        .await;
    // A null puts a limit back to its default.
    s.chief
        .limit(Some("docs"), "budget", "minutes", json!(null))
        .await;
    s.chief
        .until("the default back", |c| {
            c.hamlet("docs").unwrap().limits.budget.minutes.is_none()
        })
        .await;
}

#[tokio::test]
async fn edits_settings_and_rejects_bad_ones() {
    let mut s = Session::start(Faux::new()).await;
    let reply = edit(&mut s.chief, |id| Edit::Settings {
        id,
        set: EditSettingsSet {
            context_cap: Some(120_000),
            allow_net: Some(true),
            ..EditSettingsSet::default()
        },
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    s.chief
        .until("net allowed", |c| c.realm().settings.allow_net)
        .await;
    // The client schema refuses a negative cap before the server's
    // own check.
    let answer = s
        .chief
        .ask(|id| {
            ClientMessage::Edit(Edit::Settings {
                id,
                set: EditSettingsSet {
                    context_cap: Some(-1),
                    ..EditSettingsSet::default()
                },
            })
        })
        .await;
    let ServerMessage::Fault(fault) = answer else {
        panic!("a negative cap got {answer:?}, not a fault");
    };
    assert_eq!(
        fault.text,
        "This `edit` message does not fit the protocol: \
         `set.contextCap` is not valid."
    );
    for (address, words) in [
        (
            "http://u:p@host/v1",
            "An address may not hold a name or a key; sign in to \
             the endpoint with its key instead.",
        ),
        (
            "ftp://host",
            "`ftp://host` is not an http or https address.",
        ),
        ("nowhere", "`nowhere` is not an address."),
    ] {
        let reply = edit(&mut s.chief, |id| Edit::Settings {
            id,
            set: EditSettingsSet {
                endpoints: Some(vec![Endpoint {
                    name: "private".into(),
                    base_url: address.into(),
                }]),
                ..EditSettingsSet::default()
            },
        })
        .await;
        assert_eq!(reply.kind, ReplyKind::Error, "{}", reply.text);
        assert_eq!(reply.text, words);
    }
    // A new connection gets the whole state as it is now.
    let late = s.join().await;
    assert!(late.realm().settings.allow_net);
}

#[tokio::test]
async fn notes_a_model_in_the_catalogue() {
    let mut s = Session::start(Faux::new()).await;
    s.chief
        .until("the faux provider", |c| {
            !c.realm().providers.is_empty()
        })
        .await;
    // The faux provider lists its price, which no chief changes.
    let reply = edit(&mut s.chief, |id| Edit::Catalogue {
        id,
        model: "faux::faux-1".into(),
        set: EditCatalogueSet {
            images: None,
            price: Some(Some(Price {
                input: 0.12,
                output: 0.34,
            })),
            note: None,
        },
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Error);
    assert_eq!(
        reply.text,
        "The provider of `faux::faux-1` lists its price and image \
         limits, so they cannot be changed."
    );
    let reply = edit(&mut s.chief, |id| Edit::Catalogue {
        id,
        model: "faux::faux-1".into(),
        set: EditCatalogueSet {
            images: None,
            price: None,
            note: Some("Preferred.".into()),
        },
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Notice, "{}", reply.text);
    let ServerMessage::Read(ReadResult::Models { models, .. }) =
        s.chief.read(|id| Read::Models { id, refresh: None }).await
    else {
        panic!("a model list");
    };
    let faux =
        models.iter().find(|m| m.name == "faux::faux-1").unwrap();
    assert_eq!(faux.priced, ListedPriced::Listed);
    assert_eq!(faux.note, "Preferred.");
    let reply = edit(&mut s.chief, |id| Edit::Catalogue {
        id,
        model: "missing::model".into(),
        set: EditCatalogueSet {
            images: None,
            price: None,
            note: None,
        },
    })
    .await;
    assert_eq!(reply.kind, ReplyKind::Error);
    assert_eq!(reply.text, "no model is named `missing::model`");
}

#[tokio::test]
async fn a_hamlets_folder_and_mode_reach_the_prompt() {
    let mut s = Session::start(Faux::new()).await;
    let ada = s.found("docs", "ada", "keep the docs").await;
    let work = s.home.side().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("AGENTS.md"), "Use tabs.").unwrap();
    let folder = work.display().to_string();
    s.chief.command(ada, &format!("/folder add {folder}")).await;
    let prompt = s.chief.prompt(ada).await;
    assert!(prompt.contains("Use tabs."), "{prompt}");
    assert!(prompt.contains(&folder), "{prompt}");
    s.chief.command(ada, "/folder none").await;
    let prompt = s.chief.prompt(ada).await;
    assert!(!prompt.contains("Use tabs."));
    s.chief
        .until("folders remembered", |c| {
            c.hamlet("docs").unwrap().before == [folder.clone()]
        })
        .await;
}
