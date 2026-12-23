//! The system's dialog, in which the files or folders to attach to a
//! line are chosen (C33), or the folder a hamlet works on.

use std::path::PathBuf;

use bevy_app::{App, Update};
use bevy_ecs::entity::Entity;
use bevy_ecs::event::Event;
use bevy_ecs::observer::On;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::{Commands, NonSendMarker, Res, ResMut};
use hamlet_client::Tokio;
use hamlet_protocol::client::ImageInput;
use rfd::AsyncFileDialog;
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, unbounded_channel,
};

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Picker>()
        .add_observer(ask)
        .add_observer(ask_folder)
        .add_systems(Update, (open, take));
}

/// The kind of thing a dialog chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// Files of the kinds an image is taken in.
    Images,
    /// Files of any kind.
    Files,
    Folders,
}

/// Asks the chief to choose files, or folders, for `asker` in the
/// system's dialog. A dialog already open asks nothing.
#[derive(Event, Clone, Debug)]
pub struct Choose {
    pub asker: Entity,
    pub what: What,
}

/// The files or folders the chief chose for `asker`.
#[derive(Event, Clone, Debug)]
pub struct Chosen {
    pub asker: Entity,
    pub paths: Vec<PathBuf>,
}

/// Asks the chief to choose a folder for `asker` in the system's
/// dialog, which says `title`. A dialog already open asks nothing.
#[derive(Event, Clone, Debug)]
pub struct ChooseFolder {
    pub asker: Entity,
    pub title: String,
}

/// The folder the chief chose for `asker`.
#[derive(Event, Clone, Debug)]
pub struct FolderChosen {
    pub asker: Entity,
    pub folder: PathBuf,
}

enum Asked {
    Paths(Choose),
    Folder(ChooseFolder),
}

enum Picked {
    Paths(Chosen),
    Folder(FolderChosen),
    /// The dialog was closed with nothing chosen.
    Nothing,
}

/// The dialog, and who asked for it.
#[derive(Resource)]
struct Picker {
    asked: Option<Asked>,
    /// A dialog is open.
    open: bool,
    tx: UnboundedSender<Picked>,
    rx: UnboundedReceiver<Picked>,
}

impl Default for Picker {
    fn default() -> Self {
        let (tx, rx) = unbounded_channel();
        Picker {
            asked: None,
            open: false,
            tx,
            rx,
        }
    }
}

fn ask(choose: On<Choose>, mut picker: ResMut<Picker>) {
    picker.asked = Some(Asked::Paths(choose.event().clone()));
}

fn ask_folder(choose: On<ChooseFolder>, mut picker: ResMut<Picker>) {
    picker.asked = Some(Asked::Folder(choose.event().clone()));
}

/// Opens the dialog for whoever asked. The marker keeps this on the
/// main thread, where macOS wants a dialog begun.
fn open(
    _main: NonSendMarker,
    mut picker: ResMut<Picker>,
    tokio: Option<Res<Tokio>>,
) {
    if picker.open {
        picker.asked = None;
        return;
    }
    let (Some(asked), Some(tokio)) = (picker.asked.take(), tokio)
    else {
        return;
    };
    picker.open = true;
    let tx = picker.tx.clone();
    let dialog = AsyncFileDialog::new();
    match asked {
        Asked::Folder(ChooseFolder { asker, title }) => {
            let folder = dialog.set_title(title).pick_folder();
            tokio.0.spawn(async move {
                let _ = tx.send(match folder.await {
                    Some(folder) => Picked::Folder(FolderChosen {
                        asker,
                        folder: folder.path().to_path_buf(),
                    }),
                    None => Picked::Nothing,
                });
            });
        }
        Asked::Paths(Choose { asker, what }) => {
            let chosen = async move {
                match what {
                    What::Folders => dialog.pick_folders().await,
                    What::Files => dialog.pick_files().await,
                    What::Images => {
                        dialog
                            .add_filter(
                                "Images",
                                &ImageInput::ENDINGS,
                            )
                            .pick_files()
                            .await
                    }
                }
            };
            tokio.0.spawn(async move {
                let _ = tx.send(match chosen.await {
                    Some(handles) => Picked::Paths(Chosen {
                        asker,
                        paths: handles
                            .iter()
                            .map(|h| h.path().to_path_buf())
                            .collect(),
                    }),
                    None => Picked::Nothing,
                });
            });
        }
    }
}

/// Tells of what a dialog gave.
fn take(mut picker: ResMut<Picker>, mut commands: Commands) {
    while let Ok(picked) = picker.rx.try_recv() {
        picker.open = false;
        match picked {
            Picked::Paths(chosen) => commands.trigger(chosen),
            Picked::Folder(chosen) => commands.trigger(chosen),
            Picked::Nothing => {}
        }
    }
}
