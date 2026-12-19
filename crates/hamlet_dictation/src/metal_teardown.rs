//! A workaround for whisper.cpp's Metal teardown.

#![expect(
    unsafe_code,
    reason = "registers a C exit handler through libc"
)]

/// Makes the process end at exit before whisper.cpp's static
/// destructors run. whisper.cpp keeps its Metal device in a C++
/// static whose destructor asserts that no buffers are left, and a
/// loaded [`Transcriber`](crate::Transcriber) leaves some, so a process that
/// exits (as the Quit command does, through `exit`) aborts.
///
/// Exit handlers run newest first: the one registered here runs
/// before whisper's, and ends the process with `_exit(0)`. It also
/// ends a process that was exiting with a failure status, and skips
/// the handlers registered before it, so call this only when
/// everything that must reach the disk is written as it happens. Safe
/// to call more than once.
pub fn skip_metal_teardown() {
    extern "C" fn quit_now() {
        // SAFETY: `_exit` ends the process at once; nothing runs
        // after it.
        unsafe { libc::_exit(0) }
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: registers a plain C function; `atexit` has no other
        // requirement.
        unsafe {
            libc::atexit(quit_now);
        }
    });
}
