//! What a terminal printed: its screen with the scrollback, the bytes
//! that draw it again, and the last command typed into it.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use hamlet_os::process::pty::Size;
use hamlet_protocol::client::{Replayed, replayed, size_mark};

/// Bytes of output kept to redraw a terminal for a window that
/// begins watching it, and across restarts.
const REPLAY: usize = 512 * 1024;

/// Lines an agent's read of a terminal can reach above its screen.
pub(super) const SCROLLBACK: usize = 2000;
/// The most characters of a last command kept.
pub(super) const LAST: usize = 200;

/// What a terminal printed, and what a window needs to draw it again.
pub(crate) struct Screen {
    pub(super) parser: vt100::Parser<TerminalCallbacks>,
    /// What it printed, with a size mark where it was resized.
    replay: VecDeque<u8>,
    /// Its size where `replay` starts.
    start: Size,
    /// Whether `replay` starts on the alternate screen, the request
    /// that switched to it trimmed away.
    start_alternate: bool,
    /// What the line being typed showed before typing began on it:
    /// the prompt. The line is found again by it, not by where it
    /// was, which scrolling and a full scrollback move.
    typing: Option<String>,
    /// How many programs have asked for the alternate screen and not
    /// yet left it: one that runs another full-screen program asks
    /// again.
    alternate_depth: u32,
    /// The start of a request to switch screens that the last output
    /// ended in the middle of.
    held: Vec<u8>,
    /// The prompt of a line entered, read once the shell has echoed
    /// its Enter.
    entered: Option<String>,
    /// The last command typed into it or run in it.
    pub(super) last: Option<String>,
    pub(super) seq: u64,
    /// Whether a command run in it has not yet ended.
    pub(super) running: bool,
    /// The keys of the shell calls running in it, oldest first.
    pub(super) calls: Vec<String>,
    pub(super) ended: Option<i64>,
}

/// What the program in a terminal set or queried as it printed.
#[derive(Default)]
pub(super) struct TerminalCallbacks {
    pub(super) title: Option<String>,
    /// The answers to its queries, not yet sent to it.
    answers: Vec<u8>,
}

impl vt100::Callbacks for TerminalCallbacks {
    fn set_window_title(
        &mut self,
        _: &mut vt100::Screen,
        title: &[u8],
    ) {
        self.title =
            Some(String::from_utf8_lossy(title).into_owned());
    }

    // Line editors such as nu's wait for the cursor's place before
    // they read a key.
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        if first.is_some() {
            return;
        }
        let param = params.first().and_then(|p| p.first().copied());
        match (c, param.unwrap_or(0)) {
            ('n', 5) => self.answers.extend(b"\x1b[0n"),
            ('n', 6) => {
                let (row, col) = screen.cursor_position();
                let cols = screen.size().1.get();
                self.answers.extend(
                    format!(
                        "\x1b[{};{}R",
                        row + 1,
                        (col + 1).min(cols)
                    )
                    .as_bytes(),
                );
            }
            ('c', 0) => self.answers.extend(b"\x1b[?62;22c"),
            _ => {}
        }
    }
}

/// `n` cells, at least one.
fn cells(n: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(n).unwrap_or(std::num::NonZeroU16::MIN)
}

/// Whether the last request in `bytes` to switch screens went to the
/// alternate one, none if it holds no request.
fn alternate_after(bytes: &[u8]) -> Option<bool> {
    let mut found = None;
    let mut rest = bytes;
    while let Some(at) = rest.windows(3).position(|w| w == b"\x1b[?")
    {
        rest = &rest[at + 3..];
        let end = rest
            .iter()
            .position(|b| !b.is_ascii_digit() && *b != b';')
            .unwrap_or(rest.len());
        let Some(&last) = rest.get(end) else {
            break;
        };
        if matches!(last, b'h' | b'l')
            && rest[..end]
                .split(|b| *b == b';')
                .any(|n| matches!(n, b"47" | b"1047" | b"1049"))
        {
            found = Some(last == b'h');
        }
    }
    found
}

/// The first row of the line `row` is part of, its rows before it
/// wrapped into it.
fn first_row(screen: &vt100::Screen, mut row: u16) -> u16 {
    while row > 0 && screen.row_wrapped(row - 1) {
        row -= 1;
    }
    row
}

pub(super) fn lock(
    screen: &Mutex<Screen>,
) -> std::sync::MutexGuard<'_, Screen> {
    screen.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Screen {
    pub(super) fn new(size: Size) -> Self {
        Self {
            parser: vt100::Parser::new_with_callbacks(
                cells(size.rows),
                cells(size.cols),
                SCROLLBACK,
                TerminalCallbacks::default(),
            ),
            replay: VecDeque::new(),
            start: size,
            start_alternate: false,
            alternate_depth: 0,
            held: Vec::new(),
            typing: None,
            entered: None,
            last: None,
            running: false,
            calls: Vec::new(),
            seq: 0,
            ended: None,
        }
    }

    /// Takes the bytes a redraw of it holds, at their sizes.
    pub(super) fn restore(&mut self, bytes: &[u8]) {
        for part in replayed(bytes) {
            match part {
                // Its queries were answered as they were printed.
                Replayed::Printed(bytes) => {
                    self.take(bytes);
                }
                Replayed::Sized { cols, rows } => {
                    self.resize(Size { rows, cols });
                }
            }
        }
        self.alternate_depth =
            u32::from(self.parser.screen().alternate_screen());
    }

    /// Leaves out of `bytes` the requests to switch screens of a
    /// program that another full-screen program, run from it, asked
    /// for while it held the alternate screen, and the request to
    /// leave it that ends the inner one. A terminal has one alternate
    /// screen, so the inner program's leaving would otherwise put the
    /// outer one's drawing on the shell's screen. The result is what
    /// is to be taken and sent on.
    pub(super) fn nested(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut input = std::mem::take(&mut self.held);
        input.extend(bytes);
        let mut out = Vec::with_capacity(input.len());
        let mut at = 0;
        while at < input.len() {
            if input[at] != 0x1b {
                let next = input[at..]
                    .iter()
                    .position(|b| *b == 0x1b)
                    .map_or(input.len(), |p| at + p);
                out.extend(&input[at..next]);
                at = next;
                continue;
            }
            let rest = &input[at..];
            let prefix = b"\x1b[?";
            if rest.len() < prefix.len() && prefix.starts_with(rest) {
                self.held = rest.to_vec();
                break;
            }
            if !rest.starts_with(prefix) {
                out.push(0x1b);
                at += 1;
                continue;
            }
            let params = &rest[prefix.len()..];
            let Some(end) = params
                .iter()
                .position(|b| !b.is_ascii_digit() && *b != b';')
            else {
                if rest.len() <= 64 {
                    self.held = rest.to_vec();
                    break;
                }
                out.push(0x1b);
                at += 1;
                continue;
            };
            let length = prefix.len() + end + 1;
            let last = params[end];
            if matches!(last, b'h' | b'l') {
                let kept = params[..end]
                    .split(|b| *b == b';')
                    .filter(|n| {
                        !matches!(*n, b"47" | b"1047" | b"1049")
                            || self.switching(last == b'h')
                    })
                    .collect::<Vec<_>>();
                if !kept.is_empty() {
                    out.extend(prefix);
                    out.extend(kept.join(&b';'));
                    out.push(last);
                }
            } else {
                out.extend(&rest[..length]);
            }
            at += length;
        }
        out
    }

    /// Whether a request to enter, or to leave, the alternate screen
    /// is passed on: the outermost one is.
    fn switching(&mut self, enter: bool) -> bool {
        if enter {
            self.alternate_depth += 1;
            self.alternate_depth == 1
        } else if self.alternate_depth > 1 {
            self.alternate_depth -= 1;
            false
        } else {
            self.alternate_depth = 0;
            true
        }
    }

    /// Takes `bytes` printed. Returns the answers to its queries.
    pub(super) fn take(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut rest = bytes;
        // The line entered is read at the echo of its Enter, before
        // what the command prints scrolls it away.
        if self.entered.is_some()
            && let Some(at) = rest.iter().position(|b| *b == b'\n')
        {
            self.parser.process(&rest[..=at]);
            self.read_entered();
            rest = &rest[at + 1..];
        }
        self.parser.process(rest);
        self.replay.extend(bytes);
        if self.replay.len() > REPLAY {
            let over = self.replay.len() - REPLAY;
            // Starts the kept bytes at a line, not inside a sequence.
            let cut = self
                .replay
                .range(over..)
                .position(|byte| *byte == b'\n')
                .map_or(self.replay.len(), |at| over + at + 1);
            let dropped =
                self.replay.drain(..cut).collect::<Vec<_>>();
            let sized = replayed(&dropped)
                .into_iter()
                .rev()
                .find_map(|part| match part {
                    Replayed::Sized { cols, rows } => {
                        Some(Size { rows, cols })
                    }
                    Replayed::Printed(_) => None,
                });
            if let Some(size) = sized {
                self.start = size;
            }
            if let Some(alternate) = alternate_after(&dropped) {
                self.start_alternate = alternate;
            }
        }
        self.seq += 1;
        std::mem::take(&mut self.parser.callbacks_mut().answers)
    }

    /// The bytes that draw it again from a blank screen, each at the
    /// size it was printed at.
    pub(super) fn replay(&self) -> Vec<u8> {
        let mut bytes = size_mark(self.start.cols, self.start.rows);
        // A full-screen program's frames after the trim belong on its
        // own screen, which the program leaves on quitting.
        if self.start_alternate {
            bytes.extend(b"\x1b[?1049h");
        }
        bytes.extend(self.replay.iter());
        bytes
    }

    /// The bytes that bring a window watching it to what it is now:
    /// the replay, then what the replay may have lost to its trim,
    /// which a program sets once as it starts. On the alternate
    /// screen, that screen as it shows now; then the modes the
    /// program requested, such as reading the mouse and bracketed
    /// paste. A restored terminal takes [`Self::replay`], since its
    /// shell starts again without them.
    pub(super) fn redraw(&self) -> Vec<u8> {
        let mut bytes = self.replay();
        let screen = self.parser.screen();
        if screen.alternate_screen() {
            bytes.extend(b"\x1b[?1049h");
            bytes.extend(screen.contents_formatted().as_bytes());
        }
        bytes.extend(screen.input_mode_formatted().as_bytes());
        bytes
    }

    /// What the cursor's line shows before the cursor, its wrapped
    /// rows joined.
    fn before_cursor(&self) -> String {
        let screen = self.parser.screen();
        let (row, col) = screen.cursor_position();
        screen.contents_between(first_row(screen, row), 0, row, col)
    }

    /// Notes what `bytes` typed means for the last command: the
    /// prompt of the line, as typing begins on it, and the line
    /// entered with Enter. Keys typed at a program that left the
    /// line, such as the `q` that ends a pager, are not taken for
    /// the next prompt's: a line that no longer shows its prompt
    /// begins again. A full-screen program's keys are not
    /// commands.
    pub(super) fn typed(&mut self, bytes: &[u8]) {
        if self.parser.screen().alternate_screen() {
            self.typing = None;
            return;
        }
        // Ctrl+C and Ctrl+L leave the line where it was.
        if bytes.iter().any(|b| matches!(b, 0x03 | 0x0c)) {
            self.typing = None;
            return;
        }
        let before = self.before_cursor();
        let kept = self.typing.as_ref().is_some_and(|prompt| {
            before.starts_with(prompt.trim_end())
        });
        if !kept {
            self.typing = Some(before);
        }
        if bytes.contains(&b'\r') {
            self.entered = self.typing.take();
        }
    }

    /// Reads the line entered, which ends on the row above the cursor
    /// once its Enter has been echoed, without its prompt and what a
    /// prompt shows at its right. A line that does not show the
    /// prompt typing began after is not read.
    fn read_entered(&mut self) {
        let Some(prompt) = self.entered.take() else {
            return;
        };
        let screen = self.parser.screen();
        let (row, _) = screen.cursor_position();
        let Some(end) = row.checked_sub(1) else {
            return;
        };
        let cols = screen.size().1.get();
        let line = screen.contents_between(
            first_row(screen, end),
            0,
            end,
            cols,
        );
        let Some(typed) = line.strip_prefix(prompt.trim_end()) else {
            return;
        };
        let text =
            typed.split("    ").next().unwrap_or_default().trim();
        if !text.is_empty() {
            self.last = Some(text.chars().take(LAST).collect());
        }
    }

    pub(super) fn resize(&mut self, size: Size) {
        let (rows, cols) = self.parser.screen().size();
        if (rows, cols) == (cells(size.rows), cells(size.cols)) {
            return;
        }
        // Rewrapping moves the lines being typed.
        self.typing = None;
        self.entered = None;
        hamlet_protocol::screen::resize(
            &mut self.parser,
            cells(size.rows),
            cells(size.cols),
        );
        self.replay.extend(size_mark(size.cols, size.rows));
    }

    /// The text it shows, with up to `above` lines of scrollback.
    #[cfg(test)]
    pub(crate) fn text(&mut self, above: usize) -> String {
        let screen = self.parser.screen_mut();
        screen.set_scrollback(above);
        let shown = screen.scrollback();
        let (rows, cols) = screen.size();
        let (rows, cols) = (usize::from(rows.get()), cols.get());
        let mut lines =
            screen.rows(0, cols).take(rows).collect::<Vec<_>>();
        if shown > 0 {
            screen.set_scrollback(0);
            let now = screen.rows(0, cols).collect::<Vec<_>>();
            let skip = rows.saturating_sub(shown);
            lines.extend(now.into_iter().skip(skip));
        }
        while lines.last().is_some_and(|line| line.trim().is_empty())
        {
            lines.pop();
        }
        lines
            .iter()
            .map(|line| line.trim_end())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_text_has_the_scrollback_requested() {
        let mut screen = Screen::new(Size { rows: 3, cols: 20 });
        for line in 1..=6 {
            screen.take(format!("line {line}\r\n").as_bytes());
        }
        assert_eq!(screen.text(0), "line 5\nline 6");
        assert_eq!(screen.text(2), "line 3\nline 4\nline 5\nline 6");
        assert_eq!(screen.text(100).lines().next(), Some("line 1"));
    }

    #[test]
    fn the_replay_keeps_its_last_bytes_from_the_start_of_a_line() {
        let mut screen = Screen::new(Size { rows: 3, cols: 20 });
        let line = format!("{}\n", "x".repeat(1023));
        for _ in 0..(REPLAY / 1024 + 10) {
            screen.take(line.as_bytes());
        }
        let replay = screen.replay();
        let mark = size_mark(20, 3);
        assert!(replay.starts_with(&mark));
        let replay = &replay[mark.len()..];
        assert!(replay.len() <= REPLAY, "{}", replay.len());
        assert!(replay.len() > REPLAY - 1024);
        assert_eq!(replay[0], b'x');
        assert_eq!(replay[replay.len() - 1], b'\n');
    }

    #[test]
    fn a_redraw_draws_each_part_at_the_size_it_was_printed_at() {
        let mut screen = Screen::new(Size { rows: 3, cols: 4 });
        screen.take(b"abcdef");
        screen.resize(Size { rows: 3, cols: 8 });
        screen.resize(Size { rows: 3, cols: 8 });
        screen.take(b"\r\ngh");
        let replay = screen.replay();
        assert_eq!(
            replayed(&replay),
            [
                Replayed::Sized { cols: 4, rows: 3 },
                Replayed::Printed(b"abcdef"),
                Replayed::Sized { cols: 8, rows: 3 },
                Replayed::Printed(b"\r\ngh"),
            ]
        );
        let mut again = Screen::new(Size { rows: 3, cols: 8 });
        again.restore(&replay);
        assert_eq!(again.text(0), "abcdef\ngh");
        assert_eq!(again.text(0), screen.text(0));
    }

    #[test]
    fn a_redraw_keeps_the_modes_and_the_screen_a_trim_cut_away() {
        let mut screen = Screen::new(Size { rows: 3, cols: 20 });
        screen
            .take(b"$ copilot\r\n\x1b[?1049h\x1b[?1003h\x1b[?1006h");
        let frame = "\x1b[H\x1b[2Jframe\r\n".repeat(64);
        for _ in 0..REPLAY / frame.len() + 2 {
            screen.take(frame.as_bytes());
        }
        screen.take(b"\x1b[Htabs");
        assert!(
            !screen.replay().windows(8).any(|w| w == b"\x1b[?1003h")
        );
        let mut window = vt100::Parser::new(cells(3), cells(20), 0);
        for part in replayed(&screen.redraw()) {
            match part {
                Replayed::Printed(bytes) => window.process(bytes),
                Replayed::Sized { cols, rows } => {
                    window
                        .screen_mut()
                        .set_size(cells(rows), cells(cols));
                }
            }
        }
        let shown = window.screen();
        assert_eq!(
            shown.mouse_protocol_mode(),
            vt100::MouseProtocolMode::AnyMotion
        );
        assert_eq!(
            shown.mouse_protocol_encoding(),
            vt100::MouseProtocolEncoding::Sgr
        );
        assert!(shown.alternate_screen());
        assert_eq!(
            shown.contents(),
            screen.parser.screen().contents()
        );
    }

    #[test]
    fn a_redraw_after_a_trimmed_full_screen_program_left_shows_no_leftovers()
     {
        let mut screen = Screen::new(Size { rows: 3, cols: 20 });
        screen.take(b"$ hx\r\n\x1b[?1049h");
        let frame = "\x1b[H\x1b[2Jframe\r\n".repeat(64);
        for _ in 0..REPLAY / frame.len() + 2 {
            screen.take(frame.as_bytes());
        }
        screen.take(b"\x1b[?1049l$ ");
        let mut again = Screen::new(Size { rows: 3, cols: 20 });
        again.restore(&screen.redraw());
        // The trim lost the line before the program, not the
        // program's screen onto the one it left.
        assert_eq!(again.text(0), "$");
    }

    #[test]
    fn a_cursor_query_is_answered_with_the_cursor_s_place() {
        let mut screen = Screen::new(Size { rows: 4, cols: 20 });
        assert_eq!(screen.take(b"ab\r\ncd\x1b[6n"), b"\x1b[2;3R");
        assert!(screen.take(b"ef").is_empty());
    }

    /// Types `keys` into `screen`, and has the shell echo `echo`.
    fn typed(screen: &mut Screen, keys: &str, echo: &str) {
        screen.typed(keys.as_bytes());
        screen.take(echo.as_bytes());
    }

    #[test]
    fn the_last_command_is_the_line_typed_after_the_prompt() {
        let mut screen = Screen::new(Size { rows: 4, cols: 12 });
        screen.take(b"$ ");
        typed(&mut screen, "l", "l");
        typed(&mut screen, "s -la /tmp", "s -la /tmp");
        typed(&mut screen, "\r", "\r\n");
        screen.take(b"total 0\r\n$ ");
        assert_eq!(screen.last.as_deref(), Some("ls -la /tmp"));
        // A prompt that hides what is typed shows no command.
        screen.take(b"pass: ");
        typed(&mut screen, "secret\r", "\r\n");
        assert_eq!(screen.last.as_deref(), Some("ls -la /tmp"));
        // Nor what is typed at a full-screen program.
        screen.take(b"\x1b[?1049h");
        typed(&mut screen, "q\r", "\r\n");
        assert_eq!(screen.last.as_deref(), Some("ls -la /tmp"));
    }

    #[test]
    fn a_key_typed_at_a_pager_is_not_taken_for_the_next_command() {
        let mut screen = Screen::new(Size { rows: 4, cols: 30 });
        screen.take(b"diff --git a/x b/x\r\n:");
        // The q that ends the pager, which does not echo it.
        typed(&mut screen, "q", "\r\x1b[K");
        screen.take(b"me@host src % ");
        typed(&mut screen, "ls", "ls");
        typed(&mut screen, "\r", "\r\n");
        assert_eq!(screen.last.as_deref(), Some("ls"));
    }

    #[test]
    fn the_last_command_is_read_once_the_scrollback_is_full() {
        let mut screen = Screen::new(Size { rows: 4, cols: 30 });
        for line in 0..SCROLLBACK + 50 {
            screen.take(format!("{line}\r\n").as_bytes());
        }
        for command in ["git log", "ls"] {
            screen.take(b"% ");
            typed(&mut screen, command, command);
            typed(&mut screen, "\r", "\r\n");
            screen.take(b"a\r\nb\r\nc\r\n");
            assert_eq!(screen.last.as_deref(), Some(command));
        }
    }

    #[test]
    fn the_last_command_leaves_out_what_a_prompt_shows_at_its_right()
    {
        let mut screen = Screen::new(Size { rows: 3, cols: 30 });
        screen.take(b"% \x1b[s\x1b[1;25H~/src\x1b[u");
        typed(&mut screen, "make\r", "make\r\n");
        assert_eq!(screen.last.as_deref(), Some("make"));
    }

    #[test]
    fn a_program_run_from_a_full_screen_one_leaves_it_on_the_alternate_screen()
     {
        let mut screen = Screen::new(Size { rows: 4, cols: 20 });
        fn print(screen: &mut Screen, bytes: &[u8]) -> Vec<u8> {
            let bytes = screen.nested(bytes);
            screen.take(&bytes);
            bytes
        }
        print(&mut screen, b"$ hx\r\n");
        print(&mut screen, b"\x1b[?1049h\x1b[Heditor");
        // Split inside the request.
        let inner = print(&mut screen, b"\x1b[?10");
        assert!(inner.is_empty());
        print(&mut screen, b"49h\x1b[Hgit");
        print(&mut screen, b"\x1b[?1049l");
        print(&mut screen, b"\x1b[Heditor again");
        assert!(screen.parser.screen().alternate_screen());
        print(&mut screen, b"\x1b[?1049l");
        assert!(!screen.parser.screen().alternate_screen());
        let shown = screen.parser.screen().contents();
        assert_eq!(shown, "$ hx");
    }

    #[test]
    fn a_trimmed_replay_starts_at_the_size_its_first_kept_byte_had() {
        let mut screen = Screen::new(Size { rows: 3, cols: 20 });
        screen.take(b"first\n");
        screen.resize(Size { rows: 4, cols: 30 });
        let line = format!("{}\n", "x".repeat(1023));
        for _ in 0..(REPLAY / 1024 + 10) {
            screen.take(line.as_bytes());
        }
        assert!(screen.replay().starts_with(&size_mark(30, 4)));
    }
}
