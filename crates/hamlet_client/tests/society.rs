use bevy_app::App;
use bevy_ecs::prelude::*;
use hamlet_client::realm::*;
use hamlet_client::{ClientPlugin, receive};
use hamlet_protocol::client as protocol;
use hamlet_testing::realm::{agent, channel, hamlet, state};

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(ClientPlugin { server: None });
    app
}

fn change(
    world: &mut World,
    revision: i64,
    changes: Vec<protocol::Update>,
) {
    receive(
        world,
        protocol::ServerMessage::Change(protocol::Changes {
            epoch: 1,
            revision,
            changes,
        }),
    );
}

#[test]
fn departures_resolve_later_merge_hosts_and_restores_keep_identity() {
    let mut app = app();
    let world = app.world_mut();
    let mut state = state();
    let mut removed = agent(3, "home", false);
    removed.left = Some(protocol::Left {
        how: protocol::LeftHow::Ended,
        into: None,
        at: 2000,
        by: "chief".into(),
        reason: "done".into(),
        words: "Removed: done".into(),
    });
    let mut merged = agent(4, "home", false);
    merged.left = Some(protocol::Left {
        how: protocol::LeftHow::Merged,
        into: Some(protocol::AgentId(5)),
        at: 3000,
        by: "lead".into(),
        reason: "together".into(),
        words: "Talk to keeper".into(),
    });
    state.agents.extend([
        removed.clone(),
        merged,
        agent(5, "home", false),
    ]);
    receive(world, protocol::ServerMessage::State(state));
    let gone = world
        .query::<(Entity, &Identity)>()
        .iter(world)
        .map(|(e, c)| (c.0.0, e))
        .collect::<std::collections::HashMap<_, _>>();
    assert!(world.get::<Left>(gone[&3]).is_some());
    assert_eq!(
        world.get::<Lived>(gone[&3]).unwrap().until,
        Some(2000)
    );
    assert_eq!(
        world.get::<MergedInto>(gone[&4]).unwrap().0,
        gone[&5]
    );
    assert_eq!(named(world, "agent#3"), None);
    removed.left = None;
    change(
        world,
        1,
        vec![protocol::Update::Agent { agent: removed }],
    );
    assert_eq!(named(world, "agent#3"), Some(gone[&3]));
    assert!(world.get::<Left>(gone[&3]).is_none());
    assert_eq!(world.get::<Lived>(gone[&3]).unwrap().until, None);
    change(
        world,
        2,
        vec![protocol::Update::AgentGone {
            id: protocol::AgentId(4),
        }],
    );
    assert!(world.get_entity(gone[&4]).is_err());
}

#[derive(Resource, Default)]
struct Letters(Vec<(Entity, Entity)>);

#[test]
fn channels_are_unordered_shared_and_only_growth_carries_letters() {
    let mut app = app();
    app.init_resource::<Letters>().add_observer(
        |event: On<Carried>, mut letters: ResMut<Letters>| {
            letters.0.push((event.channel, event.from));
        },
    );
    let world = app.world_mut();
    let mut state = state();
    state.hamlets.push(hamlet("mill", 4));
    state
        .agents
        .extend([agent(3, "home", false), agent(4, "mill", true)]);
    let [ada, scout_id, miller] = [2, 3, 4].map(protocol::AgentId);
    let home_channel = channel(ada, scout_id, 8);
    let between = channel(ada, miller, 2);
    let scout_channel = channel(scout_id, miller, 0);
    state.hamlets[0].channels = vec![
        home_channel.clone(),
        between.clone(),
        scout_channel.clone(),
    ];
    state.hamlets[1].channels = vec![between.clone(), scout_channel];
    receive(world, protocol::ServerMessage::State(state.clone()));
    assert_eq!(world.query::<&Channel>().iter(world).count(), 3);
    assert!(world.resource::<Letters>().0.is_empty());
    let founder = named(world, "agent#2").unwrap();
    let scout = named(world, "agent#3").unwrap();
    let entity = world
        .query::<(Entity, &Channel)>()
        .iter(world)
        .find(|(_, r)| r.has_end(founder) && r.has_end(scout))
        .unwrap()
        .0;
    let mut changed = state.hamlets[0].clone();
    let channels = &mut changed.channels;
    let first = &mut channels[0];
    std::mem::swap(&mut first.a, &mut first.b);
    channels[0].messages += 1;
    channels[0].last_from = Some(scout_id);
    change(
        world,
        1,
        vec![protocol::Update::Hamlet {
            hamlet: changed.clone(),
        }],
    );
    assert_eq!(world.resource::<Letters>().0, [(entity, scout)]);
    assert_eq!(
        world.get::<Traffic>(entity).unwrap().level,
        ChannelUse::Paved
    );
    change(
        world,
        2,
        vec![protocol::Update::Hamlet {
            hamlet: changed.clone(),
        }],
    );
    assert_eq!(world.resource::<Letters>().0.len(), 1);
    changed.channels = vec![between];
    change(
        world,
        3,
        vec![protocol::Update::Hamlet { hamlet: changed }],
    );
    assert_eq!(world.query::<&Channel>().iter(world).count(), 1);
    assert!(world.get_entity(entity).is_err());
    state.revision = 4;
    state.hamlets.truncate(1);
    state.hamlets[0].channels = Vec::new();
    state.agents.retain(|a| a.hamlet.as_deref() != Some("mill"));
    let miller = named(world, "agent#4").unwrap();
    let mill = world.get::<LivesIn>(miller).unwrap().0;
    receive(world, protocol::ServerMessage::State(state));
    assert!(world.get_entity(mill).is_err());
    assert!(world.get_entity(miller).is_err());
    assert_eq!(world.query::<&Channel>().iter(world).count(), 0);
}

#[derive(Resource, Default)]
struct Consultations(Vec<Option<Entity>>);

#[test]
fn society_views_reconcile_and_transition_effects_fire_once() {
    let mut app = app();
    app.init_resource::<Consultations>().add_observer(
        |event: On<Consulted>, mut visits: ResMut<Consultations>| {
            visits.0.push(event.agent);
        },
    );
    let world = app.world_mut();
    let mut state = state();
    state.agents.push(agent(3, "home", false));
    state.hamlets[0].at =
        Some(protocol::TownAt { x: -21.5, z: 48.0 });
    state.library = vec![protocol::LibrarySkill {
        name: "research".into(),
        description: "Read sources".into(),
        by: "scout".into(),
    }];
    state.closed = vec![protocol::ClosedHamlet {
        id: "mill".into(),
        name: "The Mill".into(),
        at: 99,
        by: "chief".into(),
        reason: "quiet".into(),
    }];
    receive(world, protocol::ServerMessage::State(state.clone()));
    let scout = named(world, "agent#3").unwrap();
    let home = world.get::<LivesIn>(scout).unwrap().0;
    assert_eq!(
        world.get::<Spot>(home).unwrap().0,
        Some((-21.5, 48.0))
    );
    assert_eq!(world.resource::<Skills>().0[0].name, "research");
    assert_eq!(world.resource::<Closed>().0[0].name, "The Mill");
    state.agents[2].consulting = true;
    for revision in [1, 2] {
        change(
            world,
            revision,
            vec![
                protocol::Update::Hamlet {
                    hamlet: state.hamlets[0].clone(),
                },
                protocol::Update::Agent {
                    agent: state.agents[2].clone(),
                },
            ],
        );
    }
    assert_eq!(world.resource::<Consultations>().0, [Some(scout)]);
    state.revision = 3;
    state.library = Vec::new();
    state.closed = Vec::new();
    state.hamlets[0].at = None;
    state.agents[2].consulting = false;
    receive(world, protocol::ServerMessage::State(state));
    assert!(world.resource::<Closed>().0.is_empty());
    assert!(world.resource::<Skills>().0.is_empty());
    assert_eq!(world.get::<Spot>(home).unwrap().0, None);
}

#[test]
fn the_hand_profiles_and_workers_are_agents_and_profiles_of_their_own()
 {
    let mut app = app();
    let world = app.world_mut();
    let mut state = state();
    let mut worker = agent(3, "home", false);
    worker.kind = protocol::AgentKind::Worker;
    worker.address = "worker#3".into();
    worker.hamlet = None;
    worker.profile = None;
    worker.parent = None;
    state.agents.push(worker);
    receive(world, protocol::ServerMessage::State(state.clone()));
    let hand = hand(world).unwrap();
    assert_eq!(
        world.get::<Kind>(hand).unwrap().0,
        protocol::AgentKind::Hand
    );
    assert!(world.get::<LivesIn>(hand).is_none());
    assert!(world.get::<HamletAgent>(hand).is_none());
    let worker = named(world, "worker#3").unwrap();
    assert_eq!(
        world.get::<Kind>(worker).unwrap().0,
        protocol::AgentKind::Worker
    );
    assert!(world.get::<LivesIn>(worker).is_none());
    let ada = profile(world, protocol::ProfileId(2)).unwrap();
    assert_eq!(world.get::<Name>(ada).unwrap().as_str(), "ada");
    assert_eq!(
        world.get::<Profile>(ada).unwrap().0.agents,
        [protocol::AgentId(2)]
    );
    let lead = lead_of(world, "home").unwrap();
    assert!(world.get::<HamletAgent>(lead).is_some());
    assert!(world.get::<HamletAgent>(worker).is_none());
    state.revision = 1;
    state.profiles.clear();
    receive(world, protocol::ServerMessage::State(state));
    assert!(world.get_entity(ada).is_err());
}

#[test]
fn a_wait_names_the_agents_it_quotes_by_name() {
    use hamlet_client::waits::Waiting;
    use hamlet_testing::realm::wait;
    let mut app = app();
    let world = app.world_mut();
    let mut state = state();
    let mut mira = agent(59, "home", false);
    mira.name = Some("Mira".into());
    state.agents.push(mira);
    receive(world, protocol::ServerMessage::State(state));
    let mut asked = wait("w1");
    asked.subject = "to erase agent#59 for good".into();
    asked.about = r#"erase_agent {"agent":"agent#59"}"#.into();
    asked.detail = serde_json::from_value(serde_json::json!({
        "kind": "approval", "danger": "reserved",
        "says": "wants to erase agent#59 for good",
        "always": null
    }))
    .unwrap();
    change(world, 1, vec![protocol::Update::Wait { wait: asked }]);
    let waiting = world
        .query::<&Waiting>()
        .iter(world)
        .next()
        .unwrap()
        .clone();
    assert_eq!(waiting.subject, "to erase Mira for good");
    assert!(
        waiting.line(80).ends_with("wants to erase Mira for good")
    );
    // The call itself is shown as it was made.
    assert_eq!(waiting.about, r#"erase_agent {"agent":"agent#59"}"#);
}

#[test]
fn an_agent_that_is_gone_is_still_named_by_the_lines_about_it() {
    use hamlet_client::names::Names;
    let mut app = app();
    let world = app.world_mut();
    let mut state = state();
    let mut mira = agent(59, "home", false);
    mira.name = Some("Mira".into());
    state.agents.push(mira);
    receive(world, protocol::ServerMessage::State(state));
    change(
        world,
        1,
        vec![protocol::Update::AgentGone {
            id: protocol::AgentId(59),
        }],
    );
    assert_eq!(
        Names::of(world).say("agent#59 was erased."),
        "Mira was erased."
    );
}

#[test]
fn the_names_of_the_realm_follow_it_and_a_lead_is_one_agent() {
    use hamlet_client::names::say;
    let mut app = app();
    receive(app.world_mut(), protocol::ServerMessage::State(state()));
    app.update();
    // The lead of `home` is also `agent#2`, and one name is one
    // agent.
    assert_eq!(
        say(app.world(), "lead@home asks agent#2 and profile#2"),
        "ada asks ada and ada"
    );
    let mut renamed = agent(2, "home", true);
    renamed.name = Some("Sol".into());
    change(
        app.world_mut(),
        1,
        vec![protocol::Update::Agent { agent: renamed }],
    );
    app.update();
    assert_eq!(
        say(app.world(), "agent#2 (Sol) and lead@home"),
        "Sol and Sol"
    );
}

#[test]
fn mention_aliases_follow_realm_names() {
    use hamlet_client::names::{mention, mention_name};
    let mut app = app();
    let mut state = state();
    state.hamlets[0].name = "Fynix".into();
    state.agents[1].name = Some("Fynix Lead".into());
    receive(app.world_mut(), protocol::ServerMessage::State(state));
    app.update();
    assert_eq!(
        mention(app.world(), "fynix.fynix lead").as_deref(),
        Some("agent#2")
    );
    assert_eq!(
        mention_name(app.world(), "FYNIX.FYNIX LEAD").as_deref(),
        Some("Fynix Lead")
    );
    let mut renamed = agent(2, "home", true);
    renamed.name = Some("Opal".into());
    change(
        app.world_mut(),
        1,
        vec![protocol::Update::Agent { agent: renamed }],
    );
    app.update();
    assert_eq!(
        mention(app.world(), "fynix.opaL").as_deref(),
        Some("agent#2")
    );
    assert_eq!(mention(app.world(), "fynix.fynix lead"), None);
}
