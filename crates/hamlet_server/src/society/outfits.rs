//! What agents and hamlets wear: official assets of the Agent
//! Bazaar's server (H47). The realm checks only an asset's form and
//! fit; what a chief owns is known to the bazaar's server alone, and
//! the window offers only what is owned.

use diesel::prelude::*;
use hamlet_protocol::client::{self as protocol, OutfitSet};
use hamlet_store::ids::{AgentId, HamletId};
use hamlet_store::schema::{hamlet, hamlet_agent};
use serde_json::json;

use super::agents::{self, AgentKind};
use super::hamlet_agents::{self, HamletAgent};
use super::hamlets::Hamlet;
use super::record::{self, Decision, DecisionKind};
use super::rejection::Rejection;
use super::{addresses, authority, hamlets};
use crate::realm::change::{Change, Done, checked, done, reject};

/// The longest asset name, `id@version`, kept.
const LONGEST: usize = 160;

/// A part of an outfit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Skin,
    Mesh,
    Emote,
}

impl Part {
    fn word(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::Mesh => "mesh",
            Self::Emote => "emote",
        }
    }
}

/// Who wears an outfit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Agent,
    Hamlet,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Hamlet => "hamlet",
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Agent => "an agent",
            Self::Hamlet => "a hamlet",
        }
    }
}

impl HamletAgent {
    pub fn outfit(&self) -> protocol::Outfit {
        protocol::Outfit {
            skin: self.skin.clone(),
            mesh: self.mesh.clone(),
            emote: self.emote.clone(),
        }
    }
}

impl Hamlet {
    pub fn outfit(&self) -> protocol::Outfit {
        protocol::Outfit {
            skin: self.skin.clone(),
            mesh: self.mesh.clone(),
            emote: self.emote.clone(),
        }
    }
}

/// Puts on or takes off what `set` names for the living agent `id`
/// of a hamlet. The same outfit again changes nothing.
pub(crate) fn wear_agent(
    cx: &mut Change<'_>,
    id: AgentId,
    set: &OutfitSet,
) -> Done<()> {
    let Some(found) = agents::find(cx.db, id)? else {
        reject!(Rejection::NoOne {
            address: format!("agent#{id}")
        });
    };
    if found.kind != AgentKind::Hamlet {
        let name = addresses::name_of(cx.db, id)?;
        reject!(Rejection::NotWearer { name });
    }
    done!(hamlet_agents::require_living(cx.db, id));
    done!(authority::reaches(cx.db, cx.actor, id));
    let agent = hamlet_agents::get(cx.db, id)?;
    let now = agent.outfit();
    let next = checked!(dressed(Kind::Agent, &now, set));
    if next == now {
        return Ok(Ok(()));
    }
    diesel::update(hamlet_agent::table.find(id))
        .set((
            hamlet_agent::skin.eq(&next.skin),
            hamlet_agent::mesh.eq(&next.mesh),
            hamlet_agent::emote.eq(&next.emote),
        ))
        .execute(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::Dressed, "")
            .hamlet(&agent.hamlet)
            .subject(id)
            .detail(json!(set)),
    )?;
    cx.touched.agents.insert(id);
    Ok(Ok(()))
}

/// Puts on or takes off what `set` names for the houses of the
/// living hamlet `id`. The same outfit again changes nothing.
pub(crate) fn wear_hamlet(
    cx: &mut Change<'_>,
    id: &HamletId,
    set: &OutfitSet,
) -> Done<()> {
    let place = done!(hamlets::living(cx.db, id));
    if !authority::may_govern(cx.db, cx.actor, id)? {
        reject!(Rejection::NotChief {
            hamlet: id.to_string()
        });
    }
    let now = place.outfit();
    let next = checked!(dressed(Kind::Hamlet, &now, set));
    if next == now {
        return Ok(Ok(()));
    }
    diesel::update(hamlet::table.find(id))
        .set((
            hamlet::skin.eq(&next.skin),
            hamlet::mesh.eq(&next.mesh),
            hamlet::emote.eq(&next.emote),
        ))
        .execute(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::Dressed, "")
            .hamlet(id)
            .detail(json!(set)),
    )?;
    Ok(Ok(()))
}

/// `now` with the parts `set` names put on or taken off, each part
/// checked to fit `kind`.
fn dressed(
    kind: Kind,
    now: &protocol::Outfit,
    set: &OutfitSet,
) -> Result<protocol::Outfit, Rejection> {
    let mut next = now.clone();
    for (part, change, worn) in [
        (Part::Skin, &set.skin, &mut next.skin),
        (Part::Mesh, &set.mesh, &mut next.mesh),
        (Part::Emote, &set.emote, &mut next.emote),
    ] {
        let Some(change) = change else { continue };
        if let Some(asset) = change {
            fits(asset, kind, part)?;
        }
        worn.clone_from(change);
    }
    Ok(next)
}

/// Whether `asset` is an official asset's `id@version` whose id,
/// `<kind>-<part>-<name>`, is a `part` for a `kind`.
fn fits(
    asset: &str,
    kind: Kind,
    part: Part,
) -> Result<(), Rejection> {
    let bad = || Rejection::BadAsset {
        asset: asset.into(),
    };
    let (id, version) = asset.split_once('@').ok_or_else(bad)?;
    let named = !id.is_empty()
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
        });
    let versioned = !version.is_empty()
        && version.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b".+-".contains(&b)
        });
    if asset.len() > LONGEST || !named || !versioned {
        return Err(bad());
    }
    let mut words = id.splitn(3, '-');
    match (words.next(), words.next(), words.next()) {
        (Some(k), Some(p), Some(name))
            if k == kind.word()
                && p == part.word()
                && !name.is_empty() =>
        {
            Ok(())
        }
        (Some(_), Some(_), Some(name)) if !name.is_empty() => {
            Err(Rejection::Misfit {
                asset: asset.into(),
                part: part.word().into(),
                wearer: kind.words().into(),
            })
        }
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Realm;

    fn set(
        skin: Option<Option<&str>>,
        emote: Option<Option<&str>>,
    ) -> OutfitSet {
        let own = |part: Option<Option<&str>>| {
            part.map(|asset| asset.map(String::from))
        };
        OutfitSet {
            skin: own(skin),
            mesh: None,
            emote: own(emote),
        }
    }

    #[test]
    fn an_asset_fits_only_the_part_and_wearer_its_id_names() {
        assert_eq!(
            fits("agent-skin-sakura@1.0.0", Kind::Agent, Part::Skin),
            Ok(())
        );
        assert_eq!(
            fits(
                "hamlet-mesh-well-house@2.1.0",
                Kind::Hamlet,
                Part::Mesh
            ),
            Ok(())
        );
        for (asset, kind, part) in [
            ("agent-skin-sakura@1.0.0", Kind::Hamlet, Part::Skin),
            ("agent-skin-sakura@1.0.0", Kind::Agent, Part::Emote),
        ] {
            assert!(matches!(
                fits(asset, kind, part),
                Err(Rejection::Misfit { .. })
            ));
        }
        for asset in [
            "agent-skin-sakura",
            "agent-skin@1.0.0",
            "agent-skin-Sakura@1.0.0",
            "agent-skin-sakura@",
            "agent-skin-sakura@1 0",
            "../agent-skin-x@1.0.0",
        ] {
            assert_eq!(
                fits(asset, Kind::Agent, Part::Skin),
                Err(Rejection::BadAsset {
                    asset: asset.into()
                }),
                "{asset}"
            );
        }
    }

    #[test]
    fn an_outfit_changes_a_part_at_a_time_and_is_kept_in_the_rows() {
        let mut realm = Realm::new();
        let lead = realm.found("docs", "ada");
        let id = lead.agent;
        let skin = "agent-skin-sakura@1.0.0";
        let wave = "agent-emote-wave@1.0.0";
        for change in [
            set(Some(Some(skin)), None),
            set(None, Some(Some(wave))),
            set(None, Some(Some(wave))),
        ] {
            realm.chief(|cx| wear_agent(cx, id, &change)).unwrap();
        }
        let worn = |realm: &mut Realm| {
            hamlet_agents::get(realm.db(), id).unwrap().outfit()
        };
        assert_eq!(
            worn(&mut realm),
            protocol::Outfit {
                skin: Some(skin.into()),
                mesh: None,
                emote: Some(wave.into()),
            }
        );
        // Wearing it again is no decision of the record.
        let kept = record::of_hamlet(realm.db(), &lead.hamlet, 0)
            .unwrap()
            .into_iter()
            .filter(|kept| kept.kind == DecisionKind::Dressed)
            .count();
        assert_eq!(kept, 2);

        realm
            .chief(|cx| {
                wear_agent(cx, id, &set(Some(None), Some(None)))
            })
            .unwrap();
        assert!(worn(&mut realm).is_bare());

        let snow = "hamlet-skin-snow@1.0.0";
        let docs = lead.hamlet.clone();
        realm
            .chief(|cx| {
                wear_hamlet(cx, &docs, &set(Some(Some(snow)), None))
            })
            .unwrap();
        // A robot's skin does not fit a hamlet, and nothing changes.
        let refused = realm.chief(|cx| {
            wear_hamlet(cx, &docs, &set(Some(Some(skin)), None))
        });
        assert!(matches!(refused, Err(Rejection::Misfit { .. })));
        let place = hamlets::get(realm.db(), &docs).unwrap();
        assert_eq!(place.skin.as_deref(), Some(snow));

        // The Hand wears nothing.
        let hand = realm.hand;
        let refused =
            realm.chief(|cx| wear_agent(cx, hand, &set(None, None)));
        assert!(matches!(refused, Err(Rejection::NotWearer { .. })));
    }
}
