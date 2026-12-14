//! OpenRouter key of Hamlet account, kept in its vault at bazaar's
//! server (`hamlet_protocol::vault`). Window opens vault's data key
//! with password typed. Home owns provider keys: it seals its key
//! with data key for vault, or opens the one vault keeps. Window
//! never sees key itself.

use bevy::app::{App, PreUpdate};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_exists_and_changed;
use bevy::ecs::world::World;
use hamlet_client::messages::Response;
use hamlet_client::outbox::Outbox;
use hamlet_client::realm::Providers;
use hamlet_protocol::client as protocol;
use hamlet_protocol::vault::{DataKey, PasswordKey, Salt};
use reqwest::Method;
use serde::Deserialize;

use super::client::{self, Refusal};
use super::{Answer as MarketAnswer, Market, call, session};
use crate::PanelSystems;

/// Provider whose key account keeps.
const OPENROUTER: &str = "openrouter";

/// Route of vault: salt, locked data key, sealed key.
const VAULT: &str = "/v1/me/vault";

/// Route of sealed OpenRouter key alone.
const SEALED: &str = "/v1/me/vault/openrouter";

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Syncing>().add_systems(
        PreUpdate,
        connected
            .run_if(resource_exists_and_changed::<Providers>)
            .in_set(PanelSystems::Follow),
    );
}

/// What bazaar's server answered about vault, from task that asked
/// to frame.
#[derive(Debug)]
pub(crate) enum Answer {
    /// Vault opened, or made, with password typed.
    Opened(Result<Opened, Refusal>),
    /// Data key locked again with new password.
    Relocked(Result<(), Refusal>),
    /// Home's key, sealed, kept in vault.
    Kept(Result<(), Refusal>),
    /// Vault's key forgotten.
    Dropped(Result<(), Refusal>),
}

/// Vault opened: its data key, and the OpenRouter key it keeps,
/// sealed, if it keeps one.
#[derive(Debug)]
pub(crate) struct Opened {
    data: DataKey,
    sealed: Option<String>,
}

/// Home's requests about account's key while answered, whether home
/// had OpenRouter key when its providers last came, and what waits
/// for providers.
#[derive(Resource, Default)]
pub(crate) struct Syncing {
    sealing: Option<protocol::RequestId>,
    unsealing: Option<protocol::RequestId>,
    had: Option<bool>,
    /// Vault's sealed key, to share once home's providers are known.
    waiting: Option<Option<String>>,
}

/// Vault as bazaar's server keeps it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    salt: String,
    data_key: String,
    openrouter_key: Option<String>,
}

/// Open vault of one signed in with `password`, or make one, then
/// share OpenRouter key between it and home.
pub(crate) fn open(world: &mut World, password: String) {
    let Some(token) = world.resource::<Market>().token() else {
        return;
    };
    call(world, opened(token, password), |opened| {
        MarketAnswer::Vault(Answer::Opened(opened))
    });
}

/// Lock data key again with `password`, made new. Without data key,
/// vault is opened as at sign-in, which makes a new one if old does
/// not open.
pub(crate) fn relock(world: &mut World, password: String) {
    let market = world.resource::<Market>();
    let (Some(token), data) =
        (market.token(), market.data_key.clone())
    else {
        return;
    };
    match data {
        Some(data) => call(
            world,
            async move { keep(&token, password, data).await },
            |kept| MarketAnswer::Vault(Answer::Relocked(kept)),
        ),
        None => call(world, opened(token, password), |opened| {
            MarketAnswer::Vault(Answer::Opened(opened))
        }),
    }
}

/// Forget data key and what waits on home. For sign-out.
pub(crate) fn forget(world: &mut World) {
    world.resource_mut::<Market>().data_key = None;
    *world.resource_mut::<Syncing>() = Syncing::default();
}

/// Whether home has OpenRouter key.
pub(crate) fn home_has_key(world: &World) -> bool {
    world.get_resource::<Providers>().is_some_and(|providers| {
        providers.0.iter().any(|provider| {
            provider.id == OPENROUTER && provider.configured
        })
    })
}

/// Forget the OpenRouter key the account keeps, if anyone is signed
/// in. For a home that forgets its own key, as Settings does;
/// OpenRouter keeps the key working until removed there.
pub(crate) fn drop_key(world: &mut World) {
    if let Some(token) =
        world.get_resource::<Market>().and_then(Market::token)
    {
        call(
            world,
            async move { drop_sealed(&token).await },
            |dropped| MarketAnswer::Vault(Answer::Dropped(dropped)),
        );
    }
}

/// Take in what bazaar's server said.
pub(super) fn answered(world: &mut World, answer: Answer) {
    match answer {
        Answer::Opened(Ok(opened)) => {
            let Some(token) = world.resource::<Market>().token()
            else {
                return;
            };
            world.resource_mut::<Market>().data_key =
                Some(opened.data);
            session::keep(world, Some(&token));
            share(world, opened.sealed);
        }
        Answer::Relocked(Ok(())) => {
            // Password change empties vault: home's key goes in
            // again.
            if home_has_key(world) {
                seal(world);
            }
        }
        Answer::Kept(Ok(())) | Answer::Dropped(Ok(())) => {}
        Answer::Opened(Err(why))
        | Answer::Relocked(Err(why))
        | Answer::Kept(Err(why))
        | Answer::Dropped(Err(why)) => {
            world.resource_mut::<Market>().say(why.words(), true);
        }
    }
}

/// Share OpenRouter key between vault, which keeps `sealed`, and
/// home. Vault's goes to home without one, home's to vault without
/// one. Waits for home's providers: until they come, nothing is known
/// of its keys.
fn share(world: &mut World, sealed: Option<String>) {
    let unknown = world
        .get_resource::<Providers>()
        .is_none_or(|providers| providers.0.is_empty());
    if unknown {
        world.resource_mut::<Syncing>().waiting = Some(sealed);
        return;
    }
    let Some(data) = world.resource::<Market>().data_key.clone()
    else {
        return;
    };
    match (sealed, home_has_key(world)) {
        (Some(sealed), false) => {
            let data_key = data.to_base64();
            let id = world.resource_mut::<Outbox>().send(|id| {
                protocol::ClientMessage::Login(
                    protocol::Login::Unseal {
                        id,
                        unseal: protocol::Unseal { data_key, sealed },
                    },
                )
            });
            world.resource_mut::<Syncing>().unsealing = Some(id);
        }
        (None, true) => seal(world),
        _ => {}
    }
}

/// Ask home to seal its OpenRouter key, for vault.
fn seal(world: &mut World) {
    let Some(data) = world.resource::<Market>().data_key.clone()
    else {
        return;
    };
    let id = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Read(protocol::Read::Sealed {
            data_key: data.to_base64(),
            id,
        })
    });
    world.resource_mut::<Syncing>().sealing = Some(id);
}

/// Follow home's providers: share what waited for them, and send
/// home's key to vault once home has one it did not have, as after
/// CONNECT OPENROUTER.
fn connected(world: &mut World) {
    if world.resource::<Providers>().0.is_empty() {
        return;
    }
    let has = home_has_key(world);
    let had = world.resource_mut::<Syncing>().had.replace(has);
    if let Some(sealed) =
        world.resource_mut::<Syncing>().waiting.take()
    {
        return share(world, sealed);
    }
    let unsealing = world.resource::<Syncing>().unsealing.is_some();
    if had == Some(false) && has && !unsealing {
        seal(world);
    }
}

/// Take in what home says of key it sealed or opened.
pub(super) fn heard(world: &mut World, response: &Response) {
    let mut syncing = world.resource_mut::<Syncing>();
    if syncing.unsealing.as_ref() == Some(&response.to) {
        // Key coming in is not one to send back to vault.
        syncing.unsealing = None;
        syncing.had = Some(true);
        return;
    }
    if syncing.sealing.as_ref() != Some(&response.to) {
        return;
    }
    syncing.sealing = None;
    if let protocol::ServerMessage::Read(
        protocol::ReadResult::Sealed {
            sealed: Some(sealed),
            ..
        },
    ) = &response.message
        && let Some(token) = world.resource::<Market>().token()
    {
        let sealed = sealed.clone();
        call(
            world,
            async move { keep_sealed(&token, &sealed).await },
            |kept| MarketAnswer::Vault(Answer::Kept(kept)),
        );
    }
}

/// Vault's data key and key it keeps, opened with `password`, if it
/// opens.
fn unlock(
    kept: Kept,
    password: &str,
) -> Option<(DataKey, Option<String>)> {
    let salt = Salt::read(&kept.salt).ok()?;
    let data = PasswordKey::derive(password, &salt)
        .unlock(&kept.data_key)
        .ok()?;
    Some((data, kept.openrouter_key))
}

/// Salt (new) and `data` locked with `password`, as vault keeps them.
fn lock(password: &str, data: &DataKey) -> (String, String) {
    let salt = Salt::new();
    let locked = PasswordKey::derive(password, &salt).lock(data);
    (salt.text(), locked)
}

/// Run key work off runtime's threads: Argon2 takes a while on
/// purpose.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work).await.map_err(|why| {
        Refusal::internal(format!(
            "The vault could not be opened: {why}."
        ))
    })
}

/// Open vault with `password`. Vault there is none of is made. One
/// that does not open, as after password was reset, is made again
/// without its key.
async fn opened(
    token: String,
    password: String,
) -> Result<Opened, Refusal> {
    let kept = read_vault(&token).await?;
    let existed = kept.is_some();
    let key = password.clone();
    let found = match kept {
        Some(kept) => blocking(move || unlock(kept, &key)).await?,
        None => None,
    };
    if let Some((data, sealed)) = found {
        return Ok(Opened { data, sealed });
    }
    let data = DataKey::new();
    keep(&token, password, data.clone()).await?;
    if existed {
        drop_sealed(&token).await?;
    }
    Ok(Opened { data, sealed: None })
}

/// `data` locked with `password` and a new salt, kept in vault.
async fn keep(
    token: &str,
    password: String,
    data: DataKey,
) -> Result<(), Refusal> {
    let (salt, data_key) =
        blocking(move || lock(&password, &data)).await?;
    let body = serde_json::json!({"salt": salt, "dataKey": data_key});
    send(token, Method::PUT, VAULT, Some(body)).await?;
    Ok(())
}

/// Vault as kept; none when account has none.
async fn read_vault(token: &str) -> Result<Option<Kept>, Refusal> {
    match send(token, Method::GET, VAULT, None).await {
        Ok(body) => {
            serde_json::from_slice(&body).map(Some).map_err(|why| {
                Refusal::internal(format!(
                    "The vault could not be read: {why}."
                ))
            })
        }
        Err(why) if why.status == Some(404) => Ok(None),
        Err(why) => Err(why),
    }
}

/// `sealed`, home's key, kept in vault.
async fn keep_sealed(
    token: &str,
    sealed: &str,
) -> Result<(), Refusal> {
    let body = serde_json::json!({"sealed": sealed});
    send(token, Method::PUT, SEALED, Some(body)).await?;
    Ok(())
}

/// Vault's sealed key forgotten.
async fn drop_sealed(token: &str) -> Result<(), Refusal> {
    send(token, Method::DELETE, SEALED, None).await?;
    Ok(())
}

/// Body of answer to `method` at `path`, called as `token`, or why
/// not. Same client as every call to bazaar.
async fn send(
    token: &str,
    method: Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<Vec<u8>, Refusal> {
    let mut request = client::http()?
        .request(method, format!("{}{path}", client::server()))
        .bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let answer = client::exchange(request).await?;
    Ok(answer.body)
}

#[cfg(test)]
mod tests {
    use hamlet_protocol::client::ProviderView;

    use super::*;

    fn signed_in(providers: Vec<ProviderView>) -> World {
        let mut world = World::new();
        world.insert_resource(Market::new(client::server()));
        world.init_resource::<Syncing>();
        world.init_resource::<Outbox>();
        world.insert_resource(Providers(providers));
        let mut market = world.resource_mut::<Market>();
        market.token = Some("hms_1".into());
        market.data_key = Some(DataKey::new());
        world
    }

    fn openrouter(configured: bool) -> ProviderView {
        ProviderView {
            configured,
            id: OPENROUTER.into(),
            label: "Connect OpenRouter".into(),
            limits: None,
            methods: Vec::new(),
            name: "OpenRouter".into(),
        }
    }

    #[test]
    fn a_vault_opens_with_its_password_alone() {
        let data = DataKey::new();
        let (salt, data_key) = lock("first password", &data);
        let kept = |openrouter_key: Option<&str>| Kept {
            salt: salt.clone(),
            data_key: data_key.clone(),
            openrouter_key: openrouter_key.map(String::from),
        };
        assert_eq!(
            unlock(kept(Some("v1:c2VhbGVk")), "first password"),
            Some((data.clone(), Some("v1:c2VhbGVk".into())))
        );
        assert_eq!(unlock(kept(None), "second password"), None);
        let mut broken = kept(None);
        broken.salt = "not a salt".into();
        assert_eq!(unlock(broken, "first password"), None);
    }

    #[test]
    fn the_vaults_key_waits_for_the_homes_providers_before_it_is_opened()
     {
        let mut world = signed_in(Vec::new());
        share(&mut world, Some("v1:c2VhbGVk".into()));
        assert!(world.resource::<Outbox>().is_empty());
        // Home has a key of its own already: the vault's stays out.
        world.resource_mut::<Providers>().0 = vec![openrouter(true)];
        connected(&mut world);
        assert!(world.resource::<Outbox>().is_empty());

        let mut world = signed_in(Vec::new());
        share(&mut world, Some("v1:c2VhbGVk".into()));
        world.resource_mut::<Providers>().0 = vec![openrouter(false)];
        connected(&mut world);
        let sent =
            world.resource::<Outbox>().iter().collect::<Vec<_>>();
        assert!(matches!(
            sent[..],
            [protocol::ClientMessage::Login(
                protocol::Login::Unseal { .. }
            )]
        ));
    }

    #[test]
    fn a_failed_answer_is_read_with_the_servers_words() {
        let nested =
            br#"{"error":{"code":"conflict","message":"taken"}}"#;
        let refusal = client::fault(409, nested);
        assert_eq!(refusal.code, "conflict");
        assert_eq!(refusal.words(), "Taken.");
        assert_eq!(
            client::fault(502, b"<html>").words(),
            "The bazaar answered 502."
        );
    }
}
