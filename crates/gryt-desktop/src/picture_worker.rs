use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::Mutex;
use std::time::Duration;

pub const FLAG: &str = "--decode-picture";
const MAX_INPUT: usize = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 1 << 26;
const TIMEOUT: Duration = Duration::from_secs(10);

pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

// The child: length-prefixed files in on stdin, one answer each on stdout, until stdin closes.
pub fn serve() -> ! {
    let (mut input, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
    loop {
        let mut len = [0u8; 4];
        if input.read_exact(&mut len).is_err() {
            std::process::exit(0);
        }
        let len = u32::from_le_bytes(len) as usize;
        let mut bytes = vec![0; len.min(MAX_INPUT)];
        if len > MAX_INPUT || input.read_exact(&mut bytes).is_err() || answer(&mut out, decode_here(&bytes).as_ref()).is_err() {
            std::process::exit(1);
        }
    }
}

fn decode_here(bytes: &[u8]) -> Option<Rgba> {
    if crate::images::too_big("", bytes) {
        return None;
    }
    // guess_format only knows the avif brand, so an avis file would fail without this.
    let p = if crate::images::is_avif("", bytes) { image::load_from_memory_with_format(bytes, image::ImageFormat::Avif) } else { image::load_from_memory(bytes) };
    let p = p.ok()?.into_rgba8();
    Some(Rgba { width: p.width(), height: p.height(), pixels: p.into_raw() })
}

fn answer(out: &mut impl Write, r: Option<&Rgba>) -> std::io::Result<()> {
    match r {
        None => out.write_all(&[0])?,
        Some(r) => {
            out.write_all(&[1])?;
            out.write_all(&r.width.to_le_bytes())?;
            out.write_all(&r.height.to_le_bytes())?;
            out.write_all(&r.pixels)?;
        }
    }
    out.flush()
}

fn read_answer(input: &mut impl Read) -> std::io::Result<Option<Rgba>> {
    let mut head = [0u8; 9];
    input.read_exact(&mut head[..1])?;
    if head[0] == 0 {
        return Ok(None);
    }
    input.read_exact(&mut head[1..])?;
    let (width, height) = (u32::from_le_bytes(head[1..5].try_into().unwrap()), u32::from_le_bytes(head[5..9].try_into().unwrap()));
    if width as u64 * height as u64 > MAX_PIXELS {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut pixels = vec![0; width as usize * height as usize * 4];
    input.read_exact(&mut pixels)?;
    Ok(Some(Rgba { width, height, pixels }))
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    answers: Receiver<std::io::Result<Option<Rgba>>>,
}

impl Worker {
    fn spawn(mut cmd: Command) -> std::io::Result<Self> {
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let (stdin, mut stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let (tx, answers) = std::sync::mpsc::channel();
        std::thread::spawn(move || loop {
            let got = read_answer(&mut stdout);
            let end = got.is_err();
            if tx.send(got).is_err() || end {
                break;
            }
        });
        Ok(Worker { child, stdin, answers })
    }

    // Err when the child died, closed its pipe or ran past the timeout; the caller drops it, which kills it.
    fn decode(&mut self, bytes: &[u8], timeout: Duration) -> Result<Option<Rgba>, ()> {
        let sent = self.stdin.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|_| self.stdin.write_all(bytes)).and_then(|_| self.stdin.flush());
        sent.map_err(|_| ())?;
        self.answers.recv_timeout(timeout).map_err(|_| ())?.map_err(|_| ())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn own_command() -> Option<Command> {
    let mut cmd = Command::new(std::env::current_exe().ok()?);
    cmd.arg(FLAG);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    Some(cmd)
}

static IDLE: Mutex<Vec<Worker>> = Mutex::new(Vec::new());

// Decodes a picture from outside the app in a child process; None if it doesn't decode, crashes the child or hangs.
pub fn decode(bytes: &[u8]) -> Option<Rgba> {
    if cfg!(test) {
        return decode_here(bytes);
    }
    if bytes.len() > MAX_INPUT {
        return None;
    }
    let idle = IDLE.lock().expect("picture workers").pop();
    let mut worker = match idle {
        Some(w) => w,
        None => Worker::spawn(own_command()?).map_err(|e| eprintln!("image    decoder: {e}")).ok()?,
    };
    match worker.decode(bytes, TIMEOUT) {
        Ok(got) => {
            IDLE.lock().expect("picture workers").push(worker);
            got
        }
        Err(()) => {
            eprintln!("image    decoder crashed or timed out");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::new(w, h).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn a_bad_file_is_refused_and_a_good_one_round_trips() {
        let mut bad = png(4, 4);
        bad.truncate(40);
        bad.extend_from_slice(&[0xff; 64]);
        assert!(decode_here(&bad).is_none());
        assert!(decode_here(b"\x89PNG\r\n\x1a\nnot really").is_none());
        assert!(decode_here(include_bytes!("../../gryt-image-worker/src/testdata/avis.avif")).is_some());

        let mut wire = Vec::new();
        answer(&mut wire, decode_here(&png(3, 2)).as_ref()).unwrap();
        answer(&mut wire, None).unwrap();
        let mut wire = std::io::Cursor::new(wire);
        let got = read_answer(&mut wire).unwrap().unwrap();
        assert_eq!((got.width, got.height, got.pixels.len()), (3, 2, 24));
        assert!(read_answer(&mut wire).unwrap().is_none());
        assert!(read_answer(&mut wire).is_err(), "a closed pipe is an error, not an empty picture");
    }

    #[test]
    fn an_answer_claiming_too_many_pixels_is_not_allocated() {
        let mut wire = vec![1];
        wire.extend_from_slice(&u32::MAX.to_le_bytes());
        wire.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_answer(&mut std::io::Cursor::new(wire)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_crashes_or_hangs_fails_the_picture() {
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        };
        let mut crashing = Worker::spawn(sh("head -c 1 >/dev/null; kill -9 $$")).unwrap();
        assert!(crashing.decode(&png(2, 2), TIMEOUT).is_err());

        let started = std::time::Instant::now();
        let mut hanging = Worker::spawn(sh("exec sleep 30")).unwrap();
        assert!(hanging.decode(&png(2, 2), Duration::from_millis(200)).is_err());
        let pid = hanging.child.id();
        drop(hanging);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!Command::new("kill").args(["-0", &pid.to_string()]).status().unwrap().success(), "the hung child was killed");
    }
}
