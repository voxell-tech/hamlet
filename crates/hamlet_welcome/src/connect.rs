//! Pairing this window with a server that is not on this computer:
//! a link from the server's Devices page, and a name for this device
//! (S31).

use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_core::client::connection::connect_to;
use hamlet_core::client::devices::{
    DeviceFile, PairResult, last_known, target_of_link,
};
use hamlet_core::fynix::views::text_field;
use hamlet_core::fynix::{
    Binding, ScopedExt, ViewExt, derived, keyed, resource,
};
use hamlet_core::ui::AnyView;
use hamlet_core::ui::styles::{
    bare, description, good_action, group, text_input,
};
use hamlet_core::ui::widgets::hint::hinted;
use hamlet_core::ui::widgets::icons::Glyph;

use super::pages::said;

/// What is typed to pair, and why it did not work.
#[derive(Resource, Clone, Debug)]
pub(crate) struct Connect {
    link: String,
    name: String,
    problem: Option<String>,
}

impl Default for Connect {
    fn default() -> Self {
        Self {
            link: String::new(),
            name: machine_name(),
            problem: None,
        }
    }
}

/// What this computer calls itself, without its network suffix.
fn machine_name() -> String {
    let named = std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|name| name.trim().trim_end_matches(".local").to_owned())
        .filter(|name| !name.is_empty());
    named.unwrap_or_else(|| "My Device".into())
}

/// Puts back the name this device had on the server it paired with
/// last, so a revoked device keeps it.
pub(crate) fn remember_name(world: &mut World) {
    let known = world
        .get_resource::<DeviceFile>()
        .and_then(|file| last_known(&file.0))
        .map(|known| known.name);
    if let Some(name) = known {
        world.resource_mut::<Connect>().name = name;
    }
}

/// Pairs with the server the link names.
pub(super) fn run(world: &mut World) {
    let (link, name) = {
        let connect = world.resource::<Connect>();
        (connect.link.clone(), connect.name.clone())
    };
    match target_of_link(&link, &name) {
        Ok(target) => {
            world.resource_mut::<Connect>().problem = None;
            connect_to(world, target);
        }
        Err(problem) => {
            world.resource_mut::<Connect>().problem = Some(problem);
        }
    }
}

/// The form: the link, the name and the button, with what went
/// wrong.
pub(super) fn form() -> AnyView {
    let field = |read: fn(&Connect) -> String,
                 write: fn(&mut Connect, String),
                 hint: &'static str| {
        hinted(
            text_field(Binding::new(
                resource::<Connect, _>(read),
                move |world: &mut World, text: String| {
                    write(&mut world.resource_mut::<Connect>(), text);
                },
            ))
            .rules(text_input),
            hint,
        )
    };
    let news = keyed(
        derived(|world: &World| {
            let problem = world.resource::<Connect>().problem.clone();
            let fault = world
                .get_resource::<PairResult>()
                .and_then(|result| result.fault.clone());
            problem.or(fault)
        })
        .when(hamlet_core::fynix::every_frame()),
        |why| match why {
            Some(why) => said(why.clone()).boxed(),
            None => bare().boxed(),
        },
    )
    .within(bare());
    group((
        description(
            "Or pair with another computer's Hamlet: on its \
             Settings, Devices page, choose Pair a Device and paste \
             its link here.",
        ),
        field(
            |connect| connect.link.clone(),
            |connect, text| connect.link = text,
            "Pairing link, hamlet://pair?...",
        ),
        field(
            |connect| connect.name.clone(),
            |connect, text| connect.name = text,
            "A name for this device, such as iPhone",
        ),
        news,
        good_action(Glyph::Signal, "Pair", super::commit),
    ))
    .boxed()
}

#[cfg(test)]
mod tests {
    use hamlet_core::client::connection::Remote;

    use super::*;

    #[test]
    fn a_link_that_does_not_read_is_told_and_a_good_one_connects() {
        let mut world = World::new();
        world.insert_resource(
            hamlet_core::client::Connection::default(),
        );
        world.insert_resource(Connect {
            link: "nonsense".into(),
            name: "Phone".into(),
            problem: None,
        });
        run(&mut world);
        assert!(world.resource::<Connect>().problem.is_some());
        assert!(!world.contains_resource::<Remote>());
        world.resource_mut::<Connect>().link =
            "hamlet://pair?a=ws%3A%2F%2F127.0.0.1%3A1&c=ABCD1234"
                .into();
        run(&mut world);
        assert_eq!(world.resource::<Connect>().problem, None);
        assert!(world.contains_resource::<Remote>());
    }
}
