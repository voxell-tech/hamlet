//! The bazaar's official assets as the app calls their routes: the
//! catalogue, what the chief owns, buying one, and the file of one,
//! whole, in parts or veiled. Written by hand over the one client of
//! [`client`], with the shapes of the server's spec.

use hamlet_realm::wardrobe::{Category, Target};
use reqwest::{RequestBuilder, Url};
use serde::Deserialize;

use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::lot::{Checkout, Paying, Purchase};

/// An asset that agents or hamlets wear, as the catalogue lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asset {
    /// A stable slug, such as `agent-skin-sakura`.
    pub id: String,
    pub target: Target,
    pub category: Category,
    pub title: String,
    pub summary: String,
    pub price_cents: u32,
    pub version: String,
    /// Whether the one signed in owns it; false when nobody is.
    pub owned: bool,
}

/// An asset as the server sends it, where its target and category
/// may be null.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    category: Option<String>,
    title: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    price_cents: u32,
    version: String,
    #[serde(default)]
    owned: bool,
}

#[derive(Deserialize)]
struct Items {
    items: Vec<Item>,
}

impl Item {
    /// The asset, unless it is not worn by anything the app knows.
    fn asset(self) -> Option<Asset> {
        let target = match self.target.as_deref()? {
            "agent" => Target::Agent,
            "hamlet" => Target::Hamlet,
            _ => return None,
        };
        let category = match self.category.as_deref()? {
            "emote" => Category::Emote,
            "skin" => Category::Skin,
            "mesh" => Category::Mesh,
            _ => return None,
        };
        Some(Asset {
            id: self.id,
            target,
            category,
            title: self.title,
            summary: self.summary,
            price_cents: self.price_cents,
            version: self.version,
            owned: self.owned,
        })
    }
}

/// What buying an asset answers.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bought {
    owned: bool,
    #[serde(default)]
    purchase_id: Option<String>,
    #[serde(default)]
    checkout_url: Option<String>,
}

/// Where the purchase of an asset stands.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bill {
    id: String,
    asset_id: String,
    status: String,
}

/// The assets in `body`, `GET /v1/assets` or `GET /v1/me/assets`,
/// less those the app cannot show.
pub(crate) fn assets_of(body: &[u8]) -> Result<Vec<Asset>, Refusal> {
    let items = read::<Items>(body)?.items;
    Ok(items.into_iter().filter_map(Item::asset).collect())
}

/// The assets on sale, of `target` and `category` where they are
/// given, as `token` sees them owned.
pub(crate) async fn assets(
    token: Option<&str>,
    target: Option<Target>,
    category: Option<Category>,
) -> Result<Vec<Asset>, Refusal> {
    let mut query = Vec::new();
    if let Some(target) = target {
        query.push(("target", target_word(target)));
    }
    if let Some(category) = category {
        query.push(("category", category_word(category)));
    }
    let body = get(token, &["v1", "assets"], &query).await?;
    assets_of(&body)
}

/// The assets the one signed in owns, those since unlisted too.
pub(crate) async fn my_assets(
    token: &str,
) -> Result<Vec<Asset>, Refusal> {
    let body = get(Some(token), &["v1", "me", "assets"], &[]).await?;
    assets_of(&body)
}

/// Buys the asset `id`: owned at once when it is free, else a page on
/// Stripe to pay on. Already owned is a `conflict` refusal.
pub(crate) async fn buy_asset(
    token: &str,
    id: &str,
) -> Result<Checkout, Refusal> {
    let url = route(&["v1", "assets", id, "purchase"])?;
    let body =
        send(bearing(client::http()?.post(url), Some(token))).await?;
    let bought = read::<Bought>(&body)?;
    Ok(Checkout {
        owned: bought.owned,
        purchase_id: bought.purchase_id,
        checkout_url: bought.checkout_url,
    })
}

/// Where the purchase `purchase` of an asset stands.
pub(crate) async fn asset_purchase(
    token: &str,
    purchase: &str,
) -> Result<Purchase, Refusal> {
    let body =
        get(Some(token), &["v1", "asset-purchases", purchase], &[])
            .await?;
    let bill = read::<Bill>(&body)?;
    Ok(Purchase {
        id: bill.id,
        listing_id: bill.asset_id,
        status: match bill.status.as_str() {
            "paid" => Paying::Paid,
            "expired" => Paying::Expired,
            _ => Paying::Pending,
        },
    })
}

/// The bytes of the file of the owned asset `id`, `limit` from
/// `offset` on; a part shorter than `limit` is the last.
pub(crate) async fn asset_file(
    token: &str,
    id: &str,
    offset: u64,
    limit: u64,
) -> Result<Vec<u8>, Refusal> {
    let query = [
        ("offset", offset.to_string()),
        ("limit", limit.to_string()),
    ];
    let query = query
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect::<Vec<_>>();
    get(Some(token), &["v1", "assets", id, "file"], &query).await
}

/// The file of the asset `id`, veiled, which anyone may have.
pub(crate) async fn asset_view(id: &str) -> Result<Vec<u8>, Refusal> {
    get(None, &["v1", "assets", id, "view"], &[]).await
}

fn target_word(target: Target) -> &'static str {
    match target {
        Target::Agent => "agent",
        Target::Hamlet => "hamlet",
    }
}

fn category_word(category: Category) -> &'static str {
    match category {
        Category::Emote => "emote",
        Category::Skin => "skin",
        Category::Mesh => "mesh",
    }
}

/// The bytes of a successful answer to `segments` with `query`.
async fn get(
    token: Option<&str>,
    segments: &[&str],
    query: &[(&str, &str)],
) -> Result<Vec<u8>, Refusal> {
    let mut url = route(segments)?;
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query.iter().copied());
    }
    send(bearing(client::http()?.get(url), token)).await
}

/// `request` sent with `token`, where there is one.
fn bearing(
    request: RequestBuilder,
    token: Option<&str>,
) -> RequestBuilder {
    match token {
        Some(token) => request.bearer_auth(token),
        None => request,
    }
}

/// The server followed by `segments`, each escaped as one.
fn route(segments: &[&str]) -> Result<Url, Refusal> {
    let base = client::server();
    let bad = |why: &str| {
        Refusal::new(
            None,
            "bad_request",
            format!("That is not a bazaar address: {why}."),
        )
    };
    if segments
        .iter()
        .any(|segment| matches!(*segment, "" | "." | ".."))
    {
        return Err(bad("an empty part"));
    }
    let mut url = Url::parse(&base)
        .map_err(|why| bad(&format!("the server's, {why}")))?;
    url.path_segments_mut()
        .map_err(|()| bad("the server's"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

fn unreached(why: reqwest::Error) -> Refusal {
    Refusal::new(
        None,
        "unreachable",
        format!(
            "The bazaar could not be reached: {}.",
            why.without_url()
        ),
    )
}

/// The bytes of the answer to `request`, if it was a success.
async fn send(request: RequestBuilder) -> Result<Vec<u8>, Refusal> {
    let answer = request.send().await.map_err(unreached)?;
    let status = answer.status().as_u16();
    let body = answer.bytes().await.map_err(unreached)?;
    match (200..300).contains(&status) {
        true => Ok(body.to_vec()),
        false => Err(fault(status, &body)),
    }
}

/// The refusal an answer of `status` with `body` comes to.
fn fault(status: u16, body: &[u8]) -> Refusal {
    #[derive(Deserialize)]
    struct Told {
        code: String,
        message: String,
    }
    #[derive(Deserialize)]
    struct Nested {
        error: Told,
    }
    let told = serde_json::from_slice::<Nested>(body)
        .map(|nested| nested.error)
        .or_else(|_| serde_json::from_slice::<Told>(body));
    match told {
        Ok(Told { code, message }) => {
            Refusal::new(Some(status), &code, message)
        }
        Err(_) => Refusal::new(
            Some(status),
            "internal",
            format!("The bazaar answered {status}."),
        ),
    }
}

fn read<T: serde::de::DeserializeOwned>(
    body: &[u8],
) -> Result<T, Refusal> {
    serde_json::from_slice(body).map_err(|why| {
        Refusal::new(
            None,
            "internal",
            format!("The bazaar's answer could not be read: {why}."),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_read_as_the_server_sends_it() {
        let body = br#"{"items":[
            {"id":"agent-skin-sakura","target":"agent",
             "category":"skin","title":"Sakura","summary":"Pinks.",
             "priceCents":99,"currency":"usd","version":"1.0.0",
             "owned":true,"updatedAt":"2026-10-01T00:00:00Z"},
            {"id":"loose","target":null,"category":null,
             "title":"Loose","summary":"","priceCents":0,
             "currency":"usd","version":"1.0.0","owned":false,
             "updatedAt":"2026-10-01T00:00:00Z"},
            {"id":"agent-gear-new","target":"agent","category":"gear",
             "title":"New","summary":"","priceCents":0,
             "currency":"usd","version":"1.0.0","owned":false,
             "updatedAt":"2026-10-01T00:00:00Z"}]}"#;
        let all = assets_of(body).unwrap();
        // What has no target or category, or one not known, is left.
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all[0].target, all[0].category, all[0].owned),
            (Target::Agent, Category::Skin, true)
        );
        assert!(assets_of(b"[]").is_err());
    }

    #[test]
    fn an_asset_route_escapes_its_id_and_refuses_dots() {
        let url = route(&["v1", "assets", "a/b c", "file"]).unwrap();
        assert!(url.path().ends_with("/v1/assets/a%2Fb%20c/file"));
        assert!(route(&["v1", "assets", "..", "file"]).is_err());
    }
}
