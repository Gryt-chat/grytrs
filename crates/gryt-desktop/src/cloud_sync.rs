use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::Context;
use gryt_core::cloud as cl;

use crate::Client;

static BUSY: AtomicBool = AtomicBool::new(false);

fn seen() -> Vec<String> {
    crate::local_store::get_item(cl::SERVERS_SEEN).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn forget(host: &str) {
    let mut all = seen();
    if !all.iter().any(|h| h == host) {
        all.push(host.to_string());
        crate::local_store::set_item(cl::SERVERS_SEEN, serde_json::json!(all).to_string());
    }
}

fn new_servers(have: Vec<String>) -> Vec<String> {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return Vec::new() };
    rt.block_on(async {
        let Some(token) = crate::account::fresh_access_token().await else { return Vec::new() };
        let Ok(r) = gryt_core::http::send("GET", &cl::app_servers_url(), 64 * 1024, Some(&token), None).await else { return Vec::new() };
        if !(200..300).contains(&r.status) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for host in cl::to_join(&r.body, &have, &seen()) {
            if let (gryt_core::invite_dialog::Lookup::Info(_), _) = gryt_core::invite_dialog::fetch_info_from(&host, None).await {
                out.push(host);
            }
        }
        out
    })
}

impl Client {
    pub fn sync_cloud_servers(&self, cx: &mut Context<Self>) {
        if crate::account::stored().is_none() || BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        let have: Vec<String> = self.servers.iter().map(|s| s.host.clone()).collect();
        cx.spawn(async move |this, cx| {
            let (done, hosts) = tokio::sync::oneshot::channel();
            std::thread::spawn(move || done.send(new_servers(have)));
            let hosts = hosts.await.unwrap_or_default();
            let _ = this.update(cx, |c, cx| {
                for host in &hosts {
                    c.add_server_quietly(host, None);
                }
                cx.notify();
            });
            BUSY.store(false, Ordering::Release);
        })
        .detach();
    }
}

pub fn start(cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| loop {
        if this.update(cx, |c, cx| c.sync_cloud_servers(cx)).is_err() {
            break;
        }
        cx.background_executor().timer(Duration::from_secs(600)).await;
    })
    .detach();
}
