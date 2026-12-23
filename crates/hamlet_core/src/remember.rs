//! What the window keeps between launches in its view folder's
//! `view.toml`: each part keeps its own section, put back as the part
//! is added and written a moment after it changes.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use bevy::app::{App, AppExit, Last};
use bevy::ecs::component::{Component, Mutable};
use bevy::ecs::message::MessageReader;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::system::{Local, Res, ResMut};
use bevy::ecs::world::FromWorld;
use bevy::time::Time;
use hamlet_client::ViewFolder;
use serde::Serialize;
use serde::de::DeserializeOwned;
use toml::Table;

use crate::display::PacingEval;
use crate::ui::frames::FrameNeed;

/// Seconds a change waits before it is written, so that dragging a
/// divider writes once.
const SETTLE: f32 = 0.8;

/// The seconds before a view that could not be written is tried
/// again.
const RETRY: f32 = 5.0;

/// The error of a file the window keeps that does not parse.
pub fn unparsed(file: &Path, why: &str) -> anyhow::Error {
    anyhow!(
        "{} does not parse: {why}. Fix it or remove it.",
        file.display()
    )
}

/// Writes `text` as the whole of `file`: beside it first and then
/// renamed over it, so that a write that ends early leaves what
/// `file` held.
pub fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    let part = file.with_extension("part");
    let mut written = std::fs::File::create(&part)?;
    written.write_all(text.as_bytes())?;
    written.sync_all()?;
    drop(written);
    std::fs::rename(&part, file)
}

/// The view kept in the window's folder, as read at launch; empty
/// before the first launch.
#[derive(Resource, Clone, Debug, Default)]
pub struct Remembered(Table);

impl Remembered {
    /// The view `view` keeps; an error naming the file when it does
    /// not parse.
    pub fn read(view: &Path) -> Result<Self> {
        let file = file(view);
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(e) => {
                return Err(e).with_context(|| {
                    format!("reading {}", file.display())
                });
            }
        };
        text.parse::<Table>()
            .map(Self)
            .map_err(|e| unparsed(&file, e.message()))
    }

    /// The section `key` as kept; none when it is missing or no
    /// longer has the shape `S`.
    fn section<S: DeserializeOwned>(&self, key: &str) -> Option<S> {
        self.0
            .get(key)
            .and_then(|kept| kept.clone().try_into().ok())
    }
}

/// The view as it is to be written, and when.
#[derive(Resource, Default)]
struct Unwritten {
    view: Option<Table>,
    due: Option<f32>,
}

fn file(view: &Path) -> PathBuf {
    view.join("view.toml")
}

/// How a part keeps something between launches.
pub trait RememberAppExt {
    /// Keeps the resource `R` whole under `key`.
    fn remember<R>(&mut self, key: &'static str) -> &mut Self
    where
        R: Kept + Clone + Serialize + DeserializeOwned;

    /// Keeps what `take` reads from the resource `R` under `key`, and
    /// at launch hands what was kept to `put`.
    fn remember_as<R, S>(
        &mut self,
        key: &'static str,
        take: fn(&R) -> S,
        put: fn(&mut R, S),
    ) -> &mut Self
    where
        R: Kept,
        S: Serialize + DeserializeOwned + Send + Sync + 'static;
}

/// A resource something of which can be kept: one a part may change.
pub trait Kept:
    Resource + Component<Mutability = Mutable> + FromWorld
{
}

impl<R: Resource + Component<Mutability = Mutable> + FromWorld> Kept
    for R
{
}

impl RememberAppExt for App {
    fn remember<R>(&mut self, key: &'static str) -> &mut Self
    where
        R: Kept + Clone + Serialize + DeserializeOwned,
    {
        self.remember_as::<R, R>(key, R::clone, |r, kept| *r = kept)
    }

    fn remember_as<R, S>(
        &mut self,
        key: &'static str,
        take: fn(&R) -> S,
        put: fn(&mut R, S),
    ) -> &mut Self
    where
        R: Kept,
        S: Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        // The first section kept sets up the writing.
        if !self.world().contains_resource::<Unwritten>() {
            self.init_resource::<Unwritten>()
                .init_resource::<FrameNeed>()
                .configure_sets(Last, PacingEval)
                .add_systems(Last, write.before(PacingEval));
        }
        self.init_resource::<Remembered>().init_resource::<R>();
        let world = self.world_mut();
        if let Some(kept) =
            world.resource::<Remembered>().section::<S>(key)
        {
            put(&mut world.resource_mut::<R>(), kept);
        }
        self.add_systems(
            Last,
            (move |r: Res<R>,
                   remembered: Res<Remembered>,
                   time: Res<Time>,
                   mut unwritten: ResMut<Unwritten>| {
                let Ok(section) = toml::Value::try_from(take(&r))
                else {
                    return;
                };
                let view = unwritten
                    .view
                    .get_or_insert_with(|| remembered.0.clone());
                if view.get(key) != Some(&section) {
                    view.insert(key.to_owned(), section);
                    unwritten.due =
                        Some(time.elapsed_secs() + SETTLE);
                }
            })
            .run_if(resource_changed::<R>)
            .before(write),
        )
    }
}

/// Writes the view once it has changed and then stood still, or at
/// once as the window closes.
fn write(
    mut exits: MessageReader<AppExit>,
    time: Res<Time>,
    folder: Option<Res<ViewFolder>>,
    mut unwritten: ResMut<Unwritten>,
    mut written: Local<Option<Table>>,
    frames: Res<FrameNeed>,
) {
    let now = time.elapsed_secs();
    let (Some(folder), Some(at)) = (folder, unwritten.due) else {
        return;
    };
    if now < at && exits.read().next().is_none() {
        frames.later();
        return;
    }
    unwritten.due = None;
    let Some(view) = unwritten.view.clone() else {
        return;
    };
    if written.as_ref() == Some(&view) {
        return;
    }
    let saved = toml::to_string(&view).is_ok_and(|text| {
        std::fs::create_dir_all(&folder.0).is_ok()
            && replace(&file(&folder.0), &text).is_ok()
    });
    match saved {
        true => *written = Some(view),
        // Tried again a while later, as the folder may come back.
        false => {
            *written = None;
            unwritten.due = Some(now + RETRY);
            frames.later();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use hamlet_testing::Scratch;
    use serde::Deserialize;

    use super::*;

    #[derive(
        Resource,
        Clone,
        Default,
        Serialize,
        Deserialize,
        PartialEq,
        Debug,
    )]
    struct Sky {
        hour: f32,
    }

    #[derive(Resource, Default)]
    struct Sound {
        muted: bool,
        volume: f32,
    }

    fn app(view: &Path) -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(ViewFolder(view.to_path_buf()))
            .insert_resource(Remembered::read(view).unwrap())
            // A table ahead of a plain value.
            .remember::<Sky>("clouds")
            .remember_as::<Sound, bool>(
                "muted",
                |sound| sound.muted,
                |sound, muted| sound.muted = muted,
            );
        app
    }

    #[test]
    fn what_a_part_keeps_returns_at_the_next_launch() {
        let view = Scratch::new("remember-launch");
        let mut first = app(&view);
        first.update();
        first.world_mut().resource_mut::<Sky>().hour = 18.5;
        first.world_mut().resource_mut::<Sound>().muted = true;
        first.world_mut().resource_mut::<Sound>().volume = 0.3;
        first.update();
        assert!(!file(&view).exists());
        first
            .world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(1));
        first.update();

        let next = app(&view);
        assert_eq!(
            *next.world().resource::<Sky>(),
            Sky { hour: 18.5 }
        );
        let sound = next.world().resource::<Sound>();
        assert!(sound.muted);
        assert_eq!(sound.volume, 0.0);
    }

    #[test]
    fn a_view_that_does_not_parse_is_refused_and_left() {
        let view = Scratch::new("remember-unparsed");
        let text = "sky = [\n";
        std::fs::write(file(&view), text).unwrap();
        let error = Remembered::read(&view).unwrap_err().to_string();
        assert!(
            error.starts_with(&format!(
                "{} does not parse",
                file(&view).display()
            )),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(file(&view)).unwrap(),
            text
        );
    }
}
