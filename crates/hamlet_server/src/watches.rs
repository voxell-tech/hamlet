//! Watches (W1-W5): the server checks what an agent asked it to
//! watch while the agent's turn is over, and wakes its conversation
//! once. The rows and their states are `society/watches.rs`; this is
//! the timer that makes them due and the polls that run off the loop.
//! One timer serves them all: the runner sleeps until the soonest
//! poll or deadline, so nothing runs on a tick.

use std::time::{Duration, Instant};

use anyhow::Result;
use hamlet_protocol::client::Permission;
use hamlet_store::ids::{Actor, WatchId};
use serde_json::{Map, Value, json};

use crate::app::clock;
use crate::app::tasks::BackgroundResult;
use crate::app::timers::AddTimer;
use crate::calls::place;
use crate::conversations::{Kind, chats};
use crate::core::Core;
use crate::society::oversight::gate;
use crate::society::watches::{self, Polled, Spec, Watch};
use crate::tools::builtin::Network;

/// The seconds one poll's command may run.
const POLL_SECS: u64 = 60;

pub(crate) fn plugin(app: &mut bevy_app::App) {
    app.add_systems(bevy_app::Startup, forget_polls)
        .add_timer(next_due, tick);
}

/// A poll that ran when the server stopped did not end: its watch is
/// due again.
fn forget_polls(mut core: Core) -> bevy_ecs::error::Result {
    watches::forget_polls(core.realm.store().connection())?;
    Ok(())
}

/// When the soonest watch is next due.
fn next_due(mut core: Core) -> Option<Instant> {
    let db = core.realm.store().connection();
    let slot_free = watches::polling(db).ok()? < watches::MOST_POLLS;
    let at = watches::next_due(db, slot_free).ok().flatten()?;
    let ahead = at - clock::now();
    let now = Instant::now();
    // One already due is in the past, so the runner finds it due
    // when it looks again; "now" would be later than that look.
    Some(match u64::try_from(ahead) {
        Ok(ahead) => now + Duration::from_millis(ahead),
        Err(_) => now
            .checked_sub(Duration::from_millis(
                ahead.unsigned_abs() + 1,
            ))
            .unwrap_or(now),
    })
}

/// Ends the watches whose time ran out and polls the ones whose
/// poll came.
fn tick(mut core: Core) -> Result<()> {
    let now = clock::now();
    let due = watches::due(core.realm.store().connection(), now)?;
    let mut running =
        watches::polling(core.realm.store().connection())?;
    for watch in due {
        let id = watch.id;
        let done = if watch.timeout_at <= now {
            core.change(Actor::Realm, |cx, env| {
                watches::expired(cx, env, id)
            })
            .map(drop)
        } else if running >= watches::MOST_POLLS {
            // Later, when a poll has ended: it is due still.
            continue;
        } else {
            running += 1;
            core.poll_watch(&watch)
        };
        // One watch that cannot be handled ends as failed and
        // does not keep the others from theirs, or stay due.
        if let Err(error) = done {
            let why =
                format!("the server could not run it: {error:#}");
            core.change(Actor::Realm, |cx, env| {
                watches::failed(cx, env, id, &why)
            })?;
        }
    }
    Ok(())
}

impl Core<'_, '_> {
    /// Starts the poll of `watch`, off the loop, unless the agent's
    /// permissions no longer let its command run.
    fn poll_watch(&mut self, watch: &Watch) -> Result<()> {
        let Spec::Command {
            command,
            network,
            approved,
            ..
        } = watch.spec()?
        else {
            return Ok(());
        };
        let layout = self.realm.layout().clone();
        let allow_net = self.env.settings.allow_net;
        let db = self.realm.store().connection();
        let at = place::of(db, &layout, watch.agent)?;
        let granted = match chats::of(db, watch.agent)? {
            Some(conversation) => {
                gate::session_granted(db, conversation)?.1
            }
            None => false,
        };
        let reach = allow_net
            || at.access.is_full()
            || gate::has_grant(
                db,
                watch.agent,
                &Permission::Network,
            )?;
        let refusal = if at.holds_commands() && !approved && !granted
        {
            Some(
                "the agent's commands now wait for a chief, and \
                 this one was not approved",
            )
        } else if network && !reach {
            Some("the network is no longer open to the agent")
        } else {
            None
        };
        if let Some(why) = refusal {
            return self.change(Actor::Realm, |cx, env| {
                watches::failed(cx, env, watch.id, why)
            });
        }
        let id = watch.id;
        let began = self.change(Actor::Realm, |cx, _| {
            watches::begin_poll(cx.db, id)
        })?;
        if !began {
            return Ok(());
        }
        let Ok((session, worktree)) = self.tools_for(
            watch.agent,
            Kind::Chat,
            at.place,
            Network::of(network),
        ) else {
            // The poll never began: it is due again, and the error
            // counts toward the watch's three.
            return self.change(Actor::Realm, |cx, env| {
                watches::polled(
                    cx,
                    env,
                    id,
                    Polled::Error {
                        why: "the agent's tools could not be made"
                            .into(),
                    },
                )
                .map(drop)
            });
        };
        // A remote session runs Bash only; a local one, this
        // machine's shell.
        let tool = if worktree.is_some() {
            "bash"
        } else {
            self.tools
                .shells
                .dialect()
                .map_or("bash", |dialect| dialect.tool())
        };
        let secrets = self.credentials.secrets();
        let arguments = json!({
            "command": command,
            "timeout": POLL_SECS,
        })
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
        self.later.spawn(async move {
            if let Some(worktree) = &worktree
                && let Err(error) = worktree.in_step().await
            {
                return BackgroundResult::Polled {
                    watch: id,
                    polled: Polled::Error {
                        why: format!(
                            "the remote workspace could not take \
                             the worktree in: {error:#}"
                        ),
                    },
                };
            }
            let outcome =
                session.run(&secrets, tool, &arguments, None).await;
            let exit = outcome
                .details
                .as_ref()
                .and_then(|details| details.get("exitCode"))
                .and_then(Value::as_i64);
            // The shell leaves the exit code negative when the
            // command timed out or did not start; its output proves
            // nothing.
            let mut polled = match exit {
                Some(exit) if exit >= 0 => Polled::Ran {
                    exit,
                    output: outcome.text,
                },
                _ => Polled::Error {
                    why: watches::tail(&outcome.text),
                },
            };
            // What the command wrote is in the agent's memory when
            // the wake turn begins.
            if let Some(worktree) = &worktree
                && let Err(error) = worktree.pull().await
            {
                polled = Polled::Error {
                    why: hamlet_sandbox::scrub::scrub_text(
                        &secrets,
                        &format!(
                            "the worktree could not be brought \
                             home: {error:#}"
                        ),
                    ),
                };
            }
            BackgroundResult::Polled { watch: id, polled }
        });
        Ok(())
    }

    /// Writes what a poll found, waking the agent when it ends the
    /// watch.
    pub(crate) fn watch_polled(
        &mut self,
        watch: WatchId,
        polled: Polled,
    ) -> Result<()> {
        self.change(Actor::Realm, |cx, env| {
            watches::polled(cx, env, watch, polled).map(drop)
        })
    }
}
