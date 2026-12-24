//! The Devices page: the devices paired with the server, each with
//! its level and when it was last seen, renamed or revoked, and the
//! pairing of one more (S31).

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::app::Update;
use bevy::ecs::change_detection::{Res, ResMut};
use bevy::ecs::observer::On;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::world::World;
use bevy::ui::AlignItems;
use hamlet_core::client::devices::{
    self, Devices, Invitations, ThisDevice, pairing_link,
};
use hamlet_core::client::messages::{Reconnected, Response};
use hamlet_core::desktop::clipboard::CopyRich;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    FrameProps, column, label, row, text_field,
};
use hamlet_core::fynix::{
    Binding, Prop, ScopedExt, ViewExt, derived, each, every_frame,
    keyed, resource,
};
use hamlet_core::protocol::client::{
    Device, DeviceId, DeviceLevel, RequestId,
};
use hamlet_core::roll::{either, moved};
use hamlet_core::ui::styles::{
    action, bad_action, bare, description, good_action, note, parts,
    pill, segmented_words, text_input,
};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{AnyView, View};

use crate::pages::{
    SettingsAppExt, SettingsPage, SettingsPane, alone, field, shown,
};
use crate::plans::ago;

/// Milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// The id of the Devices page.
pub const DEVICES: &str = "devices";

/// What the page holds besides the server's list.
#[derive(Resource, Clone, Debug, PartialEq)]
pub(crate) struct Ui {
    /// The level the next pairing is for.
    level: DeviceLevel,
    /// The device whose revoking waits for a second press.
    confirming: Option<DeviceId>,
    /// The device being renamed, and the name typed so far.
    renaming: Option<(DeviceId, String)>,
    /// The requests sent and not yet answered, by where their errors
    /// show.
    asked: HashMap<RequestId, Part>,
    /// The error of the last rejected request.
    problem: Option<(Part, String)>,
}

/// A part of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    List,
    Pairing,
}

/// The time presence is worded against, in milliseconds since the
/// Unix epoch.
#[derive(Resource, Default)]
struct Clock(u64);

impl Default for Ui {
    fn default() -> Self {
        Self {
            level: DeviceLevel::Chat,
            confirming: None,
            renaming: None,
            asked: HashMap::new(),
            problem: None,
        }
    }
}

pub(super) fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Ui>()
        .init_resource::<Clock>()
        .add_observer(answered)
        .add_observer(lost)
        .add_systems(
            Update,
            (tick, left.run_if(resource_changed::<SettingsPane>)),
        )
        .add_settings_page(
            SettingsPage::new(
                DEVICES,
                "Devices",
                Glyph::Key,
                80,
                || page().boxed(),
            )
            .now(now),
        );
}

// Presence is worded in minutes, so a coarse step is enough.
fn tick(mut clock: ResMut<Clock>) {
    let now = now_ms();
    if now.saturating_sub(clock.0) >= 30_000 {
        clock.0 = now;
    }
}

/// Drops what waits on the chief once the page is left.
fn left(pane: Res<SettingsPane>, mut ui: ResMut<Ui>) {
    if pane.0 != Some(DEVICES) {
        ui.confirming = None;
        ui.renaming = None;
        ui.problem = None;
    }
}

/// Awaits the answer to the request `id`.
fn ask(world: &mut World, id: RequestId, part: Part) {
    let mut ui = world.resource_mut::<Ui>();
    ui.asked.insert(id, part);
    ui.problem = None;
}

fn answered(response: On<Response>, mut ui: ResMut<Ui>) {
    if !ui.asked.contains_key(&response.to) {
        return;
    }
    if let Some(part) = ui.asked.remove(&response.to)
        && let Some(text) = devices::rejection(&response.message)
    {
        ui.problem = Some((part, text.to_string()));
    }
}

// The answers to requests sent before the loss never arrive.
fn lost(_: On<Reconnected>, mut ui: ResMut<Ui>) {
    ui.asked.clear();
}

/// The error of `part`'s last rejected request.
fn problem(part: Part) -> AnyView {
    keyed(
        derived(move |world: &World| {
            world
                .resource::<Ui>()
                .problem
                .as_ref()
                .filter(|(at, _)| *at == part)
                .map(|(_, text)| text.clone())
        })
        .when(moved::<Ui>()),
        |problem| match problem {
            Some(problem) => note(problem.clone()).boxed(),
            None => frame_none(),
        },
    )
    .within(bare())
    .boxed()
}

/// What the index shows beside the page's name.
fn now() -> Prop<String> {
    shown::<Devices>(|devices| match devices.0.len() {
        0 | 1 => "This device".into(),
        n => format!("{n} devices"),
    })
}

fn page() -> impl View {
    parts((
        field(
            "Paired",
            column((list(), problem(Part::List))).gap(8.0),
        ),
        field("Pair a Device", pairing()),
    ))
}

fn level_words(level: DeviceLevel) -> &'static str {
    match level {
        DeviceLevel::View => "View",
        DeviceLevel::Chat => "Chat",
        DeviceLevel::Full => "Full",
    }
}

fn level_about(level: DeviceLevel) -> &'static str {
    match level {
        DeviceLevel::View => {
            "Reads conversations and documents; changes nothing."
        }
        DeviceLevel::Chat => {
            "Also talks to agents: says, steers, withdraws and stops."
        }
        DeviceLevel::Full => {
            "Everything: answers approvals, edits settings, pairs \
             and revokes devices."
        }
    }
}

/// The paired devices, each in a row.
fn list() -> AnyView {
    let none = derived(|world: &World| {
        world.resource::<Devices>().0.is_empty()
    })
    .when(moved::<Devices>());
    keyed(none, |&none| {
        if none {
            return description("No device is paired yet.").boxed();
        }
        // A row is kept by its device, so that a field in it keeps
        // what is typed while the list changes.
        let ids = derived(|world: &World| {
            let devices = &world.resource::<Devices>().0;
            devices.iter().map(|d| d.id).collect::<Vec<_>>()
        })
        .when(moved::<Devices>());
        each(ids, |&id| id, |&id| device_row(id))
            .within(column(()).gap(8.0))
            .boxed()
    })
    .within(bare())
    .boxed()
}

/// The device `id`, if it is paired.
fn paired(world: &World, id: DeviceId) -> Option<&Device> {
    world.resource::<Devices>().0.iter().find(|d| d.id == id)
}

/// Whether the device `id` is this one.
fn is_this(world: &World, id: DeviceId) -> bool {
    world
        .get_resource::<ThisDevice>()
        .is_some_and(|this| this.id == id)
}

/// When `device` was last there, in words.
fn presence(device: &Device, this: bool, now: u64) -> String {
    if this {
        "This device".into()
    } else if device.online {
        "Online".into()
    } else {
        match device.last_seen {
            Some(at) => {
                format!("Seen {}", ago(now.saturating_sub(at) as i64))
            }
            None => "Never connected".into(),
        }
    }
}

/// What a row's first line shows.
#[derive(Clone, PartialEq)]
struct Head {
    name: String,
    level: DeviceLevel,
    presence: String,
}

/// What a row offers to do.
#[derive(Clone, PartialEq)]
enum Acts {
    None,
    Idle(String),
    Confirming,
    Renaming,
}

fn head_of(world: &World, id: DeviceId) -> Option<Head> {
    let device = paired(world, id)?;
    let this = is_this(world, id);
    let name = if device.local && !this {
        format!("{} (this computer)", device.name)
    } else {
        device.name.clone()
    };
    Some(Head {
        name,
        level: device.level,
        presence: presence(device, this, world.resource::<Clock>().0),
    })
}

fn acts_of(world: &World, id: DeviceId) -> Acts {
    let ui = world.resource::<Ui>();
    let Some(device) = paired(world, id) else {
        return Acts::None;
    };
    if !ThisDevice::can_full(world) || device.local {
        Acts::None
    } else if ui.renaming.as_ref().is_some_and(|(at, _)| *at == id) {
        Acts::Renaming
    } else if ui.confirming == Some(id) {
        Acts::Confirming
    } else {
        Acts::Idle(device.name.clone())
    }
}

fn device_row(id: DeviceId) -> AnyView {
    let head = derived(move |world: &World| head_of(world, id)).when(
        either(
            either(moved::<Devices>(), moved::<ThisDevice>()),
            moved::<Clock>(),
        ),
    );
    let acts = derived(move |world: &World| acts_of(world, id)).when(
        either(
            either(moved::<Devices>(), moved::<ThisDevice>()),
            moved::<Ui>(),
        ),
    );
    column((
        keyed(head, |head| match head {
            Some(head) => row((
                label(head.name.clone()).bold(true).wrap(false),
                pill(level_words(head.level)),
                note(head.presence.clone()),
            ))
            .gap(8.0)
            .align(AlignItems::Center)
            .boxed(),
            None => frame_none(),
        })
        .within(bare()),
        keyed(acts, move |acts| buttons_of(id, acts)).within(bare()),
    ))
    .gap(4.0)
    .boxed()
}

fn buttons_of(id: DeviceId, acts: &Acts) -> AnyView {
    let acts: Vec<AnyView> = match acts {
        Acts::None => return frame_none(),
        Acts::Renaming => vec![
            text_field(Binding::new(
                resource::<Ui, _>(move |ui| {
                    ui.renaming
                        .as_ref()
                        .map(|(_, text)| text.clone())
                        .unwrap_or_default()
                }),
                |world: &mut World, text: String| {
                    if let Some((_, typed)) =
                        &mut world.resource_mut::<Ui>().renaming
                    {
                        *typed = text;
                    }
                },
            ))
            .rules(text_input)
            .boxed(),
            good_action(Glyph::Check, "Rename", move |world| {
                let named = world
                    .resource_mut::<Ui>()
                    .renaming
                    .take()
                    .map(|(_, text)| text.trim().to_string())
                    .filter(|text| !text.is_empty());
                if let Some(named) = named {
                    let sent = devices::rename(world, id, named);
                    ask(world, sent, Part::List);
                }
            }),
            action(Glyph::Gone, "Cancel", |world| {
                world.resource_mut::<Ui>().renaming = None;
            }),
        ],
        Acts::Confirming => vec![
            bad_action(Glyph::Gone, "Revoke It", move |world| {
                world.resource_mut::<Ui>().confirming = None;
                let sent = devices::revoke(world, id);
                ask(world, sent, Part::List);
            }),
            action(Glyph::Check, "Keep It", |world| {
                world.resource_mut::<Ui>().confirming = None;
            }),
        ],
        Acts::Idle(name) => {
            let current = name.clone();
            vec![
                action(Glyph::Tag, "Rename", move |world| {
                    world.resource_mut::<Ui>().renaming =
                        Some((id, current.clone()));
                }),
                bad_action(Glyph::Gone, "Revoke", move |world| {
                    world.resource_mut::<Ui>().confirming = Some(id);
                }),
            ]
        }
    };
    row(acts).gap(8.0).align(AlignItems::Center).boxed()
}

/// The pairing, for a device that may pair.
fn pairing() -> AnyView {
    keyed(
        derived(|world: &World| ThisDevice::can_full(world))
            .when(moved::<ThisDevice>()),
        |&full| {
            if full {
                pair_here()
            } else {
                description(
                    "Only a device with Full access pairs another.",
                )
                .boxed()
            }
        },
    )
    .within(bare())
    .boxed()
}

/// The level to pair at, the button, and the invitation it gets.
fn pair_here() -> AnyView {
    let levels =
        [DeviceLevel::View, DeviceLevel::Chat, DeviceLevel::Full];
    let picker =
        derived(|world: &World| world.resource::<Ui>().level)
            .when(moved::<Ui>());
    let picked = keyed(picker, move |&level| {
        let at = levels.iter().position(|l| *l == level).unwrap_or(1);
        column((
            segmented_words(
                levels.map(level_words),
                at,
                move |world, at| {
                    world.resource_mut::<Ui>().level = levels[at];
                },
            ),
            description(level_about(level)),
        ))
        .gap(6.0)
        .align(AlignItems::FlexStart)
        .boxed()
    })
    .within(bare());
    let button = good_action(Glyph::Plus, "Pair a Device", |world| {
        let level = world.resource::<Ui>().level;
        let sent = devices::invite(world, level);
        ask(world, sent, Part::Pairing);
    });
    column((
        alone(picked),
        alone(button),
        problem(Part::Pairing),
        invitation(),
    ))
    .gap(8.0)
    .boxed()
}

/// The code, its countdown and its link, once the server sent them.
fn invitation() -> AnyView {
    let shown = derived(|world: &World| {
        let invitations = world.resource::<Invitations>();
        (
            invitations.asked.is_some(),
            invitations.latest.clone(),
            // Whole seconds, so the countdown draws once a second.
            now_ms() / 1000,
        )
    })
    .when(every_frame());
    keyed(shown, |(waiting, latest, _)| match latest {
        None if *waiting => {
            note("Asking the server for a code...").boxed()
        }
        None => frame_none(),
        Some(invitation) => {
            let left = invitation.expires - now_ms() as i64;
            let link = pairing_link(invitation);
            let code = invitation.code.clone();
            let (copy_code, copy_link) = (code.clone(), link.clone());
            let mut parts = vec![
                label(code).size(28.0).bold(true).wrap(false).boxed(),
            ];
            if left <= 0 {
                parts.push(
                    note(
                        "This code expired. Pair again for a new \
                         one.",
                    )
                    .boxed(),
                );
            } else {
                parts.push(
                    note(format!(
                        "Works once, for {}:{:02} more.",
                        left / 60_000,
                        left / 1000 % 60
                    ))
                    .boxed(),
                );
                parts.push(
                    label(link.clone())
                        .size(12.0)
                        .tone(Tone::Dim)
                        .boxed(),
                );
                parts.push(
                    row((
                        action(
                            Glyph::Copy,
                            "Copy Code",
                            move |world| {
                                copy(world, &copy_code);
                            },
                        ),
                        action(
                            Glyph::Copy,
                            "Copy Link",
                            move |world| {
                                copy(world, &copy_link);
                            },
                        ),
                    ))
                    .gap(8.0)
                    .boxed(),
                );
            }
            column(parts).gap(6.0).boxed()
        }
    })
    .within(bare())
    .boxed()
}

fn frame_none() -> AnyView {
    column(()).boxed()
}

/// Puts `text` on the clipboard.
fn copy(world: &mut World, text: &str) {
    world.trigger(CopyRich {
        text: text.to_string(),
        html: text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;"),
    });
}

#[cfg(test)]
mod tests {
    use bevy::app::App;
    use bevy::ecs::entity::Entity;
    use bevy::ecs::query::With;
    use bevy::input_focus::{FocusCause, FocusGained, FocusLost};
    use bevy::text::EditableText;
    use hamlet_core::testing::{
        all_words, incoming, press_and_update, requests, sent,
    };

    use super::*;
    use crate::testing::settings_page;

    fn device(id: u64, name: &str, local: bool) -> Device {
        Device {
            id: DeviceId(id),
            level: DeviceLevel::Chat,
            local,
            name: name.into(),
            online: false,
            paired_at: 0,
            last_seen: None,
        }
    }

    #[test]
    fn a_device_is_listed_and_revoked_after_a_second_press() {
        let mut app = settings_page(Some(DEVICES));
        let world = app.world_mut();
        hamlet_core::client::receive(
            world,
            hamlet_core::protocol::client::ServerMessage::Welcome(
                hamlet_core::protocol::client::Welcome {
                    device: DeviceId(1),
                    level: DeviceLevel::Full,
                    name: "Mac".into(),
                },
            ),
        );
        world.resource_mut::<Devices>().0 =
            vec![device(1, "Mac", true), device(2, "iPhone", false)];
        app.update();
        let shown = all_words(&mut app);
        assert!(shown.contains("iPhone"), "{shown}");
        assert!(shown.contains("Mac"), "{shown}");
        // The local device cannot be revoked: one Revoke button.
        press_and_update(&mut app, "Revoke");
        assert!(requests(&mut app).is_empty());
        press_and_update(&mut app, "Revoke It");
        assert_eq!(
            requests(&mut app),
            vec![serde_json::json!({
                "type": "device", "kind": "revoke", "device": 2
            })]
        );
    }

    #[test]
    fn an_invitation_shows_its_code_and_link() {
        let mut app = settings_page(Some(DEVICES));
        press_and_update(&mut app, "Pair a Device");
        let asked = requests(&mut app);
        assert_eq!(asked[0]["kind"], "invite");
        let to = RequestId::new();
        app.world_mut().resource_mut::<Invitations>().asked =
            Some(to.clone());
        hamlet_core::client::receive(
            app.world_mut(),
            hamlet_core::protocol::client::ServerMessage::Invitation(
                hamlet_core::protocol::client::Invitation {
                    addresses: vec!["ws://127.0.0.1:7117".into()],
                    code: "K7M2QX9A".into(),
                    expires: now_ms() as i64 + 300_000,
                    pin: None,
                    to,
                },
            ),
        );
        app.update();
        let shown = all_words(&mut app);
        assert!(shown.contains("K7M2QX9A"), "{shown}");
        assert!(shown.contains("hamlet://pair?a=ws"), "{shown}");
    }

    #[test]
    fn a_device_that_may_only_view_cannot_revoke_or_pair() {
        let mut app = settings_page(Some(DEVICES));
        let world = app.world_mut();
        hamlet_core::client::receive(
            world,
            hamlet_core::protocol::client::ServerMessage::Welcome(
                hamlet_core::protocol::client::Welcome {
                    device: DeviceId(2),
                    level: DeviceLevel::View,
                    name: "iPad".into(),
                },
            ),
        );
        world.resource_mut::<Devices>().0 =
            vec![device(3, "Watch", false)];
        app.update();
        let shown = all_words(&mut app);
        assert!(shown.contains("Watch"));
        assert!(!shown.contains("Revoke"), "{shown}");
        assert!(
            shown.contains("Only a device with Full access"),
            "{shown}"
        );
    }

    /// The page of a device with full access, with one other device.
    fn full_page() -> App {
        let mut app = settings_page(Some(DEVICES));
        app.world_mut().resource_mut::<Devices>().0 =
            vec![device(2, "iPhone", false)];
        app.update();
        app
    }

    /// Takes the request sent last and answers it with a fault.
    fn refuse(app: &mut App, text: &str) {
        let sent = sent(app).pop().unwrap();
        incoming(
            app,
            serde_json::json!({
                "type": "fault", "to": sent["id"], "text": text
            }),
        );
    }

    #[test]
    fn typed_text_outlasts_a_device_update_and_is_sent() {
        let mut app = full_page();
        press_and_update(&mut app, "Rename");
        let input = app
            .world_mut()
            .query_filtered::<Entity, With<EditableText>>()
            .single(app.world())
            .unwrap();
        app.world_mut().trigger(FocusGained {
            entity: input,
            cause: FocusCause::Pressed,
        });
        app.world_mut().flush();
        app.world_mut()
            .get_mut::<EditableText>(input)
            .unwrap()
            .editor_mut()
            .set_text("Pocket");
        app.world_mut().resource_mut::<Devices>().0[0].online = true;
        app.update();
        assert!(all_words(&mut app).contains("Online"));
        app.world_mut().trigger(FocusLost { entity: input });
        app.world_mut().flush();
        app.update();
        assert!(app.world().get_entity(input).is_ok());
        press_and_update(&mut app, "Rename");
        assert_eq!(
            requests(&mut app),
            vec![serde_json::json!({
                "type": "device", "kind": "rename", "device": 2,
                "name": "Pocket"
            })]
        );
    }

    #[test]
    fn presence_is_worded_again_as_time_passes() {
        let mut app = full_page();
        let seen = now_ms();
        app.world_mut().resource_mut::<Devices>().0[0].last_seen =
            Some(seen);
        app.update();
        assert!(all_words(&mut app).contains("Seen just now"));
        app.world_mut().resource_mut::<Clock>().0 = seen + 5 * 60_000;
        app.update();
        let shown = all_words(&mut app);
        assert!(shown.contains("Seen 5 min ago"), "{shown}");
    }

    #[test]
    fn leaving_the_page_disarms_revoke() {
        let mut app = full_page();
        press_and_update(&mut app, "Revoke");
        app.world_mut().resource_mut::<SettingsPane>().0 = None;
        app.update();
        app.world_mut().resource_mut::<SettingsPane>().0 =
            Some(DEVICES);
        app.update();
        let shown = all_words(&mut app);
        assert!(!shown.contains("Revoke It"), "{shown}");
    }

    #[test]
    fn a_rejected_request_shows_its_error() {
        let mut app = full_page();
        press_and_update(&mut app, "Revoke");
        press_and_update(&mut app, "Revoke It");
        refuse(&mut app, "No such device.");
        let shown = all_words(&mut app);
        assert!(shown.contains("No such device."), "{shown}");

        press_and_update(&mut app, "Pair a Device");
        refuse(&mut app, "No code.");
        let shown = all_words(&mut app);
        assert!(shown.contains("No code."), "{shown}");
        assert!(!shown.contains("Asking the server"), "{shown}");
    }
}
