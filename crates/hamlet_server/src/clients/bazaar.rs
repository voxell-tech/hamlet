//! The chief's requests to bring a skill or a template home from the
//! Agent Bazaar.

use hamlet_protocol::client::{FoundFrom, TakeSkill};
use hamlet_store::ids::Actor;

use crate::core::Core;
use crate::knowledge::library;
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
}
