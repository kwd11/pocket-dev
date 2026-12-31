//! One terminal: a child process on a pty, and the screen it draws on.
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use crate::fix::{self, Failure, Offer};
use std::ffi::CString;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use std::{fs::File, ptr, thread};

pub struct Listener {
    pty: Sender<Vec<u8>>,
    pub title: Arc<Mutex<String>>,
    clipboard: Arc<Mutex<Option<String>>>,
    failed: Arc<Mutex<Option<String>>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => drop(self.pty.send(text.into_bytes())),
            Event::Title(title) if title.starts_with("pd-failed|") => *self.failed.lock().unwrap() = Some(title),
            Event::Title(title) => *self.title.lock().unwrap() = title,
            Event::ResetTitle => self.title.lock().unwrap().clear(),
            Event::ClipboardStore(_, text) => *self.clipboard.lock().unwrap() = Some(text),
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

pub struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    pub title: Arc<Mutex<String>>,
    pub clipboard: Arc<Mutex<Option<String>>>,
    pub exited: Arc<AtomicBool>,
    /// Pixels scrolled back into history, so scrolling is not tied to whole lines.
    pub scroll_px: Mutex<f32>,
    /// The same for programs that scroll themselves: what is left of a line not sent yet.
    wheel_px: Mutex<f32>,
    /// The last failed command, until something looks at it.
    pub failure: Arc<Mutex<Option<Failure>>>,
    pub offers: Mutex<Vec<Offer>>,
    /// Counts commands entered, so late offers for an older one are dropped.
    pub entered: AtomicU32,
    input: Sender<Vec<u8>>,
    pty: File,
    child: i32,
}

fn winsize(s: Size) -> libc::winsize {
    libc::winsize { ws_row: s.rows, ws_col: s.cols, ws_xpixel: 0, ws_ypixel: 0 }
}

fn spawn(argv: &[String], env: &[String], cwd: &str, size: Size) -> io::Result<(File, i32)> {
    // Everything that allocates happens before fork: the child may only make plain system calls.
    let c = |s: &str| CString::new(s).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput));
    let argv = argv.iter().map(|s| c(s)).collect::<Result<Vec<_>, _>>()?;
    let env = env.iter().map(|s| c(s)).collect::<Result<Vec<_>, _>>()?;
    let cwd = c(cwd)?;
    let list = |v: &[CString]| v.iter().map(|s| s.as_ptr()).chain([ptr::null()]).collect::<Vec<_>>();
    let (argv_p, env_p) = (list(&argv), list(&env));
    let mut master = 0;
    let mut size = winsize(size);
    unsafe {
        let pid = libc::forkpty(&mut master, ptr::null_mut(), ptr::null_mut(), &mut size);
        if pid < 0 {
            return Err(io::Error::last_os_error());
        }
        if pid == 0 {
            let mut none: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut none);
            libc::sigprocmask(libc::SIG_SETMASK, &none, ptr::null_mut());
            for signal in 1..32 {
                libc::signal(signal, libc::SIG_DFL);
            }
            for fd in 3..1024 {
                libc::close(fd);
            }
            libc::chdir(cwd.as_ptr());
            libc::execve(argv_p[0], argv_p.as_ptr(), env_p.as_ptr());
            let text = b"Ferrodeck could not start this program.\r\n";
            libc::write(2, text.as_ptr().cast(), text.len());
            libc::_exit(127);
        }
        libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
        Ok((File::from_raw_fd(master), pid))
    }
}

/// The text up to the cursor, going back far enough to hold a failed command and its error.
fn recent(term: &Term<Listener>) -> String {
    let end = term.grid().cursor.point.line;
    let top = Line((end.0 - 200).max(-(term.grid().history_size() as i32)));
    term.bounds_to_string(Point::new(top, Column(0)), Point::new(end, Column(term.columns() - 1)))
}

impl Session {
    /// `wake` runs on the reader thread whenever there is something new to draw.
    /// It gets true when the news must not be merged with an earlier call.
    pub fn start(
        argv: &[String],
        env: &[String],
        cwd: &str,
        size: Size,
        wake: impl Fn(bool) + Send + 'static,
    ) -> io::Result<Self> {
        let (pty, child) = spawn(argv, env, cwd, size)?;
        let (input, queue) = channel::<Vec<u8>>();
        let mut writer = pty.try_clone()?;
        // A separate writer: a paste larger than the pty buffer must not block drawing.
        thread::spawn(move || {
            for bytes in queue {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        let title = Arc::new(Mutex::new(String::new()));
        let clipboard = Arc::new(Mutex::new(None));
        let failed = Arc::new(Mutex::new(None));
        let failure = Arc::new(Mutex::new(None));
        let listener = Listener { pty: input.clone(), title: title.clone(), clipboard: clipboard.clone(), failed: failed.clone() };
        let config = Config { scrolling_history: 20_000, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener)));
        let exited = Arc::new(AtomicBool::new(false));
        let (mut reader, screen, done, found) = (pty.try_clone()?, term.clone(), exited.clone(), failure.clone());
        thread::spawn(move || {
            let mut parser: Processor = Processor::new();
            let mut buf = vec![0; 1 << 16];
            loop {
                // A program can hold back drawing during an update, but not past its deadline.
                let wait = match parser.sync_timeout().sync_timeout() {
                    Some(at) => at.saturating_duration_since(Instant::now()).as_millis() as i32 + 1,
                    None => -1,
                };
                let mut poll = libc::pollfd { fd: reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                if unsafe { libc::poll(&mut poll, 1, wait) } == 0 {
                    parser.stop_sync(&mut *screen.lock());
                    wake(false);
                    continue;
                }
                match reader.read(&mut buf) {
                    Ok(n) if n > 0 => parser.advance(&mut *screen.lock(), &buf[..n]),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    _ => break,
                }
                let failed = failed.lock().unwrap().take();
                let seen = failed.and_then(|title: String| fix::failure(&title, &recent(&screen.lock())));
                let urgent = seen.is_some();
                if urgent {
                    *found.lock().unwrap() = seen;
                }
                wake(urgent);
            }
            unsafe { libc::waitpid(child, ptr::null_mut(), 0) };
            done.store(true, Release);
            wake(true);
        });
        Ok(Self { term, title, clipboard, exited, scroll_px: Mutex::new(0.0), wheel_px: Mutex::new(0.0), failure, offers: Mutex::default(), entered: AtomicU32::new(0), input, pty, child })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if bytes.contains(&b'\r') {
            self.entered.fetch_add(1, AcqRel);
            self.offers.lock().unwrap().clear();
        }
        let mut term = self.term.lock();
        term.selection = None;
        term.scroll_display(Scroll::Bottom);
        *self.scroll_px.lock().unwrap() = 0.0;
        let _ = self.input.send(bytes);
    }

    pub fn paste(&self, text: &str) {
        // Without ESC, pasted text cannot end the bracket early and run as typed commands.
        let text = text.replace('\x1b', "").replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.write(if bracketed { format!("\x1b[200~{text}\x1b[201~") } else { text }.into_bytes());
    }

    pub fn key(&self, key: i32, ctrl: bool, alt: bool, shift: bool) -> bool {
        let app = self.term.lock().mode().contains(TermMode::APP_CURSOR);
        match encode_key(key, ctrl, alt, shift, app) {
            Some(bytes) => {
                self.write(bytes);
                true
            }
            None => false,
        }
    }

    pub fn resize(&self, size: Size) {
        let mut term = self.term.lock();
        if (term.columns(), term.screen_lines()) == (size.columns(), size.screen_lines()) {
            return;
        }
        term.resize(size);
        term.scroll_display(Scroll::Bottom);
        *self.scroll_px.lock().unwrap() = 0.0;
        unsafe { libc::ioctl(self.pty.as_raw_fd(), libc::TIOCSWINSZ as _, &winsize(size)) };
    }

    /// Scrolls by `dy` pixels; `col` and `row` are where the finger is. Returns false at an end.
    pub fn scroll(&self, dy: f32, line_height: f32, col: usize, row: usize) -> bool {
        let mut term = self.term.lock();
        let mut px = self.scroll_px.lock().unwrap();
        let mode = *term.mode();
        if mode.intersects(TermMode::MOUSE_MODE | TermMode::ALT_SCREEN) {
            let mut wheel = self.wheel_px.lock().unwrap();
            *wheel += dy;
            let lines = (*wheel / line_height) as i32;
            *wheel -= lines as f32 * line_height;
            let up = lines > 0;
            let button = if up { 64 } else { 65 };
            let step = if mode.intersects(TermMode::MOUSE_MODE) && mode.contains(TermMode::SGR_MOUSE) {
                format!("\x1b[<{button};{};{}M", col + 1, row + 1).into_bytes()
            } else if mode.intersects(TermMode::MOUSE_MODE) {
                // The old form has one byte per number, so it ends at column 223.
                let byte = |n: usize| (n + 33).min(255) as u8;
                vec![0x1b, b'[', b'M', button + 32, byte(col), byte(row)]
            } else {
                let kind = if mode.contains(TermMode::APP_CURSOR) { 'O' } else { '[' };
                format!("\x1b{kind}{}", if up { 'A' } else { 'B' }).into_bytes()
            };
            if lines != 0 {
                let _ = self.input.send(step.repeat(lines.unsigned_abs() as usize));
            }
            return true;
        }
        let max = term.history_size() as f32 * line_height;
        // New output while reading history moves the view along: continue from where it is now.
        let offset = term.grid().display_offset();
        if (*px / line_height) as usize != offset {
            *px = offset as f32 * line_height;
        }
        let wanted = *px + dy;
        *px = wanted.clamp(0.0, max);
        let delta = (*px / line_height) as i32 - offset as i32;
        term.scroll_display(Scroll::Delta(delta));
        *px == wanted
    }

    fn point(term: &Term<Listener>, col: usize, row: usize) -> Point {
        let row = row.min(term.screen_lines() - 1) as i32 - term.grid().display_offset() as i32;
        Point::new(Line(row), Column(col.min(term.columns() - 1)))
    }

    /// Selects the word under the finger, then extends it with `select_to`.
    pub fn select(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let mut selection = Selection::new(SelectionType::Semantic, Self::point(&term, col, row), Side::Left);
        selection.update(Self::point(&term, col, row), Side::Right);
        term.selection = Some(selection);
    }

    pub fn select_to(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let point = Self::point(&term, col, row);
        if let Some(selection) = &mut term.selection {
            selection.update(point, Side::Right);
        }
    }

    /// The last line with text on it, for the list of running terminals.
    pub fn last_line(&self) -> String {
        let term = self.term.lock();
        let end = term.columns() - 1;
        (0..term.screen_lines() as i32).rev()
            .map(|l| term.bounds_to_string(Point::new(Line(l), Column(0)), Point::new(Line(l), Column(end))).trim().to_string())
            .find(|l| l.chars().any(char::is_alphanumeric))
            .unwrap_or_default()
    }

    pub fn take_selection(&self) -> Option<String> {
        let mut term = self.term.lock();
        let text = term.selection_to_string();
        term.selection = None;
        text.filter(|t| !t.is_empty())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Closing a tab closes what runs in it. proot ignores a hang-up, so it goes to whatever has the
        // terminal: first the running program, then the shell, which saves its history. Then by force.
        let (Ok(pty), child, exited) = (self.pty.try_clone(), self.child, self.exited.clone()) else { return };
        thread::spawn(move || {
            for i in 0..30 {
                if exited.load(Acquire) {
                    return;
                }
                unsafe {
                    match i {
                        0..=14 => {
                            let front = libc::tcgetpgrp(pty.as_raw_fd());
                            if front > 1 {
                                libc::kill(-front, libc::SIGHUP);
                            }
                            libc::kill(-child, libc::SIGHUP);
                        }
                        // proot ends every program inside it on this one.
                        15 => drop(libc::kill(child, libc::SIGQUIT)),
                        29 => drop(libc::kill(-child, libc::SIGKILL)),
                        _ => {}
                    }
                }
                thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }
}

/// Android key codes to the bytes a terminal program expects.
pub fn encode_key(key: i32, ctrl: bool, alt: bool, shift: bool, app: bool) -> Option<Vec<u8>> {
    let modifier = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    let letter = |c: char| match (modifier, app && "ABCDHF".contains(c)) {
        (1, true) => format!("\x1bO{c}"),
        (1, false) => format!("\x1b[{c}"),
        _ => format!("\x1b[1;{modifier}{c}"),
    };
    let tilde = |n: u8| if modifier == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{modifier}~") };
    let esc = |s: &str| if alt { format!("\x1b{s}") } else { s.to_string() };
    Some(
        match key {
            19 => letter('A'),
            20 => letter('B'),
            22 => letter('C'),
            21 => letter('D'),
            122 => letter('H'),
            123 => letter('F'),
            61 if shift => "\x1b[Z".into(),
            61 => esc("\t"),
            // Shift+Enter is a new line in Claude Code and many editors, sent as Alt+Enter.
            66 | 160 if shift => "\x1b\r".into(),
            66 | 160 => esc("\r"),
            67 if ctrl => "\x17".into(),
            67 => esc("\x7f"),
            111 => esc("\x1b"),
            92 => tilde(5),
            93 => tilde(6),
            112 => tilde(3),
            124 => tilde(2),
            131..=134 if modifier == 1 => format!("\x1bO{}", (b'P' + (key - 131) as u8) as char),
            131..=134 => letter((b'P' + (key - 131) as u8) as char),
            135 => tilde(15),
            136..=140 => tilde([17, 18, 19, 20, 21][(key - 136) as usize]),
            141 | 142 => tilde([23, 24][(key - 141) as usize]),
            _ => return None,
        }
        .into_bytes(),
    )
}

/// Typed text, with the Ctrl and Alt buttons applied.
pub fn encode_text(text: &str, ctrl: bool, alt: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for c in text.chars() {
        if alt {
            out.push(0x1b);
        }
        match c {
            '\n' => out.push(b'\r'),
            ' ' | '@'..='_' | 'a'..='z' if ctrl => out.push(c as u8 & 0x1f),
            _ => out.extend(c.encode_utf8(&mut [0; 4]).bytes()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn keys() {
        assert_eq!(encode_key(19, false, false, false, false).unwrap(), b"\x1b[A");
        assert_eq!(encode_key(19, false, false, false, true).unwrap(), b"\x1bOA");
        assert_eq!(encode_key(22, true, false, false, true).unwrap(), b"\x1b[1;5C");
        assert_eq!(encode_key(112, false, false, false, false).unwrap(), b"\x1b[3~");
        assert_eq!(encode_text("c", true, false), b"\x03");
        assert_eq!(encode_text(" ", true, false), b"\0");
        assert_eq!(encode_text("é", false, true), "\x1bé".as_bytes());
    }

    #[test]
    fn runs_a_program_and_scrolls_its_output() {
        let argv = ["/bin/sh", "-c", "read x; seq 100; echo got-$x; read y"].map(String::from);
        let s = Session::start(&argv, &["PATH=/usr/bin:/bin".into()], "/", Size { cols: 20, rows: 5 }, |_| {}).unwrap();
        s.write(b"hello\r".to_vec());
        let screen = |s: &Session| {
            let t = s.term.lock();
            let top = -(t.grid().display_offset() as i32);
            t.bounds_to_string(Point::new(Line(top), Column(0)), Point::new(Line(top + 4), Column(19)))
        };
        let start = Instant::now();
        while !screen(&s).contains("got-hello") {
            assert!(start.elapsed() < Duration::from_secs(10), "{}", screen(&s));
            thread::sleep(Duration::from_millis(5));
        }
        assert!(s.scroll(500.0, 10.0, 0, 0));
        assert!(!screen(&s).contains("got-hello"));
        assert!(!s.scroll(1e6, 10.0, 0, 0), "must stop at the top");
        s.write(b"\r".to_vec());
        while !s.exited.load(Acquire) {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn closing_ends_even_a_stubborn_program() {
        let argv = ["/bin/sh", "-c", "trap '' HUP QUIT; echo up; while :; do sleep 0.1; done"].map(String::from);
        let s = Session::start(&argv, &["PATH=/usr/bin:/bin".into()], "/", Size { cols: 20, rows: 5 }, |_| {}).unwrap();
        let start = Instant::now();
        while s.last_line() != "up" {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
        let exited = s.exited.clone();
        drop(s);
        while !exited.load(Acquire) {
            assert!(start.elapsed() < Duration::from_secs(15), "still running");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn reading_history_stays_put_while_output_arrives() {
        let argv = ["/bin/sh", "-c", "seq 100; read x; seq 101 150; echo end; read y"].map(String::from);
        let s = Session::start(&argv, &["PATH=/usr/bin:/bin".into()], "/", Size { cols: 20, rows: 5 }, |_| {}).unwrap();
        let start = Instant::now();
        let wait = |text: &str| while s.last_line() != text {
            assert!(start.elapsed() < Duration::from_secs(10), "{}", s.last_line());
            thread::sleep(Duration::from_millis(5));
        };
        wait("100");
        s.scroll(200.0, 10.0, 0, 0);
        let top = |s: &Session| {
            let t = s.term.lock();
            let l = Line(-(t.grid().display_offset() as i32));
            t.bounds_to_string(Point::new(l, Column(0)), Point::new(l, Column(19))).trim().parse::<i32>().unwrap()
        };
        let before = top(&s);
        // Straight to the program: typing would jump to the newest line.
        s.input.send(b"\r".to_vec()).unwrap();
        wait("end");
        assert_eq!(top(&s), before);
        s.scroll(10.0, 10.0, 0, 0);
        assert_eq!(top(&s), before - 1, "one line further, not a jump");
    }

    #[test]
    fn notices_a_failed_command() {
        let script = r"printf '$ gti status\nbash: gti: command not found, and a line longer than the screen\n\033]2;pd-failed|127|/root\007\n~ exit 127\n$ '; read x";
        let argv = ["/bin/sh", "-c", script].map(String::from);
        let s = Session::start(&argv, &["PATH=/usr/bin:/bin".into()], "/", Size { cols: 30, rows: 8 }, |_| {}).unwrap();
        let start = Instant::now();
        let f = loop {
            if let Some(f) = s.failure.lock().unwrap().take() { break f }
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!((f.status, f.command.as_str(), f.cwd.as_str()), (127, "gti status", "/root"));
        assert!(f.output.ends_with("longer than the screen"), "{}", f.output);
        s.write(b"\r".to_vec());
    }
}
