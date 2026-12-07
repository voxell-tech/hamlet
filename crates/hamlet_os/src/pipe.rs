//! The named pipe of a server that runs in an AppContainer. A pipe
//! the container makes is in its own folder of the pipe namespace,
//! which the host opens by the whole path.

#![expect(unsafe_code, reason = "the Win32 find calls")]

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient,
};
use tokio::time::{Instant, sleep};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND,
    ERROR_PIPE_BUSY, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileW, FindNextFileW, WIN32_FIND_DATAW,
};

/// How long [`connect`] waits for a pipe whose instances are all in
/// use.
const BUSY_FOR: Duration = Duration::from_secs(5);

/// The path that opens the pipe `name`, where a process of this
/// machine or one of its containers made it; `None` while none has.
///
/// A container's pipe is listed in the pipe namespace's root under
/// its folder, `Sessions\<n>\AppContainerNamedObjects\<sid>\`,
/// which cannot be listed itself.
pub fn find(name: &str) -> io::Result<Option<PathBuf>> {
    let root = Path::new(r"\\.\pipe");
    let found = names(root)?.into_iter().find(|found| {
        let found = found.to_string_lossy();
        let last = found.rsplit('\\').next().unwrap_or_default();
        last.eq_ignore_ascii_case(name)
    });
    Ok(found.map(|found| root.join(found)))
}

/// Opens the pipe at `path`, waiting while every instance of it is
/// in use.
pub async fn connect(path: &Path) -> io::Result<NamedPipeClient> {
    let until = Instant::now() + BUSY_FOR;
    loop {
        match ClientOptions::new().open(path) {
            Err(error)
                if error.raw_os_error()
                    == Some(ERROR_PIPE_BUSY as i32)
                    && Instant::now() < until =>
            {
                sleep(Duration::from_millis(25)).await;
            }
            opened => return opened,
        }
    }
}

/// The names in `folder`; none when it does not exist.
fn names(folder: &Path) -> io::Result<Vec<OsString>> {
    let pattern = folder
        .join("*")
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` ends with a nul and the call writes only
    // `data`.
    let find = unsafe { FindFirstFileW(pattern.as_ptr(), &mut data) };
    if find == INVALID_HANDLE_VALUE {
        let error = io::Error::last_os_error();
        return match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => {
                Ok(Vec::new())
            }
            _ => Err(error),
        };
    }
    let mut found = Vec::new();
    let ended = loop {
        let len = data
            .cFileName
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(data.cFileName.len());
        found.push(OsString::from_wide(&data.cFileName[..len]));
        // SAFETY: `find` is open, and the call writes only `data`.
        if unsafe { FindNextFileW(find, &mut data) } == 0 {
            break io::Error::last_os_error();
        }
    };
    // SAFETY: `find` is open and closed once.
    unsafe { FindClose(find) };
    match ended.raw_os_error().map(|code| code as u32) {
        Some(ERROR_NO_MORE_FILES) => Ok(found),
        _ => Err(ended),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::windows::named_pipe::ServerOptions;

    use super::*;

    #[tokio::test]
    async fn a_pipe_is_found_by_its_name_and_connected() {
        let name = format!("hamlet-os-test-{}", std::process::id());
        assert_eq!(find(&name).unwrap(), None);
        let mut server = ServerOptions::new()
            .create(format!(r"\\.\pipe\{name}"))
            .unwrap();
        let path = find(&name).unwrap().expect("the pipe is listed");
        let (client, waited) =
            tokio::join!(connect(&path), server.connect());
        waited.unwrap();
        let mut client = client.unwrap();
        client.write_all(b"hi").await.unwrap();
        let mut got = [0; 2];
        server.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"hi");
    }
}
