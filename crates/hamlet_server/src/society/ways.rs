//! How agents stand to each other in the tree: a parent and its
//! children, the Hand and the leads, and the leads among themselves
//! (H3). They are roads and marks, not leave to send: any agent may
//! message any other (H30).

use anyhow::Result;
use hamlet_store::Db;
use hamlet_store::ids::AgentId;

use super::agents::{self, AgentKind};
use super::{hamlet_agents, tree};

/// How two agents stand to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// A parent and its child, or the Hand and a lead.
    Tree,
    /// Two leads.
    Leads,
}

/// Every agent `id` stands next to in the tree, and how.
pub(crate) fn ways(
    db: &mut Db,
    id: AgentId,
) -> Result<Vec<(AgentId, Way)>> {
    let found = agents::get(db, id)?;
    if !found.is_living() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    match found.kind {
        AgentKind::Hand => {
            for lead in tree::children(db, None)? {
                out.push((lead, Way::Tree));
            }
        }
        AgentKind::Hamlet => {
            let agent = hamlet_agents::get(db, id)?;
            match agent.parent {
                Some(parent) => out.push((parent, Way::Tree)),
                None => out.push((super::hand::id(db)?, Way::Tree)),
            }
            for child in tree::children(db, Some(id))? {
                out.push((child, Way::Tree));
            }
            if agent.parent.is_none() {
                for lead in tree::children(db, None)? {
                    if lead != id {
                        out.push((lead, Way::Leads));
                    }
                }
            }
        }
        AgentKind::Worker => {}
    }
    Ok(out)
}
