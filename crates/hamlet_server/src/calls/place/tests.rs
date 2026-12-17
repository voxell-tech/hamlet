use hamlet_protocol::runtime::ConfigureTools;
use hamlet_store::ids::{Actor, AgentId};

use super::{CODEMODE, tools};
use crate::conversations::Kind;
use crate::society::hamlet_agents;
use crate::society::workers::{self, Start, Starter};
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
