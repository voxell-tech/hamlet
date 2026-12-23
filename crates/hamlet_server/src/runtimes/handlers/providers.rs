//! The messages about credentials and providers: a credential
//! requested and answered once the leases let it through, and a
//! provider's result or event, and what a turn learnt of a
//! provider's limits.

use bevy_app::{App, PostUpdate};
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::system::{Res, ResMut};
use hamlet_protocol::runtime;

use super::FromRuntime;
use crate::FollowUpSystems;
use crate::app::follow_up::keep_or_roll_back_input;
use crate::app::input::{AddHandler, InputOrigin};
use crate::core::Core;
use crate::runtimes::leases::Authority;

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        answer_credentials
            .run_if(is_from_runtime)
            .after(keep_or_roll_back_input)
            .in_set(FollowUpSystems::KeepOrRollBackInput),
    )
    .add_handler::<FromRuntime<runtime::CredentialRequest>, _>(
        credential_request,
    )
    .add_core_handler(
        |core, from, result: runtime::ProviderResult| {
            core.provider_result(Some(from), result)
        },
    )
    .add_core_handler(|core, from, event: runtime::ProviderEvent| {
        core.provider_event(from, event)
    })
    .add_core_handler(
        |core, _: Entity, seen: runtime::LimitsSeen| {
            core.limits_seen(seen)
        },
    );
}

/// Run condition for an input from a runtime.
fn is_from_runtime(origin: Res<InputOrigin>) -> bool {
    matches!(*origin, InputOrigin::Runtime { .. })
}

/// Answers the credentials the leases now let through, after every
/// line of a runtime, failed or not.
fn answer_credentials(mut core: Core) {
    core.answer_credentials();
}

/// A credential requested, answered once the leases let it through.
fn credential_request(
    mut heard: ResMut<
        Messages<FromRuntime<runtime::CredentialRequest>>,
    >,
    mut leases: ResMut<Authority>,
) {
    for FromRuntime { from, message } in heard.drain() {
        leases.request(from, message);
    }
}
