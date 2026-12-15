use hamlet_store::ids::{Actor, AgentId, HamletId};

use super::addresses::{self, Reach};
use super::agents::{self, Effort, EndHow};
use super::channels::{self, Agreed, Way};
use super::hamlet_agents::{
    self, LastDream, NewAgent, ProfileChoice, Spec,
};
use super::hamlets::{self, Founding};
use super::rejection::Rejection;
use super::workers::{self, Start, Starter};
use super::{authority, chiefs, dreams, hall, merges, tree};
use crate::conversations::{chats, models};
use crate::realm::change::{Change, Done};
use crate::realm::settings::{
    EffectiveSettings, Overrides, Settings,
};
use crate::testing::Realm;

/// Founds a hamlet named `name` under a new lead named `lead`:
/// its id and its lead.
fn found(
    realm: &mut Realm,
    name: &str,
    lead: &str,
) -> (HamletId, AgentId) {
    let lead = realm.found(name, lead);
    (lead.hamlet, lead.agent)
}

/// Adds an agent of the profile `profile`, new or existing, under
/// `parent` in `hamlet`.
fn add(
    realm: &mut Realm,
    hamlet: &HamletId,
    parent: AgentId,
    profile: ProfileChoice,
) -> Result<NewAgent, Rejection> {
    let (owner, hamlet) = (realm.chief, hamlet.clone());
    realm.chief(|cx| {
        hamlet_agents::add(
            cx,
            Spec {
                hamlet,
                parent: Some(parent),
                profile,
                purpose: "Help".into(),
                reason: "needed".into(),
                owner,
            },
        )
    })
}

fn new(name: &str) -> ProfileChoice {
    ProfileChoice::Blank {
        name: name.into(),
        character: String::new(),
    }
}

/// A new profile of the Hall named `name`, which, unlike a blank
/// agent's, can have another agent added.
fn of_hall(realm: &mut Realm, name: &str) -> ProfileChoice {
    let chief = realm.chief;
    let profile = realm
        .chief(|cx| hall::make(cx, name, chief, "", None))
        .unwrap();
    ProfileChoice::Existing { profile, pin: None }
}

fn end(cx: &mut Change<'_>, id: AgentId) -> Done<()> {
    hamlet_agents::end(
        cx,
        id,
        EndHow::Ended,
        LastDream::Without,
        "done",
    )
}

fn name(realm: &mut Realm, id: AgentId) -> String {
    addresses::name_of(realm.db(), id).unwrap()
}

fn find(
    realm: &mut Realm,
    text: &str,
    here: Option<&HamletId>,
) -> Result<AgentId, Rejection> {
    let address = addresses::parse(text)?;
    addresses::resolve(realm.db(), &address, here, Reach::Living)
        .unwrap()
}

#[test]
fn an_agent_is_addressed_by_its_id_never_by_name() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada");
    let docs = lead.hamlet.clone();
    // A hamlet's id is made for it: not its name.
    assert_ne!(docs.as_str(), "docs");
    let scouting = of_hall(&mut realm, "scout");
    let scout = add(&mut realm, &docs, lead.agent, scouting).unwrap();
    let again = add(
        &mut realm,
        &docs,
        lead.agent,
        ProfileChoice::Existing {
            profile: scout.profile,
            pin: None,
        },
    )
    .unwrap();
    assert_eq!(scout.profile, again.profile);
    assert_eq!(
        name(&mut realm, lead.agent),
        format!("agent#{} (ada)", lead.agent)
    );
    assert_eq!(
        name(&mut realm, again.agent),
        format!("agent#{} (scout)", again.agent)
    );
    assert_eq!(
        find(&mut realm, &format!("agent#{}", again.agent), None),
        Ok(again.agent)
    );
    assert!(matches!(
        find(&mut realm, "scout", Some(&docs)),
        Err(Rejection::BadAddress { .. })
    ));
    assert!(matches!(
        find(&mut realm, "agent#999", None),
        Err(Rejection::NoOne { .. })
    ));
    // The Hand is no agent of a hamlet.
    let hand = format!("agent#{}", realm.hand);
    assert!(matches!(
        find(&mut realm, &hand, None),
        Err(Rejection::NoOne { .. })
    ));
    assert_eq!(
        find(&mut realm, &format!("lead@{docs}"), None),
        Ok(lead.agent)
    );
    assert!(matches!(
        find(&mut realm, "lead@docs", None),
        Err(Rejection::BadAddress { .. })
    ));
    assert_eq!(find(&mut realm, "hand", None), Ok(realm.hand));
    // A name is a label: it may repeat, and a profile's is its id.
    let twin =
        add(&mut realm, &docs, lead.agent, new("scout")).unwrap();
    assert_ne!(twin.profile, scout.profile);
    assert_eq!(
        addresses::parse_profile(&format!(
            "profile#{}",
            twin.profile
        )),
        Ok(twin.profile)
    );
    assert!(addresses::parse_profile("scout").is_err());
}

#[test]
fn a_profile_is_renamed_without_changing_its_address() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada");
    realm
        .chief(|cx| hall::rename(cx, lead.profile, "Ada Lovelace"))
        .unwrap();
    assert_eq!(
        name(&mut realm, lead.agent),
        format!("agent#{} (Ada Lovelace)", lead.agent)
    );
    assert!(matches!(
        realm.chief(|cx| hall::rename(cx, lead.profile, "a: b")),
        Err(Rejection::BadName { .. })
    ));
}

#[test]
fn the_tree_heals_when_a_parent_ends() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let top = add(&mut realm, &docs, lead, new("top")).unwrap().agent;
    let mid = add(&mut realm, &docs, top, new("mid")).unwrap().agent;
    let low = add(&mut realm, &docs, mid, new("low")).unwrap().agent;
    assert_eq!(tree::parent(realm.db(), low).unwrap(), Some(mid));
    assert_eq!(
        realm.chief(|cx| hamlet_agents::end(
            cx,
            lead,
            EndHow::Ended,
            LastDream::Without,
            "done"
        )),
        Err(Rejection::EndingLead)
    );
    realm.chief(|cx| end(cx, mid)).unwrap();
    assert_eq!(tree::parent(realm.db(), low).unwrap(), Some(top));
    assert!(tree::is_above(realm.db(), lead, low).unwrap());
    // Back under its old parent, which still lives.
    realm
        .chief(|cx| hamlet_agents::come_back(cx, mid, "again"))
        .unwrap();
    assert_eq!(tree::parent(realm.db(), mid).unwrap(), Some(top));
}

#[test]
fn an_agent_moves_under_another_and_the_tree_stays_a_tree() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let a = add(&mut realm, &docs, lead, new("a")).unwrap().agent;
    let b = add(&mut realm, &docs, lead, new("b")).unwrap().agent;
    let c = add(&mut realm, &docs, a, new("c")).unwrap().agent;
    let d = add(&mut realm, &docs, c, new("d")).unwrap().agent;
    let (_, outsider) = found(&mut realm, "far", "bea");
    let reparent = |realm: &mut Realm, actor, id, to| {
        realm.by(actor, |cx| {
            hamlet_agents::reparent(cx, id, to, "tidier")
        })
    };
    // Where it is, itself, its own descendants, the lead, a stranger
    // from another hamlet.
    assert!(matches!(
        reparent(&mut realm, Actor::Realm, c, a),
        Err(Rejection::AlreadyUnder { .. })
    ));
    assert!(matches!(
        reparent(&mut realm, Actor::Realm, a, a),
        Err(Rejection::UnderItself { .. })
    ));
    assert!(matches!(
        reparent(&mut realm, Actor::Realm, a, d),
        Err(Rejection::UnderItself { .. })
    ));
    assert_eq!(
        reparent(&mut realm, Actor::Realm, lead, b),
        Err(Rejection::MovingLead)
    );
    assert!(matches!(
        reparent(&mut realm, Actor::Realm, a, outsider),
        Err(Rejection::OtherHamlet { .. })
    ));
    // A parent moves inside its own subtree only.
    assert!(matches!(
        reparent(&mut realm, Actor::Agent(a), c, b),
        Err(Rejection::NotParent { .. })
    ));
    assert!(matches!(
        reparent(&mut realm, Actor::Agent(b), c, b),
        Err(Rejection::NotParent { .. })
    ));
    reparent(&mut realm, Actor::Agent(a), d, a).unwrap();
    assert_eq!(tree::parent(realm.db(), d).unwrap(), Some(a));
    // The lead moves anyone under anyone, and the agents under the
    // one moved go with it.
    reparent(&mut realm, Actor::Agent(lead), a, b).unwrap();
    assert_eq!(tree::parent(realm.db(), a).unwrap(), Some(b));
    assert!(tree::is_above(realm.db(), b, c).unwrap());
    assert!(tree::is_above(realm.db(), b, d).unwrap());
}

#[test]
fn a_new_lead_takes_the_root_and_the_old_one_stays_under_it() {
    let mut realm = Realm::new();
    let (docs, old) = found(&mut realm, "docs", "ada");
    let next = add(&mut realm, &docs, old, new("bo")).unwrap().agent;
    let other = add(&mut realm, &docs, old, new("cy")).unwrap().agent;
    realm
        .chief(|cx| {
            hamlet_agents::set_lead(cx, &docs, next, "steadier")
        })
        .unwrap();
    assert_eq!(tree::lead(realm.db(), &docs).unwrap(), next);
    assert_eq!(tree::parent(realm.db(), next).unwrap(), None);
    assert_eq!(tree::parent(realm.db(), old).unwrap(), Some(next));
    assert_eq!(tree::parent(realm.db(), other).unwrap(), Some(next));
    assert_eq!(
        tree::children(realm.db(), None).unwrap(),
        vec![next],
        "the Hand is above the new lead"
    );
}

#[test]
fn a_removed_hamlet_comes_back_whole_only_while_its_profiles_live() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada");
    let docs = lead.hamlet.clone();
    let scout =
        add(&mut realm, &docs, lead.agent, new("scout")).unwrap();
    realm
        .chief(|cx| hamlets::remove(cx, &docs, "done"))
        .unwrap();
    for id in [lead.agent, scout.agent] {
        let ended = agents::get(realm.db(), id).unwrap();
        assert_eq!(ended.ended_how, Some(EndHow::Hamlet));
    }
    assert!(matches!(
        find(&mut realm, &format!("agent#{}", scout.agent), None),
        Err(Rejection::NoOne { .. })
    ));
    realm
        .chief(|cx| hall::archive(cx, scout.profile, "retired"))
        .unwrap();
    assert!(matches!(
        realm.chief(|cx| hamlets::restore(cx, &docs, "again")),
        Err(Rejection::ProfileGone { .. })
    ));
    realm
        .chief(|cx| hall::restore(cx, scout.profile, "back"))
        .unwrap();
    realm
        .chief(|cx| hamlets::restore(cx, &docs, "again"))
        .unwrap();
    assert_eq!(
        tree::parent(realm.db(), scout.agent).unwrap(),
        Some(lead.agent)
    );
    assert_eq!(tree::lead(realm.db(), &docs).unwrap(), lead.agent);
    realm
        .chief(|cx| hamlets::remove(cx, &docs, "done"))
        .unwrap();
    realm.chief(|cx| hamlets::erase(cx, &docs)).unwrap();
    assert!(agents::get(realm.db(), scout.agent).unwrap().erased);
    assert_eq!(
        name(&mut realm, scout.agent),
        format!("agent#{}", scout.agent)
    );
    // Its name is free again, under an id never given before.
    let chief = realm.chief;
    let again = realm
        .chief(|cx| {
            hamlets::found(
                cx,
                Founding {
                    name: "docs".into(),
                    chief,
                    lead: new("zed"),
                    purpose: "again".into(),
                },
            )
        })
        .unwrap();
    assert_ne!(again.hamlet, docs);
}

#[test]
fn a_hamlet_must_have_a_name() {
    let mut realm = Realm::new();
    let chief = realm.chief;
    for name in ["", "  ", "a: b"] {
        assert!(matches!(
            realm.chief(|cx| hamlets::found(
                cx,
                Founding {
                    name: name.into(),
                    chief,
                    lead: new("ada"),
                    purpose: "Build it".into(),
                }
            )),
            Err(Rejection::BadName { .. })
        ));
    }
    let docs = realm.found("docs", "ada").hamlet;
    assert!(matches!(
        realm.chief(|cx| hamlets::rename(cx, &docs, " ")),
        Err(Rejection::BadName { .. })
    ));
    realm
        .chief(|cx| hamlets::rename(cx, &docs, "Docs site"))
        .unwrap();
    let named = hamlets::get(realm.db(), &docs).unwrap().name;
    assert_eq!(named, "Docs site");
}

#[test]
fn a_profile_leaves_with_its_agents_and_comes_back_with_them() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let site = realm.found("site", "bea").hamlet;
    let scouting = of_hall(&mut realm, "scout");
    let scout = add(&mut realm, &docs, lead, scouting).unwrap();
    let site_lead = tree::lead(realm.db(), &site).unwrap();
    let there = add(
        &mut realm,
        &site,
        site_lead,
        ProfileChoice::Existing {
            profile: scout.profile,
            pin: None,
        },
    )
    .unwrap();
    let ada = hamlet_agents::get(realm.db(), lead).unwrap().profile;
    assert_eq!(
        realm.chief(|cx| hall::archive(cx, ada, "retired")),
        Err(Rejection::EndingLead),
        "a lead's profile stays while it holds the office"
    );
    realm
        .chief(|cx| hall::archive(cx, scout.profile, "retired"))
        .unwrap();
    assert!(
        !agents::get(realm.db(), there.agent).unwrap().is_living()
    );
    realm
        .chief(|cx| hall::restore(cx, scout.profile, "back"))
        .unwrap();
    assert!(
        agents::get(realm.db(), scout.agent).unwrap().is_living()
    );
    assert!(
        agents::get(realm.db(), there.agent).unwrap().is_living()
    );
}

#[test]
fn channels_follow_the_tree_and_join_hamlets_once_both_leads_agree() {
    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let (site, bea) = found(&mut realm, "site", "bea");
    let scout =
        add(&mut realm, &docs, ada, new("scout")).unwrap().agent;
    let mill =
        add(&mut realm, &docs, ada, new("mill")).unwrap().agent;
    let far = add(&mut realm, &site, bea, new("far")).unwrap().agent;
    let hand = realm.hand;
    let db = realm.db();
    assert_eq!(
        channels::way(db, scout, ada).unwrap(),
        Some(Way::Tree)
    );
    assert_eq!(
        channels::way(db, hand, ada).unwrap(),
        Some(Way::Tree)
    );
    assert_eq!(
        channels::way(db, ada, bea).unwrap(),
        Some(Way::Leads)
    );
    assert_eq!(channels::way(db, scout, mill).unwrap(), None);
    assert_eq!(channels::way(db, hand, scout).unwrap(), None);

    let opened = realm
        .by(Actor::Agent(ada), |cx| {
            channels::open(cx, scout, mill, "pair", None)
        })
        .unwrap();
    assert_eq!(
        channels::way(realm.db(), mill, scout).unwrap(),
        Some(Way::Channel(opened))
    );
    assert!(matches!(
        realm.chief(|cx| channels::open(cx, scout, far, "x", None)),
        Err(Rejection::OtherHamlet { .. })
    ));
    let first = realm
        .by(Actor::Agent(ada), |cx| {
            channels::agree(cx, ada, scout, far, "trade", None)
        })
        .unwrap();
    assert_eq!(first, Agreed::Waiting);
    assert_eq!(channels::way(realm.db(), scout, far).unwrap(), None);
    let second = realm
        .by(Actor::Agent(bea), |cx| {
            channels::agree(cx, bea, scout, far, "trade", None)
        })
        .unwrap();
    let Agreed::Opened(channel) = second else {
        panic!("both agreed")
    };
    assert_eq!(
        channels::way(realm.db(), far, scout).unwrap(),
        Some(Way::Channel(channel))
    );
}

#[test]
fn a_worker_starts_no_worker_and_works_where_its_starter_does() {
    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let start = |starter| Start {
        starter,
        hamlet: None,
        brief: "Count the files".into(),
        tools: vec!["read".into()],
        model: None,
        waits: true,
        call: None,
    };
    let worker = realm
        .by(Actor::Agent(ada), |cx| {
            workers::start(cx, start(Starter::Agent(ada)))
        })
        .unwrap();
    let found = workers::get(realm.db(), worker).unwrap();
    assert_eq!(found.hamlet, Some(docs.clone()));
    assert_eq!(found.starter, Some(ada));
    assert_eq!(
        realm.by(Actor::Agent(worker), |cx| {
            workers::start(cx, start(Starter::Agent(worker)))
        }),
        Err(Rejection::Worker)
    );
    let hand = realm.hand;
    let by_hand = realm
        .by(Actor::Agent(hand), |cx| {
            workers::start(cx, start(Starter::Agent(hand)))
        })
        .unwrap();
    assert_eq!(
        workers::get(realm.db(), by_hand).unwrap().hamlet,
        None
    );
}

#[test]
fn a_profile_an_agent_makes_waits_at_the_harbor_until_let_in() {
    use crate::society::oversight::{self, WaitKind};
    let mut realm = Realm::new();
    let (_, lead) = found(&mut realm, "docs", "ada");
    let chief = realm.chief;
    // The Hand makes profiles for the chiefs: they move in at once.
    let hand = realm.hand;
    let kept = realm
        .by(Actor::Agent(hand), |cx| {
            hall::make(cx, "kept", chief, "", None)
        })
        .unwrap();
    let arrival = |realm: &mut Realm, id| {
        hall::get(realm.db(), id).unwrap().arrival
    };
    assert_eq!(arrival(&mut realm, kept), hall::Arrival::Housed);
    let sam = realm
        .by(Actor::Agent(lead), |cx| {
            hall::make(cx, "sam", chief, "", None)
        })
        .unwrap();
    assert_eq!(arrival(&mut realm, sam), hall::Arrival::Waiting);
    let waits = |realm: &mut Realm| {
        oversight::open(realm.db()).unwrap().iter().any(|w| {
            w.kind == WaitKind::Newcomer && w.profile == Some(sam)
        })
    };
    assert!(waits(&mut realm));
    realm.chief(|cx| hall::welcome(cx, sam, "")).unwrap();
    assert_eq!(arrival(&mut realm, sam), hall::Arrival::Housed);
    assert!(!waits(&mut realm));
    // A chief can send it back again.
    realm
        .chief(|cx| hall::turn_away(cx, sam, "not yet"))
        .unwrap();
    assert_eq!(arrival(&mut realm, sam), hall::Arrival::Turned);
}

#[test]
fn a_parent_leaves_an_agent_on_a_chiefs_task_alone() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let bo = add(&mut realm, &docs, lead, new("bo")).unwrap().agent;
    let cy = add(&mut realm, &docs, lead, new("cy")).unwrap().agent;
    let env = EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    };
    let chief = realm.chief;
    realm
        .chief(|cx| {
            chats::say(
                cx,
                &env,
                bo,
                chief,
                "r1",
                "Count the files.",
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    // Unanswered, the chief's line keeps it from its parent.
    let protected = Err(Rejection::OnChiefsTask {
        name: format!("agent#{bo} (bo)"),
    });
    let ended = realm.by(Actor::Agent(lead), |cx| end(cx, bo));
    assert_eq!(ended, protected);
    let merged = realm.by(Actor::Agent(lead), |cx| {
        merges::merge(cx, cy, bo, "they overlap").map(|m| m.map(drop))
    });
    assert_eq!(merged, protected);
    // A chief may.
    realm.chief(|cx| end(cx, bo)).unwrap();
}

#[test]
fn an_agent_without_a_purpose_takes_its_first_message() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let owner = realm.chief;
    let bo = realm
        .chief(|cx| {
            hamlet_agents::add(
                cx,
                Spec {
                    hamlet: docs.clone(),
                    parent: Some(lead),
                    profile: new("bo"),
                    purpose: String::new(),
                    reason: String::new(),
                    owner,
                },
            )
        })
        .unwrap()
        .agent;
    let env = EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    };
    for (request, text) in
        [("r1", "\nSort the shelves.\nThen rest."), ("r2", "Sweep.")]
    {
        realm
            .chief(|cx| {
                chats::say(cx, &env, bo, owner, request, text)?;
                Ok(Ok(()))
            })
            .unwrap();
    }
    let purpose = hamlet_agents::get(realm.db(), bo).unwrap().purpose;
    assert_eq!(purpose, "Sort the shelves.");
}

#[test]
fn an_agents_own_effort_wins_and_the_realms_fills_in() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let bo = add(&mut realm, &docs, lead, new("bo")).unwrap().agent;
    let settings = Settings {
        effort: Some(Effort::Low),
        ..Settings::default()
    };
    let effort = |realm: &mut Realm, agent| {
        models::effort_of(realm.db(), &settings, agent).unwrap()
    };
    assert_eq!(effort(&mut realm, bo), Some(Effort::Low));
    realm
        .chief(|cx| agents::set_effort(cx, bo, Some(Effort::Max)))
        .unwrap();
    assert_eq!(effort(&mut realm, bo), Some(Effort::Max));
    assert_eq!(effort(&mut realm, lead), Some(Effort::Low));
    // A worker thinks as hard as its starter unless it was told.
    let worker = realm
        .by(Actor::Agent(bo), |cx| {
            workers::start(
                cx,
                Start {
                    starter: Starter::Agent(bo),
                    hamlet: None,
                    brief: "Count the files".into(),
                    tools: vec![],
                    model: None,
                    waits: true,
                    call: None,
                },
            )
        })
        .unwrap();
    assert_eq!(effort(&mut realm, worker), Some(Effort::Max));
    realm.chief(|cx| agents::set_effort(cx, bo, None)).unwrap();
    assert_eq!(effort(&mut realm, worker), Some(Effort::Low));
}

#[test]
fn an_effort_a_model_lacks_gives_way_to_the_nearest_it_has() {
    let has = [Effort::Off, Effort::Low, Effort::High];
    assert_eq!(Effort::Max.clamped(&has), Effort::High);
    assert_eq!(Effort::Minimal.clamped(&has), Effort::Low);
    assert_eq!(Effort::Low.clamped(&has), Effort::Low);
    assert_eq!(Effort::High.clamped(&[Effort::Off]), Effort::Off);
}

#[test]
fn only_a_chief_of_the_hamlet_steers_its_agents() {
    let mut realm = Realm::new();
    let (_, lead) = found(&mut realm, "docs", "ada");
    let other = chiefs::ensure(realm.db(), "sam", 2).unwrap();
    let hand = realm.hand;
    let (own, other) =
        (Actor::Chief(realm.chief), Actor::Chief(other));
    let db = realm.db();
    assert!(authority::may_steer(db, own, lead).unwrap());
    assert!(!authority::may_steer(db, other, lead).unwrap());
    // The Hand serves every chief of the realm.
    assert!(authority::may_steer(db, other, hand).unwrap());
}

#[test]
fn the_hand_does_what_a_chief_does_but_steer_itself() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let (hand, agent) =
        (Actor::Agent(realm.hand), Actor::Agent(lead));
    let the_hand = realm.hand;
    let db = realm.db();
    assert!(authority::may_govern(db, hand, &docs).unwrap());
    assert!(authority::may_rule(db, hand).unwrap());
    assert!(authority::may_reach(db, hand, lead).unwrap());
    assert!(!authority::may_govern(db, agent, &docs).unwrap());
    assert!(!authority::may_rule(db, agent).unwrap());
    assert!(!authority::may_reach(db, agent, the_hand).unwrap());
    assert!(!authority::may_steer(db, hand, the_hand).unwrap());
}

#[test]
fn a_hamlet_works_on_folders_in_the_order_they_were_added() {
    let mut realm = Realm::new();
    let (docs, _) = found(&mut realm, "docs", "ada");
    for folder in ["/tmp/b", "/tmp/a", "/tmp/c"] {
        let docs = docs.clone();
        realm
            .chief(|cx| hamlets::add_folder(cx, &docs, folder, ""))
            .unwrap();
    }
    let db = realm.db();
    assert_eq!(
        hamlets::working(db, &docs).unwrap(),
        ["/tmp/b", "/tmp/a", "/tmp/c"]
    );
    // Adding one it works on already keeps its place.
    let again = docs.clone();
    realm
        .chief(|cx| hamlets::add_folder(cx, &again, "/tmp/b", ""))
        .unwrap();
    // Dropping the first makes the next the project, and keeps it
    // among those worked on before.
    let dropping = docs.clone();
    realm
        .chief(|cx| hamlets::drop_folder(cx, &dropping, "/tmp/b"))
        .unwrap();
    let db = realm.db();
    assert_eq!(
        hamlets::working(db, &docs).unwrap(),
        ["/tmp/a", "/tmp/c"]
    );
    assert_eq!(hamlets::folders(db, &docs).unwrap(), ["/tmp/b"]);
    let dropping = docs.clone();
    let refused = realm
        .chief(|cx| hamlets::drop_folder(cx, &dropping, "/tmp/b"))
        .unwrap_err();
    assert!(matches!(refused, Rejection::NotWorkedOn { .. }));
    // Replacing them all leaves the one.
    let only = docs.clone();
    realm
        .chief(|cx| hamlets::set_folder(cx, &only, Some("/tmp/c")))
        .unwrap();
    assert_eq!(
        hamlets::working(realm.db(), &docs).unwrap(),
        ["/tmp/c"]
    );
}

#[test]
fn an_agent_starts_as_its_parent_is_but_never_with_full_access() {
    use super::access::Access;
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let db = realm.db();
    assert_eq!(
        hamlet_agents::get(db, lead).unwrap().access,
        Access::Supervised
    );
    realm
        .chief(|cx| hamlet_agents::set_access(cx, lead, Access::Full))
        .unwrap();
    let child = add(&mut realm, &docs, lead, new("bob")).unwrap();
    let db = realm.db();
    assert_eq!(
        hamlet_agents::get(db, child.agent).unwrap().access,
        Access::Auto
    );
    assert!(!hamlet_agents::any_supervised(db, &docs).unwrap());
}

#[test]
fn adopting_is_refused_where_it_cannot_be() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let chief = realm.chief;
    let make = |realm: &mut Realm,
                actor: Actor,
                owner,
                name: &str| {
        let name = name.to_owned();
        realm
            .by(actor, |cx| hall::make(cx, &name, owner, "", None))
            .unwrap()
    };
    let label = |realm: &mut Realm, id| {
        hall::get(realm.db(), id).unwrap().label()
    };
    let mine = make(&mut realm, Actor::Chief(chief), chief, "mine");
    let bo = add(&mut realm, &docs, lead, new("bo")).unwrap();
    let adopt = |realm: &mut Realm, agent, profile| {
        realm.chief(|cx| hamlet_agents::adopt(cx, agent, profile, ""))
    };

    // Another chief's profile.
    let other = chiefs::ensure(realm.db(), "cy", 2).unwrap();
    let theirs =
        make(&mut realm, Actor::Chief(other), other, "theirs");
    let name = label(&mut realm, theirs);
    assert_eq!(
        adopt(&mut realm, bo.agent, theirs),
        Err(Rejection::ProfileNotOwn { name })
    );
    // One at the harbor.
    let waiting = make(&mut realm, Actor::Agent(lead), chief, "new");
    let name = label(&mut realm, waiting);
    assert_eq!(
        adopt(&mut realm, bo.agent, waiting),
        Err(Rejection::AtHarbor { name })
    );
    // A blank agent's own.
    let name = label(&mut realm, bo.profile);
    let lead_profile =
        hamlet_agents::get(realm.db(), lead).unwrap().profile;
    assert_eq!(
        adopt(&mut realm, lead, bo.profile),
        Err(Rejection::Apart { name })
    );
    // An archived one.
    let gone = make(&mut realm, Actor::Chief(chief), chief, "gone");
    realm.chief(|cx| hall::archive(cx, gone, "old")).unwrap();
    let name = label(&mut realm, gone);
    assert_eq!(
        adopt(&mut realm, bo.agent, gone),
        Err(Rejection::ProfileGone { name })
    );
    // Mid-turn.
    let env = EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    };
    realm
        .chief(|cx| {
            chats::say(
                cx,
                &env,
                lead,
                chief,
                "r1",
                "Count the files.",
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    assert_eq!(
        adopt(&mut realm, lead, mine),
        Err(Rejection::TurnRunning {
            then: "adopt it".into()
        })
    );
    // Dreaming.
    realm
        .chief(|cx| {
            dreams::begin(
                cx,
                dreams::DreamKind::Agent,
                bo.profile,
                Some(bo.agent),
                false,
            )?;
            Ok(Ok(()))
        })
        .unwrap();
    let name = addresses::name_of(realm.db(), bo.agent).unwrap();
    assert_eq!(
        adopt(&mut realm, bo.agent, mine),
        Err(Rejection::Dreaming { name })
    );
    // Already of it, and ended.
    let cys = of_hall(&mut realm, "cy");
    let cy = add(&mut realm, &docs, lead, cys).unwrap();
    let name = addresses::name_of(realm.db(), cy.agent).unwrap();
    assert_eq!(
        adopt(&mut realm, cy.agent, cy.profile),
        Err(Rejection::AlreadyOf {
            agent: name,
            profile: label(&mut realm, cy.profile),
        })
    );
    realm.chief(|cx| end(cx, cy.agent)).unwrap();
    assert!(matches!(
        adopt(&mut realm, cy.agent, mine),
        Err(Rejection::Left { .. })
    ));
    // Nothing was changed by any of them.
    assert_eq!(
        hamlet_agents::get(realm.db(), lead).unwrap().profile,
        lead_profile
    );
    assert_eq!(
        hamlet_agents::get(realm.db(), bo.agent).unwrap().profile,
        bo.profile
    );
}
