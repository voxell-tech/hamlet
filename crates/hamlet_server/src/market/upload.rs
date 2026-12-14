//! A package bought at the bazaar's server, sent in parts by the
//! window and settled once whole.

use anyhow::Result;
use base64::Engine as _;
use bevy_ecs::component::Component;
use hamlet_protocol::client::{
    PACKAGE_BYTES, PACKAGE_PART, ServerMessage, Settle, SettlePart,
};
use hamlet_store::ids::Actor;
use sha2::{Digest, Sha256};

use super::package::Package;
use super::settle;
use crate::clients::check::reply;
use crate::clients::connection::UploadOf;
use crate::core::Core;
use crate::realm::change::Done;
use crate::society::rejection::Rejection;

/// The most packages one connection sends at once.
const MOST_UPLOADS: usize = 4;

/// A package being sent in parts, by the connection it is
/// [`UploadOf`]; it goes when the connection goes, and what it
/// received with it.
#[derive(Component)]
pub(crate) struct SettleUpload {
    /// The name its parts are sent under.
    upload: String,
    settle: Settle,
    bytes: Vec<u8>,
}

impl Core<'_, '_> {
    /// Begins receiving the package `settle` announces; the reply
    /// names the upload its parts are sent under, or says what the
    /// settle came to when the request was answered before.
    pub(crate) fn settle_begin(
        &mut self,
        client: u64,
        settle: Settle,
    ) -> Result<ServerMessage> {
        let id = settle.id.clone();
        let Some(connection) = self.connections.entity(client) else {
            return Ok(reply(&id, Err(Rejection::ConnectionClosing)));
        };
        let chief = self.realm.chief();
        let db = self.realm.store().connection();
        if let Some(kept) = settle::kept(db, chief, &settle)? {
            return Ok(reply(&id, kept));
        }
        let hex = settle
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hex || settle.size == 0 || settle.size > PACKAGE_BYTES {
            return Ok(reply(&id, Err(Rejection::BadSettle)));
        }
        let sending = self
            .uploads
            .settles
            .iter()
            .filter(|(_, of, _)| of.0 == connection)
            .count();
        if sending >= MOST_UPLOADS {
            return Ok(reply(
                &id,
                Err(Rejection::TooManyPackagesSent),
            ));
        }
        let upload = uuid::Uuid::new_v4().simple().to_string();
        self.commands.spawn((
            SettleUpload {
                upload: upload.clone(),
                settle,
                bytes: Vec::new(),
            },
            UploadOf(connection),
        ));
        let mut answer = reply(
            &id,
            Ok::<_, Rejection>(
                "Ready for the package's parts.".into(),
            ),
        );
        if let ServerMessage::Reply(answer) = &mut answer {
            answer.upload = Some(upload);
        }
        Ok(answer)
    }

    /// Takes a part of a package, and settles the package once whole.
    pub(crate) fn settle_part(
        &mut self,
        client: u64,
        part: SettlePart,
    ) -> Result<ServerMessage> {
        let reject =
            |rejection: Rejection| reply(&part.id, Err(rejection));
        let connection = self.connections.entity(client);
        let Some((entity, _, mut sending)) =
            self.uploads.settles.iter_mut().find(
                |(_, of, sending)| {
                    Some(of.0) == connection
                        && sending.upload == part.upload
                },
            )
        else {
            return Ok(reject(Rejection::NoPackageUpload));
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD
            .decode(&part.data)
        else {
            return Ok(reject(Rejection::NotBase64));
        };
        if bytes.len() > PACKAGE_PART {
            return Ok(reject(Rejection::PackagePartTooBig));
        }
        let received = sending.bytes.len() as u64;
        if part.offset != received {
            return Ok(reject(Rejection::PackageContinuesAt {
                received,
            }));
        }
        if received + bytes.len() as u64 > sending.settle.size {
            return Ok(reject(Rejection::PackageLongerThanDeclared));
        }
        sending.bytes.extend(bytes);
        if (sending.bytes.len() as u64) < sending.settle.size {
            return Ok(reply(
                &part.id,
                Ok::<_, Rejection>("Received the part.".into()),
            ));
        }
        let settle = sending.settle.clone();
        let whole = std::mem::take(&mut sending.bytes);
        self.commands.entity(entity).despawn();
        let settled = self.settle_whole(&settle, &whole)?;
        Ok(reply(&part.id, settled))
    }

    /// Settles the package of `bytes` as `settle` announced it, as
    /// the chief asks, once for its request id.
    fn settle_whole(
        &mut self,
        settle: &Settle,
        bytes: &[u8],
    ) -> Done<String> {
        if bytes.len() as u64 != settle.size
            || format!("{:x}", Sha256::digest(bytes)) != settle.sha256
        {
            return Ok(Err(Rejection::PackageMismatch));
        }
        let package = match Package::read(bytes) {
            Ok(package) => package,
            Err(unfit) => {
                return Ok(Err(Rejection::PackageUnreadable {
                    why: unfit.0,
                }));
            }
        };
        let chief = self.realm.chief();
        let tools = self.realm.layout().tools();
        self.attempt(Actor::Chief(chief), |cx, _| {
            settle::settle(cx, settle, &package, &tools)
        })
    }
}
