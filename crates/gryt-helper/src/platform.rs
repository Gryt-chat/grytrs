use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::duplex::{Claimed, Duplex, Out};
use crate::slots::{Held, Platform};

pub type Table = Box<dyn Fn() -> io::Result<HashMap<String, u32>> + Send>;

pub fn default_private_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/chat.gryt.helper/helper.sock");
    }
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir).join("gryt-helper/helper.sock"),
        None => home.join(".cache/gryt-helper/helper.sock"),
    }
}

pub fn ipc_dir() -> PathBuf {
    ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(|k| std::env::var_os(k).filter(|v| !v.is_empty())).map_or_else(|| "/tmp".into(), PathBuf::from)
}

struct UnixOut(UnixStream);

impl Write for UnixOut {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Out for UnixOut {
    fn close(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

impl Duplex for UnixStream {
    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<Option<usize>> {
        self.set_read_timeout(Some(wait))?;
        match self.read(buf) {
            Ok(n) => Ok(Some(n)),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        Write::write_all(self, bytes)
    }

    fn writer(&self) -> io::Result<Box<dyn Out>> {
        let out = self.try_clone()?;
        out.set_write_timeout(Some(Duration::from_secs(1)))?;
        Ok(Box::new(UnixOut(out)))
    }

    fn shutdown(&mut self) {
        let _ = UnixStream::shutdown(self, std::net::Shutdown::Both);
    }
}

struct Bound {
    path: PathBuf,
    ino: u64,
    dev: u64,
    listener: UnixListener,
    released: AtomicBool,
}

impl Claimed for Bound {
    fn accept(&self) -> io::Result<Option<Box<dyn Duplex>>> {
        loop {
            if self.released.load(Ordering::Relaxed) {
                return Ok(None);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    return Ok(Some(Box::new(stream)));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(e),
            }
        }
    }

    fn still_ours(&self) -> bool {
        std::fs::symlink_metadata(&self.path).is_ok_and(|m| m.ino() == self.ino && m.dev() == self.dev)
    }

    fn release(&self) {
        self.released.store(true, Ordering::Relaxed);
        if self.still_ours() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn listen_at(path: &Path, temp_tag: &str, mode: Option<u32>) -> io::Result<Bound> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!("{temp_tag}{}", std::process::id()));
    let temp = PathBuf::from(temp);
    let _ = std::fs::remove_file(&temp);
    let listener = UnixListener::bind(&temp)?;
    let linked = (|| {
        if let Some(mode) = mode {
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(mode))?;
        }
        std::fs::hard_link(&temp, path)
    })();
    let _ = std::fs::remove_file(&temp);
    linked?;
    listener.set_nonblocking(true)?;
    let meta = std::fs::symlink_metadata(path)?;
    Ok(Bound { path: path.into(), ino: meta.ino(), dev: meta.dev(), listener, released: AtomicBool::new(false) })
}

pub enum PrivateError {
    AlreadyRunning,
    Io(io::Error),
}

fn private_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::getuid() } {
        return Err(io::Error::other(format!("{} is not a folder of ours", dir.display())));
    }
    if meta.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn listen_private(path: &Path) -> Result<Arc<dyn Claimed>, PrivateError> {
    private_dir(path.parent().unwrap_or(Path::new("."))).map_err(PrivateError::Io)?;
    if std::fs::symlink_metadata(path).is_ok() {
        if UnixStream::connect(path).is_ok() {
            return Err(PrivateError::AlreadyRunning);
        }
        let _ = std::fs::remove_file(path);
    }
    match listen_at(path, ".", Some(0o600)) {
        Ok(bound) => Ok(Arc::new(bound)),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(PrivateError::AlreadyRunning),
        Err(e) => Err(PrivateError::Io(e)),
    }
}

#[cfg(target_os = "macos")]
pub fn process_path(pid: u32) -> Option<PathBuf> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned()))
}

#[cfg(not(target_os = "macos"))]
pub fn process_path(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

pub fn connect_private(path: &Path) -> Option<Box<dyn Duplex>> {
    let meta = std::fs::symlink_metadata(path.parent()?).ok()?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o077 != 0 {
        return None;
    }
    let stream = UnixStream::connect(path).ok()?;
    Some(Box::new(stream))
}

pub fn lsof_listeners() -> io::Result<HashMap<String, u32>> {
    let out = Command::new("lsof").args(["-U", "-F", "pn"]).output()?;
    if out.stdout.is_empty() && !out.status.success() {
        return Err(io::Error::other("lsof failed"));
    }
    Ok(parse_lsof(&String::from_utf8_lossy(&out.stdout)))
}

pub fn parse_lsof(out: &str) -> HashMap<String, u32> {
    let mut table = HashMap::new();
    let mut pid = 0;
    for line in out.lines() {
        match line.split_at_checked(1) {
            Some(("p", rest)) => pid = rest.parse().unwrap_or(0),
            Some(("n", rest)) if rest.starts_with('/') => {
                table.insert(rest.to_string(), pid);
            }
            _ => {}
        }
    }
    table
}

pub fn proc_listeners() -> io::Result<HashMap<String, u32>> {
    Ok(parse_proc_net_unix(&std::fs::read_to_string("/proc/net/unix")?))
}

pub fn parse_proc_net_unix(data: &str) -> HashMap<String, u32> {
    data.lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            (cols.len() >= 8 && cols[7].starts_with('/')).then(|| (cols[7..].join(" "), 0))
        })
        .collect()
}

pub fn platform_listeners() -> Table {
    if cfg!(target_os = "linux") { Box::new(proc_listeners) } else { Box::new(lsof_listeners) }
}

fn holder_of(table: &HashMap<String, u32>, path: &str) -> Option<u32> {
    let own = std::process::id();
    let tagged = format!("{path}.gryt-");
    table.iter().find(|(name, pid)| **pid != own && (name.as_str() == path || name.starts_with(&tagged))).map(|(_, pid)| *pid)
}

pub struct UnixSlots {
    dir: PathBuf,
    table: Table,
    holders: HashMap<usize, u32>,
}

impl UnixSlots {
    pub fn new(dir: PathBuf, table: Table) -> Self {
        Self { dir, table, holders: HashMap::new() }
    }

    fn path(&self, slot: usize) -> PathBuf {
        self.dir.join(format!("{}{slot}", gryt_core::discord_ipc::SLOT_NAME_PREFIX))
    }
}

impl Platform for UnixSlots {
    fn worth_retrying(&mut self, slot: usize) -> bool {
        if std::fs::symlink_metadata(self.path(slot)).is_err() {
            self.holders.remove(&slot);
            return true;
        }
        match self.holders.get(&slot) {
            None | Some(0) => true,
            Some(&pid) => {
                let gone = unsafe { libc::kill(pid as i32, 0) } != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
                if gone {
                    self.holders.remove(&slot);
                }
                gone
            }
        }
    }

    fn claim(&mut self, slot: usize) -> Result<Arc<dyn Claimed>, Held> {
        let path = self.path(slot);
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            let Ok(table) = (self.table)() else {
                self.holders.insert(slot, 0);
                return Err(Held);
            };
            if let Some(pid) = holder_of(&table, &path.to_string_lossy()) {
                self.holders.insert(slot, pid);
                return Err(Held);
            }
            if !meta.file_type().is_socket() || meta.uid() != unsafe { libc::getuid() } {
                self.holders.insert(slot, 0);
                return Err(Held);
            }
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != io::ErrorKind::NotFound {
                    return Err(Held);
                }
            }
        }
        self.holders.remove(&slot);
        match listen_at(&path, ".gryt-", None) {
            Ok(bound) => Ok(Arc::new(bound)),
            Err(_) => Err(Held),
        }
    }
}

pub fn discord_platform(dir: Option<PathBuf>) -> Box<dyn Platform> {
    Box::new(UnixSlots::new(dir.unwrap_or_else(ipc_dir), platform_listeners()))
}
