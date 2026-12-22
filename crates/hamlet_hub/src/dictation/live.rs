//! The window's one dictation: its resource, its commands, and the
//! polling of its thread.

use std::path::PathBuf;

use bevy::app::{App, PreUpdate};
use bevy::ecs::change_detection::Mut;
use bevy::ecs::entity::Entity;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::world::World;
use bevy::input::keyboard::KeyCode;
use bevy::time::Time;
use hamlet_core::fynix::shortcut::{
    CommandId, CommandSpec, GLOBAL, ScopeId, ShortcutAppExt,
};
use hamlet_core::panels::PanelSystems;
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::keys::Keys;
use hamlet_dictation::Transcriber;

use super::engine::{self, Launch, Link};
use super::state::{
    Effect, Face, Model, Msg, Origin, Phase, Problem, Run, Start,
    Strip,
};
use crate::chat::dictated::{self, Placed};
use crate::toasts::Toasts;
use crate::{convo, hub};

/// The keys that start and stop dictating in a Hub.
pub(super) const TOGGLE: Keys =
    Keys::new(KeyCode::KeyD).primary().shift();

/// The key that stops dictating wherever the pointer is.
pub(super) const STOP: Keys = Keys::new(KeyCode::Escape);

/// The dictation under way, and the model it left loaded. There is
/// one microphone, so one dictation, for one chat of one Hub.
#[derive(Resource)]
pub(super) struct Dictating {
    /// The folder the models are kept in, when the account has a
    /// cache.
    models: Option<PathBuf>,
    active: Option<Active>,
    loaded: Option<Transcriber>,
}

struct Active {
    run: Run,
    /// None while the chief has not agreed to the download.
    link: Option<Link>,
    dir: PathBuf,
}

impl Dictating {
    fn keeping(models: Option<PathBuf>) -> Self {
        Self {
            models,
            active: None,
            loaded: None,
        }
    }

    /// The dictation, when it is for `hub`.
    fn run_in(&self, hub: Entity) -> Option<&Run> {
        self.active
            .as_ref()
            .map(|active| &active.run)
            .filter(|run| run.origin.hub == hub)
    }

    /// Whether the microphone is on, or on its way.
    fn can_stop(&self) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.run.phase != Phase::Finishing
        })
    }
}

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(Dictating::keeping(engine::models_dir()))
        .add_command(
            CommandSpec {
                id: CommandId("dictation.stop"),
                label: "Stop dictating",
                scope: GLOBAL,
                run: |world, _| stop(world),
                enabled: |world| {
                    world
                        .get_resource::<Dictating>()
                        .is_some_and(Dictating::can_stop)
                },
                repeat: false,
            },
            &[STOP.chord()],
        )
        .add_systems(PreUpdate, poll.in_set(PanelSystems::Bind));
}

/// Binds [`TOGGLE`] in `scope`, a Hub's.
pub(super) fn keys(app: &mut App, scope: ScopeId) {
    app.add_command(
        CommandSpec {
            id: CommandId("hub.dictate"),
            label: "Dictate",
            scope,
            run: |world, _| {
                if let Some(hub) = hub::under_pointer(world) {
                    toggle(world, hub);
                }
            },
            enabled: |world| {
                hub::under_pointer(world)
                    .is_some_and(|hub| has_chat(world, hub))
            },
            repeat: false,
        },
        &[TOGGLE.chord()],
    );
}

fn has_chat(world: &World, hub: Entity) -> bool {
    convo::chat_of(world, hub) != Entity::PLACEHOLDER
}

/// How `hub`'s microphone button looks.
pub(super) fn face_of(world: &World, hub: Entity) -> Face {
    world
        .get_resource::<Dictating>()
        .and_then(|dictating| dictating.run_in(hub))
        .map_or(Face::Idle, Run::face)
}

/// The line that tells what dictation in `hub` waits for.
pub(super) fn strip_of(world: &World, hub: Entity) -> Option<Strip> {
    world
        .get_resource::<Dictating>()?
        .run_in(hub)
        .and_then(Run::strip)
}

/// Starts dictating in `hub`'s chat, or stops the dictation under
/// way, which may be another Hub's.
pub(super) fn toggle(world: &mut World, hub: Entity) {
    let running = world
        .get_resource::<Dictating>()
        .is_some_and(|dictating| dictating.active.is_some());
    match running {
        true => stop(world),
        false => begin(world, hub),
    }
}

fn begin(world: &mut World, hub: Entity) {
    let chat = convo::chat_of(world, hub);
    if chat == Entity::PLACEHOLDER {
        return;
    }
    let Some(dir) = world.resource::<Dictating>().models.clone()
    else {
        tell(world, &Problem::NoFolder);
        return;
    };
    let origin = Origin { hub, chat };
    let loaded = world.resource::<Dictating>().loaded.is_some();
    match Start::of(loaded, engine::model_in(&dir).as_deref()) {
        Start::Ask => {
            world.resource_mut::<Dictating>().active = Some(Active {
                run: Run::new(origin, Phase::Consent),
                link: None,
                dir,
            });
        }
        Start::Load | Start::Listen => {
            launch(world, origin, dir, false);
        }
    }
}

/// The chief's yes to the download.
pub(super) fn consent(world: &mut World) {
    let asked = world
        .resource_mut::<Dictating>()
        .active
        .take_if(|active| active.run.phase == Phase::Consent);
    if let Some(Active { run, dir, .. }) = asked {
        launch(world, run.origin, dir, true);
    }
}

fn launch(
    world: &mut World,
    origin: Origin,
    dir: PathBuf,
    download: bool,
) {
    let launched = Launch {
        dir: dir.clone(),
        loaded: world.resource::<Dictating>().loaded.clone(),
        download,
        vocabulary: dictated::vocabulary(world, origin.hub),
    };
    let phase = match download {
        true => Phase::Downloading {
            model: Model::Small,
            got: 0,
            total: None,
        },
        false => Phase::Loading,
    };
    match engine::start(launched) {
        Ok(link) => {
            world.resource_mut::<Dictating>().active = Some(Active {
                run: Run::new(origin, phase),
                link: Some(link),
                dir,
            });
        }
        Err(problem) => tell(world, &problem),
    }
}

/// Turns the microphone off, its last words still to come; before
/// that, cancels the question, the download or the load, and
/// returns the focus to the chat's field.
pub(super) fn stop(world: &mut World) {
    let Some(mut dictating) = world.get_resource_mut::<Dictating>()
    else {
        return;
    };
    let Some(active) = dictating.active.as_mut() else {
        return;
    };
    let hub = active.run.origin.hub;
    match (active.run.phase, &active.link) {
        (Phase::Finishing, _) => return,
        (Phase::Listening { .. }, Some(link)) => {
            link.stop();
            active.run.phase = Phase::Finishing;
        }
        _ => dictating.active = None,
    }
    dictated::refocus(world, hub);
}

/// Applies what the dictation's thread reported.
fn poll(world: &mut World) {
    world.resource_scope(|world, mut dictating: Mut<Dictating>| {
        let Some(active) = dictating.active.as_mut() else {
            return;
        };
        let Some(link) = &active.link else {
            return;
        };
        let (messages, ended) = link.drain();
        let origin = active.run.origin;
        let (mut words, mut problems) = (Vec::new(), Vec::new());
        let (mut finished, mut loaded) = (ended, None);
        for msg in messages {
            if let Msg::Loaded(model) = msg {
                loaded = Some(model);
                continue;
            }
            for effect in active.run.apply(msg) {
                match effect {
                    Effect::Insert(text) => words.push(text),
                    Effect::Tell(problem) => problems.push(problem),
                    Effect::End => finished = true,
                }
            }
        }
        if loaded.is_some() {
            dictating.loaded = loaded;
        }
        if finished {
            dictating.active = None;
        }
        if !words.is_empty()
            && dictated::insert(
                world,
                origin.hub,
                origin.chat,
                &words.join(" "),
            ) == Placed::Lost
        {
            problems.push(Problem::Closed);
        }
        for problem in &problems {
            tell(world, problem);
        }
    });
}

fn tell(world: &mut World, problem: &Problem) {
    let (head, line) = problem.words();
    let Some(now) =
        world.get_resource::<Time>().map(Time::elapsed_secs)
    else {
        return;
    };
    if let Some(mut toasts) = world.get_resource_mut::<Toasts>() {
        toasts.note(StatusKind::Danger, head, line, now);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Sender;

    use bevy::app::App;
    use bevy::ecs::query::With;
    use hamlet_core::fynix::views::RichField;

    use super::*;
    use crate::testing::{composer_app, convo};

    /// A composer whose dictation looks for its models where there
    /// are none.
    fn app() -> (App, Entity) {
        let (mut app, hub) = composer_app();
        app.init_resource::<Toasts>()
            .add_plugins(plugin)
            .insert_resource(Dictating::keeping(Some(
                PathBuf::from("/nonexistent/hamlet-dictation-test"),
            )));
        (app, hub)
    }

    /// Puts a dictation of `hub`'s chat in `phase` under way, and
    /// returns the sender of the messages of its thread.
    fn under_way(
        app: &mut App,
        hub: Entity,
        phase: Phase,
    ) -> Sender<Msg> {
        let origin = Origin {
            hub,
            chat: convo(app).chat,
        };
        let (sender, link) = Link::detached();
        app.world_mut().resource_mut::<Dictating>().active =
            Some(Active {
                run: Run::new(origin, phase),
                link: Some(link),
                dir: PathBuf::new(),
            });
        sender
    }

    fn active(app: &App) -> Option<&Active> {
        app.world().resource::<Dictating>().active.as_ref()
    }

    fn typed(app: &mut App) -> String {
        let world = app.world_mut();
        let field = world
            .query_filtered::<&RichField, With<RichField>>()
            .single(world)
            .unwrap();
        field.plain().text
    }

    #[test]
    fn the_first_press_asks_before_anything_is_downloaded_and_the_next_cancels()
     {
        let (mut app, hub) = app();
        toggle(app.world_mut(), hub);
        let asked = active(&app).unwrap();
        assert_eq!(asked.run.phase, Phase::Consent);
        assert!(asked.link.is_none(), "no thread before the yes");
        assert_eq!(strip_of(app.world(), hub), Some(Strip::Consent));
        assert_eq!(face_of(app.world(), hub), Face::Busy);

        toggle(app.world_mut(), hub);
        assert!(active(&app).is_none());
        assert_eq!(strip_of(app.world(), hub), None);
    }

    #[test]
    fn a_yes_is_taken_only_for_the_question_that_was_asked() {
        let (mut app, hub) = app();
        let _sender = under_way(&mut app, hub, Phase::Loading);
        consent(app.world_mut());
        assert_eq!(active(&app).unwrap().run.phase, Phase::Loading);
        stop(app.world_mut());
        assert!(active(&app).is_none(), "a load is cancelled");
    }

    #[test]
    fn the_level_shows_while_listening_and_only_in_the_hub_it_is_for()
    {
        let (mut app, hub) = app();
        let sender = under_way(&mut app, hub, Phase::Loading);
        sender.send(Msg::Listening).unwrap();
        sender.send(Msg::Level(0.6)).unwrap();
        app.update();
        assert_eq!(face_of(app.world(), hub), Face::Listening(3));
        let elsewhere = app.world_mut().spawn_empty().id();
        assert_eq!(face_of(app.world(), elsewhere), Face::Idle);
    }

    #[test]
    fn stopping_turns_the_microphone_off_and_the_last_words_still_arrive()
     {
        let (mut app, hub) = app();
        let sender = under_way(&mut app, hub, Phase::Loading);
        sender.send(Msg::Listening).unwrap();
        app.update();
        stop(app.world_mut());
        let run = active(&app).unwrap();
        assert_eq!(run.run.phase, Phase::Finishing);
        assert!(run.link.as_ref().unwrap().is_stopped());
        assert!(!app.world().resource::<Dictating>().can_stop());

        sender.send(Msg::Transcript("last words".into())).unwrap();
        app.update();
        app.update();
        assert_eq!(typed(&mut app), "last words");
        assert!(active(&app).is_some(), "the thread has not ended");

        drop(sender);
        app.update();
        assert!(active(&app).is_none());
    }

    #[test]
    fn a_missing_microphone_ends_the_dictation_with_one_plain_toast()
    {
        let (mut app, hub) = app();
        let sender = under_way(&mut app, hub, Phase::Loading);
        sender.send(Msg::Problem(Problem::NoMic)).unwrap();
        app.update();
        assert!(active(&app).is_none());
        assert_eq!(app.world().resource::<Toasts>().len(), 1);
    }

    #[test]
    fn words_for_a_closed_hub_are_told_and_not_typed_elsewhere() {
        let (mut app, hub) = app();
        let sender = under_way(&mut app, hub, Phase::Loading);
        sender.send(Msg::Listening).unwrap();
        app.update();
        app.world_mut().despawn(hub);
        sender.send(Msg::Transcript("hello".into())).unwrap();
        app.update();
        assert_eq!(app.world().resource::<Toasts>().len(), 1);
    }
}
