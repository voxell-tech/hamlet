//! Closing the window only after editor saves are confirmed.

use std::collections::HashMap;

use bevy::app::{App, AppExit, Update};
use bevy::ecs::prelude::*;
use hamlet_core::client::messages::{Reconnected, Response};
use hamlet_core::desktop::editor;
use hamlet_core::fynix::views::{FrameProps, column};
use hamlet_core::fynix::{ViewExt, keyed, resource};
use hamlet_core::overlays::OverlayAppExt;
use hamlet_core::protocol::client as protocol;
use hamlet_core::saving::{CloseThen, Saving, Then};
use hamlet_core::ui::styles::{action, bad_action, note};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{AnyView, View};

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Saves>()
        .add_overlay(80, || screen().boxed())
        .add_observer(
            |saving: On<Saving>, mut saves: ResMut<Saves>| {
                saves.pending.insert(saving.0.clone(), None);
            },
        )
        .add_observer(
            |close: On<CloseThen>, mut commands: Commands| {
                let then = close.0;
                commands.queue(move |world: &mut World| {
                    close_then(world, Some(then));
                });
            },
        )
        .add_observer(answered)
        .add_observer(reconnected)
        .add_systems(Update, settle.run_if(closing));
}

#[derive(Resource, Default)]
pub(crate) struct Saves {
    pending: HashMap<protocol::RequestId, Option<String>>,
    closing: bool,
    then: Option<Then>,
}

/// Whether the window is closing, waiting for editor saves.
pub(crate) fn is_closing(world: &World) -> bool {
    world
        .get_resource::<Saves>()
        .is_some_and(|saves| saves.closing)
}

pub(crate) fn close(world: &mut World) {
    close_then(world, None);
}

/// [`close`], taking `then` once no save waits.
pub(crate) fn close_then(world: &mut World, then: Option<Then>) {
    let mut saves = world.get_resource_or_init::<Saves>();
    saves.closing = true;
    if then.is_some() {
        saves.then = then;
    }
    settle(world);
}

fn settle(world: &mut World) {
    editor::poll(world);
    if world.resource::<Saves>().pending.is_empty() {
        exit(world);
    }
}

fn exit(world: &mut World) {
    let mut saves = world.resource_mut::<Saves>();
    saves.closing = false;
    if saves.then.take().is_none_or(|then| then(world)) {
        world.write_message(AppExit::Success);
    }
}

fn answered(response: On<Response>, mut saves: ResMut<Saves>) {
    if !saves.pending.contains_key(&response.to) {
        return;
    }
    match &response.message {
        protocol::ServerMessage::Reply(reply)
            if reply.kind == protocol::ReplyKind::Notice =>
        {
            saves.pending.remove(&response.to);
        }
        protocol::ServerMessage::Reply(reply) => {
            saves.pending.insert(
                response.to.clone(),
                Some(reply.text.clone()),
            );
        }
        protocol::ServerMessage::Fault(fault) => {
            saves.pending.insert(
                response.to.clone(),
                Some(fault.text.clone()),
            );
        }
        _ => {}
    }
}

fn reconnected(_: On<Reconnected>, mut saves: ResMut<Saves>) {
    for error in saves.pending.values_mut() {
        *error = Some(
            "The connection was lost before this save was \
             confirmed. Inspect the server document before applying \
             the kept copy again."
                .into(),
        );
    }
}

fn closing(saves: Res<Saves>) -> bool {
    saves.closing
}

pub(crate) fn screen() -> impl View {
    keyed(
        resource::<Saves, _>(|s| (s.closing, s.pending.clone())),
        |(closing, pending)| {
            if !closing {
                return column(()).boxed();
            }
            let errors = pending
                .values()
                .flatten()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            let text = if errors.is_empty() {
                "Waiting for the server to confirm editor saves. \
                 Closing now keeps local copies, but the server may \
                 not have saved them."
                    .into()
            } else {
                errors
            };
            AnyView::new(move |cx: &mut hamlet_core::ui::Cx| {
                let copies = editor::copies(cx.world)
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                let panel = cx.build(
                    column((
                        note(text),
                        note(format!("Recovery copies:\n{copies}")),
                        action(Glyph::Back, "Keep Open", |world| {
                            let mut saves =
                                world.resource_mut::<Saves>();
                            saves.closing = false;
                            saves.then = None;
                            world.remove_resource::<
                                crate::updates::Restarting,
                            >();
                        }),
                        bad_action(
                            Glyph::Leave,
                            "Close with Copies",
                            exit,
                        ),
                    ))
                    .gap(8.0)
                    .padding(bevy::ui::UiRect::all(bevy::ui::px(
                        24.0,
                    )))
                    .fill(cx.theme().palette.card),
                );
                cx.world
                    .entity_mut(panel)
                    .insert(bevy::ui::GlobalZIndex(1000));
                if let Some(mut node) =
                    cx.world.get_mut::<bevy::ui::Node>(panel)
                {
                    node.position_type =
                        bevy::ui::PositionType::Absolute;
                    node.left = bevy::ui::percent(20.0);
                    node.top = bevy::ui::px(60.0);
                    node.width = bevy::ui::percent(60.0);
                }
                panel
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use bevy::app::AppExit;
    use bevy::ecs::prelude::*;
    use bevy::ecs::system::In;
    use hamlet_core::client::outbox::Outbox;
    use hamlet_core::desktop::editor::{Edit, Opener};
    use hamlet_core::desktop::open::Launch;
    use hamlet_core::protocol::client as protocol;

    #[derive(Resource, Default)]
    struct Opened(Vec<std::path::PathBuf>);

    #[test]
    fn closing_after_a_last_editor_save_waits_for_the_servers_receipt()
     {
        let mut app = crate::testing::panel_app();
        app.add_plugins((
            hamlet_core::desktop::DesktopPlugin { window: false },
            super::plugin,
            hamlet_settings::plugin,
        ));
        app.init_resource::<Opened>();
        let opener = app.world_mut().register_system(
            |In(path): In<std::path::PathBuf>,
             mut opened: ResMut<Opened>| {
                opened.0.push(path);
                Launch::Started
            },
        );
        app.insert_resource(Opener(opener));
        app.world_mut().trigger(Edit {
            key: "charter".into(),
            text: "old".into(),
        });
        app.update();
        let file = app.world().resource::<Opened>().0[0].clone();
        std::fs::write(&file, "The last save").unwrap();
        crate::window::quit(app.world_mut());
        assert_eq!(app.should_exit(), None);
        let id = app
            .world()
            .resource::<Outbox>()
            .iter()
            .find_map(|m| match m {
                protocol::ClientMessage::Edit(
                    protocol::Edit::Charter {
                        id,
                        text: Some(text),
                    },
                ) if text == "The last save" => Some(id.clone()),
                _ => None,
            })
            .expect("the final poll queues the edit before closing");
        hamlet_core::client::receive(
            app.world_mut(),
            protocol::ServerMessage::Reply(protocol::Reply {
                to: id,
                kind: protocol::ReplyKind::Notice,
                text: "Saved.".into(),
                upload: None,
                image: None,
                images: Vec::new(),
                file: None,
                files: Vec::new(),
            }),
        );
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::Success));
        drop(app);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "The last save"
        );
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
    #[derive(Resource, Default)]
    struct Steps(usize);

    fn step(world: &mut World) -> bool {
        world.resource_mut::<Steps>().0 += 1;
        true
    }

    #[test]
    fn a_step_on_closing_waits_for_the_saves_and_keep_open_drops_it()
    {
        use hamlet_core::testing::press;
        let mut app = crate::testing::panel_app();
        app.add_plugins((
            hamlet_core::desktop::DesktopPlugin { window: false },
            super::plugin,
            hamlet_settings::plugin,
        ));
        app.init_resource::<Opened>().init_resource::<Steps>();
        let opener = app.world_mut().register_system(
            |In(path): In<std::path::PathBuf>,
             mut opened: ResMut<Opened>| {
                opened.0.push(path);
                Launch::Started
            },
        );
        app.insert_resource(Opener(opener));
        app.world_mut().trigger(Edit {
            key: "charter".into(),
            text: "old".into(),
        });
        app.update();
        let file = app.world().resource::<Opened>().0[0].clone();
        std::fs::write(&file, "Unconfirmed").unwrap();
        hamlet_core::desktop::editor::poll(app.world_mut());
        hamlet_core::fynix::mount::<
            hamlet_core::ui::theme::HamletTheme,
        >(app.world_mut(), super::screen());

        super::close_then(app.world_mut(), Some(step));
        app.update();
        assert_eq!(app.world().resource::<Steps>().0, 0);
        assert_eq!(app.should_exit(), None);
        press(&mut app, "Keep Open");
        app.update();
        assert_eq!(app.world().resource::<Steps>().0, 0);
        assert_eq!(app.should_exit(), None);

        super::close_then(app.world_mut(), Some(step));
        app.update();
        press(&mut app, "Close with Copies");
        app.update();
        assert_eq!(app.world().resource::<Steps>().0, 1);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
        drop(app);
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_step_that_fails_keeps_the_window_open() {
        let mut app = crate::testing::panel_app();
        app.add_plugins(super::plugin);
        super::close_then(app.world_mut(), Some(|_| false));
        app.update();
        assert_eq!(app.should_exit(), None);
        assert!(!app.world().resource::<super::Saves>().closing);
    }

    #[test]
    fn an_in_flight_save_keeps_the_window_open_and_offers_visible_recovery_copies()
     {
        use hamlet_core::testing::{all_words, press};
        let mut app = crate::testing::panel_app();
        app.add_plugins((
            hamlet_core::desktop::DesktopPlugin { window: false },
            super::plugin,
            hamlet_settings::plugin,
        ));
        app.init_resource::<Opened>();
        let opener = app.world_mut().register_system(
            |In(path): In<std::path::PathBuf>,
             mut opened: ResMut<Opened>| {
                opened.0.push(path);
                Launch::Started
            },
        );
        app.insert_resource(Opener(opener));
        app.world_mut().trigger(Edit {
            key: "charter".into(),
            text: "old".into(),
        });
        app.update();
        let file = app.world().resource::<Opened>().0[0].clone();
        std::fs::write(&file, "Offline save").unwrap();
        hamlet_core::desktop::editor::poll(app.world_mut());
        app.world_mut()
            .resource_mut::<Outbox>()
            .drain()
            .for_each(drop);
        crate::window::quit(app.world_mut());
        assert_eq!(app.should_exit(), None);
        app.world_mut()
            .trigger(hamlet_core::client::messages::Reconnected);
        hamlet_core::fynix::mount::<
            hamlet_core::ui::theme::HamletTheme,
        >(app.world_mut(), super::screen());
        app.update();
        let shown = all_words(&mut app);
        assert!(shown.contains("Inspect the server document"));
        assert!(shown.contains(file.to_str().unwrap()));
        press(&mut app, "Close with Copies");
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::Success));
        drop(app);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "Offline save"
        );
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
