use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hamlet_git::{MAIN, Repository};
use hamlet_protocol::client::{
    Bought, PackageKind, Packing, ReplyKind, RequestId,
    ServerMessage, Settle, SettlePart,
};
use hamlet_store::ids::{Actor, AgentId, HamletId};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::package::{
    Agent, CHARACTER, Contents, File, Hamlet, MANIFEST, NOTES,
    Package, Tool, Tools,
};
use super::{pack, settle};
use crate::society::addresses::wire_agent;
use crate::society::rejection::Rejection;
use crate::society::{hamlet_agents, hamlets};
use crate::testing::{Realm, Served};

fn file(path: &str, text: &str) -> File {
    File {
        path: path.into(),
        data: text.as_bytes().to_vec(),
        executable: false,
    }
}

fn scribe(character: &str, skill: &str) -> Agent {
    Agent {
        name: "scribe".into(),
        purpose: "Writes letters.".into(),
        model: None,
        files: vec![
            file(CHARACTER, character),
            file(NOTES, "the seller's notes\n"),
            file("workspace/skills/ink/SKILL.md", skill),
            File {
                executable: true,
                ..file(
                    "workspace/skills/ink/scripts/run.sh",
                    "echo\n",
                )
            },
        ],
    }
}

fn settle_of(
    listing: &str,
    version: &str,
    into: Option<&str>,
    package: &Package,
) -> Settle {
    let bytes = package.bytes().unwrap();
    Settle {
        id: RequestId::new(),
        into: into.map(Into::into),
        listing: listing.into(),
        sha256: format!("{:x}", Sha256::digest(&bytes)),
        size: bytes.len() as u64,
        title: listing.to_uppercase(),
        version: version.into(),
    }
}

fn buy(
    realm: &mut Realm,
    settle: &Settle,
    package: &Package,
) -> Result<String, Rejection> {
    let tools = realm.layout().tools();
    realm.chief(|cx| settle::settle(cx, settle, package, &tools))
}

fn bought_of(realm: &mut Realm) -> Vec<Bought> {
    settle::all_bought(realm.db()).unwrap()
}

fn living(realm: &mut Realm, hamlet: &HamletId) -> usize {
    hamlet_agents::living_in(realm.db(), hamlet).unwrap().len()
}

/// The package `packing` comes to, as the bazaar's server reads it.
fn unpacked(
    realm: &mut Realm,
    added: &[crate::tools::custom::Manifest],
    packing: &Packing,
) -> Result<Package, Rejection> {
    let layout = realm.layout();
    let chief = Actor::Chief(realm.chief);
    let plan = pack::plan(realm.db(), &layout, added, chief, packing)
        .unwrap()?;
    let bytes = pack::pack(&plan).unwrap()?;
    Ok(Package::read(&bytes).unwrap())
}

#[test]
fn an_agent_bought_moves_in_and_is_brought_up_keeping_its_notes() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let mill = realm.found("Mill", "boss");
    realm.work();
    let into = mill.hamlet.as_str().to_owned();
    let first = Package::new(Contents::Agent {
        agent: scribe("Careful.", "v1"),
    });

    // An agent needs a hamlet to move into.
    let homeless = settle_of("l_scribe", "1.0.0", None, &first);
    assert_eq!(
        buy(&mut realm, &homeless, &first),
        Err(Rejection::ChooseHamlet)
    );

    let bought = settle_of("l_scribe", "1.0.0", Some(&into), &first);
    let words = buy(&mut realm, &bought, &first).unwrap();
    assert!(words.ends_with("moved into Mill."), "{words}");
    realm.work();
    let kept = bought_of(&mut realm);
    assert_eq!((kept.len(), kept[0].kind), (1, PackageKind::Agent));
    let agent = AgentId(i64::try_from(kept[0].agents[0].0).unwrap());
    let placed = hamlet_agents::get(realm.db(), agent).unwrap();
    assert_eq!(placed.hamlet, mill.hamlet);
    assert_eq!(placed.parent, Some(mill.agent));
    let tree = layout.worktree(&mill.hamlet, agent);
    let notes = std::fs::read_to_string(tree.join("memory/notes.md"))
        .unwrap();
    assert!(notes.contains("the seller's notes"));
    assert!(tree.join("skills/ink/scripts/run.sh").is_file());

    // The same settle again is the same answer and adds no one;
    // another under its id is rejected.
    assert_eq!(buy(&mut realm, &bought, &first), Ok(words));
    assert_eq!(living(&mut realm, &mill.hamlet), 2);
    let reused = Settle {
        version: "9.0.0".into(),
        ..bought.clone()
    };
    assert_eq!(
        buy(&mut realm, &reused, &first),
        Err(Rejection::RequestReused)
    );

    // A new version brings up its character and skills, where the
    // agent lives; its notes are its own now.
    std::fs::write(
        tree.join("memory/notes.md"),
        "---\ndescription: Mine\n---\n\nmine now\n",
    )
    .unwrap();
    let second = Package::new(Contents::Agent {
        agent: scribe("Bolder.", "v2"),
    });
    let update = settle_of("l_scribe", "1.1.0", Some(&into), &second);
    let words = buy(&mut realm, &update, &second).unwrap();
    assert!(words.ends_with("is up to version 1.1.0."), "{words}");
    realm.work();
    assert_eq!(living(&mut realm, &mill.hamlet), 2);
    let skill =
        std::fs::read_to_string(tree.join("skills/ink/SKILL.md"))
            .unwrap();
    assert!(skill.contains("v2"));
    let notes = std::fs::read_to_string(tree.join("memory/notes.md"))
        .unwrap();
    assert!(notes.contains("mine now") && !notes.contains("seller"));
    let repo =
        Repository::open(&layout.repository(placed.profile)).unwrap();
    let tip = repo.tip(MAIN).unwrap().unwrap();
    assert_eq!(
        repo.read(tip, "CHARACTER.md").unwrap().unwrap(),
        b"Bolder."
    );
    let kept = bought_of(&mut realm);
    assert_eq!((kept.len(), kept[0].version.as_str()), (1, "1.1.0"));

    // Another listing of an agent of the same name is another agent.
    let other = settle_of("l_other", "1.0.0", Some(&into), &first);
    buy(&mut realm, &other, &first).unwrap();
    assert_eq!(living(&mut realm, &mill.hamlet), 3);
    realm.work();

    // Packed back, it is what was bought, with its own notes.
    let packing = Packing::Agent {
        agent: wire_agent(agent),
        notes: true,
    };
    let Contents::Agent { agent: packed } =
        unpacked(&mut realm, &[], &packing).unwrap().contents
    else {
        panic!("not an agent");
    };
    assert_eq!(packed.name, "scribe");
    assert_eq!(packed.text(CHARACTER).unwrap(), "Bolder.");
    assert!(packed.text(NOTES).unwrap().contains("mine now"));
    assert!(
        packed
            .files
            .iter()
            .any(|f| f.path == "workspace/skills/ink/scripts/run.sh")
    );
}

#[test]
fn a_hamlet_bought_is_founded_with_all_its_agents_know() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let agent = |name: &str| Agent {
        name: name.into(),
        ..scribe("Works.", "v1")
    };
    let mill = Hamlet {
        name: "mill".into(),
        title: "The Mill: works".into(),
        kind: "Workshop".into(),
        purpose: "Grind.".into(),
        seed: "7".into(),
        lead: agent("boss"),
        agents: vec![agent("miller")],
    };
    let sold = Package::new(Contents::Hamlet {
        hamlet: mill.clone(),
    });
    let first = settle_of("l_mill", "1.0.0", None, &sold);
    let words = buy(&mut realm, &first, &sold).unwrap();
    assert!(
        words.starts_with("The Mill works stands in your realm"),
        "{words}"
    );
    realm.work();
    let kept = bought_of(&mut realm);
    let id = HamletId(kept[0].hamlet.clone().unwrap());
    assert_eq!(kept[0].agents.len(), 2);
    let found = hamlets::get(realm.db(), &id).unwrap();
    assert_eq!(found.name, "The Mill works");
    for bought in &kept[0].agents {
        let agent = AgentId(i64::try_from(bought.0).unwrap());
        let tree = layout.worktree(&id, agent);
        let notes =
            std::fs::read_to_string(tree.join("memory/notes.md"))
                .unwrap();
        assert!(notes.contains("the seller's notes"));
        assert!(tree.join("skills/ink/SKILL.md").is_file());
    }

    // An agent a new version has besides joins under the lead.
    let newer = Package::new(Contents::Hamlet {
        hamlet: Hamlet {
            agents: vec![agent("miller"), agent("carter")],
            ..mill
        },
    });
    let update = settle_of("l_mill", "2.0.0", None, &newer);
    let words = buy(&mut realm, &update, &newer).unwrap();
    assert_eq!(words, "The Mill works is up to version 2.0.0.");
    realm.work();
    assert_eq!(living(&mut realm, &id), 3);
    assert_eq!(bought_of(&mut realm)[0].agents.len(), 3);

    // Another listing of a hamlet of that name is another hamlet.
    let other = settle_of("l_other", "1.0.0", None, &sold);
    buy(&mut realm, &other, &sold).unwrap();
    assert_eq!(hamlets::all(realm.db()).unwrap().len(), 2);
    realm.work();

    let packing = Packing::Hamlet {
        hamlet: id.to_string(),
        kind: "Workshop".into(),
        notes: false,
    };
    let Contents::Hamlet { hamlet } =
        unpacked(&mut realm, &[], &packing).unwrap().contents
    else {
        panic!("not a hamlet");
    };
    assert_eq!(hamlet.title, "The Mill works");
    assert_eq!(hamlet.lead.name, "boss");
    assert_eq!(hamlet.agents.len(), 2);
    assert!(hamlet.lead.text(NOTES).is_none());
}

#[test]
fn tools_bought_join_the_tools_added_by_hand() {
    let mut realm = Realm::new();
    let layout = realm.layout();
    let manifest = json!({
        "name": "cal", "description": "Dates.", "exec": ["sh", "run.sh"]
    });
    let sold = Package::new(Contents::Tools {
        tools: Tools {
            tools: vec![Tool {
                name: "cal".into(),
                files: vec![
                    file(MANIFEST, &manifest.to_string()),
                    file("run.sh", "date\n"),
                ],
            }],
        },
    });
    let first = settle_of("l_cal", "1.0.0", None, &sold);
    let words = buy(&mut realm, &first, &sold).unwrap();
    assert_eq!(words, "Every agent can use cal now.");
    realm.work();
    assert!(layout.tools().join("cal/run.sh").is_file());
    let (added, faults) = crate::tools::custom::load(layout.root());
    assert!(faults.is_empty(), "{faults:?}");
    assert_eq!(added[0].spec.name, "cal");

    // A tool of the name from elsewhere is rejected; the same listing
    // replaces its own.
    let other = settle_of("l_other", "1.0.0", None, &sold);
    assert_eq!(
        buy(&mut realm, &other, &sold),
        Err(Rejection::ToolTaken { name: "cal".into() })
    );
    let update = settle_of("l_cal", "1.1.0", None, &sold);
    let words = buy(&mut realm, &update, &sold).unwrap();
    assert_eq!(words, "cal is up to version 1.1.0.");
    realm.work();

    let packing = Packing::Tools {
        tools: vec!["cal".into()],
    };
    let Contents::Tools { tools: packed } =
        unpacked(&mut realm, &added, &packing).unwrap().contents
    else {
        panic!("not tools");
    };
    assert!(packed.tools[0].files.iter().any(|f| f.path == "run.sh"));
    let missing = Packing::Tools {
        tools: vec!["nope".into()],
    };
    assert_eq!(
        unpacked(&mut realm, &added, &missing).err(),
        Some(Rejection::NoToolToPack {
            name: "nope".into()
        })
    );
}

#[tokio::test]
async fn parts_that_do_not_make_the_package_announced_are_rejected() {
    let mut served = Served::new();
    let package = Package::new(Contents::Agent {
        agent: scribe("Careful.", "v1"),
    });
    let bytes = package.bytes().unwrap();
    let begin = |served: &mut Served, settle: &Settle| {
        let begun = served.core().settle_begin(1, settle.clone());
        served.settle();
        let ServerMessage::Reply(begun) = begun.unwrap() else {
            panic!("no reply");
        };
        begun.upload.expect("an upload")
    };
    let send = |served: &mut Served, upload: &str, offset: usize| {
        let part = SettlePart {
            data: STANDARD.encode(&bytes[offset..]),
            id: RequestId::new(),
            offset: offset as u64,
            upload: upload.into(),
        };
        let ServerMessage::Reply(reply) =
            served.core().settle_part(1, part).unwrap()
        else {
            panic!("no reply");
        };
        served.settle();
        reply
    };

    // Bytes that are not the announced SHA-256 settle nothing.
    let mut wrong =
        settle_of("l_scribe", "1.0.0", Some("x"), &package);
    wrong.sha256 = "0".repeat(64);
    let upload = begin(&mut served, &wrong);
    let answer = send(&mut served, &upload, 0);
    assert_eq!(answer.kind, ReplyKind::Error);
    assert_eq!(answer.text, Rejection::PackageMismatch.to_string());

    // A part out of order is rejected and the package stays awaited.
    let settle = settle_of("l_scribe", "1.0.0", Some("x"), &package);
    let upload = begin(&mut served, &settle);
    let answer = send(&mut served, &upload, 10);
    assert_eq!(answer.kind, ReplyKind::Error);
    assert_eq!(
        answer.text,
        Rejection::PackageContinuesAt { received: 0 }.to_string()
    );
}
