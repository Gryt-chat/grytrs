use std::collections::{BTreeSet, HashMap, VecDeque};
use std::time::{Duration, Instant};

use gryt_core::browser_icons;
use gryt_core::channel_browser::TRACK;
use gryt_core::shared_input::{self as si, Action, Blob, Button, Head, Joiner, Quality, Turn};
use serde_json::{Value, json};

use crate::hub::HostEvent;
use crate::sound::Look;

pub const MAX_TABS: usize = 20;

// Second windows and native menus would open where nobody can see them, and the page's own copy buttons would write to this computer's clipboard.
pub const PAGE_SCRIPT: &str = r#"
{
const openTab = window.open.bind(window);
window.open = (u, name) => openTab(u, name);
if (CSS.supports('appearance: base-select')) document.addEventListener('DOMContentLoaded', () => { const s = document.createElement('style'); s.textContent = 'select:not([multiple]):not([size]), ::picker(select) { appearance: base-select; }'; document.documentElement.append(s); });
window.print = () => {};
document.addEventListener('click', (e) => { const a = e.target.closest?.('a[href]'); if (a && e.shiftKey && !e.ctrlKey) { e.preventDefault(); openTab(a.href); } }, true);
for (const f of ['moveTo', 'moveBy', 'resizeTo', 'resizeBy']) window[f] = () => {};
for (const f of ['requestFullscreen', 'webkitRequestFullscreen', 'webkitRequestFullScreen']) Element.prototype[f] = () => Promise.reject(new TypeError('Fullscreen is off here.'));
}
(() => {
  const raw = window.grytCopy;
  if (!raw) return;
  const send = (t) => raw(t.slice(0, 100001));
  const picked = () => { const a = document.activeElement; return a && a.selectionStart != null ? (a.type === 'password' ? '' : a.value.slice(a.selectionStart, a.selectionEnd)) : String(getSelection()); };
  if (window.Clipboard) {
    const board = Clipboard.prototype;
    board.writeText = async (t) => send(String(t));
    board.write = async (items) => { for (const i of items) if (i.types.includes('text/plain')) send(await (await i.getType('text/plain')).text()); };
    board.readText = async () => { throw new DOMException('Read permission denied.', 'NotAllowedError'); };
    board.read = board.readText;
  }
  const exec = Document.prototype.execCommand;
  Document.prototype.execCommand = function (c, ...rest) {
    const name = String(c).toLowerCase();
    if (name === 'paste') return false;
    if (name !== 'copy' && name !== 'cut') return exec.call(this, c, ...rest);
    const t = new DataTransfer();
    const kept = (this.activeElement || this.body).dispatchEvent(new ClipboardEvent(name, { clipboardData: t, bubbles: true, cancelable: true, composed: true }));
    const text = kept ? picked() : t.getData('text/plain');
    if (kept && name === 'cut') exec.call(this, 'delete');
    if (text) send(text);
    return true;
  };
  const tell = window.grytPage;
  if (!tell) return;
  const web = (u) => (typeof u === 'string' && /^https?:/.test(u) ? u.slice(0, 2000) : '');
  const field = (t) => { const f = t.closest?.('input, textarea'); return f ? f.tagName === 'TEXTAREA' || !/^(button|submit|reset|image|checkbox|radio|range|color|file)$/.test(f.type) : !!t.isContentEditable; };
  const menu = (e) => {
    const path = e.composedPath(), t = path[0];
    const a = path.find((n) => n.localName === 'a' && n.href), i = path.find((n) => n.localName === 'img');
    tell(JSON.stringify({ menu: { link: web(a?.href), image: web(i?.currentSrc), text: picked().slice(0, 200), field: field(t) } }));
  };
  // A site with a menu of its own keeps it. Chromium's would open in a window that can't be clicked.
  window.addEventListener('contextmenu', (e) => {
    let told = false;
    const last = () => { if (told) return; told = true; if (!e.defaultPrevented) menu(e); e.preventDefault(); };
    for (const f of ['stopPropagation', 'stopImmediatePropagation']) { const real = e[f]; e[f] = () => { real.call(e); queueMicrotask(last); }; }
    window.addEventListener('contextmenu', last, { once: true });
  }, true);
  const inText = (e, t) => {
    const p = document.caretPositionFromPoint?.(e.clientX, e.clientY)?.offsetNode;
    if (p?.nodeType !== 3 || p.parentElement !== t || getComputedStyle(t).userSelect === 'none') return false;
    const r = document.createRange();
    r.selectNodeContents(p);
    return [...r.getClientRects()].some((b) => e.clientX >= b.left && e.clientX <= b.right && e.clientY >= b.top && e.clientY <= b.bottom);
  };
  let said = '', next = null;
  document.addEventListener('mousemove', (e) => {
    if (!next) requestAnimationFrame(() => {
      const [e, t] = next;
      next = null;
      if (!(t instanceof Element)) return;
      const css = getComputedStyle(t).cursor.split(',').pop().trim();
      const over = JSON.stringify({ over: [css === 'auto' ? (field(t) || inText(e, t) ? 'text' : 'default') : css, web(t.closest('a[href]')?.href)] });
      if (over !== said) tell((said = over));
    });
    next = [e, e.composedPath()[0]];
  }, { capture: true, passive: true });
  document.addEventListener('mouseleave', () => { said = ''; });
})();
"#;

pub const ACTIVE: &str = "if (window !== top && !document.hasFocus()) return ''; let d = document, a = d.activeElement; for (;;) { if (a?.shadowRoot?.activeElement) { a = a.shadowRoot.activeElement; continue; } let i = null; try { i = a?.contentDocument; } catch {} if (!i?.activeElement) break; d = i; a = d.activeElement; } if (a?.tagName === 'IFRAME') return '';";

const MAX_CLOSED: usize = 20;

pub fn copy_script(cut: bool) -> String {
    let kind = if cut { "cut" } else { "copy" };
    format!("(() => {{ {ACTIVE} const t = new DataTransfer(); if (!(a || d.body).dispatchEvent(new ClipboardEvent('{kind}', {{ clipboardData: t, bubbles: true, cancelable: true, composed: true }}))) return t.getData('text/plain').slice(0, 100001); const s = a && a.selectionStart != null ? (a.type === 'password' ? '' : a.value.slice(a.selectionStart, a.selectionEnd)) : String(d.getSelection()); if ({cut} && s) d.execCommand('delete'); return s.slice(0, 100001); }})()")
}

pub fn paste_script(text: &str) -> String {
    let text = json!(text);
    format!("(() => {{ {ACTIVE} const t = new DataTransfer(); t.setData('text/plain', {text}); if ((a || d.body).dispatchEvent(new ClipboardEvent('paste', {{ clipboardData: t, bubbles: true, cancelable: true, composed: true }}))) d.execCommand('insertText', false, {text}); }})()")
}

pub fn paste_files_script(files: &[(String, Vec<u8>)]) -> String {
    use base64::Engine as _;
    let list: Vec<Value> = files.iter().map(|(name, b)| json!([name, gryt_core::attach_files::mime_for(name), base64::engine::general_purpose::STANDARD.encode(b)])).collect();
    let list = json!(list);
    format!("(() => {{ {ACTIVE} const t = new DataTransfer(); for (const [n, m, b] of {list}) t.items.add(new File([Uint8Array.from(atob(b), (c) => c.charCodeAt(0))], n, {{ type: m }})); if ((a || d.body).dispatchEvent(new ClipboardEvent('paste', {{ clipboardData: t, bubbles: true, cancelable: true, composed: true }})) && a?.type === 'file') {{ a.files = t.files; a.dispatchEvent(new Event('change', {{ bubbles: true }})); }} }})()")
}

// These keys would reach this computer's clipboard, not the clipboard of whoever pressed them.
pub fn clipboard_key(key: &str, mods: u8) -> bool {
    let key = key.to_lowercase();
    let (main, shift) = (mods & (2 | 4) != 0, mods & 8 != 0);
    matches!(key.as_str(), "c" | "x" | "v" | "insert") && main || matches!(key.as_str(), "insert" | "delete") && shift
}

pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base.chars().map(|c| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c }).take(120).collect();
    let clean = clean.trim_matches(['.', ' ']);
    if clean.is_empty() { "file".into() } else { clean.into() }
}

pub fn named(key: &str) -> Option<(&'static str, &'static str, u32, &'static str)> {
    Some(match key {
        "enter" => ("Enter", "Enter", 13, "\r"),
        "backspace" => ("Backspace", "Backspace", 8, ""),
        "tab" => ("Tab", "Tab", 9, ""),
        "escape" => ("Escape", "Escape", 27, ""),
        "space" => (" ", "Space", 32, " "),
        "delete" => ("Delete", "Delete", 46, ""),
        "left" => ("ArrowLeft", "ArrowLeft", 37, ""),
        "up" => ("ArrowUp", "ArrowUp", 38, ""),
        "right" => ("ArrowRight", "ArrowRight", 39, ""),
        "down" => ("ArrowDown", "ArrowDown", 40, ""),
        "home" => ("Home", "Home", 36, ""),
        "end" => ("End", "End", 35, ""),
        "pageup" => ("PageUp", "PageUp", 33, ""),
        "pagedown" => ("PageDown", "PageDown", 34, ""),
        _ => return None,
    })
}

pub fn key_event(kind: &str, key: &str, text: &str, mods: u8) -> Value {
    if let Some((name, code, vk, typed)) = named(key) {
        return json!({ "type": kind, "key": name, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods, "text": if kind == "keyDown" { typed } else { "" } });
    }
    let first = key.chars().next().filter(|c| key.chars().count() == 1 && c.is_ascii_alphanumeric());
    let vk = first.map_or(0, |c| c.to_ascii_uppercase() as u32);
    let code = first.map_or(String::new(), |c| if c.is_ascii_digit() { format!("Digit{c}") } else { format!("Key{}", c.to_ascii_uppercase()) });
    let name = if text.is_empty() { key } else { text };
    json!({ "type": kind, "key": name, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods, "text": if kind == "keyDown" { text } else { "" } })
}

pub fn button_name(b: Button) -> &'static str {
    match b {
        Button::Left => "left",
        Button::Middle => "middle",
        Button::Right => "right",
    }
}

pub fn commands(at: (f64, f64), held: Option<Button>, action: &Action) -> Vec<(&'static str, Value)> {
    let mouse = |kind: &str, b: Button, clicks: u8, mods: u8| {
        vec![("Input.dispatchMouseEvent", json!({ "type": kind, "x": at.0, "y": at.1, "button": button_name(b), "clickCount": clicks, "modifiers": mods, "pointerType": "mouse" }))]
    };
    match action {
        Action::Down { button, clicks, mods } => mouse("mousePressed", *button, *clicks, *mods),
        Action::Up { button, clicks, mods } => mouse("mouseReleased", *button, *clicks, *mods),
        Action::Wheel { dx, dy, mods } => {
            vec![("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": at.0, "y": at.1, "deltaX": dx, "deltaY": dy, "modifiers": mods, "button": held.map_or("none", button_name) }))]
        }
        Action::KeyDown { key, mods, .. } if clipboard_key(key, *mods) => vec![],
        Action::KeyDown { key, text, mods } => {
            let kind = if text.is_empty() && !matches!(key.as_str(), "enter" | "space") { "rawKeyDown" } else { "keyDown" };
            vec![("Input.dispatchKeyEvent", key_event(kind, key, text, *mods))]
        }
        Action::KeyUp { key, mods } => vec![("Input.dispatchKeyEvent", key_event("keyUp", key, "", *mods))],
        // A page may never open anything but the web, whoever asks.
        Action::Goto(url) => si::address(url).filter(|u| u == url).map(|url| ("Page.navigate", json!({ "url": url }))).into_iter().collect(),
        Action::Back => vec![("Runtime.evaluate", json!({ "expression": "history.back()" }))],
        Action::Forward => vec![("Runtime.evaluate", json!({ "expression": "history.forward()" }))],
        Action::Reload => vec![("Page.reload", json!({}))],
        _ => vec![],
    }
}

pub struct Driver {
    pub size: (u32, u32),
    pub turn: Turn,
    pub drag: Option<Value>,
    pub at: (f64, f64),
    pub hover: Option<(f64, f64)>,
    pub mover: Option<u32>,
    pub acted: Option<(u32, Instant)>,
    pub joiner: Joiner,
    pub blobs: Vec<(u32, Blob, Vec<u8>)>,
    pub asked: Vec<(u32, Action)>,
    pub quiet: Option<Instant>,
    menu_for: Option<(u32, Instant)>,
}

impl Driver {
    pub fn new(size: (u32, u32)) -> Driver {
        Driver { size, turn: Turn::default(), drag: None, at: (0.0, 0.0), hover: None, mover: None, acted: None, joiner: Joiner::default(), blobs: vec![], asked: vec![], quiet: None, menu_for: None }
    }

    // A link opened with ctrl or the middle button stays behind the tab that is shown.
    pub fn quiet_click(&self) -> bool {
        self.quiet.is_some_and(|t| t.elapsed() < Duration::from_secs(1))
    }

    // One menu for each right click, to whoever clicked, so a page can't open them on its own.
    pub fn menu_for(&mut self) -> Option<u32> {
        self.menu_for.take().filter(|(_, at)| at.elapsed() < Duration::from_secs(2)).map(|(who, _)| who)
    }

    pub fn let_go(&mut self) -> Vec<(&'static str, Value)> {
        let undo = self.turn.let_go();
        self.release(&undo)
    }

    pub fn place(&self, at: (u16, u16)) -> (f64, f64) {
        (f64::from(at.0) / 65535.0 * f64::from(self.size.0 - 1), f64::from(at.1) / 65535.0 * f64::from(self.size.1 - 1))
    }

    pub fn take(&mut self, event: HostEvent, now: Instant) -> Vec<(&'static str, Value)> {
        match event {
            HostEvent::Move { who, at } => {
                if self.turn.moved(who, now) {
                    self.at = self.place(at);
                    (self.hover, self.mover) = (Some(self.at), Some(who));
                }
                vec![]
            }
            HostEvent::Act { who, at, action } => {
                if !self.turn.allow(who, &action, now) {
                    return vec![];
                }
                match &action {
                    Action::Down { .. } | Action::KeyDown { .. } => {
                        self.acted = Some((who, now));
                        if matches!(action, Action::Down { button: Button::Right, .. }) {
                            self.menu_for = Some((who, now));
                        }
                    }
                    Action::Copy { .. } | Action::Open(_) | Action::NewTab | Action::CloseTab(_) | Action::ShowTab(_) | Action::MoveTab { .. } | Action::MuteTab { .. } | Action::Tab { .. } | Action::ClearData | Action::Quality(_) | Action::Look(_) | Action::Wish(_) => self.asked.push((who, action.clone())),
                    Action::Up { button, mods, .. } => self.quiet = (*button == Button::Middle || mods & 2 != 0).then_some(now),
                    Action::Part { what, last, bytes } => {
                        if let Some(whole) = self.joiner.take(who, *what, *last, bytes) {
                            if self.turn.types(who, now) {
                                self.blobs.push((who, *what, whole));
                            }
                        }
                    }
                    _ => {}
                }
                let mut out = vec![];
                if action.is_pointer() {
                    self.at = self.place(at);
                    (self.hover, self.mover) = (Some(self.at), Some(who));
                    out.extend(self.flush());
                }
                if matches!(action, Action::Up { .. }) {
                    out.extend(self.drag_event("drop"));
                    self.drag = None;
                }
                out.extend(commands(self.at, self.held(), &action));
                out
            }
            HostEvent::Heard { .. } => vec![],
            HostEvent::Left(who) => {
                self.joiner.forget(who);
                self.blobs.retain(|(w, ..)| *w != who);
                self.acted.take_if(|(w, _)| *w == who);
                let undo = self.turn.left(who);
                let mut out = self.release(&undo);
                if self.mover.take_if(|m| *m == who).is_some() {
                    self.hover = Some((-1.0, -1.0));
                    out.extend(self.flush());
                }
                out
            }
        }
    }

    pub fn held(&self) -> Option<Button> {
        self.turn.held().first().copied()
    }

    pub fn release(&mut self, undo: &[Action]) -> Vec<(&'static str, Value)> {
        if undo.iter().any(|a| matches!(a, Action::Up { .. })) {
            self.drag = None;
        }
        undo.iter().flat_map(|a| commands(self.at, None, a)).collect()
    }

    pub fn abandoned(&mut self, now: Instant) -> Vec<(&'static str, Value)> {
        let undo = self.turn.abandoned(now);
        self.release(&undo)
    }

    pub fn drag_event(&self, kind: &str) -> Option<(&'static str, Value)> {
        let data = self.drag.as_ref()?;
        Some(("Input.dispatchDragEvent", json!({ "type": kind, "x": self.at.0, "y": self.at.1, "data": data })))
    }

    pub fn flush(&mut self) -> Option<(&'static str, Value)> {
        let (x, y) = self.hover.take()?;
        if self.drag.is_some() {
            return self.drag_event("dragOver");
        }
        let button = self.held().map_or("none", button_name);
        let buttons = self.turn.held().iter().fold(0, |all, b| {
            all | match b {
                Button::Left => 1,
                Button::Right => 2,
                Button::Middle => 4,
            }
        });
        Some(("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y, "button": button, "buttons": buttons, "pointerType": "mouse" })))
    }
}

pub struct Tab {
    pub id: u32,
    pub target: String,
    pub session: String,
    pub url: String,
    pub title: String,
    pub icon: Vec<u8>,
    pub playing: bool,
    pub muted: bool,
    // Whoever brought it to the front last.
    pub by: u32,
    pub group: u32,
    // Who has it open, by their name on this server.
    pub open: BTreeSet<String>,
    // When somebody last looked at it or heard it.
    pub used: std::time::Instant,
    // It has no page yet, and one is on its way.
    pub waking: bool,
    // The page itself is on its way, and not only something in it.
    pub loading: bool,
    pub zoom: u16,
    // How tall the page is laid out so it fills their windows, for a page of 1920 wide. 0 for the usual.
    pub tall: u32,
    // The address that's in the history already.
    pub noted: String,
}

impl Tab {
    pub fn new(id: u32) -> Tab {
        Tab { id, target: String::new(), session: String::new(), url: String::new(), title: String::new(), icon: vec![], playing: false, muted: false, by: 0, group: 0, open: BTreeSet::new(), used: std::time::Instant::now(), waking: false, loading: false, zoom: 100, tall: 0, noted: String::new() }
    }
}

#[derive(Default)]
pub struct Tabs {
    pub all: Vec<Tab>,
    pub shown: u32,
    pub made: u32,
    // Who has the pointer, which of POINTERS it is, and the link it's on.
    pub over: (u32, u8, String),
    // The addresses of closed tabs, the last one last.
    pub closed: Vec<String>,
    pub figures: crate::control::Figures,
    // The last thing a page couldn't fetch, and how many so far.
    pub trouble: (u32, String),
    next_icon: usize,
    pub owner: Option<String>,
    pub groups: Vec<crate::groups::Shelf>,
    pub groups_made: u32,
    pub kept: Vec<crate::groups::Kept>,
    // The tab the owner looked at last.
    pub last: u32,
    pub marks: Vec<(String, String, Vec<u8>)>,
    // Address, title, icon, when, and how many times.
    pub past: std::collections::VecDeque<(String, String, Vec<u8>, i64, u32)>,
    pub only_marks: bool,
}

impl Tabs {
    pub fn shown(&self) -> Option<&Tab> {
        self.all.iter().find(|t| t.id == self.shown)
    }

    pub fn by_target(&mut self, target: &Value) -> Option<&mut Tab> {
        self.all.iter_mut().find(|t| !t.asleep() && *target == t.target.as_str())
    }

    pub fn open(&mut self, target: &str, session: &str, last: bool) -> u32 {
        self.made += 1;
        let at = if last { self.all.len() } else { self.all.iter().position(|t| t.id == self.shown).map_or(self.all.len(), |i| i + 1) };
        self.all.insert(at, Tab { target: target.into(), session: session.into(), ..Tab::new(self.made) });
        self.made
    }

    pub fn close(&mut self, session: &str) -> Option<u32> {
        let at = self.all.iter().position(|t| t.session == session)?;
        let gone = self.all.remove(at);
        if si::address(&gone.url).is_some_and(|u| u == gone.url) {
            self.closed.push(gone.url.clone());
            self.closed.drain(..self.closed.len().saturating_sub(MAX_CLOSED));
        }
        let next = self.all[at..].iter().chain(self.all[..at].iter().rev()).find(|t| !t.asleep()).map(|t| t.id)?;
        (gone.id == self.shown).then_some(next)
    }

    pub fn put(&mut self, id: u32, to: usize) {
        if let Some(from) = self.all.iter().position(|t| t.id == id) {
            let tab = self.all.remove(from);
            self.all.insert(to.min(self.all.len()), tab);
        }
    }

    // Returns whether anything looks different.
    pub fn wear(&mut self, looks: &[Look]) -> bool {
        let mut new = false;
        for l in looks {
            let Some(t) = self.all.iter_mut().find(|t| t.target == l.target).filter(|t| (&t.icon, t.playing) != (&l.icon, l.playing)) else { continue };
            (t.icon, t.playing, new) = (l.icon.clone(), l.playing, true);
        }
        new
    }

    // A few pieces at a time, round and round, so whoever comes later gets every icon too.
    pub fn icon_pieces(&mut self, n: usize) -> Vec<Vec<u8>> {
        let mut icons: Vec<&Vec<u8>> = self.all.iter().map(|t| &t.icon).collect();
        icons.sort();
        icons.dedup();
        let all: Vec<Vec<u8>> = icons.into_iter().flat_map(|i| browser_icons::pieces(i)).collect();
        let from = self.next_icon;
        self.next_icon = (from + n) % all.len().max(1);
        (0..n.min(all.len())).map(|i| all[(from + i) % all.len()].clone()).collect()
    }

    pub fn next_to(&self, id: u32) -> Option<u32> {
        let at = self.all.iter().position(|t| t.id == id)?;
        self.all.get(at + 1).or(at.checked_sub(1).and_then(|i| self.all.get(i))).map(|t| t.id)
    }

    // `at` is who looks at which tab on their own.
    pub fn datagram(&self, quality: Quality, at: &HashMap<u32, u32>) -> Vec<u8> {
        let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
        let title = |t: &Tab, n: usize| if t.url.starts_with("about:") || t.url.starts_with("data:") { String::new() } else { cut(&t.title, n) };
        let url = self.shown().map(|t| t.url.as_str()).filter(|u| !u.starts_with("about:") && !u.starts_with("data:")).unwrap_or_default();
        let mut looks: Vec<(u32, u32)> = at.iter().map(|(w, t)| (*w, *t)).collect();
        looks.sort_unstable();
        let body = |n: usize| json!({ "url": cut(url, 160), "at": self.shown, "looks": looks, "quality": quality as u8, "stats": self.figures.list(), "trouble": [self.trouble.0, cut(&self.trouble.1, 60)], "over": [self.over.0, self.over.1, cut(&self.over.2, 100)], "tabs": self.all.iter().map(|t| json!([t.id, title(t, n), if t.icon.is_empty() { 0 } else { browser_icons::key_of(&t.icon) }, u8::from(t.playing), t.by, u8::from(t.muted)])).collect::<Vec<_>>() }).to_string();
        let body = [32, 16, 8, 0].into_iter().map(body).find(|b| b.len() <= si::MAX_PAYLOAD).unwrap_or_default();
        si::write(Head { kind: si::STATE, track: TRACK, to: 0, seq: 0, x: 0, y: 0 }, body.as_bytes())
    }
}

pub fn saved_tabs(text: &str, else_open: &str) -> (VecDeque<String>, usize) {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let tabs: VecDeque<String> = v["tabs"].as_array().into_iter().flatten().filter_map(|u| si::address(u.as_str()?)).take(MAX_TABS).collect();
    if tabs.is_empty() {
        return (VecDeque::from([else_open.to_string()]), 0);
    }
    let front = (v["front"].as_u64().unwrap_or(0) as usize).min(tabs.len() - 1);
    (tabs, front)
}

// Chromium's own line about something that didn't load, as the site and the reason. Never the address, which can hold a sign-in.
pub fn trouble_of(entry: &Value) -> Option<String> {
    let text = entry["text"].as_str().filter(|_| entry["source"] == "network" && entry["level"] == "error")?;
    let reason = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').find(|w| w.starts_with("ERR_") || w.len() == 3 && w.bytes().all(|b| b.is_ascii_digit()))?;
    let site = entry["url"].as_str()?.split('/').nth(2)?.split(['@', ':']).next()?;
    Some(format!("{site} {reason}"))
}

pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://").filter(|(s, _)| matches!(*s, "http" | "https"))?;
    Some(format!("{scheme}://{}", rest.split(['/', '?', '#']).next().filter(|h| !h.is_empty())?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driver() -> Driver {
        Driver::new((2560, 1440))
    }

    #[test]
    fn clipboard_keys_never_reach_this_computers_clipboard() {
        let sent = |key: &str, mods: u8| commands((0.0, 0.0), None, &Action::KeyDown { key: key.into(), text: String::new(), mods }).len();
        assert_eq!((sent("v", 2), sent("c", 4), sent("v", 10), sent("insert", 8), sent("delete", 8), sent("x", 2)), (0, 0, 0, 0, 0, 0));
        assert_eq!((sent("V", 2), sent("C", 2), sent("X", 4), sent("INSERT", 8)), (0, 0, 0, 0));
        assert_eq!((sent("v", 0), sent("a", 2), sent("delete", 0)), (1, 1, 1));
    }

    #[test]
    fn a_file_name_cannot_leave_its_folder() {
        assert_eq!(safe_name("../../a.png"), "a.png");
        assert_eq!(safe_name("C:\\x\\b.txt"), "b.txt");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("a:b.txt"), "a_b.txt");
    }

    #[test]
    fn a_click_moves_there_first() {
        let mut d = driver();
        let down = Action::Down { button: Button::Left, clicks: 1, mods: 0 };
        let out = d.take(HostEvent::Act { who: 1, at: (65535, 0), action: down }, Instant::now());
        assert_eq!(out.iter().map(|c| c.1["type"].as_str().unwrap()).collect::<Vec<_>>(), ["mouseMoved", "mousePressed"]);
        assert_eq!((out[1].1["x"].as_f64(), out[1].1["y"].as_f64()), (Some(2559.0), Some(0.0)));
        assert!(d.take(HostEvent::Move { who: 2, at: (0, 0) }, Instant::now()).is_empty() && d.flush().is_none());
        d.take(HostEvent::Move { who: 1, at: (0, 0) }, Instant::now());
        assert_eq!(d.flush().unwrap().1["buttons"], 1);
    }

    #[test]
    fn whoever_leaves_mid_drag_lets_go() {
        let mut d = driver();
        d.take(HostEvent::Act { who: 1, at: (0, 0), action: Action::Down { button: Button::Left, clicks: 1, mods: 0 } }, Instant::now());
        let out = d.take(HostEvent::Left(1), Instant::now());
        assert_eq!((out[0].1["type"].as_str(), out[1].1["type"].as_str(), out[1].1["x"].as_f64()), (Some("mouseReleased"), Some("mouseMoved"), Some(-1.0)), "nor does the page keep hovering where they were");
        d.take(HostEvent::Move { who: 2, at: (0, 0) }, Instant::now());
        assert_eq!(d.flush().unwrap().1["buttons"], 0);
    }

    #[test]
    fn a_menu_goes_once_to_whoever_right_clicked() {
        let mut d = Driver::new((100, 100));
        let now = Instant::now();
        assert_eq!(d.menu_for(), None);
        d.take(HostEvent::Act { who: 4, at: (0, 0), action: Action::Down { button: Button::Right, clicks: 1, mods: 0 } }, now);
        assert_eq!((d.menu_for(), d.menu_for()), (Some(4), None));
    }

    #[test]
    fn only_web_addresses_are_opened() {
        let go = |u: &str| commands((0.0, 0.0), None, &Action::Goto(u.into())).len();
        assert_eq!(go("https://example.com"), 1);
        assert_eq!((go("file:///c:/"), go("chrome://settings"), go("javascript:alert(1)"), go("edge://version")), (0, 0, 0, 0));
    }

    #[test]
    fn letters_and_named_keys_reach_the_page() {
        let a = key_event("keyDown", "a", "a", 0);
        assert_eq!((a["key"].as_str(), a["code"].as_str(), a["windowsVirtualKeyCode"].as_u64()), (Some("a"), Some("KeyA"), Some(65)));
        assert_eq!(key_event("keyDown", "enter", "", 0)["text"], "\r");
        assert_eq!(key_event("keyDown", "å", "å", 0)["text"], "å");
    }

    #[test]
    fn closing_the_shown_tab_shows_its_neighbour() {
        let mut tabs = Tabs::default();
        tabs.shown = tabs.open("a", "sa", false);
        let b = tabs.open("b", "sb", false);
        let c = tabs.open("c", "sc", false);
        assert_eq!(tabs.all.iter().map(|t| t.id).collect::<Vec<_>>(), [1, c, b]);
        tabs.put(b, 0);
        tabs.put(1, 99);
        assert_eq!(tabs.all.iter().map(|t| t.id).collect::<Vec<_>>(), [b, c, 1]);
        (tabs.put(1, 0), tabs.put(b, 2), tabs.put(77, 0));
        assert_eq!(tabs.close("sb"), None);
        assert_eq!(tabs.close("sa"), Some(c));
        assert_eq!(tabs.close("sc"), None);
    }

    #[test]
    fn closed_tabs_are_kept_in_order_without_the_empty_ones() {
        let mut tabs = Tabs::default();
        for (i, url) in ["https://a.no/", "about:blank", "https://b.no/"].iter().enumerate() {
            tabs.open(&i.to_string(), &i.to_string(), true);
            tabs.all[i].url = url.to_string();
        }
        for s in ["2", "1", "0"] {
            tabs.close(s);
        }
        assert_eq!(tabs.closed, ["https://b.no/", "https://a.no/"]);
    }

    #[test]
    fn a_full_strip_of_tabs_still_fits_one_packet() {
        let mut tabs = Tabs::default();
        for i in 0..MAX_TABS {
            tabs.shown = tabs.open(&i.to_string(), &i.to_string(), false);
        }
        for t in &mut tabs.all {
            (t.url, t.title) = (format!("https://example.com/{}", "ø".repeat(300)), "映".repeat(90));
        }
        let b = tabs.datagram(Quality::Auto, &HashMap::new());
        let (_, body) = si::parse(&b).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(body).unwrap()["tabs"].as_array().unwrap().len(), MAX_TABS);
    }

    #[test]
    fn saved_tabs_come_back_and_bad_ones_do_not() {
        let (tabs, front) = saved_tabs(r#"{"front":7,"tabs":["https://a.example/","file:///c:/x","https://b.example/"]}"#, "about:blank");
        assert_eq!((tabs.iter().map(String::as_str).collect::<Vec<_>>(), front), (vec!["https://a.example/", "https://b.example/"], 1));
        assert_eq!(saved_tabs("", "https://start.example/").0, ["https://start.example/"]);
    }

    #[test]
    fn a_failed_request_is_told_without_its_address() {
        let entry = |text: &str, level: &str| json!({ "source": "network", "level": level, "text": text, "url": "https://video.example/play?key=secret" });
        assert_eq!(trouble_of(&entry("Failed to load resource: the server responded with a status of 403 ()", "error")), Some("video.example 403".into()));
        assert_eq!(trouble_of(&entry("Failed to load resource: net::ERR_TIMED_OUT", "error")), Some("video.example ERR_TIMED_OUT".into()));
        assert_eq!(trouble_of(&entry("Something slow", "warning")), None);
    }

    #[test]
    fn site_data_is_kept_by_origin() {
        assert_eq!(origin_of("https://a.example:8443/x?y#z").as_deref(), Some("https://a.example:8443"));
        assert_eq!((origin_of("about:blank"), origin_of("data:text/html,x")), (None, None));
    }

    #[test]
    fn tabs_wear_their_icons_and_send_each_one_round() {
        let mut tabs = Tabs::default();
        tabs.shown = tabs.open("a", "sa", false);
        tabs.open("b", "sb", false);
        let looks = [Look { target: "a".into(), icon: vec![1; 1500], playing: true }, Look { target: "b".into(), icon: vec![2; 10], playing: false }, Look { target: "gone".into(), ..Default::default() }];
        assert!(tabs.wear(&looks) && !tabs.wear(&looks));
        let mut icons = browser_icons::Icons::default();
        let whole: usize = (0..3).flat_map(|_| tabs.icon_pieces(1)).filter(|b| si::parse(b).is_some_and(|(h, body)| icons.take(&h, body))).count();
        assert_eq!(whole, 2);
        let b = tabs.datagram(Quality::Auto, &HashMap::new());
        let v: Value = serde_json::from_slice(si::parse(&b).unwrap().1).unwrap();
        assert_eq!((&v["tabs"][0][3], icons.get(v["tabs"][0][2].as_u64().unwrap() as u16)), (&json!(1), Some(&[1u8; 1500][..])));
        assert!(Tabs::default().icon_pieces(2).is_empty());
    }
}
