//! An agent, a hamlet or tools of the realm, packed to be sold at
//! the bazaar's server: what the records say is gathered first, then
//! the files are read off the loop.

use std::path::PathBuf;

use anyhow::Result;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hamlet_git::{MAIN, Repository};
use hamlet_protocol::client::{
    PACKAGE_PART, PackagePart, Packing, ReadResult, RequestId,
    ServerMessage,
};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId, HamletId};
use sha2::{Digest, Sha256};

use super::package::{
    self, Agent, CHARACTER, Contents, File, Hamlet, MANIFEST,
    MOST_AGENTS, NOTES, Package, SKILLS, Tool, Tools,
};
use crate::knowledge::folder::Folder;
use crate::realm::change::{Done, checked, done, reject};
use crate::realm::layout::Layout;
use crate::society::agents::{self, AgentKind};
use crate::society::rejection::Rejection;
use crate::society::{
    addresses, authority, hall, hamlet_agents, hamlets,
};
use crate::tools::custom::Manifest;

/// The most bytes and files of an agent's skills packed.
const SKILL_BYTES: usize = 10 * 1024 * 1024;
const SKILL_FILES: usize = 4096;

/// The most characters the bazaar's server takes of a hamlet's title
/// and of a purpose.
const TITLE_LETTERS: usize = 32;
const PURPOSE_LETTERS: usize = 500;

/// Where an agent's notes are in its worktree.
const WORKTREE_NOTES: &str = "memory/notes.md";

/// What is packed, as the records say, before any file is read.
pub(crate) enum Plan {
    Agent {
        house: House,
        notes: bool,
    },
    Hamlet {
        hamlet: HamletPlan,
        notes: bool,
    },
    /// Each tool by its name and its folder.
    Tools(Vec<(String, PathBuf)>),
}

/// An agent to pack and where its files are.
pub(crate) struct House {
    name: String,
    purpose: String,
    model: Option<String>,
    repository: PathBuf,
    worktree: PathBuf,
}

/// A hamlet to pack: its lead and agents.
pub(crate) struct HamletPlan {
    name: String,
    title: String,
    kind: String,
    purpose: String,
    seed: u64,
    lead: House,
    agents: Vec<House>,
}

/// What `packing` comes to in the records, for `actor`.
pub(crate) fn plan(
    db: &mut Db,
    layout: &Layout,
    added: &[Manifest],
    actor: Actor,
    packing: &Packing,
) -> Done<Plan> {
    Ok(Ok(match packing {
        Packing::Agent { agent, notes } => {
            let id = AgentId(i64::try_from(agent.0)?);
            done!(authority::reaches(db, actor, id));
            if agents::get(db, id)?.kind != AgentKind::Hamlet {
                reject!(Rejection::NotHamletAgent {
                    name: addresses::name_of(db, id)?,
                });
            }
            let house = done!(house(db, layout, id, &mut Vec::new()));
            Plan::Agent {
                house,
                notes: *notes,
            }
        }
        Packing::Hamlet {
            hamlet,
            kind,
            notes,
        } => {
            let id = HamletId(hamlet.clone());
            let found = done!(hamlets::living(db, &id));
            if !authority::may_govern(db, actor, &id)? {
                reject!(Rejection::NotChief {
                    hamlet: id.to_string(),
                });
            }
            let mut taken = Vec::new();
            let lead =
                done!(house(db, layout, found.lead, &mut taken));
            let mut agents = Vec::new();
            for placed in hamlet_agents::living_in(db, &id)? {
                if placed.agent != found.lead {
                    agents.push(done!(house(
                        db,
                        layout,
                        placed.agent,
                        &mut taken
                    )));
                }
            }
            if agents.len() > MOST_AGENTS {
                reject!(Rejection::PackageUnfit {
                    why: format!(
                        "a hamlet has at most {MOST_AGENTS} agents \
                         besides its lead"
                    ),
                });
            }
            let title = found
                .name
                .chars()
                .take(TITLE_LETTERS)
                .collect::<String>();
            Plan::Hamlet {
                hamlet: HamletPlan {
                    name: package_name(&found.name, &mut Vec::new()),
                    purpose: lead.purpose.clone(),
                    title,
                    kind: kind.trim().to_owned(),
                    seed: seed(&id),
                    lead,
                    agents,
                },
                notes: *notes,
            }
        }
        Packing::Tools { tools } => {
            let mut found = Vec::new();
            for name in tools {
                checked!(package::check_name(name).map_err(
                    |unfit| {
                        Rejection::PackageUnfit { why: unfit.0 }
                    }
                ));
                let Some(tool) =
                    added.iter().find(|tool| tool.spec.name == *name)
                else {
                    reject!(Rejection::NoToolToPack {
                        name: name.clone()
                    });
                };
                found.push((name.clone(), tool.dir().to_path_buf()));
            }
            Plan::Tools(found)
        }
    }))
}

/// The living agent `agent` to pack, under a name of the bazaar's
/// that none of `taken` has.
fn house(
    db: &mut Db,
    layout: &Layout,
    agent: AgentId,
    taken: &mut Vec<String>,
) -> Done<House> {
    done!(hamlet_agents::require_living(db, agent));
    let placed = hamlet_agents::get(db, agent)?;
    let profile = hall::get(db, placed.profile)?;
    let hamlet = hamlets::get(db, &placed.hamlet)?;
    let label = placed.name.clone().unwrap_or(profile.name);
    let purpose = match placed.purpose.trim() {
        "" if hamlet.lead == agent => {
            format!("The lead of {}", hamlet.name)
        }
        "" => format!("An agent of {}", hamlet.name),
        purpose => {
            purpose.chars().take(PURPOSE_LETTERS).collect::<String>()
        }
    };
    Ok(Ok(House {
        name: package_name(&label, taken),
        purpose,
        model: placed.chosen_model().map(str::to_owned),
        repository: layout.repository(placed.profile),
        worktree: layout.worktree(&placed.hamlet, agent),
    }))
}

/// A name the bazaar's server takes made of `label`, other than those
/// of `taken`, which it joins.
fn package_name(label: &str, taken: &mut Vec<String>) -> String {
    let mut base = String::new();
    for letter in label.chars().flat_map(char::to_lowercase) {
        if letter.is_ascii_alphanumeric() {
            base.push(letter);
        } else if !base.ends_with('-') && !base.is_empty() {
            base.push('-');
        }
    }
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "agent" } else { base };
    let mut name = base.chars().take(32).collect::<String>();
    let mut count = 1;
    while taken.contains(&name) {
        count += 1;
        let suffix = format!("-{count}");
        let room = 32 - suffix.len();
        name = format!(
            "{}{suffix}",
            base.chars().take(room).collect::<String>()
        );
    }
    taken.push(name.clone());
    name
}

/// A seed for the looks of the island of a hamlet sold, which shows
/// at the bazaar.
fn seed(hamlet: &HamletId) -> u64 {
    let hash = Sha256::digest(hamlet.as_str().as_bytes());
    let bytes = <[u8; 8]>::try_from(&hash[..8]).unwrap_or_default();
    // Small enough to stay whole as a number in JavaScript.
    u64::from_le_bytes(bytes) >> 12
}

/// The messages that answer `id` with `bytes`, a package, in parts
/// in order.
pub(crate) fn parts(
    id: &RequestId,
    bytes: &[u8],
) -> Vec<ServerMessage> {
    let size = bytes.len() as u64;
    bytes
        .chunks(PACKAGE_PART)
        .scan(0_u64, |offset, chunk| {
            let part = PackagePart {
                data: STANDARD.encode(chunk),
                offset: *offset,
                size,
            };
            *offset += chunk.len() as u64;
            Some(ServerMessage::Read(ReadResult::Package {
                package: part,
                to: id.clone(),
            }))
        })
        .collect()
}

/// The package `plan` comes to, with its files read.
pub(crate) fn pack(plan: &Plan) -> Done<Vec<u8>> {
    let contents = match plan {
        Plan::Agent { house, notes } => Contents::Agent {
            agent: done!(packed(house, *notes)),
        },
        Plan::Hamlet { hamlet, notes } => {
            let lead = done!(packed(&hamlet.lead, *notes));
            let mut agents = Vec::new();
            for house in &hamlet.agents {
                agents.push(done!(packed(house, *notes)));
            }
            Contents::Hamlet {
                hamlet: Hamlet {
                    name: hamlet.name.clone(),
                    title: hamlet.title.clone(),
                    kind: hamlet.kind.clone(),
                    purpose: hamlet.purpose.clone(),
                    seed: hamlet.seed.to_string(),
                    lead,
                    agents,
                },
            }
        }
        Plan::Tools(tools) => {
            let mut packed = Vec::new();
            for (name, dir) in tools {
                packed.push(done!(packed_tool(name, dir)));
            }
            Contents::Tools {
                tools: Tools { tools: packed },
            }
        }
    };
    let package = Package::new(contents);
    let unfit =
        |why: package::Unfit| Rejection::PackageUnfit { why: why.0 };
    checked!(package.check().map_err(unfit));
    Ok(package.bytes().map_err(unfit))
}

/// `house` with its character and skills, its notes too with
/// `notes`.
fn packed(house: &House, notes: bool) -> Done<Agent> {
    let mut files = Vec::new();
    let repo = Repository::open(&house.repository)?;
    let character = match repo.tip(MAIN)? {
        Some(tip) => repo
            .read(tip, crate::knowledge::CHARACTER)?
            .unwrap_or_default(),
        None => Vec::new(),
    };
    if !String::from_utf8_lossy(&character).trim().is_empty() {
        files.push(File {
            path: CHARACTER.into(),
            data: character,
            executable: false,
        });
    }
    if let Ok(folder) = Folder::open(&house.worktree) {
        if notes
            && let Ok(text) = folder.read(WORKTREE_NOTES)
            && !String::from_utf8_lossy(&text).trim().is_empty()
        {
            files.push(File {
                path: NOTES.into(),
                data: text,
                executable: false,
            });
        }
        let listed = folder.list_under("skills")?;
        if listed.len() > SKILL_FILES {
            reject!(Rejection::PackageUnfit {
                why: format!(
                    "{} has more than {SKILL_FILES} skill files",
                    house.name
                ),
            });
        }
        let mut total = 0;
        for entry in listed {
            let Some(rest) = entry.path.strip_prefix("skills/")
            else {
                continue;
            };
            let Some((skill, _)) = rest.split_once('/') else {
                continue;
            };
            if let Err(unfit) = package::check_name(skill) {
                reject!(Rejection::PackageUnfit { why: unfit.0 });
            }
            let data = folder.read(&entry.path)?;
            total += data.len();
            if total > SKILL_BYTES {
                reject!(Rejection::PackageUnfit {
                    why: format!(
                        "the skills of {} come to over {} MB",
                        house.name,
                        SKILL_BYTES / 1024 / 1024
                    ),
                });
            }
            files.push(File {
                path: format!("{SKILLS}{rest}"),
                data,
                executable: entry.executable,
            });
        }
    }
    Ok(Ok(Agent {
        name: house.name.clone(),
        purpose: house.purpose.clone(),
        model: house.model.clone(),
        files,
    }))
}

/// The tool `name` with every file of its folder `dir`, hidden ones
/// and links left out.
fn packed_tool(name: &str, dir: &std::path::Path) -> Done<Tool> {
    let folder = Folder::open(dir)?;
    let hidden =
        |path: &str| path.split('/').any(|p| p.starts_with('.'));
    let files = folder
        .list(&hidden)?
        .into_iter()
        .map(|entry| {
            Ok(File {
                data: folder.read(&entry.path)?,
                path: entry.path,
                executable: entry.executable,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    // The bazaar's server takes a tool whose manifest names it.
    if !files.iter().any(|file| file.path == MANIFEST) {
        reject!(Rejection::NoToolToPack { name: name.into() });
    }
    Ok(Ok(Tool {
        name: name.into(),
        files,
    }))
}
