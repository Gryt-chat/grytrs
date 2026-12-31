use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use gryt_core::identity::{Identity, SELF_ISSUER};
use serde_json::{Value, json};

use crate::Config;

const KEY: &str = "key";
const STOPS_WITHIN: Duration = Duration::from_secs(12);
const SLOWEST: Duration = Duration::from_secs(60);
const KEPT_ENV: &[&str] = &["PATH", "LANG", "LC_ALL", "TZ", "TMPDIR", "LD_LIBRARY_PATH", "LIBVA_DRIVER_NAME", "LIBVA_DRIVERS_PATH", "FONTCONFIG_FILE", "GRYT_BROWSER_LOG", "GRYT_BROWSER_CONSOLE"];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub program: String,
    pub exe: String,
    pub size: (u32, u32),
    pub fps: u32,
    pub kbps: u32,
    pub gpu: String,
    pub allow: Vec<String>,
    // How many can be open at the same time.
    pub count: u32,
}

impl Settings {
    pub(crate) fn from<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Option<Settings> {
        if !get("GRYT_BROWSER").is_some_and(|v| ["on", "true", "1"].contains(&v.trim().to_ascii_lowercase().as_str())) {
            return None;
        }
        let number = |k: &str, or: u32, most: u32| get(k).and_then(|v| v.trim().parse().ok()).filter(|n| (1..=most).contains(n)).unwrap_or(or);
        let size = get("GRYT_BROWSER_SIZE").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)));
        Some(Settings {
            program: get("GRYT_BROWSER_PROGRAM").unwrap_or("gryt-browser").into(),
            exe: get("GRYT_BROWSER_CHROMIUM").unwrap_or("chromium").into(),
            size: size.filter(|(w, h)| (320..=3840).contains(w) && (240..=2160).contains(h)).unwrap_or((1920, 1080)),
            fps: number("GRYT_BROWSER_FPS", 120, 240),
            kbps: number("GRYT_BROWSER_KBPS", 40_000, 200_000),
            gpu: get("GRYT_BROWSER_GPU").unwrap_or("auto").into(),
            count: number("GRYT_BROWSER_COUNT", 3, 8),
            allow: get("GRYT_BROWSER_ALLOW").unwrap_or("").split(',').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect(),
        })
    }
}

fn identity(dir: &Path, n: u32) -> Result<Identity, String> {
    let path = dir.join(if n == 1 { KEY.into() } else { format!("{KEY}-{n}") });
    let made = match std::fs::read_to_string(&path) {
        Ok(s) => {
            let bytes = URL_SAFE_NO_PAD.decode(s.trim()).map_err(|_| format!("{} is damaged", path.display()))?;
            return Identity::from_secret(&bytes, SELF_ISSUER).map_err(|_| format!("{} is damaged", path.display()));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Identity::generate(),
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    };
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir).map_err(|e| e.to_string())?;
    crate::auth::server_key::write_private(&path, &URL_SAFE_NO_PAD.encode(made.secret_bytes()))?;
    Ok(made)
}

#[derive(Default)]
struct Life {
    stopping: Mutex<bool>,
    changed: Condvar,
}

// The browser runs in a process of its own, one per sitting. This starts the next when one ends.
pub struct Browser {
    line: String,
    program: String,
    life: Arc<Life>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Browser {
    // Fills in cfg.browser_ids, so the server knows its own browsers when they sign in.
    pub fn prepare(cfg: &mut Config, port: u16) -> Result<Vec<Browser>, String> {
        let Some(s) = &cfg.browser else { return Ok(vec![]) };
        if !installed(&s.program) {
            return Err("there's no browser in this image. Use ghcr.io/gryt-chat/server-browser-rs instead of server-rs, or turn GRYT_BROWSER off.".into());
        }
        let data = std::path::absolute(cfg.data_dir.join("browser")).map_err(|e| e.to_string())?;
        let host = match cfg.host.as_str() {
            "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1",
            h => h,
        };
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.into() };
        let (mut all, mut ids, mut pass) = (vec![], vec![], [0u8; 32]);
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut pass);
        let pass = URL_SAFE_NO_PAD.encode(pass);
        for n in 1..=s.count {
            let who = identity(&data, n)?;
            let line = json!({
                "server": format!("{host}:{port}"), "secret": URL_SAFE_NO_PAD.encode(who.secret_bytes()), "exe": s.exe, "data": data,
                "width": s.size.0, "height": s.size.1, "fps": s.fps, "kbps": s.kbps, "gpu": s.gpu, "allow": s.allow, "number": n, "pass": pass,
            });
            ids.push(who.subject().to_string());
            all.push(Browser { line: line.to_string(), program: s.program.clone(), life: Arc::default(), thread: None });
        }
        (cfg.browser_ids, cfg.browser_pass) = (ids, Some(pass));
        Ok(all)
    }

    pub fn start(&mut self) {
        let (life, line, program) = (self.life.clone(), self.line.clone(), self.program.clone());
        self.thread = std::thread::Builder::new().name("browser".into()).spawn(move || keep_running(&life, &program, &line)).ok();
    }

    // Closing its stdin asks it to finish, which is what seals a private browser's data and saves it.
    pub fn stop(&mut self) {
        *self.life.stopping.lock().unwrap() = true;
        self.life.changed.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn installed(program: &str) -> bool {
    let named = |p: std::path::PathBuf| p.is_file() || p.with_extension(std::env::consts::EXE_EXTENSION).is_file();
    if Path::new(program).components().count() > 1 {
        return named(program.into());
    }
    std::env::var_os("PATH").is_some_and(|all| std::env::split_paths(&all).any(|dir| named(dir.join(program))))
}

fn spawn(program: &str, line: &str) -> Result<Child, String> {
    let mut c = Command::new(program);
    // The server's own secrets are in its environment, and the browser has no use for them.
    c.env_clear().envs(KEPT_ENV.iter().filter_map(|k| Some((*k, std::env::var_os(k)?)))).stdin(Stdio::piped());
    #[cfg(windows)]
    c.envs(std::env::var_os("SystemRoot").map(|v| ("SystemRoot", v)));
    let mut child = c.spawn().map_err(|e| format!("could not start {program}: {e}"))?;
    let sent = child.stdin.as_mut().map(|i| writeln!(i, "{line}").and_then(|()| i.flush()));
    if !matches!(sent, Some(Ok(()))) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{program} ended at once"));
    }
    Ok(child)
}

impl Life {
    fn wait(&self, how_long: Duration) -> bool {
        let s = self.stopping.lock().unwrap();
        *self.changed.wait_timeout_while(s, how_long, |stop| !*stop).unwrap().0
    }
}

fn finish(mut child: Child) {
    drop(child.stdin.take());
    let until = Instant::now() + STOPS_WITHIN;
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn keep_running(life: &Life, program: &str, line: &str) {
    let mut pause = Duration::from_secs(1);
    loop {
        let began = Instant::now();
        let bad = match spawn(program, line) {
            Ok(mut child) => loop {
                match child.try_wait() {
                    Ok(None) => {}
                    Ok(Some(s)) => break !s.success(),
                    Err(_) => break true,
                }
                if life.wait(Duration::from_millis(100)) {
                    return finish(child);
                }
            },
            Err(e) => {
                eprintln!("[Browser] {e}");
                true
            }
        };
        pause = match bad {
            true if began.elapsed() < SLOWEST => (pause * 2).min(SLOWEST),
            _ => Duration::from_millis(200),
        };
        if life.wait(pause) {
            return;
        }
    }
}

pub(crate) fn profile_of(gryt_user_id: &str) -> Value {
    use sha2::Digest;
    sha2::Sha256::digest(gryt_user_id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(vars: &[(&str, &str)]) -> Config {
        Config::from_map(&vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[test]
    fn it_is_off_until_it_is_turned_on() {
        assert!(cfg(&[]).browser.is_none() && cfg(&[("GRYT_BROWSER", "off")]).browser.is_none());
        let s = cfg(&[("GRYT_BROWSER", "on"), ("GRYT_BROWSER_SIZE", "1280x720"), ("GRYT_BROWSER_ALLOW", "a:1, b:2")]).browser.unwrap();
        assert_eq!((s.size, s.fps, s.allow), ((1280, 720), 120, vec!["a:1".to_string(), "b:2".into()]));
        assert_eq!(cfg(&[("GRYT_BROWSER", "on"), ("GRYT_BROWSER_SIZE", "9x9")]).browser.unwrap().size, (1920, 1080));
    }

    #[test]
    fn it_keeps_its_identity() {
        let dir = std::env::temp_dir().join(format!("gryt-browser-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let here = std::env::current_exe().unwrap();
        let mut a = cfg(&[("GRYT_BROWSER", "on"), ("GRYT_BROWSER_PROGRAM", here.to_str().unwrap()), ("DATA_DIR", dir.to_str().unwrap())]);
        let mut b = a.clone();
        let first = Browser::prepare(&mut a, 1).unwrap();
        let again = Browser::prepare(&mut b, 1).unwrap();
        let rest = |of: &Browser, c: &Config| of.line.replace(c.browser_pass.as_deref().unwrap(), "");
        assert!(again.iter().zip(&first).all(|(n, o)| n.line != o.line && rest(n, &b) == rest(o, &a)), "only the pass is new");
        assert!(first.len() == 3 && a.browser_ids == b.browser_ids && a.browser_ids.iter().all(|i| a.is_browser(i)));
        assert!(a.browser_ids[0] != a.browser_ids[1] && first[0].line != first[1].line);
        let pass = a.browser_pass.as_deref();
        assert!(pass.is_some_and(|p| first[1].line.contains(p)) && a.has_browser_pass(pass) && !b.has_browser_pass(pass));
        assert!(!a.has_browser_pass(None) && !a.has_browser_pass(Some("")) && !cfg(&[]).has_browser_pass(Some("")));
        assert!(serde_json::from_str::<Value>(&first[0].line).unwrap()["server"] == "127.0.0.1:1", "{}", a.host);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_image_without_it_says_which_one_has_it() {
        let mut c = cfg(&[("GRYT_BROWSER", "on"), ("GRYT_BROWSER_PROGRAM", "no-such-gryt-browser")]);
        assert!(Browser::prepare(&mut c, 1).err().unwrap().contains("server-browser-rs") && c.browser_ids.is_empty());
        assert!(!installed("no/such/gryt-browser") && installed(if cfg!(windows) { "cmd" } else { "sh" }));
    }

    #[test]
    fn a_program_that_is_missing_does_not_hold_up_the_server() {
        let mut b = Browser { line: "{}".into(), program: "no-such-gryt-browser".into(), life: Arc::default(), thread: None };
        b.start();
        std::thread::sleep(Duration::from_millis(50));
        let began = Instant::now();
        b.stop();
        assert!(began.elapsed() < Duration::from_secs(1));
    }
}
