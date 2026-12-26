use std::collections::VecDeque;
use std::sync::Mutex;

use gryt_core::bug_report as br;

static LINES: Mutex<VecDeque<(i64, String)>> = Mutex::new(VecDeque::new());

// On disk as well, since a crash in native code takes the lines in memory with it.
static KEPT: Mutex<Option<(std::fs::File, usize)>> = Mutex::new(None);

const CHUNK: usize = 4096;
const KEPT_MAX: usize = 1 << 20;

// Captured lines go into bug reports, so a URL from a message is logged by its host alone.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default()
}

// A Debug print of a state can carry codes, names and hosts; this keeps the variant name.
pub fn variant(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}").split([' ', '{', '(']).next().unwrap_or_default().to_string()
}

fn write_kept(line: &str) {
    use std::io::{Seek, Write};
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let Some((file, size)) = kept.as_mut() else { return };
    if *size > KEPT_MAX {
        let _ = file.set_len(0).and_then(|_| file.rewind());
        *size = 0;
    }
    *size += line.len() + 1;
    let _ = file.write_all(format!("{line}\n").as_bytes());
}

pub fn keep(path: &std::path::Path) {
    let held = LINES.lock().unwrap_or_else(|e| e.into_inner());
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = std::fs::File::create(path).ok().map(|f| (f, 0));
    held.iter().for_each(|(_, line)| write_kept(line));
}

fn push(at: i64, text: &str) {
    let mut held = LINES.lock().unwrap_or_else(|e| e.into_inner());
    let line = br::log_line(at, text);
    write_kept(&line);
    held.push_back((at, line));
    while held.len() > br::LOG_MAX_LINES || held.front().is_some_and(|(t, _)| *t < at - br::LOG_WINDOW_MS) {
        held.pop_front();
    }
}

pub fn recent() -> Vec<String> {
    let held = LINES.lock().unwrap_or_else(|e| e.into_inner());
    br::recent_log(&held.iter().cloned().collect::<Vec<_>>(), crate::now_ms())
}

// For the panic hook: a panic while this thread holds the lock would otherwise hang instead of relaunching.
pub fn try_recent() -> Vec<String> {
    let held = match LINES.try_lock() {
        Ok(held) => held,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return Vec::new(),
    };
    br::recent_log(&held.iter().cloned().collect::<Vec<_>>(), crate::now_ms())
}

// Fixed buffers only. A line past the buffer is cut, and the rest of it is skipped.
struct Lines {
    buf: [u8; CHUNK],
    len: usize,
    skipping: bool,
}

impl Lines {
    fn feed(&mut self, chunk: &[u8]) {
        for byte in chunk {
            if *byte == b'\n' {
                if self.len > 0 {
                    push(crate::now_ms(), String::from_utf8_lossy(&self.buf[..self.len]).trim_end());
                }
                (self.len, self.skipping) = (0, false);
            } else if self.len < CHUNK {
                self.buf[self.len] = *byte;
                self.len += 1;
            } else {
                self.skipping = true;
            }
        }
    }
}

// Reading never waits on the terminal: a chunk the real stderr can't take right now is dropped.
fn drain(mut read: impl FnMut(&mut [u8]) -> Option<usize>, mut forward: impl FnMut(&[u8]), restore: impl FnOnce()) {
    let (mut chunk, mut lines) = ([0u8; CHUNK], Lines { buf: [0; CHUNK], len: 0, skipping: false });
    while let Some(n) = read(&mut chunk).filter(|n| *n > 0) {
        forward(&chunk[..n]);
        lines.feed(&chunk[..n]);
    }
    restore();
}

#[cfg(unix)]
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[cfg(unix)]
unsafe extern "C" {
    fn pipe(fds: *mut i32) -> i32;
    fn dup(fd: i32) -> i32;
    fn dup2(from: i32, to: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn poll(fds: *mut PollFd, n: std::ffi::c_ulong, timeout: i32) -> i32;
}

pub fn install() {
    #[cfg(unix)]
    for fd in [2, 1] {
        capture(fd);
    }
    #[cfg(windows)]
    for which in [win::STD_ERROR, win::STD_OUTPUT] {
        capture(which);
    }
}

#[cfg(unix)]
fn capture(fd: i32) {
    const POLLOUT: i16 = 4;
    let mut ends = [0; 2];
    let original = unsafe {
        if pipe(ends.as_mut_ptr()) != 0 {
            return;
        }
        let original = dup(fd);
        if original < 0 || dup2(ends[1], fd) < 0 {
            return;
        }
        close(ends[1]);
        original
    };
    let input = ends[0];
    std::thread::spawn(move || {
        drain(
            |buf| loop {
                let n = unsafe { libc::read(input, buf.as_mut_ptr().cast(), buf.len()) };
                if n >= 0 {
                    return Some(n as usize);
                }
                if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                    return None;
                }
            },
            // A pipe that polls writable takes at least a chunk, so this write cannot block.
            |bytes| unsafe {
                let mut p = PollFd { fd: original, events: POLLOUT, revents: 0 };
                if poll(&mut p, 1, 0) == 1 && p.revents & POLLOUT != 0 {
                    libc::write(original, bytes.as_ptr().cast(), bytes.len());
                }
            },
            || unsafe {
                dup2(original, fd);
            },
        );
    });
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    pub type Handle = *mut c_void;
    pub const STD_OUTPUT: u32 = -11i32 as u32;
    pub const STD_ERROR: u32 = -12i32 as u32;
    pub const FILE_TYPE_DISK: u32 = 1;
    pub const FILE_TYPE_CHAR: u32 = 2;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetStdHandle(which: u32) -> Handle;
        pub fn SetStdHandle(which: u32, handle: Handle) -> i32;
        pub fn CreatePipe(read: *mut Handle, write: *mut Handle, attrs: *const c_void, size: u32) -> i32;
        pub fn ReadFile(h: Handle, buf: *mut u8, len: u32, done: *mut u32, overlapped: *mut c_void) -> i32;
        pub fn WriteFile(h: Handle, buf: *const u8, len: u32, done: *mut u32, overlapped: *mut c_void) -> i32;
        pub fn GetFileType(h: Handle) -> u32;
    }
}

// std reads the std handle on every write, so swapping it is enough; the 1 MiB pipe is slack for a stalled console.
#[cfg(windows)]
fn capture(which: u32) {
    use win::*;
    let (mut input, mut output): (Handle, Handle) = (std::ptr::null_mut(), std::ptr::null_mut());
    let original = unsafe {
        let original = GetStdHandle(which);
        if CreatePipe(&mut input, &mut output, std::ptr::null(), 1 << 20) == 0 || SetStdHandle(which, output) == 0 {
            return;
        }
        original
    };
    let usable = !original.is_null() && original as usize != usize::MAX && matches!(unsafe { GetFileType(original) }, FILE_TYPE_DISK | FILE_TYPE_CHAR);
    let (input, original) = (input as usize, original as usize);
    std::thread::spawn(move || {
        let (input, original) = (input as Handle, original as Handle);
        drain(
            |buf| {
                let mut done = 0;
                (unsafe { ReadFile(input, buf.as_mut_ptr(), buf.len() as u32, &mut done, std::ptr::null_mut()) } != 0).then_some(done as usize)
            },
            |bytes| {
                let mut done = 0;
                if usable {
                    unsafe { WriteFile(original, bytes.as_ptr(), bytes.len() as u32, &mut done, std::ptr::null_mut()) };
                }
            },
            || unsafe {
                SetStdHandle(which, original);
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_states_are_logged_without_their_contents() {
        assert_eq!(host("https://user:pw@docs.example.com:8443/d/abc?usp=sharing#x"), "docs.example.com:8443");
        assert_eq!(host("chat.example/uploads/a.png"), "chat.example");
        #[derive(Debug)]
        #[allow(dead_code)]
        enum State {
            SigningIn { username: String },
            Done,
        }
        assert_eq!(variant(&State::SigningIn { username: "someone".into() }), "SigningIn");
        assert_eq!(variant(&State::Done), "Done");
    }
}
