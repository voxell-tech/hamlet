//! The newest generation of each model family, which lists show
//! before the rest.

use std::collections::{HashMap, HashSet};

use bevy::ecs::world::World;
use hamlet_client::realm::Settings;

use super::{model_title, provider_of};

/// The version in a model's title, as `[5, 5]` in `Opus 5.5`; a date
/// in it, as in `gpt-5-2025-08-07`, is no version.
pub(crate) fn version(title: &str) -> Option<Vec<u32>> {
    words(title).into_iter().rev().find_map(number)
}

/// The words of a title, without the dates a model's id carries:
/// `20250807`, or `2025` followed by its month and day.
fn words(title: &str) -> Vec<&str> {
    let all = title
        .split(|c: char| c.is_whitespace() || c == '-')
        .collect::<Vec<_>>();
    let digits = |word: &str, most: usize| {
        !word.is_empty()
            && word.len() <= most
            && word.chars().all(|c| c.is_ascii_digit())
    };
    let mut kept = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let word = all[at];
        if word.len() == 8 && digits(word, 8) {
            at += 1;
        } else if word.len() == 4
            && digits(word, 4)
            && all.get(at + 1).is_some_and(|w| digits(w, 2))
            && all.get(at + 2).is_some_and(|w| digits(w, 2))
        {
            at += 3;
        } else {
            kept.push(word);
            at += 1;
        }
    }
    kept
}

fn number(word: &str) -> Option<Vec<u32>> {
    word.split('.')
        .map(|part| part.parse::<u32>().ok().filter(|n| *n < 1000))
        .collect::<Option<Vec<_>>>()
}

/// The models of `entries`, as `(name, title)`, that are the newest
/// of their family, have no version, or are in `keep`. A family is
/// the provider and the title without its version numbers.
fn generations<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
    keep: &[String],
) -> HashSet<String> {
    let found = entries
        .into_iter()
        .map(|(name, title)| {
            let family = words(title)
                .into_iter()
                .filter(|word| number(word).is_none())
                .collect::<Vec<_>>()
                .join(" ");
            (name, (provider_of(name), family), version(title))
        })
        .collect::<Vec<_>>();
    let mut latest = HashMap::<_, Option<&Vec<u32>>>::new();
    for (_, family, version) in &found {
        let best = latest.entry(family).or_default();
        *best = (*best).max(version.as_ref());
    }
    found
        .iter()
        .filter(|(name, family, version)| {
            version.is_none()
                || latest[family] == version.as_ref()
                || keep.iter().any(|kept| kept == name)
        })
        .map(|(name, ..)| (*name).to_string())
        .collect()
}

/// The models the realm runs by default, which no list hides.
pub(crate) fn in_use(world: &World) -> Vec<String> {
    world
        .get_resource::<Settings>()
        .map(|settings| {
            let settings = &settings.0;
            vec![
                settings.model.clone(),
                settings.agent_model.clone(),
                settings.worker_model.clone(),
            ]
        })
        .unwrap_or_default()
}

/// The newest generation of each family among the models `names`,
/// with the models the realm runs and those in `keep`.
pub(crate) fn newest(
    world: &World,
    names: &[String],
    keep: &[String],
) -> HashSet<String> {
    let titles = names
        .iter()
        .map(|name| model_title(world, name))
        .collect::<Vec<_>>();
    let keep = [in_use(world), keep.to_vec()].concat();
    generations(
        names
            .iter()
            .map(String::as_str)
            .zip(titles.iter().map(String::as_str)),
        &keep,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_of_a_family_stays_with_the_ones_kept() {
        let shown = generations(
            [
                ("a::opus-5", "Claude Opus 5.5"),
                ("a::opus-4", "Claude Opus 4.6"),
                ("a::old", "Claude Opus 3"),
                ("a::sonnet-4", "Claude Sonnet 4.6"),
                ("a::sonnet-3", "Claude Sonnet 3.7"),
                ("b::opus-1", "Claude Opus 1"),
                ("a::plain", "Plain"),
                ("c::gpt-4.1", "gpt-4.1-2025-04-14"),
                ("c::gpt-5", "gpt-5-2025-08-07"),
            ],
            &["a::sonnet-3".to_string()],
        );
        let mut shown = shown.into_iter().collect::<Vec<_>>();
        shown.sort();
        assert_eq!(
            shown,
            [
                "a::opus-5",
                "a::plain",
                "a::sonnet-3",
                "a::sonnet-4",
                "b::opus-1",
                "c::gpt-5"
            ]
        );
    }
}
