use hamlet_store::ids::{Actor, AgentId, HamletId};

use super::addresses::{self, Reach};
use super::agents::{self, Effort, EndHow};
use super::hamlet_agents::{
    self, LastDream, NewAgent, ProfileChoice, Spec,
};
use super::hamlets::{self, Founding};
use super::rejection::Rejection;
use super::roster::{self, Scope};
use super::ways::{self, Way};
use super::workers::{self, Start, Starter};
use super::{authority, chiefs, dreams, hall, merges, record, tree};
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
    addresses::resolve_text(realm.db(), text, here, Reach::Living)
        .unwrap()
}

#[test]
fn an_agent_is_addressed_by_its_id_and_a_name_alone_is_no_address() {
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
fn the_tree_stands_by_parents_children_the_hand_and_the_leads() {
    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let (site, bea) = found(&mut realm, "site", "bea");
    let scout =
        add(&mut realm, &docs, ada, new("scout")).unwrap().agent;
    let far = add(&mut realm, &site, bea, new("far")).unwrap().agent;
    let hand = realm.hand;
    let db = realm.db();
    let mut of_ada = ways::ways(db, ada).unwrap();
    of_ada.sort_by_key(|(agent, _)| *agent);
    let mut expected = vec![
        (hand, Way::Tree),
        (scout, Way::Tree),
        (bea, Way::Leads),
    ];
    expected.sort_by_key(|(agent, _)| *agent);
    assert_eq!(of_ada, expected);
    assert_eq!(
        ways::ways(db, scout).unwrap(),
        [(ada, Way::Tree)],
        "a child stands by its parent alone"
    );
    let mut of_hand = ways::ways(db, hand).unwrap();
    of_hand.sort_by_key(|(agent, _)| *agent);
    assert_eq!(
        of_hand.iter().map(|(agent, _)| *agent).collect::<Vec<_>>(),
        [ada.min(bea), ada.max(bea)]
    );
    // Standing apart stops no one sending: it only marks the tree.
    assert!(
        !ways::ways(db, far)
            .unwrap()
            .iter()
            .any(|(a, _)| *a == scout)
    );
}

#[test]
fn an_agent_is_also_named_by_its_hamlet_and_name_in_any_case() {
    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let (site, bea) = found(&mut realm, "Site v1.2", "bea");
    let scout =
        add(&mut realm, &docs, ada, new("Scout")).unwrap().agent;
    let far = add(&mut realm, &site, bea, new("Far")).unwrap().agent;
    for text in ["docs.Scout", "DOCS.scout", " Docs.SCOUT "] {
        assert_eq!(find(&mut realm, text, None), Ok(scout), "{text}");
    }
    // As shown with its words, as copied.
    assert_eq!(
        find(&mut realm, "docs.Scout (Scout)", None),
        Ok(scout)
    );
    // Names may hold dots.
    assert_eq!(find(&mut realm, "site v1.2.far", None), Ok(far));
    // Other hamlets' agents too, from anywhere.
    assert_eq!(find(&mut realm, "docs.ada", Some(&site)), Ok(ada));
    // An address is never read as names.
    assert_eq!(
        find(&mut realm, &format!("agent#{scout}"), None),
        Ok(scout)
    );
    assert_eq!(find(&mut realm, "hand", None), Ok(realm.hand));
    assert_eq!(find(&mut realm, "lead", Some(&docs)), Ok(ada));
    assert_eq!(
        find(&mut realm, &format!("lead@{site}"), None),
        Ok(bea)
    );
    assert!(matches!(
        find(&mut realm, "lead@docs.scout", None),
        Err(Rejection::BadAddress { .. })
    ));
    assert!(matches!(
        find(&mut realm, "agent#9.9", None),
        Err(Rejection::BadAddress { .. })
    ));
    // A name alone is no address.
    assert!(matches!(
        find(&mut realm, "scout", Some(&docs)),
        Err(Rejection::BadAddress { .. })
    ));
}

#[test]
fn a_shown_name_that_fits_none_or_many_agents_lists_the_candidates() {
    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let first =
        add(&mut realm, &docs, ada, new("scout")).unwrap().agent;
    let second =
        add(&mut realm, &docs, ada, new("Scout")).unwrap().agent;
    let Err(Rejection::ManyNamed {
        address,
        candidates,
    }) = find(&mut realm, "docs.scout", None)
    else {
        panic!("two agents fit")
    };
    assert_eq!(address, "docs.scout");
    for agent in [first, second] {
        assert!(
            candidates.contains(&format!("agent#{agent}")),
            "{candidates}"
        );
    }
    assert!(!candidates.contains(&format!("agent#{ada}")));
    // Neither: the hamlet's agents are the likely ones.
    let Err(Rejection::NoOneNamed { candidates, .. }) =
        find(&mut realm, "docs.nobody", None)
    else {
        panic!("no agent fits")
    };
    for agent in [ada, first, second] {
        assert!(candidates.contains(&format!("agent#{agent}")));
    }
    // A hamlet that is not known: the agents so named.
    let Err(Rejection::NoOneNamed { candidates, .. }) =
        find(&mut realm, "elsewhere.ada", None)
    else {
        panic!("no agent fits")
    };
    assert!(candidates.contains(&format!("agent#{ada}")));
    assert!(matches!(
        find(&mut realm, "elsewhere.nobody", None),
        Err(Rejection::NoOneNamed { candidates, .. })
            if candidates.is_empty()
    ));
    // An agent that ended no longer answers to its names.
    realm.chief(|cx| end(cx, first)).unwrap();
    realm.chief(|cx| end(cx, second)).unwrap();
    assert!(matches!(
        find(&mut realm, "docs.scout", None),
        Err(Rejection::NoOneNamed { .. })
    ));
}

/// What `agent` is shown of the agents in `scope` by `query`: the
/// names of the entries, in order.
fn found_by(
    realm: &mut Realm,
    agent: AgentId,
    scope: Scope,
    query: &str,
) -> Result<Vec<String>, Rejection> {
    let text =
        roster::listing(realm.db(), agent, scope, query).unwrap()?;
    let value =
        serde_json::from_str::<serde_json::Value>(&text).unwrap();
    let key = if scope == Scope::Hamlets {
        "hamlets"
    } else {
        "agents"
    };
    Ok(value[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap().to_owned())
        .collect())
}

/// docs: ada leads, scout is under ada and mill under scout; site:
/// bea leads and far is under bea.
struct Realm5 {
    realm: Realm,
    ada: AgentId,
    scout: AgentId,
    mill: AgentId,
}

fn realm_of_five() -> Realm5 {
    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let (site, bea) = found(&mut realm, "site", "bea");
    let scout =
        add(&mut realm, &docs, ada, new("scout")).unwrap().agent;
    let mill =
        add(&mut realm, &docs, scout, new("mill")).unwrap().agent;
    add(&mut realm, &site, bea, new("far")).unwrap();
    Realm5 {
        realm,
        ada,
        scout,
        mill,
    }
}

#[test]
fn agents_are_found_within_a_hamlet_a_subtree_and_the_parents() {
    let Realm5 {
        mut realm,
        ada,
        scout,
        mill,
        ..
    } = realm_of_five();
    let hand = realm.hand;
    let mut find = |agent, scope| {
        found_by(&mut realm, agent, scope, "").unwrap()
    };
    // Its own hamlet: every agent of it, and none of another.
    assert_eq!(find(scout, Scope::Hamlet), ["ada", "scout", "mill"]);
    // Itself and everything under it.
    assert_eq!(find(ada, Scope::Subtree), ["ada", "scout", "mill"]);
    assert_eq!(find(scout, Scope::Subtree), ["scout", "mill"]);
    assert_eq!(find(mill, Scope::Subtree), ["mill"]);
    // Up to the Hand, the nearest first.
    assert_eq!(find(mill, Scope::Parents), ["scout", "ada", "Hand"]);
    assert_eq!(find(ada, Scope::Parents), ["Hand"]);
    assert!(find(hand, Scope::Parents).is_empty());
    // The Hand is over every agent, and is in no hamlet.
    assert_eq!(find(hand, Scope::Subtree).len(), 6);
    assert!(matches!(
        found_by(&mut realm, hand, Scope::Hamlet, ""),
        Err(Rejection::NoHamletHere)
    ));
}

#[test]
fn every_agent_is_found_by_all_and_every_hamlet_by_hamlets() {
    let Realm5 {
        mut realm,
        scout,
        mill,
        ..
    } = realm_of_five();
    let all = found_by(&mut realm, mill, Scope::All, "").unwrap();
    assert_eq!(all[0], "Hand");
    assert_eq!(all.len(), 6);
    let hamlets =
        found_by(&mut realm, scout, Scope::Hamlets, "").unwrap();
    assert_eq!(hamlets, ["docs", "site"]);
    // A hamlet shows its lead and how many agents it holds, and
    // none of what is the chiefs'.
    let text =
        roster::listing(realm.db(), scout, Scope::Hamlets, "site")
            .unwrap()
            .unwrap();
    let site = &serde_json::from_str::<serde_json::Value>(&text)
        .unwrap()["hamlets"][0];
    assert_eq!(site["name"], "site");
    assert!(site["lead"].as_str().unwrap().contains("(bea)"));
    assert_eq!(site["agents"], 2);
    let keys = site.as_object().unwrap().keys().cloned();
    assert_eq!(
        keys.collect::<std::collections::BTreeSet<_>>(),
        ["agents", "id", "lead", "name", "purpose"]
            .map(String::from)
            .into()
    );
    // An ended agent, and a removed hamlet's, are not found.
    realm.chief(|cx| end(cx, mill)).unwrap();
    assert_eq!(
        found_by(&mut realm, scout, Scope::Hamlet, "").unwrap(),
        ["ada", "scout"]
    );
}

#[test]
fn a_query_finds_by_the_hamlets_name_the_agents_or_both_nearest_first()
 {
    let Realm5 {
        mut realm,
        ada,
        mill,
        ..
    } = realm_of_five();
    let all = |realm: &mut Realm, query: &str| {
        found_by(realm, ada, Scope::All, query).unwrap()
    };
    assert_eq!(all(&mut realm, "FAR"), ["far"]);
    // Part of the hamlet's name, then part of the agent's.
    assert_eq!(all(&mut realm, "site.f"), ["far"]);
    assert_eq!(all(&mut realm, "docs.m"), ["mill"]);
    assert!(all(&mut realm, "site.m").is_empty());
    // Letters in order, and a name before an address.
    assert_eq!(all(&mut realm, "scot"), ["scout"]);
    assert_eq!(all(&mut realm, "a")[0], "ada");
    assert!(
        all(&mut realm, &format!("agent#{mill}"))
            .contains(&"mill".to_owned())
    );
    assert!(all(&mut realm, "zzz").is_empty());
    // The Hamlets scope reads a hamlet's name and its lead's.
    assert_eq!(
        found_by(&mut realm, ada, Scope::Hamlets, "bea").unwrap(),
        ["site"]
    );
}

#[test]
fn what_a_listing_shows_is_the_name_the_place_and_the_purpose_only() {
    let Realm5 {
        mut realm,
        scout,
        mill,
        ..
    } = realm_of_five();
    let text = roster::listing(realm.db(), scout, Scope::All, "")
        .unwrap()
        .unwrap();
    let value =
        serde_json::from_str::<serde_json::Value>(&text).unwrap();
    let entry = |name: &str| {
        value["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == name)
            .unwrap()
            .clone()
    };
    let one = entry("mill");
    assert_eq!(one["address"], format!("agent#{mill}"));
    assert_eq!(one["hamlet"], "docs");
    assert_eq!(one["standing"], "your child");
    assert_eq!(one["purpose"], "Help");
    assert_eq!(one["typed"], "docs.mill");
    assert!(one["parent"].as_str().unwrap().contains("(scout)"));
    assert_eq!(entry("ada")["standing"], "your parent");
    assert_eq!(entry("ada")["lead"], true);
    assert_eq!(entry("scout")["standing"], "you");
    assert_eq!(
        entry("bea")["standing"],
        "the lead of another hamlet"
    );
    assert_eq!(entry("far")["standing"], "in another hamlet");
    assert_eq!(entry("Hand")["standing"], "the Hand");
    // Nothing of an agent's memory, permissions, model or prompt.
    let keys = entry("far")
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        keys,
        [
            "address", "hamlet", "hamletId", "lead", "name",
            "parent", "purpose", "standing", "typed"
        ]
        .map(String::from)
        .into()
    );
}

#[test]
fn what_a_realm_kept_of_channels_still_reads() {
    use diesel::prelude::*;
    use hamlet_store::schema::decision;

    use super::limits::{Limits, RealmLimits};
    use super::record::{self, DecisionKind};

    let mut realm = Realm::new();
    let (docs, ada) = found(&mut realm, "docs", "ada");
    let scout =
        add(&mut realm, &docs, ada, new("scout")).unwrap().agent;
    // Decisions of channels kept before they went read as they did.
    for (kind, words) in [
        ("channel", "opened a channel from"),
        ("unchannel", "closed a channel from"),
        ("channel-agreed", "agreed a channel from"),
        ("channel-refused", "refused a channel for"),
    ] {
        diesel::insert_into(decision::table)
            .values((
                decision::at.eq(1),
                decision::hamlet.eq(&docs),
                decision::actor.eq(Actor::Realm),
                decision::kind.eq(kind),
                decision::subject.eq(scout),
                decision::reason.eq("share"),
            ))
            .execute(realm.db())
            .unwrap();
        let kept = record::of_hamlet(realm.db(), &docs, 1).unwrap();
        let last = kept.last().unwrap();
        assert_eq!(last.kind.to_string(), kind);
        assert_eq!(last.kind.done(), words);
    }
    assert!(
        record::lines(realm.db(), &docs, 1)
            .unwrap()
            .contains("refused a channel for")
    );
    assert!("channel".parse::<DecisionKind>().is_ok());
    // Limits kept with a channel section and a switch for channels
    // between hamlets load, and the rest is read as it was.
    let hamlet: Limits = serde_json::from_str(
        r#"{"channel": {"price": 10000, "most": 24, "growsOverDays": 7},
            "reserved": {"add": true, "channels": true},
            "toldDays": 3}"#,
    )
    .unwrap();
    assert!(hamlet.reserved.add);
    assert_eq!(hamlet.told_days, 3);
    let own: RealmLimits =
        serde_json::from_str(r#"{"channelsBetween": false}"#)
            .unwrap();
    assert_eq!(own, RealmLimits::default());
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

/// The settings a test realm runs with.
fn env() -> EffectiveSettings {
    EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    }
}

/// A line of the chief's to `agent`, so its conversation has a turn
/// kept.
fn busy(realm: &mut Realm, agent: AgentId) {
    let (env, chief) = (env(), realm.chief);
    realm
        .chief(|cx| {
            chats::say(cx, &env, agent, chief, "r1", "Count.")?;
            Ok(Ok(()))
        })
        .unwrap();
}

#[test]
fn an_agent_adopts_itself_into_a_hall_profile() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let writer = of_hall(&mut realm, "writer");
    let ProfileChoice::Existing {
        profile: writer, ..
    } = writer
    else {
        panic!("a profile of the Hall");
    };
    let old = hamlet_agents::get(realm.db(), lead).unwrap().profile;
    // The agent is in its own turn, and its own call is no block.
    busy(&mut realm, lead);
    let done = realm.by(Actor::Agent(lead), |cx| {
        hamlet_agents::adopt(cx, lead, writer, "fits")
    });
    assert_eq!(done, Ok(()));
    let db = realm.db();
    let placed = hamlet_agents::get(db, lead).unwrap();
    assert_eq!(placed.profile, writer);
    assert_eq!(placed.pin, None);
    assert_eq!(placed.base, None);
    // A blank agent's own profile is archived.
    assert!(!hall::get(db, old).unwrap().is_living());
    // The record says the agent made the decision.
    let who = addresses::name_of(db, lead).unwrap();
    let lines = record::lines(db, &docs, 0).unwrap();
    assert!(
        lines.contains(&format!("- {who} changed the profile of")),
        "{lines}"
    );
    assert!(lines.contains("fits"), "{lines}");
    // The graft waits as a job.
    let jobs = hamlet_store::job::due(db, i64::MAX).unwrap();
    assert!(jobs.iter().any(|job| job.kind == "adopt"), "{jobs:?}");
}

#[test]
fn adopting_through_the_tool_keeps_to_its_scope() {
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let bo = add(&mut realm, &docs, lead, new("bo")).unwrap();
    let kit = add(&mut realm, &docs, lead, new("kit")).unwrap();
    let (ops, eve) = found(&mut realm, "ops", "eve");
    let cy = add(&mut realm, &ops, eve, new("cy")).unwrap();
    let chief = realm.chief;
    let mine = of_hall(&mut realm, "mine");
    let ProfileChoice::Existing { profile: mine, .. } = mine else {
        panic!("a profile of the Hall");
    };
    let hand = realm.hand;
    let address = |realm: &mut Realm, agent| {
        addresses::address_of(realm.db(), agent).unwrap()
    };
    let target = |realm: &mut Realm, caller, text: &str| {
        hamlet_agents::adopt_target(realm.db(), caller, text, None)
            .unwrap()
    };

    // Who adopts whom.
    assert_eq!(target(&mut realm, bo.agent, ""), Ok(bo.agent));
    let bo_at = address(&mut realm, bo.agent);
    assert_eq!(target(&mut realm, bo.agent, &bo_at), Ok(bo.agent));
    assert_eq!(target(&mut realm, lead, &bo_at), Ok(bo.agent));
    let kit_at = address(&mut realm, kit.agent);
    let kit_name = addresses::name_of(realm.db(), kit.agent).unwrap();
    assert_eq!(
        target(&mut realm, bo.agent, &kit_at),
        Err(Rejection::NotParent { name: kit_name })
    );
    let cy_at = address(&mut realm, cy.agent);
    let cy_name = addresses::name_of(realm.db(), cy.agent).unwrap();
    assert_eq!(
        target(&mut realm, lead, &cy_at),
        Err(Rejection::NotParent { name: cy_name })
    );
    // The Hand adopts any agent of a hamlet.
    assert_eq!(target(&mut realm, hand, &cy_at), Ok(cy.agent));
    // A worker adopts none, nor is it adopted.
    let worker = realm
        .by(Actor::Agent(bo.agent), |cx| {
            workers::start(
                cx,
                Start {
                    starter: Starter::Agent(bo.agent),
                    hamlet: Some(docs.clone()),
                    brief: "Count.".into(),
                    tools: Vec::new(),
                    model: None,
                    waits: false,
                    call: None,
                },
            )
        })
        .unwrap();
    assert_eq!(
        target(&mut realm, worker, ""),
        Err(Rejection::Worker)
    );
    let worker_at = address(&mut realm, worker);
    let worker_name = addresses::name_of(realm.db(), worker).unwrap();
    assert_eq!(
        target(&mut realm, bo.agent, &worker_at),
        Err(Rejection::NotHamletAgent { name: worker_name })
    );
    // The Hand itself is no agent of a hamlet to adopt.
    let name = addresses::name_of(realm.db(), hand).unwrap();
    assert_eq!(target(&mut realm, hand, ""), Ok(hand));
    assert_eq!(
        realm.by(Actor::Agent(hand), |cx| {
            hamlet_agents::adopt(cx, hand, mine, "")
        }),
        Err(Rejection::NotHamletAgent { name })
    );

    // What an agent may adopt into.
    let adopt = |realm: &mut Realm, actor, agent, profile| {
        realm.by(Actor::Agent(actor), |cx| {
            hamlet_agents::adopt(cx, agent, profile, "")
        })
    };
    let other = chiefs::ensure(realm.db(), "cy", 2).unwrap();
    let theirs = realm
        .by(Actor::Chief(other), |cx| {
            hall::make(cx, "theirs", other, "", None)
        })
        .unwrap();
    let label = |realm: &mut Realm, id| {
        hall::get(realm.db(), id).unwrap().label()
    };
    let name = label(&mut realm, theirs);
    assert_eq!(
        adopt(&mut realm, bo.agent, bo.agent, theirs),
        Err(Rejection::ProfileNotOwn { name })
    );
    let waiting = realm
        .by(Actor::Agent(lead), |cx| {
            hall::make(cx, "new", chief, "", None)
        })
        .unwrap();
    let name = label(&mut realm, waiting);
    assert_eq!(
        adopt(&mut realm, bo.agent, bo.agent, waiting),
        Err(Rejection::AtHarbor { name })
    );
    let name = label(&mut realm, kit.profile);
    assert_eq!(
        adopt(&mut realm, bo.agent, bo.agent, kit.profile),
        Err(Rejection::Apart { name })
    );
    let gone = realm
        .chief(|cx| hall::make(cx, "gone", chief, "", None))
        .unwrap();
    realm.chief(|cx| hall::archive(cx, gone, "old")).unwrap();
    let name = label(&mut realm, gone);
    assert_eq!(
        adopt(&mut realm, bo.agent, bo.agent, gone),
        Err(Rejection::ProfileGone { name })
    );
    // Another agent mid-turn is no one to adopt.
    busy(&mut realm, bo.agent);
    assert_eq!(
        adopt(&mut realm, lead, bo.agent, mine),
        Err(Rejection::TurnRunning {
            then: "adopt it".into()
        })
    );
    // An agent mid-turn adopts itself all the same.
    assert_eq!(adopt(&mut realm, bo.agent, bo.agent, mine), Ok(()));
    let name = addresses::name_of(realm.db(), bo.agent).unwrap();
    assert_eq!(
        adopt(&mut realm, bo.agent, bo.agent, mine),
        Err(Rejection::AlreadyOf {
            agent: name,
            profile: label(&mut realm, mine),
        })
    );
}

#[test]
fn a_model_is_changed_by_whoever_reaches_the_agent_whoever_chose_it()
{
    let mut realm = Realm::new();
    let (docs, lead) = found(&mut realm, "docs", "ada");
    let cy = add(&mut realm, &docs, lead, new("cy")).unwrap().agent;
    let hand = Actor::Agent(realm.hand);
    let model_of = |realm: &mut Realm| {
        hamlet_agents::get(realm.db(), cy).unwrap().model
    };
    // A chief chooses; its parent may change it.
    realm
        .chief(|cx| agents::set_model(cx, cy, Some("faux::one"), "a"))
        .unwrap();
    assert_eq!(model_of(&mut realm).as_deref(), Some("faux::one"));
    realm
        .by(Actor::Agent(lead), |cx| {
            agents::set_model(cx, cy, Some("faux::two"), "b")
        })
        .unwrap();
    assert_eq!(model_of(&mut realm).as_deref(), Some("faux::two"));
    // The chief changes it back after the parent, and the Hand after
    // the chief.
    realm
        .chief(|cx| agents::set_model(cx, cy, Some("faux::one"), "c"))
        .unwrap();
    realm
        .by(hand, |cx| {
            agents::set_model(cx, cy, Some("faux::three"), "d")
        })
        .unwrap();
    assert_eq!(model_of(&mut realm).as_deref(), Some("faux::three"));
    // The parent changes what a chief chose after all.
    realm
        .chief(|cx| agents::set_model(cx, cy, Some("faux::one"), "e"))
        .unwrap();
    realm
        .by(Actor::Agent(lead), |cx| {
            agents::set_model(cx, cy, None, "f")
        })
        .unwrap();
    assert_ne!(model_of(&mut realm).as_deref(), Some("faux::one"));
}
