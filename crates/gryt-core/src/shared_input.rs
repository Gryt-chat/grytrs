use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::channel_browser::Can;

pub const VERSION: u8 = 4;
pub const HEADER: usize = crate::video_wire::HEADER;
pub const MAX_PAYLOAD: usize = 1100;

pub const MOVE: u8 = 1;
pub const EVENT: u8 = 2;
pub const ACK: u8 = 3;
pub const STATE: u8 = 4;

pub const MOVE_EVERY: Duration = Duration::from_micros(7_800);
const RESEND_AFTER: Duration = Duration::from_millis(40);
const MAX_PENDING: usize = 256;
const MAX_PENDING_WHEEL: usize = 32;
const MAX_KEY: usize = 32;
const MAX_KEYS_HELD: usize = 16;
const PART: usize = 1_000;
pub const MAX_BLOB: usize = 100 * PART;
const MAX_HELD_BACK: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub kind: u8,
    pub track: u8,
    pub to: u32,
    pub seq: u32,
    pub x: u16,
    pub y: u16,
}

pub fn write(h: Head, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(HEADER + payload.len());
    b.extend_from_slice(&[VERSION, h.kind, h.track, 0]);
    b.extend_from_slice(&h.to.to_be_bytes());
    b.extend_from_slice(&h.seq.to_be_bytes());
    b.extend_from_slice(&h.x.to_be_bytes());
    b.extend_from_slice(&h.y.to_be_bytes());
    b.extend_from_slice(payload);
    b
}

pub fn parse(b: &[u8]) -> Option<(Head, &[u8])> {
    if b.len() < HEADER || b.len() > HEADER + MAX_PAYLOAD || b[0] != VERSION || !(MOVE..=STATE).contains(&b[1]) {
        return None;
    }
    let long = |at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let short = |at: usize| u16::from_be_bytes([b[at], b[at + 1]]);
    Some((Head { kind: b[1], track: b[2], to: long(4), seq: long(8), x: short(12), y: short(14) }, &b[HEADER..]))
}

// The pointers a page can ask for, by their CSS names. State carries the place in this list, so new ones go last.
pub const POINTERS: [&str; 15] = ["default", "pointer", "text", "grab", "grabbing", "crosshair", "move", "not-allowed", "ew-resize", "ns-resize", "nesw-resize", "nwse-resize", "col-resize", "row-resize", "zoom-in"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Blob {
    Copied,
    Pasted,
    Files,
    Note,
    // What was under a right click, as JSON.
    Menu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Down { button: Button, clicks: u8, mods: u8 },
    Up { button: Button, clicks: u8, mods: u8 },
    Wheel { dx: i16, dy: i16, mods: u8 },
    KeyDown { key: String, text: String, mods: u8 },
    KeyUp { key: String, mods: u8 },
    Goto(String),
    // In a tab of its own, behind the one that's shown.
    Open(String),
    Back,
    Forward,
    Reload,
    Copy { cut: bool },
    NewTab,
    CloseTab(u32),
    ShowTab(u32),
    // The tab's new place, counted from the left.
    MoveTab { id: u32, to: u8 },
    // For everyone in the browser.
    MuteTab { id: u32, on: bool },
    // Reopening brings back the tab that was closed last, whichever one it was asked on.
    Tab { id: u32, ask: TabAsk },
    ClearData,
    Quality(Quality),
    // Where on the page this person has scrolled to, in its own pixels.
    Place { x: u32, y: u32 },
    // How far a box in the page was scrolled, by Chromium's number for it.
    Box { id: i64, x: u32, y: u32 },
    // How tall a page 1920 wide has to be to fill this person's window.
    Tall(u16),
    // The tab this person looks at, on their own. None is whichever the picture shows.
    Look(u32),
    Wish(crate::tab_book::Wish),
    Choose { id: u32, multiple: bool },
    Part { what: Blob, last: bool, bytes: Vec<u8> },
}

impl Action {
    // What somebody has to be allowed for this. Nothing for what only changes their own view.
    pub fn needs(&self) -> Can {
        use crate::tab_book::Wish;
        match self {
            Action::ShowTab(_) | Action::Look(_) | Action::Place { .. } | Action::Tall(_) => Can(0),
            Action::Goto(_) | Action::Back | Action::Forward | Action::Reload | Action::Tab { ask: TabAsk::Reload, .. } => Can::GO,
            Action::NewTab | Action::Open(_) | Action::CloseTab(_) | Action::MoveTab { .. } | Action::Tab { ask: TabAsk::Duplicate | TabAsk::Reopen, .. } => Can::TABS,
            Action::Wish(Wish::Zoom { .. }) => Can::USE,
            Action::Wish(Wish::Mark(_) | Wish::Unmark(_) | Wish::Keep { .. } | Wish::OnlyMarks(_)) => Can::FAVORITES,
            Action::ClearData | Action::Wish(Wish::ClearPast | Wish::Drop(_)) => Can::CLEAR,
            Action::Wish(_) => Can::TABS,
            _ => Can::USE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAsk {
    Reload,
    Duplicate,
    CopyLink,
    Reopen,
}

impl TabAsk {
    const ALL: [TabAsk; 4] = [TabAsk::Reload, TabAsk::Duplicate, TabAsk::CopyLink, TabAsk::Reopen];
}

// Sharp sends fewer pictures so each one is better. Smooth never drops any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    #[default]
    Auto,
    Sharp,
    Smooth,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Auto, Quality::Sharp, Quality::Smooth];

    pub fn from_byte(b: u8) -> Option<Quality> {
        Quality::ALL.get(b as usize).copied()
    }
}

impl Button {
    fn from_byte(b: u8) -> Option<Button> {
        [Button::Left, Button::Middle, Button::Right].get(b as usize).copied()
    }
}

impl Action {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Action::Down { button, clicks, mods } => vec![1, *button as u8, *clicks, *mods],
            Action::Up { button, clicks, mods } => vec![2, *button as u8, *clicks, *mods],
            Action::Wheel { dx, dy, mods } => {
                let ([a, b], [c, d]) = (dx.to_be_bytes(), dy.to_be_bytes());
                vec![3, a, b, c, d, *mods]
            }
            Action::KeyDown { key, text, mods } => {
                let mut out = vec![4, *mods];
                out.extend_from_slice(key.as_bytes());
                out.push(0);
                out.extend_from_slice(text.as_bytes());
                out
            }
            Action::KeyUp { key, mods } => [&[5, *mods], key.as_bytes()].concat(),
            Action::Goto(url) => [&[6], url.as_bytes()].concat(),
            Action::Open(url) => [&[19], url.as_bytes()].concat(),
            Action::Back => vec![7],
            Action::Forward => vec![8],
            Action::Reload => vec![9],
            Action::Copy { cut } => vec![10, *cut as u8],
            Action::NewTab => vec![13],
            Action::CloseTab(id) => [&[14], &id.to_be_bytes()[..]].concat(),
            Action::ShowTab(id) => [&[15], &id.to_be_bytes()[..]].concat(),
            Action::MoveTab { id, to } => [&[20], &id.to_be_bytes()[..], &[*to]].concat(),
            Action::MuteTab { id, on } => [&[21], &id.to_be_bytes()[..], &[u8::from(*on)]].concat(),
            Action::Tab { id, ask } => [&[22], &id.to_be_bytes()[..], &[*ask as u8]].concat(),
            Action::ClearData => vec![16],
            Action::Quality(q) => vec![18, *q as u8],
            Action::Look(id) => [&[24], &id.to_be_bytes()[..]].concat(),
            Action::Tall(h) => [&[26], &h.to_be_bytes()[..]].concat(),
            Action::Wish(w) => [&[25], &serde_json::to_vec(w).unwrap_or_default()[..]].concat(),
            Action::Box { id, x, y } => [&[27], &id.to_be_bytes()[..], &x.to_be_bytes(), &y.to_be_bytes()].concat(),
            Action::Place { x, y } => [&[23], &x.to_be_bytes()[..], &y.to_be_bytes()].concat(),
            Action::Choose { id, multiple } => [&[11, *multiple as u8], &id.to_be_bytes()[..]].concat(),
            Action::Part { what, last, bytes } => [&[12, *what as u8, *last as u8], &bytes[..]].concat(),
        }
    }

    fn is_momentary(&self) -> bool {
        matches!(self, Action::Down { .. } | Action::Up { .. } | Action::Wheel { .. } | Action::KeyDown { .. } | Action::KeyUp { .. } | Action::Copy { .. } | Action::Part { .. })
    }

    pub fn decode(b: &[u8]) -> Option<Action> {
        let text = |b: &[u8]| std::str::from_utf8(b).ok().map(str::to_string);
        Some(match *b {
            [1, button, clicks, mods] => Action::Down { button: Button::from_byte(button)?, clicks, mods },
            [2, button, clicks, mods] => Action::Up { button: Button::from_byte(button)?, clicks, mods },
            [3, a, b, c, d, mods] => Action::Wheel { dx: i16::from_be_bytes([a, b]), dy: i16::from_be_bytes([c, d]), mods },
            [4, mods, ref rest @ ..] => {
                let cut = rest.iter().position(|b| *b == 0)?;
                Action::KeyDown { key: text(&rest[..cut])?, text: text(&rest[cut + 1..])?, mods }
            }
            [5, mods, ref key @ ..] => Action::KeyUp { key: text(key)?, mods },
            [6, ref url @ ..] => Action::Goto(text(url)?),
            [19, ref url @ ..] => Action::Open(text(url)?),
            [7] => Action::Back,
            [8] => Action::Forward,
            [9] => Action::Reload,
            [13] => Action::NewTab,
            [14, a, b, c, d] => Action::CloseTab(u32::from_be_bytes([a, b, c, d])),
            [15, a, b, c, d] => Action::ShowTab(u32::from_be_bytes([a, b, c, d])),
            [20, a, b, c, d, to] => Action::MoveTab { id: u32::from_be_bytes([a, b, c, d]), to },
            [21, a, b, c, d, on] => Action::MuteTab { id: u32::from_be_bytes([a, b, c, d]), on: on != 0 },
            [22, a, b, c, d, ask] => Action::Tab { id: u32::from_be_bytes([a, b, c, d]), ask: *TabAsk::ALL.get(ask as usize)? },
            [16] => Action::ClearData,
            [18, q] => Action::Quality(Quality::from_byte(q)?),
            [24, a, b, c, d] => Action::Look(u32::from_be_bytes([a, b, c, d])),
            [26, a, b] => Action::Tall(u16::from_be_bytes([a, b])),
            [25, ref wish @ ..] => Action::Wish(serde_json::from_slice(wish).ok()?),
            [27, ref rest @ ..] if rest.len() == 16 => {
                let n = |i: usize| u32::from_be_bytes([rest[i], rest[i + 1], rest[i + 2], rest[i + 3]]);
                Action::Box { id: i64::from(n(0)) << 32 | i64::from(n(4)), x: n(8), y: n(12) }
            }
            [23, a, b, c, d, e, f, g, h] => Action::Place { x: u32::from_be_bytes([a, b, c, d]), y: u32::from_be_bytes([e, f, g, h]) },
            [10, cut] => Action::Copy { cut: cut != 0 },
            [11, multiple, a, b, c, d] => Action::Choose { id: u32::from_be_bytes([a, b, c, d]), multiple: multiple != 0 },
            [12, what, last, ref bytes @ ..] => Action::Part { what: *[Blob::Copied, Blob::Pasted, Blob::Files, Blob::Note, Blob::Menu].get(what as usize)?, last: last != 0, bytes: bytes.to_vec() },
            _ => return None,
        })
    }

    pub fn is_pointer(&self) -> bool {
        matches!(self, Action::Down { .. } | Action::Up { .. } | Action::Wheel { .. })
    }
}

#[derive(Default)]
pub struct Outbox {
    seq: u32,
    pending: VecDeque<(u32, Vec<u8>, Instant)>,
}

impl Outbox {
    pub fn push(&mut self, to: u32, track: u8, at: (u16, u16), action: &Action, now: Instant) -> Option<Vec<u8>> {
        let body = action.encode();
        let room = match action {
            Action::Wheel { .. } => MAX_PENDING_WHEEL,
            Action::Up { .. } | Action::KeyUp { .. } => MAX_PENDING + 8,
            _ => MAX_PENDING,
        };
        if self.pending.len() >= room || body.len() > MAX_PAYLOAD {
            return None;
        }
        self.seq += 1;
        let b = write(Head { kind: EVENT, track, to, seq: self.seq, x: at.0, y: at.1 }, &body);
        self.pending.push_back((self.seq, b.clone(), now));
        Some(b)
    }

    pub fn push_blob(&mut self, to: u32, track: u8, what: Blob, bytes: &[u8], now: Instant) -> bool {
        let parts = bytes.len().div_ceil(PART).max(1);
        if bytes.len() > MAX_BLOB || self.pending.len() + parts > MAX_PENDING {
            return false;
        }
        let overdue = now.checked_sub(RESEND_AFTER).unwrap_or(now);
        for i in 0..parts {
            let part = &bytes[i * PART..bytes.len().min((i + 1) * PART)];
            self.push(to, track, (0, 0), &Action::Part { what, last: i + 1 == parts, bytes: part.to_vec() }, overdue);
        }
        true
    }

    pub fn acked(&mut self, through: u32) {
        while self.pending.front().is_some_and(|(seq, ..)| *seq <= through) {
            self.pending.pop_front();
        }
    }

    // What's still to be done, counted from the start for a browser that sees somebody new. An old click or key would land on something else.
    pub fn again(self) -> Outbox {
        let mut out = Outbox::default();
        for (_, b, sent) in self.pending {
            let Some((head, body)) = parse(&b) else { continue };
            if Action::decode(body).is_none_or(|a| a.is_momentary()) {
                continue;
            }
            out.seq += 1;
            out.pending.push_back((out.seq, write(Head { seq: out.seq, ..head }, body), sent));
        }
        out
    }

    pub fn last(&self) -> u32 {
        self.seq
    }

    pub fn waiting(&self) -> usize {
        self.pending.len()
    }

    pub fn due(&mut self, now: Instant) -> Vec<Vec<u8>> {
        let mut out = vec![];
        for (_, b, sent) in self.pending.iter_mut().take(16) {
            if now.saturating_duration_since(*sent) >= RESEND_AFTER {
                *sent = now;
                out.push(b.clone());
            }
        }
        out
    }
}

#[derive(Default)]
pub struct Joiner(HashMap<(u32, Blob), Vec<u8>>);

impl Joiner {
    pub fn take(&mut self, who: u32, what: Blob, last: bool, bytes: &[u8]) -> Option<Vec<u8>> {
        let whole = self.0.entry((who, what)).or_default();
        if whole.len() <= MAX_BLOB {
            whole.extend_from_slice(bytes);
        }
        if !last {
            return None;
        }
        self.0.remove(&(who, what)).filter(|w| w.len() <= MAX_BLOB)
    }

    pub fn forget(&mut self, who: u32) {
        self.0.retain(|(w, _), _| *w != who);
    }
}

#[derive(Default)]
pub struct Inbox {
    done: u32,
    early: BTreeMap<u32, (u16, u16, Vec<u8>)>,
}

impl Inbox {
    pub fn take(&mut self, h: &Head, body: &[u8]) -> Vec<((u16, u16), Action)> {
        if h.seq > self.done && h.seq <= self.done.saturating_add(MAX_HELD_BACK as u32) {
            self.early.entry(h.seq).or_insert_with(|| (h.x, h.y, body.to_vec()));
        }
        let mut out = vec![];
        while let Some((x, y, body)) = self.early.remove(&(self.done + 1)) {
            self.done += 1;
            out.extend(Action::decode(&body).map(|a| ((x, y), a)));
        }
        out
    }

    pub fn done(&self) -> u32 {
        self.done
    }
}

#[derive(Clone, Copy)]
struct Typing {
    who: u32,
    since: Instant,
    last: Instant,
}

// A page has one pointer and one keyboard focus, so a drag or a burst of typing keeps them with whoever started it.
#[derive(Default)]
pub struct Turn {
    dragging: Option<(u32, Vec<Button>)>,
    dragged: Option<Instant>,
    typing: Option<Typing>,
    keys: HashMap<u32, Vec<String>>,
}

pub const TYPING_HOLD: Duration = Duration::from_millis(700);
const TYPING_LONGEST: Duration = Duration::from_secs(5);
const DRAG_IDLE: Duration = Duration::from_secs(5);

impl Turn {
    pub fn may_hover(&self, who: u32) -> bool {
        self.dragging.as_ref().is_none_or(|(d, _)| *d == who)
    }

    pub fn held(&self) -> &[Button] {
        self.dragging.as_ref().map_or(&[], |(_, held)| held)
    }

    pub fn moved(&mut self, who: u32, now: Instant) -> bool {
        if self.dragging.as_ref().is_some_and(|(d, _)| *d == who) {
            self.dragged = Some(now);
        }
        self.may_hover(who)
    }

    pub fn abandoned(&mut self, now: Instant) -> Vec<Action> {
        if self.dragged.is_none_or(|at| now.saturating_duration_since(at) < DRAG_IDLE) {
            return vec![];
        }
        self.dragged = None;
        self.dragging.take().into_iter().flat_map(|(_, held)| held).map(|button| Action::Up { button, clicks: 1, mods: 0 }).collect()
    }

    fn typing_by_other(&self, who: u32, now: Instant) -> bool {
        self.typing.is_some_and(|t| t.who != who && now.saturating_duration_since(t.last) < TYPING_HOLD && now.saturating_duration_since(t.since) < TYPING_LONGEST)
    }

    pub fn types(&mut self, who: u32, now: Instant) -> bool {
        if self.typing_by_other(who, now) {
            return false;
        }
        let since = self.typing.filter(|t| t.who == who && now.saturating_duration_since(t.last) < TYPING_HOLD).map_or(now, |t| t.since);
        self.typing = Some(Typing { who, since, last: now });
        true
    }

    pub fn allow(&mut self, who: u32, action: &Action, now: Instant) -> bool {
        let typing_by_other = self.typing_by_other(who, now);
        match action {
            Action::Down { button, .. } => {
                if typing_by_other || !self.may_hover(who) {
                    return false;
                }
                self.dragged = Some(now);
                let held = &mut self.dragging.get_or_insert_with(|| (who, vec![])).1;
                if !held.contains(button) {
                    held.push(*button);
                }
                true
            }
            Action::Up { button, .. } => {
                let Some((_, held)) = self.dragging.as_mut().filter(|(d, _)| *d == who) else { return false };
                let had = held.contains(button);
                held.retain(|b| b != button);
                if held.is_empty() {
                    self.dragging = None;
                    self.dragged = None;
                }
                had
            }
            Action::Wheel { .. } => self.may_hover(who),
            Action::KeyDown { key, .. } => {
                if key.len() > MAX_KEY || !self.types(who, now) {
                    return false;
                }
                let held = self.keys.entry(who).or_default();
                if held.len() < MAX_KEYS_HELD && !held.contains(key) {
                    held.push(key.clone());
                }
                true
            }
            Action::KeyUp { key, .. } => {
                let Some(held) = self.keys.get_mut(&who) else { return false };
                let had = held.contains(key);
                held.retain(|k| k != key);
                had
            }
            Action::Goto(_) | Action::Open(_) | Action::Back | Action::Forward | Action::Reload | Action::Copy { .. } | Action::NewTab | Action::CloseTab(_) | Action::ShowTab(_) | Action::MoveTab { .. } | Action::MuteTab { .. } | Action::Tab { .. } | Action::ClearData => !typing_by_other,
            Action::Part { .. } | Action::Quality(_) | Action::Place { .. } | Action::Box { .. } | Action::Tall(_) | Action::Look(_) | Action::Wish(_) => true,
            Action::Choose { .. } => false,
        }
    }

    pub fn let_go(&mut self) -> Vec<Action> {
        self.dragged = None;
        let buttons = self.dragging.take().into_iter().flat_map(|(_, held)| held).map(|button| Action::Up { button, clicks: 1, mods: 0 });
        let keys = self.keys.drain().flat_map(|(_, held)| held).map(|key| Action::KeyUp { key, mods: 0 });
        buttons.chain(keys).collect()
    }

    pub fn left(&mut self, who: u32) -> Vec<Action> {
        let mut out = vec![];
        if let Some((_, held)) = self.dragging.take_if(|(d, _)| *d == who) {
            out.extend(held.into_iter().map(|button| Action::Up { button, clicks: 1, mods: 0 }));
        }
        out.extend(self.keys.remove(&who).into_iter().flatten().map(|key| Action::KeyUp { key, mods: 0 }));
        self.typing.take_if(|t| t.who == who);
        out
    }
}

pub fn address(typed: &str) -> Option<String> {
    let t = typed.trim();
    if t.is_empty() {
        return None;
    }
    if let Some((scheme, _)) = t.split_once("://") {
        return (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")).then(|| t.to_string());
    }
    let host = t.split(['/', '?', '#']).next().unwrap_or_default();
    if !t.contains(char::is_whitespace) && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') {
        return Some(format!("https://{t}"));
    }
    Some(search(t))
}

pub fn search(t: &str) -> String {
    let mut query = String::new();
    for b in t.bytes() {
        match b {
            b' ' => query.push('+'),
            b if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) => query.push(b as char),
            b => query.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://www.google.com/search?q={query}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Action = Action::Down { button: Button::Left, clicks: 1, mods: 0 };
    const UP: Action = Action::Up { button: Button::Left, clicks: 1, mods: 0 };

    fn key(k: &str) -> Action {
        Action::KeyDown { key: k.into(), text: k.into(), mods: 0 }
    }

    #[test]
    fn a_closed_tab_is_still_closed_after_a_new_connection_but_an_old_click_is_not_repeated() {
        let (mut out, now) = (Outbox::default(), Instant::now());
        for a in [LEFT, UP, Action::CloseTab(4), key("a"), Action::Back] {
            out.push(9, 1, (0, 0), &a, now);
        }
        out.acked(1);
        let mut out = out.again();
        let mut inbox = Inbox::default();
        let got: Vec<_> = out.due(now + RESEND_AFTER).iter().flat_map(|b| { let (h, body) = parse(b).unwrap(); inbox.take(&h, body) }).map(|(_, a)| a).collect();
        assert_eq!(got, [Action::CloseTab(4), Action::Back]);
        assert_eq!(out.push(9, 1, (0, 0), &LEFT, now).and_then(|b| parse(&b).map(|(h, _)| h.seq)), Some(3));
    }

    #[test]
    fn a_datagram_reads_back() {
        let h = Head { kind: MOVE, track: 1, to: 7, seq: 9, x: 65535, y: 3 };
        assert_eq!(parse(&write(h, &[])), Some((h, &[][..])));
        assert_eq!(parse(&write(h, &[0; MAX_PAYLOAD + 1])), None);
        assert_eq!(parse(&write(Head { kind: 9, ..h }, &[])), None);
        assert_eq!(parse(&[4; 5]), None);
    }

    #[test]
    fn every_action_reads_back() {
        let all = [
            LEFT,
            UP,
            Action::Wheel { dx: -3, dy: 120, mods: 2 },
            key("å"),
            Action::KeyUp { key: "Enter".into(), mods: 1 },
            Action::Goto("https://example.com/å".into()),
            Action::Open("https://example.com".into()),
            Action::Back,
            Action::Forward,
            Action::Reload,
            Action::Copy { cut: true },
            Action::NewTab,
            Action::CloseTab(3),
            Action::ShowTab(70_000),
            Action::MoveTab { id: 70_000, to: 3 },
            Action::MuteTab { id: 9, on: true },
            Action::Tab { id: 9, ask: TabAsk::Reopen },
            Action::ClearData,
            Action::Box { id: 7_000_000_000, x: 1, y: 70_000 },
            Action::Choose { id: 7, multiple: true },
            Action::Part { what: Blob::Files, last: true, bytes: vec![1, 2] },
            Action::Part { what: Blob::Menu, last: true, bytes: vec![] },
        ];
        for a in all {
            assert_eq!(Action::decode(&a.encode()), Some(a));
        }
        assert_eq!(Action::decode(&[1, 3, 1, 0]), None);
        assert_eq!(Action::decode(&[4, 0, b'a']), None);
        assert_eq!(Action::decode(&[]), None);
    }

    #[test]
    fn a_lost_click_is_sent_again_and_applied_once_in_order() {
        let (mut out, mut inbox, t) = (Outbox::default(), Inbox::default(), Instant::now());
        let _lost = out.push(7, 1, (1, 1), &LEFT, t).unwrap();
        let second = out.push(7, 1, (2, 2), &UP, t).unwrap();
        let give = |inbox: &mut Inbox, b: &[u8]| {
            let (h, body) = parse(b).unwrap();
            inbox.take(&h, body)
        };
        assert!(give(&mut inbox, &second).is_empty());
        assert_eq!(inbox.done(), 0);
        assert!(out.due(t + Duration::from_millis(10)).is_empty());
        let again = out.due(t + Duration::from_millis(41));
        assert_eq!(again.len(), 2);
        assert_eq!(give(&mut inbox, &again[0]), vec![((1, 1), LEFT), ((2, 2), UP)]);
        assert!(give(&mut inbox, &again[1]).is_empty());
        out.acked(inbox.done());
        assert!(out.due(t + Duration::from_secs(1)).is_empty());
    }

    #[test]
    fn a_long_paste_arrives_whole_in_paced_parts() {
        let (mut out, mut inbox, mut join, t) = (Outbox::default(), Inbox::default(), Joiner::default(), Instant::now());
        let text = "blåbær ".repeat(5_000);
        assert!(out.push_blob(7, 1, Blob::Pasted, text.as_bytes(), t));
        assert!(!out.push_blob(7, 1, Blob::Pasted, &[0; MAX_BLOB + 1], t));
        let mut whole = None;
        for _ in 0..10 {
            let sent = out.due(t);
            assert!(sent.len() <= 16);
            for b in sent {
                let (h, body) = parse(&b).unwrap();
                for (_, a) in inbox.take(&h, body) {
                    let Action::Part { what, last, bytes } = a else { panic!() };
                    whole = whole.or(join.take(3, what, last, &bytes));
                }
            }
            out.acked(inbox.done());
        }
        assert_eq!(whole.as_deref(), Some(text.as_bytes()));
    }

    #[test]
    fn a_far_sequence_is_dropped() {
        let mut inbox = Inbox::default();
        let h = Head { kind: EVENT, track: 1, to: 7, seq: u32::MAX, x: 0, y: 0 };
        assert!(inbox.take(&h, &LEFT.encode()).is_empty());
        assert!(inbox.early.is_empty());
    }

    #[test]
    fn a_drag_keeps_the_pointer_until_it_ends() {
        let (mut turn, t) = (Turn::default(), Instant::now());
        assert!(turn.allow(1, &LEFT, t));
        assert!(turn.may_hover(1) && !turn.may_hover(2));
        assert!(!turn.allow(2, &LEFT, t) && !turn.allow(2, &UP, t));
        assert!(turn.allow(1, &UP, t));
        assert!(turn.may_hover(2) && turn.allow(2, &LEFT, t));
        assert_eq!(turn.left(2), vec![UP]);
        assert!(turn.may_hover(1));
    }

    #[test]
    fn typing_holds_the_keyboard_for_a_moment() {
        let (mut turn, t) = (Turn::default(), Instant::now());
        assert!(turn.allow(1, &key("a"), t));
        assert!(!turn.allow(2, &key("b"), t + Duration::from_millis(100)));
        assert!(!turn.allow(2, &LEFT, t + Duration::from_millis(100)));
        assert!(!turn.allow(2, &Action::KeyUp { key: "b".into(), mods: 0 }, t));
        assert!(turn.allow(2, &key("b"), t + TYPING_HOLD));
        assert!(!turn.allow(2, &key(&"x".repeat(33)), t + TYPING_HOLD));
        assert_eq!(turn.left(1), vec![Action::KeyUp { key: "a".into(), mods: 0 }]);
    }

    #[test]
    fn nobody_can_hold_the_page_for_good() {
        let (mut turn, t) = (Turn::default(), Instant::now());
        turn.allow(1, &LEFT, t);
        assert!(turn.moved(1, t + Duration::from_secs(4)));
        assert!(turn.abandoned(t + Duration::from_secs(8)).is_empty());
        assert_eq!(turn.abandoned(t + Duration::from_secs(9)), vec![UP]);
        assert!(turn.may_hover(2));
        for ms in (0..=5_000).step_by(100) {
            assert!(turn.allow(1, &key("a"), t + Duration::from_millis(ms)));
        }
        assert!(turn.allow(2, &key("b"), t + Duration::from_millis(5_050)));
    }

    #[test]
    fn a_full_queue_still_takes_the_release() {
        let (mut out, t) = (Outbox::default(), Instant::now());
        let wheel = Action::Wheel { dx: 0, dy: 1, mods: 0 };
        assert_eq!((0..100).filter(|_| out.push(1, 1, (0, 0), &wheel, t).is_some()).count(), MAX_PENDING_WHEEL);
        while out.push(1, 1, (0, 0), &LEFT, t).is_some() {}
        assert!(out.push(1, 1, (0, 0), &UP, t).is_some());
    }

    #[test]
    fn an_address_is_a_web_page_or_a_search() {
        assert_eq!(address("youtube.com/watch?v=1").as_deref(), Some("https://youtube.com/watch?v=1"));
        assert_eq!(address(" HTTP://a.no ").as_deref(), Some("HTTP://a.no"));
        assert_eq!(address("file:///etc/passwd"), None);
        assert_eq!(address("javascript://x"), None);
        assert_eq!(address("cute owls").as_deref(), Some("https://www.google.com/search?q=cute+owls"));
        assert_eq!(address("  "), None);
    }
}
