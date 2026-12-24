//! A local realm's server, held by a handle on its process from when
//! it answers until that process ends. The handle names that process
//! alone, so the end it reports is the server's, and an id the system
//! assigns another process afterwards fools nothing.

#![cfg_attr(
    not(any(target_os = "linux", target_os = "android", windows)),
    expect(
        unsafe_code,
        reason = "a kqueue is told of a process and read in calls \
                  rustix marks unsafe"
    )
)]

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
#[cfg(unix)]
use rustix::process::Signal;
use tokio::time::{Instant, sleep, timeout};

use super::{ANSWERS_WITHIN, Found, inspect, running};
use crate::client::{self, ServerAddress};

/// How a held server fares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    /// It answered a client.
    Answering,
    /// It did not answer a client in time.
    Silent,
    /// It took down its record, as it does while it stops.
    Stopping,
}

/// The server of a local realm, held until its process ends.
pub struct Held {
    /// The realm's folder, which holds the server's record.
    home: PathBuf,
    pid: u32,
    address: ServerAddress,
    process: sys::Process,
}

/// How long [`Held::find`] asks a server that does not answer before
/// it gives up: a moment's silence is not a server that hangs.
const FIND_FOR: Duration = Duration::from_secs(30);

impl Held {
    /// The server of `home`, held, or `None` when none serves. A
    /// server that answers no client for 30 seconds is an error:
    /// one never heard from is not known to be the process its record
    /// names.
    pub async fn find(home: &Path) -> Result<Option<Self>> {
        let Some(record) = running(home)? else {
            return Ok(None);
        };
        let Some(process) = sys::Process::open(record.pid)? else {
            return Ok(None);
        };
        let deadline = Instant::now() + FIND_FOR;
        loop {
            // Answering after the handle is open shows that the
            // handle names the server, not a process given its id
            // since, unless the held process has ended by then.
            match inspect(home).await {
                Ok(Some(Found {
                    record: again,
                    address,
                    ..
                })) if again.pid == record.pid
                    && !process.has_ended(Duration::ZERO)? =>
                {
                    return Ok(Some(Self {
                        home: home.to_path_buf(),
                        pid: record.pid,
                        address,
                        process,
                    }));
                }
                Ok(_) => return Ok(None),
                Err(_) if process.has_ended(Duration::ZERO)? => {
                    return Ok(None);
                }
                Err(error) if Instant::now() >= deadline => {
                    return Err(error);
                }
                Err(_) => sleep(Duration::from_secs(1)).await,
            }
        }
    }

    /// The address the server answers on.
    pub fn address(&self) -> &ServerAddress {
        &self.address
    }

    /// Waits `within` at most for the server's process to end, and
    /// says whether it has.
    pub fn has_ended(&self, within: Duration) -> Result<bool> {
        Ok(self.process.has_ended(within)?)
    }

    /// How the server fares: by its record, and whether it answers.
    /// Its process is held, so who answers needs no proof again.
    pub async fn condition(&self) -> Condition {
        if matches!(running(&self.home), Ok(None)) {
            return Condition::Stopping;
        }
        let answer =
            timeout(ANSWERS_WITHIN, client::knock(&self.address));
        if matches!(answer.await, Ok(Ok(()))) {
            Condition::Answering
        } else {
            Condition::Silent
        }
    }

    /// Asks the server to stop as `hamlet stop` does: SIGTERM, on
    /// which it stops in order. Windows has no such ask, so there it
    /// ends at once.
    pub fn ask_to_stop(&self) -> Result<()> {
        #[cfg(unix)]
        self.process.signal(Signal::TERM)?;
        #[cfg(windows)]
        self.process.end()?;
        Ok(())
    }

    /// Ends the server at once, stopping or not. On Unix what it
    /// started is left as a crash leaves it; on Windows its job ends
    /// all of it.
    pub fn force_stop(&self) -> Result<()> {
        #[cfg(unix)]
        self.process.signal(Signal::KILL)?;
        #[cfg(windows)]
        self.process.end()?;
        Ok(())
    }

    /// Removes the server's record once the server has ended, if it
    /// still names the server: a server ended at once leaves it.
    pub fn forget(&self) -> Result<()> {
        if !running(&self.home)?
            .is_some_and(|record| record.pid == self.pid)
        {
            return Ok(());
        }
        match fs::remove_file(self.home.join("server.json")) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(error.into())
            }
            _ => Ok(()),
        }
    }
}

/// A pidfd, which polls readable once its process ends.
#[cfg(any(target_os = "linux", target_os = "android"))]
mod sys {
    use std::io;
    use std::os::fd::OwnedFd;
    use std::time::Duration;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use rustix::io::Errno;
    use rustix::process::{
        PidfdFlags, Signal, pidfd_open, pidfd_send_signal,
    };

    pub(super) struct Process(OwnedFd);

    impl Process {
        /// The process `pid`, or `None` when none runs.
        pub(super) fn open(pid: u32) -> io::Result<Option<Self>> {
            let Some(pid) = super::super::process(pid) else {
                return Ok(None);
            };
            match pidfd_open(pid, PidfdFlags::empty()) {
                Ok(fd) => Ok(Some(Self(fd))),
                Err(Errno::SRCH) => Ok(None),
                Err(error) => Err(error.into()),
            }
        }

        pub(super) fn has_ended(
            &self,
            within: Duration,
        ) -> io::Result<bool> {
            let within = Timespec::try_from(within)
                .map_err(io::Error::other)?;
            let mut watched = [PollFd::new(&self.0, PollFlags::IN)];
            match poll(&mut watched, Some(&within)) {
                Ok(ready) => Ok(ready > 0),
                Err(Errno::INTR) => Ok(false),
                Err(error) => Err(error.into()),
            }
        }

        pub(super) fn signal(
            &self,
            signal: Signal,
        ) -> io::Result<()> {
            match pidfd_send_signal(&self.0, signal) {
                Ok(()) | Err(Errno::SRCH) => Ok(()),
                Err(error) => Err(error.into()),
            }
        }
    }
}

/// A kqueue notified of its process's exit. It tells it once, so the
/// end is kept once read; the thread that signals the process reads
/// it while another waits, hence the atomic.
#[cfg(all(
    unix,
    not(any(target_os = "linux", target_os = "android"))
))]
mod sys {
    use std::mem::MaybeUninit;
    use std::os::fd::OwnedFd;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use std::{io, ptr};

    use rustix::event::kqueue::{
        Event, EventFilter, EventFlags, ProcessEvents, kevent, kqueue,
    };
    use rustix::io::Errno;
    use rustix::process::{Pid, Signal, kill_process};

    pub(super) struct Process {
        pid: Pid,
        queue: OwnedFd,
        has_ended: AtomicBool,
    }

    impl Process {
        /// The process `pid`, or `None` when none runs.
        pub(super) fn open(pid: u32) -> io::Result<Option<Self>> {
            let Some(pid) = super::super::process(pid) else {
                return Ok(None);
            };
            let queue = kqueue()?;
            let exit = Event::new(
                EventFilter::Proc {
                    pid,
                    flags: ProcessEvents::EXIT,
                },
                EventFlags::ADD | EventFlags::ONESHOT,
                ptr::null_mut(),
            );
            let mut none: [MaybeUninit<Event>; 0] = [];
            // SAFETY: the event names a process, no file descriptor.
            match unsafe {
                kevent(
                    &queue,
                    &[exit],
                    &mut none,
                    Some(Duration::ZERO),
                )
            } {
                Ok(_) => Ok(Some(Self {
                    pid,
                    queue,
                    has_ended: AtomicBool::new(false),
                })),
                Err(Errno::SRCH) => Ok(None),
                Err(error) => Err(error.into()),
            }
        }

        pub(super) fn has_ended(
            &self,
            within: Duration,
        ) -> io::Result<bool> {
            if self.has_ended.load(Ordering::Acquire) {
                return Ok(true);
            }
            let mut events = [MaybeUninit::<Event>::uninit()];
            // SAFETY: the queue's one event names a process, no file
            // descriptor.
            let has_ended = match unsafe {
                kevent(&self.queue, &[], &mut events, Some(within))
            } {
                Ok((read, _)) => !read.is_empty(),
                Err(Errno::INTR) => false,
                Err(error) => return Err(error.into()),
            };
            if has_ended {
                self.has_ended.store(true, Ordering::Release);
            }
            Ok(has_ended)
        }

        /// Signals the process unless the kqueue tells its end. No
        /// call signals a process by anything but its id here, so an
        /// id the system assigns another process between that look
        /// and the signal is not told apart; macOS assigns ids in
        /// sequence, so that needs every id used within that moment.
        pub(super) fn signal(
            &self,
            signal: Signal,
        ) -> io::Result<()> {
            if self.has_ended(Duration::ZERO)? {
                return Ok(());
            }
            match kill_process(self.pid, signal) {
                Ok(()) | Err(Errno::SRCH) => Ok(()),
                Err(error) => Err(error.into()),
            }
        }
    }
}

/// A process handle, signalled once its process ends.
#[cfg(windows)]
mod sys {
    use std::io;
    use std::os::windows::io::OwnedHandle;
    use std::time::Duration;

    use super::super::{is_alive, kernel32};

    pub(super) struct Process(OwnedHandle);

    impl Process {
        /// The process `pid`, or `None` when none runs.
        pub(super) fn open(pid: u32) -> io::Result<Option<Self>> {
            match kernel32::open_held(pid) {
                Ok(handle) => Ok(Some(Self(handle))),
                Err(_) if !is_alive(pid) => Ok(None),
                Err(error) => Err(error),
            }
        }

        pub(super) fn has_ended(
            &self,
            within: Duration,
        ) -> io::Result<bool> {
            kernel32::has_ended(&self.0, within)
        }

        pub(super) fn end(&self) -> io::Result<()> {
            if self.has_ended(Duration::ZERO)? {
                return Ok(());
            }
            kernel32::end(&self.0)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;
    use std::time::Duration;

    use rustix::process::Signal;

    use super::sys;

    #[test]
    fn a_held_process_tells_its_end_and_keeps_it() {
        let mut child =
            Command::new("sleep").arg("300").spawn().unwrap();
        let process = sys::Process::open(child.id())
            .unwrap()
            .expect("sleep runs");
        assert!(!process.has_ended(Duration::ZERO).unwrap());
        process.signal(Signal::KILL).unwrap();
        assert!(process.has_ended(Duration::from_secs(10)).unwrap());
        child.wait().unwrap();
        assert!(process.has_ended(Duration::ZERO).unwrap());
        // An ended process takes no signal, and that is no failure.
        process.signal(Signal::KILL).unwrap();
    }
}
