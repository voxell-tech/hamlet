//! The addresses chiefs and agents name the Hand, leads, agents,
//! workers and profiles by: `hand`, `lead`, `lead@<hamlet>`,
//! `agent#<id>`, `worker#<id>` and `profile#<id>`. A hamlet's agent
//! is also named by what is shown of it, `<hamlet>.<agent>`
//! ([`named`]), which the server reads where it is told an agent.

use std::fmt;
use std::str::FromStr;

use crate::client::{AgentId, ProfileId};
use crate::{HAND, LEAD};

/// The most bytes of a hamlet's id in a lead's address.
const LONGEST_HAMLET: usize = 64;

/// An agent's or a profile's address.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Address {
    Hand,
    /// A hamlet's lead, by the hamlet's id, or the speaker's own.
    Lead {
        hamlet: Option<String>,
    },
    Agent(AgentId),
    Worker(AgentId),
    Profile(ProfileId),
}

/// Text that is no address.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an address")]
pub struct NotAnAddress(pub String);

impl FromStr for Address {
    type Err = NotAnAddress;

    fn from_str(text: &str) -> Result<Self, NotAnAddress> {
        let bad = || NotAnAddress(text.into());
        if text == HAND {
            return Ok(Self::Hand);
        }
        if text == LEAD {
            return Ok(Self::Lead { hamlet: None });
        }
        if let Some(hamlet) = text.strip_prefix("lead@") {
            let plain = (1..=LONGEST_HAMLET).contains(&hamlet.len())
                && hamlet
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-');
            return match plain {
                true => Ok(Self::Lead {
                    hamlet: Some(hamlet.into()),
                }),
                false => Err(bad()),
            };
        }
        let (kind, id) = text.split_once('#').ok_or_else(bad)?;
        // `u64` alone would take a leading `+`.
        if !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let id = id.parse::<u64>().map_err(|_| bad())?;
        match kind {
            "agent" => Ok(Self::Agent(AgentId(id))),
            "worker" => Ok(Self::Worker(AgentId(id))),
            "profile" => Ok(Self::Profile(ProfileId(id))),
            _ => Err(bad()),
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hand => f.write_str(HAND),
            Self::Lead { hamlet: None } => f.write_str(LEAD),
            Self::Lead {
                hamlet: Some(hamlet),
            } => write!(f, "{LEAD}@{hamlet}"),
            Self::Agent(id) => write!(f, "agent#{}", id.0),
            Self::Worker(id) => write!(f, "worker#{}", id.0),
            Self::Profile(id) => write!(f, "profile#{}", id.0),
        }
    }
}

/// `text` without the ` (<name>)` an address is shown and copied
/// with, as in `agent#2 (Mira)`, and without the `@` a line mentions
/// it after.
pub fn bare(text: &str) -> &str {
    let text = text.trim();
    let text = text.strip_prefix('@').unwrap_or(text);
    match text.split_once(" (") {
        Some((address, _)) if text.ends_with(')') => {
            address.trim_end()
        }
        _ => text,
    }
}

/// Whether `text` is an address.
pub fn is_address(text: &str) -> bool {
    text.parse::<Address>().is_ok()
}

/// Whether `text` can name someone as a mention: an address or the
/// visible `<hamlet>.<agent>` form.
pub fn is_mention(text: &str) -> bool {
    is_address(text) || !named_parts(text).is_empty()
}

/// The typed form of a hamlet's agent from the names shown for them:
/// the hamlet's name, a dot and the agent's name, as in `Docs.Mira`.
/// It is read case-insensitively ([`same_name`]), and names may hold
/// dots and spaces, so a reader tries every dot ([`named_parts`]).
pub fn named(hamlet: &str, agent: &str) -> String {
    format!("{hamlet}.{agent}")
}

/// Every way `text` splits at a dot into a hamlet's name and an
/// agent's name, neither empty, in order. None for text that is an
/// address of its own kind (`agent#2`, `lead@docs`, `hand`, `lead`,
/// `worker#7`, `profile#4`), so a name never takes the place of one.
pub fn named_parts(text: &str) -> Vec<(&str, &str)> {
    let text = bare(text);
    let kinds = ["agent#", "worker#", "profile#", "lead@"];
    if text == HAND
        || text == LEAD
        || kinds.iter().any(|kind| text.starts_with(kind))
    {
        return Vec::new();
    }
    text.match_indices('.')
        .map(|(at, _)| (text[..at].trim(), text[at + 1..].trim()))
        .filter(|(hamlet, agent)| {
            !hamlet.is_empty() && !agent.is_empty()
        })
        .collect()
}

/// Whether two shown names are the same, as typing reads them: with
/// no regard to case.
pub fn same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_reads_back_as_it_was_written() {
        for text in [
            "hand",
            "lead",
            "lead@0f8fad5b-d9cb-469f-a165-70867728950e",
            "agent#2",
            "worker#7",
            "profile#4",
        ] {
            assert_eq!(
                text.parse::<Address>().unwrap().to_string(),
                text
            );
        }
        for text in
            ["agent#", "agent#+2", "agent#2a", "lead@", "pip#2"]
        {
            assert!(text.parse::<Address>().is_err(), "{text}");
        }
    }

    #[test]
    fn a_name_form_splits_at_each_dot_and_never_takes_an_address() {
        assert_eq!(named("Docs", "Mira"), "Docs.Mira");
        assert_eq!(named_parts("Docs.Mira"), [("Docs", "Mira")]);
        // Names may hold dots; every split is offered.
        assert_eq!(
            named_parts("v1.2 site.Mira"),
            [("v1", "2 site.Mira"), ("v1.2 site", "Mira")]
        );
        // Shown with its words, as copied.
        assert_eq!(
            named_parts("Docs.Mira (Mira)"),
            [("Docs", "Mira")]
        );
        for text in [
            "hand",
            "lead",
            "lead@docs.mira",
            "agent#2",
            "worker#7.x",
            "profile#4",
            "Docs",
            ".Mira",
            "Docs.",
        ] {
            assert!(named_parts(text).is_empty(), "{text}");
        }
        assert!(same_name("DOCS", " docs"));
        assert!(!same_name("docs", "doc"));
    }

    #[test]
    fn a_mention_accepts_addresses_and_named_aliases() {
        assert!(is_mention("agent#2"));
        assert!(is_mention("hand"));
        assert!(is_mention("Fynix.Fynix Lead"));
        assert!(!is_mention(""));
        assert!(!is_mention(".Mira"));
    }
}
