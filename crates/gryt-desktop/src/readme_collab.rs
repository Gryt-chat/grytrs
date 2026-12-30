use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{Context, SharedString, Window};
use gryt_core::collab::{Op, Session};
use gryt_core::protocol::events as ev;
use gryt_core::session::Command;
use serde_json::{Value, json};

use crate::Client;

const COLOURS: [u32; 8] = [0xe5484d, 0xf76b15, 0xffc53d, 0x30a46c, 0x12a594, 0x0090ff, 0x8e4ec6, 0xd6409f];
// A caret dragged across text would otherwise send every frame.
const CURSOR_GAP: Duration = Duration::from_millis(60);

pub struct Collab {
    pub channel_id: String,
    pub page_id: String,
    session: Option<Session>,
    me: String,
    peers: BTreeMap<String, Peer>,
    title: String,
    sent_cursor: Option<(u64, usize, usize)>,
    cursor_at: Instant,
    shared_files: HashSet<String>,
    offline: bool,
}

struct Peer {
    sid: String,
    name: String,
    cursor: Option<(usize, usize)>,
}

pub fn colour(sid: &str) -> u32 {
    let h = sid.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    COLOURS[h as usize % COLOURS.len()]
}

fn char_at(s: &str, byte: usize) -> usize {
    s.get(..byte.min(s.len())).map_or_else(|| s.chars().count(), |p| p.chars().count())
}

fn byte_at(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map_or(s.len(), |(b, _)| b)
}

fn file_json(f: &gryt_core::protocol::Attachment) -> Value {
    json!({ "fileId": f.file_id, "mime": f.mime, "size": f.size, "originalName": f.original_name, "width": f.width, "height": f.height, "hasThumbnail": f.has_thumbnail })
}

impl Collab {
    // Other editors, for the header.
    pub fn faces(&self) -> Vec<(SharedString, u32, String)> {
        self.peers.values().map(|p| (SharedString::from(p.name.clone()), colour(&p.sid), p.sid.clone())).collect()
    }

    pub fn ready(&self) -> bool {
        self.session.is_some()
    }
}

impl Client {
    fn send_draft(&self, event: &'static str, mut data: Value, page_id: &str) {
        data["pageId"] = json!(page_id);
        let _ = self.commands.send(Command::Readme(event, data));
    }

    pub fn join_draft(&mut self, channel_id: &str, page_id: &str, cx: &mut Context<Self>) {
        self.end_draft(cx);
        self.readme_collab = Some(Collab {
            channel_id: channel_id.to_string(),
            page_id: page_id.to_string(),
            session: None,
            me: String::new(),
            peers: BTreeMap::new(),
            title: String::new(),
            sent_cursor: None,
            cursor_at: Instant::now(),
            shared_files: HashSet::new(),
            offline: false,
        });
        self.send_draft(ev::README_DRAFT_JOIN, json!({ "channelId": channel_id }), page_id);
        self.readme_body.update(cx, |b, _| {
            b.shared_history = true;
            b.set_disabled(true);
        });
    }

    pub fn end_draft(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.readme_collab.take() else { return };
        self.send_draft(ev::README_DRAFT_LEAVE, json!({}), &c.page_id);
        self.readme_body.update(cx, |b, cx| {
            b.shared_history = false;
            b.others.clear();
            b.set_disabled(false);
            cx.notify();
        });
    }

    fn rejoin_draft(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &self.readme_collab else { return };
        let (channel, page) = (c.channel_id.clone(), c.page_id.clone());
        self.join_draft(&channel, &page, cx);
    }

    // Runs every frame while a page is open for editing together.
    pub fn sync_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page_id) = self.readme_collab.as_ref().map(|c| c.page_id.clone()) else { return };
        let (editing, inbox, online) = {
            let mut st = self.shared.lock().expect("ui state");
            let editing = st.readme.edit.as_ref().and_then(|e| e.page_id.clone());
            (editing, std::mem::take(&mut st.readme.drafts), st.connected())
        };
        if editing.as_deref() != Some(page_id.as_str()) {
            return self.end_draft(cx);
        }
        let Some(mut c) = self.readme_collab.take() else { return };
        if !online {
            c.offline = true;
        } else if c.offline {
            self.readme_collab = Some(c);
            return self.rejoin_draft(cx);
        }
        self.push_local(&mut c, cx);
        let mut rejoin = false;
        for (event, data) in inbox {
            if data["pageId"].as_str() != Some(page_id.as_str()) {
                continue;
            }
            rejoin |= !self.take_draft_event(&mut c, &event, &data, window, cx);
        }
        self.push_cursor(&mut c, window, cx);
        self.show_peers(&c, cx);
        self.readme_collab = Some(c);
        if rejoin {
            self.rejoin_draft(cx);
        }
    }

    fn push_local(&mut self, c: &mut Collab, cx: &mut Context<Self>) {
        let Some(s) = c.session.as_mut() else { return };
        let wire = self.readme_body.read(cx).wire_text();
        if wire != s.doc {
            let moved = Op::diff(&s.doc, &wire);
            for p in c.peers.values_mut() {
                p.cursor = p.cursor.map(|(a, h)| (moved.move_index(a), moved.move_index(h)));
            }
            if let Some(op) = s.edit(&wire, crate::now_ms() as u64) {
                let rev = s.rev;
                self.send_draft(ev::README_DRAFT_OP, json!({ "rev": rev, "op": op.to_json() }), &c.page_id);
            }
        }
        let title = self.readme_title.read(cx).text().to_string();
        if title != c.title {
            c.title = title.clone();
            self.send_draft(ev::README_DRAFT_TITLE, json!({ "title": title }), &c.page_id);
        }
        let mine: Vec<Value> = {
            let st = self.shared.lock().expect("ui state");
            st.readme.edit.iter().flat_map(|e| e.files.iter()).filter(|f| !f.file_id.is_empty() && !c.shared_files.contains(&f.file_id)).map(file_json).collect()
        };
        if !mine.is_empty() {
            c.shared_files.extend(mine.iter().filter_map(|f| f["fileId"].as_str().map(String::from)));
            self.send_draft(ev::README_DRAFT_FILES, json!({ "files": mine }), &c.page_id);
        }
    }

    // False when we're out of step with the server and need the draft again.
    fn take_draft_event(&mut self, c: &mut Collab, event: &str, data: &Value, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let names = self.channel_names();
        let name = |id: &str| names.get(id).cloned();
        match event {
            "readme:draft:state" => {
                let text = data["text"].as_str().unwrap_or("").to_string();
                c.session = Some(Session::new(data["rev"].as_u64().unwrap_or(0), text.clone()));
                c.me = data["you"].as_str().unwrap_or("").to_string();
                c.sent_cursor = None;
                c.peers = data["editors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|e| e["connId"].as_str() != Some(c.me.as_str()))
                    .map(|e| {
                        let cursor = e["cursor"].as_array().and_then(|v| Some((v.first()?.as_u64()? as usize, v.get(1)?.as_u64()? as usize)));
                        (e["connId"].as_str().unwrap_or("").to_string(), Peer { sid: e["serverUserId"].as_str().unwrap_or("").to_string(), name: e["name"].as_str().unwrap_or("").to_string(), cursor })
                    })
                    .collect();
                let title = data["title"].as_str().unwrap_or("").to_string();
                c.title = title.clone();
                self.readme_title.update(cx, |f, cx| {
                    if f.text() != title {
                        f.set_text(title, window, cx);
                    }
                });
                self.readme_body.update(cx, |b, cx| {
                    b.set_disabled(false);
                    b.set_shared_text(&text, &name, 0, 0, window, cx);
                });
                let focus = self.readme_body.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
            }
            "readme:draft:op" => {
                let (Some(s), Some(op), Some(rev)) = (c.session.as_mut(), Op::from_json(&data["op"]), data["rev"].as_u64()) else { return true };
                let old = s.doc.clone();
                let Some(applied) = s.remote(&op, rev) else { return false };
                let new = s.doc.clone();
                for p in c.peers.values_mut() {
                    p.cursor = p.cursor.map(|(a, h)| (applied.move_index(a), applied.move_index(h)));
                }
                self.readme_body.update(cx, |b, cx| {
                    let (a, h) = b.anchor_head();
                    let (a, h) = (char_at(&old, b.to_wire(a)), char_at(&old, b.to_wire(h)));
                    let (a, h) = (applied.move_caret(a), applied.move_caret(h));
                    b.set_shared_text(&new, &name, byte_at(&new, a), byte_at(&new, h), window, cx);
                });
            }
            "readme:draft:ack" => {
                let Some(s) = c.session.as_mut() else { return true };
                if let Some(next) = s.ack(data["rev"].as_u64().unwrap_or(s.rev + 1)) {
                    let rev = s.rev;
                    self.send_draft(ev::README_DRAFT_OP, json!({ "rev": rev, "op": next.to_json() }), &c.page_id);
                }
            }
            "readme:draft:cursor" => {
                let (Some(s), Some(p)) = (c.session.as_ref(), c.peers.get_mut(data["connId"].as_str().unwrap_or(""))) else { return true };
                let (a, h) = (data["anchor"].as_u64().unwrap_or(0) as usize, data["head"].as_u64().unwrap_or(0) as usize);
                p.cursor = Some((s.from_server(a), s.from_server(h)));
            }
            "readme:draft:joined" => {
                let id = data["connId"].as_str().unwrap_or("").to_string();
                if id != c.me {
                    c.peers.insert(id, Peer { sid: data["serverUserId"].as_str().unwrap_or("").to_string(), name: data["name"].as_str().unwrap_or("").to_string(), cursor: None });
                    c.sent_cursor = None;
                }
            }
            "readme:draft:left" => {
                c.peers.remove(data["connId"].as_str().unwrap_or(""));
            }
            "readme:draft:title" => {
                let title = data["title"].as_str().unwrap_or("").to_string();
                c.title = title.clone();
                self.readme_title.update(cx, |f, cx| {
                    if f.text() != title {
                        f.set_text(title, window, cx);
                    }
                });
            }
            "readme:draft:files" => {
                let files: Vec<gryt_core::protocol::Attachment> = data["files"].as_array().into_iter().flatten().filter_map(|f| serde_json::from_value(f.clone()).ok()).collect();
                let mut st = self.shared.lock().expect("ui state");
                if let Some(e) = &mut st.readme.edit {
                    for f in files {
                        c.shared_files.insert(f.file_id.clone());
                        if !e.files.iter().any(|g| g.file_id == f.file_id) {
                            e.files.push(f);
                        }
                    }
                }
            }
            "readme:draft:published" => {
                let who = c.peers.get(data["connId"].as_str().unwrap_or("")).map(|p| p.name.clone()).unwrap_or_default();
                let said = if who.is_empty() { tr("This page was published.").to_string() } else { trf!("{who} published this page.", who) };
                crate::toasts::push(&mut self.shared.lock().expect("ui state"), crate::toasts::line("readme-published", &said, crate::toasts::Tone::Good, crate::now_ms()));
            }
            "readme:draft:closed" => {
                let mut st = self.shared.lock().expect("ui state");
                st.readme.edit = None;
                crate::toasts::push(&mut st, crate::toasts::line("readme", tr("Somebody deleted this page."), crate::toasts::Tone::Bad, crate::now_ms()));
            }
            "readme:draft:resync" => return false,
            _ => {}
        }
        true
    }

    fn push_cursor(&mut self, c: &mut Collab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = c.session.as_ref().filter(|s| s.synced()) else { return };
        let b = self.readme_body.read(cx);
        let (a, h) = b.anchor_head();
        let at = (s.rev, char_at(&s.doc, b.to_wire(a)), char_at(&s.doc, b.to_wire(h)));
        if c.sent_cursor == Some(at) || c.peers.is_empty() {
            return;
        }
        if c.cursor_at.elapsed() < CURSOR_GAP {
            window.request_animation_frame();
            return;
        }
        c.sent_cursor = Some(at);
        c.cursor_at = Instant::now();
        self.send_draft(ev::README_DRAFT_CURSOR, json!({ "rev": at.0, "anchor": at.1, "head": at.2 }), &c.page_id);
    }

    fn show_peers(&mut self, c: &Collab, cx: &mut Context<Self>) {
        let Some(s) = c.session.as_ref() else { return };
        let others: Vec<crate::composer::Other> = {
            let b = self.readme_body.read(cx);
            c.peers
                .values()
                .filter_map(|p| {
                    let (a, h) = p.cursor?;
                    Some(crate::composer::Other { anchor: b.from_wire(byte_at(&s.doc, a)), head: b.from_wire(byte_at(&s.doc, h)), colour: colour(&p.sid), name: p.name.clone().into() })
                })
                .collect()
        };
        self.readme_body.update(cx, |b, cx| {
            if b.others != others {
                b.others = others;
                cx.notify();
            }
        });
    }

    // Your own undo, which leaves everybody else's changes where they are.
    pub fn draft_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut c) = self.readme_collab.take() else { return };
        self.push_local(&mut c, cx);
        if let Some(s) = c.session.as_mut() {
            let old = s.doc.clone();
            if let Some(op) = if redo { s.redo() } else { s.undo() } {
                let new = s.doc.clone();
                if !op.is_noop() {
                    let rev = s.rev;
                    self.send_draft(ev::README_DRAFT_OP, json!({ "rev": rev, "op": op.to_json() }), &c.page_id);
                }
                let moved = Op::diff(&old, &new);
                for p in c.peers.values_mut() {
                    p.cursor = p.cursor.map(|(a, h)| (moved.move_index(a), moved.move_index(h)));
                }
                // The caret lands at the end of what changed, as a plain undo does.
                let head = old.chars().zip(new.chars()).take_while(|(x, y)| x == y).count();
                let tail = old.chars().rev().zip(new.chars().rev()).take_while(|(x, y)| x == y).count().min(new.chars().count() - head);
                let at = byte_at(&new, new.chars().count() - tail);
                let names = self.channel_names();
                self.readme_body.update(cx, |b, cx| b.set_shared_text(&new, &|id| names.get(id).cloned(), at, at, window, cx));
            }
        }
        self.readme_collab = Some(c);
        cx.notify();
    }

    // Puts the published text back, as an edit of your own you can undo.
    pub fn discard_draft(&mut self, published: (String, String), window: &mut Window, cx: &mut Context<Self>) {
        if !self.readme_collab.as_ref().is_some_and(Collab::ready) {
            return;
        }
        let names = self.channel_names();
        let end = published.1.len();
        self.readme_body.update(cx, |b, cx| b.set_shared_text(&published.1, &|id| names.get(id).cloned(), end, end, window, cx));
        self.readme_title.update(cx, |f, cx| f.set_text(published.0, window, cx));
        self.sync_draft(window, cx);
    }

    pub fn draft_differs(&self, published: &str, title: &str, cx: &gpui::App) -> bool {
        self.readme_collab.as_ref().and_then(|c| c.session.as_ref()).is_some_and(|s| s.doc != published) || self.readme_title.read(cx).text() != title
    }
}
