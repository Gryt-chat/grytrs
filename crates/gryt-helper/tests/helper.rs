#![cfg(unix)]

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gryt_core::discord_ipc::{OP_FRAME, OP_HANDSHAKE, encode_frame};
use gryt_helper::channel::{Link, Message};
use gryt_helper::platform::{UnixSlots, platform_listeners};
use gryt_helper::{RunError, run};
use serde_json::json;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gh{}{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

const HOLD_ENV: &str = "GRYT_TEST_HOLD_SOCKET";

#[test]
fn holder_process() {
    let Some(path) = std::env::var_os(HOLD_ENV) else { return };
    let _listener = std::os::unix::net::UnixListener::bind(path).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

fn other_holder(path: &Path) -> std::process::Child {
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "holder_process", "--nocapture"])
        .env(HOLD_ENV, path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the holder to listen", || path.exists());
    child
}

struct Helper {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    private: PathBuf,
}

impl Helper {
    fn start(dir: &Path) -> Helper {
        let private = dir.join("private/helper.sock");
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let (private, stop, dir) = (private.clone(), stop.clone(), dir.to_path_buf());
            move || {
                let slots = Box::new(UnixSlots::new(dir, platform_listeners()));
                assert!(run(&private, slots, Duration::from_millis(100), stop).is_ok());
            }
        });
        wait_for("the private socket", || private.exists());
        Helper { stop, thread: Some(thread), private }
    }

    fn link(&self) -> Link {
        Link::connect(&self.private, Duration::from_secs(2)).expect("hello")
    }

    fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn frame(stream: &mut UnixStream, op: i32, body: serde_json::Value) {
    stream.write_all(&encode_frame(op, &body)).unwrap();
}

fn read_frame(stream: &mut UnixStream) -> serde_json::Value {
    let mut head = [0u8; 8];
    stream.read_exact(&mut head).unwrap();
    let mut body = vec![0u8; i32::from_le_bytes(head[4..8].try_into().unwrap()) as usize];
    stream.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn next_activity(link: &mut Link) -> gryt_core::discord_ipc::ActivityEvent {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        for msg in link.poll(Duration::from_millis(100)).ok().unwrap() {
            if let Message::Activity(e) = msg {
                return e;
            }
        }
    }
    panic!("no activity");
}

#[test]
fn a_game_reaches_the_app_through_the_helper_and_quit_cleans_up() {
    let dir = scratch("a");
    let helper = Helper::start(&dir);
    let mut link = helper.link();
    wait_for("slot 0", || {
        link.poll(Duration::from_millis(50)).ok();
        link.status.slot == Some(0)
    });

    let mut game = UnixStream::connect(dir.join("discord-ipc-0")).unwrap();
    frame(&mut game, OP_HANDSHAKE, json!({ "v": 1, "client_id": "1234" }));
    assert_eq!(read_frame(&mut game)["evt"], "READY");
    frame(&mut game, OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "nonce": "n", "args": { "pid": 7, "activity": { "details": "Ranked" } } }));
    assert_eq!(read_frame(&mut game)["data"]["application_id"], "1234");
    let event = next_activity(&mut link);
    assert_eq!((event.client_id.as_str(), event.pid), ("1234", Some(7.0)));
    assert_eq!(event.activity.unwrap()["details"], "Ranked");

    let mut late = helper.link();
    assert!(matches!(next_activity(&mut late).activity, Some(_)));

    drop(game);
    assert!(next_activity(&mut link).activity.is_none());

    let again = run(&helper.private, Box::new(UnixSlots::new(dir.clone(), platform_listeners())), Duration::from_millis(100), Arc::new(AtomicBool::new(false)));
    assert!(matches!(again, Err(RunError::AlreadyRunning)));

    link.quit();
    let Helper { thread, .. } = helper;
    thread.unwrap().join().unwrap();
    assert!(!dir.join("discord-ipc-0").exists());
    assert!(!dir.join("private/helper.sock").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn it_leaves_a_held_slot_alone_and_moves_down_when_it_frees() {
    let dir = scratch("b");
    let mut holder = other_holder(&dir.join("discord-ipc-0"));

    let helper = Helper::start(&dir);
    let mut link = helper.link();
    wait_for("slot 1", || {
        link.poll(Duration::from_millis(50)).ok();
        link.status.slot == Some(1)
    });
    assert!(UnixStream::connect(dir.join("discord-ipc-1")).is_ok());

    holder.kill().unwrap();
    holder.wait().unwrap();
    wait_for("slot 0", || {
        link.poll(Duration::from_millis(50)).ok();
        link.status.slot == Some(0)
    });
    assert!(!dir.join("discord-ipc-1").exists());
    link.quit();
    helper.finish();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_holder_that_lets_go_of_the_name_but_keeps_running_does_not_block_the_slot() {
    let dir = scratch("c");
    let mut holder = other_holder(&dir.join("discord-ipc-0"));

    let helper = Helper::start(&dir);
    let mut link = helper.link();
    wait_for("slot 1", || {
        link.poll(Duration::from_millis(50)).ok();
        link.status.slot == Some(1)
    });
    std::fs::remove_file(dir.join("discord-ipc-0")).unwrap();
    wait_for("slot 0", || {
        link.poll(Duration::from_millis(50)).ok();
        link.status.slot == Some(0)
    });
    holder.kill().unwrap();
    holder.wait().unwrap();
    link.quit();
    helper.finish();
    let _ = std::fs::remove_dir_all(&dir);
}
