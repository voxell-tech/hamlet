//! The repositories' side of an agent adopted into another profile
//! (H47).

use anyhow::{Context, Result};
use hamlet_git::{Author, MAIN, Repository};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId, ProfileId};

use super::folder::Folder;
use super::merges::{Clash, Since, learned};
use super::run::{check_out, commit, commit_to};
use super::{branch, worktree};
use crate::realm::layout::Layout;
use crate::society::hall::{self, Arrival};
use crate::society::{addresses, hamlet_agents};

/// Starts the branch of `agent`, adopted from the profile `from`, in
/// its profile's repository: its profile's `main` with what it
/// learned on top, its own side winning where both changed a file.
/// Then checks out its worktree, and takes its branch out of a
/// profile of the Hall it left. Safe to run again.
pub(super) fn graft(
    db: &mut Db,
    layout: &Layout,
    agent: AgentId,
    from: ProfileId,
    at: i64,
) -> Result<()> {
    let found = worktree(db, layout, agent)?;
    let repo = Repository::open(&layout.repository(found.profile))?;
    let branch = branch(agent);
    let left = hall::get(db, from)?;
    let old = Repository::open(&layout.repository(from)).ok();
    if repo.tip(&branch)?.is_none() {
        let main =
            repo.tip(MAIN)?.context("the profile has no main")?;
        let (changes, clashes) = match &old {
            Some(old) => {
                commit_to(layout, from, agent, &found.path, at)?;
                // A blank agent's dreams took what it learned into
                // its own profile's `main`, so all its branch holds
                // counts.
                let since = if left.arrival == Arrival::Apart {
                    Since::Start
                } else {
                    Since::Main
                };
                learned(
                    &repo,
                    main,
                    old,
                    &branch,
                    since,
                    Clash::Wins,
                )?
            }
            None => (Vec::new(), Vec::new()),
        };
        let mut message = format!(
            "Brought in what it learned of {}",
            addresses::profile_name_of(db, from)?
        );
        if !clashes.is_empty() {
            message.push_str(&format!(
                "; kept its own {}",
                clashes.join(", ")
            ));
        }
        let name = Actor::Realm.to_string();
        repo.start_on(
            &branch,
            main,
            &changes,
            &message,
            Author { name: &name, at },
        )?;
        if hamlet_agents::find(db, agent)?.is_some() {
            hamlet_agents::took_in(db, agent, &main.to_string())?;
        }
    } else {
        // A run before started it; what the worktree holds since goes
        // onto it.
        commit(db, layout, agent, at)?;
    }
    let tip = repo.tip(&branch)?.context("the branch is gone")?;
    if found.living {
        check_out(&repo, tip, &Folder::make(&found.path)?)?;
    }
    // A blank agent's archived profile keeps it, to come back with.
    if let Some(old) = old
        && left.arrival != Arrival::Apart
    {
        old.delete_branch(&branch)?;
    }
    Ok(())
}
