use hamlet_store::ids::{ChiefId, DeviceId};
use hamlet_store::schema::decision;

use super::*;
use crate::testing::Realm;

fn pair_as(
    realm: &mut Realm,
    name: &str,
    level: Level,
    key: &str,
) -> Result<Device, Rejection> {
    let chief = realm.chief;
    let name = name.to_owned();
    realm.chief(|cx| pair(cx, chief, &name, level, key))
}

fn local_device(realm: &mut Realm) -> DeviceId {
    let chief = realm.chief;
    ensure_local(realm.db(), chief, "Mac", 1).unwrap()
}

#[test]
fn the_local_device_is_made_once_and_holds_no_key() {
    let mut realm = Realm::new();
    let first = local_device(&mut realm);
    let chief: ChiefId = realm.chief;
    let again = ensure_local(realm.db(), chief, "Other", 2).unwrap();
    assert_eq!(first, again);
    let found = local(realm.db()).unwrap().unwrap();
    assert_eq!(found.name, "Mac");
    assert_eq!(found.level, Level::Full);
    assert!(found.local);
    assert_eq!(found.public_key, None);
    assert_eq!(living(realm.db()).unwrap().len(), 1);
}

#[test]
fn a_taken_name_is_refused_with_the_next_free_one() {
    let mut realm = Realm::new();
    local_device(&mut realm);
    pair_as(&mut realm, "iPhone", Level::Chat, "a").unwrap();
    for name in ["iPhone", "iphone"] {
        assert_eq!(
            pair_as(&mut realm, name, Level::View, "b"),
            Err(Rejection::DeviceNameTaken {
                name: name.into(),
                suggestion: format!("{name} 2")
            })
        );
    }
    pair_as(&mut realm, "iPhone 2", Level::View, "b").unwrap();
    let Err(Rejection::DeviceNameTaken { suggestion, .. }) =
        pair_as(&mut realm, "iPhone", Level::View, "c")
    else {
        panic!("taken");
    };
    assert_eq!(suggestion, "iPhone 3");
    assert!(
        pair_as(&mut realm, "Mac", Level::View, "c").is_err(),
        "the local device's name is taken too"
    );
}

#[test]
fn a_device_keeps_its_public_key_and_two_cannot_share_one() {
    let mut realm = Realm::new();
    local_device(&mut realm);
    let key = hamlet_tls::DeviceKey::make().unwrap().public();
    let key = key.to_string();
    let paired =
        pair_as(&mut realm, "iPad", Level::Chat, &key).unwrap();
    assert_eq!(paired.public_key.as_deref(), Some(key.as_str()));
    assert_eq!(
        pair_as(&mut realm, "iPad 2", Level::Chat, &key),
        Err(Rejection::DeviceKeyTaken)
    );
    // The record holds no key, only who and what level.
    let details = decision::table
        .select(decision::detail)
        .load::<Option<String>>(realm.db())
        .unwrap();
    assert!(!details.is_empty());
    assert!(details.iter().flatten().all(|d| !d.contains(&key)));
    // A revoked device's key is free again.
    let id = paired.id;
    realm.chief(|cx| revoke(cx, id)).unwrap();
    pair_as(&mut realm, "iPad", Level::Chat, &key).unwrap();
}

#[test]
fn a_revoked_device_is_refused_and_its_name_is_free_again() {
    let mut realm = Realm::new();
    let local = local_device(&mut realm);
    let paired =
        pair_as(&mut realm, "iPhone", Level::Full, "tok").unwrap();
    let id = paired.id;
    realm.chief(|cx| revoke(cx, id)).unwrap();
    assert!(
        get(realm.db(), id).unwrap().unwrap().revoked_at.is_some()
    );
    assert!(living(realm.db()).unwrap().iter().all(|d| d.id != id));
    assert_eq!(
        realm.chief(|cx| revoke(cx, id)),
        Err(Rejection::NoDevice)
    );
    assert_eq!(
        realm.chief(|cx| revoke(cx, local)),
        Err(Rejection::LocalDevice)
    );
    assert_eq!(
        realm.chief(|cx| rename(cx, local, "Laptop")),
        Err(Rejection::LocalDevice)
    );
    pair_as(&mut realm, "iPhone", Level::View, "new").unwrap();
    let kinds = decision::table
        .select(decision::kind)
        .load::<DecisionKind>(realm.db())
        .unwrap();
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == DecisionKind::Revoked)
            .count(),
        1
    );
}

#[test]
fn a_rename_keeps_names_unique() {
    let mut realm = Realm::new();
    local_device(&mut realm);
    let a = pair_as(&mut realm, "A", Level::View, "a").unwrap().id;
    pair_as(&mut realm, "B", Level::View, "b").unwrap();
    assert_eq!(
        realm.chief(|cx| rename(cx, a, "b")),
        Err(Rejection::DeviceNameTaken {
            name: "b".into(),
            suggestion: "b 2".into()
        })
    );
    // Its own name, in another case, is its own.
    assert_eq!(
        realm.chief(|cx| rename(cx, a, "a")).unwrap().name,
        "a"
    );
}

#[test]
fn the_views_say_who_is_online_and_leave_out_the_revoked() {
    let mut realm = Realm::new();
    let local = local_device(&mut realm);
    let paired =
        pair_as(&mut realm, "iPhone", Level::Chat, "t").unwrap().id;
    let online = std::collections::BTreeSet::from([paired]);
    let views = views(realm.db(), &online).unwrap();
    assert_eq!(views.len(), 2);
    assert!(views[0].local && !views[0].online);
    assert_eq!(views[0].id, wire(local));
    assert_eq!(views[1].level, DeviceLevel::Chat);
    assert!(views[1].online);
    realm.chief(|cx| revoke(cx, paired)).unwrap();
    assert_eq!(views_of(&mut realm), 1);
}

fn views_of(realm: &mut Realm) -> usize {
    views(realm.db(), &Default::default()).unwrap().len()
}

#[test]
fn a_chief_line_stored_before_devices_still_reads_and_stamps_apart() {
    use crate::conversations::marks::{Mark, Stamp};

    let old = r#"{"kind":"hamlet.chief","data":{"chief":"nixon","text":"hi","at":1}}"#;
    let Mark::Chief { chief, device, .. } =
        serde_json::from_str(old).unwrap()
    else {
        panic!("a chief's line");
    };
    assert_eq!(chief, "nixon");
    assert_eq!(device, None);
    let stamped = Mark::Chief {
        chief: "nixon".into(),
        text: "hi".into(),
        at: 1,
        images: Vec::new(),
        files: Vec::new(),
        defer_compaction: false,
        device: Some(Stamp {
            id: 2,
            name: "iPhone".into(),
        }),
    };
    let text = serde_json::to_string(&stamped).unwrap();
    assert!(text.contains(r#""device":{"id":2,"name":"iPhone"}"#));
    assert_eq!(serde_json::from_str::<Mark>(&text).unwrap(), stamped);
    // The chief's own name is untouched by the device.
    assert!(text.contains(r#""chief":"nixon""#));
}
