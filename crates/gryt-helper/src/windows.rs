use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::discord_ipc::{Holder, describe_holder};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::{GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Pipes::{GetNamedPipeServerProcessId, ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, PeekNamedPipe};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

use crate::duplex::{Claimed, Duplex, Out};
use crate::slots::{Held, Platform};

const ERROR_PIPE_CONNECTED: u32 = 535;
const ERROR_NO_DATA: u32 = 232;
const SLOT_BUFFER: u32 = 64 * 1024;
const PIPE_PREFIX: &str = r"\\.\pipe\";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Handle(HANDLE);

unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct Security {
    descriptor: *mut c_void,
    attrs: SECURITY_ATTRIBUTES,
}

unsafe impl Send for Security {}
unsafe impl Sync for Security {}

impl Drop for Security {
    fn drop(&mut self) {
        unsafe { LocalFree(self.descriptor) };
    }
}

fn token_sid(token: HANDLE) -> io::Result<String> {
    unsafe {
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) == 0 {
            return Err(io::Error::last_os_error());
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text: *mut u16 = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        Ok(sid)
    }
}

fn user_sid() -> io::Result<String> {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        token_sid(Handle(token).0)
    }
}

fn pipe_served_by_us(pipe: &File) -> io::Result<bool> {
    unsafe {
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(pipe.as_raw_handle() as HANDLE, &mut pid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        let process = Handle(process);
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(process.0, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(token_sid(Handle(token).0)? == user_sid()?)
    }
}

fn own_account_only() -> io::Result<Security> {
    let sddl = wide(&format!("D:P(A;;GA;;;{})(A;;GA;;;SY)", user_sid()?));
    unsafe {
        let mut descriptor: *mut c_void = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let attrs = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
        Ok(Security { descriptor, attrs })
    }
}

fn create_instance(name: &[u16], first: bool, security: Option<&Security>, buffer: u32) -> io::Result<Handle> {
    let open = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
    let attrs = security.map_or(null(), |s| &s.attrs as *const SECURITY_ATTRIBUTES);
    let handle = unsafe { CreateNamedPipeW(name.as_ptr(), open, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, buffer, buffer, 0, attrs) };
    if handle == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Handle(handle)) }
}

struct PipeOut(File);

impl Write for PipeOut {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Out for PipeOut {
    fn close(&mut self) {
        unsafe { DisconnectNamedPipe(self.0.as_raw_handle() as HANDLE) };
    }
}

struct PipeStream(File);

impl Duplex for PipeStream {
    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<Option<usize>> {
        let until = Instant::now() + wait;
        loop {
            let mut available = 0u32;
            let peeked = unsafe { PeekNamedPipe(self.0.as_raw_handle() as HANDLE, null_mut(), 0, null_mut(), &mut available, null_mut()) };
            if peeked == 0 {
                return Ok(Some(0));
            }
            if available > 0 {
                return self.0.read(buf).map(Some);
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn writer(&self) -> io::Result<Box<dyn Out>> {
        Ok(Box::new(PipeOut(self.0.try_clone()?)))
    }

    // DisconnectNamedPipe throws away what the peer hasn't read yet, like a Close frame; dropping the handle doesn't.
    fn shutdown(&mut self) {}
}

struct Pipe {
    name: Vec<u16>,
    security: Option<Security>,
    buffer: u32,
    pending: Mutex<Option<Handle>>,
    closed: AtomicBool,
}

impl Pipe {
    fn listen(name: &str, security: Option<Security>, buffer: u32) -> io::Result<Pipe> {
        let name = wide(name);
        let first = create_instance(&name, true, security.as_ref(), buffer)?;
        Ok(Pipe { name, security, buffer, pending: Mutex::new(Some(first)), closed: AtomicBool::new(false) })
    }
}

impl Claimed for Pipe {
    fn accept(&self) -> io::Result<Option<Box<dyn Duplex>>> {
        loop {
            let Some(handle) = self.pending.lock().expect("pipe").take() else { return Ok(None) };
            let error = if unsafe { ConnectNamedPipe(handle.0, null_mut()) } != 0 { 0 } else { unsafe { GetLastError() } };
            if self.closed.load(Ordering::Relaxed) {
                return Ok(None);
            }
            *self.pending.lock().expect("pipe") = Some(create_instance(&self.name, false, self.security.as_ref(), self.buffer)?);
            match error {
                0 | ERROR_PIPE_CONNECTED => {}
                ERROR_NO_DATA => continue,
                _ => return Err(io::Error::from_raw_os_error(error as i32)),
            }
            let file = unsafe { File::from_raw_handle(handle.0 as RawHandle) };
            std::mem::forget(handle);
            return Ok(Some(Box::new(PipeStream(file))));
        }
    }

    fn still_ours(&self) -> bool {
        true
    }

    fn release(&self) {
        self.closed.store(true, Ordering::Relaxed);
        let wake = unsafe { CreateFileW(self.name.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, 0, null_mut()) };
        if wake != INVALID_HANDLE_VALUE {
            drop(Handle(wake));
        }
        self.pending.lock().expect("pipe").take();
    }
}

pub fn default_private_path() -> PathBuf {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let account = format!("{}\\{}", var("USERDOMAIN"), var("USERNAME")).to_lowercase();
    let sum = Sha256::digest(account.as_bytes());
    let hash: String = sum[..8].iter().map(|b| format!("{b:02x}")).collect();
    PathBuf::from(format!("{PIPE_PREFIX}gryt-helper-{hash}"))
}

pub enum PrivateError {
    AlreadyRunning,
    Io(io::Error),
}

pub fn listen_private(path: &Path) -> Result<Arc<dyn Claimed>, PrivateError> {
    let security = own_account_only().map_err(PrivateError::Io)?;
    match Pipe::listen(&path.to_string_lossy(), Some(security), 4096) {
        Ok(pipe) => Ok(Arc::new(pipe)),
        Err(_) => Err(PrivateError::AlreadyRunning),
    }
}

pub fn process_path(pid: u32) -> Option<PathBuf> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let process = Handle(process);
    let mut buf = vec![0u16; 32_768];
    let mut len = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

pub fn connect_private(path: &Path) -> Option<Box<dyn Duplex>> {
    let file = OpenOptions::new().read(true).write(true).open(path).ok()?;
    if !pipe_served_by_us(&file).unwrap_or(false) {
        return None;
    }
    Some(Box::new(PipeStream(file)))
}

pub struct PipeSlots {
    prefix: String,
}

impl Platform for PipeSlots {
    fn claim(&mut self, slot: usize) -> Result<Arc<dyn Claimed>, Held> {
        let name = format!("{}{}{slot}", self.prefix, gryt_core::discord_ipc::SLOT_NAME_PREFIX);
        Pipe::listen(&name, None, SLOT_BUFFER).map(|p| Arc::new(p) as Arc<dyn Claimed>).map_err(|_| Held)
    }

    fn worth_retrying(&mut self, _: usize) -> bool {
        true
    }
}

pub fn discord_platform(prefix: Option<PathBuf>) -> Box<dyn Platform> {
    let prefix = prefix.map_or_else(|| PIPE_PREFIX.to_string(), |p| p.to_string_lossy().into_owned());
    Box::new(PipeSlots { prefix })
}

pub fn claim_slot_zero(prefix: Option<PathBuf>) -> Option<Arc<dyn Claimed>> {
    let prefix = prefix.map_or_else(|| PIPE_PREFIX.to_string(), |p| p.to_string_lossy().into_owned());
    PipeSlots { prefix }.claim(0).ok()
}

pub fn slot_zero_name(prefix: Option<PathBuf>) -> String {
    let prefix = prefix.map_or_else(|| PIPE_PREFIX.to_string(), |p| p.to_string_lossy().into_owned());
    format!("{prefix}{}0", gryt_core::discord_ipc::SLOT_NAME_PREFIX)
}

pub fn discord_holder() -> Option<Holder> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let snapshot = Handle(snapshot);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.0, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let holder = describe_holder(Some(entry.th32ProcessID), &String::from_utf16_lossy(&entry.szExeFile[..len]));
            if holder.is_discord {
                return Some(holder);
            }
            more = Process32NextW(snapshot.0, &mut entry) != 0;
        }
        None
    }
}
