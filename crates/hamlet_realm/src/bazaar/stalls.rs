//! The stalls of the bazaar, who holds each, and the trade the realm
//! cheers.

use bevy::prelude::*;

/// The chief bought something at the bazaar.
#[derive(Event, Clone, Copy, Debug)]
pub struct Traded;

/// A stall of the bazaar.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Stall {
    /// The models agents run, from OpenRouter and your own
    /// endpoints.
    #[default]
    Models,
    /// Agents other users made, ready to join a hamlet.
    Agents,
    /// Tools that agents can use, and that add features to Hamlet.
    Tools,
    /// Skills from skills.sh, for the library.
    Skills,
    /// Whole hamlets, with a lead, agents and memory, ready to use.
    Hamlets,
    /// The official outfits for agents and hamlets to wear: skins,
    /// emotes and meshes.
    Outfits,
}

/// The stallholder of a stall, as the chief meets them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Holder {
    pub name: &'static str,
    /// What they are, after their name.
    pub title: &'static str,
    /// What they say to a chief who comes to the stall, one at a
    /// time.
    pub greetings: [&'static str; 3],
}

impl Stall {
    pub const ALL: [Stall; 6] = [
        Stall::Models,
        Stall::Agents,
        Stall::Tools,
        Stall::Skills,
        Stall::Hamlets,
        Stall::Outfits,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stall::Models => "Models",
            Stall::Agents => "Agents",
            Stall::Tools => "Tools",
            Stall::Skills => "Skills",
            Stall::Hamlets => "Hamlets",
            Stall::Outfits => "Outfits",
        }
    }

    /// The stall of [`Stall::name`] `name`.
    pub fn named(name: &str) -> Option<Stall> {
        Stall::ALL.into_iter().find(|stall| stall.name() == name)
    }

    /// What it sells, in a few words.
    pub fn sells(self) -> &'static str {
        match self {
            Stall::Models => {
                "Language models for your agents, from OpenRouter \
                 and your own endpoints."
            }
            Stall::Agents => {
                "Ready-made agents built by other users."
            }
            Stall::Tools => {
                "Tools your agents can use, and that add features to \
                 Hamlet."
            }
            Stall::Skills => {
                "Skills from skills.sh to add to your library."
            }
            Stall::Hamlets => {
                "Complete hamlets with a lead, agents and memory, \
                 ready to use."
            }
            Stall::Outfits => {
                "Skins, emotes and meshes for your agents and \
                 hamlets, from the Hamlet team."
            }
        }
    }

    pub fn stallholder(self) -> Holder {
        match self {
            Stall::Models => Holder {
                name: "Brannoc",
                title: "sells models",
                greetings: [
                    "Minds, fresh from OpenRouter! Quick ones, deep \
                     ones, cheap ones. Every one of them can hold a \
                     tool.",
                    "Tell me what your agent must do, chief, and \
                     I'll tell you which mind to give it.",
                    "Mind the price per million tokens. A clever \
                     mind that bankrupts the hamlet is no bargain.",
                ],
            },
            Stall::Agents => Holder {
                name: "Wren Halloway",
                title: "sells agents",
                greetings: [
                    "Every agent here was made by a chief's own \
                     hand: a purpose, a character and the skills to \
                     match.",
                    "Take one and it moves into your hamlet the \
                     same day, house and all.",
                    "The makers are paid for every one taken. Good \
                     work should feed its maker.",
                ],
            },
            Stall::Tools => Holder {
                name: "Tobias Cogsworth",
                title: "sells tools",
                greetings: [
                    "Gears, gadgets and gizmos! Each one gives your \
                     agents a new trick.",
                    "A canvas to draw on, a ledger that counts \
                     itself: bolt one on and every agent can use it.",
                    "Careful with that one. It's still ticking.",
                ],
            },
            Stall::Skills => Holder {
                name: "Sister Marjoram",
                title: "sells skills",
                greetings: [
                    "Scrolls from skills.sh, every one. Take one to \
                     the library and all your agents may learn it.",
                    "A skill is a habit written down. Choose the \
                     ones your agents will use.",
                    "The most read are on top. The librarian will \
                     thank you for them.",
                ],
            },
            Stall::Hamlets => Holder {
                name: "Lady Ashgrove",
                title: "sells hamlets",
                greetings: [
                    "Why found a hamlet when you can take one \
                     standing? Lead, agents, memory and all.",
                    "Each comes as it was kept: its houses, its \
                     roads and every word its agents wrote.",
                    "Sign here, and it rises on your land before \
                     the ink is dry.",
                ],
            },
            Stall::Outfits => Holder {
                name: "Madame Perpetua",
                title: "sells outfits",
                greetings: [
                    "Skins, emotes and whole new frames, chief! \
                     Every one cut by the Hamlet team.",
                    "Turn it on the turntable before you buy. An \
                     outfit should please from every side.",
                    "Bought once, worn by whichever agent or hamlet \
                     you like. Change it on their page.",
                ],
            },
        }
    }
}
