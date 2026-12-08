//! The agents a society call names by an alias, pinned to the ones
//! they are now (H11).

use std::collections::BTreeMap;

use anyhow::Result;
use hamlet_protocol::address::Address;
use hamlet_store::ids::HamletId;
use serde_json::Value;

use super::Call;
use super::society::args::agent_fields;
use crate::core::Core;
use crate::society::addresses;

impl Core<'_, '_> {
    /// The arguments of `call`, with each agent it names as a lead
    /// (`lead` or `lead@<hamlet id>`) given as its `agent#<id>` and
    /// name, read from `here`. A chief approves the agent it shows,
    /// and the call then acts on it, though the hamlet's lead changes
    /// while it waits. An address that names no agent now stays as
    /// it is, for the call to reject.
    pub(super) fn pinned(
        &mut self,
        call: &Call<'_>,
        here: Option<&HamletId>,
    ) -> Result<BTreeMap<String, Value>> {
        let mut arguments = call.arguments.clone();
        let Some(tool) = call.society else {
            return Ok(arguments);
        };
        for field in agent_fields(tool) {
            let Some(Value::String(text)) = arguments.get(&field)
            else {
                continue;
            };
            if !matches!(
                addresses::parse(text),
                Ok(Address::Lead { .. })
            ) {
                continue;
            }
            let Ok(agent) = self.named(text, here)? else {
                continue;
            };
            let shown = self.name(agent)?;
            arguments.insert(field, Value::String(shown));
        }
        Ok(arguments)
    }
}
