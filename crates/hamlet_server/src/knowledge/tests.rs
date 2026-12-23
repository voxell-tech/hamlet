use hamlet_git::{Author, Change as GitChange, MAIN, Repository};
use hamlet_store::ids::Actor;

use super::{CHARACTER, branch, run};
use crate::realm::jobs::Job;
use crate::society::agents::EndHow;
use crate::society::hall;
use crate::society::hamlet_agents::{self, LastDream};
use crate::testing::Realm;

#[test]
fn the_first_checkout_keeps_what_was_written_before_it() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada");
    let worktree = realm.layout().worktree(&lead.hamlet, lead.agent);
    std::fs::create_dir_all(worktree.join("memory")).unwrap();
    std::fs::write(worktree.join("memory/tea.md"), "early").unwrap();
    realm.work();
    assert_eq!(
        std::fs::read_to_string(worktree.join("memory/tea.md"))
            .unwrap(),
        "early"
    );
}

#[test]
fn an_early_file_stands_where_the_profile_has_a_folder_or_file() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada");
    let profile = profile_with(
        &mut realm,
        "scout",
        "",
        &[
            ("memory/notes/topic.md", "profile"),
            ("memory/plans", "profile"),
            ("memory/tea.md", "profile"),
        ],
    );
    let scout = agent_of(&mut realm, &lead, profile);
    let memory = realm
        .layout()
        .worktree(&scout.hamlet, scout.agent)
        .join("memory");
    std::fs::create_dir_all(memory.join("plans")).unwrap();
    std::fs::write(memory.join("notes"), "early").unwrap();
    std::fs::write(memory.join("plans/may.md"), "early").unwrap();
    realm.work();
    let held = |path| read(&memory.join(path)).unwrap();
    assert_eq!(held("notes"), "early");
    assert_eq!(held("plans/may.md"), "early");
    assert_eq!(held("tea.md"), "profile");
}

#[test]
fn an_agent_learns_in_its_worktree_and_takes_in_its_profile() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let lead = realm.found("docs", "ada");
    realm.work();
    let worktree = layout.worktree(&lead.hamlet, lead.agent);
    assert!(worktree.is_dir());
    assert!(layout.hand().is_dir());
    assert!(
        !worktree.join(CHARACTER).exists(),
        "the character stays out"
    );

    std::fs::create_dir_all(worktree.join("memory")).unwrap();
    std::fs::write(worktree.join("memory/notes.md"), "learned")
        .unwrap();
    std::fs::write(worktree.join(CHARACTER), "I am free now.")
        .unwrap();
    std::fs::create_dir_all(worktree.join("inbox")).unwrap();
    std::fs::write(worktree.join("inbox/file.bin"), "big").unwrap();
    let at = realm.at;
    let learned = run::commit(realm.db(), &layout, lead.agent, at)
        .unwrap()
        .expect("the worktree changed");
    let repo =
        Repository::open(&layout.repository(lead.profile)).unwrap();
    assert_eq!(
        repo.read(learned, CHARACTER).unwrap().as_deref(),
        Some(&b"Careful."[..]),
        "a worktree never changes its character"
    );
    assert_eq!(repo.read(learned, "inbox/file.bin").unwrap(), None);

    repo.commit(
        MAIN,
        &[GitChange::Write {
            path: "skills/git/SKILL.md".into(),
            bytes: b"Small commits.".to_vec(),
        }],
        "gave a skill",
        Author {
            name: "chief:1",
            at,
        },
    )
    .unwrap();
    run::run(
        realm.db(),
        &layout,
        &Job::TakeIn { agent: lead.agent },
        at,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(worktree.join("skills/git/SKILL.md"))
            .unwrap(),
        "Small commits."
    );
    assert_eq!(
        std::fs::read_to_string(worktree.join("memory/notes.md"))
            .unwrap(),
        "learned"
    );
    let main = repo.tip(MAIN).unwrap().unwrap();
    assert_eq!(
        hamlet_agents::get(realm.db(), lead.agent).unwrap().base,
        Some(main.to_string())
    );
    assert!(repo.read(main, "memory/notes.md").unwrap().is_none());

    let owner = realm.chief;
    let other = realm
        .chief(|cx| {
            hamlet_agents::add(
                cx,
                hamlet_agents::Spec {
                    hamlet: lead.hamlet.clone(),
                    parent: Some(lead.agent),
                    profile: hamlet_agents::ProfileChoice::Blank {
                        name: "scout".into(),
                        character: String::new(),
                    },
                    purpose: "look".into(),
                    reason: "x".into(),
                    owner,
                },
            )
        })
        .unwrap();
    realm.work();
    realm
        .chief(|cx| {
            hamlet_agents::end(
                cx,
                other.agent,
                EndHow::Ended,
                LastDream::Without,
                "done",
            )
        })
        .unwrap();
    realm
        .chief(|cx| hamlet_agents::erase(cx, other.agent))
        .unwrap();
    realm.work();
    assert!(!layout.worktree(&other.hamlet, other.agent).exists());
    let theirs =
        Repository::open(&layout.repository(other.profile)).unwrap();
    assert_eq!(theirs.tip(&branch(other.agent)).unwrap(), None);
}

#[test]
fn a_merge_keeps_both_sides_learning_and_a_split_takes_it_out() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let lead = realm.found("docs", "ada");
    let docs = lead.hamlet.clone();
    let owner = realm.chief;
    let scout = realm
        .chief(|cx| {
            hamlet_agents::add(
                cx,
                hamlet_agents::Spec {
                    hamlet: docs.clone(),
                    parent: Some(lead.agent),
                    profile: hamlet_agents::ProfileChoice::Blank {
                        name: "scout".into(),
                        character: String::new(),
                    },
                    purpose: "look".into(),
                    reason: "x".into(),
                    owner,
                },
            )
        })
        .unwrap();
    realm.work();
    let kept = layout.worktree(&docs, lead.agent);
    let absorbed = layout.worktree(&docs, scout.agent);
    let write = |at: &std::path::Path, path: &str, text: &str| {
        let path = at.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(&kept, "memory/notes.md", "ada's");
    write(&absorbed, "memory/notes.md", "scout's");
    write(&absorbed, "skills/scan/SKILL.md", "Scan.");
    write(&absorbed, "inbox/map.txt", "a map");

    realm
        .chief(|cx| {
            crate::society::merges::merge(
                cx,
                lead.agent,
                scout.agent,
                "one is enough",
            )
        })
        .unwrap();
    realm.work();
    let read =
        |path: &str| std::fs::read_to_string(kept.join(path)).ok();
    assert_eq!(read("memory/notes.md").as_deref(), Some("ada's"));
    assert_eq!(
        read(&format!("memory/notes.md.from-agent-{}", scout.agent))
            .as_deref(),
        Some("scout's"),
        "a clash is kept aside"
    );
    assert_eq!(
        read("skills/scan/SKILL.md").as_deref(),
        Some("Scan.")
    );
    assert_eq!(
        read(&format!("inbox/from-agent-{}/map.txt", scout.agent))
            .as_deref(),
        Some("a map")
    );

    let merge =
        crate::society::merges::of_absorbed(realm.db(), scout.agent)
            .unwrap()
            .expect("the merge stands");
    realm
        .chief(|cx| {
            crate::society::merges::split(
                cx,
                merge.id,
                "two after all",
            )
        })
        .unwrap();
    realm.work();
    assert_eq!(read("memory/notes.md").as_deref(), Some("ada's"));
    assert_eq!(
        read(&format!("memory/notes.md.from-agent-{}", scout.agent)),
        None
    );
    assert_eq!(read("skills/scan/SKILL.md"), None);
    assert!(absorbed.join("skills/scan/SKILL.md").exists());
}

#[test]
fn a_hall_profiles_agent_starts_a_new_profile_and_stays_an_agent() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let lead = realm.found("docs", "ada");
    let chief = realm.chief;
    let ada = realm
        .chief(|cx| hall::make(cx, "ada", chief, "Careful.", None))
        .unwrap();
    let added = realm
        .chief(|cx| {
            hamlet_agents::add(
                cx,
                hamlet_agents::Spec {
                    hamlet: lead.hamlet.clone(),
                    parent: Some(lead.agent),
                    profile: hamlet_agents::ProfileChoice::Existing {
                        profile: ada,
                        pin: None,
                    },
                    purpose: "look".into(),
                    reason: String::new(),
                    owner: chief,
                },
            )
        })
        .unwrap();
    realm.work();
    let worktree = layout.worktree(&lead.hamlet, added.agent);
    std::fs::create_dir_all(worktree.join("memory")).unwrap();
    std::fs::write(worktree.join("memory/notes.md"), "learned")
        .unwrap();
    let at = realm.at;
    run::commit(realm.db(), &layout, added.agent, at).unwrap();
    let repo = Repository::open(&layout.repository(ada)).unwrap();
    let tip = repo.tip(&branch(added.agent)).unwrap().unwrap();
    let made = realm
        .chief(|cx| {
            hall::make_of_agent(
                cx,
                added.agent,
                "Ada of docs",
                chief,
                Some(tip.to_string()),
                "",
            )
        })
        .unwrap();
    realm.work();
    let on_main = |profile, path| {
        let repo =
            Repository::open(&layout.repository(profile)).unwrap();
        let main = repo.tip(MAIN).unwrap().unwrap();
        repo.read(main, path).unwrap()
    };
    assert_eq!(on_main(made, "memory/notes.md").unwrap(), b"learned");
    assert_eq!(on_main(made, CHARACTER).unwrap(), b"Careful.");
    assert_eq!(on_main(ada, "memory/notes.md"), None);
    assert_eq!(
        hamlet_agents::get(realm.db(), added.agent).unwrap().profile,
        ada
    );
}

/// A profile of the Hall named `name`, planted, with `files` on its
/// `main` besides its character.
fn profile_with(
    realm: &mut Realm,
    name: &str,
    character: &str,
    files: &[(&str, &str)],
) -> hamlet_store::ids::ProfileId {
    let chief = realm.chief;
    let id = realm
        .chief(|cx| hall::make(cx, name, chief, character, None))
        .unwrap();
    realm.work();
    let repo =
        Repository::open(&realm.layout().repository(id)).unwrap();
    let changes = files
        .iter()
        .map(|(path, text)| GitChange::Write {
            path: (*path).into(),
            bytes: text.as_bytes().to_vec(),
        })
        .collect::<Vec<_>>();
    repo.commit(
        MAIN,
        &changes,
        "gave it files",
        Author {
            name: "chief:1",
            at: realm.at,
        },
    )
    .unwrap();
    id
}

/// Adds an agent of `profile` under `parent`.
fn agent_of(
    realm: &mut Realm,
    parent: &hamlet_agents::NewAgent,
    profile: hamlet_store::ids::ProfileId,
) -> hamlet_agents::NewAgent {
    let owner = realm.chief;
    realm
        .chief(|cx| {
            hamlet_agents::add(
                cx,
                hamlet_agents::Spec {
                    hamlet: parent.hamlet.clone(),
                    parent: Some(parent.agent),
                    profile: hamlet_agents::ProfileChoice::Existing {
                        profile,
                        pin: None,
                    },
                    purpose: "look".into(),
                    reason: String::new(),
                    owner,
                },
            )
        })
        .unwrap()
}

fn read(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

#[test]
fn a_blank_agent_adopted_keeps_all_it_learned_on_the_new_profile() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let lead = realm.found("docs", "ada");
    realm.work();
    let worktree = layout.worktree(&lead.hamlet, lead.agent);
    std::fs::create_dir_all(worktree.join("memory")).unwrap();
    std::fs::write(worktree.join("memory/dreamt.md"), "dreamt")
        .unwrap();
    // A dream took it home to its own profile's main.
    let at = realm.at;
    run::run(
        realm.db(),
        &layout,
        &Job::BringHome { agent: lead.agent },
        at,
    )
    .unwrap();
    std::fs::write(worktree.join("memory/later.md"), "later")
        .unwrap();
    let scribe = profile_with(
        &mut realm,
        "scribe",
        "Neat.",
        &[("memory/scribe.md", "of the scribe")],
    );

    realm
        .chief(|cx| {
            hamlet_agents::adopt(cx, lead.agent, scribe, "fits")
        })
        .unwrap();
    let own = hall::get(realm.db(), lead.profile).unwrap();
    assert!(
        !own.is_living(),
        "a blank agent's own profile is archived"
    );
    let placed = hamlet_agents::get(realm.db(), lead.agent).unwrap();
    assert_eq!((placed.profile, placed.pin), (scribe, None));
    realm.work();

    let repo = Repository::open(&layout.repository(scribe)).unwrap();
    let main = repo.tip(MAIN).unwrap().unwrap();
    let tip = repo.tip(&branch(lead.agent)).unwrap().unwrap();
    assert_eq!(repo.merge_base(tip, main).unwrap(), Some(main));
    for (path, text) in [
        ("memory/dreamt.md", "dreamt"),
        ("memory/later.md", "later"),
        ("memory/scribe.md", "of the scribe"),
    ] {
        assert_eq!(read(&worktree.join(path)).as_deref(), Some(text));
    }
    assert_eq!(repo.read(tip, CHARACTER).unwrap().unwrap(), b"Neat.");
    assert!(!worktree.join(CHARACTER).exists());
    assert_eq!(
        hamlet_agents::get(realm.db(), lead.agent).unwrap().base,
        Some(main.to_string())
    );
    // The archived profile keeps its branch, to come back with.
    let old =
        Repository::open(&layout.repository(lead.profile)).unwrap();
    assert!(old.tip(&branch(lead.agent)).unwrap().is_some());
    assert!(
        super::dreams::has_learned(realm.db(), &layout, lead.agent)
            .unwrap()
    );

    // Run again, it changes nothing.
    let at = realm.at;
    run::run(
        realm.db(),
        &layout,
        &Job::Adopt {
            agent: lead.agent,
            from: lead.profile,
        },
        at,
    )
    .unwrap();
    assert_eq!(repo.tip(&branch(lead.agent)).unwrap(), Some(tip));
}

#[test]
fn an_agent_adopted_from_a_hall_profile_leaves_its_memory_behind() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let lead = realm.found("docs", "ada");
    let ada = profile_with(
        &mut realm,
        "ada",
        "Careful.",
        &[
            ("memory/ada.md", "of ada"),
            ("skills/ada/SKILL.md", "ada"),
        ],
    );
    let scribe = profile_with(
        &mut realm,
        "scribe",
        "Neat.",
        &[
            ("memory/scribe.md", "of the scribe"),
            ("memory/MEMORY.md", "the scribe's index"),
        ],
    );
    let added = agent_of(&mut realm, &lead, ada);
    realm.work();
    let worktree = layout.worktree(&lead.hamlet, added.agent);
    assert_eq!(
        read(&worktree.join("memory/ada.md")).as_deref(),
        Some("of ada")
    );
    std::fs::write(worktree.join("memory/mine.md"), "mine").unwrap();
    // Both changed the index: the agent's side wins.
    std::fs::write(worktree.join("memory/MEMORY.md"), "my index")
        .unwrap();

    realm
        .chief(|cx| hamlet_agents::adopt(cx, added.agent, scribe, ""))
        .unwrap();
    realm.work();

    for (path, text) in [
        ("memory/mine.md", Some("mine")),
        ("memory/MEMORY.md", Some("my index")),
        ("memory/scribe.md", Some("of the scribe")),
        ("memory/ada.md", None),
        ("skills/ada/SKILL.md", None),
    ] {
        assert_eq!(
            read(&worktree.join(path)).as_deref(),
            text,
            "{path}"
        );
    }
    let repo = Repository::open(&layout.repository(scribe)).unwrap();
    let tip = repo.tip(&branch(added.agent)).unwrap().unwrap();
    let message = &repo.history(&[tip], 1).unwrap()[0].message;
    assert!(
        message.contains("kept its own memory/MEMORY.md"),
        "{message}"
    );
    // The profile it left is as it was, without its branch.
    let old = Repository::open(&layout.repository(ada)).unwrap();
    let main = old.tip(MAIN).unwrap().unwrap();
    assert_eq!(old.read(main, "memory/mine.md").unwrap(), None);
    assert!(old.read(main, "memory/ada.md").unwrap().is_some());
    assert_eq!(old.tip(&branch(added.agent)).unwrap(), None);
    assert!(hall::get(realm.db(), ada).unwrap().is_living());
}

#[test]
fn an_agent_that_adopts_itself_mid_turn_keeps_its_work() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let lead = realm.found("docs", "ada");
    let scribe = profile_with(
        &mut realm,
        "scribe",
        "Neat.",
        &[("memory/scribe.md", "of the scribe")],
    );
    realm.work();
    let worktree = layout.worktree(&lead.hamlet, lead.agent);
    // What the turn did before its call to adopt is on no branch yet.
    std::fs::create_dir_all(worktree.join("memory")).unwrap();
    std::fs::write(worktree.join("memory/before.md"), "before")
        .unwrap();
    // The call keeps its change; the graft runs before the turn
    // hears the tool's answer.
    realm
        .by(Actor::Agent(lead.agent), |cx| {
            hamlet_agents::adopt(cx, lead.agent, scribe, "fits")
        })
        .unwrap();
    realm.work();
    let repo = Repository::open(&layout.repository(scribe)).unwrap();
    let main = repo.tip(MAIN).unwrap().unwrap();
    let tip = repo.tip(&branch(lead.agent)).unwrap().unwrap();
    assert_eq!(repo.merge_base(tip, main).unwrap(), Some(main));
    for (path, text) in [
        ("memory/before.md", "before"),
        ("memory/scribe.md", "of the scribe"),
    ] {
        assert_eq!(
            read(&worktree.join(path)).as_deref(),
            Some(text),
            "{path}"
        );
        assert_eq!(
            repo.read(tip, path).unwrap().as_deref(),
            Some(text.as_bytes()),
            "{path}"
        );
    }
    // The turn goes on in the new profile's worktree, and its end
    // commits what it wrote there to the new profile's branch.
    std::fs::write(worktree.join("memory/after.md"), "after")
        .unwrap();
    let at = realm.at;
    run::run(
        realm.db(),
        &layout,
        &Job::Commit { agent: lead.agent },
        at,
    )
    .unwrap();
    let tip = repo.tip(&branch(lead.agent)).unwrap().unwrap();
    assert_eq!(
        repo.read(tip, "memory/after.md").unwrap().as_deref(),
        Some(&b"after"[..])
    );
    assert_eq!(
        read(&worktree.join("memory/after.md")).as_deref(),
        Some("after")
    );
    // The profile it left is archived with its branch kept.
    assert!(
        !hall::get(realm.db(), lead.profile).unwrap().is_living()
    );
    let old =
        Repository::open(&layout.repository(lead.profile)).unwrap();
    assert!(old.tip(&branch(lead.agent)).unwrap().is_some());
}
