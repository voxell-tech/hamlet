//! The versions of the chief's listings as the seller's desk lays
//! them out: newest first, each against the one before, the details
//! a listing is shown with, the files of a version, the tags in use
//! and the fee asked to verify one.

use serde::Deserialize;

use crate::bazaar::market::lot::{
    Release, Shown, Sold, Stage, semver,
};

/// `versions`, newest first.
pub(crate) fn newest_first(versions: &[Release]) -> Vec<Release> {
    let mut all = versions.to_vec();
    all.sort_by_key(|one| std::cmp::Reverse(semver(&one.version)));
    all
}

/// The version before `version` among `versions`, if there is one.
pub(crate) fn before<'a>(
    versions: &'a [Release],
    version: &str,
) -> Option<&'a Release> {
    let at = semver(version);
    versions
        .iter()
        .filter(|one| semver(&one.version) < at)
        .max_by_key(|one| semver(&one.version))
}

/// The details `sold` is shown with: those of its newest live
/// version, else its newest, else its own.
pub(crate) fn shown(sold: &Sold) -> Shown {
    let all = newest_first(&sold.versions);
    if let Some(one) = all.iter().find(|one| one.live).or(all.first())
    {
        return one.shown.clone();
    }
    match sold.shown.title.is_empty() {
        false => sold.shown.clone(),
        true => Shown {
            title: sold.listing.title.clone(),
            summary: sold.listing.summary.clone(),
            description: sold.listing.description.clone(),
            price_cents: sold.listing.price_cents,
            tags: sold.listing.tags.clone(),
            cover_url: sold.listing.cover_url.clone(),
        },
    }
}

/// Where `sold` stands as a whole, for its row: being checked while
/// its newest version is, else as its newest live version, else as
/// its newest.
pub(crate) fn standing(sold: &Sold) -> Stage {
    let all = newest_first(&sold.versions);
    let newest = all.first().map_or(Stage::Draft, |one| one.stage);
    if newest == Stage::Checking {
        return newest;
    }
    all.iter()
        .find(|one| one.live)
        .map_or(newest, |one| one.stage)
}

/// `bytes` in a few words: `53 KB`.
pub(crate) fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// How a file of a version differs from the version before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Change {
    Added,
    Changed,
    Removed,
    Same,
}

impl Change {
    pub fn words(self) -> &'static str {
        match self {
            Change::Added => "added",
            Change::Changed => "changed",
            Change::Removed => "removed",
            Change::Same => "same",
        }
    }
}

/// A file of a version, as the server reads it from the package.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    pub path: String,
    #[serde(default)]
    pub size: u64,
    pub change: Change,
    /// Its words, for a text file.
    #[serde(default)]
    pub text: Option<String>,
    /// Its words in the version before.
    #[serde(default)]
    pub previous_text: Option<String>,
}

/// A tag in use, and how many listings have it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct TagCount {
    pub tag: String,
    #[serde(default)]
    pub count: u32,
}

/// Stripe's page to pay a version's verification on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Fee {
    pub checkout_url: String,
    #[serde(default)]
    pub payment_id: String,
    #[serde(default)]
    pub amount_cents: u32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn release(version: &str, stage: Stage, live: bool) -> Release {
        Release {
            version: version.into(),
            stage,
            live,
            ..Release::default()
        }
    }

    #[test]
    fn versions_are_ordered_by_their_numbers_not_their_letters() {
        let all = [
            release("0.0.9", Stage::Verified, true),
            release("0.0.10", Stage::Draft, false),
            release("0.0.2", Stage::Rejected, false),
        ];
        let numbers = newest_first(&all)
            .into_iter()
            .map(|one| one.version)
            .collect::<Vec<_>>();
        assert_eq!(numbers, ["0.0.10", "0.0.9", "0.0.2"]);
        assert_eq!(
            before(&all, "0.0.10").map(|one| one.version.as_str()),
            Some("0.0.9")
        );
        assert!(before(&all, "0.0.2").is_none());
    }

    #[test]
    fn a_listing_stands_as_its_newest_live_version_but_checking() {
        let mut sold = Sold {
            listing: crate::bazaar::market::lot::Lot::default(),
            shown: Shown::default(),
            versions: vec![
                release("0.0.1", Stage::Verified, true),
                release("0.0.2", Stage::Rejected, false),
            ],
            check: None,
        };
        assert_eq!(standing(&sold), Stage::Verified);
        sold.versions
            .insert(0, release("0.0.3", Stage::Checking, false));
        assert_eq!(standing(&sold), Stage::Checking);
    }

    #[test]
    fn the_files_of_a_version_say_how_each_changed() {
        let files = json!({"version": "0.0.2", "against": "0.0.1",
        "files": [
            {"path": "a.md", "size": 3, "executable": false,
                "change": "changed", "text": "b",
                "previousText": "a"},
            {"path": "b.md", "size": 1, "executable": true,
                "change": "removed"},
        ]});
        let files = crate::bazaar::market::client::files_of(
            files.to_string().as_bytes(),
        )
        .expect("the server's files");
        assert_eq!(files[0].change, Change::Changed);
        assert_eq!(files[0].previous_text.as_deref(), Some("a"));
        assert_eq!(files[1].change.words(), "removed");
        assert!(files[1].text.is_none());
    }
}
