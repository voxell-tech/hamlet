//! The samples of the Agents and Tools stalls drawn, where the
//! bazaar's server cannot be reached: a listing's row, the kinds it
//! is narrowed to, and its page with its maker, what it does and what
//! chiefs say of it. They are made up, so its page says so and
//! nothing is had.

use bevy_fynix::ViewExt;
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::label;
use hamlet_ui::styles::note;
use hamlet_ui::{AnyView, markdown};

use super::parts::{
    Line, deal, fact, page_head, rows, section, sections, told, top,
};
use super::shelf::{Shown, kinds};
use super::trade::{samples_foot, samples_notice};
use super::words::{count, grouped};
use crate::bazaar::listings::SELLERS_SHARE;
use crate::bazaar::samples::agents::{Candidate, Craft};
use crate::bazaar::samples::tools::{Addition, Contraption, Kind};
use crate::bazaar::samples::{Price, Seller, Standing};

impl Shown for Candidate {
    const BACK: &'static str = "Agents";
    const ABOUT: &'static str =
        "Agents other chiefs made, to join a hamlet.";
    const NOUN: &'static str = "agents";
    const FIND: &'static str =
        "Search by an agent's name or what it does.";

    fn notice() -> AnyView {
        samples_notice()
    }

    fn foot() -> AnyView {
        samples_foot()
    }

    fn controls() -> Vec<AnyView> {
        vec![kinds::<Candidate, _>(
            "All kinds",
            &Craft::ALL,
            Craft::name,
        )]
    }

    fn title(&self) -> String {
        self.name.to_string()
    }

    fn row(&self) -> Line {
        Line {
            name: self.name.to_string(),
            price: self.price.words(),
            purpose: self.purpose.to_string(),
            meta: format!(
                "{}, by {}",
                rating(self.standing),
                self.maker.name
            ),
            mark: None,
        }
    }

    fn page(&self) -> AnyView {
        let head = page_head(
            self.name,
            note(self.purpose).boxed(),
            format!(
                "{}, by {}",
                rating(self.standing),
                seller_words(&self.maker)
            ),
            None,
        );
        let mut parts = vec![
            top(vec![
                head,
                later(
                    self.price,
                    &self.maker,
                    "A sample: nobody moves in, and nothing is \
                     paid. Agents to join a hamlet come from the \
                     bazaar's server.",
                ),
            ]),
            section(
                "How it works",
                markdown::fixed(self.character, Tone::Body).boxed(),
            ),
            section(
                "Details",
                rows(vec![
                    fact("Kind", self.craft.name()),
                    fact("Skills", self.skills.join(", ")),
                    fact("Tags", self.tags.join(", ")),
                    fact(
                        "Used by",
                        grouped(self.standing.owners.into()),
                    ),
                    fact("Updated", self.updated),
                ]),
            ),
        ];
        if !self.reviews.is_empty() {
            let said = self.reviews.iter().map(|review| {
                told(
                    label(format!("\"{}\"", review.words))
                        .size(13.0)
                        .boxed(),
                    format!(
                        "{} of 5, from {}",
                        review.stars, review.by
                    ),
                )
            });
            parts.push(section(
                "What owners say",
                rows(said.collect()),
            ));
        }
        sections(parts)
    }
}

impl Shown for Contraption {
    const BACK: &'static str = "Tools";
    const ABOUT: &'static str = "What others made to add to Hamlet.";
    const NOUN: &'static str = "tools";
    const FIND: &'static str =
        "Search by a tool's name or what it adds.";

    fn notice() -> AnyView {
        samples_notice()
    }

    fn foot() -> AnyView {
        samples_foot()
    }

    fn controls() -> Vec<AnyView> {
        vec![kinds::<Contraption, _>(
            "All kinds",
            &Kind::ALL,
            Kind::name,
        )]
    }

    fn title(&self) -> String {
        self.name.to_string()
    }

    fn row(&self) -> Line {
        Line {
            name: self.name.to_string(),
            price: self.price.words(),
            purpose: self.summary.to_string(),
            meta: format!(
                "{}, {} installs",
                rating(self.standing),
                count(self.standing.owners.into())
            ),
            mark: None,
        }
    }

    fn page(&self) -> AnyView {
        let head = page_head(
            self.name,
            note(self.summary).boxed(),
            format!(
                "{}, {} installs, by {}",
                rating(self.standing),
                count(self.standing.owners.into()),
                seller_words(&self.publisher)
            ),
            None,
        );
        let mut parts = vec![
            top(vec![
                head,
                later(
                    self.price,
                    &self.publisher,
                    "A sample: nothing is installed or paid. Tools \
                     for your agents come from the bazaar's server.",
                ),
            ]),
            section(
                "About",
                markdown::fixed(self.description, Tone::Body).boxed(),
            ),
            section(
                "What it adds",
                rows(self.adds.iter().map(addition).collect()),
            ),
        ];
        if !self.asks.is_empty() {
            let asks = self.asks.iter().map(|asks| {
                let tone = if asks.grave() {
                    Tone::Critical
                } else {
                    Tone::Body
                };
                label(asks.words()).size(13.0).tone(tone).boxed()
            });
            parts.push(section(
                "What it may do",
                rows(asks.collect()),
            ));
        }
        let (version, words) = self.latest;
        parts.push(section(
            "Details",
            rows(vec![
                fact("Kind", self.kind.name()),
                told(fact("Version", version), words),
                fact("Updated", self.updated),
            ]),
        ));
        sections(parts)
    }
}

impl Price {
    /// The price in a few words.
    pub(crate) fn words(self) -> String {
        match self {
            Price::Free => "Free".into(),
            Price::Once(dollars) => format!("${dollars:.2} once"),
            Price::Monthly(dollars) => {
                format!("${dollars:.2} monthly")
            }
        }
    }
}

/// Stars out of five and the reviews they come from.
pub(crate) fn rating(standing: Standing) -> String {
    format!(
        "{:.1} from {} reviews",
        standing.stars,
        count(standing.reviews.into())
    )
}

pub(crate) fn seller_words(seller: &Seller) -> String {
    match seller.verified {
        true => format!("{}, verified seller", seller.name),
        false => format!("{}, not verified", seller.name),
    }
}

/// The share of each sale `seller` receives.
pub(crate) fn share(seller: &Seller) -> String {
    format!("{} receives {SELLERS_SHARE}% of each sale.", seller.name)
}

/// The price of a listing that cannot be had yet, who is
/// paid, and what having it is for now, `later`.
fn later(
    price: Price,
    seller: &Seller,
    later: &'static str,
) -> AnyView {
    let mut notes = vec![note(later).boxed()];
    if price != Price::Free {
        notes.push(note(share(seller)).boxed());
    }
    deal(Some(price.words()), Vec::new(), notes)
}

/// One thing a tool adds: its name, the part of Hamlet it is, and
/// what it does.
fn addition(addition: &Addition) -> AnyView {
    told(fact(addition.name, addition.part.name()), addition.words)
}
