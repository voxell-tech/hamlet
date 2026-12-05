//! Windows: each command runs in a Job Object of its own. It starts
//! suspended and joins its job before its first instruction, so
//! nothing it starts runs outside the job, and ending the job ends
//! all of it. A terminal's command starts the same way, on a
//! pseudoconsole.

#![expect(
    unsafe_code,
    reason = "the Win32 job, thread, pipe and pseudoconsole calls"
)]

use std::collections::BTreeMap;
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{
    AsRawHandle as _, BorrowedHandle, FromRawHandle as _,
    HandleOrInvalid, HandleOrNull, IntoRawHandle as _, OwnedHandle,
    RawHandle,
};
use std::os::windows::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::{io, iter};

use tokio::io::{
    AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, DuplexStream,
    duplex,
};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout};
use tokio::runtime::Handle;
use tokio::sync::watch;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON,
    ResizePseudoConsole,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32,
    Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT,
    JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_TIME, JOBOBJECT_BASIC_PROCESS_ID_LIST,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    OpenProcess, OpenThread, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, THREAD_SUSPEND_RESUME,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::process::pty::{self, Size};
use crate::process::{Command, Limits};

/// A command's job and the leader it was started with.
pub(crate) struct Group {
    job: Job,
    leader: Leader,
    /// tokio forgets the id once the leader has been waited for.
    leader_id: u32,
    /// The leader's own handle, which tokio closes once it has
    /// waited for it. Held, it keeps the leader's id from another
    /// process.
    _holds_id: OwnedHandle,
}

enum Leader {
    Child(Box<Child>),
    /// A terminal's leader, whose exit code is sent as it exits.
    Terminal(watch::Receiver<Option<u32>>),
}

impl Group {
    pub(crate) fn kill(&mut self) {
        self.job.terminate();
    }

    pub(crate) async fn exited(&mut self) -> io::Result<ExitStatus> {
        match &mut self.leader {
            Leader::Child(child) => child.wait().await,
            Leader::Terminal(exit) => {
                let code =
                    exit.wait_for(Option::is_some).await.map_err(
                        |_| io::Error::other("the terminal stopped"),
                    )?;
                Ok(ExitStatus::from_raw((*code).unwrap_or(1)))
            }
        }
    }

    /// Whether a process of the job other than its exited leader
    /// still runs. Kept when unknown, as ending them reaches only
    /// this job.
    pub(crate) fn is_running(&self) -> bool {
        self.job.members().is_none_or(|ids| {
            ids.iter().any(|&id| id != self.leader_id)
        })
    }

    /// Returns once they have exited: the system ends them after the
    /// call, and until then they hold their working folders, which
    /// the job's list stops naming first.
    pub(crate) fn hang_up(self) {
        self.end();
    }

    pub(crate) fn end(self) {
        let ending = self
            .job
            .members()
            .unwrap_or_default()
            .into_iter()
            .filter(|&id| id != self.leader_id)
            .filter_map(waitable)
            .collect::<Vec<_>>();
        self.job.terminate();
        for process in ending {
            // SAFETY: the call only reads the handle.
            unsafe {
                WaitForSingleObject(process.as_raw_handle(), 2000)
            };
        }
    }
}

/// The process `id`, opened only to wait for its exit.
fn waitable(id: u32) -> Option<OwnedHandle> {
    // SAFETY: the call returns a new handle or null.
    let process = unsafe {
        HandleOrNull::from_raw_handle(OpenProcess(
            PROCESS_SYNCHRONIZE,
            0,
            id,
        ))
    };
    OwnedHandle::try_from(process).ok()
}

struct Job(OwnedHandle);

impl Job {
    fn new(
        info: &JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    ) -> io::Result<Self> {
        // SAFETY: with no name and no attributes the call only makes
        // a job, and returns a new handle or null.
        let job = unsafe {
            HandleOrNull::from_raw_handle(CreateJobObjectW(
                std::ptr::null(),
                std::ptr::null(),
            ))
        };
        let job = OwnedHandle::try_from(job)
            .map_err(|_| io::Error::last_os_error())?;
        // SAFETY: the call reads `size_of_val(info)` bytes of `info`.
        let done = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(info).cast(),
                size_of_val(info) as u32,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(job))
    }

    fn assign(&self, process: RawHandle) -> io::Result<()> {
        // SAFETY: the call only reads both handles, open for its
        // length.
        let done = unsafe {
            AssignProcessToJobObject(self.0.as_raw_handle(), process)
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn terminate(&self) {
        // SAFETY: the call only reads the handle.
        unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }

    /// The ids of the job's processes, none when unknown or more than
    /// 32.
    fn members(&self) -> Option<Vec<u32>> {
        #[repr(C)]
        struct Ids {
            list: JOBOBJECT_BASIC_PROCESS_ID_LIST,
            more: [usize; 31],
        }
        let mut ids = Ids {
            list: JOBOBJECT_BASIC_PROCESS_ID_LIST::default(),
            more: [0; 31],
        };
        // SAFETY: the call writes at most `size_of::<Ids>()` bytes
        // into `ids`, whose ids follow the list's first one.
        let done = unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicProcessIdList,
                std::ptr::from_mut(&mut ids).cast(),
                size_of::<Ids>() as u32,
                std::ptr::null_mut(),
            )
        };
        let listed = ids.list.NumberOfProcessIdsInList;
        (done != 0 && listed == ids.list.NumberOfAssignedProcesses)
            .then(|| {
                iter::once(ids.list.ProcessIdList[0])
                    .chain(ids.more)
                    .take(listed as usize)
                    .map(|id| id as u32)
                    .collect()
            })
    }
}

fn limits_of(
    flags: JOB_OBJECT_LIMIT,
) -> JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = flags;
    info
}

pub(crate) fn spawn(
    command: Command<'_>,
    limits: &Limits,
) -> io::Result<(Group, Option<ChildStdin>, ChildStdout, ChildStderr)>
{
    let mut info = limits_of(
        JOB_OBJECT_LIMIT_PROCESS_TIME
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    );
    let basic = &mut info.BasicLimitInformation;
    // In ticks of 100 ns, of user time.
    basic.PerProcessUserTimeLimit =
        i64::try_from(limits.cpu_secs.saturating_mul(10_000_000))
            .unwrap_or(i64::MAX);
    basic.ActiveProcessLimit =
        u32::try_from(limits.max_procs).unwrap_or(u32::MAX);
    let job = Job::new(&info)?;
    let mut spawn = tokio::process::Command::new(&command.argv[0]);
    spawn
        .args(&command.argv[1..])
        .env_clear()
        .envs(command.env)
        .current_dir(command.cwd)
        .stdin(command.stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A leader that fails to join its job is dropped suspended,
        // and killed.
        .kill_on_drop(true)
        .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    let mut leader = spawn.spawn()?;
    let (Some(leader_id), Some(handle)) =
        (leader.id(), leader.raw_handle())
    else {
        unreachable!("a leader that has not run has not exited");
    };
    // SAFETY: the handle is the leader's, open while `leader` lives.
    let holds_id = unsafe { BorrowedHandle::borrow_raw(handle) }
        .try_clone_to_owned()?;
    job.assign(handle)?;
    resume(leader_id)?;
    let (Some(stdout), Some(stderr)) =
        (leader.stdout.take(), leader.stderr.take())
    else {
        unreachable!("both outputs are piped");
    };
    let stdin = leader.stdin.take();
    Ok((
        Group {
            job,
            leader: Leader::Child(Box::new(leader)),
            leader_id,
            _holds_id: holds_id,
        },
        stdin,
        stdout,
        stderr,
    ))
}

/// Resumes the threads of the suspended process `id`. Neither std
/// nor tokio hands out the handle of the thread it started.
fn resume(id: u32) -> io::Result<()> {
    // SAFETY: the call returns a new handle or an invalid one.
    let snapshot = unsafe {
        HandleOrInvalid::from_raw_handle(CreateToolhelp32Snapshot(
            TH32CS_SNAPTHREAD,
            0,
        ))
    };
    let snapshot = OwnedHandle::try_from(snapshot)
        .map_err(|_| io::Error::last_os_error())?;
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..THREADENTRY32::default()
    };
    let mut resumed = false;
    for next in iter::once(Thread32First as Walk)
        .chain(iter::repeat(Thread32Next as Walk))
    {
        // SAFETY: the call writes only `entry`, whose size it reads
        // from `dwSize`.
        if unsafe { next(snapshot.as_raw_handle(), &raw mut entry) }
            == 0
        {
            break;
        }
        if entry.th32OwnerProcessID == id {
            resume_thread(entry.th32ThreadID)?;
            resumed = true;
        }
    }
    if resumed {
        Ok(())
    } else {
        Err(io::Error::other("the command's thread was not found"))
    }
}

type Walk = unsafe extern "system" fn(
    RawHandle,
    *mut THREADENTRY32,
) -> windows_sys::core::BOOL;

fn resume_thread(id: u32) -> io::Result<()> {
    // SAFETY: the call returns a new handle or null.
    let thread = unsafe {
        HandleOrNull::from_raw_handle(OpenThread(
            THREAD_SUSPEND_RESUME,
            0,
            id,
        ))
    };
    let thread = OwnedHandle::try_from(thread)
        .map_err(|_| io::Error::last_os_error())?;
    // SAFETY: the call only reads the handle.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Puts this process in a job that kills everything in it when its
/// last handle closes. The handle is never closed by hand: the
/// system closes it as this process exits, however it exits.
pub(crate) fn reap_with_server() -> io::Result<()> {
    let job =
        Job::new(&limits_of(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE))?;
    // SAFETY: the call returns a constant that names this process.
    job.assign(unsafe { GetCurrentProcess() })?;
    let _ = job.0.into_raw_handle();
    Ok(())
}

pub(crate) fn limited(
    _limits: &Limits,
    argv: &[String],
) -> Vec<String> {
    argv.to_vec()
}

/// No job limit bounds the size of a file.
pub(crate) fn unenforced(
    _limits: &Limits,
) -> &'static [&'static str] {
    &["max_file_mb"]
}

pub(crate) fn is_executable(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

/// What the pipes between a terminal and its threads hold at most.
const PIPE_BUFFER: usize = 64 * 1024;

/// A terminal's pseudoconsole, closed once. The leader's exit closes
/// it, which ends the output.
struct Console(Mutex<Option<HPCON>>);

impl Console {
    fn new(
        size: Size,
        input: &OwnedHandle,
        output: &OwnedHandle,
    ) -> io::Result<Self> {
        let mut console = 0;
        // SAFETY: the call reads both handles, open for its length,
        // and writes the new console to `console`.
        let made = unsafe {
            CreatePseudoConsole(
                coord(size),
                input.as_raw_handle(),
                output.as_raw_handle(),
                0,
                &raw mut console,
            )
        };
        check(made)?;
        Ok(Self(Mutex::new(Some(console))))
    }

    fn lock(&self) -> MutexGuard<'_, Option<HPCON>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn raw(&self) -> Option<HPCON> {
        *self.lock()
    }

    fn resize(&self, size: Size) -> io::Result<()> {
        // The lock is held, so the console is not closed meanwhile.
        let open = self.lock();
        let Some(console) = *open else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        // SAFETY: the console is open, as it is closed only by
        // taking it out of the lock.
        let resized =
            unsafe { ResizePseudoConsole(console, coord(size)) };
        check(resized)
    }

    /// Closes the console, which may wait until the output is read to
    /// its end.
    fn close(&self) {
        let console = self.lock().take();
        if let Some(console) = console {
            // SAFETY: taken out of the lock, the console is closed
            // only here, once.
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close();
    }
}

fn coord(size: Size) -> COORD {
    COORD {
        X: i16::try_from(size.cols).unwrap_or(i16::MAX),
        Y: i16::try_from(size.rows).unwrap_or(i16::MAX),
    }
}

fn check(result: windows_sys::core::HRESULT) -> io::Result<()> {
    if result >= 0 {
        return Ok(());
    }
    let code = result as u32;
    // An HRESULT that holds a Win32 error is 0x8007 and its code.
    Err(if code >> 16 == 0x8007 {
        io::Error::from_raw_os_error((code & 0xffff) as i32)
    } else {
        io::Error::other(format!("HRESULT {code:#010x}"))
    })
}

/// What is typed into a terminal, and the console to resize.
pub(crate) struct PtyInput {
    writer: DuplexStream,
    console: Arc<Console>,
}

pub(crate) type PtyOutput = DuplexStream;

impl AsyncWrite for PtyInput {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.writer).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_shutdown(cx)
    }
}

pub(crate) fn spawn_pty(
    command: pty::Command<'_>,
    size: Size,
) -> io::Result<(Group, PtyInput, PtyOutput)> {
    let runtime = Handle::try_current().map_err(io::Error::other)?;
    let line = command_line(command.argv)?;
    let program = resolve(&command.argv[0], command.env);
    let environment = environment_block(command.env)?;
    let directory = wide(command.cwd)?;
    let job =
        Job::new(&limits_of(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE))?;
    let (input_read, input_write) = pipe()?;
    let (output_read, output_write) = pipe()?;
    let console = Console::new(size, &input_read, &output_write)?;
    // The console holds its own ends from here.
    drop((input_read, output_write));
    let console = Arc::new(console);
    let (typed, writer) = duplex(PIPE_BUFFER);
    let (sink, output) = duplex(PIPE_BUFFER);
    // The output is read from the start: on older Windows closing
    // the console waits for it to be.
    pump_output(output_read, sink, runtime.clone());
    pump_input(input_write, typed, runtime);
    let (process, thread, leader_id) = create_process(
        program.as_deref(),
        line,
        &environment,
        &directory,
        &console,
    )?;
    let watched = match start(&job, &process, &thread) {
        Ok(watched) => watched,
        Err(error) => {
            // SAFETY: the call only reads the handle.
            unsafe { TerminateProcess(process.as_raw_handle(), 1) };
            return Err(error);
        }
    };
    let (exit, exited) = watch::channel(None);
    watch_exit(watched, Arc::clone(&console), exit);
    Ok((
        Group {
            job,
            leader: Leader::Terminal(exited),
            leader_id,
            _holds_id: process,
        },
        PtyInput { writer, console },
        output,
    ))
}

pub(crate) fn resize_pty(
    input: &PtyInput,
    size: Size,
) -> io::Result<()> {
    input.console.resize(size)
}

fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut read = std::ptr::null_mut();
    let mut write = std::ptr::null_mut();
    // SAFETY: with no attributes the call writes two new handles,
    // that no child inherits.
    let done = unsafe {
        CreatePipe(&raw mut read, &raw mut write, std::ptr::null(), 0)
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both are new handles, owned here alone.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        )
    })
}

/// Reads the console's output on a thread of its own, as an anonymous
/// pipe has no overlapped reads. The thread ends with the pipe, and
/// the output's end follows.
fn pump_output(
    pipe: OwnedHandle,
    mut sink: DuplexStream,
    runtime: Handle,
) {
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        let mut is_read = true;
        loop {
            let mut count = 0;
            // SAFETY: the call writes at most `buffer.len()` bytes
            // into `buffer`, and the count to `count`.
            let done = unsafe {
                ReadFile(
                    pipe.as_raw_handle(),
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    &raw mut count,
                    std::ptr::null_mut(),
                )
            };
            if done == 0 || count == 0 {
                break;
            }
            // What nobody reads is still taken from the pipe.
            let chunk = &buffer[..count as usize];
            if is_read
                && runtime.block_on(sink.write_all(chunk)).is_err()
            {
                is_read = false;
            }
        }
    });
}

/// Writes what is typed to the console's pipe on a thread of its
/// own, as an anonymous pipe has no overlapped writes. The thread
/// ends, and closes the pipe, once the input is dropped or shut down.
fn pump_input(
    pipe: OwnedHandle,
    mut source: DuplexStream,
    runtime: Handle,
) {
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            let Ok(count @ 1..) =
                runtime.block_on(source.read(&mut buffer))
            else {
                return;
            };
            let mut rest = &buffer[..count];
            while !rest.is_empty() {
                let mut written = 0;
                // SAFETY: the call reads at most `rest.len()` bytes
                // of `rest`, and writes the count to `written`.
                let done = unsafe {
                    WriteFile(
                        pipe.as_raw_handle(),
                        rest.as_ptr(),
                        rest.len() as u32,
                        &raw mut written,
                        std::ptr::null_mut(),
                    )
                };
                if done == 0 {
                    return;
                }
                rest = &rest[written as usize..];
            }
        }
    });
}

/// Waits for `process` to exit on a thread of its own, hands out its
/// exit code, then closes the console. A terminal's output ends only
/// with its console.
fn watch_exit(
    process: OwnedHandle,
    console: Arc<Console>,
    exit: watch::Sender<Option<u32>>,
) {
    std::thread::spawn(move || {
        // SAFETY: the call only reads the handle.
        unsafe {
            WaitForSingleObject(process.as_raw_handle(), INFINITE)
        };
        // A code that cannot be read is a failure.
        let mut code = 1;
        // SAFETY: the call writes the code to `code`.
        unsafe {
            GetExitCodeProcess(process.as_raw_handle(), &raw mut code)
        };
        exit.send_replace(Some(code));
        console.close();
    });
}

/// The attributes of a new process, that name its pseudoconsole.
struct AttributeList(Vec<usize>);

impl AttributeList {
    fn for_console(console: HPCON) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: with no list the call only reports the size the
        // list needs, as a failure.
        unsafe {
            InitializeProcThreadAttributeList(
                std::ptr::null_mut(),
                1,
                0,
                &raw mut bytes,
            )
        };
        // The list is aligned like a pointer.
        let mut storage =
            vec![0usize; bytes.div_ceil(size_of::<usize>())];
        // SAFETY: the call writes at most `bytes` bytes into
        // `storage`, which is that large.
        let done = unsafe {
            InitializeProcThreadAttributeList(
                storage.as_mut_ptr().cast(),
                1,
                0,
                &raw mut bytes,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut list = Self(storage);
        // SAFETY: the list is initialized for one attribute. The
        // value is the console itself, as the attribute reads it,
        // and the console is open until the process is created.
        let done = unsafe {
            UpdateProcThreadAttribute(
                list.as_mut_ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                console as *const c_void,
                size_of::<HPCON>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(list)
    }

    fn as_mut_ptr(&mut self) -> *mut c_void {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: the list is initialized, and deleted once.
        unsafe { DeleteProcThreadAttributeList(self.as_mut_ptr()) };
    }
}

/// Creates the suspended process of `line` on `console`, and returns
/// its handle, its main thread's and its id. It inherits no handle:
/// the console is its standard handles.
fn create_process(
    program: Option<&[u16]>,
    mut line: Vec<u16>,
    environment: &[u16],
    directory: &[u16],
    console: &Console,
) -> io::Result<(OwnedHandle, OwnedHandle, u32)> {
    let console = console.raw().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut attributes = AttributeList::for_console(console)?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Invalid standard handles keep the process from taking this
    // one's, which it would use instead of the console.
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    startup.lpAttributeList = attributes.as_mut_ptr();
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every string ends with a null, and the command line is
    // writable. The attribute list and the console outlive the call.
    let done = unsafe {
        CreateProcessW(
            program.map_or(std::ptr::null(), <[u16]>::as_ptr),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_SUSPENDED
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_ptr().cast(),
            directory.as_ptr(),
            std::ptr::from_ref(&startup).cast(),
            &raw mut info,
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both are new handles, owned here alone.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess),
            OwnedHandle::from_raw_handle(info.hThread),
        )
    };
    Ok((process, thread, info.dwProcessId))
}

/// Puts the suspended `process` in `job` and resumes it. Returns a
/// second handle of the process, for waiting.
fn start(
    job: &Job,
    process: &OwnedHandle,
    thread: &OwnedHandle,
) -> io::Result<OwnedHandle> {
    let watched = process.try_clone()?;
    job.assign(process.as_raw_handle())?;
    // SAFETY: the call only reads the handle.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(watched)
}

/// The file `name` names for CreateProcess: a path as it is, or a
/// name searched in the PATH of `env`, as std does for a command
/// with an environment of its own. Without a file, CreateProcess
/// searches by its own rules.
fn resolve(
    name: &str,
    env: &BTreeMap<String, String>,
) -> Option<Vec<u16>> {
    let with_extension = |path: PathBuf| {
        if path.extension().is_some() {
            path
        } else {
            path.with_extension("exe")
        }
    };
    let found = if name.contains(['/', '\\', ':']) {
        Some(with_extension(PathBuf::from(name)))
            .filter(|path| path.is_file())
    } else {
        let path = env
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))?
            .1;
        std::env::split_paths(path)
            .map(|dir| with_extension(dir.join(name)))
            .find(|candidate| candidate.is_file())
    };
    found.and_then(|path| wide(&path.to_string_lossy()).ok())
}

/// `argv` as a command line, null-terminated, parsed back to `argv`
/// by the usual rules of a C runtime. The program is always quoted
/// and never escaped, as a path holds no quote.
fn command_line(argv: &[String]) -> io::Result<Vec<u16>> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "a command line holds no null, and its program no quote",
        )
    };
    let mut line = Vec::new();
    for (at, arg) in argv.iter().enumerate() {
        if arg.contains('\0') || (at == 0 && arg.contains('"')) {
            return Err(invalid());
        }
        if at > 0 {
            line.push(u16::from(b' '));
        }
        let is_program = at == 0;
        let is_quoted =
            is_program || arg.is_empty() || arg.contains([' ', '\t']);
        if is_quoted {
            line.push(u16::from(b'"'));
        }
        let mut backslashes = 0;
        for unit in arg.encode_utf16() {
            if !is_program {
                if unit == u16::from(b'\\') {
                    backslashes += 1;
                } else {
                    if unit == u16::from(b'"') {
                        // 2n + 1 backslashes before an inner quote.
                        line.extend(iter::repeat_n(
                            u16::from(b'\\'),
                            backslashes + 1,
                        ));
                    }
                    backslashes = 0;
                }
            }
            line.push(unit);
        }
        if is_quoted {
            // 2n backslashes before the closing quote.
            if !is_program {
                line.extend(iter::repeat_n(
                    u16::from(b'\\'),
                    backslashes,
                ));
            }
            line.push(u16::from(b'"'));
        }
    }
    line.push(0);
    Ok(line)
}

/// `env` as an environment block: sorted by name ignoring case, each
/// entry and the block null-terminated.
fn environment_block(
    env: &BTreeMap<String, String>,
) -> io::Result<Vec<u16>> {
    let mut entries = env.iter().collect::<Vec<_>>();
    entries.sort_by_cached_key(|(key, _)| key.to_uppercase());
    let mut block = Vec::new();
    for (key, value) in entries {
        // A name may begin with '=', as the working folders of
        // drives do.
        if key.is_empty()
            || key.contains('\0')
            || key.chars().skip(1).any(|c| c == '=')
            || value.contains('\0')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an environment variable is malformed",
            ));
        }
        block.extend(key.encode_utf16());
        block.push(u16::from(b'='));
        block.extend(value.encode_utf16());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

/// `text` as a null-terminated wide string.
fn wide(text: &str) -> io::Result<Vec<u16>> {
    if text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a path holds no null",
        ));
    }
    Ok(OsStr::new(text)
        .encode_wide()
        .chain(iter::once(0))
        .collect())
}
