//! Work off the loop: what awaits the remote workspace or the disk
//! runs as a task, started once the input that set it off is kept,
//! and its result comes back as an input of its own, so no handler
//! awaits.

use std::future::Future;
use std::sync::{Mutex, PoisonError};

use bevy_app::{App, PreUpdate};
use bevy_ecs::error::Result;
use bevy_ecs::message::{Message, Messages};
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::schedule::common_conditions::on_message;
use bevy_ecs::system::{Commands, Res, ResMut};
use futures::future::BoxFuture;
use hamlet_protocol::client::{
    ServerMessage, SettingsViewWorkspaceMove,
};
use hamlet_protocol::runtime::RuntimeMessage;

use super::input::InputSender;
use crate::calls::CallId;
use crate::calls::looks::Found;
use crate::core::{Core, UnpushedWorktree};
use crate::runtimes::handlers;

/// Where tasks send their results, as inputs, and the system that
/// takes them in.
pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<BackgroundWork>()
        .add_message::<BackgroundFinished>()
        .add_systems(
            PreUpdate,
            take_in_finished.run_if(on_message::<BackgroundFinished>),
        );
}

/// A task finished, with what it awaited off the loop.
#[derive(Message)]
pub(crate) struct BackgroundFinished(pub BackgroundResult);

/// Reads what a task finished with. A look's finding is kept for
/// its call, and the runtime's request for the call is heard again,
/// so its system finds it.
fn take_in_finished(
    mut finished: ResMut<Messages<BackgroundFinished>>,
    mut core: Core,
    mut commands: Commands,
) -> Result {
    finished
        .drain()
        .try_for_each(|BackgroundFinished(finished)| {
            match finished {
                BackgroundResult::Reply { client, message } => {
                    core.answer(client, message)?;
                }
                BackgroundResult::Moving { progress, answer } => {
                    core.remote.moving.0 = Some(progress);
                    core.changed.state_changed_outside_change = true;
                    if let Some((client, message)) = answer {
                        core.answer(client, message)?;
                    }
                }
                BackgroundResult::Polled { watch, polled } => {
                    core.watch_polled(watch, polled)?;
                }
                BackgroundResult::Looked { call, found, again } => {
                    if let Some(receiver) =
                        core.looks.found(call, found)
                    {
                        core.remote
                            .unpushed
                            .write(UnpushedWorktree(receiver));
                    }
                    // A runtime that started again since sends it
                    // again.
                    if core.runtimes.generation(again.from)
                        == Some(again.generation)
                    {
                        handlers::write(
                            &mut commands,
                            again.from,
                            again.message,
                        );
                    }
                }
            }
            Ok(())
        })
}

/// A task's result.
pub(crate) enum BackgroundResult {
    /// A message for a client, such as an image it requested to read.
    Reply { client: u64, message: ServerMessage },
    /// The progress of moving the worktrees, and the answer once it
    /// is over.
    Moving {
        progress: SettingsViewWorkspaceMove,
        answer: Option<(u64, ServerMessage)>,
    },
    /// A poll of a watch's command ended.
    Polled {
        watch: hamlet_store::ids::WatchId,
        polled: crate::society::watches::Polled,
    },
    /// A look's finding for a call. The runtime's request for the
    /// call runs again, `again`, and finds it.
    Looked {
        call: CallId,
        found: Found,
        again: RunAgainRequest,
    },
}

/// A runtime's request to run again: the runtime, the process that
/// sent it, and the message.
pub(crate) struct RunAgainRequest {
    pub from: bevy_ecs::entity::Entity,
    pub generation: u64,
    pub message: RuntimeMessage,
}

/// The tasks an input set off, and where they send what they
/// finished with. A task starts once its input is kept, so a failed
/// input sets none off.
#[derive(Resource, Default)]
pub(crate) struct BackgroundWork {
    /// Reached only through `&mut`; the lock makes it `Sync`.
    queued_work: Mutex<Vec<QueuedWork>>,
}

/// A task to start, given where it sends what it finishes with.
type QueuedWork =
    Box<dyn FnOnce(InputSender) -> BoxFuture<'static, ()> + Send>;

/// A task's way to send more than one result.
#[derive(Clone)]
pub(crate) struct BackgroundReporter(InputSender);

impl BackgroundReporter {
    pub fn send(&self, finished: BackgroundResult) {
        // The runner is gone only as the server stops.
        let _ = self.0.send(BackgroundFinished(finished));
    }
}

impl BackgroundWork {
    fn queued(&mut self) -> &mut Vec<QueuedWork> {
        self.queued_work
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work` on a task once the input is kept; what it
    /// finishes with is an input.
    pub fn spawn(
        &mut self,
        work: impl Future<Output = BackgroundResult> + Send + 'static,
    ) {
        self.queued().push(Box::new(|inputs: InputSender| {
            Box::pin(async move {
                let _ = inputs.send(BackgroundFinished(work.await));
            })
        }));
    }

    /// Runs the work `make` returns on a task once the input is kept,
    /// which reports as it goes.
    pub fn spawn_many<Work>(
        &mut self,
        make: impl FnOnce(BackgroundReporter) -> Work + Send + 'static,
    ) where
        Work: Future<Output = ()> + Send + 'static,
    {
        self.queued().push(Box::new(|inputs: InputSender| {
            Box::pin(make(BackgroundReporter(inputs)))
        }));
    }

    /// Drops the tasks of an input that failed.
    pub fn discard(&mut self) {
        self.queued().clear();
    }
}

/// Starts the tasks the kept input set off.
pub(crate) fn start(
    mut later: ResMut<BackgroundWork>,
    inputs: Res<InputSender>,
) {
    for work in later.queued().drain(..) {
        tokio::spawn(work(inputs.clone()));
    }
}
