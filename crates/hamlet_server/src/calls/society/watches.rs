//! An agent's watches (W1-W5).

use hamlet_store::ids::WatchId;

use super::args::{CancelWatch, Watch};
use crate::app::clock;
use crate::calls::Call;
use crate::core::Core;
use crate::realm::change::{Done, reject};
use crate::society::rejection::Rejection;
use crate::society::watches::{
    self, LEAST_INTERVAL_SECS, MOST_TIMEOUT_SECS, New, Spec, Until,
};

/// The seconds between polls when a model gives none.
const INTERVAL_SECS: u64 = 30;
/// The seconds a command watch waits when a model gives none.
const TIMEOUT_SECS: u64 = 3600;

fn bad(why: &str) -> Rejection {
    Rejection::BadWatch { why: why.into() }
}

/// The watch `args` ask for.
fn read(
    agent: hamlet_store::ids::AgentId,
    args: Watch,
    approved: bool,
) -> Result<New, Rejection> {
    let key = args.key.filter(|key| !key.trim().is_empty());
    let note = args.note.trim().to_owned();
    if note.is_empty() {
        return Err(bad("say in `note` what you are waiting for"));
    }
    let seconds = |secs: u64| {
        i64::try_from(secs.saturating_mul(1000)).unwrap_or(i64::MAX)
    };
    let (spec, timeout_ms) = match args.kind.as_str() {
        "timer" => {
            let Some(after) = args.after_s else {
                return Err(bad("a timer needs `after_s`"));
            };
            if after == 0 || after > MOST_TIMEOUT_SECS {
                return Err(bad(
                    "`after_s` is from 1 second to a week"
                ));
            }
            (Spec::Timer, seconds(after))
        }
        "command" => {
            let Some(command) = args
                .command
                .filter(|command| !command.trim().is_empty())
            else {
                return Err(bad("a command watch needs `command`"));
            };
            let interval = args.interval_s.unwrap_or(INTERVAL_SECS);
            if interval < LEAST_INTERVAL_SECS {
                return Err(bad(&format!(
                    "`interval_s` is at least {LEAST_INTERVAL_SECS}"
                )));
            }
            let timeout = args.timeout_s.unwrap_or(TIMEOUT_SECS);
            if timeout == 0 || timeout > MOST_TIMEOUT_SECS {
                return Err(bad(
                    "`timeout_s` is from 1 second to a week"
                ));
            }
            let until =
                match args.until.as_deref().unwrap_or("exit0") {
                    "exit0" => Until::Exit0,
                    "change" => Until::Change,
                    "match" => {
                        let Some(pattern) = args.pattern else {
                            return Err(bad(
                                "`until` `match` needs `pattern`"
                            ));
                        };
                        if regex::Regex::new(&pattern).is_err() {
                            return Err(bad("`pattern` is not a \
                                            regular expression"));
                        }
                        Until::Match { pattern }
                    }
                    _ => {
                        return Err(bad(
                            "`until` is `exit0`, `match` or `change`"
                        ));
                    }
                };
            (
                Spec::Command {
                    command,
                    interval_s: interval,
                    until,
                    network: args.network,
                    approved,
                },
                seconds(timeout),
            )
        }
        _ => return Err(bad("`kind` is `timer` or `command`")),
    };
    Ok(New {
        agent,
        key,
        note,
        spec,
        timeout_ms,
    })
}

/// The id in `text`: `watch#7` or `7`.
fn id_of(text: &str) -> Option<WatchId> {
    text.trim()
        .trim_start_matches("watch#")
        .parse()
        .ok()
        .map(WatchId)
}

impl Core<'_, '_> {
    /// Registers a watch for the calling agent, the call's gate
    /// having let its command, if any, run.
    pub(super) fn watch(
        &mut self,
        call: &Call<'_>,
        args: Watch,
    ) -> Done<String> {
        let agent = call.conversation.agent;
        // The gate let it run: a chief approved a command that
        // waited for one.
        let layout = self.realm.layout().clone();
        let db = self.realm.store().connection();
        let approved = crate::calls::place::of(db, &layout, agent)?
            .holds_commands();
        let new = match read(agent, args, approved) {
            Ok(new) => new,
            Err(rejection) => reject!(rejection),
        };
        self.carry(call, |cx, _| {
            let registered = crate::realm::change::done!(
                watches::register(cx, new)
            );
            let watch = registered.watch;
            let how = if registered.deduplicated {
                "You already have it"
            } else {
                "Watching"
            };
            Ok(Ok(format!(
                "{how}: {}. End your turn; you are woken in this \
                 conversation once, when it fires, fails or times \
                 out.",
                watch.address()
            )))
        })
    }

    pub(super) fn read_watches(
        &mut self,
        call: &Call<'_>,
    ) -> Done<String> {
        let agent = call.conversation.agent;
        let db = self.realm.store().connection();
        let listed = watches::listing(db, agent)?;
        if listed.is_empty() {
            return Ok(Ok("You have no watches.".into()));
        }
        let now = clock::now();
        let lines = listed
            .iter()
            .map(|watch| {
                let due = if watch.state == watches::State::Active {
                    format!(
                        ", times out in {}s",
                        (watch.timeout_at - now).max(0) / 1000
                    )
                } else {
                    String::new()
                };
                format!(
                    "{} {}: {}{}{}{}",
                    watch.address(),
                    watch.state,
                    watch.note,
                    watch
                        .key
                        .as_ref()
                        .map(|key| format!(" (key `{key}`)"))
                        .unwrap_or_default(),
                    due,
                    watch
                        .outcome
                        .as_ref()
                        .map(|how| format!(" — {how}"))
                        .unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>();
        Ok(Ok(lines.join("\n")))
    }

    pub(super) fn cancel_watch(
        &mut self,
        call: &Call<'_>,
        args: CancelWatch,
    ) -> Done<String> {
        let agent = call.conversation.agent;
        let Some(id) = id_of(&args.id) else {
            reject!(Rejection::NoWatch { id: args.id });
        };
        self.carry(call, |cx, _| {
            let watch = crate::realm::change::done!(watches::cancel(
                cx, agent, id
            ));
            Ok(Ok(format!("Cancelled {}.", watch.address())))
        })
    }
}
