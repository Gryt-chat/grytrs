use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::channel::{self, Link};

pub const RUN_KEY_ENV: &str = "GRYT_RS_RUN_KEY";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "GrytHelper";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

pub fn helper_binary() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.with_file_name("gryt-helper.exe");
    path.is_file().then_some(path)
}

fn run_key() -> String {
    std::env::var(RUN_KEY_ENV).ok().filter(|k| !k.is_empty()).unwrap_or_else(|| RUN_KEY.into())
}

fn reg(args: &[&str]) -> io::Result<bool> {
    Command::new("reg.exe").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status().map(|s| s.success())
}

pub fn is_registered() -> bool {
    reg(&["query", &run_key(), "/v", RUN_VALUE]).unwrap_or(false)
}

pub fn register(binary: &Path) -> io::Result<()> {
    let data = format!("\"{}\"", binary.display());
    if reg(&["add", &run_key(), "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &data, "/f"])? { Ok(()) } else { Err(io::Error::other("reg.exe add failed")) }
}

pub fn unregister() -> io::Result<()> {
    if is_registered() && !reg(&["delete", &run_key(), "/v", RUN_VALUE, "/f"])? {
        return Err(io::Error::other("reg.exe delete failed"));
    }
    Ok(())
}

pub fn needs_approval() -> bool {
    false
}

pub fn running() -> bool {
    Link::connect(&channel::private_path(), Duration::from_secs(1)).is_some()
}

pub fn start_now(binary: &Path) {
    if running() {
        return;
    }
    let _ = Command::new(binary).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS).spawn();
}
