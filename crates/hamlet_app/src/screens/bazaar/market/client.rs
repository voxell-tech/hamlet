//! The bazaar's server as the app calls it: each route it uses, as an
//! async function that gives what the server answered or why it did
//! not. The session token is passed to each call that sends it, as a
//! bearer header.

use std::sync::OnceLock;
use std::time::Duration;

use hamlet_bazaar_client as api;
use reqwest::header::CONTENT_TYPE;
use reqwest::{RequestBuilder, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::bazaar::market::lot::{
    Check, Checkout, Detail, Draft, Lot, Me, Owned, Page, Payouts,
    Purchase, Release, Selling, Signed, Sold, Terms, User,
};

/// The server's address where `HAMLET_BAZAAR_URL` does not say.
pub(crate) const DEFAULT_SERVER: &str = "http://localhost:8787";

/// The variable of the environment that names the server.
pub(crate) const SERVER_VARIABLE: &str = "HAMLET_BAZAAR_URL";

/// The most listings asked for at once.
pub(crate) const PAGE: u32 = 100;

/// The longest any call is waited for, a package's too.
const PATIENCE: Duration = Duration::from_secs(120);

/// The pictures a cover can be.
const COVERS: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// The server named by `variable`, or the one by default.
pub(crate) fn server_of(variable: Option<String>) -> String {
    variable
        .map(|url| url.trim().trim_end_matches('/').to_string())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| DEFAULT_SERVER.to_string())
}

/// The server the app calls.
pub(crate) fn server() -> String {
    server_of(std::env::var(SERVER_VARIABLE).ok())
}

/// Why the server did not do what it was asked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Refusal {
    /// The status it answered, `None` when it was not reached.
    pub status: Option<u16>,
    /// The server's code for it, such as `payouts_required` or
    /// `conflict`; `unreachable` when it was not reached.
    pub code: String,
    pub message: String,
}

impl Refusal {
    pub fn new(
        status: Option<u16>,
        code: &str,
        message: String,
    ) -> Self {
        Refusal {
            status,
            code: code.into(),
            message,
        }
    }

    /// The token was refused: the one signed in is not.
    pub fn signed_out(&self) -> bool {
        self.status == Some(401)
    }

    /// It may go another way when asked again: the server was not
    /// reached, or failed on its side, as it does while it restarts.
    pub fn passing(&self) -> bool {
        match self.status {
            None => self.code == "unreachable",
            Some(status) => status >= 500,
        }
    }

    /// In words for the chief: what the server said, or, for a code
    /// that is the chief's to act on, what to do about it.
    pub fn words(&self) -> String {
        explain(&self.code, &self.message)
    }

    pub fn unreached(why: impl std::fmt::Display) -> Self {
        Refusal::new(
            None,
            "unreachable",
            format!("The bazaar could not be reached: {why}."),
        )
    }

    pub fn internal(message: String) -> Self {
        Refusal::new(None, "internal", message)
    }

    fn bad(message: String) -> Self {
        Refusal::new(None, "bad_request", message)
    }
}

/// The one client every call goes through; it keeps its connections.
pub(crate) fn http() -> Result<reqwest::Client, Refusal> {
    static HTTP: OnceLock<Result<reqwest::Client, String>> =
        OnceLock::new();
    HTTP.get_or_init(|| {
        // TLS runs on ring, installed once for the process.
        let _ = rustls::crypto::ring::default_provider()
            .install_default();
        reqwest::Client::builder()
            .timeout(PATIENCE)
            .connect_timeout(Duration::from_secs(15))
            .user_agent(concat!("Hamlet/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|why| why.without_url().to_string())
    })
    .clone()
    .map_err(|why| {
        Refusal::internal(format!(
            "The bazaar's client could not be made: {why}."
        ))
    })
}

/// The generated client, calling as `token` where there is one.
fn caller(token: Option<&str>) -> Result<api::BazaarApi, Refusal> {
    let caller = api::BazaarApi::with_client(server(), http()?)
        .map_err(|why| {
            Refusal::bad(format!(
                "The bazaar's address is not one: {why:#}."
            ))
        })?;
    Ok(match token {
        Some(token) => caller.with_bearer_auth(token),
        None => caller,
    })
}

/// The ways a failed answer says what went wrong.
trait Fault {
    /// The code and the message.
    fn parts(self) -> (String, String);
}

impl Fault for api::ErrorResponse {
    fn parts(self) -> (String, String) {
        (self.error.code, self.error.message)
    }
}

impl Fault for api::Error {
    fn parts(self) -> (String, String) {
        (self.code, self.message)
    }
}

impl Fault for () {
    fn parts(self) -> (String, String) {
        (String::new(), String::new())
    }
}

/// What a generated call gave, or why it gave none.
async fn value<T, F: Fault>(
    answer: anyhow::Result<api::ApiResponse<T, F>>,
) -> Result<T, Refusal> {
    use api::ApiResponse as A;
    let (status, failure) = match answer {
        Err(why) => return Err(lost(why)),
        Ok(
            A::Ok(value)
            | A::Created(value)
            | A::PartialContent(value),
        ) => {
            return Ok(value);
        }
        Ok(A::BadRequest(failure)) => (400, failure),
        Ok(A::Unauthorized(failure)) => (401, failure),
        Ok(A::Forbidden(failure)) => (403, failure),
        Ok(A::NotFound(failure)) => (404, failure),
        Ok(A::Conflict(failure)) => (409, failure),
        Ok(A::ContentTooLarge(failure)) => (413, failure),
        Ok(A::TooManyRequests(failure)) => (429, failure),
        Ok(A::BadGateway(failure)) => (502, failure),
        Ok(A::Other(answer)) => {
            let status = answer.status().as_u16();
            return Err(match answer.bytes().await {
                Ok(body) => fault(status, &body),
                Err(why) => Refusal::unreached(why.without_url()),
            });
        }
    };
    let (code, message) = failure.parts();
    Err(Refusal::new(Some(status), &code, sentence(&message)))
}

/// Why a generated call failed before the server answered.
fn lost(why: anyhow::Error) -> Refusal {
    match why.downcast::<reqwest::Error>() {
        Ok(why) => Refusal::unreached(why.without_url()),
        Err(why) if why.to_string() == "parameter validation" => {
            Refusal::bad(format!(
                "The bazaar would not take it: {why:#}."
            ))
        }
        Err(why) => Refusal::internal(format!(
            "The bazaar's answer could not be read: {why:#}."
        )),
    }
}

/// The refusal a failed answer of `status` with `body` comes to.
pub(crate) fn fault(status: u16, body: &[u8]) -> Refusal {
    #[derive(Deserialize)]
    struct Nested {
        error: Plain,
    }
    #[derive(Deserialize)]
    struct Plain {
        code: String,
        message: String,
    }
    let plain = serde_json::from_slice::<Nested>(body)
        .map(|nested| nested.error)
        .or_else(|_| serde_json::from_slice::<Plain>(body));
    match plain {
        Ok(Plain { code, message }) => {
            Refusal::new(Some(status), &code, sentence(&message))
        }
        Err(_) => Refusal::new(
            Some(status),
            "internal",
            format!("The bazaar answered {status}."),
        ),
    }
}

/// `message` begun with a capital and ended with a stop.
fn sentence(message: &str) -> String {
    let mut chars = message.trim().chars();
    let mut out = match chars.next() {
        Some(first) => {
            first.to_uppercase().chain(chars).collect::<String>()
        }
        None => return "The bazaar refused.".into(),
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// The bytes of a successful answer to `request`.
async fn bytes(request: RequestBuilder) -> Result<Vec<u8>, Refusal> {
    let answer = request
        .send()
        .await
        .map_err(|why| Refusal::unreached(why.without_url()))?;
    let status = answer.status().as_u16();
    let body = answer
        .bytes()
        .await
        .map_err(|why| Refusal::unreached(why.without_url()))?;
    if (200..300).contains(&status) {
        Ok(body.to_vec())
    } else {
        Err(fault(status, &body))
    }
}

/// What a hand-made call answered.
pub(crate) struct Heard {
    /// The session token signed, from the `set-auth-token` header.
    pub signed: Option<String>,
    pub body: Vec<u8>,
}

/// `request` sent, and what a successful answer to it was.
pub(crate) async fn exchange(
    request: RequestBuilder,
) -> Result<Heard, Refusal> {
    let answer = request
        .send()
        .await
        .map_err(|why| Refusal::unreached(why.without_url()))?;
    let status = answer.status().as_u16();
    let signed = answer
        .headers()
        .get("set-auth-token")
        .and_then(|signed| signed.to_str().ok())
        .filter(|signed| !signed.is_empty())
        .map(str::to_owned);
    let body = answer
        .bytes()
        .await
        .map_err(|why| Refusal::unreached(why.without_url()))?;
    if (200..300).contains(&status) {
        Ok(Heard {
            signed,
            body: body.to_vec(),
        })
    } else {
        Err(fault(status, &body))
    }
}

/// `body` posted to `segments` of the server, as `token` where there
/// is one.
async fn post(
    token: Option<&str>,
    segments: &[&str],
    body: &Value,
) -> Result<Heard, Refusal> {
    let url = route(&server(), segments)?;
    exchange(bearing(http()?.post(url).json(body), token)).await
}

/// The JSON in `body`, as the `T` the server answers.
fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, Refusal> {
    serde_json::from_slice(body).map_err(|why| {
        Refusal::internal(format!(
            "The bazaar's answer could not be read: {why}."
        ))
    })
}

/// What a refusal of the server says to the chief: its own words,
/// but where its code is one the chief can act on, what to do.
fn explain(code: &str, message: &str) -> String {
    let words = match code {
        "INVALID_EMAIL_OR_PASSWORD" => {
            "The email or the password is wrong."
        }
        "INVALID_PASSWORD" => "The password is wrong.",
        "EMAIL_NOT_VERIFIED" => "Your email is not verified yet.",
        "USER_ALREADY_EXISTS"
        | "USER_ALREADY_EXISTS_USE_ANOTHER_EMAIL" => {
            "There is an account with that email already."
        }
        "USERNAME_IS_ALREADY_TAKEN" => {
            "That username is taken. Choose another."
        }
        "INVALID_USERNAME" | "USERNAME_TOO_SHORT"
        | "USERNAME_TOO_LONG" => {
            "Use 3 to 24 lowercase letters, digits, - or _."
        }
        "PASSWORD_TOO_SHORT" => {
            "Make the password at least 10 characters."
        }
        "INVALID_OTP" => "That code is not the one sent. Check it.",
        "OTP_EXPIRED" => "That code has run out. Ask for a new one.",
        "TOO_MANY_ATTEMPTS" => {
            "Too many wrong codes. Ask for a new one."
        }
        "payouts_required" => {
            "This needs payouts that can take payments, and they are \
             not set up. A seller sets them up from the seller's \
             desk."
        }
        "email_unverified" => {
            "Verify your email before you sell: sign out, sign in \
             again and type the code we send to it."
        }
        "account_too_new" => {
            // The message ends with the day and time, as
            // 2026-11-03T12:00:00.000Z.
            let from = message
                .split_whitespace()
                .find(|word| word.get(10..11) == Some("T"))
                .and_then(|word| word.get(..10));
            let mut words = "Your account needs to be 7 days old \
                             before you can sell."
                .to_string();
            if let Some(from) = from {
                words
                    .push_str(&format!(" You can sell from {from}."));
            }
            return words;
        }
        "too_many_submissions" => {
            "You can send 3 listings or versions a day. Try again \
             tomorrow."
        }
        "too_many_pending" => {
            "Two of yours are being checked. Send this once one of \
             them is done."
        }
        _ => return message.to_string(),
    };
    words.to_string()
}

/// `base` followed by `segments`, each escaped as one.
fn route(base: &str, segments: &[&str]) -> Result<Url, Refusal> {
    if segments
        .iter()
        .any(|segment| matches!(*segment, "" | "." | ".."))
    {
        return Err(Refusal::bad(
            "That is not a bazaar address.".into(),
        ));
    }
    let mut url = Url::parse(base).map_err(|why| {
        Refusal::bad(format!(
            "The bazaar's address is not one: {why}."
        ))
    })?;
    url.path_segments_mut()
        .map_err(|()| {
            Refusal::bad("The bazaar's address is not one.".into())
        })?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// The address of `path`, which the server gave relative to itself
/// and may hold a query; never one on another host.
fn picture_url(base: &str, path: &str) -> Result<Url, Refusal> {
    let url = Url::parse(&format!("{base}{path}")).ok();
    let home = Url::parse(base).ok();
    match (url, home) {
        (Some(url), Some(home))
            if path.starts_with('/')
                && url.origin() == home.origin() =>
        {
            Ok(url)
        }
        _ => Err(Refusal::bad(
            "That picture is not at the bazaar.".into(),
        )),
    }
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

/// The details of `draft`, as the server takes them.
fn details(draft: &Draft) -> api::UpdateDetailsRequest {
    api::UpdateDetailsRequest {
        title: Some(draft.title.clone()),
        summary: Some(draft.summary.clone()),
        description: Some(draft.description.clone()),
        tags: Some(draft.tags.clone()),
        price_cents: Some(i64::from(draft.price_cents)),
    }
}

/// The package in `bytes`, the JSON the home packed, as the server
/// takes it.
fn package_of(bytes: &[u8]) -> Result<api::Package, Refusal> {
    #[derive(Deserialize)]
    struct Head {
        kind: String,
    }
    let bad = |why: serde_json::Error| {
        Refusal::bad(format!(
            "The package is not one the bazaar takes: {why}."
        ))
    };
    let head = serde_json::from_slice::<Head>(bytes).map_err(bad)?;
    // Each kind is read as its own, as the first that fits would be
    // the agent's.
    let mut package = match head.kind.as_str() {
        "agent" => api::Package::Object(
            serde_json::from_slice(bytes).map_err(bad)?,
        ),
        "hamlet" => api::Package::Object2(
            serde_json::from_slice(bytes).map_err(bad)?,
        ),
        "plugin" => api::Package::Object3(
            serde_json::from_slice(bytes).map_err(bad)?,
        ),
        kind => {
            return Err(Refusal::bad(format!(
                "The package is of a kind, {kind}, the bazaar does \
                 not take."
            )));
        }
    };
    let lists = match &mut package {
        api::Package::Object(agent) => vec![&mut agent.agent.files],
        api::Package::Object2(hamlet) => {
            let mut lists = vec![&mut hamlet.hamlet.mayor.files];
            lists.extend(
                hamlet.hamlet.agents.iter_mut().map(|a| &mut a.files),
            );
            lists
        }
        api::Package::Object3(tools) => tools
            .plugin
            .tools
            .iter_mut()
            .map(|tool| &mut tool.files)
            .collect::<Vec<_>>(),
    };
    // The server takes no null where a file says whether it runs.
    for file in lists.into_iter().flatten() {
        file.executable.get_or_insert(false);
    }
    Ok(package)
}

/// A page of the listings on the shelves, of every kind, from
/// `offset` on.
pub(crate) async fn listings(
    offset: u32,
) -> Result<Page<Lot>, Refusal> {
    let query = api::ListListingsRequestQuery {
        limit: Some(i64::from(PAGE)),
        offset: Some(i64::from(offset)),
        ..Default::default()
    };
    let page = value(
        caller(None)?
            .list_listings(api::ListListingsRequest { query })
            .await,
    )
    .await?;
    Ok(Page {
        total: u32::try_from(page.total).unwrap_or(0),
        items: page.items.into_iter().map(Lot::from).collect(),
    })
}

/// A listing on its own page, as the one signed in sees it.
pub(crate) async fn detail(
    token: Option<&str>,
    id: &str,
) -> Result<Detail, Refusal> {
    let request = api::GetListingRequest {
        path: api::GetListingRequestPath { id: id.into() },
    };
    let page =
        value(caller(token)?.get_listing(request).await).await?;
    Ok(page.into())
}

/// Signs in with an email and its password.
pub(crate) async fn sign_in(
    email: &str,
    password: &str,
) -> Result<Signed, Refusal> {
    let request = api::SignInRequestParams {
        body: api::SignInRequest {
            email: email.into(),
            password: password.into(),
        },
    };
    let answer = value(caller(None)?.sign_in(request).await).await?;
    // The header's token is signed, which any Better Auth setup
    // takes.
    let token = answer
        .headers
        .set_auth_token
        .filter(|token| !token.is_empty())
        .unwrap_or(answer.body.token);
    Ok(Signed {
        token,
        user: answer.body.user.into(),
    })
}

/// Ends the session of `token`.
pub(crate) async fn sign_out(token: &str) -> Result<(), Refusal> {
    value(caller(Some(token))?.sign_out(api::SignOutRequest {}).await)
        .await
        .map(drop)
}

// The account routes below are written by hand: the generated client
// has only the sign-in ones. They follow openapi.json.

/// Makes an account, which has no session until the 6-digit code
/// sent to `email` is given to [`verify`].
pub(crate) async fn sign_up(
    email: &str,
    password: &str,
    username: &str,
) -> Result<User, Refusal> {
    #[derive(Deserialize)]
    struct Made {
        user: api::AuthUser,
    }
    let body = json!({
        "email": email,
        "password": password,
        "name": username,
        "username": username,
    });
    let path = ["api", "auth", "sign-up", "email"];
    let heard = post(None, &path, &body).await?;
    Ok(read::<Made>(&heard.body)?.user.into())
}

/// Verifies `email` with the `code` sent to it, which signs in.
pub(crate) async fn verify(
    email: &str,
    code: &str,
) -> Result<Signed, Refusal> {
    #[derive(Deserialize)]
    struct Verified {
        token: String,
        user: api::AuthUser,
    }
    let body = json!({ "email": email, "otp": code });
    let path = ["api", "auth", "email-otp", "verify-email"];
    let heard = post(None, &path, &body).await?;
    let verified = read::<Verified>(&heard.body)?;
    Ok(Signed {
        token: heard.signed.unwrap_or(verified.token),
        user: verified.user.into(),
    })
}

/// Sends a new code to verify `email` with.
pub(crate) async fn resend(email: &str) -> Result<(), Refusal> {
    let body =
        json!({ "email": email, "type": "email-verification" });
    let path = ["api", "auth", "email-otp", "send-verification-otp"];
    post(None, &path, &body).await.map(drop)
}

/// Sends a code to `email`, if it has an account, to choose a new
/// password with. The answer is the same where it has none.
pub(crate) async fn forgot(email: &str) -> Result<(), Refusal> {
    let body = json!({ "email": email });
    let path = ["api", "auth", "email-otp", "request-password-reset"];
    post(None, &path, &body).await.map(drop)
}

/// Chooses `password` for the account of `email`, with the `code`
/// sent to it. Every session of the account ends.
pub(crate) async fn reset(
    email: &str,
    code: &str,
    password: &str,
) -> Result<(), Refusal> {
    let body =
        json!({ "email": email, "otp": code, "password": password });
    let path = ["api", "auth", "email-otp", "reset-password"];
    post(None, &path, &body).await.map(drop)
}

/// Changes the username of the one signed in.
pub(crate) async fn rename(
    token: &str,
    username: &str,
) -> Result<(), Refusal> {
    let body = json!({ "username": username });
    let path = ["api", "auth", "update-user"];
    post(Some(token), &path, &body).await.map(drop)
}

/// Changes the password of the one signed in; gives the new token
/// where the server made one.
pub(crate) async fn change_password(
    token: &str,
    current: &str,
    fresh: &str,
) -> Result<Option<String>, Refusal> {
    #[derive(Deserialize)]
    struct Changed {
        token: Option<String>,
    }
    let body =
        json!({ "currentPassword": current, "newPassword": fresh });
    let path = ["api", "auth", "change-password"];
    let heard = post(Some(token), &path, &body).await?;
    let changed = read::<Changed>(&heard.body)?;
    Ok(heard.signed.or(changed.token))
}

/// The seller terms now in force.
pub(crate) async fn seller_terms() -> Result<Terms, Refusal> {
    #[derive(Deserialize)]
    struct Wire {
        version: String,
        text: String,
    }
    let url = route(&server(), &["v1", "seller-terms"])?;
    let heard = exchange(http()?.get(url)).await?;
    let wire = read::<Wire>(&heard.body)?;
    Ok(Terms {
        version: wire.version,
        text: wire.text,
    })
}

/// Agrees, as the one signed in, to the seller terms of `version`,
/// which must be the one in force.
pub(crate) async fn agree(
    token: &str,
    version: &str,
) -> Result<(), Refusal> {
    let body = json!({ "version": version });
    let path = ["v1", "me", "seller-terms"];
    post(Some(token), &path, &body).await.map(drop)
}

/// Where Stripe stands with paying the one signed in, asked of
/// Stripe each time.
pub(crate) async fn payouts_state(
    token: &str,
) -> Result<Payouts, Refusal> {
    let url = route(&server(), &["v1", "me", "payouts"])?;
    let request = bearing(http()?.get(url), Some(token));
    let heard = exchange(request).await?;
    Ok(read::<api::Payouts>(&heard.body)?.into())
}

/// A page on Stripe, as an address, where the one signed in sets up
/// how they are paid.
pub(crate) async fn payouts_link(
    token: &str,
) -> Result<String, Refusal> {
    #[derive(Deserialize)]
    struct Link {
        url: String,
    }
    let url = route(&server(), &["v1", "me", "payouts"])?;
    let request = bearing(http()?.post(url), Some(token));
    let heard = exchange(request).await?;
    Ok(read::<Link>(&heard.body)?.url)
}

/// The one signed in.
pub(crate) async fn me(token: &str) -> Result<Me, Refusal> {
    let profile = value(
        caller(Some(token))?.get_me(api::GetMeRequest {}).await,
    )
    .await?;
    Ok(profile.into())
}

/// Everything the one signed in owns.
pub(crate) async fn library(
    token: &str,
) -> Result<Vec<Owned>, Refusal> {
    let library = value(
        caller(Some(token))?
            .get_library(api::GetLibraryRequest {})
            .await,
    )
    .await?;
    Ok(library.items.into_iter().map(Owned::from).collect())
}

/// The listings of the one signed in, in every state.
pub(crate) async fn mine(token: &str) -> Result<Vec<Sold>, Refusal> {
    let mine = value(
        caller(Some(token))?
            .list_my_listings(api::ListMyListingsRequest {})
            .await,
    )
    .await?;
    Ok(mine.items.into_iter().map(Sold::from).collect())
}

/// What the bazaar lets be sold.
pub(crate) async fn selling() -> Result<Selling, Refusal> {
    let config = value(
        caller(None)?
            .get_sell_config(api::GetSellConfigRequest {})
            .await,
    )
    .await?;
    Ok(config.into())
}

/// Buys a listing: owned at once when it is free, or a page on
/// Stripe to pay on.
pub(crate) async fn purchase(
    token: &str,
    id: &str,
) -> Result<Checkout, Refusal> {
    let request = api::PurchaseListingRequest {
        path: api::PurchaseListingRequestPath { id: id.into() },
    };
    let bought =
        value(caller(Some(token))?.purchase_listing(request).await)
            .await?;
    Ok(bought.into())
}

/// Where a purchase stands.
pub(crate) async fn purchase_state(
    token: &str,
    purchase: &str,
) -> Result<Purchase, Refusal> {
    let request = api::GetPurchaseRequest {
        path: api::GetPurchaseRequestPath {
            id: purchase.into(),
        },
    };
    let purchase =
        value(caller(Some(token))?.get_purchase(request).await)
            .await?;
    Ok(purchase.into())
}

/// The package of `version` of a listing, whole, as the server stored
/// it.
pub(crate) async fn package(
    token: &str,
    id: &str,
    version: &str,
) -> Result<Vec<u8>, Refusal> {
    let url = route(
        &server(),
        &["v1", "listings", id, "versions", version, "package"],
    )?;
    bytes(bearing(http()?.get(url), Some(token))).await
}

/// The picture at `path`, an address on the server that may hold a
/// query of its own.
pub(crate) async fn picture(
    token: Option<&str>,
    path: &str,
) -> Result<Vec<u8>, Refusal> {
    let url = picture_url(&server(), path)?;
    bytes(bearing(http()?.get(url), token)).await
}

/// Puts up a listing, not yet on the shelves and with no version.
pub(crate) async fn create(
    token: &str,
    draft: &Draft,
) -> Result<Lot, Refusal> {
    let request = api::CreateListingRequestParams {
        body: api::CreateListingRequest {
            kind: draft.kind.into(),
            title: draft.title.clone(),
            summary: Some(draft.summary.clone()),
            description: Some(draft.description.clone()),
            tags: Some(draft.tags.clone()),
            price_cents: Some(i64::from(draft.price_cents)),
            package: None,
        },
    };
    let listing =
        value(caller(Some(token))?.create_listing(request).await)
            .await?;
    Ok(listing.into())
}

/// Changes the words, price and tags of a listing that has no version
/// or whose newest is a draft; any other takes them with a new
/// version, by [`release`].
pub(crate) async fn change(
    token: &str,
    id: &str,
    draft: &Draft,
) -> Result<Lot, Refusal> {
    let request = api::UpdateListingRequest {
        path: api::UpdateListingRequestPath { id: id.into() },
        body: details(draft),
    };
    let listing =
        value(caller(Some(token))?.update_listing(request).await)
            .await?;
    Ok(listing.into())
}

/// Sets the cover of a listing's newest version, `bytes` of a picture
/// of type `mime`.
pub(crate) async fn cover(
    token: &str,
    id: &str,
    data: Vec<u8>,
    mime: &str,
) -> Result<(), Refusal> {
    if !COVERS.contains(&mime) {
        return Err(Refusal::bad(
            "A cover is a PNG, JPEG or WebP picture.".into(),
        ));
    }
    let url = route(&server(), &["v1", "listings", id, "cover"])?;
    let request =
        http()?.put(url).header(CONTENT_TYPE, mime).body(data);
    bytes(bearing(request, Some(token))).await.map(drop)
}

/// Uploads `package`, the bytes of its JSON as the home packed it, as
/// a draft version of a listing: the number `version`, or the next
/// where there is none, with the words of `draft` where there is one.
pub(crate) async fn release(
    token: &str,
    id: &str,
    version: Option<&str>,
    draft: Option<&Draft>,
    package: &[u8],
) -> Result<Release, Refusal> {
    let request = api::CreateVersionRequestParams {
        path: api::CreateVersionRequestParamsPath { id: id.into() },
        body: api::CreateVersionRequest {
            version: version.map(str::to_owned),
            details: draft.map(details),
            upload: None,
            parts: None,
            package: Some(package_of(package)?),
        },
    };
    let made =
        value(caller(Some(token))?.create_version(request).await)
            .await?;
    Ok(made.into())
}

/// Publishes the newest version of a listing, unverified, and puts
/// the listing on the shelves; an unlisted listing with a live
/// version is put back.
pub(crate) async fn publish(
    token: &str,
    id: &str,
) -> Result<Lot, Refusal> {
    let request = api::PublishListingRequest {
        path: api::PublishListingRequestPath { id: id.into() },
    };
    let listing =
        value(caller(Some(token))?.publish_listing(request).await)
            .await?;
    Ok(listing.into())
}

/// Publishes a draft version of a listing, unverified.
pub(crate) async fn publish_version(
    token: &str,
    id: &str,
    version: &str,
) -> Result<Release, Refusal> {
    let request = api::PublishVersionRequest {
        path: api::PublishVersionRequestPath {
            id: id.into(),
            version: version.into(),
        },
    };
    let published =
        value(caller(Some(token))?.publish_version(request).await)
            .await?;
    Ok(published.into())
}

/// Takes a listing off the shelves. Its owners keep it.
pub(crate) async fn unlist(
    token: &str,
    id: &str,
) -> Result<Lot, Refusal> {
    let request = api::UnlistListingRequest {
        path: api::UnlistListingRequestPath { id: id.into() },
    };
    let listing =
        value(caller(Some(token))?.unlist_listing(request).await)
            .await?;
    Ok(listing.into())
}

// The two routes below are written by hand, as the account routes
// are, and follow openapi.json.

/// Asks a person at the bazaar to look again at `version` of a
/// listing, which the checks rejected: the version's checks now.
pub(crate) async fn ask_human(
    token: &str,
    id: &str,
    version: &str,
) -> Result<Check, Refusal> {
    let path =
        ["v1", "listings", id, "versions", version, "human-review"];
    let heard = post(Some(token), &path, &json!({})).await?;
    Ok(read::<api::Check>(&heard.body)?.into())
}

/// Tells the bazaar, with `reason`, what is wrong with a listing
/// someone else sells. A listing is reported once by each chief.
pub(crate) async fn report(
    token: &str,
    id: &str,
    reason: &str,
) -> Result<(), Refusal> {
    let body = json!({ "reason": reason });
    let path = ["v1", "listings", id, "report"];
    post(Some(token), &path, &body).await.map(drop)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_server_is_the_variable_or_the_default() {
        assert_eq!(server_of(None), DEFAULT_SERVER);
        assert_eq!(server_of(Some("  ".into())), DEFAULT_SERVER);
        assert_eq!(
            server_of(Some(" https://bazaar.test/ ".into())),
            "https://bazaar.test"
        );
    }

    #[test]
    fn a_route_escapes_each_segment_and_refuses_dots() {
        let url = route(
            "https://bazaar.test",
            &["v1", "listings", "a/b c", "cover"],
        )
        .expect("a route");
        assert_eq!(
            url.as_str(),
            "https://bazaar.test/v1/listings/a%2Fb%20c/cover"
        );
        assert!(route("https://bazaar.test", &["v1", ".."]).is_err());
    }

    #[test]
    fn a_picture_is_only_at_the_server() {
        let base = "http://localhost:8787";
        let url = picture_url(base, "/v1/listings/l1/cover?v=3")
            .expect("a cover");
        assert_eq!(
            url.as_str(),
            "http://localhost:8787/v1/listings/l1/cover?v=3"
        );
        assert!(picture_url(base, "@evil.test/cover").is_err());
        assert!(picture_url(base, ".evil.test/cover").is_err());
        assert!(
            picture_url(base, "https://evil.test/cover").is_err()
        );
    }

    #[test]
    fn both_shapes_of_an_error_are_read() {
        let nested = br#"{"error":{"code":"conflict","message":"already owned"}}"#;
        let plain = br#"{"code":"EMAIL_NOT_VERIFIED","message":"Email not verified"}"#;
        assert_eq!(
            fault(409, nested),
            Refusal::new(
                Some(409),
                "conflict",
                "Already owned.".into()
            )
        );
        assert_eq!(fault(403, plain).code, "EMAIL_NOT_VERIFIED");
        let lost = fault(502, b"<html>");
        assert_eq!(lost.code, "internal");
        assert!(lost.passing());
    }

    #[test]
    fn the_codes_the_chief_can_act_on_are_said_in_words() {
        let said = |status, code: &str, message: &str| {
            Refusal::new(Some(status), code, message.into()).words()
        };
        assert!(
            said(403, "email_unverified", "Verify.")
                .contains("Verify your email")
        );
        // The day it can sell from is picked out of the bazaar's
        // words.
        assert_eq!(
            said(
                403,
                "account_too_new",
                "an account can submit listings 7 days after it was \
                 made; yours can from 2026-11-03T12:00:00.000Z",
            ),
            "Your account needs to be 7 days old before you can \
             sell. You can sell from 2026-11-03."
        );
        assert!(
            said(429, "too_many_submissions", "Again from 9.")
                .contains("3 listings or versions a day")
        );
        assert!(
            said(429, "too_many_pending", "Wait.")
                .starts_with("Two of yours are being checked")
        );
        assert!(
            said(403, "payouts_required", "No.").contains("payouts")
        );
        assert_eq!(
            said(400, "USERNAME_IS_ALREADY_TAKEN", "x"),
            "That username is taken. Choose another."
        );
        assert_eq!(
            said(400, "INVALID_OTP", "x"),
            "That code is not the one sent. Check it."
        );
        // A code not known is the bazaar's own words.
        assert_eq!(said(409, "version_locked", "Locked."), "Locked.");
    }

    #[test]
    fn a_package_keeps_its_kind_and_says_whether_files_run() {
        let file = json!({"path": "CHARACTER.md", "data": "aGk="});
        let agent = |name: &str| {
            json!({"name": name, "purpose": "p", "model": null,
                "files": [file]})
        };
        let hamlet = json!({"format": 1, "kind": "hamlet", "hamlet": {
            "name": "farm", "title": "Farm", "kind": "farm",
            "purpose": "grow", "seed": "7",
            "mayor": agent("ann"), "agents": [agent("bo")],
        }});
        let package =
            package_of(&serde_json::to_vec(&hamlet).unwrap())
                .expect("a hamlet's package");
        let sent = serde_json::to_value(&package).unwrap();
        assert_eq!(sent["kind"], "hamlet");
        assert_eq!(
            sent["hamlet"]["mayor"]["files"][0]["executable"],
            false
        );
        assert_eq!(sent["hamlet"]["agents"][0]["name"], "bo");
        assert!(package_of(br#"{"kind":"skill"}"#).is_err());
    }
}
