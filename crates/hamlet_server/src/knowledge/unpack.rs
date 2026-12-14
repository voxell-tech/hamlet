//! Running the jobs that bring what a package bought at the Agent
//! Bazaar holds into the realm, each safe to run again.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use hamlet_git::{Author, Change, MAIN, Repository};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId, ChiefId};

use super::folder::{Folder, remove_folder};
use super::run::{commit, take_in};
use super::{CHARACTER, worktree};
use crate::conversations::inputs::is_agent_busy;
use crate::market::package::{File, Tool};
use crate::realm::layout::Layout;

/// The root file of memory an agent's notes are kept in.
const NOTES: &str = "memory/notes.md";

/// Writes `character` into the `main` of the agent's own profile when
/// it differs, then `notes` when the agent has none, and `skills`,
/// which replace the skills of their folders, into its worktree, and
/// commits them. An idle agent takes the new `main` in.
pub(super) fn unpack(
    db: &mut Db,
    layout: &Layout,
    agent: AgentId,
    chief: ChiefId,
    character: Option<&str>,
    notes: Option<&str>,
    skills: &[File],
    at: i64,
) -> Result<()> {
    let found = worktree(db, layout, agent)?;
    let folder = Folder::open(&found.path)
        .context("its worktree is not made yet")?;
    let moved = match character {
        Some(character) => {
            let repo =
                Repository::open(&layout.repository(found.profile))?;
            bring_character(&repo, character, chief, at)?
        }
        None => false,
    };
    if let Some(notes) = notes {
        let own = folder.read(NOTES).is_ok_and(|text| {
            !String::from_utf8_lossy(&text).trim().is_empty()
        });
        if !own {
            folder.write(NOTES, notes.as_bytes(), false)?;
        }
    }
    let replaced = skills
        .iter()
        .filter_map(|file| {
            file.path
                .strip_prefix("skills/")
                .and_then(|rest| rest.split('/').next())
        })
        .collect::<BTreeSet<_>>();
    for name in replaced {
        for entry in folder.list_under(&format!("skills/{name}"))? {
            folder.remove(&entry.path)?;
        }
    }
    for file in skills {
        folder.write(&file.path, &file.data, file.executable)?;
    }
    commit(db, layout, agent, at)?;
    if moved && !is_agent_busy(db, agent)? {
        take_in(db, layout, agent, at)?;
    }
    Ok(())
}

/// Commits `character` to `main` unless it is the character already,
/// returning whether `main` moved.
fn bring_character(
    repo: &Repository,
    character: &str,
    chief: ChiefId,
    at: i64,
) -> Result<bool> {
    let current = match repo.tip(MAIN)? {
        Some(tip) => repo.read(tip, CHARACTER)?,
        None => None,
    };
    if current.as_deref() == Some(character.as_bytes()) {
        return Ok(false);
    }
    let by = Actor::Chief(chief).to_string();
    repo.commit(
        MAIN,
        &[Change::Write {
            path: CHARACTER.into(),
            bytes: character.as_bytes().to_vec(),
        }],
        "Brought up from the Agent Bazaar",
        Author { name: &by, at },
    )?;
    Ok(true)
}

/// Puts each of `tools` in the folder of the tools added by hand,
/// replacing the one of its name. Each is written apart first, so a
/// tool half written is never loaded.
pub(super) fn install_tools(
    layout: &Layout,
    tools: &[Tool],
) -> Result<()> {
    let incoming = layout.root().join(".incoming-tools");
    std::fs::create_dir_all(layout.tools()).with_context(|| {
        format!("making {}", layout.tools().display())
    })?;
    for tool in tools {
        let staged = incoming.join(&tool.name);
        remove_folder(&staged)?;
        let folder = Folder::make(&staged)?;
        for file in &tool.files {
            folder.write(&file.path, &file.data, file.executable)?;
        }
        drop(folder);
        let place = layout.tools().join(&tool.name);
        remove_folder(&place)?;
        std::fs::rename(&staged, &place)
            .with_context(|| format!("making {}", place.display()))?;
    }
    Ok(())
}
