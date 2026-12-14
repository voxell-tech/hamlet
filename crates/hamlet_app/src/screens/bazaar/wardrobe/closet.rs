//! The closet: the files of what is worn, and of what the chief just
//! bought, downloaded from the bazaar's server a part at a time and
//! handed to the realm, which keeps them in memory in [`Outfits`]. A
//! file is downloaded once the chief owns its asset; one no one wears
//! any more is let go of, and those of what was bought when the
//! chief signs out.

use std::collections::{BTreeMap, BTreeSet};

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_realm::dress::Outfits;

use super::{
    Answer, Dressed, Wardrobe, asset, asset_of, call, file_came,
    file_missed, file_of,
};
use crate::bazaar::market::Market;
use crate::bazaar::market::assets::asset_file;
use crate::bazaar::market::client::Refusal;
use crate::bazaar::shelf::now;

/// The most bytes of a file asked for at once.
pub(crate) const PART: u64 = 512 * 1024;

/// The wait before a file that could not be downloaded is asked for
/// again, in milliseconds.
pub(crate) const RETRY: u64 = 30_000;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Closet>().add_systems(Update, tend);
}

/// The file being downloaded, and those that could not be lately.
#[derive(Resource, Default)]
pub(crate) struct Closet {
    pub download: Option<Download>,
    /// The files of assets bought, kept in the realm until the chief
    /// signs out.
    kept: BTreeSet<String>,
    /// When each file that could not be downloaded was last asked
    /// for, in milliseconds since 1970.
    missed: BTreeMap<String, u64>,
}

/// A file being downloaded.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Download {
    /// Its name, the `id@version` worn.
    pub file: String,
    /// The bytes come so far.
    bytes: Vec<u8>,
}

impl Download {
    /// The download of the file `file`, from its first byte.
    pub fn of(file: String) -> Self {
        Download {
            file,
            bytes: Vec::new(),
        }
    }

    /// Takes in the next part; true once it was the last, shorter
    /// than [`PART`].
    pub fn took(&mut self, part: Vec<u8>) -> bool {
        let last = (part.len() as u64) < PART;
        self.bytes.extend(part);
        last
    }

    /// The byte the next part begins at.
    pub fn from(&self) -> u64 {
        self.bytes.len() as u64
    }
}

impl Closet {
    /// Whether the file `file` could not be downloaded lately.
    pub fn missed(&self, file: &str) -> bool {
        self.missed.contains_key(file)
    }

    /// Lets go of the files kept for what was bought.
    pub fn forget(&mut self) {
        self.kept.clear();
        self.download = None;
    }
}

/// Whether the file `file` is in the realm.
pub(crate) fn has(world: &World, file: &str) -> bool {
    world
        .get_resource::<Outfits>()
        .is_some_and(|outfits| outfits.files.contains_key(file))
}

/// Has the realm keep the file of the asset `id` bought, whose
/// download begins at once if the realm lacks it.
pub(crate) fn keep(world: &mut World, id: &str) {
    let Some(file) = asset(world, id).map(|asset| file_of(&asset))
    else {
        return;
    };
    world.resource_mut::<Closet>().kept.insert(file.clone());
    let size = world
        .get_resource::<Outfits>()
        .and_then(|outfits| outfits.files.get(&file))
        .map(|bytes| bytes.len() as u64);
    match size {
        Some(size) => file_came(world, &file, size),
        None => {
            world.resource_mut::<Closet>().missed.remove(&file);
            tend(world);
        }
    }
}

/// Lets go of the files no one wears and none is kept for, and
/// begins to download the first one wanted and owned that the realm
/// lacks, unless it could not be lately.
fn tend(world: &mut World) {
    let Some(outfits) = world.get_resource::<Outfits>() else {
        return;
    };
    let worn = world.resource::<Dressed>().files();
    let kept = world.resource::<Closet>().kept.clone();
    let wanted = worn
        .iter()
        .chain(&kept)
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let unwanted = outfits
        .files
        .keys()
        .any(|file| !wanted.contains(file.as_str()));
    if unwanted {
        world
            .resource_mut::<Outfits>()
            .files
            .retain(|file, _| wanted.contains(file.as_str()));
    }
    if world.resource::<Closet>().download.is_some()
        || !world.resource::<Market>().signed_in()
    {
        return;
    }
    let now = now();
    let wardrobe = world.resource::<Wardrobe>();
    let closet = world.resource::<Closet>();
    let next =
        worn.iter()
            .filter(|file| wardrobe.owns(asset_of(file)))
            .chain(&kept)
            .find(|file| {
                !has(world, file)
                    && closet.missed.get(*file).is_none_or(|at| {
                        now.saturating_sub(*at) >= RETRY
                    })
            })
            .cloned();
    let Some(file) = next else {
        return;
    };
    let mut closet = world.resource_mut::<Closet>();
    closet.missed.remove(&file);
    closet.download = Some(Download::of(file));
    fetch(world);
}

/// Asks for the next part of the file downloaded.
fn fetch(world: &mut World) {
    let Some(download) = &world.resource::<Closet>().download else {
        return;
    };
    let (file, from) = (download.file.clone(), download.from());
    let Some(token) = world.resource::<Market>().token() else {
        world.resource_mut::<Closet>().download = None;
        return;
    };
    let id = asset_of(&file).to_string();
    call(
        world,
        async move { asset_file(&token, &id, from, PART).await },
        move |part| Answer::Part(file, from, part),
    );
}

/// Takes in the part of the file `file` from the byte `from` on.
pub(crate) fn came(
    world: &mut World,
    file: String,
    from: u64,
    part: Result<Vec<u8>, Refusal>,
) {
    let mut closet = world.resource_mut::<Closet>();
    let Some(download) = &mut closet.download else {
        return;
    };
    if download.file != file || download.from() != from {
        return;
    }
    let part = match part {
        Ok(part) => part,
        Err(why) => {
            bevy::log::warn!(
                "the file {file} did not come: {}",
                why.words()
            );
            closet.download = None;
            closet.kept.remove(&file);
            closet.missed.insert(file.clone(), now());
            return file_missed(world, &file, why);
        }
    };
    if !download.took(part) {
        return fetch(world);
    }
    let Some(download) = closet.download.take() else {
        return;
    };
    let size = download.bytes.len() as u64;
    if let Some(mut outfits) = world.get_resource_mut::<Outfits>() {
        outfits.files.insert(download.file.clone(), download.bytes);
    }
    file_came(world, &download.file, size);
}
