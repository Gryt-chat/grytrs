use gryt_core::lang::tr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gryt_core::approve_ticket as at;
use gryt_core::session::Command;
use serde_json::Value;

use crate::{toasts, Client, Shared};

static TICKET: Mutex<Option<String>> = Mutex::new(None);
static UNSENT: AtomicBool = AtomicBool::new(false);
static SHOWN: Mutex<Option<at::Shown>> = Mutex::new(None);
static KEYS: Mutex<Option<Vec<Value>>> = Mutex::new(None);

pub fn set_ticket(ticket: Option<String>) {
    *TICKET.lock().unwrap() = ticket;
    UNSENT.store(true, Ordering::Relaxed);
    crate::wake();
}

pub fn ticket() -> Option<String> {
    TICKET.lock().unwrap().clone()
}

pub fn broadcast(c: &Client) {
    if !UNSENT.swap(false, Ordering::Relaxed) {
        return;
    }
    let Some(ticket) = ticket() else { return };
    for s in &c.servers {
        let _ = s.commands.send(Command::ApproveAsk(ticket.clone()));
    }
}

fn keys() -> Option<Vec<Value>> {
    if let Some(keys) = KEYS.lock().unwrap().clone() {
        return Some(keys);
    }
    let url = at::jwks_url(&crate::account::identity_service());
    let r = crate::account::block_on(gryt_core::http::get(&url, 64 * 1024)).ok().filter(|r| (200..300).contains(&r.status))?;
    let keys = at::keys_from(&r.body);
    *KEYS.lock().unwrap() = Some(keys.clone());
    Some(keys)
}

pub fn asked(shared: Arc<Mutex<Shared>>, ask_id: String, ticket: String) {
    let Some(sub) = crate::account::stored().map(|s| s.certificate.sub) else { return };
    if self::ticket().is_some() {
        return;
    }
    std::thread::spawn(move || {
        let Some(keys) = keys() else { return };
        let device = at::check(&ticket, &sub, crate::now_ms(), &keys, SHOWN.lock().unwrap().get_or_insert_with(Default::default));
        let Some(device) = device else { return };
        let mut st = shared.lock().expect("ui state");
        let host = st.host.clone();
        toasts::push(
            &mut st,
            toasts::Toast {
                id: format!("approve-ask-{device}"),
                text: format!("{}\n{}", at::prompt_title(&device), tr(at::PROMPT_BODY)),
                action: Some((tr(at::NOT_ME).into(), toasts::Action::NotMe { host, ask_id })),
                until: i64::MAX,
                tone: toasts::Tone::Plain,
                stacked: true,
                close: false,
                second: Some((tr(at::APPROVE).into(), toasts::Action::ApproveDevice)),
                place: None,
                icon: Some(if at::is_phone(&device) { crate::icons::DEVICE_MOBILE_FILL } else { crate::icons::MONITOR_FILL }),
            },
        );
        drop(st);
        crate::wake();
    });
}
