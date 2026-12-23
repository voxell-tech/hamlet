//! What the realm spends (H8).

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use diesel::dsl::max;
use diesel::prelude::*;
use hamlet_protocol::client as protocol;
use hamlet_store::Db;
use hamlet_store::functions::total;
use hamlet_store::ids::{AgentId, ChiefId, HamletId, TaskId};
use hamlet_store::schema::{attempt, budget_reset, usage};

use crate::app::clock;
use crate::society::agents::AgentKind;
use crate::society::limits::{self, Budget, Micros, Period};
use crate::society::{agents, hamlet_agents, tree, workers};

/// Spend in money, model time and tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Amount {
    pub micros: Micros,
    pub ms: i64,
    pub tokens: i64,
}

/// The sums of a query over usage: micros, model time and tokens,
/// none when nothing was used.
type Sums = (Option<i64>, Option<i64>, Option<i64>);

impl From<Sums> for Amount {
    fn from((micros, ms, tokens): Sums) -> Self {
        Self {
            micros: micros.unwrap_or(0),
            ms: ms.unwrap_or(0),
            tokens: tokens.unwrap_or(0),
        }
    }
}

/// `micros` in dollars to the cent, a half cent rounding up.
pub(crate) fn money(micros: Micros) -> String {
    if (1..10_000).contains(&micros) {
        return "<$0.01".into();
    }
    let cents = (i128::from(micros) + 5_000) / 10_000;
    format!("${}.{:02}", cents / 100, cents % 100)
}

/// `dollars` in micros, to the nearest.
pub(crate) fn micros(dollars: f64) -> Micros {
    (dollars * 1_000_000.0).round() as i64
}

fn duration(ms: i64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60)
    }
}

/// When the period holding `at` began.
fn period_start(period: Period, at: i64) -> Result<i64> {
    let local = clock::local(at)?;
    // The first of the month before its midnight: a day whose
    // midnight is skipped starts later than 00:00, and that time
    // would carry over to the first.
    let start = match period {
        Period::Day => {
            local.start_of_day().context("local midnight")?
        }
        Period::Month => local
            .first_of_month()
            .context("the first of the month")?
            .start_of_day()
            .context("local midnight")?,
    };
    Ok(start.timestamp().as_millisecond())
}

/// The last usage ordinal before `payer`'s last reset since `start`,
/// or -1 when it has none.
fn last_reset(
    db: &mut Db,
    payer: Option<&HamletId>,
    start: i64,
) -> Result<i64> {
    let mut query = budget_reset::table
        .filter(budget_reset::at.ge(start))
        .order(budget_reset::id.desc())
        .select(budget_reset::usage)
        .into_boxed();
    query = match payer {
        Some(hamlet) => query.filter(budget_reset::hamlet.eq(hamlet)),
        None => query.filter(budget_reset::hamlet.is_null()),
    };
    Ok(query.first::<i64>(db).optional()?.unwrap_or(-1))
}

/// What `payer`, a hamlet or the realm, spent in its period at `at`:
/// its model calls, after its last reset.
pub(crate) fn of_payer(
    db: &mut Db,
    payer: Option<&HamletId>,
    period: Period,
    at: i64,
) -> Result<Amount> {
    let start = period_start(period, at)?;
    let reset = last_reset(db, payer, start)?;
    let mut query = usage::table
        .inner_join(
            attempt::table.on(attempt::runtime
                .eq(usage::runtime)
                .and(attempt::key.eq(usage::key))),
        )
        .filter(usage::at.ge(start))
        .filter(usage::ordinal.gt(reset))
        .select((
            total(usage::micros),
            total(usage::ms),
            total(usage::input + usage::output),
        ))
        .into_boxed();
    query = match payer {
        Some(hamlet) => query.filter(attempt::payer.eq(hamlet)),
        None => query.filter(attempt::payer.is_null()),
    };
    Ok(Amount::from(query.first::<Sums>(db)?))
}

/// What task `task` spent in its whole life.
pub(crate) fn of_task(db: &mut Db, task: TaskId) -> Result<Amount> {
    Ok(Amount::from(
        usage::table
            .inner_join(
                attempt::table.on(attempt::runtime
                    .eq(usage::runtime)
                    .and(attempt::key.eq(usage::key))),
            )
            .filter(attempt::task.eq(task))
            .select((
                total(usage::micros),
                total(usage::ms),
                total(usage::input + usage::output),
            ))
            .first::<Sums>(db)?,
    ))
}

/// What the agents `ids` spent in `payer`'s period starting at
/// `start`, after its last reset.
fn of_agents(
    db: &mut Db,
    ids: &[AgentId],
    payer: Option<&HamletId>,
    start: i64,
) -> Result<Amount> {
    let reset = last_reset(db, payer, start)?;
    sum_of(db, ids, Counted { start, reset })
}

fn sum_of(
    db: &mut Db,
    ids: &[AgentId],
    counted: Counted,
) -> Result<Amount> {
    Ok(Amount::from(
        usage::table
            .inner_join(
                attempt::table.on(attempt::runtime
                    .eq(usage::runtime)
                    .and(attempt::key.eq(usage::key))),
            )
            .filter(attempt::agent.eq_any(ids))
            .filter(usage::at.ge(counted.start))
            .filter(usage::ordinal.gt(counted.reset))
            .select((
                total(usage::micros),
                total(usage::ms),
                total(usage::input + usage::output),
            ))
            .first::<Sums>(db)?,
    ))
}

/// What `agent` spent in its period at `at`: its hamlet's for an
/// agent of a hamlet, as its allowance counts it, else its payer's.
pub(crate) fn of_agent(
    db: &mut Db,
    agent: AgentId,
    at: i64,
) -> Result<Amount> {
    let payer = match hamlet_agents::find(db, agent)? {
        Some(found) => Some(found.hamlet),
        None => crate::conversations::tasks::payer_of(db, agent)?,
    };
    let period = budget_of(db, payer.as_ref())?.period;
    of_agents(db, &[agent], payer.as_ref(), period_start(period, at)?)
}

/// The usage that counts in a payer's period: from its start, after
/// its last reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Counted {
    start: i64,
    reset: i64,
}

impl Counted {
    /// What counts in `payer`'s period at `at`.
    pub fn of(
        db: &mut Db,
        payer: Option<&HamletId>,
        period: Period,
        at: i64,
    ) -> Result<Self> {
        let start = period_start(period, at)?;
        let reset = last_reset(db, payer, start)?;
        Ok(Self { start, reset })
    }
}

/// What each agent spent in its period, kept from one state to the
/// next. Usage is only ever added, so the sums are brought up to date
/// with what was charged since and never made again within a period.
#[derive(Debug)]
pub(crate) struct Ledger {
    /// The ordinal of the last usage in the sums.
    last: i64,
    by_agent: BTreeMap<AgentId, (Counted, Amount)>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            last: -1,
            by_agent: BTreeMap::new(),
        }
    }
}

impl Ledger {
    /// Adds what was charged since the last call.
    pub fn catch_up(&mut self, db: &mut Db) -> Result<()> {
        let last = usage::table
            .select(max(usage::ordinal))
            .first::<Option<i64>>(db)?
            .unwrap_or(-1);
        if last < self.last {
            // What was counted was rolled back.
            self.by_agent.clear();
        } else if last > self.last && !self.by_agent.is_empty() {
            let charged = usage::table
                .inner_join(
                    attempt::table.on(attempt::runtime
                        .eq(usage::runtime)
                        .and(attempt::key.eq(usage::key))),
                )
                .filter(usage::ordinal.gt(self.last))
                .select((
                    attempt::agent,
                    usage::at,
                    usage::ordinal,
                    usage::micros,
                    usage::ms,
                    usage::input + usage::output,
                ))
                .load::<(AgentId, i64, i64, i64, i64, i64)>(db)?;
            for (agent, at, ordinal, micros, ms, tokens) in charged {
                if let Some((counted, sum)) =
                    self.by_agent.get_mut(&agent)
                    && at >= counted.start
                    && ordinal > counted.reset
                {
                    sum.micros += micros;
                    sum.ms += ms;
                    sum.tokens += tokens;
                }
            }
        }
        self.last = last;
        Ok(())
    }

    /// What `agent` spent of what is `counted`, as of the last
    /// [`Self::catch_up`].
    pub fn of_agent(
        &mut self,
        db: &mut Db,
        agent: AgentId,
        counted: Counted,
    ) -> Result<Amount> {
        if let Some((held, sum)) = self.by_agent.get(&agent)
            && *held == counted
        {
            return Ok(*sum);
        }
        let sum = sum_of(db, &[agent], counted)?;
        self.by_agent.insert(agent, (counted, sum));
        Ok(sum)
    }
}

/// The budget of `payer`, a hamlet's or the realm's.
pub(crate) fn budget_of(
    db: &mut Db,
    payer: Option<&HamletId>,
) -> Result<Budget> {
    Ok(match payer {
        Some(hamlet) => limits::of(db, hamlet)?.budget,
        None => limits::realm(db)?.budget,
    })
}

/// Why another model call may not be made, in words for its agent and
/// its chief, or `None` when it may (H8).
pub(crate) fn stopped(
    db: &mut Db,
    agent: AgentId,
    payer: Option<&HamletId>,
    at: i64,
) -> Result<Option<String>> {
    let budget = budget_of(db, payer)?;
    let spent = of_payer(db, payer, budget.period, at)?;
    let whose = match payer {
        Some(hamlet) => format!("The hamlet `{hamlet}`'s budget"),
        None => "The realm's budget".to_owned(),
    };
    if let Some(cap) = budget.cost
        && spent.micros >= cap
    {
        return Ok(Some(format!(
            "{whose} of {} is spent. A chief can raise it, or start \
             its period again with /reset-budget.",
            money(cap)
        )));
    }
    if let Some(minutes) = budget.minutes
        && spent.ms >= clock::minutes(minutes)
    {
        return Ok(Some(format!(
            "{whose} of {} of model time is spent.",
            duration(clock::minutes(minutes))
        )));
    }
    for (holder, allowance) in allowances(db, agent)? {
        let mut under = tree::under(db, holder)?;
        under.push(holder);
        let mut ids = under.clone();
        for each in &under {
            ids.extend(
                workers::of_agent(db, *each)?.iter().map(|w| w.agent),
            );
        }
        // An allowance runs with its holder's hamlet's period and
        // resets, whoever pays for this turn.
        let hamlet = hamlet_agents::get(db, holder)?.hamlet;
        let period = budget_of(db, Some(&hamlet))?.period;
        let start = period_start(period, at)?;
        let spent = of_agents(db, &ids, Some(&hamlet), start)?;
        if spent.micros >= allowance {
            let name =
                crate::society::addresses::name_of(db, holder)?;
            return Ok(Some(format!(
                "`{name}`'s allowance of {} is spent. Its parent or \
                 a chief can raise it.",
                money(allowance)
            )));
        }
    }
    Ok(None)
}

/// The allowances bounding what `agent` spends: its own and every
/// parent's above it.
fn allowances(
    db: &mut Db,
    agent: AgentId,
) -> Result<Vec<(AgentId, Micros)>> {
    let mut at = match agents::get(db, agent)?.kind {
        AgentKind::Worker => match workers::get(db, agent)?.starter {
            Some(starter) => starter,
            None => return Ok(Vec::new()),
        },
        AgentKind::Hand => return Ok(Vec::new()),
        AgentKind::Hamlet => agent,
    };
    let mut out = Vec::new();
    loop {
        let Some(found) = hamlet_agents::find(db, at)? else {
            break;
        };
        if let Some(allowance) = found.allowance {
            out.push((at, allowance));
        }
        match found.parent {
            Some(parent) => at = parent,
            None => break,
        }
    }
    Ok(out)
}

/// Starts the budget period of `payer` again from now, keeping the
/// ledger.
pub(crate) fn reset(
    db: &mut Db,
    payer: Option<&HamletId>,
    chief: ChiefId,
    at: i64,
) -> Result<()> {
    let last_usage = usage::table
        .select(max(usage::ordinal))
        .first::<Option<i64>>(db)?
        .unwrap_or(-1);
    diesel::insert_into(budget_reset::table)
        .values((
            budget_reset::hamlet.eq(payer),
            budget_reset::at.eq(at),
            budget_reset::chief.eq(chief),
            budget_reset::usage.eq(last_usage),
        ))
        .execute(db)?;
    Ok(())
}

/// The report of `payer`'s spend in its period at `at`, as the window
/// shows it.
pub(crate) fn report(
    db: &mut Db,
    payer: Option<&HamletId>,
    at: i64,
) -> Result<protocol::Report> {
    let budget = budget_of(db, payer)?;
    let spent = of_payer(db, payer, budget.period, at)?;
    let caps = [
        (spent.micros, budget.cost, false),
        (spent.ms, budget.minutes.map(clock::minutes), true),
    ];
    let show = |amount: i64, time: bool| {
        if time {
            duration(amount)
        } else {
            money(amount)
        }
    };
    let nearest = caps
        .iter()
        .filter_map(|(spent, cap, time)| {
            cap.map(|cap| (*spent, cap, *time))
        })
        .max_by(|a, b| {
            (a.0 as f64 / a.1.max(1) as f64)
                .total_cmp(&(b.0 as f64 / b.1.max(1) as f64))
        });
    let period_words = match budget.period {
        Period::Day => "today",
        Period::Month => "this month",
    };
    let whose = if payer.is_some() { "Hamlet" } else { "Realm" };
    let summary = format!(
        "{whose} {period_words}: {}",
        nearest
            .map(|(spent, cap, time)| {
                format!(
                    "{} of {}",
                    show(spent, time),
                    show(cap, time)
                )
            })
            .unwrap_or_else(|| money(spent.micros))
    );
    let local = clock::local(at)?;
    let day = local
        .time()
        .duration_since(jiff::civil::Time::midnight())
        .as_secs_f64()
        / 86400.0;
    let gone = match budget.period {
        Period::Day => day,
        Period::Month => {
            (f64::from(local.day()) - 1.0 + day)
                / f64::from(local.days_in_month())
        }
    };
    Ok(protocol::Report {
        caps: protocol::ReportCaps {
            micros: budget.cost,
            ms: budget.minutes.map(clock::minutes),
        },
        gone: (gone * 200.0).floor() / 200.0,
        left: nearest.map(|(spent, cap, _)| {
            (1.0 - spent as f64 / cap.max(1) as f64).max(0.0)
        }),
        lines: Vec::new(),
        period: match budget.period {
            Period::Day => protocol::Period::Day,
            Period::Month => protocol::Period::Month,
        },
        period_words: period_words.into(),
        remains: nearest.map(|(spent, cap, time)| {
            show((cap - spent).max(0), time)
        }),
        spent: protocol::Amount {
            micros: spent.micros,
            ms: spent.ms,
            tokens: spent.tokens,
        },
        summary,
    })
}

/// What `conversation`'s model calls used, as its transcript shows
/// it.
pub(crate) fn usage_view(
    db: &mut Db,
    conversation: hamlet_store::ids::ConversationId,
) -> Result<protocol::UsageView> {
    let calls = attempt::table
        .filter(attempt::conversation.eq(conversation))
        .count()
        .get_result::<i64>(db)?;
    let used = usage::table
        .inner_join(
            attempt::table.on(attempt::runtime
                .eq(usage::runtime)
                .and(attempt::key.eq(usage::key))),
        )
        .filter(attempt::conversation.eq(conversation))
        .order(usage::ordinal)
        .select((
            usage::input,
            usage::output,
            usage::cache_read,
            usage::micros,
            usage::ms,
        ))
        .load::<(i64, i64, i64, i64, i64)>(db)?;
    let total = |pick: fn(&(i64, i64, i64, i64, i64)) -> i64| {
        u64::try_from(used.iter().map(pick).sum::<i64>()).unwrap_or(0)
    };
    let input = total(|u| u.0);
    let output = total(|u| u.1);
    let micros = total(|u| u.3);
    let unreported = u64::try_from(calls)
        .unwrap_or(0)
        .saturating_sub(used.len() as u64);
    Ok(protocol::UsageView {
        cached: total(|u| u.2),
        calls: u64::try_from(calls).unwrap_or(0),
        input,
        last_input: used
            .last()
            .map_or(0, |u| u64::try_from(u.0).unwrap_or(0)),
        micros,
        ms: total(|u| u.4),
        output,
        reasoning: 0,
        summary: format!(
            "{} in, {} out, {}",
            input,
            output,
            money(i64::try_from(micros).unwrap_or(i64::MAX))
        ),
        unreported,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_rounds_to_the_cent() {
        assert_eq!(money(0), "$0.00");
        assert_eq!(money(5_000), "<$0.01");
        assert_eq!(money(1_234_999), "$1.23");
        assert_eq!(money(1_235_000), "$1.24");
    }
}
