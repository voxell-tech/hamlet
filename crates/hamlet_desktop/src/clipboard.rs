//! The system's clipboard, read to attach (C33): files and folders
//! copied in a file manager, and raw picture data such as a
//! screenshot, and written for what is copied.
//!
//! Every use of the system's clipboard is made by `serve`, an
//! exclusive system: on the main thread, while no other system runs.
//! The clipboard is not for several threads at once: on macOS the
//! pasteboard raises an exception when two of them touch it, and in
//! this process that exception ends in a crash. Bevy's own
//! `Clipboard` is a resource that systems borrow
//! mutably, so its users never run beside `serve` either.

use std::path::PathBuf;

use bevy_app::{App, Update};
use bevy_ecs::entity::Entity;
use bevy_ecs::event::Event;
use bevy_ecs::observer::On;
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::system::{Commands, ResMut};
use bevy_ecs::world::World;
use bevy_log::warn;
use hamlet_client::Tokio;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, unbounded_channel,
};

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Reader>()
        .init_resource::<Asked>()
        .insert_non_send(Held::default())
        .add_observer(ask)
        .add_observer(copy)
        .add_systems(Update, (serve, take).chain());
}

/// Writes `html` to the clipboard, with `text` for what takes only
/// words.
#[derive(Event, Clone, Debug)]
pub struct CopyRich {
    pub text: String,
    pub html: String,
}

/// Asks for what is on the clipboard, for `asker`.
#[derive(Event, Clone, Debug)]
pub struct Paste {
    pub asker: Entity,
}

/// The files and folders, or the bytes of PNG files made from
/// picture data, the clipboard held for `asker`. Both are empty when
/// it held neither.
#[derive(Event, Clone, Debug)]
pub struct Pasted {
    pub asker: Entity,
    pub files: Vec<PathBuf>,
    pub pictures: Vec<Vec<u8>>,
}

type Told = (Entity, Vec<PathBuf>, Vec<Vec<u8>>);

/// What waits for [`serve`], in the order it was asked.
#[derive(Resource, Default)]
struct Asked {
    reads: Vec<Entity>,
    copies: Vec<CopyRich>,
}

/// The clipboard, opened once the first time it is used and kept
/// while the window runs: on Linux, what was copied lasts while its
/// owner does. It is not for other threads, so it is held on the
/// main thread's side.
#[derive(Default)]
struct Held(Option<arboard::Clipboard>);

impl Held {
    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.0.is_none() {
            self.0 = arboard::Clipboard::new()
                .inspect_err(|error| {
                    warn!("Could not open the clipboard: {error}");
                })
                .ok();
        }
        self.0.as_mut()
    }
}

/// The pictures read, on their way to the askers, once made PNG.
#[derive(Resource)]
struct Reader {
    tx: UnboundedSender<Told>,
    rx: UnboundedReceiver<Told>,
}

impl Default for Reader {
    fn default() -> Self {
        let (tx, rx) = unbounded_channel();
        Reader { tx, rx }
    }
}

fn copy(copy: On<CopyRich>, mut asked: ResMut<Asked>) {
    asked.copies.push(copy.event().clone());
}

fn ask(paste: On<Paste>, mut asked: ResMut<Asked>) {
    asked.reads.push(paste.asker);
}

/// Performs each copy and read asked for, one after another, with no
/// other system running.
fn serve(world: &mut World) {
    let Asked { reads, copies } =
        std::mem::take(&mut *world.resource_mut::<Asked>());
    if reads.is_empty() && copies.is_empty() {
        return;
    }
    let tx = world.resource::<Reader>().tx.clone();
    let tokio = world.get_resource::<Tokio>().map(|t| t.0.clone());
    let mut held =
        world.remove_non_send::<Held>().unwrap_or_default();
    for CopyRich { text, html } in copies {
        if let Some(clipboard) = held.open()
            && let Err(error) = clipboard.set().html(html, Some(text))
        {
            warn!("Could not copy: {error}");
        }
    }
    for asker in reads {
        let found = held.open().map(read).unwrap_or_default();
        match (found, &tokio) {
            (Found::Picture(picture), Some(tokio)) => {
                // Only the pasteboard is used here; making the
                // picture a file is slow and needs no clipboard.
                let tx = tx.clone();
                tokio.spawn_blocking(move || {
                    let pictures =
                        png(&picture).into_iter().collect();
                    let _ = tx.send((asker, Vec::new(), pictures));
                });
            }
            (Found::Files(files), _) => {
                let _ = tx.send((asker, files, Vec::new()));
            }
            _ => {
                let _ = tx.send((asker, Vec::new(), Vec::new()));
            }
        }
    }
    world.insert_non_send(held);
}

/// Tells of what each read found, nothing too, so every asker hears
/// back.
fn take(mut reader: ResMut<Reader>, mut commands: Commands) {
    while let Ok((asker, files, pictures)) = reader.rx.try_recv() {
        commands.trigger(Pasted {
            asker,
            files,
            pictures,
        });
    }
}

/// What a read of the clipboard found.
#[derive(Default)]
enum Found {
    #[default]
    Nothing,
    Files(Vec<PathBuf>),
    Picture(arboard::ImageData<'static>),
}

/// The files, else the picture, on the clipboard.
fn read(clipboard: &mut arboard::Clipboard) -> Found {
    if let Ok(files) = clipboard.get().file_list()
        && !files.is_empty()
    {
        return Found::Files(files);
    }
    // Words on the clipboard are pasted as words, though what they
    // were copied from may have left a picture of them beside.
    if clipboard.get_text().is_ok_and(|text| !text.is_empty()) {
        return Found::Nothing;
    }
    clipboard.get_image().map_or(Found::Nothing, Found::Picture)
}

/// `picture` as the bytes of a PNG file.
fn png(picture: &arboard::ImageData<'_>) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    let (width, height) = (
        u32::try_from(picture.width).ok()?,
        u32::try_from(picture.height).ok()?,
    );
    PngEncoder::new(&mut png)
        .write_image(
            &picture.bytes,
            width,
            height,
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use bevy_ecs::system::{IntoSystem, System};

    use super::*;

    #[test]
    fn the_clipboard_is_used_by_one_exclusive_system() {
        // An exclusive system runs on the main thread with no other
        // system beside it.
        let mut world = World::new();
        let mut system = IntoSystem::into_system(serve);
        assert!(system.initialize(&mut world).is_exclusive());
    }

    #[test]
    fn asking_and_copying_only_queue_what_is_asked() {
        let mut app = App::new();
        app.init_resource::<Asked>()
            .add_observer(ask)
            .add_observer(copy);
        let asker = app.world_mut().spawn_empty().id();
        app.world_mut().trigger(Paste { asker });
        app.world_mut().trigger(CopyRich {
            text: "a".into(),
            html: "<b>a</b>".into(),
        });
        let asked = app.world().resource::<Asked>();
        assert_eq!(asked.reads, [asker]);
        assert_eq!(asked.copies.len(), 1);
    }
}
