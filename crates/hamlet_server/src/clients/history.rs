//! A chief's reads of a profile's history and of its diffs, made on a
//! thread of their own.

use std::collections::HashMap;

use anyhow::Result;
use hamlet_protocol::client::{
    self as protocol, ReadResult, RequestId, ServerMessage,
};
use hamlet_store::ids::{Actor, AgentId, ProfileId};

use super::check::{failed, fault, reply};
use crate::app::tasks::BackgroundResult;
use crate::core::Core;
use crate::knowledge::history::{self, DiffOf};
use crate::realm::change::Done;
use crate::society::rejection::Rejection;
use crate::society::{
    addresses, authority, chiefs, city, dreams, hamlet_agents,
};

impl Core<'_, '_> {
    /// Sends `client` the history of `profile`, answering `id`.
    pub(crate) fn read_history(
        &mut self,
        client: u64,
        id: RequestId,
        profile: protocol::ProfileId,
    ) -> Result<()> {
        let profile = ProfileId(i64::try_from(profile.0)?);
        if let Err(rejection) = self.may_read(profile)? {
            return self.answer(client, reply(&id, Err(rejection)));
        }
        let path = self.realm.layout().repository(profile);
        let db = self.realm.store().connection();
        let chiefs = chiefs::names(db)?;
        let mut dreamed = HashMap::new();
        for agent in hamlet_agents::living_of(db, profile)? {
            let last = dreams::last_of_agent(db, agent.agent)?
                .and_then(|dream| dream.branch_commit);
            if let Some(commit) = last {
                dreamed.insert(agent.agent, commit);
            }
        }
        self.later.spawn(async move {
            let read = tokio::task::spawn_blocking(move || {
                history::history(&path, &chiefs, &dreamed)
            })
            .await;
            let message = match read {
                Ok(Ok(history)) => {
                    ServerMessage::Read(ReadResult::History {
                        history,
                        to: id,
                    })
                }
                Ok(Err(error)) => fault(Some(&id), failed(error)),
                Err(panic) => fault(Some(&id), failed(panic)),
            };
            BackgroundResult::Reply { client, message }
        });
        Ok(())
    }

    /// Sends `client` what `of` changed in `profile`, answering `id`.
    pub(crate) fn read_diff(
        &mut self,
        client: u64,
        id: RequestId,
        profile: protocol::ProfileId,
        of: protocol::DiffOf,
    ) -> Result<()> {
        let profile = ProfileId(i64::try_from(profile.0)?);
        if let Err(rejection) = self.may_read(profile)? {
            return self.answer(client, reply(&id, Err(rejection)));
        }
        let db = self.realm.store().connection();
        let (of, missing) = match of {
            protocol::DiffOf::Commit(commit) => (
                DiffOf::Commit(commit.0.clone()),
                Rejection::NoVersion {
                    name: addresses::profile_address(profile),
                    version: commit.0,
                },
            ),
            protocol::DiffOf::Agent(agent) => {
                let agent = AgentId(i64::try_from(agent.0)?);
                let name = addresses::name_of(db, agent)?;
                (DiffOf::Agent(agent), Rejection::NoBranch { name })
            }
        };
        let path = self.realm.layout().repository(profile);
        self.later.spawn(async move {
            let read = tokio::task::spawn_blocking(move || {
                history::diff(&path, &of)
            })
            .await;
            let message = match read {
                Ok(Ok(Some(diff))) => {
                    ServerMessage::Read(ReadResult::Diff {
                        diff,
                        to: id,
                    })
                }
                Ok(Ok(None)) => reply(&id, Err(missing)),
                Ok(Err(error)) => fault(Some(&id), failed(error)),
                Err(panic) => fault(Some(&id), failed(panic)),
            };
            BackgroundResult::Reply { client, message }
        });
        Ok(())
    }

    /// Rejects unless this server's chief keeps `profile`, archived
    /// or not.
    fn may_read(&mut self, profile: ProfileId) -> Done<()> {
        let chief = self.realm.chief();
        let db = self.realm.store().connection();
        let Some(found) = city::find(db, profile)? else {
            return Ok(Err(Rejection::NoProfile {
                address: addresses::profile_address(profile),
            }));
        };
        if !authority::may_keep(db, Actor::Chief(chief), profile)? {
            return Ok(Err(Rejection::NotOwner {
                owner: found.label(),
            }));
        }
        Ok(Ok(()))
    }
}
