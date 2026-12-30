use std::collections::VecDeque;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::fd::{Fd, Wake};
use crate::compositor::{Compositor, Output, Picture};
use crate::shelf::{Keyed, Shelf};
use crate::wire::split;

const FDS: usize = 28;
const READ: usize = 1 << 16;
const MAX_UNSENT: usize = 1 << 20;

#[derive(Clone)]
pub struct Drawn {
    pub picture: Picture<Fd>,
    pub at: Instant,
}

impl Keyed for Drawn {
    fn key(&self) -> u64 {
        self.picture.key
    }
}

pub struct Shared {
    shelf: Mutex<Shelf<Drawn>>,
    fresh: Condvar,
    back: Mutex<Vec<u64>>,
    pub wake: Wake,
    pub resized: Mutex<Option<(u32, u32)>>,
    pub closing: AtomicBool,
    pub drawn: AtomicU64,
    pub skipped: AtomicU64,
    pub turn: Mutex<()>,
}

impl Shared {
    pub fn new() -> std::io::Result<Shared> {
        Ok(Shared { shelf: Mutex::default(), fresh: Condvar::new(), back: Mutex::default(), wake: Wake::new()?, resized: Mutex::default(), closing: AtomicBool::new(false), drawn: AtomicU64::new(0), skipped: AtomicU64::new(0), turn: Mutex::new(()) })
    }

    fn put(&self, d: Drawn) -> Option<u64> {
        let (back, skipped) = self.shelf.lock().unwrap().put(d);
        self.drawn.fetch_add(1, Relaxed);
        self.skipped.fetch_add(u64::from(skipped), Relaxed);
        self.fresh.notify_all();
        back
    }

    pub fn take(&self, wait: Duration) -> Option<Drawn> {
        let shelf = self.shelf.lock().unwrap();
        self.fresh.wait_timeout_while(shelf, wait, |s| !s.fresh()).unwrap().0.take()
    }

    pub fn done(&self) {
        if let Some(key) = self.shelf.lock().unwrap().done() {
            self.back.lock().unwrap().push(key);
            self.wake.ring();
        }
    }

    pub fn offer_again(&self) {
        self.done();
        self.shelf.lock().unwrap().offer_again();
    }
}

struct Client {
    stream: UnixStream,
    screen: Compositor<Fd>,
    unread: Vec<u8>,
    fds: VecDeque<Fd>,
}

impl Client {
    fn read(&mut self) -> std::io::Result<usize> {
        let start = self.unread.len();
        self.unread.resize(start + READ, 0);
        // SAFETY: every pointer in msg outlives the call, and each descriptor received is owned exactly once.
        let n = unsafe {
            let mut iov = libc::iovec { iov_base: self.unread[start..].as_mut_ptr().cast(), iov_len: READ };
            let mut control = [0u64; 32];
            let mut msg: libc::msghdr = std::mem::zeroed();
            (msg.msg_iov, msg.msg_iovlen) = (&mut iov, 1);
            msg.msg_control = control.as_mut_ptr().cast();
            msg.msg_controllen = libc::CMSG_SPACE((FDS * 4) as u32) as _;
            let n = libc::recvmsg(self.stream.as_raw_fd(), &mut msg, libc::MSG_CMSG_CLOEXEC | libc::MSG_DONTWAIT);
            if n >= 0 {
                let mut c = libc::CMSG_FIRSTHDR(&msg);
                while !c.is_null() {
                    if ((*c).cmsg_level, (*c).cmsg_type) == (libc::SOL_SOCKET, libc::SCM_RIGHTS) {
                        let data = libc::CMSG_DATA(c).cast::<libc::c_int>();
                        let count = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / 4;
                        for i in 0..count {
                            self.fds.push_back(Fd::from_raw(data.add(i).read_unaligned()));
                        }
                    }
                    c = libc::CMSG_NXTHDR(&msg, c);
                }
            }
            n
        };
        self.unread.truncate(start + n.max(0) as usize);
        if n < 0 { Err(std::io::Error::last_os_error()) } else { Ok(n as usize) }
    }

    fn answer(&mut self) -> Result<(), String> {
        let mut used = 0;
        while let Some((m, size)) = split(&self.unread[used..])? {
            let object = m.object;
            if let Err(why) = self.screen.handle(m, &mut self.fds) {
                self.screen.refuse(object, &why);
                self.write();
                return Err(why);
            }
            used += size;
        }
        self.unread.drain(..used);
        Ok(())
    }

    fn write(&mut self) -> bool {
        while !self.screen.out.is_empty() {
            match self.stream.write(&self.screen.out) {
                Ok(n) => drop(self.screen.out.drain(..n)),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return self.screen.out.len() < MAX_UNSENT,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        true
    }
}

fn monotonic() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: t is a live timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

pub fn next_tick(last: Duration, now: Duration, interval: Duration) -> Duration {
    if now < last + interval * 2 { last + interval } else { now }
}

pub fn listen(at: &Path, output: Output, shared: Arc<Shared>) -> std::io::Result<()> {
    let listener = UnixListener::bind(at)?;
    listener.set_nonblocking(true)?;
    std::thread::Builder::new().name("browser-screen".into()).spawn(move || serve(listener, output, &shared)).map(drop)
}

fn serve(listener: UnixListener, mut output: Output, shared: &Shared) {
    let keys = Arc::new(AtomicU64::new(1));
    let interval = Duration::from_secs(1) / output.fps.max(1);
    let mut clients: Vec<Client> = vec![];
    let mut last = Duration::ZERO;
    while !shared.closing.load(Relaxed) {
        let wait = clients.iter().any(|c| c.screen.waiting()).then(|| next_tick(last, monotonic(), interval).saturating_sub(monotonic()));
        let mut polled: Vec<libc::pollfd> = [listener.as_raw_fd(), shared.wake.raw()].into_iter().map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
        polled.extend(clients.iter().map(|c| libc::pollfd { fd: c.stream.as_raw_fd(), events: libc::POLLIN | if c.screen.out.is_empty() { 0 } else { libc::POLLOUT }, revents: 0 }));
        let timeout = wait.map(|w| libc::timespec { tv_sec: w.as_secs() as _, tv_nsec: w.subsec_nanos() as _ });
        // SAFETY: the list and the timeout outlive the call.
        unsafe { libc::ppoll(polled.as_mut_ptr(), polled.len() as _, timeout.as_ref().map_or(std::ptr::null(), |t| t), std::ptr::null()) };
        shared.wake.clear();
        if let Some((width, height)) = shared.resized.lock().unwrap().take() {
            output = Output { width, height, ..output };
            clients.iter_mut().for_each(|c| c.screen.resize(output));
        }
        for key in std::mem::take(&mut *shared.back.lock().unwrap()) {
            clients.iter_mut().for_each(|c| c.screen.release(key));
        }
        let mut index = 0;
        clients.retain_mut(|c| {
            index += 1;
            if polled[index + 1].revents & !libc::POLLOUT == 0 {
                return true;
            }
            match c.read() {
                Ok(0) => return false,
                Err(e) => return e.kind() == std::io::ErrorKind::WouldBlock,
                Ok(_) => {}
            }
            if let Err(why) = c.answer() {
                eprintln!("screen   sent a client away: {why}");
                return false;
            }
            while let Some(picture) = c.screen.pictures.pop_front() {
                if let Some(back) = shared.put(Drawn { picture, at: Instant::now() }) {
                    c.screen.release(back);
                }
            }
            if std::mem::take(&mut c.screen.replaced) {
                let back = shared.shelf.lock().unwrap().clear();
                back.into_iter().for_each(|k| c.screen.release(k));
            }
            true
        });
        let now = monotonic();
        let due = next_tick(last, now, interval);
        if now >= due && clients.iter().any(|c| c.screen.waiting()) {
            last = due;
            clients.iter_mut().for_each(|c| c.screen.tick(due));
        }
        clients.retain_mut(Client::write);
        while let Ok((stream, _)) = listener.accept() {
            if stream.set_nonblocking(true).is_ok() {
                clients.push(Client { stream, screen: Compositor::new(output, keys.clone()), unread: vec![], fds: VecDeque::new() });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_keep_their_beat_and_start_at_once_after_a_pause() {
        let ms = Duration::from_millis;
        assert_eq!(next_tick(ms(100), ms(103), ms(8)), ms(108));
        assert_eq!(next_tick(ms(100), ms(110), ms(8)), ms(108));
        assert_eq!(next_tick(ms(100), ms(500), ms(8)), ms(500));
    }

    fn send_with(s: &UnixStream, bytes: &[u8], fd: libc::c_int) {
        // SAFETY: every pointer in msg outlives the call.
        unsafe {
            let mut iov = libc::iovec { iov_base: bytes.as_ptr().cast_mut().cast(), iov_len: bytes.len() };
            let mut control = [0u64; 4];
            let mut msg: libc::msghdr = std::mem::zeroed();
            (msg.msg_iov, msg.msg_iovlen, msg.msg_control) = (&mut iov, 1, control.as_mut_ptr().cast());
            msg.msg_controllen = libc::CMSG_SPACE(4) as _;
            let c = libc::CMSG_FIRSTHDR(&msg);
            ((*c).cmsg_level, (*c).cmsg_type, (*c).cmsg_len) = (libc::SOL_SOCKET, libc::SCM_RIGHTS, libc::CMSG_LEN(4) as _);
            libc::CMSG_DATA(c).cast::<libc::c_int>().write_unaligned(fd);
            assert_eq!(libc::sendmsg(s.as_raw_fd(), &msg, 0), bytes.len() as isize);
        }
    }

    #[test]
    fn a_picture_drawn_in_shared_memory_arrives_whole() {
        use crate::wire::event;
        let at = std::env::temp_dir().join(format!("gryt-drawn-{}", std::process::id()));
        let _ = std::fs::remove_file(&at);
        let shared = Arc::new(Shared::new().unwrap());
        listen(&at, Output { width: 8, height: 4, fps: 60, gpu: false }, shared.clone()).unwrap();
        // SAFETY: a new descriptor, owned by the Fd from here on.
        let memory = unsafe { Fd::from_raw(libc::memfd_create(c"picture".as_ptr(), libc::MFD_CLOEXEC)) };
        let pixels: Vec<u8> = (0..128).collect();
        // SAFETY: the pointer and length are pixels' own.
        assert_eq!(unsafe { libc::write(memory.raw(), pixels.as_ptr().cast(), 128) }, 128);
        let mut b = Vec::new();
        drop(event(&mut b, 1, 1).u32(2));
        drop(event(&mut b, 2, 0).u32(1).string("wl_compositor").u32(4).u32(3));
        drop(event(&mut b, 2, 0).u32(3).string("wl_shm").u32(1).u32(4));
        drop(event(&mut b, 2, 0).u32(5).string("xdg_wm_base").u32(3).u32(5));
        drop(event(&mut b, 3, 0).u32(6));
        drop(event(&mut b, 5, 2).u32(7).u32(6));
        drop(event(&mut b, 7, 1).u32(8));
        drop(event(&mut b, 6, 6));
        // The descriptor isn't a word of its own on the wire; it rides along with the message.
        drop(event(&mut b, 4, 0).u32(9).u32(128));
        drop(event(&mut b, 9, 0).u32(10).u32(0).u32(8).u32(4).u32(32).u32(1));
        drop(event(&mut b, 6, 1).u32(10).u32(0).u32(0));
        drop(event(&mut b, 6, 6));
        let s = UnixStream::connect(&at).unwrap();
        send_with(&s, &b, memory.raw());
        let drawn = shared.take(Duration::from_secs(5)).expect("a picture");
        let crate::compositor::Memory::Shared(fd) = &*drawn.picture.memory else { panic!("not shared memory") };
        assert_eq!(fd.bytes().unwrap(), pixels);
        shared.closing.store(true, Relaxed);
        shared.wake.ring();
        let _ = std::fs::remove_file(&at);
    }

    #[test]
    fn a_client_gets_its_globals_over_the_socket() {
        use std::io::Read;
        let at = std::env::temp_dir().join(format!("gryt-screen-{}", std::process::id()));
        let _ = std::fs::remove_file(&at);
        let shared = Arc::new(Shared::new().unwrap());
        listen(&at, Output { width: 64, height: 32, fps: 60, gpu: false }, shared.clone()).unwrap();
        let mut s = UnixStream::connect(&at).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut ask = Vec::new();
        drop(crate::wire::event(&mut ask, 1, 1).u32(2));
        drop(crate::wire::event(&mut ask, 1, 0).u32(3));
        s.write_all(&ask).unwrap();
        let mut got = vec![0; 4096];
        let mut n = 0;
        while !got[..n].windows(8).any(|w| w == [3u32.to_ne_bytes(), (12u32 << 16).to_ne_bytes()].concat()) {
            n += s.read(&mut got[n..]).unwrap();
        }
        assert!(got[..n].windows(11).any(|w| w == b"xdg_wm_base"));
        shared.closing.store(true, Relaxed);
        shared.wake.ring();
        let _ = std::fs::remove_file(&at);
    }
}
