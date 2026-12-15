//! What the bazaar's server says of the things it sells, as the app
//! holds it: listings, their versions, their reviews, and who signed
//! in. Each is read from the answer of the generated client.

use hamlet_bazaar_client as api;
use serde::Deserialize;

/// What a listing sells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    #[default]
    Agent,
    Hamlet,
    Tools,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Agent => "Agent",
            Kind::Hamlet => "Hamlet",
            Kind::Tools => "Tools",
        }
    }
}

impl From<api::Kind> for Kind {
    fn from(kind: api::Kind) -> Self {
        match kind {
            api::Kind::Agent => Kind::Agent,
            api::Kind::Hamlet => Kind::Hamlet,
            api::Kind::Plugin => Kind::Tools,
        }
    }
}

impl From<Kind> for api::Kind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Agent => api::Kind::Agent,
            Kind::Hamlet => api::Kind::Hamlet,
            Kind::Tools => api::Kind::Plugin,
        }
    }
}

/// Where a listing stands with its buyers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    /// Never published.
    #[default]
    Draft,
    Listed,
    /// Taken off the shelves by its seller. Its owners keep it.
    Unlisted,
    /// Taken down by the bazaar.
    Removed,
}

impl Status {
    pub fn words(self) -> &'static str {
        match self {
            Status::Draft => "Draft",
            Status::Listed => "On the shelves",
            Status::Unlisted => "Off the shelves",
            Status::Removed => "Taken down by the bazaar",
        }
    }
}

impl From<api::ListingStatus> for Status {
    fn from(status: api::ListingStatus) -> Self {
        match status {
            api::ListingStatus::Draft => Status::Draft,
            api::ListingStatus::Listed => Status::Listed,
            api::ListingStatus::Unlisted => Status::Unlisted,
            api::ListingStatus::Removed => Status::Removed,
        }
    }
}

/// Where a version stands in being published and checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Uploaded, not published; its details can still change.
    #[default]
    Draft,
    /// Published with no checks.
    Unverified,
    Checking,
    Verified,
    Rejected,
}

impl Stage {
    pub fn words(self) -> &'static str {
        match self {
            Stage::Draft => "Draft",
            Stage::Unverified => "Unverified",
            Stage::Checking => "Being checked",
            Stage::Verified => "Verified",
            Stage::Rejected => "Rejected",
        }
    }
}

impl From<api::VersionState> for Stage {
    fn from(state: api::VersionState) -> Self {
        match state {
            api::VersionState::Draft => Stage::Draft,
            api::VersionState::Unverified => Stage::Unverified,
            api::VersionState::Checking => Stage::Checking,
            api::VersionState::Verified => Stage::Verified,
            api::VersionState::Rejected => Stage::Rejected,
        }
    }
}

/// A listing at the bazaar's server.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lot {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// What it is, in a line.
    pub summary: String,
    pub description: String,
    pub tags: Vec<String>,
    pub price_cents: u32,
    pub status: Status,
    /// Why the bazaar took it down, if it did.
    pub status_reason: Option<String>,
    /// Its newest live version passed the bazaar's checks.
    pub verified: bool,
    pub seller: Maker,
    /// Its picture, relative to the server, if it has one; its query
    /// changes with each new cover.
    pub cover_url: Option<String>,
    /// Its newest live version, `None` until one is published.
    pub latest: Option<Release>,
    pub owners: u32,
    /// Out of five, `0` with no reviews.
    pub stars: f32,
    pub reviews: u32,
    /// An ISO 8601 time.
    pub updated_at: String,
}

impl Lot {
    /// The day it last changed, as `YYYY-MM-DD`.
    pub fn updated(&self) -> &str {
        self.updated_at.get(..10).unwrap_or(&self.updated_at)
    }

    /// Its newest live version's number, empty with none.
    pub fn version(&self) -> &str {
        self.latest.as_ref().map_or("", |latest| &latest.version)
    }

    /// What its newest live version holds, as the server read it.
    pub fn meta(&self) -> Option<&Meta> {
        self.latest.as_ref().and_then(|latest| latest.meta.as_ref())
    }
}

/// The one who sells a listing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Maker {
    pub id: String,
    /// Null until they choose one.
    pub username: Option<String>,
}

impl Maker {
    /// The name they are shown by.
    pub fn shown(&self) -> &str {
        self.username
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("Unnamed")
    }
}

/// What a listing, or one of its versions, shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Shown {
    pub title: String,
    pub summary: String,
    pub description: String,
    pub price_cents: u32,
    pub tags: Vec<String>,
    pub cover_url: Option<String>,
}

/// One version of a listing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Release {
    /// `MAJOR.MINOR.PATCH`.
    pub version: String,
    pub stage: Stage,
    /// The bytes of its package.
    pub size: u64,
    pub files: u32,
    /// Of its package, in hex; empty where the answer has none.
    pub sha256: String,
    pub created_at: String,
    pub published_at: Option<String>,
    pub shown: Shown,
    /// What is inside, as the server read it from the package;
    /// `None` where the answer has none.
    pub meta: Option<Meta>,
    /// Why a check said no.
    pub reasons: Vec<String>,
    /// Buyers get it: published or verified, or being checked once
    /// published.
    pub live: bool,
    /// A person at the bazaar was asked to look at it again.
    pub human_asked: bool,
}

impl Release {
    /// When it was uploaded, as `YYYY-MM-DD HH:MM:SS UTC`; empty
    /// where the answer has no time.
    pub fn uploaded(&self) -> String {
        match self.created_at.get(..19) {
            Some(at) => format!("{} UTC", at.replace('T', " ")),
            None => String::new(),
        }
    }
}

/// What a package holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Meta {
    Agent(AgentMeta),
    Hamlet(HamletMeta),
    Tools(ToolsMeta),
}

/// What an agent's package holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AgentMeta {
    pub name: String,
    pub purpose: String,
    pub model: Option<String>,
    /// Its `CHARACTER.md`, cut short.
    pub character: String,
    pub skills: Vec<String>,
    /// It comes with its `NOTES.md`.
    pub notes: bool,
}

/// What a hamlet's package holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HamletMeta {
    pub name: String,
    pub title: String,
    pub kind: String,
    pub purpose: String,
    /// The seed its look comes from, in decimal.
    pub seed: String,
    pub lead: AgentMeta,
    pub agents: Vec<AgentMeta>,
}

/// What a package of tools holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ToolsMeta {
    pub tools: Vec<ToolMeta>,
}

/// A tool, and what it asks to be let do.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ToolMeta {
    pub name: String,
    pub description: String,
    /// `run_program`, `network`, `read_files`, `write_files`.
    pub permissions: Vec<String>,
}

/// A listing on its own page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Detail {
    pub listing: Lot,
    /// The live versions, newest first.
    pub versions: Vec<Release>,
    pub reviews: Vec<Said>,
    /// The one signed in owns it.
    pub owned: bool,
    /// The one signed in sells it.
    pub mine: bool,
}

/// One owner's review.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    pub by: Reviewer,
    pub stars: u8,
    pub words: String,
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reviewer {
    pub username: Option<String>,
}

/// A listing the one signed in owns, with the live versions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owned {
    pub listing: Lot,
    pub versions: Vec<Release>,
    pub since: String,
}

/// A listing the one signed in sells, in any state.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sold {
    pub listing: Lot,
    /// What its newest version shows, a draft's included.
    pub shown: Shown,
    /// Every version, newest first.
    pub versions: Vec<Release>,
    /// The checks of its newest version, `None` with no version.
    pub check: Option<Check>,
}

/// The bazaar's checks of one version of a listing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Check {
    pub version: String,
    pub stage: Stage,
    /// Why a check said no, a line each, as `Agent 5 (Safety): ...`.
    pub reasons: Vec<String>,
    /// A person at the bazaar was asked to look at it again.
    pub human_review: Option<HumanReview>,
}

impl Check {
    /// Its checks are running.
    pub fn is_running(&self) -> bool {
        self.stage == Stage::Checking
    }
}

/// A seller's ask that a person look at a version the checks
/// rejected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HumanReview {
    /// The person has approved or rejected it.
    pub decided: bool,
}

/// An account at the bazaar.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct User {
    pub id: String,
    pub email: String,
    pub username: Option<String>,
    pub email_verified: bool,
}

/// The one signed in, and what the bazaar lets them do.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Me {
    pub user: User,
    pub is_admin: bool,
    /// They accepted the seller terms, of some version.
    pub has_terms: bool,
    /// The version of the seller terms they accepted.
    pub terms: Option<String>,
    pub payouts: Payouts,
}

impl Me {
    /// They accepted the seller terms of `version`, the one in
    /// force.
    pub fn agreed_to(&self, version: &str) -> bool {
        self.terms.as_deref() == Some(version)
    }
}

/// The seller terms in force: what a seller agrees to.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Terms {
    pub version: String,
    /// In Markdown.
    pub text: String,
}

/// How a seller is paid, through Stripe.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Payouts {
    /// They have a Stripe account.
    pub connected: bool,
    pub charges_enabled: bool,
    pub payouts_enabled: bool,
}

impl Payouts {
    /// Stripe lets it take payments.
    pub fn can_charge(self) -> bool {
        self.connected && self.charges_enabled && self.payouts_enabled
    }
}

/// A sign-in that went through.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Signed {
    /// To send as the bearer token.
    pub token: String,
    pub user: User,
}

/// What came of asking to buy.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Checkout {
    /// It is the buyer's already: it was free.
    pub owned: bool,
    pub purchase_id: Option<String>,
    /// Stripe's page to pay on.
    pub checkout_url: Option<String>,
}

/// Where a payment stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Paying {
    #[default]
    Pending,
    Paid,
    Expired,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Purchase {
    pub id: String,
    pub listing_id: String,
    pub status: Paying,
}

/// A page of listings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Page<T> {
    pub items: Vec<T>,
    /// How many match, on every page.
    pub total: u32,
}

/// What the bazaar lets be sold.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Selling {
    pub min_price_cents: u32,
    /// The fee to verify a version of a listing that has had a
    /// verified version.
    pub update_verify_cents: u32,
    pub kinds: Vec<Offer>,
}

impl Selling {
    /// The fee to verify a version of a listing of `kind` with
    /// `versions`: the update fee once any of them was verified.
    pub fn to_verify(&self, kind: Kind, versions: &[Release]) -> u32 {
        if versions.iter().any(|one| one.stage == Stage::Verified) {
            return self.update_verify_cents;
        }
        self.kinds
            .iter()
            .find(|offer| offer.kind == kind)
            .map_or(0, |offer| offer.verify_cents)
    }
}

/// A kind of listing the bazaar takes, or does not yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Offer {
    pub kind: Kind,
    pub is_open: bool,
    /// The most bytes of its package.
    pub max_bytes: u64,
    /// The fee to verify a first version of it.
    pub verify_cents: u32,
}

fn count(number: i64) -> u32 {
    u32::try_from(number).unwrap_or(0)
}

fn bytes(number: i64) -> u64 {
    u64::try_from(number).unwrap_or(0)
}

/// A [`Lot`] from the fields a listing and one of one's own share.
macro_rules! lot_of {
    ($listing:expr) => {
        Lot {
            id: $listing.id,
            kind: $listing.kind.into(),
            title: $listing.title,
            summary: $listing.summary,
            description: $listing.description,
            tags: $listing.tags,
            price_cents: count($listing.price_cents),
            status: $listing.status.into(),
            status_reason: $listing.status_reason,
            verified: $listing.verified,
            seller: Maker {
                id: $listing.seller.id,
                username: $listing.seller.username,
            },
            cover_url: $listing.cover_url,
            latest: $listing.latest.map(Release::from),
            owners: count($listing.owners),
            stars: $listing.stars as f32,
            reviews: count($listing.reviews),
            updated_at: $listing.updated_at.to_rfc3339(),
        }
    };
}

impl From<api::Listing> for Lot {
    fn from(listing: api::Listing) -> Self {
        lot_of!(listing)
    }
}

impl From<api::MyListing> for Sold {
    fn from(mut listing: api::MyListing) -> Self {
        let shown = std::mem::take(&mut listing.shown).into();
        let live = listing
            .latest
            .as_ref()
            .map(|latest| latest.version.clone());
        let mut versions = std::mem::take(&mut listing.versions)
            .into_iter()
            .map(Release::from)
            .collect::<Vec<_>>();
        for one in &mut versions {
            one.live = is_live(one, live.as_deref());
        }
        let check = listing.check.take().map(Check::from);
        Sold {
            shown,
            versions,
            check,
            listing: lot_of!(listing),
        }
    }
}

/// Whether buyers get `version`, a seller's, given the number of
/// the newest version that is live. A version being checked is live
/// when the newest live version is not older than it.
fn is_live(version: &Release, newest_live: Option<&str>) -> bool {
    match version.stage {
        Stage::Unverified | Stage::Verified => true,
        Stage::Checking => {
            let at = semver(&version.version);
            at.is_some() && newest_live.map(semver) >= Some(at)
        }
        Stage::Draft | Stage::Rejected => false,
    }
}

impl From<api::Check> for Check {
    fn from(check: api::Check) -> Self {
        Check {
            version: check.version,
            stage: check.state.into(),
            reasons: check.reasons,
            human_review: check.human_review.map(|review| {
                HumanReview {
                    decided: review.decided,
                }
            }),
        }
    }
}

impl From<api::VersionDetails> for Shown {
    fn from(details: api::VersionDetails) -> Self {
        Shown {
            title: details.title,
            summary: details.summary,
            description: details.description,
            price_cents: count(details.price_cents),
            tags: details.tags,
            cover_url: details.cover_url,
        }
    }
}

impl From<api::Version> for Release {
    fn from(version: api::Version) -> Self {
        Release {
            version: version.version,
            stage: version.state.into(),
            size: bytes(version.size),
            files: count(version.file_count),
            sha256: version.sha256,
            created_at: version.created_at.to_rfc3339(),
            published_at: version
                .published_at
                .map(|at| at.to_rfc3339()),
            shown: version.details.into(),
            meta: Some((*version.meta).into()),
            reasons: Vec::new(),
            live: version.live,
            human_asked: false,
        }
    }
}

impl From<api::VersionWithCheck> for Release {
    fn from(version: api::VersionWithCheck) -> Self {
        Release {
            version: version.version,
            stage: version.state.into(),
            size: bytes(version.size),
            files: count(version.file_count),
            sha256: version.sha256,
            created_at: version.created_at.to_rfc3339(),
            published_at: version
                .published_at
                .map(|at| at.to_rfc3339()),
            shown: version.details.into(),
            meta: Some((*version.meta).into()),
            reasons: version.check.reasons,
            live: version.live,
            human_asked: version.check.human_review.is_some(),
        }
    }
}

impl From<api::SellerVersion> for Release {
    fn from(version: api::SellerVersion) -> Self {
        Release {
            version: version.version,
            stage: version.state.into(),
            size: bytes(version.size),
            files: count(version.file_count),
            sha256: String::new(),
            created_at: version.created_at.to_rfc3339(),
            published_at: None,
            shown: version.details.into(),
            meta: None,
            reasons: version.reasons.unwrap_or_default(),
            live: false,
            human_asked: version.human_asked_at.is_some(),
        }
    }
}

impl From<api::VersionMeta> for Meta {
    fn from(meta: api::VersionMeta) -> Self {
        match meta {
            api::VersionMeta::Agent(agent) => {
                Meta::Agent(agent.into())
            }
            api::VersionMeta::Hamlet(hamlet) => {
                Meta::Hamlet(HamletMeta {
                    name: hamlet.name,
                    title: hamlet.title,
                    kind: hamlet.kind,
                    purpose: hamlet.purpose,
                    seed: hamlet.seed,
                    lead: hamlet.mayor.into(),
                    agents: hamlet
                        .agents
                        .into_iter()
                        .map(AgentMeta::from)
                        .collect(),
                })
            }
            api::VersionMeta::Plugin(tools) => {
                Meta::Tools(ToolsMeta {
                    tools: tools
                        .tools
                        .into_iter()
                        .map(|tool| ToolMeta {
                            name: tool.name,
                            description: tool.description,
                            permissions: tool.permissions,
                        })
                        .collect(),
                })
            }
        }
    }
}

impl From<api::AgentMeta> for AgentMeta {
    fn from(agent: api::AgentMeta) -> Self {
        AgentMeta {
            name: agent.name,
            purpose: agent.purpose,
            model: agent.model,
            character: agent.character,
            skills: agent.skills,
            notes: agent.notes,
        }
    }
}

impl From<api::ListingPage> for Detail {
    fn from(page: api::ListingPage) -> Self {
        Detail {
            listing: page.listing.into(),
            versions: page
                .versions
                .into_iter()
                .map(Release::from)
                .collect(),
            reviews: page
                .reviews
                .into_iter()
                .map(Said::from)
                .collect(),
            owned: page.owned,
            mine: page.mine,
        }
    }
}

impl From<api::Review> for Said {
    fn from(review: api::Review) -> Self {
        Said {
            by: Reviewer {
                username: review.by.username,
            },
            stars: u8::try_from(review.stars).unwrap_or(0),
            words: review.words,
            at: review.created_at.to_rfc3339(),
        }
    }
}

impl From<api::LibraryItem> for Owned {
    fn from(item: api::LibraryItem) -> Self {
        Owned {
            listing: item.listing.into(),
            versions: item
                .versions
                .into_iter()
                .map(Release::from)
                .collect(),
            since: item.owned_since.to_rfc3339(),
        }
    }
}

impl From<api::AuthUser> for User {
    fn from(user: api::AuthUser) -> Self {
        User {
            id: user.id,
            email: user.email,
            username: user.username,
            email_verified: user.email_verified,
        }
    }
}

impl From<api::Payouts> for Payouts {
    fn from(payouts: api::Payouts) -> Self {
        Payouts {
            connected: payouts.connected,
            charges_enabled: payouts.charges_enabled,
            payouts_enabled: payouts.payouts_enabled,
        }
    }
}

impl From<api::Profile> for Me {
    fn from(profile: api::Profile) -> Self {
        let terms = profile
            .seller_terms
            .as_ref()
            .and_then(|terms| terms.get("version"))
            .and_then(|version| version.as_str())
            .map(str::to_owned);
        Me {
            is_admin: profile.role == "admin",
            has_terms: profile
                .seller_terms
                .is_some_and(|terms| !terms.is_null()),
            terms,
            payouts: profile.payouts.into(),
            user: User {
                id: profile.id,
                email: profile.email,
                username: profile.username,
                email_verified: profile.email_verified,
            },
        }
    }
}

impl From<api::Bought> for Checkout {
    fn from(bought: api::Bought) -> Self {
        Checkout {
            owned: bought.owned,
            purchase_id: bought.purchase_id,
            checkout_url: bought.checkout_url,
        }
    }
}

impl From<api::Purchase> for Purchase {
    fn from(purchase: api::Purchase) -> Self {
        Purchase {
            id: purchase.id,
            listing_id: purchase.listing_id,
            status: match purchase.status {
                api::PurchaseStatus::Pending => Paying::Pending,
                api::PurchaseStatus::Paid => Paying::Paid,
                api::PurchaseStatus::Expired => Paying::Expired,
            },
        }
    }
}

impl From<api::SellConfig> for Selling {
    fn from(config: api::SellConfig) -> Self {
        Selling {
            min_price_cents: count(config.min_price_cents),
            update_verify_cents: count(config.update_verify_cents),
            kinds: config
                .kinds
                .into_iter()
                .map(|offer| Offer {
                    kind: offer.kind.into(),
                    is_open: offer.available,
                    max_bytes: bytes(offer.max_bytes),
                    verify_cents: count(offer.verify_cents),
                })
                .collect(),
        }
    }
}

/// `version` as numbers, to be ordered.
pub(crate) fn semver(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|part| {
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u64>().ok())
            .flatten()
    });
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}

/// `cents` as dollars: `$4.99`, or Free.
pub(crate) fn price_words(cents: u32) -> String {
    match cents {
        0 => "Free".into(),
        cents => format!("${}.{:02}", cents / 100, cents % 100),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn details() -> Value {
        json!({
            "title": "Scribe", "summary": "", "description": "",
            "priceCents": 199, "tags": [], "coverUrl": null,
        })
    }

    fn version(meta: Value) -> Value {
        json!({
            "version": "1.0.0", "state": "unverified", "verified": false,
            "live": true, "size": 120, "fileCount": 2, "sha256": "ab",
            "createdAt": "2026-12-01T10:00:00.000Z",
            "details": details(), "meta": meta,
        })
    }

    fn listing(latest: Value) -> Value {
        json!({
            "id": "l1", "kind": "plugin", "title": "Scribe",
            "summary": "", "description": "", "tags": [],
            "priceCents": 199, "currency": "usd", "status": "listed",
            "verified": false, "seller": {"id": "u1", "username": null},
            "coverUrl": null, "latest": latest, "owners": 3,
            "stars": 4.5, "reviews": 2,
            "createdAt": "2026-12-01T10:00:00.000Z",
            "updatedAt": "2026-12-02T10:00:00.000Z",
        })
    }

    #[test]
    fn a_listing_with_no_username_or_version_is_read() {
        let lot = Lot::from(
            serde_json::from_value::<api::Listing>(listing(
                Value::Null,
            ))
            .expect("the server's listing"),
        );
        assert_eq!(lot.kind, Kind::Tools);
        assert_eq!(lot.seller.shown(), "Unnamed");
        assert_eq!(lot.version(), "");
        assert_eq!(lot.updated(), "2026-12-02");
    }

    #[test]
    fn a_versions_meta_is_the_listing_kinds() {
        let hamlet = json!({
            "name": "farm", "title": "Farm", "kind": "farm",
            "purpose": "grow", "seed": "123",
            "mayor": {"name": "ann", "purpose": "lead", "model": null,
                "character": "", "skills": [], "notes": false},
            "agents": [],
        });
        let tools = json!({"tools": [{"name": "fmt", "description": "",
            "permissions": ["run_program"]}]});
        let meta = |meta| {
            Release::from(
                serde_json::from_value::<api::Version>(version(meta))
                    .expect("the server's version"),
            )
            .meta
        };
        assert!(matches!(
            meta(hamlet),
            Some(Meta::Hamlet(h)) if h.lead.name == "ann"
        ));
        assert!(matches!(
            meta(tools),
            Some(Meta::Tools(t)) if t.tools[0].permissions == ["run_program"]
        ));
    }

    #[test]
    fn a_sellers_versions_have_no_publish_time() {
        let mut mine = listing(Value::Null);
        mine["shown"] = details();
        mine["versions"] = json!([{
            "version": "0.0.1", "state": "draft",
            "createdAt": "2026-12-01T10:00:00.000Z", "size": 9,
            "fileCount": 1, "details": details(), "reasons": null,
        }]);
        let sold = Sold::from(
            serde_json::from_value::<api::MyListing>(mine)
                .expect("the server's own listing"),
        );
        let first = &sold.versions[0];
        assert_eq!(first.stage, Stage::Draft);
        assert!(first.published_at.is_none() && first.meta.is_none());
        assert_eq!(sold.shown.title, "Scribe");
    }

    #[test]
    fn a_sellers_listing_has_the_checks_of_its_newest_version() {
        let mut mine = listing(Value::Null);
        mine["shown"] = details();
        mine["versions"] = json!([]);
        mine["check"] = json!({
            "version": "1.0.0", "state": "rejected",
            "submittedAt": null, "verifiedAt": null,
            "verificationPaymentId": null,
            "reasons": ["Automatic check: it holds an API key."],
            "humanReview": {"askedAt": "2026-12-03T10:00:00.000Z",
                "note": "", "decided": false},
        });
        let sold = Sold::from(
            serde_json::from_value::<api::MyListing>(mine)
                .expect("the server's own listing"),
        );
        let check = sold.check.expect("its checks");
        assert!(
            check.stage == Stage::Rejected && !check.is_running()
        );
        assert_eq!(check.reasons.len(), 1);
        assert_eq!(
            check.human_review,
            Some(HumanReview { decided: false })
        );
    }
}
