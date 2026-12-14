//! The chief's requests to bring a skill, a template or a package
//! home from the Agent Bazaar, and to pack what is sold there.

use anyhow::Result;
use hamlet_protocol::client::{
    FoundFrom, PackableTool, Packing, ReadResult, RequestId,
    ServerMessage, TakeSkill,
};
use hamlet_store::ids::Actor;

use super::check::{failed, fault, reply};
use crate::app::tasks::BackgroundResult;
use crate::core::Core;
use crate::knowledge::library;
use crate::market::{pack, package, settle};
use crate::realm::change::Done;
use crate::society::bazaar;

impl Core<'_, '_> {
    /// Takes the skill of `skill` into the library, as the chief
    /// asks, once for its request id.
    pub(crate) fn take_skill(
        &mut self,
        skill: &TakeSkill,
    ) -> Done<String> {
        let chief = self.realm.chief();
        let layout = self.realm.layout().clone();
        let shelved = library::has(&layout, &skill.name)?;
        self.attempt(Actor::Chief(chief), |cx, _| {
            bazaar::take_skill(cx, skill, shelved)
        })
    }

    /// Founds a hamlet from the template of `found`, as the chief
    /// asks, once for its request id.
    pub(crate) fn found_from(
        &mut self,
        found: &FoundFrom,
    ) -> Done<String> {
        let chief = self.realm.chief();
        self.attempt(Actor::Chief(chief), |cx, _| {
            bazaar::found_from(cx, found)
        })
    }

    /// Answers `client`'s `bought` read: everything bought and
    /// settled into the realm.
    pub(crate) fn read_bought(
        &mut self,
        client: u64,
        id: &RequestId,
    ) -> Result<()> {
        let db = self.realm.store().connection();
        let bought = settle::all_bought(db)?;
        self.answer(
            client,
            ServerMessage::Read(ReadResult::Bought {
                bought,
                to: id.clone(),
            }),
        )
    }

    /// Answers `client`'s `tools` read: the tools added by hand that
    /// can be packed.
    pub(crate) fn read_tools(
        &mut self,
        client: u64,
        id: &RequestId,
    ) -> Result<()> {
        let tools = self
            .tools
            .added
            .iter()
            .filter(|tool| {
                package::check_name(&tool.spec.name).is_ok()
            })
            .map(|tool| PackableTool {
                description: tool.spec.description.clone(),
                name: tool.spec.name.clone(),
            })
            .collect::<Vec<_>>();
        self.answer(
            client,
            ServerMessage::Read(ReadResult::Tools {
                tools,
                to: id.clone(),
            }),
        )
    }

    /// Answers `client`'s `package` read: the package `of` comes to,
    /// in parts, packed off the loop, or why it was not packed.
    pub(crate) fn read_package(
        &mut self,
        client: u64,
        id: RequestId,
        of: &Packing,
    ) -> Result<()> {
        let chief = self.realm.chief();
        let layout = self.realm.layout().clone();
        let db = self.realm.store().connection();
        let planned = pack::plan(
            db,
            &layout,
            &self.tools.added,
            Actor::Chief(chief),
            of,
        )?;
        let plan = match planned {
            Ok(plan) => plan,
            Err(rejection) => {
                return self
                    .answer(client, reply(&id, Err(rejection)));
            }
        };
        self.later.spawn_many(move |report| async move {
            let packed = tokio::task::spawn_blocking(move || {
                pack::pack(&plan)
            })
            .await;
            let messages = match packed {
                Ok(Ok(Ok(bytes))) => pack::parts(&id, &bytes),
                Ok(Ok(Err(rejection))) => {
                    vec![reply(&id, Err(rejection))]
                }
                Ok(Err(error)) => {
                    vec![fault(Some(&id), failed(error))]
                }
                Err(panic) => vec![fault(Some(&id), failed(panic))],
            };
            for message in messages {
                report.send(BackgroundResult::Reply {
                    client,
                    message,
                });
            }
        });
        Ok(())
    }
}
