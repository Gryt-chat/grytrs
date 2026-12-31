use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::server::{Shared, listen};
use super::{Screen, gpu};
use crate::compositor::Output;
use crate::control::without_gpu;
use crate::launch::{KEPT_ENV, STALE, args};
use crate::{Gpu, Opening, devtools};

static OPENED: AtomicU32 = AtomicU32::new(0);
const STARTS_WITHIN: Duration = Duration::from_secs(30);
const ENDS_WITHIN: Duration = Duration::from_secs(5);

pub struct Process {
    group: libc::pid_t,
    ended: Arc<(Mutex<bool>, Condvar)>,
    shared: Arc<Shared>,
    dir: PathBuf,
}

impl Process {
    fn start(mut command: Command, shared: Arc<Shared>, dir: PathBuf) -> Result<Process, String> {
        let ended = Arc::new((Mutex::new(false), Condvar::new()));
        let (tell, told) = mpsc::channel();
        let end = ended.clone();
        // The death signal fires when the thread that started the browser goes, so that thread stays to wait for it.
        std::thread::Builder::new()
            .name("browser-process".into())
            .spawn(move || {
                let mut child = match command.spawn() {
                    Ok(c) => c,
                    Err(e) => return drop(tell.send(Err(e.to_string()))),
                };
                let _ = tell.send(Ok(child.id() as libc::pid_t));
                // SAFETY: waits without reaping, so the pid can't be another process's while ended is still false.
                unsafe {
                    let mut info: libc::siginfo_t = std::mem::zeroed();
                    while libc::waitid(libc::P_PID, child.id(), &mut info, libc::WEXITED | libc::WNOWAIT) < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {}
                }
                let mut over = end.0.lock().unwrap();
                *over = true;
                let status = child.wait();
                eprintln!("screen   the browser ended: {}", status.map_or_else(|e| e.to_string(), |s| s.to_string()));
                end.1.notify_all();
            })
            .map_err(|e| e.to_string())?;
        let group = told.recv().map_err(|e| e.to_string())??;
        Ok(Process { group, ended, shared, dir })
    }

    pub fn ended(&self) -> bool {
        *self.ended.0.lock().unwrap()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            let over = self.ended.0.lock().unwrap();
            if *over {
                break;
            }
            // SAFETY: the group is our own child's, and it isn't reaped while the lock is held.
            unsafe { libc::kill(-self.group, signal) };
            drop(self.ended.1.wait_timeout_while(over, ENDS_WITHIN, |o| !*o));
        }
        self.shared.closing.store(true, Relaxed);
        self.shared.wake.ring();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn node_for(want: &Gpu) -> Result<Option<PathBuf>, String> {
    match want {
        Gpu::Off => Ok(None),
        Gpu::Node(n) => gpu::encodes_on(n).map(|()| Some(n.clone())),
        Gpu::Auto => {
            let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri").into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).collect();
            nodes.sort();
            Ok(nodes.into_iter().find(|n| gpu::encodes_on(n).inspect_err(|e| eprintln!("screen   not using {}: {e}", n.display())).is_ok()))
        }
    }
}

fn runtime_dir() -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("gryt-browser-{}-{}", std::process::id(), OPENED.fetch_add(1, Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

fn command(o: &Opening, port: u16, size: (u32, u32), node: Option<&Path>, dir: &Path) -> Command {
    let mut c = Command::new(&o.exe);
    c.args(args(port, &o.profile, &o.url, size, node, o.mute, &o.extra)).env_clear().stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if std::env::var_os("GRYT_BROWSER_LOG").is_some() {
        c.arg("--enable-logging=stderr").stderr(Stdio::inherit());
    }
    c.envs(KEPT_ENV.iter().filter_map(|k| Some((*k, std::env::var_os(k)?))));
    c.env("HOME", &o.profile).env("TMPDIR", o.profile.join("tmp")).env("XDG_RUNTIME_DIR", dir).env("WAYLAND_DISPLAY", dir.join("wayland"));
    c.process_group(0);
    // SAFETY: prctl is async-signal-safe and touches nothing of ours.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong);
            Ok(())
        })
    };
    c
}

pub fn open(o: &Opening) -> Result<Screen, String> {
    let node = node_for(&o.gpu)?;
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let (size, fps) = if node.is_some() { ((o.size.0 & !1, o.size.1 & !1), o.fps.clamp(1, 240)) } else if o.capped { without_gpu(o.size, o.fps, cpus) } else { ((o.size.0 & !1, o.size.1 & !1), o.fps.clamp(1, 240)) };
    let say = |what: &str, e: std::io::Error| format!("{what}: {e}");
    std::fs::create_dir_all(&o.profile).map_err(|e| say("the browser's profile", e))?;
    std::fs::create_dir_all(o.profile.join("tmp")).map_err(|e| say("the browser's profile", e))?;
    for name in STALE {
        let _ = std::fs::remove_file(o.profile.join(name));
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| say("the browser's port", e))?.port();
    let dir = runtime_dir().map_err(|e| say("the browser's screen", e))?;
    let shared = Arc::new(Shared::new().map_err(|e| say("the browser's screen", e))?);
    listen(&dir.join("wayland"), Output { width: size.0, height: size.1, fps, gpu: node.is_some() }, shared.clone()).map_err(|e| say("the browser's screen", e))?;
    let process = Process::start(command(o, port, size, node.as_deref(), &dir), shared.clone(), dir).map_err(|e| {
        shared.closing.store(true, Relaxed);
        shared.wake.ring();
        format!("{}: {e}", o.exe)
    })?;
    let began = Instant::now();
    let socket = loop {
        if let Some(found) = devtools::browser_socket(port) {
            break found;
        }
        if process.ended() || began.elapsed() > STARTS_WITHIN {
            return Err("the browser didn't start; run with GRYT_BROWSER_LOG=1 to see why".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let page = devtools::page_socket(port)?;
    Ok(Screen { socket, page, size, fps, node, shared, process })
}
