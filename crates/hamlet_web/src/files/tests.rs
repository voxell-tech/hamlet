use bevy::app::{App, Update};
use bevy::ecs::observer::On;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::ResMut;
use bevy_cef::prelude::HostEmitEvent;

use super::*;

#[derive(Resource, Default)]
struct Emitted(Vec<(String, String)>);

fn app() -> App {
    let mut app = App::new();
    app.init_resource::<Opening>()
        .init_resource::<Loaded>()
        .init_resource::<Asked>()
        .init_resource::<Emitted>()
        .add_observer(
            |event: On<HostEmitEvent>,
             mut emitted: ResMut<Emitted>| {
                emitted
                    .0
                    .push((event.id.clone(), event.payload.clone()));
            },
        )
        .add_systems(Update, open_file);
    app.world_mut().spawn(page::Page(id()));
    app
}

#[test]
fn the_file_waits_for_the_page_and_is_sent_once() {
    let mut app = app();
    app.world_mut().resource_mut::<Opening>().0 =
        Some((PathBuf::from("/work/a.md"), true));
    app.update();
    assert!(app.world().resource::<Emitted>().0.is_empty());
    assert!(app.world().resource::<Opening>().0.is_some());
    app.world_mut().resource_mut::<Loaded>().0 = true;
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<Emitted>().0,
        [(
            "hamletOpen".to_owned(),
            r#"{"path":"/work/a.md","readonly":true}"#.to_owned()
        )]
    );
    assert!(app.world().resource::<Opening>().0.is_none());
}
