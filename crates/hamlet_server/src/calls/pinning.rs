//! The agents a society call names by an alias, pinned to the ones
//! they are now (H11).

use std::collections::BTreeMap;

use hamlet_protocol::address::{Address, named_parts};
use hamlet_store::ids::HamletId;
use serde_json::Value;

use super::Call;
use super::society::args::agent_fields;
use crate::core::Core;
use crate::realm::change::{Done, done};
use crate::society::addresses;

impl Core<'_, '_> {
    /// The arguments of `call`, with each agent it names as a lead
    /// (`lead` or `lead@<hamlet id>`) or by the names shown for it
    /// (`<hamlet>.<agent>`) given as its `agent#<id>` and name, read
    /// from `here`. A chief approves the agent it shows,
    /// and the call then acts on it, though the hamlet's lead changes
    /// while it waits. An address that names no agent now is
    /// rejected, before a chief is asked to approve the call.
    pub(super) fn pinned(
        &mut self,
        call: &Call<'_>,
        here: Option<&HamletId>,
    ) -> Done<BTreeMap<String, Value>> {
        let mut arguments = call.arguments.clone();
        let Some(tool) = call.society else {
            return Ok(Ok(arguments));
        };
        for field in agent_fields(tool) {
            let Some(Value::String(text)) = arguments.get(&field)
            else {
                continue;
            };
            let alias = match addresses::parse(text) {
                Ok(address) => {
                    matches!(address, Address::Lead { .. })
                }
                // Names may come to fit another agent meanwhile.
                Err(_) => !named_parts(text).is_empty(),
            };
            if !alias {
                continue;
            }
            let agent = done!(self.named(text, here));
            let shown = self.name(agent)?;
            arguments.insert(field, Value::String(shown));
        }
        Ok(Ok(arguments))
    }
}
