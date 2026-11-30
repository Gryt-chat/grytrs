use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::dm_archive::{Content, HistoryEntry};
use gryt_core::protocol::PageOf;
use gryt_core::reencrypt::{self as re, Deps, Page};
use gryt_core::session::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::mls_desktop::Job;
use crate::{local_store, toasts, Shared};

const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

type Waiter = (String, String, Option<String>, mpsc::Sender<PageOf>);
static WAITING: Mutex<Vec<Waiter>> = Mutex::new(Vec::new());

pub fn history(host: &str, of: &PageOf) {
    let mut waiting = WAITING.lock().expect("waiters");
    if let Some(i) = waiting.iter().position(|(h, c, before, _)| h == host && of.conversation_id == c.as_str() && of.before == *before) {
        let _ = waiting.remove(i).3.send(of.clone());
    }
}

struct Target {
    host: String,
    conversation_id: String,
    peer: String,
    me: String,
    mls: UnboundedSender<Job>,
}

fn target(shared: &Arc<Mutex<Shared>>) -> Option<Target> {
    let st = shared.lock().expect("ui state");
    let conversation_id = st.dm_open.clone().filter(|_| st.panel == crate::Panel::Messages && crate::shown_host() == st.host)?;
    let peer = crate::chat::dm_peer(&st)?;
    let mls = st.mls.clone()?;
    let mut problems = st.dm_problems.get(&conversation_id).cloned().unwrap_or_default();
    if st.dm_device_removed {
        problems.lost = Some(gryt_core::mls_notice::Lost::DeviceRemoved);
    }
    let key = st.key_states.get(&peer);
    let key_changed = key.is_some_and(|k| {
        matches!(k.decision, gryt_core::peer_pins::Decision::Changed { .. }) || matches!(k.person_key, gryt_core::peer_pins::PersonDecision::Changed { .. })
    });
    let me = st.me.clone();
    (!me.is_empty() && re::ready(true, &problems, st.dm_archive_failed, key_changed, true)).then(|| Target { host: st.host.clone(), conversation_id, peer, me, mls })
}

fn peer_spoke(t: &Target) -> bool {
    let (done, rx) = mpsc::channel();
    t.mls.send(Job::PeerSpoke { conversation_id: t.conversation_id.clone(), peer: t.peer.clone(), done }).is_ok() && rx.recv().unwrap_or(false)
}

pub fn watch(shared: Arc<Mutex<Shared>>, commands: UnboundedSender<Command>) {
    if local_store::get_item(re::SWITCH).as_deref() != Some("1") {
        return;
    }
    std::thread::spawn(move || {
        let mut running: Option<(String, Arc<AtomicBool>)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let t = target(&shared);
            let key = t.as_ref().map(|t| format!("{}/{}", t.host, t.conversation_id));
            if running.as_ref().is_some_and(|(k, _)| Some(k) != key.as_ref()) {
                let (_, stopped) = running.take().expect("checked");
                stopped.store(true, Ordering::Relaxed);
                shared.lock().expect("ui state").dm_reencrypt = None;
                crate::wake();
            }
            let (Some(t), Some(key), None) = (t, key, &running) else { continue };
            if re::done_here(local_store::get_item(re::DONE_KEY).as_deref(), &key) || !peer_spoke(&t) {
                continue;
            }
            let stopped = Arc::new(AtomicBool::new(false));
            running = Some((key.clone(), stopped.clone()));
            let (shared, commands) = (shared.clone(), commands.clone());
            std::thread::spawn(move || run(shared, commands, t, key, stopped));
        }
    });
}

struct Desktop {
    shared: Arc<Mutex<Shared>>,
    commands: UnboundedSender<Command>,
    t: Target,
    stopped: Arc<AtomicBool>,
}

fn answer<T>(rx: mpsc::Receiver<Result<T, String>>) -> Result<T, String> {
    rx.recv().map_err(|_| "The encrypted messages stopped.".to_string())?
}

impl Deps for Desktop {
    async fn fetch_older(&mut self, before: Option<String>) -> Result<Page, String> {
        let (tx, rx) = mpsc::channel();
        WAITING.lock().expect("waiters").push((self.t.host.clone(), self.t.conversation_id.clone(), before.clone(), tx));
        let conversation_id = self.t.conversation_id.clone();
        let _ = self.commands.send(match before {
            Some(before) => Command::FetchBefore { conversation_id, limit: re::PAGE as u32, before },
            None => Command::FetchHistory { conversation_id, limit: re::PAGE as u32 },
        });
        let of = rx.recv_timeout(FETCH_TIMEOUT).map_err(|_| "The server didn\u{2019}t send the older messages.".to_string())?;
        Ok(Page { items: re::page_items(&of.items)?, has_more: of.has_more == Some(true) })
    }
    async fn send(&mut self, content: &Content) -> Result<(), String> {
        let (done, rx) = mpsc::channel();
        let _ = self.t.mls.send(Job::SendHistory { conversation_id: self.t.conversation_id.clone(), content: content.clone(), done });
        answer(rx)
    }
    async fn keep(&mut self, entries: &[HistoryEntry], _received_at: i64) -> Result<(), String> {
        let (done, rx) = mpsc::channel();
        let _ = self.t.mls.send(Job::Keep { conversation_id: self.t.conversation_id.clone(), entries: entries.to_vec(), done });
        answer(rx)
    }
    fn remove(&mut self, message_id: &str) {
        let _ = self.commands.send(Command::Delete { conversation_id: self.t.conversation_id.clone(), message_id: message_id.into() });
    }
    async fn sleep(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    fn now(&mut self) -> i64 {
        crate::now_ms()
    }
    fn new_id(&mut self) -> String {
        crate::mls_desktop::new_id()
    }
    fn stopped(&mut self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
    fn report(&mut self, done: usize, total: usize) {
        if !self.stopped() && total > 0 {
            self.shared.lock().expect("ui state").dm_reencrypt = Some((done, total));
            crate::wake();
        }
    }
}

fn run(shared: Arc<Mutex<Shared>>, commands: UnboundedSender<Command>, t: Target, key: String, stopped: Arc<AtomicBool>) {
    let me = t.me.clone();
    let mut deps = Desktop { shared: shared.clone(), commands, t, stopped: stopped.clone() };
    let moved = crate::account::block_on(re::reencrypt_mine(&mut deps, &me));
    if stopped.load(Ordering::Relaxed) {
        return;
    }
    let mut st = shared.lock().expect("ui state");
    match moved {
        Ok(moved) => {
            if let Some(all) = re::mark_done(local_store::get_item(re::DONE_KEY).as_deref(), &key, crate::now_ms()) {
                local_store::set_item(re::DONE_KEY, all);
            }
            if moved > 0 {
                toasts::push(&mut st, toasts::line("reencrypt", re::moved_toast(moved), toasts::Tone::Good, crate::now_ms()));
            }
        }
        Err(e) => eprintln!("mls      encrypting older messages stopped, and tries again next time: {e}"),
    }
    st.dm_reencrypt = None;
    drop(st);
    crate::wake();
}
