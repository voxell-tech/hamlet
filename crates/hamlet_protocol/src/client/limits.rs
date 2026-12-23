//! The chief's limits: each hamlet's and the realm's own (H22).

/// A hamlet's limits.
use hamlet_protocol_macros::wire;

#[wire]
pub struct Limits {
    pub asking: LimitsAsking,
    pub budget: LimitsBudget,
    /// The hamlet's own model, else the realm's.
    #[serde(deserialize_with = "Option::deserialize")]
    pub model: Option<String>,
    /// How long after a chief's task a parent may not end or merge
    /// the agent (H7).
    pub protected_minutes: i64,
    /// The parents' acts that wait for a chief.
    pub reserved: LimitsReserved,
    /// How many days of decisions each agent is told (H17).
    pub told_days: i64,
}

/// The realm's own limits.
#[wire]
pub struct RealmLimits {
    /// The Hand's budget, and that of the workers started outside a
    /// hamlet.
    pub budget: LimitsBudget,
}

#[wire]
pub struct LimitsAsking {
    pub questions: i64,
    pub refusals: i64,
    pub review: LimitsReview,
}

/// When a parent reviews a chief's instruction to an agent under it
/// (H10).
#[wire]
#[derive(Copy, Eq)]
pub enum LimitsReview {
    Always,
    /// When the parent's model is served from another machine.
    Remote,
    Never,
}

/// A budget for a period, in dollars and minutes of model time (H8).
#[wire]
pub struct LimitsBudget {
    #[serde(deserialize_with = "Option::deserialize")]
    pub cost: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub minutes: Option<i64>,
    pub period: Period,
}

/// The parents' acts a chief keeps for itself, so they wait for a
/// chief.
#[wire]
pub struct LimitsReserved {
    pub add: bool,
    pub end: bool,
    pub merge: bool,
}

#[wire]
#[derive(Copy, Eq)]
pub enum Period {
    Day,
    Month,
}

#[wire]
#[derive(Copy, Eq)]
pub enum Permission {
    Network,
    Unconfined,
}
