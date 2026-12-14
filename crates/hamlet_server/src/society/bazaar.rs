//! What a chief brings home from the Agent Bazaar: a skill for the
//! library, and a hamlet founded from a template.

use std::collections::BTreeSet;

use hamlet_protocol::client::{
    FoundFrom, RequestId, Settler, TakeSkill, Template,
};
use hamlet_store::ids::{AgentId, ChiefId, HamletId};
use hamlet_store::marker::{self, Identity, Marked, Request};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::hamlet_agents::{self, ProfileChoice, Spec};
use super::hamlets::{self, Founding};
use super::library as shelf;
use super::names::check_name;
use super::rejection::Rejection;
use crate::knowledge::library::{MOST_BYTES, field};
use crate::realm::change::{Change, Done, checked, done, reject};
use crate::realm::jobs::{self, Job};

/// Whether `name` is a folder name the library takes.
fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
        })
}

/// Makes `make` once for the request `id` of the change's actor: a
/// request made again has the answer the first got, and another
/// request under the same id is rejected.
pub(crate) fn once<T: Serialize + DeserializeOwned>(
    cx: &mut Change<'_>,
    kind: &'static str,
    id: &RequestId,
    message: &impl Serialize,
    make: impl FnOnce(&mut Change<'_>) -> Done<T>,
) -> Done<T> {
    let source = cx.actor.to_string();
    let identity = Identity {
        source: &source,
        key: id.as_str(),
    };
    let request = Request::new(kind, message)?;
    match marker::read::<T>(cx.db, identity, &request)? {
        Marked::Outcome(outcome) => return Ok(Ok(outcome)),
        Marked::Conflict => reject!(Rejection::RequestReused),
        Marked::Unmarked | Marked::Begun => {}
    }
    let outcome = done!(make(cx));
    marker::settle(cx.db, identity, &request, &outcome, cx.at)?;
    Ok(Ok(outcome))
}

/// Checks the files of a skill: each at a path inside its folder,
/// once, with a `SKILL.md` that names and describes it, within the
/// library's cap.
fn check_files(skill: &TakeSkill) -> Result<(), Rejection> {
    let mut paths = BTreeSet::new();
    let mut total = 0;
    for file in &skill.files {
        let inside = !file.path.contains(['\\', '\0'])
            && file.path.split('/').all(|part| {
                !part.is_empty() && part != "." && part != ".."
            });
        if !inside || !paths.insert(file.path.as_str()) {
            return Err(Rejection::SkillPath {
                path: file.path.clone(),
            });
        }
        total += file.text.len();
    }
    // A path may not be a file and the folder of another.
    for path in &paths {
        let folder = format!("{path}/");
        if paths.iter().any(|other| other.starts_with(&folder)) {
            return Err(Rejection::SkillPath {
                path: (*path).to_owned(),
            });
        }
    }
    let paper = skill
        .files
        .iter()
        .find(|file| file.path == "SKILL.md")
        .map_or("", |file| file.text.as_str());
    if field(paper, "name:").is_empty()
        || field(paper, "description:").is_empty()
    {
        return Err(Rejection::SkillFrontMatter {
            name: skill.name.clone(),
        });
    }
    if total > MOST_BYTES {
        return Err(Rejection::SkillTooBig {
            name: skill.name.clone(),
        });
    }
    Ok(())
}

/// Takes the skill of `skill` into the library, for the chief making
/// the change; `shelved` is whether the library has one of its name.
pub(crate) fn take_skill(
    cx: &mut Change<'_>,
    skill: &TakeSkill,
    shelved: bool,
) -> Done<String> {
    let hamlet_store::ids::Actor::Chief(chief) = cx.actor else {
        reject!(Rejection::NotRealmChief)
    };
    once(cx, "take-skill", &skill.id, skill, |cx| {
        if !is_plain(&skill.name) {
            reject!(Rejection::BadSkillFolder);
        }
        checked!(check_files(skill));
        if shelved {
            reject!(Rejection::SkillInLibrary {
                name: skill.name.clone(),
            });
        }
        if shelf::is_judging(cx.db, &skill.name)? {
            reject!(Rejection::SkillBeingJudged);
        }
        jobs::add(
            cx,
            &Job::TakeSkill {
                skill: skill.name.clone(),
                files: skill
                    .files
                    .iter()
                    .map(|file| {
                        (file.path.clone(), file.text.clone())
                    })
                    .collect(),
                from: skill.from.clone(),
                chief,
            },
        )?;
        Ok(Ok(format!(
            "Took `{}` into the library. Every agent can use it.",
            skill.name
        )))
    })
}

/// What a settler moves in with: its notes, and its skills as the
/// text of each `SKILL.md` by its folder.
fn belongings(
    settler: &Settler,
) -> Result<(String, Vec<(String, String)>), Rejection> {
    let mut seen = BTreeSet::new();
    let mut skills = Vec::new();
    for skill in &settler.skills {
        if !is_plain(&skill.name) || !seen.insert(skill.name.as_str())
        {
            return Err(Rejection::BadSkillFolder);
        }
        let description = skill
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if description.is_empty() {
            return Err(Rejection::SkillFrontMatter {
                name: skill.name.clone(),
            });
        }
        skills.push((
            skill.name.clone(),
            format!(
                "---\nname: {}\ndescription: \
                 {description}\n---\n\n{}\n",
                skill.name,
                skill.body.trim_end()
            ),
        ));
    }
    // Root files of memory open with a description.
    let notes = if settler.notes.trim().is_empty() {
        String::new()
    } else if settler.notes.starts_with("---") {
        settler.notes.clone()
    } else {
        format!(
            "---\ndescription: What it knew when the hamlet was \
             founded\n---\n\n{}",
            settler.notes
        )
    };
    Ok((notes, skills))
}

/// Founds a hamlet from the template of `found`, its agents under
/// its lead, for the chief making the change.
pub(crate) fn found_from(
    cx: &mut Change<'_>,
    found: &FoundFrom,
) -> Done<String> {
    let hamlet_store::ids::Actor::Chief(chief) = cx.actor else {
        reject!(Rejection::NotRealmChief)
    };
    once(cx, "found-from", &found.id, found, |cx| {
        let template = &found.template;
        let reason = format!(
            "came with the hamlet, founded from the template {}",
            template.name
        );
        let founded =
            done!(found_hamlet(cx, chief, template, &reason));
        Ok(Ok(format!(
            "Founded the hamlet {} (`{}`) with {} agents under its \
             lead.",
            template.title.trim(),
            founded.hamlet,
            template.agents.len(),
        )))
    })
}

/// A hamlet just founded from a template, with its agents, the lead
/// first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Founded {
    pub hamlet: HamletId,
    pub agents: Vec<AgentId>,
}

/// Founds the hamlet of `template` for `chief`, its agents under its
/// lead, each added for `reason`, with the notes and skills the
/// template gives them kept as jobs.
pub(crate) fn found_hamlet(
    cx: &mut Change<'_>,
    chief: ChiefId,
    template: &Template,
    reason: &str,
) -> Done<Founded> {
    let mut names = BTreeSet::new();
    let settlers = std::iter::once(&template.lead)
        .chain(&template.agents)
        .collect::<Vec<_>>();
    let mut brought = Vec::new();
    for settler in &settlers {
        let name = checked!(check_name(&settler.name));
        if !names.insert(name.to_lowercase()) {
            reject!(Rejection::TemplateTwice {
                name: name.to_owned(),
            });
        }
        brought.push(checked!(belongings(settler)));
    }
    let blank = |settler: &Settler| ProfileChoice::Blank {
        name: settler.name.clone(),
        character: settler.character.clone(),
    };
    let lead = done!(hamlets::found(
        cx,
        Founding {
            name: template.title.clone(),
            chief,
            lead: blank(&template.lead),
            purpose: template.purpose.clone(),
        },
    ));
    let mut moving = vec![(lead.agent, brought.remove(0))];
    for (settler, brought) in template.agents.iter().zip(brought) {
        let added = done!(hamlet_agents::add(
            cx,
            Spec {
                hamlet: lead.hamlet.clone(),
                parent: Some(lead.agent),
                profile: blank(settler),
                purpose: settler.purpose.clone(),
                reason: reason.to_owned(),
                owner: chief,
            },
        ));
        moving.push((added.agent, brought));
    }
    let agents =
        moving.iter().map(|(agent, _)| *agent).collect::<Vec<_>>();
    for (agent, (notes, skills)) in moving {
        move_in(cx, agent, notes, skills)?;
    }
    Ok(Ok(Founded {
        hamlet: lead.hamlet,
        agents,
    }))
}

/// Keeps the job that moves `notes` and `skills` into the worktree
/// of `agent`, when there is anything to move.
fn move_in(
    cx: &mut Change<'_>,
    agent: AgentId,
    notes: String,
    skills: Vec<(String, String)>,
) -> anyhow::Result<()> {
    if notes.is_empty() && skills.is_empty() {
        return Ok(());
    }
    jobs::add(
        cx,
        &Job::MoveIn {
            agent,
            notes,
            skills,
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use hamlet_protocol::client::{
        FoundFrom, RequestId, Settler, SettlerSkill, SkillText,
        TakeSkill, Template,
    };

    use super::{found_from, take_skill};
    use crate::knowledge::library;
    use crate::society::rejection::Rejection;
    use crate::society::{agents, hamlet_agents};
    use crate::testing::Realm;

    const PAPER: &str =
        "---\nname: maps\ndescription: Reads maps\n---\nBody\n";

    fn skill(name: &str, files: &[(&str, &str)]) -> TakeSkill {
        TakeSkill {
            files: files
                .iter()
                .map(|(path, text)| SkillText {
                    path: (*path).into(),
                    text: (*text).into(),
                })
                .collect(),
            from: "skills.sh/acme/maps".into(),
            id: RequestId::new(),
            name: name.into(),
        }
    }

    fn take(
        realm: &mut Realm,
        skill: &TakeSkill,
    ) -> Result<String, Rejection> {
        let layout = realm.layout();
        let shelved = library::has(&layout, &skill.name).unwrap();
        realm.chief(|cx| take_skill(cx, skill, shelved))
    }

    fn settler(name: &str) -> Settler {
        Settler {
            character: "Calm.".into(),
            name: name.into(),
            notes: "Knows the mill.".into(),
            purpose: "Grinds.".into(),
            skills: vec![SettlerSkill {
                body: "Grind it.".into(),
                description: "How to grind".into(),
                name: "grind".into(),
            }],
        }
    }

    fn template(agents: Vec<Settler>) -> FoundFrom {
        FoundFrom {
            id: RequestId::new(),
            template: Template {
                agents,
                lead: settler("boss"),
                name: "mill".into(),
                purpose: "Run the mill.".into(),
                title: "The Mill".into(),
            },
        }
    }

    #[test]
    fn a_skill_is_taken_into_the_library_once() {
        let mut realm = Realm::new();
        let layout = realm.layout();
        library::open(&layout, 1).unwrap();
        let wanted = skill("maps", &[("SKILL.md", PAPER)]);
        let words = take(&mut realm, &wanted).unwrap();
        assert!(words.contains("`maps`"));
        // The same request is answered again and shelved once.
        assert_eq!(take(&mut realm, &wanted), Ok(words));
        realm.work();
        assert!(library::has(&layout, "maps").unwrap());
        let chief = realm.chief;
        let by =
            crate::society::library::shelved_by(realm.db(), "maps")
                .unwrap();
        assert_eq!(by, Some((None, Some(chief))));
        let other = skill("maps", &[("SKILL.md", PAPER)]);
        assert!(matches!(
            take(&mut realm, &other),
            Err(Rejection::SkillInLibrary { .. })
        ));
        let mut changed = wanted.clone();
        changed.from = "elsewhere".into();
        assert_eq!(
            take(&mut realm, &changed),
            Err(Rejection::RequestReused)
        );
    }

    #[test]
    fn a_skill_that_does_not_fit_leaves_nothing() {
        let mut realm = Realm::new();
        let layout = realm.layout();
        library::open(&layout, 1).unwrap();
        assert_eq!(
            take(
                &mut realm,
                &skill("bad name", &[("SKILL.md", PAPER)])
            ),
            Err(Rejection::BadSkillFolder)
        );
        let escaping =
            skill("maps", &[("SKILL.md", PAPER), ("../evil", "x")]);
        assert!(matches!(
            take(&mut realm, &escaping),
            Err(Rejection::SkillPath { .. })
        ));
        let nested = skill("maps", &[("a", "x"), ("a/b", "y")]);
        assert!(matches!(
            take(&mut realm, &nested),
            Err(Rejection::SkillPath { .. })
        ));
        let bare = skill("maps", &[("SKILL.md", "no front matter")]);
        assert!(matches!(
            take(&mut realm, &bare),
            Err(Rejection::SkillFrontMatter { .. })
        ));
        realm.work();
        assert!(!library::has(&layout, "maps").unwrap());
    }

    #[test]
    fn a_hamlet_is_founded_whole_from_a_template() {
        let mut realm = Realm::new();
        let layout = realm.layout();
        let wanted = template(vec![settler("miller")]);
        let words =
            realm.chief(|cx| found_from(cx, &wanted)).unwrap();
        assert!(words.contains("The Mill"));
        // The same request is answered again and founds nothing more.
        assert_eq!(
            realm.chief(|cx| found_from(cx, &wanted)),
            Ok(words)
        );
        realm.work();
        let all = agents::all_hamlet_agents(realm.db()).unwrap();
        assert_eq!(all.len(), 2);
        for agent in all {
            let hamlet =
                hamlet_agents::get(realm.db(), agent).unwrap().hamlet;
            let tree = layout.worktree(&hamlet, agent);
            let notes =
                std::fs::read_to_string(tree.join("memory/notes.md"))
                    .unwrap();
            assert!(notes.contains("Knows the mill."));
            let paper = std::fs::read_to_string(
                tree.join("skills/grind/SKILL.md"),
            )
            .unwrap();
            assert!(paper.contains("name: grind"));
            assert!(paper.contains("Grind it."));
        }
    }

    #[test]
    fn a_template_that_does_not_fit_founds_nothing() {
        let mut realm = Realm::new();
        let mut wanted = template(vec![settler("Boss")]);
        assert!(matches!(
            realm.chief(|cx| found_from(cx, &wanted)),
            Err(Rejection::TemplateTwice { .. })
        ));
        wanted.template.agents = vec![settler("miller")];
        wanted.template.agents[0].skills[0].name = "bad name".into();
        assert_eq!(
            realm.chief(|cx| found_from(cx, &wanted)),
            Err(Rejection::BadSkillFolder)
        );
        assert!(
            agents::all_hamlet_agents(realm.db()).unwrap().is_empty()
        );
    }
}
