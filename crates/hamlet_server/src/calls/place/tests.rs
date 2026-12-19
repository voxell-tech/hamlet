use hamlet_protocol::runtime::ConfigureTools;
use hamlet_store::ids::{Actor, AgentId};

use super::{CODEMODE, of, tools};
use crate::conversations::Kind;
use crate::society::access::Access;
use crate::society::workers::{self, Start, Starter};
use crate::society::{hamlet_agents, hand};
use crate::testing::Realm;

fn names() -> Vec<String> {
    ["read", "write"].map(String::from).to_vec()
}

fn offered(
    realm: &mut Realm,
    agent: AgentId,
    kind: Kind,
) -> Vec<String> {
    let ConfigureTools::Only { only } =
        tools(realm.db(), agent, kind, &names()).unwrap()
    else {
        panic!("a role's tools are a list");
    };
    only
}

fn worker(realm: &mut Realm, given: &[&str]) -> AgentId {
    let chief = realm.chief;
    let given = given.iter().map(|tool| (*tool).to_owned()).collect();
    realm
        .chief(|cx| {
            workers::start(
                cx,
                Start {
                    starter: Starter::Chief(chief),
                    hamlet: None,
                    brief: "Look.".into(),
                    tools: given,
                    model: None,
                    waits: false,
                    call: None,
                },
            )
        })
        .unwrap()
}

#[test]
fn the_hand_and_a_hamlet_agent_are_offered_code_mode() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let hand = realm.hand;
    for agent in [hand, founded.agent] {
        let only = offered(&mut realm, agent, Kind::Chat);
        assert!(only.iter().any(|name| name == CODEMODE), "{only:?}");
    }
}

#[test]
fn a_parent_turns_code_mode_off_and_on() {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let agent = founded.agent;
    let set = |realm: &mut Realm, off: &[&str], on: &[&str]| {
        let off =
            off.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        let on =
            on.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        realm
            .by(Actor::Chief(realm.chief), |cx| {
                hamlet_agents::set_tools(cx, agent, &off, &on, "")
            })
            .unwrap();
    };
    set(&mut realm, &[CODEMODE], &[]);
    assert!(
        !offered(&mut realm, agent, Kind::Chat)
            .contains(&CODEMODE.to_owned())
    );
    set(&mut realm, &[], &[CODEMODE]);
    assert!(
        offered(&mut realm, agent, Kind::Chat)
            .contains(&CODEMODE.to_owned())
    );
}

#[test]
fn a_worker_has_it_with_any_other_tool_and_not_alone() {
    let mut realm = Realm::new();
    let all = worker(&mut realm, &[]);
    let one = worker(&mut realm, &["read"]);
    for agent in [all, one] {
        let only = offered(&mut realm, agent, Kind::Worker);
        assert!(only.contains(&CODEMODE.to_owned()), "{only:?}");
    }
    let none = worker(&mut realm, &["nothing_known"]);
    assert!(
        !offered(&mut realm, none, Kind::Worker)
            .contains(&CODEMODE.to_owned())
    );
}

#[test]
fn an_errand_has_no_tools_and_a_dream_keeps_it_with_the_built_in_ones()
 {
    let mut realm = Realm::new();
    let founded = realm.found("docs", "ada");
    let agent = founded.agent;
    assert!(offered(&mut realm, agent, Kind::Errand).is_empty());
    let dream = offered(&mut realm, agent, Kind::Dream);
    assert!(dream.contains(&CODEMODE.to_owned()), "{dream:?}");
    assert!(dream.contains(&"read".to_owned()));
}

#[test]
fn a_conversation_told_an_old_list_is_owed_a_new_one_with_code_mode()
{
    use hamlet_protocol::runtime::ConfigureTools;

    use crate::app::follow_up::narrow_all_tools_to_roles;
    use crate::conversations::{self, chats};
    use crate::core::Catalogue;
    use crate::realm::settings::{
        EffectiveSettings, Overrides, Settings,
    };

    let mut realm = Realm::new();
    let agent = realm.found("docs", "ada").agent;
    let env = EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    };
    let chat = realm
        .chief(|cx| Ok(Ok(chats::current(cx, &env, agent)?)))
        .unwrap();
    // As a conversation made before code mode was named: its list
    // and what its runtime was told are the same, with no `codemode`.
    let old = ConfigureTools::Only {
        only: vec!["read".to_owned()],
    };
    let told = serde_json::to_string(&old).unwrap();
    conversations::set_tools(realm.db(), chat, &old).unwrap();
    conversations::told_tools(realm.db(), chat, &told).unwrap();
    // The server starts, and narrows each conversation to its role.
    narrow_all_tools_to_roles(realm.db(), &Catalogue(Vec::new()))
        .unwrap();
    // A flush, on any input or when its runtime says hello again,
    // sends the list it was not told.
    let kept = conversations::get(realm.db(), chat).unwrap();
    assert_ne!(kept.tools, kept.tools_told);
    let Some(ConfigureTools::Only { only }) = kept.tools().unwrap()
    else {
        panic!("a list");
    };
    assert!(only.contains(&CODEMODE.to_owned()), "{only:?}");
}

#[test]
fn the_hand_goes_on_its_own_until_a_chief_holds_it() {
    let mut realm = Realm::new();
    let (layout, hand_id) = (realm.layout(), realm.hand);
    let at = of(realm.db(), &layout, hand_id).unwrap();
    assert_eq!(at.access, Access::Auto);
    assert!(!at.holds_edits() && !at.holds_commands());
    assert!(!at.place.unconfined);
    for (access, edits, commands, unconfined) in [
        (Access::Supervised, true, true, false),
        (Access::AcceptEdits, false, true, false),
        (Access::Auto, false, false, false),
        (Access::Full, false, false, true),
    ] {
        realm.chief(|cx| hand::set_access(cx, access)).unwrap();
        // Read afresh at each call: no restart between.
        let at = of(realm.db(), &layout, hand_id).unwrap();
        assert_eq!(at.access, access);
        assert_eq!(at.holds_edits(), edits, "{access}");
        assert_eq!(at.holds_commands(), commands, "{access}");
        assert_eq!(at.place.unconfined, unconfined, "{access}");
    }
}

#[test]
fn a_change_of_the_hands_permissions_is_recorded_once() {
    use diesel::prelude::*;
    use hamlet_store::schema::decision;

    let mut realm = Realm::new();
    for access in [Access::Full, Access::Full, Access::Supervised] {
        realm.chief(|cx| hand::set_access(cx, access)).unwrap();
    }
    let hand_id = realm.hand;
    let details = decision::table
        .filter(decision::subject.eq(hand_id))
        .filter(decision::kind.eq("access"))
        .select(decision::detail)
        .load::<Option<String>>(realm.db())
        .unwrap();
    assert_eq!(
        details,
        [
            Some(r#"{"access":"full"}"#.to_owned()),
            Some(r#"{"access":"supervised"}"#.to_owned())
        ]
    );
}
