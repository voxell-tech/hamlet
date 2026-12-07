//! The system calls whose form differs by OS: the files reached
//! through held directories, the processes of a command, and on
//! Windows the named pipes of a sandboxed server.

pub mod fs;
#[cfg(windows)]
pub mod pipe;
pub mod process;
