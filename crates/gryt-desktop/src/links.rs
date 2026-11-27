//! `gryt://` links: one on the command line at launch, or one a later launch hands to the
//! window already open, as Electron's `second-instance` does.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Mutex;

use gpui::{Context, Window};
use gryt_core::deep_link::{self, DeepLink};

use crate::{toasts, Client};

/// Where the first port running listens for a later launch's link. Loopback only.
const PORT: u16 = 47_801;
static WAITING: Mutex<Vec<DeepLink>> = Mutex::new(Vec::new());

/// Gives the link to a port already running. True when one took it.
pub fn hand_over(url: &str) -> bool {
    let at = (Ipv4Addr::LOCALHOST, PORT).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&at, std::time::Duration::from_millis(300)) else { return false };
    writeln!(stream, "{url}").is_ok()
}

/// The first instance takes the port. A second one, like the Echo member, runs without it
/// rather than being refused, which Gryt's single-instance lock would do.
pub fn listen() {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)) else { return };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            let _ = BufReader::new(stream.take(4096)).read_line(&mut line);
            queue(line.trim());
        }
    });
}

pub fn queue(url: &str) {
    match deep_link::parse(url) {
        Some(link) => {
            println!("link     {link:?}");
            WAITING.lock().expect("links").push(link);
            crate::wake();
        }
        None => println!("link     ignored {url:?}"),
    }
}

/// `handleDeepLink` once the window is up: each waiting link opened, and the window raised.
pub fn drain(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let links = std::mem::take(&mut *WAITING.lock().expect("links"));
    if links.is_empty() {
        return;
    }
    for link in links {
        match link {
            DeepLink::Invite { host, code, welcome } => {
                if welcome {
                    crate::local_store::set_item(&gryt_core::cloud::welcome_key(&host), "1".into());
                }
                c.offer_invite(&host, &code, false, false, false, window, cx)
            }
            DeepLink::Owl(worn) => {
                c.open_user_settings("profile");
                crate::owl_designer::open_shared("all".into(), &worn);
            }
            DeepLink::Card(text) => {
                c.open_user_settings("card");
                if !crate::card_page::show_shared(c, &text, window, cx) {
                    let mut st = c.shared.lock().expect("ui state");
                    toasts::push(&mut st, toasts::line("link", deep_link::NO_CARD, toasts::Tone::Bad, crate::now_ms()));
                }
            }
            // The sign-in comes back to the loopback listener account.rs opened, so a link has nothing to do.
            DeepLink::Auth(_) => {}
        }
    }
    window.activate_window();
    cx.notify();
}

/// `setAsDefaultProtocolClient`, only when asked for with `--register-protocol`: on every launch
/// it would take `gryt://` from an installed Gryt on the same machine.
pub fn register() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let key = format!(r"HKCU\Software\Classes\{}", deep_link::PROTOCOL);
    let command = format!("\"{}\" \"%1\"", exe.display());
    let open = format!(r"{key}\shell\open\command");
    let steps: [Vec<&str>; 3] = [
        vec!["add", &key, "/ve", "/d", "URL:Gryt", "/f"],
        vec!["add", &key, "/v", "URL Protocol", "/d", "", "/f"],
        vec!["add", &open, "/ve", "/d", &command, "/f"],
    ];
    for step in steps {
        let done = std::process::Command::new("reg").args(&step).output().map_err(|e| e.to_string())?;
        if !done.status.success() {
            return Err(String::from_utf8_lossy(&done.stderr).trim().to_string());
        }
    }
    Ok(command)
}
