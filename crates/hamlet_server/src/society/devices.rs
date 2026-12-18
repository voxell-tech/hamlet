//! The devices a chief reaches the server from (S31): each has a name
//! unique among the living, a level and a token of its own, of which
//! only the hash is kept (S33).

use anyhow::Result;
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_protocol::client::{self as protocol, DeviceLevel};
use hamlet_store::Db;
use hamlet_store::ids::{ChiefId, DeviceId};
use hamlet_store::schema::device;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use strum::{Display, EnumString, IntoStaticStr};

use super::names;
use super::record::{self, Decision, DecisionKind};
use super::rejection::Rejection;
use crate::realm::change::{Change, Done, reject};

/// How far a device may go, from least to most.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    AsExpression,
    FromSqlRow,
    IntoStaticStr,
    EnumString,
    Display,
)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
#[diesel(sql_type = Text)]
pub(crate) enum Level {
    View,
    Chat,
    Full,
}
hamlet_store::named_text!(Level);

impl Level {
    pub fn wire(self) -> DeviceLevel {
        match self {
            Self::View => DeviceLevel::View,
            Self::Chat => DeviceLevel::Chat,
            Self::Full => DeviceLevel::Full,
        }
    }

    pub fn of(level: DeviceLevel) -> Self {
        match level {
            DeviceLevel::View => Self::View,
            DeviceLevel::Chat => Self::Chat,
            DeviceLevel::Full => Self::Full,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = device)]
pub(crate) struct Device {
    pub id: DeviceId,
    pub chief: ChiefId,
    pub name: String,
    pub level: Level,
    pub token_hash: String,
    pub paired_at: i64,
    pub last_seen: Option<i64>,
    pub revoked_at: Option<i64>,
    pub local: bool,
}

/// The SHA-256 of `token`, in lowercase hex, which is all of it that
/// is kept.
pub(crate) fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The server's own machine's device, made the first time and
/// holding `token_hash` after, which is the connection token's hash.
pub(crate) fn ensure_local(
    db: &mut Db,
    chief: ChiefId,
    machine: &str,
    token_hash: &str,
    at: i64,
) -> Result<DeviceId> {
    if let Some(found) = device::table
        .filter(device::local.eq(true))
        .select(Device::as_select())
        .first::<Device>(db)
        .optional()?
    {
        if found.token_hash != token_hash {
            diesel::update(device::table.find(found.id))
                .set(device::token_hash.eq(token_hash))
                .execute(db)?;
        }
        return Ok(found.id);
    }
    let name = names::check_name(machine)
        .map(str::to_owned)
        .unwrap_or_else(|_| "This computer".into());
    let name = free_name(db, chief, &name)?;
    Ok(diesel::insert_into(device::table)
        .values((
            device::chief.eq(chief),
            device::name.eq(name),
            device::level.eq(Level::Full),
            device::token_hash.eq(token_hash),
            device::paired_at.eq(at),
            device::local.eq(true),
        ))
        .returning(device::id)
        .get_result(db)?)
}

/// The server's own machine's device.
pub(crate) fn local(db: &mut Db) -> Result<Option<Device>> {
    Ok(device::table
        .filter(device::local.eq(true))
        .select(Device::as_select())
        .first(db)
        .optional()?)
}

/// A new token: 256 random bits in lowercase hex, shown once.
pub(crate) fn new_token() -> Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut random = [0u8; 32];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| anyhow::anyhow!("cannot make a device token"))?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The living device whose token hashes to `token_hash`.
pub(crate) fn by_token(
    db: &mut Db,
    token_hash: &str,
) -> Result<Option<Device>> {
    Ok(device::table
        .filter(device::token_hash.eq(token_hash))
        .filter(device::revoked_at.is_null())
        .select(Device::as_select())
        .first(db)
        .optional()?)
}

/// Whether `token_hash` is the token of a device that was revoked.
pub(crate) fn was_revoked(
    db: &mut Db,
    token_hash: &str,
) -> Result<bool> {
    Ok(device::table
        .filter(device::token_hash.eq(token_hash))
        .filter(device::revoked_at.is_not_null())
        .count()
        .get_result::<i64>(db)?
        > 0)
}

pub(crate) fn get(
    db: &mut Db,
    id: DeviceId,
) -> Result<Option<Device>> {
    Ok(device::table
        .find(id)
        .select(Device::as_select())
        .first(db)
        .optional()?)
}

/// The living devices, the local one first, then as they were
/// paired.
pub(crate) fn living(db: &mut Db) -> Result<Vec<Device>> {
    Ok(device::table
        .filter(device::revoked_at.is_null())
        .order((device::local.desc(), device::id))
        .select(Device::as_select())
        .load(db)?)
}

/// The state's view of the living devices, `online` being those with
/// a connection now.
pub(crate) fn views(
    db: &mut Db,
    online: &std::collections::BTreeSet<DeviceId>,
) -> Result<Vec<protocol::Device>> {
    Ok(living(db)?
        .into_iter()
        .map(|found| protocol::Device {
            id: wire(found.id),
            level: found.level.wire(),
            local: found.local,
            name: found.name,
            online: online.contains(&found.id),
            paired_at: found.paired_at,
            last_seen: found
                .last_seen
                .and_then(|at| u64::try_from(at).ok()),
        })
        .collect())
}

pub(crate) fn wire(id: DeviceId) -> protocol::DeviceId {
    protocol::DeviceId(u64::try_from(id.0).unwrap_or_default())
}

pub(crate) fn from_wire(id: protocol::DeviceId) -> DeviceId {
    DeviceId(i64::try_from(id.0).unwrap_or(i64::MAX))
}

/// `name` if no living device has it, else the first of `name 2`,
/// `name 3`, ... that none has.
pub(crate) fn free_name(
    db: &mut Db,
    chief: ChiefId,
    name: &str,
) -> Result<String> {
    if !is_taken(db, chief, name, None)? {
        return Ok(name.to_owned());
    }
    let base = name
        .rsplit_once(' ')
        .filter(|(_, number)| number.parse::<u32>().is_ok())
        .map_or(name, |(base, _)| base);
    for number in 2.. {
        let next = format!("{base} {number}");
        if !is_taken(db, chief, &next, None)? {
            return Ok(next);
        }
    }
    unreachable!("a number is free")
}

/// Whether a living device other than `except` has `name`, whatever
/// the case.
fn is_taken(
    db: &mut Db,
    chief: ChiefId,
    name: &str,
    except: Option<DeviceId>,
) -> Result<bool> {
    Ok(device::table
        .filter(device::chief.eq(chief))
        .filter(device::revoked_at.is_null())
        .select((device::id, device::name))
        .load::<(DeviceId, String)>(db)?
        .into_iter()
        .any(|(id, kept)| {
            Some(id) != except
                && kept.to_lowercase() == name.to_lowercase()
        }))
}

/// Pairs a new device named `name` at `level` that holds the token
/// of `token_hash`. A name a living device has is rejected with the
/// next free one.
pub(crate) fn pair(
    cx: &mut Change<'_>,
    chief: ChiefId,
    name: &str,
    level: Level,
    token_hash: &str,
) -> Done<Device> {
    let name = match names::check_name(name) {
        Ok(name) => name.to_owned(),
        Err(rejection) => reject!(rejection),
    };
    if is_taken(cx.db, chief, &name, None)? {
        let suggestion = free_name(cx.db, chief, &name)?;
        reject!(Rejection::DeviceNameTaken { name, suggestion });
    }
    let id = diesel::insert_into(device::table)
        .values((
            device::chief.eq(chief),
            device::name.eq(&name),
            device::level.eq(level),
            device::token_hash.eq(token_hash),
            device::paired_at.eq(cx.at),
            device::last_seen.eq(cx.at),
        ))
        .returning(device::id)
        .get_result::<DeviceId>(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::Paired, "").detail(json!({
            "device": id,
            "name": name,
            "level": level.to_string(),
        })),
    )?;
    let found = get(cx.db, id)?.expect("the device was just made");
    Ok(Ok(found))
}

/// Revokes the device `id`: its token stops working. The local one
/// cannot be revoked.
pub(crate) fn revoke(
    cx: &mut Change<'_>,
    id: DeviceId,
) -> Done<Device> {
    let Some(found) =
        get(cx.db, id)?.filter(|d| d.revoked_at.is_none())
    else {
        reject!(Rejection::NoDevice);
    };
    if found.local {
        reject!(Rejection::LocalDevice);
    }
    diesel::update(device::table.find(id))
        .set(device::revoked_at.eq(cx.at))
        .execute(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::Revoked, "").detail(json!({
            "device": id,
            "name": found.name,
        })),
    )?;
    Ok(Ok(found))
}

/// Gives the device `id` the name `name`, unique among the living.
pub(crate) fn rename(
    cx: &mut Change<'_>,
    id: DeviceId,
    name: &str,
) -> Done<Device> {
    let Some(found) =
        get(cx.db, id)?.filter(|d| d.revoked_at.is_none())
    else {
        reject!(Rejection::NoDevice);
    };
    if found.local {
        reject!(Rejection::LocalDevice);
    }
    let name = match names::check_name(name) {
        Ok(name) => name.to_owned(),
        Err(rejection) => reject!(rejection),
    };
    if is_taken(cx.db, found.chief, &name, Some(id))? {
        let suggestion = free_name(cx.db, found.chief, &name)?;
        reject!(Rejection::DeviceNameTaken { name, suggestion });
    }
    diesel::update(device::table.find(id))
        .set(device::name.eq(&name))
        .execute(cx.db)?;
    let renamed = get(cx.db, id)?.expect("the device is there");
    Ok(Ok(renamed))
}

#[cfg(test)]
mod tests;

/// Notes that the device `id` was seen at `at`.
pub(crate) fn touch(
    db: &mut Db,
    id: DeviceId,
    at: i64,
) -> Result<()> {
    diesel::update(device::table.find(id))
        .set(device::last_seen.eq(at))
        .execute(db)?;
    Ok(())
}
