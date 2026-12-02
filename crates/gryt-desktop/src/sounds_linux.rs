use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

static PREVIEW: Mutex<Option<Playing>> = Mutex::new(None);

fn player() -> Option<&'static str> {
    static PLAYER: OnceLock<Option<&'static str>> = OnceLock::new();
    *PLAYER.get_or_init(|| {
        let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        let found = ["pw-play", "paplay"].into_iter().find(|name| dirs.iter().any(|d| d.join(name).is_file()));
        if found.is_none() {
            eprintln!("sound    no pw-play or paplay on PATH, so no sounds");
        }
        found
    })
}

// paplay takes PulseAudio's cubic volume, so the linear gain goes in as its cube root.
fn volume_argument(player: &str, gain: f32) -> String {
    let gain = gain.clamp(0.0, 1.0);
    if player == "pw-play" { format!("--volume={gain}") } else { format!("--volume={}", (gain.cbrt() * 65536.0) as u32) }
}

struct Playing {
    child: Child,
    file: PathBuf,
}

impl Playing {
    fn start(bytes: &[u8], gain: f32) -> Option<Playing> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let player = player()?;
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let file = dir.join(format!("gryt-rs-sound-{}-{}.wav", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&file, bytes).map_err(|e| eprintln!("sound    {e}")).ok()?;
        let child = Command::new(player)
            .arg(volume_argument(player, gain))
            .arg(&file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| eprintln!("sound    {player}: {e}"));
        match child {
            Ok(child) => Some(Playing { child, file }),
            Err(_) => {
                let _ = std::fs::remove_file(&file);
                None
            }
        }
    }

    fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.file);
    }
}

pub fn play(bytes: &[u8], gain: f32) {
    let bytes = bytes.to_vec();
    std::thread::spawn(move || {
        if let Some(mut playing) = Playing::start(&bytes, gain) {
            let _ = playing.child.wait();
        }
    });
}

pub fn play_preview(bytes: &[u8], gain: f32) {
    let mut preview = PREVIEW.lock().expect("preview");
    preview.take();
    *preview = Playing::start(bytes, gain);
}

pub struct Loop(Arc<AtomicBool>);

impl Drop for Loop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn start_loop(bytes: &[u8], gain: f32) -> Option<Loop> {
    player()?;
    let (bytes, stop) = (bytes.to_vec(), Arc::new(AtomicBool::new(false)));
    let flag = stop.clone();
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            let Some(mut playing) = Playing::start(&bytes, gain) else { return };
            while !flag.load(Ordering::Relaxed) && !playing.finished() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    });
    Some(Loop(stop))
}

#[cfg(test)]
mod tests {
    use super::volume_argument;

    #[test]
    fn each_player_gets_the_volume_in_its_own_units() {
        assert_eq!(volume_argument("pw-play", 0.5), "--volume=0.5");
        assert_eq!(volume_argument("paplay", 0.125), "--volume=32768");
        assert_eq!(volume_argument("paplay", 3.0), "--volume=65536");
    }
}
