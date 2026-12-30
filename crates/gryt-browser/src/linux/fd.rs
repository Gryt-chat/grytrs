use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::OnceLock;

struct Map(*mut libc::c_void, usize);

// SAFETY: the mapping is read-only and unmapped once, when the last holder of the Fd drops it.
unsafe impl Send for Map {}
// SAFETY: as above.
unsafe impl Sync for Map {}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: a mapping made by mmap with this length.
        unsafe { libc::munmap(self.0, self.1) };
    }
}

pub struct Fd {
    fd: OwnedFd,
    map: OnceLock<Option<Map>>,
}

impl Fd {
    // SAFETY: the caller hands over a descriptor nothing else closes.
    pub unsafe fn from_raw(fd: RawFd) -> Fd {
        Fd { fd: unsafe { OwnedFd::from_raw_fd(fd) }, map: OnceLock::new() }
    }

    pub fn raw(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    pub fn len(&self) -> usize {
        // SAFETY: a seek on a live descriptor; a dmabuf answers with its size.
        unsafe { libc::lseek(self.raw(), 0, libc::SEEK_END) }.max(0) as usize
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        let map = self.map.get_or_init(|| {
            let len = self.len();
            // SAFETY: a fresh read-only mapping of the whole file.
            let p = if len == 0 { libc::MAP_FAILED } else { unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, self.raw(), 0) } };
            (p != libc::MAP_FAILED).then_some(Map(p, len))
        });
        // SAFETY: the mapping lives as long as self. Only our own browser holds the other end of this memory.
        map.as_ref().map(|m| unsafe { std::slice::from_raw_parts(m.0.cast(), m.1) })
    }
}

pub struct Wake(OwnedFd);

impl Wake {
    pub fn new() -> std::io::Result<Wake> {
        // SAFETY: a new descriptor, owned from here on.
        match unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) } {
            fd if fd < 0 => Err(std::io::Error::last_os_error()),
            fd => Ok(Wake(unsafe { OwnedFd::from_raw_fd(fd) })),
        }
    }

    pub fn raw(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    pub fn ring(&self) {
        // SAFETY: eight bytes from a live u64.
        unsafe { libc::write(self.raw(), (&1u64 as *const u64).cast(), 8) };
    }

    pub fn clear(&self) {
        let mut n = 0u64;
        // SAFETY: eight bytes into a live u64.
        unsafe { libc::read(self.raw(), (&mut n as *mut u64).cast(), 8) };
    }
}
