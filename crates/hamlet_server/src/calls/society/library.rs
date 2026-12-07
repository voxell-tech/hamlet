//! An agent's errands to the librarian (H33).

use anyhow::Result;
use hamlet_store::ids::Actor;

use super::args::{RequestLibrarian, SubmitSkill};
use super::{Call, Step, rejected, said};
use crate::conversations::errands::{self, Ended, Errand};
use crate::core::Core;
use crate::knowledge::folder::Folder;
use crate::knowledge::{self, library};
use crate::realm::change::Done;
use crate::society::library::{self as shelf, Offering};
use crate::society::rejection::Rejection;

/// The errand the librarian's calls are.
pub(crate) const LIBRARIAN: &str = "librarian";

/// The librarian's part before every errand.
const ROLE: &str =
    "You are the realm's librarian. You keep the library of skills \
     every agent shares: you know what is on its shelves, you take \
     a skill offered only when it is useful to others, distinct \
     from the shelves, clear enough to run, shown to work on a real \
     task, and free of private names, keys and paths, and you never \
     invent a skill. You read its scripts as well as its SKILL.md, \
     and refuse one whose scripts do what its SKILL.md does not say.";

/// The most characters of an offered skill's files the librarian
/// reads.
const MOST_SHOWN: usize = 24_000;

/// The owner of the errand that answers the call `key` of `runtime`.
pub(crate) fn owner_of_call(runtime: &str, key: &str) -> String {
    format!("request:{runtime}/{key}")
}

/// The owner of the errand that judges offer `id`.
pub(crate) fn judging(id: i64) -> String {
    format!("offer:{id}")
}

impl Core<'_, '_> {
    /// The librarian's instructions before its task: its role and the
    /// shelves.
    fn librarian(&mut self) -> Result<String> {
        let layout = self.realm.layout().clone();
        let shelves = library::skills(&layout)?
            .into_iter()
            .map(|(name, description)| {
                format!("- {name}: {description}")
            })
            .collect::<Vec<_>>();
        let shelves = if shelves.is_empty() {
            "(empty)".to_owned()
        } else {
            shelves.join("\n")
        };
        Ok(format!("{ROLE}\n\n# The shelves\n{shelves}"))
    }

    pub(in crate::calls) fn request_librarian(
        &mut self,
        call: &Call<'_>,
        args: RequestLibrarian,
    ) -> Result<Step> {
        let owner = owner_of_call(&call.call.runtime, &call.call.key);
        let db = self.realm.store().connection();
        match errands::ended(db, LIBRARIAN, &owner)? {
            Some(Ended::Answered(answer)) => {
                return Ok(Step::Done(said(format!(
                    "The librarian says: {answer}"
                ))));
            }
            Some(Ended::Failed(failure)) => {
                return Ok(Step::Done(rejected(format!(
                    "The librarian could not answer: {failure}"
                ))));
            }
            None => {}
        }
        let request = args.text;
        if request.is_empty() {
            return Ok(Step::of(Err(Rejection::NoSkillRequest)));
        }
        let by = self.name(call.conversation.agent)?;
        let instructions = format!(
            "{}\n\nName the skills on the shelves that do what is \
             wanted, with their exact commands. If nothing fits, \
             say so.",
            self.librarian()?
        );
        let request = format!("{by} requests: {request}");
        let task = self.task_of(call)?;
        let agent = call.conversation.agent;
        self.change(Actor::Agent(agent), |cx, env| {
            errands::run(
                cx,
                env,
                Errand {
                    kind: LIBRARIAN,
                    owner: &owner,
                    agent,
                    instructions: &instructions,
                    content: &request,
                    task,
                },
            )
        })?;
        Ok(Step::Wait("The librarian is looking.".into()))
    }

    pub(in crate::calls) fn submit_skill(
        &mut self,
        call: &Call<'_>,
        args: SubmitSkill,
    ) -> Result<Step> {
        let db = self.realm.store().connection();
        if let Some(found) =
            shelf::offer_of(db, &call.call.runtime, &call.call.key)?
        {
            return Ok(match found.words {
                Some(words) => Step::Done(said(words)),
                None => {
                    Step::Wait("The librarian is judging it.".into())
                }
            });
        }
        let SubmitSkill {
            skill: name,
            reason,
            used,
        } = args;
        if used.trim().is_empty() {
            return Ok(Step::of(Err(Rejection::SkillUnused)));
        }
        let plain = !name.is_empty()
            && name.bytes().all(|b| {
                b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
            });
        if !plain {
            return Ok(Step::of(Err(Rejection::BadSkillFolder)));
        }
        let layout = self.realm.layout().clone();
        if library::has(&layout, &name)? {
            return Ok(Step::of(Err(Rejection::SkillInLibrary {
                name,
            })));
        }
        let db = self.realm.store().connection();
        if shelf::is_judging(db, &name)? {
            return Ok(Step::of(Err(Rejection::SkillBeingJudged)));
        }
        let agent = call.conversation.agent;
        let worktree = knowledge::worktree(db, &layout, agent)?.path;
        let files = match skill_files(&worktree, &name)? {
            Ok(files) => files,
            Err(rejection) => return Ok(Step::of(Err(rejection))),
        };
        let paper = files
            .iter()
            .find(|(path, _)| path == "SKILL.md")
            .map(|(_, bytes)| {
                String::from_utf8_lossy(bytes).into_owned()
            })
            .unwrap_or_default();
        if library::field(&paper, "name:").is_empty()
            || library::field(&paper, "description:").is_empty()
        {
            return Ok(Step::of(Err(Rejection::SkillFrontMatter {
                name,
            })));
        }
        let task = self.task_of(call)?;
        let (runtime, key) =
            (call.call.runtime.clone(), call.call.key.clone());
        let id = self.change(Actor::Agent(agent), |cx, _| {
            shelf::offer(
                cx,
                Offering {
                    agent,
                    skill: &name,
                    reason: &reason,
                    task,
                    runtime: &runtime,
                    key: &key,
                },
            )
        })?;
        let tree = library::keep_offer(
            &layout,
            id.0,
            &files,
            crate::app::clock::now(),
        )?;
        let db = self.realm.store().connection();
        shelf::kept(db, id, &tree.to_string())?;
        let by = self.name(agent)?;
        let listed = files
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let shown = shown(&files);
        let instructions = format!(
            "{}\n\nAnswer with ACCEPT or REFUSE as your first word, \
             then say why in a sentence or two.",
            self.librarian()?
        );
        let offered = format!(
            "{by} offers the skill `{name}`: {reason}\n\nHow it was \
             used: {used}\n\nIts files: {listed}{shown}"
        );
        let owner = judging(id.0);
        self.change(Actor::Agent(agent), |cx, env| {
            errands::run(
                cx,
                env,
                Errand {
                    kind: LIBRARIAN,
                    owner: &owner,
                    agent,
                    instructions: &instructions,
                    content: &offered,
                    task,
                },
            )
        })?;
        Ok(Step::Wait("The librarian is judging it.".into()))
    }
}

/// The text of a skill's `files` the librarian reads, SKILL.md first,
/// up to `MOST_SHOWN` characters in all; other files that are not
/// text are only listed.
fn shown(files: &[(String, Vec<u8>)]) -> String {
    let mut ordered = files.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|(path, _)| path != "SKILL.md");
    let mut shown = String::new();
    let mut left = MOST_SHOWN;
    for (path, bytes) in ordered {
        // SKILL.md is always shown, as its front matter was read:
        // any byte that is not text is replaced.
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            Err(_) if path == "SKILL.md" => {
                String::from_utf8_lossy(bytes)
            }
            Err(_) => continue,
        };
        let part = text.chars().take(left).collect::<String>();
        left -= part.chars().count();
        shown.push_str(&format!("\n\nIts {path}:\n{part}"));
        if left == 0 {
            break;
        }
    }
    shown
}

/// The files of the skill `name` in the worktree at `worktree`,
/// within the library's cap.
fn skill_files(
    worktree: &std::path::Path,
    name: &str,
) -> Done<Vec<(String, Vec<u8>)>> {
    let Ok(folder) = Folder::open(worktree) else {
        return Ok(Err(Rejection::NoSkill { name: name.into() }));
    };
    let prefix = format!("skills/{name}/");
    let listing = folder.list_under(&format!("skills/{name}"))?;
    if listing.is_empty() {
        return Ok(Err(Rejection::NoSkill { name: name.into() }));
    }
    let mut files = Vec::new();
    let mut total = 0;
    for entry in listing {
        let bytes = folder.read(&entry.path)?;
        total += bytes.len();
        if total > library::MOST_BYTES {
            return Ok(Err(Rejection::SkillTooBig {
                name: name.into(),
            }));
        }
        files.push((entry.path[prefix.len()..].to_owned(), bytes));
    }
    Ok(Ok(files))
}
