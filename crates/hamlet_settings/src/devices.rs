//! The Devices page: the devices paired with the server, each with
//! its level and when it was last seen, renamed or revoked, and the
//! pairing of one more (S31).

use std::time::{SystemTime, UNIX_EPOCH};

use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use bevy::ui::AlignItems;
use hamlet_core::client::devices::{
    self, Devices, Invitations, ThisDevice, pairing_link,
};
use hamlet_core::desktop::clipboard::CopyRich;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    FrameProps, column, label, row, text_field,
};
use hamlet_core::fynix::{
    Binding, Prop, ScopedExt, ViewExt, derived, every_frame, keyed,
    resource,
};
use hamlet_core::protocol::client::{Device, DeviceId, DeviceLevel};
use hamlet_core::roll::{either, moved};
use hamlet_core::ui::styles::{
    action, bad_action, bare, description, good_action, note, parts,
    pill, segmented_words, text_input,
};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{AnyView, View};

use crate::pages::{
    SettingsAppExt, SettingsPage, alone, field, shown,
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
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            level: DeviceLevel::Chat,
            confirming: None,
            renaming: None,
        }
    }
}

pub(super) fn plugin(app: &mut bevy::app::App) {
    app.init_resource::<Ui>().add_settings_page(
        SettingsPage::new(DEVICES, "Devices", Glyph::Key, 80, || {
            page().boxed()
        })
        .now(now),
    );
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
        field("Paired", list()),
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
    let shown = derived(|world: &World| {
        (
            world.resource::<Devices>().0.clone(),
            world.resource::<Ui>().clone(),
            ThisDevice::can_full(world),
            world.get_resource::<ThisDevice>().map(|d| d.id),
        )
    })
    .when(either(moved::<Devices>(), moved::<Ui>()));
    keyed(shown, |(devices, ui, full, this)| {
        if devices.is_empty() {
            return description("No device is paired yet.").boxed();
        }
        column(
            devices
                .iter()
                .map(|device| {
                    device_row(
                        device,
                        ui,
                        Viewer {
                            full: *full,
                            is: *this == Some(device.id),
                        },
                    )
                })
                .collect::<Vec<_>>(),
        )
        .gap(8.0)
        .boxed()
    })
    .within(bare())
    .boxed()
}

/// When `device` was last there, in words.
fn presence(device: &Device, viewer: Viewer) -> String {
    if viewer.is {
        "This device".into()
    } else if device.online {
        "Online".into()
    } else {
        match device.last_seen {
            Some(at) => {
                format!(
                    "Seen {}",
                    ago(now_ms().saturating_sub(at) as i64)
                )
            }
            None => "Never connected".into(),
        }
    }
}

/// Who looks at the list: whether this device may do everything, and
/// whether the row is this device.
#[derive(Clone, Copy)]
struct Viewer {
    full: bool,
    is: bool,
}

fn device_row(device: &Device, ui: &Ui, viewer: Viewer) -> AnyView {
    let id = device.id;
    let name = if device.local && !viewer.is {
        format!("{} (this computer)", device.name)
    } else {
        device.name.clone()
    };
    let head = row((
        label(name).bold(true).wrap(false),
        pill(level_words(device.level)),
        note(presence(device, viewer)),
    ))
    .gap(8.0)
    .align(AlignItems::Center);
    let acts: Vec<AnyView> = if !viewer.full || device.local {
        Vec::new()
    } else if let Some((renaming, text)) = &ui.renaming
        && *renaming == id
    {
        let _ = text;
        vec![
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
                    devices::rename(world, id, named);
                }
            }),
            action(Glyph::Gone, "Cancel", |world| {
                world.resource_mut::<Ui>().renaming = None;
            }),
        ]
    } else if ui.confirming == Some(id) {
        vec![
            bad_action(Glyph::Gone, "Revoke It", move |world| {
                world.resource_mut::<Ui>().confirming = None;
                devices::revoke(world, id);
            }),
            action(Glyph::Check, "Keep It", |world| {
                world.resource_mut::<Ui>().confirming = None;
            }),
        ]
    } else {
        let current = device.name.clone();
        vec![
            action(Glyph::Tag, "Rename", move |world| {
                world.resource_mut::<Ui>().renaming =
                    Some((id, current.clone()));
            }),
            bad_action(Glyph::Gone, "Revoke", move |world| {
                world.resource_mut::<Ui>().confirming = Some(id);
            }),
        ]
    };
    let mut parts = vec![head.boxed()];
    if !acts.is_empty() {
        parts.push(
            row(acts).gap(8.0).align(AlignItems::Center).boxed(),
        );
    }
    column(parts).gap(4.0).boxed()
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
    let ask = good_action(Glyph::Plus, "Pair a Device", |world| {
        let level = world.resource::<Ui>().level;
        devices::invite(world, level);
    });
    column((alone(picked), alone(ask), invitation()))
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
                parts.push(crate::qr::view(link.clone(), 168.0));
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
    use hamlet_core::testing::{
        all_words, press_and_update, requests,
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
        let to = hamlet_core::client::outbox::RequestId::new();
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
}
