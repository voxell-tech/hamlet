//! A connection's device: welcoming it, pairing a new one, and what
//! a `full` device asks of the devices (S31 to S34).

use anyhow::Result;
use bevy_log::info;
use hamlet_protocol::Version;
use hamlet_protocol::client::{
    self as protocol, DeviceRequest, Invitation, Paired,
    ServerMessage,
};
use hamlet_store::ids::Actor;

use super::Listening;
use super::check::{fault, reply};
use crate::app::clock;
use crate::core::Core;
use crate::society::devices::{self, Device, Level};

/// The longest the last time a device was seen may be behind, in
/// milliseconds.
const SEEN: i64 = 60_000;

#[cfg(test)]
mod tests;

/// Where an invitation says the server can be reached, best first,
/// and the pin of the key those addresses present.
fn invitation_addresses(
    listening: &Listening,
) -> (Vec<String>, Option<String>) {
    listening.invitation()
}

impl Core<'_, '_> {
    /// Whether the `version` of `client`'s `kind` message fits this
    /// server's; refuses `client` with 4002 when it does not.
    pub(crate) fn is_compatible(
        &mut self,
        client: u64,
        kind: &str,
        version: &Version,
    ) -> bool {
        let ours = protocol::VERSION;
        if ours.is_compatible(version) {
            return true;
        }
        let words = format!(
            "This `{kind}` message does not fit the protocol: `v` \
             {version} is not compatible with {ours}."
        );
        self.connections.refuse(client, &words, 4002);
        false
    }

    /// Welcomes `client` as `device`: tells it which, then the state.
    pub(crate) fn welcome(
        &mut self,
        client: u64,
        device: &Device,
    ) -> Result<()> {
        let at = clock::now();
        if let Some(mut found) = self.connection(client) {
            found.welcomed = true;
            found.device = Some(device.id);
            found.level = device.level;
            found.seen = at;
        }
        devices::touch(
            self.realm.store().connection(),
            device.id,
            at,
        )?;
        info!("device {} ({}) connected", device.id, device.name);
        self.answer(
            client,
            ServerMessage::Welcome(protocol::Welcome {
                device: devices::wire(device.id),
                level: device.level.wire(),
                name: device.name.clone(),
            }),
        )?;
        let state = self.compose()?;
        self.clients.sent_whole(state.clone());
        self.answer(client, ServerMessage::State(state))?;
        // The others see it online.
        self.publish();
        Ok(())
    }

    /// Pairs `client` with the code of `pair`.
    pub(crate) fn pair(
        &mut self,
        client: u64,
        pair: &protocol::Pair,
    ) -> Result<()> {
        let now = clock::now();
        let Some(level) =
            self.clients.pairings.check(&pair.code, now)
        else {
            self.connections.refuse(
                client,
                "That code is wrong, used or expired.",
                4003,
            );
            return Ok(());
        };
        let token = devices::new_token()?;
        let hashed = devices::hash(&token);
        let chief = self.realm.chief();
        let made = self.attempt(Actor::Chief(chief), |cx, _| {
            devices::pair(cx, chief, &pair.name, level, &hashed)
        })?;
        let device = match made {
            Ok(device) => device,
            // The connection stays for another name; the code is not
            // used up.
            Err(refused) => {
                return self.answer(
                    client,
                    fault(None, refused.to_string()),
                );
            }
        };
        self.clients.pairings.consume(&pair.code);
        info!("paired device {} ({})", device.id, device.name);
        self.answer(
            client,
            ServerMessage::Paired(Paired {
                device: devices::wire(device.id),
                level: device.level.wire(),
                name: device.name.clone(),
                token,
            }),
        )?;
        self.welcome(client, &device)
    }

    /// Notes that `client`'s device was seen, at most once a minute.
    pub(crate) fn seen(&mut self, client: u64) -> Result<()> {
        let at = clock::now();
        let Some(mut found) = self.connection(client) else {
            return Ok(());
        };
        let Some(device) = found.device else {
            return Ok(());
        };
        if at - found.seen < SEEN {
            return Ok(());
        }
        found.seen = at;
        devices::touch(self.realm.store().connection(), device, at)
    }

    /// The device `client` is, to stamp its lines with.
    pub(crate) fn stamp(
        &mut self,
        client: u64,
    ) -> Result<Option<crate::conversations::marks::Stamp>> {
        let Some(device) =
            self.connection(client).and_then(|found| found.device)
        else {
            return Ok(None);
        };
        let db = self.realm.store().connection();
        Ok(devices::get(db, device)?.map(|found| {
            crate::conversations::marks::Stamp {
                id: found.id.0,
                name: found.name,
            }
        }))
    }

    /// What a `full` device asks about the devices.
    pub(crate) fn device(
        &mut self,
        client: u64,
        request: DeviceRequest,
    ) -> Result<()> {
        let chief = self.realm.chief();
        match request {
            DeviceRequest::Invite { id, level, .. } => {
                let (code, expires) = self
                    .clients
                    .pairings
                    .invite(Level::of(level), clock::now())?;
                let (addresses, pin) = self
                    .listening
                    .as_deref()
                    .map(invitation_addresses)
                    .unwrap_or_default();
                self.answer(
                    client,
                    ServerMessage::Invitation(Invitation {
                        addresses,
                        code,
                        expires,
                        pin,
                        to: id,
                    }),
                )
            }
            DeviceRequest::Revoke { device, id } => {
                let target = devices::from_wire(device);
                let done = self
                    .attempt(Actor::Chief(chief), |cx, _| {
                        devices::revoke(cx, target)
                    })?;
                let words = done.map(|found| {
                    info!(
                        "revoked device {} ({})",
                        found.id, found.name
                    );
                    self.connections.close_device(
                        target,
                        "This device was revoked.",
                        4005,
                    );
                    self.publish();
                    String::new()
                });
                self.answer(client, reply(&id, words))
            }
            DeviceRequest::Rename { device, id, name } => {
                let target = devices::from_wire(device);
                let done = self
                    .attempt(Actor::Chief(chief), |cx, _| {
                        devices::rename(cx, target, &name)
                    })?;
                let words = done.map(|_| {
                    self.publish();
                    String::new()
                });
                self.answer(client, reply(&id, words))
            }
        }
    }
}
