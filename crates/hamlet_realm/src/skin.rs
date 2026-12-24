//! Skins: what the world wears for a while, one file each under
//! `assets/skins/`. A skin paints over the palette, may give every
//! robot a hat and may turn on effects. It is picked as the world is
//! made, since colours and hats are built into its meshes.

use bevy::prelude::*;
use bevy::reflect::structs::Struct;
use hamlet_core::assets::{File, SKINS};
use serde::{Deserialize, Serialize};

use crate::decor::Decoration;
use crate::palette::Palette;

/// One `assets/skins/` file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skin {
    pub name: String,
    /// The first and last day it is worn on its own, as `MM-DD`. One
    /// without them is worn only by choice.
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub hat: Option<SkinHat>,
    #[serde(default)]
    pub effects: Vec<SkinEffect>,
    #[serde(default)]
    pub decorations: Vec<Decoration>,
    /// The keys of `palette.toml` it replaces.
    #[serde(default)]
    pub palette: toml::Table,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinHat {
    Santa,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinEffect {
    /// Snow falls, and every conifer carries it.
    Snow,
}

impl Skin {
    fn read(file: &File) -> Self {
        toml::from_str(file.text())
            .unwrap_or_else(|e| panic!("assets/{}: {e}", file.name))
    }

    /// Every skin there is.
    pub fn all() -> Vec<Self> {
        SKINS.iter().map(Self::read).collect()
    }

    /// Whether its days hold `day`, a `MM-DD`.
    fn holds(&self, day: &str) -> bool {
        let (Some(from), Some(to)) = (&self.from, &self.to) else {
            return false;
        };
        let (from, to) = (from.as_str(), to.as_str());
        if from <= to {
            (from..=to).contains(&day)
        } else {
            day >= from || day <= to
        }
    }

    /// The palette file's colours with the skin's over them.
    pub fn paint(&self) -> Result<Palette, toml::de::Error> {
        let file = hamlet_core::assets::PALETTE.text();
        let mut table: toml::Table = toml::from_str(file)?;
        table.extend(self.palette.clone());
        table.try_into()
    }

    /// `palette` with the colours the skin replaces.
    fn paint_over(
        &self,
        mut palette: Palette,
    ) -> Result<Palette, toml::de::Error> {
        let painted = self.paint()?;
        for key in self.palette.keys() {
            if let (Some(to), Some(from)) =
                (palette.field_mut(key), painted.field(key))
            {
                to.apply(from);
            }
        }
        Ok(palette)
    }
}

/// The chief's choice of skin: `Auto` or a skin's name.
#[derive(
    Resource, Clone, PartialEq, Debug, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct SkinChoice(pub String);

impl SkinChoice {
    /// The skin whose days hold today, else the everyday one.
    pub const AUTO: &str = "Auto";
    /// The name in `skins/classic.toml`.
    pub const CLASSIC: &str = "Classic";

    /// The skin worn on `day`, a `MM-DD`, if any. A name no skin
    /// has any more counts as `Auto`.
    pub fn skin(&self, day: &str) -> Option<Skin> {
        let all = Skin::all();
        let named = |name: &str| all.iter().find(|s| s.name == name);
        named(&self.0)
            .or_else(|| all.iter().find(|skin| skin.holds(day)))
            .or_else(|| named(Self::CLASSIC))
            .cloned()
    }

    /// Every choice, in the order offered.
    pub fn offered() -> Vec<String> {
        std::iter::once(Self::AUTO.to_owned())
            .chain(Skin::all().into_iter().map(|skin| skin.name))
            .collect()
    }
}

impl Default for SkinChoice {
    fn default() -> Self {
        Self(Self::AUTO.into())
    }
}

/// The skin this run's world was made in.
#[derive(Resource, Clone, Default)]
pub struct Worn(pub Option<Skin>);

impl Worn {
    pub fn hat(&self) -> Option<SkinHat> {
        self.0.as_ref().and_then(|skin| skin.hat)
    }

    pub fn decorations(&self) -> &[Decoration] {
        self.0.as_ref().map_or(&[], |skin| &skin.decorations)
    }

    pub fn has(&self, effect: SkinEffect) -> bool {
        self.0
            .as_ref()
            .is_some_and(|skin| skin.effects.contains(&effect))
    }

    /// `palette` as the worn skin paints it.
    pub fn paint(&self, palette: Palette) -> Palette {
        let Some(skin) = &self.0 else {
            return palette;
        };
        skin.paint_over(palette.clone()).unwrap_or_else(|e| {
            warn!("skin {}: {e}", skin.name);
            palette
        })
    }
}

/// Today's month and day where the window runs.
pub fn today() -> String {
    jiff::Zoned::now().strftime("%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use hamlet_core::assets::Tuning;

    use super::*;

    #[test]
    fn every_skin_paints_the_palette() {
        for skin in Skin::all() {
            skin.paint()
                .unwrap_or_else(|e| panic!("{}: {e}", skin.name));
        }
    }

    #[test]
    fn a_skin_is_worn_on_its_days_or_by_choice() {
        let auto = SkinChoice::default();
        let worn = |day| auto.skin(day).unwrap().name;
        assert_eq!(worn("12-23"), "Classic");
        assert_eq!(worn("12-24"), "Winter");
        assert_eq!(worn("12-31"), "Winter");
        assert_eq!(worn("01-01"), "Winter");
        assert_eq!(worn("01-31"), "Winter");
        assert_eq!(worn("02-01"), "Classic");
        let classic = SkinChoice(SkinChoice::CLASSIC.into());
        assert_eq!(classic.skin("12-25").unwrap().name, "Classic");
        let named = SkinChoice("Winter".into());
        assert!(named.skin("06-01").is_some());
        let gone = SkinChoice("Gone".into());
        assert_eq!(gone.skin("12-25").unwrap().name, "Winter");
        assert_eq!(gone.skin("06-01").unwrap().name, "Classic");
    }

    #[test]
    fn a_skin_keeps_the_colours_it_does_not_replace() {
        let winter = SkinChoice("Winter".into()).skin("06-01");
        let mut saved = Palette::designed();
        saved.glass_lit = Color::BLACK;
        saved.limestone = Vec3::ZERO;
        let worn = Worn(winter).paint(saved);
        assert_eq!(worn.glass_lit, Color::BLACK);
        assert_eq!(worn.limestone, Vec3::ZERO);
        let painted = Worn(SkinChoice("Winter".into()).skin("06-01"))
            .paint(Palette::designed());
        assert_ne!(painted, Palette::designed());
    }
}
