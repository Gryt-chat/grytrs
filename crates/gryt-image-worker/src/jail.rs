use std::io::{Read, Write};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use serde_json::{Value, json};

use crate::reencode::{Reencoded, Use, reencode};

pub const JAIL_MEMORY_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const JAIL_TIMEOUT_MS: u64 = 60_000;
const MAX_ANSWER_BYTES: usize = 64 * 1024 * 1024;
const MAX_POSTER_BYTES: usize = 4 * 1024 * 1024;
pub const JAIL_FAILED: i32 = 125;
const EMOJI_VIDEO: &str = "emoji-video";

pub fn pack(out: &Reencoded) -> Vec<u8> {
    let thumb = out.thumb.as_deref().unwrap_or_default();
    let header = json!({
        "bodyBytes": out.body.len(), "thumbBytes": thumb.len(), "mime": out.mime, "ext": out.ext,
        "width": out.width, "height": out.height, "animated": out.animated, "thumbPx": out.thumb_px, "dominantColor": out.colour,
        "palette": out.palette.as_deref().map(crate::colour::to_json),
    })
    .to_string();
    let mut b = (header.len() as u32).to_be_bytes().to_vec();
    b.extend_from_slice(header.as_bytes());
    b.extend_from_slice(&out.body);
    b.extend_from_slice(thumb);
    b
}

fn is_hex_colour(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn unpack(b: &[u8]) -> Result<Reencoded, String> {
    let bad = || "Bad result from the image jail".to_string();
    let len = b.get(..4).ok_or("Incomplete result from the image jail")?;
    let len = u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize;
    if len == 0 || len > 2048 || b.len() < 4 + len {
        return Err("Bad header from the image jail".into());
    }
    let h: Value = serde_json::from_slice(&b[4..4 + len]).map_err(|_| bad())?;
    let pos = |k: &str, max: u64| h[k].as_u64().filter(|n| *n > 0 && *n <= max);
    let body_bytes = pos("bodyBytes", u64::MAX >> 11).ok_or_else(bad)? as usize;
    let thumb_bytes = h["thumbBytes"].as_u64().ok_or_else(bad)? as usize;
    let (width, height) = (pos("width", 8192).ok_or_else(bad)? as u32, pos("height", 8192).ok_or_else(bad)? as u32);
    let (mime, ext) = match (h["mime"].as_str(), h["ext"].as_str()) {
        (Some(m @ ("image/avif" | "image/webp")), Some(e @ ("avif" | "webp"))) => (if m == "image/avif" { "image/avif" } else { "image/webp" }, if e == "avif" { "avif" } else { "webp" }),
        _ => return Err(bad()),
    };
    let animated = h["animated"].as_bool().ok_or_else(bad)?;
    let thumb_px = match &h["thumbPx"] {
        Value::Null => None,
        v => Some(v.as_u64().filter(|n| *n > 0 && *n <= u64::from(u32::MAX)).ok_or_else(bad)? as u32),
    };
    let colour = match &h["dominantColor"] {
        Value::Null => None,
        Value::String(s) if is_hex_colour(s) => Some(s.clone()),
        _ => return Err(bad()),
    };
    let palette = match &h["palette"] {
        Value::Null => None,
        v => Some(crate::colour::from_json(v).ok_or_else(bad)?),
    };
    let start = 4 + len;
    if Some(b.len()) != start.checked_add(body_bytes).and_then(|n| n.checked_add(thumb_bytes)) {
        return Err(bad());
    }
    let end = start + body_bytes;
    Ok(Reencoded { body: b[start..end].to_vec(), thumb: (thumb_bytes > 0).then(|| b[end..].to_vec()), mime, ext, width, height, animated, thumb_px, colour, palette })
}

fn read_input(into: &mut Vec<u8>) -> Result<(), String> {
    #[cfg(unix)]
    let input = {
        // SAFETY: only reads the descriptor table.
        if unsafe { libc::fcntl(3, libc::F_GETFD) } == -1 {
            return Err("no input on fd 3".into());
        }
        // SAFETY: the jail hands the upload over as fd 3, and nothing else in this process owns it.
        unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(3) }
    };
    #[cfg(not(unix))]
    let input = std::io::stdin();
    input.take(crate::reencode::MAX_QUARANTINE_BYTES as u64 + 1).read_to_end(into).map(drop).map_err(|e| e.to_string())
}

pub fn entry(args: &[String]) -> i32 {
    let use_arg = args.first().map(String::as_str);
    if args.get(1).map(String::as_str) == Some(crate::sandbox::FLAG)
        && let Err(e) = crate::sandbox::enter()
    {
        eprintln!("{e}");
        return JAIL_FAILED;
    }
    let run = || -> Result<Vec<u8>, String> {
        let video = matches!(use_arg, Some("poster" | EMOJI_VIDEO));
        let u = if video { None } else { Some(use_arg.and_then(Use::parse).ok_or("unknown use")?) };
        let mut bytes = Vec::new();
        read_input(&mut bytes)?;
        match u {
            Some(u) => Ok(pack(&reencode(&bytes, u)?)),
            None if use_arg == Some(EMOJI_VIDEO) => Ok(pack(&crate::video::emoji_from_video(&bytes)?)),
            None => crate::video::poster_from_frame(&bytes),
        }
    };
    match run() {
        Ok(b) if std::io::stdout().write_all(&b).and_then(|_| std::io::stdout().flush()).is_ok() => 0,
        _ => {
            eprintln!("re-encode failed");
            1
        }
    }
}

#[cfg(not(unix))]
pub fn find_executable(_name: &str) -> Option<PathBuf> {
    None
}

#[cfg(unix)]
pub fn find_executable(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| !d.as_os_str().is_empty()).map(|d| d.join(name)).find(|p| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

pub struct RunResult {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub timed_out: bool,
    pub too_big: bool,
}

#[cfg(windows)]
pub use crate::app_container::run;

#[cfg(unix)]
pub fn run(cmd: &Path, argv: &[String], input: &Path, timeout: Duration, max_bytes: usize) -> std::io::Result<RunResult> {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let file = std::fs::File::open(input)?;
    let fd = file.as_raw_fd();
    let mut c = Command::new(cmd);
    c.args(argv).env_clear().current_dir(std::env::temp_dir()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: dup2 and fcntl are async-signal-safe and nothing else runs between fork and exec; if the file is already fd 3, close-on-exec stays set.
    unsafe {
        c.pre_exec(move || {
            let ok = if fd == 3 { libc::fcntl(3, libc::F_SETFD, 0) == 0 } else { libc::dup2(fd, 3) == 3 };
            if ok { Ok(()) } else { Err(std::io::Error::last_os_error()) }
        });
    }
    let mut child = c.spawn()?;
    drop(file);
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = over.clone();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.as_mut().map(|o| o.take(max_bytes as u64 + 1).read_to_end(&mut buf));
        flag.store(buf.len() > max_bytes, std::sync::atomic::Ordering::Relaxed);
        buf
    });
    let errs = std::thread::spawn(move || {
        // Drained to the end so ffmpeg never blocks on a full pipe; only the last 4 KB is kept.
        let (mut tail, mut chunk) = (Vec::new(), [0u8; 8192]);
        while let Some(n) = err.as_mut().and_then(|e| e.read(&mut chunk).ok()).filter(|n| *n > 0) {
            tail.extend_from_slice(&chunk[..n]);
            tail.drain(..tail.len().saturating_sub(4096));
        }
        tail
    });
    let until = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        timed_out = Instant::now() >= until;
        if timed_out || over.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = reader.join().unwrap_or_default();
    let too_big = stdout.len() > max_bytes;
    let stderr = errs.join().unwrap_or_default();
    let stderr: String = stderr.iter().map(|&b| char::from(b)).collect();
    Ok(RunResult { code: status.code(), stdout, stderr, timed_out, too_big })
}

pub fn unjailed_reason(flag: Option<&str>, node_env: Option<&str>) -> Option<String> {
    if flag == Some("1") {
        return Some("GRYT_ALLOW_UNJAILED_IMAGES=1".into());
    }
    let env = node_env.map(str::trim).filter(|e| ["development", "test"].iter().any(|d| e.eq_ignore_ascii_case(d)))?;
    Some(format!("NODE_ENV={env}"))
}

pub fn unjailed_from_env() -> Option<String> {
    unjailed_reason(std::env::var("GRYT_ALLOW_UNJAILED_IMAGES").ok().as_deref(), std::env::var("NODE_ENV").ok().as_deref())
}

// IMAGEJAIL_SOCKET=self: no jail server, each picture gets a process of this program that shuts itself in first.
pub const OWN_PROCESS: &str = "self";

// The program that starts the decoder, and what goes in front of `reencode <use>`.
pub fn starter(socket: &str) -> Option<(PathBuf, Vec<String>)> {
    if socket == OWN_PROCESS {
        return Some((std::env::current_exe().ok()?, Vec::new()));
    }
    let client = find_executable("ffjail").filter(|_| Path::new(socket).exists())?;
    Some((client, ["run", socket, &JAIL_MEMORY_BYTES.to_string(), &JAIL_TIMEOUT_MS.to_string(), "--"].map(String::from).to_vec()))
}

pub fn reencode_in_jail(bytes: &[u8], u: Use, socket: Option<&str>, allow_unjailed: bool) -> Result<Reencoded, String> {
    pictures_in_jail(bytes, u.name(), socket, allow_unjailed, |b| reencode(b, u))
}

pub fn emoji_video_in_jail(frames: &[u8], socket: Option<&str>, allow_unjailed: bool) -> Result<Reencoded, String> {
    pictures_in_jail(frames, EMOJI_VIDEO, socket, allow_unjailed, crate::video::emoji_from_video)
}

fn pictures_in_jail(bytes: &[u8], what: &str, socket: Option<&str>, allow_unjailed: bool, here: impl FnOnce(&[u8]) -> Result<Reencoded, String> + std::panic::UnwindSafe) -> Result<Reencoded, String> {
    let Some(socket) = socket.filter(|s| !s.is_empty()) else {
        if !allow_unjailed {
            return Err("No image jail, so the upload stays in quarantine".into());
        }
        return std::panic::catch_unwind(|| here(bytes)).unwrap_or_else(|_| Err("The upload could not be decoded".into()));
    };
    let starter = starter(socket).ok_or("The image jail isn't running, so the upload stays in quarantine")?;
    unpack(&in_jail(starter, bytes, what, MAX_ANSWER_BYTES)?)
}

// ffmpeg's frame is as untrusted as the video it came from, so the poster is made in the image jail too.
pub fn poster_in_jail(frame: &[u8], socket: Option<&str>, allow_unjailed: bool) -> Result<Vec<u8>, crate::video::Fail> {
    let fail = |refused, reason: String| crate::video::Fail { refused, reason };
    let Some(socket) = socket.filter(|s| !s.is_empty()) else {
        if !allow_unjailed {
            return Err(fail(false, "no image jail to make the poster in".into()));
        }
        return std::panic::catch_unwind(|| crate::video::poster_from_frame(frame)).unwrap_or_else(|_| Err("The frame could not be decoded".into())).map_err(|e| fail(true, e));
    };
    let starter = starter(socket).ok_or_else(|| fail(false, "the image jail isn't running".into()))?;
    let jpeg = in_jail(starter, frame, "poster", MAX_POSTER_BYTES).map_err(|e| fail(true, e))?;
    if !jpeg.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(fail(true, "Bad poster from the image jail".into()));
    }
    Ok(jpeg)
}

fn in_jail((client, mut argv): (PathBuf, Vec<String>), bytes: &[u8], what: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let dir = TempDir::new("gryt-reencode-").map_err(|e| e.to_string())?;
    let input = dir.0.join("input");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&input).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())?;
    }
    let own = argv.is_empty();
    argv.extend(["reencode".into(), what.into()]);
    if own {
        argv.push(crate::sandbox::FLAG.into());
    }
    let r = run(&client, &argv, &input, Duration::from_millis(JAIL_TIMEOUT_MS + 5_000), max_bytes).map_err(|e| e.to_string())?;
    if r.timed_out {
        return Err("The image jail ran out of time".into());
    }
    if r.too_big {
        return Err("The image jail's answer was over the size cap".into());
    }
    if r.code == Some(JAIL_FAILED) {
        return Err(format!("The image jail could not start the decoder: {}", r.stderr.trim().chars().take(200).collect::<String>()));
    }
    if r.code != Some(0) {
        return Err("The upload could not be decoded".into());
    }
    Ok(r.stdout)
}

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(prefix: &str) -> std::io::Result<TempDir> {
        for _ in 0..16 {
            let mut name = [0u8; 6];
            getrandom::fill(&mut name).map_err(|e| std::io::Error::other(e.to_string()))?;
            let p = std::env::temp_dir().join(format!("{prefix}{}", name.iter().map(|b| format!("{b:02x}")).collect::<String>()));
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut dir = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
            match dir.create(&p) {
                Ok(()) => return Ok(TempDir(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("no free temporary folder name"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn run_kills_on_timeout_and_on_too_much_output() {
        let t = Instant::now();
        let r = run(Path::new("/bin/sleep"), &["30".into()], Path::new("/dev/null"), Duration::from_millis(300), 1000).unwrap();
        assert!(r.timed_out && t.elapsed() < Duration::from_secs(5));
        let r = run(Path::new("/usr/bin/yes"), &[], Path::new("/dev/null"), Duration::from_secs(10), 1000).unwrap();
        assert!(r.too_big && !r.timed_out);
    }

    #[test]
    fn unjailed_in_dev_or_with_the_flag() {
        for (flag, env, want) in [
            (None, None, None),
            (None, Some("production"), None),
            (None, Some(""), None),
            (None, Some("  "), None),
            (None, Some("staging"), None),
            (None, Some("dev"), None),
            (Some("0"), Some("production"), None),
            (Some("true"), None, None),
            (None, Some("development"), Some("NODE_ENV=development")),
            (None, Some(" Development\n"), Some("NODE_ENV=Development")),
            (None, Some("TEST"), Some("NODE_ENV=TEST")),
            (Some("1"), None, Some("GRYT_ALLOW_UNJAILED_IMAGES=1")),
            (Some("1"), Some("production"), Some("GRYT_ALLOW_UNJAILED_IMAGES=1")),
        ] {
            assert_eq!(unjailed_reason(flag, env).as_deref(), want, "{flag:?} {env:?}");
        }
    }

    #[test]
    fn temp_dir_is_fresh_and_removed() {
        let (a, b) = (TempDir::new("gryt-test-").unwrap(), TempDir::new("gryt-test-").unwrap());
        assert!(a.0.is_dir() && a.0 != b.0);
        let p = a.0.clone();
        drop(a);
        assert!(!p.exists());
    }

    #[test]
    fn each_jail_runs_as_its_own_user() {
        let uid = |jail: &str| {
            let line = include_str!("../docker/entrypoint.sh").lines().find(|l| l.contains(jail)).unwrap();
            let words: Vec<&str> = line.split_whitespace().collect();
            words[words.iter().position(|w| *w == jail).unwrap() + 2].to_string()
        };
        let (ffmpeg, image) = (uid("/opt/gryt-ff/jail"), uid("/opt/gryt-image/jail"));
        assert_ne!(ffmpeg, image);
        assert!(ffmpeg != "1001" && image != "1001", "the worker runs as 1001");
    }

    #[test]
    fn round_trip_and_tamper() {
        let out = Reencoded { body: vec![1, 2, 3], mime: "image/avif", ext: "avif", width: 4, height: 5, animated: false, thumb: Some(vec![9]), thumb_px: Some(320), colour: Some("#a0b0c0".into()), palette: None };
        let packed = pack(&out);
        let back = unpack(&packed).unwrap();
        assert_eq!((back.body, back.thumb, back.width, back.colour), (vec![1, 2, 3], Some(vec![9]), 4, Some("#a0b0c0".into())));
        assert!(back.palette.is_none());
        let point = crate::colour::Point { x: 0.25, y: 1.0, colour: "#102030".into() };
        let with = Reencoded { palette: Some(vec![point.clone()]), ..unpack(&packed).unwrap() };
        assert_eq!(unpack(&pack(&with)).unwrap().palette, Some(vec![point]));
        assert!(unpack(&packed[..packed.len() - 1]).is_err());
        assert!(unpack(&[0, 0, 0xff, 0xff]).is_err());
        let forged = String::from_utf8_lossy(&packed).replace("image/avif", "text/html ");
        assert!(unpack(forged.as_bytes()).is_err());
    }
}
