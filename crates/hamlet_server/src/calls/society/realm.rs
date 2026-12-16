//! The Hand's acts on the realm.

use hamlet_protocol::client::EditSettingsSet;
use hamlet_store::ids::Actor;
use serde_json::{Map, Value};

use super::args::{Called, EditCharter, EditSettings, Unshelve};
use super::{Call, cut, unsupported};
use crate::conversations::prompt;
use crate::core::Core;
use crate::realm::change::{Done, reject};
use crate::society::authority;
use crate::society::rejection::Rejection;

impl Core<'_, '_> {
    pub(super) fn realm_tool(
        &mut self,
        call: &Call<'_>,
        called: Called,
    ) -> Done<String> {
        let by = Actor::Agent(call.conversation.agent);
        let db = self.realm.store().connection();
        match called {
            Called::ReadCharter(_) => Ok(Ok(prompt::charter(db)?)),
            Called::ReadModels(_) => {
                let models = self.models_listed()?;
                Ok(Ok(cut(serde_json::to_string_pretty(&models)?)))
            }
            Called::Unshelve(Unshelve { skill, reason }) => {
                self.begin(call)?;
                self.unshelve_skill(by, &skill, &reason)
            }
            Called::EditCharter(EditCharter { text }) => {
                if !authority::may_rule(db, by)? {
                    reject!(Rejection::NotRealmChief);
                }
                self.begin(call)?;
                self.edit_charter(Some(text))
            }
            Called::EditSettings(args) => {
                if !authority::may_rule(db, by)? {
                    reject!(Rejection::NotRealmChief);
                }
                let Ok(set) = settings_set(args) else {
                    reject!(Rejection::SettingsUnfit);
                };
                self.begin(call)?;
                self.edit_settings(set)
            }
            _ => reject!(unsupported(call)),
        }
    }
}

fn settings_set(
    args: EditSettings,
) -> serde_json::Result<EditSettingsSet> {
    let EditSettings {
        model,
        agent_model,
        worker_model,
        effort,
        context_cap,
        newcomers,
        character,
    } = args;
    let mut set = Map::new();
    if let Some(model) = model {
        set.insert("model".into(), model.into());
    }
    if let Some(model) = agent_model {
        set.insert("agentModel".into(), model.into());
    }
    if let Some(model) = worker_model {
        set.insert("workerModel".into(), model.into());
    }
    if let Some(effort) = effort {
        // `none` lets agents think as their model does.
        let effort = match effort.as_str() {
            "none" => Value::Null,
            _ => effort.into(),
        };
        set.insert("effort".into(), effort);
    }
    if let Some(cap) = context_cap {
        set.insert("contextCap".into(), cap.into());
    }
    if let Some(newcomers) = newcomers {
        set.insert("newcomers".into(), newcomers.into());
    }
    if let Some(character) = character {
        set.insert("character".into(), character.into());
    }
    serde_json::from_value(Value::Object(set))
}
