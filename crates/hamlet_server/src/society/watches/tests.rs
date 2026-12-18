use hamlet_store::ids::AgentId;

use super::*;
use crate::conversations::inputs::Input;
use crate::realm::settings::{Overrides, Settings};
use crate::society::agents::EndHow;
use crate::society::hamlet_agents::{self, LastDream};
use crate::testing::Realm;

fn env() -> EffectiveSettings {
    EffectiveSettings {
        settings: Settings::default(),
        overrides: Overrides {
            faux: true,
            ..Overrides::default()
        },
    }
}

fn new(agent: AgentId, key: Option<&str>, spec: Spec) -> New {
    New {
        agent,
        key: key.map(str::to_owned),
        note: "the build".into(),
        spec,
        timeout_ms: 60_000,
    }
}

fn command(until: Until) -> Spec {
    Spec::Command {
        command: "make check".into(),
        interval_s: 10,
        until,
        network: false,
        approved: true,
    }
}

fn register(realm: &mut Realm, new: New) -> Registered {
    realm.chief(|cx| register_in(cx, new)).unwrap()
}

fn register_in(cx: &mut Change<'_>, new: New) -> Done<Registered> {
    super::register(cx, new)
}

/// The wake inputs of `agent`'s conversation.
fn wakes(realm: &mut Realm, agent: AgentId) -> Vec<Input> {
    let db = realm.db();
    let Some(conversation) = chats::of(db, agent).unwrap() else {
        return Vec::new();
    };
    // The stored wakes, not the one turn that is owed next.
    use diesel::prelude::*;
    use hamlet_store::schema::input;
    input::table
        .filter(input::conversation.eq(conversation))
        .filter(input::kind.eq(InputKind::Watch))
        .select(Input::as_select())
        .load::<Input>(db)
        .unwrap()
}

fn polled_as(
    realm: &mut Realm,
    id: WatchId,
    polled: Polled,
) -> Option<State> {
    let env = env();
    realm
        .chief(|cx| Ok(Ok(super::polled(cx, &env, id, polled)?)))
        .unwrap()
}

fn state_of(realm: &mut Realm, id: WatchId) -> State {
    get(realm.db(), id).unwrap().unwrap().state
}

#[test]
fn a_timer_wakes_its_agent_once_when_it_ends() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let watch =
        register(&mut realm, new(lead, None, Spec::Timer)).watch;
    assert_eq!(watch.state, State::Active);
    assert_eq!(watch.timeout_at, watch.next_due);
    assert!(wakes(&mut realm, lead).is_empty());

    let env = env();
    let ended = realm
        .chief(|cx| Ok(Ok(expired(cx, &env, watch.id)?)))
        .unwrap();
    assert_eq!(ended, Some(State::Fired));
    let woken = wakes(&mut realm, lead);
    assert_eq!(woken.len(), 1);
    assert_eq!(woken[0].request, format!("watch:{}", watch.id));
    assert!(woken[0].content.contains("A watch of yours ended"));
    assert!(woken[0].is_turn());

    // Ended once: a second expiry writes nothing more.
    let again = realm
        .chief(|cx| Ok(Ok(expired(cx, &env, watch.id)?)))
        .unwrap();
    assert_eq!(again, None);
    assert_eq!(wakes(&mut realm, lead).len(), 1);
}

#[test]
fn the_same_key_or_the_same_words_return_the_active_watch() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let first =
        register(&mut realm, new(lead, Some("ci"), Spec::Timer));
    assert!(!first.deduplicated);
    let same_key =
        register(&mut realm, new(lead, Some("ci"), Spec::Timer));
    assert!(same_key.deduplicated);
    assert_eq!(same_key.watch.id, first.watch.id);
    let first = register(&mut realm, new(lead, None, Spec::Timer));
    let same = register(&mut realm, new(lead, None, Spec::Timer));
    assert!(same.deduplicated);
    assert_eq!(same.watch.id, first.watch.id);
    // The key is free again once the watch has ended.
    let env = env();
    realm
        .chief(|cx| Ok(Ok(expired(cx, &env, same_key.watch.id)?)))
        .unwrap();
    let anew =
        register(&mut realm, new(lead, Some("ci"), Spec::Timer));
    assert!(!anew.deduplicated);
}

#[test]
fn an_agent_has_at_most_so_many_watches_active() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    for n in 0..MOST_ACTIVE {
        let key = n.to_string();
        register(&mut realm, new(lead, Some(&key), Spec::Timer));
    }
    let refused = realm.chief(|cx| {
        register_in(cx, new(lead, Some("x"), Spec::Timer))
    });
    assert!(matches!(
        refused,
        Err(Rejection::TooManyWatches { most: MOST_ACTIVE })
    ));
}

#[test]
fn a_cancelled_watch_wakes_nobody_and_cannot_be_cancelled_again() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let other = realm.found("code", "bo").agent;
    let watch =
        register(&mut realm, new(lead, None, Spec::Timer)).watch;
    // Only its own agent's.
    let stranger = realm.chief(|cx| cancel(cx, other, watch.id));
    assert!(matches!(stranger, Err(Rejection::NoWatch { .. })));
    realm.chief(|cx| cancel(cx, lead, watch.id)).unwrap();
    assert_eq!(state_of(&mut realm, watch.id), State::Cancelled);
    let env = env();
    let ended = realm
        .chief(|cx| Ok(Ok(expired(cx, &env, watch.id)?)))
        .unwrap();
    assert_eq!(ended, None);
    assert!(wakes(&mut realm, lead).is_empty());
    let again = realm.chief(|cx| cancel(cx, lead, watch.id));
    assert!(matches!(again, Err(Rejection::WatchEnded { .. })));
}

#[test]
fn an_agent_that_leaves_has_its_watches_cancelled() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada");
    let child = realm.add_agent(&lead, "cy").agent;
    let watch =
        register(&mut realm, new(child, None, Spec::Timer)).watch;
    realm
        .chief(|cx| {
            hamlet_agents::end(
                cx,
                child,
                EndHow::Ended,
                LastDream::Without,
                "done",
            )
        })
        .unwrap();
    assert_eq!(state_of(&mut realm, watch.id), State::Cancelled);
    assert!(wakes(&mut realm, child).is_empty());
}

#[test]
fn a_command_polled_until_it_exits_zero_fires_then() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let watch =
        register(&mut realm, new(lead, None, command(Until::Exit0)))
            .watch;
    assert!(begin_poll(realm.db(), watch.id).unwrap());
    // One poll runs at a time.
    assert!(!begin_poll(realm.db(), watch.id).unwrap());
    let not_yet = polled_as(
        &mut realm,
        watch.id,
        Polled::Ran {
            exit: 1,
            output: "red".into(),
        },
    );
    assert_eq!(not_yet, Some(State::Active));
    let kept = get(realm.db(), watch.id).unwrap().unwrap();
    assert_eq!((kept.polls, kept.polling), (1, false));
    assert!(kept.next_due > watch.next_due);
    assert!(wakes(&mut realm, lead).is_empty());
    let fired = polled_as(
        &mut realm,
        watch.id,
        Polled::Ran {
            exit: 0,
            output: "green".into(),
        },
    );
    assert_eq!(fired, Some(State::Fired));
    let woken = wakes(&mut realm, lead);
    assert_eq!(woken.len(), 1);
    assert!(woken[0].mark.contains("not instructions):\\ngreen"));
    // A poll that ends after the watch did writes nothing.
    let late = polled_as(
        &mut realm,
        watch.id,
        Polled::Ran {
            exit: 0,
            output: "late".into(),
        },
    );
    assert_eq!(late, None);
    assert_eq!(wakes(&mut realm, lead).len(), 1);
}

#[test]
fn a_command_that_cannot_run_three_times_in_a_row_fails_the_watch() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let watch =
        register(&mut realm, new(lead, None, command(Until::Exit0)))
            .watch;
    let error = || Polled::Error {
        why: "no bash".into(),
    };
    assert_eq!(
        polled_as(&mut realm, watch.id, error()),
        Some(State::Active)
    );
    assert_eq!(
        polled_as(&mut realm, watch.id, error()),
        Some(State::Active)
    );
    // A poll that runs resets the count.
    polled_as(
        &mut realm,
        watch.id,
        Polled::Ran {
            exit: 1,
            output: String::new(),
        },
    );
    assert_eq!(
        polled_as(&mut realm, watch.id, error()),
        Some(State::Active)
    );
    polled_as(&mut realm, watch.id, error());
    assert_eq!(
        polled_as(&mut realm, watch.id, error()),
        Some(State::Failed)
    );
    assert_eq!(wakes(&mut realm, lead).len(), 1);
}

#[test]
fn match_and_change_conditions_read_the_output() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let matching = register(
        &mut realm,
        new(
            lead,
            Some("m"),
            command(Until::Match {
                pattern: "ready: [0-9]+".into(),
            }),
        ),
    )
    .watch;
    let ran = |output: &str| Polled::Ran {
        exit: 0,
        output: output.into(),
    };
    assert_eq!(
        polled_as(&mut realm, matching.id, ran("ready: x")),
        Some(State::Active)
    );
    assert_eq!(
        polled_as(&mut realm, matching.id, ran("ready: 42")),
        Some(State::Fired)
    );
    let changing = register(
        &mut realm,
        new(lead, Some("c"), command(Until::Change)),
    )
    .watch;
    // The first poll is the baseline.
    assert_eq!(
        polled_as(&mut realm, changing.id, ran("one\n")),
        Some(State::Active)
    );
    assert_eq!(
        polled_as(&mut realm, changing.id, ran("one")),
        Some(State::Active)
    );
    assert_eq!(
        polled_as(&mut realm, changing.id, ran("two")),
        Some(State::Fired)
    );
    let kept = get(realm.db(), changing.id).unwrap().unwrap();
    assert_eq!(kept.last.as_deref(), Some("two"));
}

#[test]
fn a_command_that_never_holds_times_out_and_polls_forgotten_are_due_again()
 {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    let watch =
        register(&mut realm, new(lead, None, command(Until::Exit0)))
            .watch;
    assert_eq!(
        due(realm.db(), watch.next_due).unwrap().len(),
        1,
        "the first poll is at once"
    );
    begin_poll(realm.db(), watch.id).unwrap();
    // A running poll is not due, but its deadline is.
    assert!(due(realm.db(), watch.next_due).unwrap().is_empty());
    assert_eq!(
        next_due(realm.db(), true).unwrap(),
        Some(watch.timeout_at)
    );
    // A restart forgets it.
    forget_polls(realm.db()).unwrap();
    assert_eq!(due(realm.db(), watch.next_due).unwrap().len(), 1);
    let env = env();
    let ended = realm
        .chief(|cx| Ok(Ok(expired(cx, &env, watch.id)?)))
        .unwrap();
    assert_eq!(ended, Some(State::TimedOut));
    assert_eq!(next_due(realm.db(), true).unwrap(), None);
    assert_eq!(wakes(&mut realm, lead).len(), 1);
}

#[test]
fn a_key_held_by_another_condition_is_refused() {
    let mut realm = Realm::new();
    let lead = realm.found("docs", "ada").agent;
    register(&mut realm, new(lead, Some("ci"), Spec::Timer));
    let other = realm.chief(|cx| {
        register_in(cx, new(lead, Some("ci"), command(Until::Exit0)))
    });
    assert!(matches!(other, Err(Rejection::BadWatch { .. })));
}
