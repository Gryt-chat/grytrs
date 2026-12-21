use gryt_core::lan_discovery::{self as ld, LanServer};
use std::ffi::{c_char, c_void, CStr, CString};
use std::time::{Duration, Instant};

type Ref = *mut c_void;
type BrowseReply = extern "C" fn(Ref, u32, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);
type ResolveReply = extern "C" fn(Ref, u32, u32, i32, *const c_char, *const c_char, u16, u16, *const u8, *mut c_void);

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn DNSServiceBrowse(sd: *mut Ref, flags: u32, iface: u32, regtype: *const c_char, domain: *const c_char, reply: BrowseReply, ctx: *mut c_void) -> i32;
    fn DNSServiceResolve(sd: *mut Ref, flags: u32, iface: u32, name: *const c_char, regtype: *const c_char, domain: *const c_char, reply: ResolveReply, ctx: *mut c_void) -> i32;
    fn DNSServiceRefSockFD(sd: Ref) -> i32;
    fn DNSServiceProcessResult(sd: Ref) -> i32;
    fn DNSServiceRefDeallocate(sd: Ref);
    fn if_nametoindex(name: *const c_char) -> u32;
    fn poll(fds: *mut PollFd, n: u32, timeout: i32) -> i32;
}

const FLAG_ADD: u32 = 0x2;
const LOCAL_ONLY: u32 = u32::MAX;
const RESOLVE_FOR: Duration = Duration::from_secs(10);

pub enum Event {
    Found(LanServer),
    Gone(String),
}

enum Raw {
    Added { name: CString, regtype: CString, domain: CString },
    Removed(String),
    Resolved { name: String, host: String, port: u16, txt: Vec<u8>, local: bool },
}

type Ctx = (String, *mut Vec<Raw>);

struct Resolve {
    sd: Ref,
    ctx: *mut Ctx,
    started: Instant,
}

impl Resolve {
    fn name(&self) -> &str {
        // SAFETY: ctx is from Box::into_raw and freed only after the ref, in finish.
        unsafe { &(*self.ctx).0 }
    }
}

// The `dns-sd -B` / `-L` pair Gryt runs on macOS, through mDNSResponder's own API.
pub struct Browser {
    browse: Ref,
    raw: *mut Vec<Raw>,
    resolves: Vec<Resolve>,
}

// SAFETY: moved once onto the scan thread and used only there; mDNSResponder calls back on whichever thread processes results.
unsafe impl Send for Browser {}

fn text<'a>(p: *const c_char) -> Option<&'a CStr> {
    // SAFETY: mDNSResponder hands NUL-terminated strings that live for the callback.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) })
}

#[allow(clippy::too_many_arguments)]
extern "C" fn on_browse(_: Ref, flags: u32, _: u32, err: i32, name: *const c_char, regtype: *const c_char, domain: *const c_char, ctx: *mut c_void) {
    let (Some(name), Some(regtype), Some(domain)) = (text(name), text(regtype), text(domain)) else { return };
    if err != 0 {
        return;
    }
    // SAFETY: ctx is the Browser's boxed Vec, alive while its refs are.
    let raw = unsafe { &mut *(ctx as *mut Vec<Raw>) };
    raw.push(if flags & FLAG_ADD != 0 {
        Raw::Added { name: name.to_owned(), regtype: regtype.to_owned(), domain: domain.to_owned() }
    } else {
        Raw::Removed(name.to_string_lossy().into_owned())
    });
}

#[allow(clippy::too_many_arguments)]
extern "C" fn on_resolve(_: Ref, _: u32, iface: u32, err: i32, _: *const c_char, host: *const c_char, port: u16, txt_len: u16, txt: *const u8, ctx: *mut c_void) {
    let Some(host) = text(host).filter(|_| err == 0) else { return };
    // SAFETY: ctx is the Resolve's boxed name, alive until its ref is deallocated; the TXT bytes live for the callback.
    let (name, raw, txt) = unsafe {
        let (name, raw) = &*(ctx as *const Ctx);
        (name, &mut **raw, if txt.is_null() { &[][..] } else { std::slice::from_raw_parts(txt, txt_len as usize) })
    };
    let host = host.to_string_lossy().trim_end_matches('.').to_string();
    raw.push(Raw::Resolved { name: name.clone(), host, port: u16::from_be(port), txt: txt.to_vec(), local: iface == LOCAL_ONLY || iface == loopback_index() });
}

fn loopback_index() -> u32 {
    // SAFETY: a NUL-terminated literal. 0 means lo0 was not found, and must not match an index.
    let lo = unsafe { if_nametoindex(c"lo0".as_ptr()) };
    if lo == 0 { LOCAL_ONLY } else { lo }
}

fn found(name: String, host: String, port: u16, txt: &[u8], local: bool) -> Option<LanServer> {
    let kv = ld::txt_pairs(txt);
    ld::trusted_host(&host, local).then(|| LanServer { name, host, port, version: kv.get("version").cloned(), server_id: kv.get("server_id").cloned() })
}

impl Browser {
    pub fn start() -> std::io::Result<Self> {
        let raw = Box::into_raw(Box::new(Vec::new()));
        let mut browse: Ref = std::ptr::null_mut();
        let regtype = c"_gryt._tcp";
        // SAFETY: raw stays allocated until Drop, after the ref is deallocated; on failure there's no ref to call back.
        let err = unsafe { DNSServiceBrowse(&mut browse, 0, 0, regtype.as_ptr(), std::ptr::null(), on_browse, raw as *mut c_void) };
        if err != 0 {
            drop(unsafe { Box::from_raw(raw) });
            return Err(std::io::Error::other(format!("DNSServiceBrowse failed ({err})")));
        }
        Ok(Self { browse, raw, resolves: Vec::new() })
    }

    // None once the browse is dead, as when mDNSResponder restarts and its socket hangs up.
    pub fn poll(&mut self, timeout_ms: i32) -> Option<Vec<Event>> {
        let refs: Vec<Ref> = std::iter::once(self.browse).chain(self.resolves.iter().map(|r| r.sd)).collect();
        // SAFETY: every ref here is live, and fds is a valid array of its length.
        let ready = unsafe {
            let mut fds: Vec<PollFd> = refs.iter().map(|&sd| PollFd { fd: DNSServiceRefSockFD(sd), events: 1, revents: 0 }).collect();
            (poll(fds.as_mut_ptr(), fds.len() as u32, timeout_ms) > 0).then_some(fds)
        };
        let mut failed = Vec::new();
        for (fd, &sd) in ready.iter().flatten().zip(&refs) {
            // SAFETY: a readable ref; the callbacks it runs only push to raw.
            if fd.revents != 0 && unsafe { DNSServiceProcessResult(sd) } != 0 {
                failed.push(sd);
            }
        }
        if failed.contains(&self.browse) {
            return None;
        }
        self.finish(|r| failed.contains(&r.sd));
        let mut out = Vec::new();
        // SAFETY: raw is ours until Drop, and no callback runs outside DNSServiceProcessResult above.
        let pending = std::mem::take(unsafe { &mut *self.raw });
        for raw in pending {
            match raw {
                Raw::Added { name, regtype, domain } => self.resolve(name, &regtype, &domain),
                Raw::Removed(name) => {
                    self.finish(|r| r.name() == name);
                    out.push(Event::Gone(name));
                }
                Raw::Resolved { name, host, port, txt, local } => {
                    self.finish(|r| r.name() == name);
                    out.extend(found(name, host, port, &txt, local).map(Event::Found));
                }
            }
        }
        self.finish(|r| r.started.elapsed() >= RESOLVE_FOR);
        Some(out)
    }

    fn resolve(&mut self, name: CString, regtype: &CStr, domain: &CStr) {
        let text = name.to_string_lossy().into_owned();
        if self.resolves.iter().any(|r| r.name() == text) {
            return;
        }
        let ctx = Box::into_raw(Box::new((text, self.raw)));
        let mut sd: Ref = std::ptr::null_mut();
        // SAFETY: as in start; ctx is freed in finish right after the ref, or here if there's no ref.
        let err = unsafe { DNSServiceResolve(&mut sd, 0, 0, name.as_ptr(), regtype.as_ptr(), domain.as_ptr(), on_resolve, ctx as *mut c_void) };
        if err == 0 {
            self.resolves.push(Resolve { sd, ctx, started: Instant::now() });
        } else {
            drop(unsafe { Box::from_raw(ctx) });
        }
    }

    fn finish(&mut self, done: impl Fn(&Resolve) -> bool) {
        self.resolves.retain(|r| {
            let over = done(r);
            if over {
                // SAFETY: the ref is live and leaves the list here, so it and its ctx are freed once.
                unsafe {
                    DNSServiceRefDeallocate(r.sd);
                    drop(Box::from_raw(r.ctx));
                }
            }
            !over
        });
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.finish(|_| true);
        // SAFETY: the browse ref is live until here, and nothing calls back into raw once it's gone.
        unsafe {
            DNSServiceRefDeallocate(self.browse);
            drop(Box::from_raw(self.raw));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loopback_target_counts_only_from_this_machine() {
        assert!(found("Box".into(), "127.0.0.1".into(), 5000, b"", false).is_none());
        assert!(found("Box".into(), "localhost".into(), 5000, b"", false).is_none());
        assert_eq!(found("Box".into(), "127.0.0.1".into(), 5000, b"", true).unwrap().host, "127.0.0.1");
        assert_eq!(found("Box".into(), "box.local".into(), 5000, b"\x0eversion=1.12.7", false).unwrap().version.as_deref(), Some("1.12.7"));
    }
}
