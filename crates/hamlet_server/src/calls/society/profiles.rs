//! The Hall's profiles: the Hand's reads and changes of one, and
//! an agent adopted into another (H47).

use anyhow::Result;
use hamlet_git::{
    Author, Change as GitChange, CommitId, MAIN, Repository,
};
use hamlet_store::ids::{Actor, ProfileId};

use super::args::{
    Adopt, Called, EditProfile, EraseProfile, Fork, NameProfile,
    Purge, ReadProfile, RemoveProfile, RestoreProfile, Revert, Tag,
    TurnAway, Versions, Welcome,
};
use super::{Call, cut, unsupported};
use crate::core::Core;
use crate::knowledge::CHARACTER;
use crate::knowledge::versions::versions;
use crate::realm::change::{Done, done, reject};
use crate::realm::jobs;
use crate::society::addresses::{self, Reach};
use crate::society::hall::{self, CHARACTER_MOST};
use crate::society::rejection::Rejection;
use crate::society::{authority, hamlet_agents, names};

impl Core<'_, '_> {
    /// The profile at `address` within `reach`, which `call`'s agent
    /// may keep.
    fn kept_profile(
        &mut self,
        call: &Call<'_>,
        address: &str,
        reach: Reach,
    ) -> Done<ProfileId> {
        let db = self.realm.store().connection();
        let id = done!(addresses::profile_at(db, address, reach));
        if !authority::may_keep(
            db,
            Actor::Agent(call.conversation.agent),
            id,
        )? {
            return Ok(Err(Rejection::ProfileNotOwn {
                name: hall::get(db, id)?.label(),
            }));
        }
        Ok(Ok(id))
    }

    /// `adopt`: makes `call`'s agent, or for a parent or the Hand an
    /// agent under it, an agent of another profile of the Hall
    /// (H47).
    pub(super) fn adopt_tool(
        &mut self,
        call: &Call<'_>,
        args: Adopt,
    ) -> Done<String> {
        let Adopt {
            profile,
            agent: address,
            reason,
        } = args;
        let caller = call.conversation.agent;
        let here = self.hamlet_of(caller)?;
        let db = self.realm.store().connection();
        let target = done!(hamlet_agents::adopt_target(
            db,
            caller,
            &address,
            here.as_ref(),
        ));
        let profile =
            done!(addresses::profile_at(db, &profile, Reach::Kept));
        let label = hall::get(db, profile)?.label();
        let name = addresses::name_of(db, target)?;
        let words = if target == caller {
            format!(
                "You are of {label} now: you keep what you learned, \
                 and take in the rest from its main."
            )
        } else {
            format!(
                "{name} is of {label} now: it keeps what it \
                 learned, and takes in the rest from its main."
            )
        };
        self.carry(call, |cx, _| {
            Ok(hamlet_agents::adopt(cx, target, profile, &reason)?
                .map(|()| words))
        })
    }

    /// Carries out the Hand's `called` on a profile of the Hall.
    pub(super) fn profile_tool(
        &mut self,
        call: &Call<'_>,
        called: Called,
    ) -> Done<String> {
        let (address, reach) = match &called {
            Called::RestoreProfile(RestoreProfile {
                profile,
                ..
            })
            | Called::EraseProfile(EraseProfile { profile }) => {
                (profile.clone(), Reach::Kept)
            }
            Called::Versions(Versions { profile })
            | Called::Fork(Fork { profile, .. })
            | Called::Purge(Purge { profile, .. })
            | Called::Welcome(Welcome { profile, .. })
            | Called::TurnAway(TurnAway { profile, .. })
            | Called::NameProfile(NameProfile { profile, .. })
            | Called::RemoveProfile(RemoveProfile {
                profile, ..
            }) => (profile.clone(), Reach::Living),
            _ => reject!(unsupported(call)),
        };
        let profile = done!(self.kept_profile(call, &address, reach));
        let shown = addresses::profile_name_of(
            self.realm.store().connection(),
            profile,
        )?;
        match called {
            Called::Versions(_) => {
                Ok(Ok(versions(&self.repository(profile)?)?))
            }
            Called::Purge(Purge { path, .. }) => {
                self.begin(call)?;
                let by = Actor::Agent(call.conversation.agent);
                self.purge_path(by, profile, &path)
            }
            Called::Fork(Fork { version, name, .. }) => {
                let repo = self.repository(profile)?;
                let commit =
                    done!(Self::version_of(&repo, &shown, &version));
                let owner = self.owner(call, None)?;
                self.carry(call, |cx, _| {
                    let fork = jobs::Fork {
                        from: profile,
                        commit: commit.to_string(),
                    };
                    let made = done!(hall::make(
                        cx,
                        &name,
                        owner,
                        "",
                        Some(fork)
                    ));
                    let made =
                        addresses::profile_name_of(cx.db, made)?;
                    Ok(Ok(format!("Forked {shown} as {made}.")))
                })
            }
            Called::NameProfile(NameProfile { name, .. }) => self
                .carry(call, |cx, _| {
                    done!(hall::rename(cx, profile, &name));
                    let named =
                        addresses::profile_name_of(cx.db, profile)?;
                    Ok(Ok(format!("The profile is {named} now.")))
                }),
            Called::Welcome(Welcome { reason, .. }) => {
                self.carry(call, |cx, _| {
                    Ok(hall::welcome(cx, profile, &reason)?.map(
                        |()| format!("{shown} moved into the Hall."),
                    ))
                })
            }
            Called::TurnAway(TurnAway { reason, .. }) => {
                self.carry(call, |cx, _| {
                    Ok(hall::turn_away(cx, profile, &reason)?.map(
                        |()| format!("{shown} waits at the harbor."),
                    ))
                })
            }
            Called::RemoveProfile(RemoveProfile {
                reason, ..
            }) => self.carry(call, |cx, _| {
                Ok(hall::archive(cx, profile, &reason)?.map(|()| {
                    format!("{shown} left the Hall, with its agents.")
                }))
            }),
            Called::RestoreProfile(RestoreProfile {
                reason, ..
            }) => self.carry(call, |cx, _| {
                Ok(hall::restore(cx, profile, &reason)?.map(|()| {
                    format!("{shown} is back in the Hall.")
                }))
            }),
            _ => self.carry(call, |cx, _| {
                Ok(hall::erase(cx, profile)?.map(|()| {
                    format!("{shown} was erased for good.")
                }))
            }),
        }
    }

    fn repository(&self, profile: ProfileId) -> Result<Repository> {
        Repository::open(&self.realm.layout().repository(profile))
    }

    /// The commit `version` names in `repo`: a version, a commit, or
    /// `main` when empty.
    fn version_of(
        repo: &Repository,
        name: &str,
        version: &str,
    ) -> Done<CommitId> {
        let wanted = if version.is_empty() { MAIN } else { version };
        Ok(match repo.resolve(wanted)? {
            Some(commit) => Ok(commit),
            None => Err(Rejection::NoVersion {
                name: name.into(),
                version: wanted.into(),
            }),
        })
    }

    pub(super) fn read_profile(
        &mut self,
        call: &Call<'_>,
        args: ReadProfile,
    ) -> Done<String> {
        let ReadProfile {
            profile: name,
            path,
            version,
        } = args;
        let profile =
            done!(self.kept_profile(call, &name, Reach::Living));
        let repo = self.repository(profile)?;
        let at = done!(Self::version_of(&repo, &name, &version));
        if path.is_empty() {
            let files = repo
                .entries(at)?
                .into_iter()
                .map(|entry| format!("- {}", entry.path))
                .collect::<Vec<_>>();
            return Ok(Ok(if files.is_empty() {
                format!("{name} has no files.")
            } else {
                files.join("\n")
            }));
        }
        Ok(match repo.read(at, &path)? {
            Some(bytes) => {
                Ok(cut(String::from_utf8_lossy(&bytes).into_owned()))
            }
            None => Err(Rejection::NoFile { path }),
        })
    }

    pub(super) fn edit_profile(
        &mut self,
        call: &Call<'_>,
        args: EditProfile,
    ) -> Done<String> {
        let EditProfile {
            profile: name,
            path,
            content,
            message,
        } = args;
        let profile =
            done!(self.kept_profile(call, &name, Reach::Living));
        if path.is_empty()
            || path.starts_with('/')
            || path.split('/').any(|part| part == "..")
        {
            return Ok(Err(Rejection::NoFile { path }));
        }
        if path == CHARACTER
            && content.chars().count() > CHARACTER_MOST
        {
            return Ok(Err(Rejection::LongCharacter));
        }
        let change = if content.is_empty() {
            GitChange::Remove { path: path.clone() }
        } else {
            GitChange::Write {
                path: path.clone(),
                bytes: content.into_bytes(),
            }
        };
        self.begin(call)?;
        self.commit_main(
            Actor::Agent(call.conversation.agent),
            profile,
            &[change],
            if message.is_empty() {
                "Edited by the Hand"
            } else {
                &message
            },
        )?;
        Ok(Ok(format!("Wrote {path} of {name}.")))
    }

    pub(super) fn tag_profile(
        &mut self,
        call: &Call<'_>,
        args: Tag,
    ) -> Done<String> {
        let Tag {
            profile: name,
            tag,
            note,
        } = args;
        let profile =
            done!(self.kept_profile(call, &name, Reach::Living));
        let repo = self.repository(profile)?;
        if let Err(rejection) = names::check_version(&tag) {
            return Ok(Err(rejection));
        }
        if tag == MAIN || repo.resolve(&tag)?.is_some() {
            return Ok(Err(Rejection::VersionTaken { version: tag }));
        }
        let Some(at) = repo.tip(MAIN)? else {
            return Ok(Err(Rejection::NoVersion {
                name,
                version: MAIN.into(),
            }));
        };
        let by = Actor::Agent(call.conversation.agent).to_string();
        self.begin(call)?;
        let writing = self.writing.clone();
        let _held = writing.hold();
        repo.tag(
            &tag,
            at,
            &note,
            Author {
                name: &by,
                at: crate::app::clock::now(),
            },
        )?;
        Ok(Ok(format!("Tagged {name}'s main as {tag}.")))
    }

    pub(super) fn revert_profile(
        &mut self,
        call: &Call<'_>,
        args: Revert,
    ) -> Done<String> {
        let Revert {
            profile: name,
            commit,
            reason,
        } = args;
        let profile =
            done!(self.kept_profile(call, &name, Reach::Living));
        let repo = self.repository(profile)?;
        let commit = done!(Self::version_of(&repo, &name, &commit));
        let by = Actor::Agent(call.conversation.agent);
        let author = by.to_string();
        self.begin(call)?;
        let writing = self.writing.clone();
        let held = writing.hold();
        let merged = repo.revert(
            MAIN,
            commit,
            &format!("Reverted: {reason}"),
            Author {
                name: &author,
                at: crate::app::clock::now(),
            },
        )?;
        drop(held);
        self.main_moved(by, profile)?;
        Ok(Ok(if merged.clashes.is_empty() {
            format!("Reverted the commit on {name}'s main.")
        } else {
            format!(
                "Reverted the commit on {name}'s main; these files \
                 changed again since and kept their later lines: {}",
                merged.clashes.join(", ")
            )
        }))
    }
}
